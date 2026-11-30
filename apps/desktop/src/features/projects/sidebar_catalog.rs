use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use agent_lens_runtime::observation::session::{
    EvidenceState, LaneId, LaunchRole, ProjectId, RowId,
};
use agent_lens_runtime::observation::{
    CatalogEntry, Kind, Provider, RootKind, SessionKey, SourceClass,
};

use super::shared::{Display, Projection, provider, transcript_source};

const RECENT_ACTIVITY: Duration = Duration::from_secs(30);
// R1B turn times are seconds from the proleptic Gregorian year-one epoch.
const SESSION_EPOCH: i64 = 62_135_596_800;

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub(super) enum Period {
    Live,
    Today,
    Earlier,
}

impl Period {
    pub(super) const ALL: [Self; 3] = [Self::Live, Self::Today, Self::Earlier];

    pub(super) fn label(self) -> &'static str {
        match self {
            Self::Live => "Live",
            Self::Today => "Today",
            Self::Earlier => "Earlier",
        }
    }
}

#[derive(Default)]
pub(super) struct LaneTree<'a> {
    pub entries: BTreeMap<&'a SessionKey, &'a CatalogEntry>,
    pub parents: BTreeMap<LaneId, LaneId>,
    pub children: BTreeMap<LaneId, Vec<LaneId>>,
    pub unresolved: BTreeMap<&'a SessionKey, Vec<LaneId>>,
    pub pending: BTreeMap<LaneId, Vec<&'a RowId>>,
}

impl<'a> LaneTree<'a> {
    pub(super) fn new(projection: &'a Projection) -> Self {
        let mut tree = Self {
            entries: projection
                .catalog
                .iter()
                .map(|entry| (&entry.key, entry))
                .collect(),
            ..Self::default()
        };
        for (child, relation) in &projection.ancestry.parents {
            if relation.state == EvidenceState::Resolved
                && let Some(parent) = &relation.parent
                && projection.snapshot.lanes.contains_key(parent)
            {
                tree.parents.insert(child.clone(), parent.clone());
            }
        }
        // A resumed turn belongs to its launch, but the whole thread retains its own place.
        let mut fresh = BTreeMap::<_, BTreeSet<_>>::new();
        for (spawn, launch) in &projection.ancestry.launches {
            if launch.state == EvidenceState::Resolved
                && launch.role == LaunchRole::Fresh
                && let Some(target) = &launch.target
            {
                fresh
                    .entry(target.lane.clone())
                    .or_default()
                    .insert(spawn.lane.clone());
            }
        }
        for (child, parents) in fresh {
            if parents.len() == 1
                && let Some(parent) = parents.into_iter().next()
            {
                tree.parents.entry(child).or_insert(parent);
            }
        }
        for (child, parent) in &tree.parents {
            tree.children
                .entry(parent.clone())
                .or_default()
                .push(child.clone());
        }
        for lane in projection.snapshot.lanes.keys() {
            if lane.agent.is_some() && !tree.parents.contains_key(lane) {
                tree.unresolved
                    .entry(&lane.session)
                    .or_default()
                    .push(lane.clone());
            }
        }
        for child in &projection.ancestry.pending {
            tree.pending
                .entry(child.spawn.lane.clone())
                .or_default()
                .push(&child.spawn);
        }
        tree
    }

    pub(super) fn root_is_nested(&self, lane: &LaneId, visible: &BTreeSet<&SessionKey>) -> bool {
        let mut next = self.parents.get(lane);
        for _ in 0..self.parents.len() {
            let Some(parent) = next else { break };
            if parent.session != lane.session && visible.contains(&parent.session) {
                return true;
            }
            if !visible.contains(&parent.session) {
                break;
            }
            next = self.parents.get(parent);
        }
        false
    }
}

pub(super) fn directly_live(projection: &Projection, now: SystemTime) -> BTreeSet<LaneId> {
    fn fresh(time: SystemTime, now: SystemTime) -> bool {
        now.duration_since(time)
            .is_ok_and(|age| age <= RECENT_ACTIVITY)
    }

    let recent = projection
        .catalog
        .iter()
        .filter_map(|entry| {
            entry.updated.filter(|&time| fresh(time, now))?;
            Some(&entry.key)
        })
        .collect::<BTreeSet<_>>();

    projection.snapshot.lanes.values().filter(|lane| {
        let snapshot = &projection.snapshot;
        if lane.rows.iter().rev().take_while(|id| id.source.class >= SourceClass::ClaudeChildMetadata).any(|id| {
            id.source.class == SourceClass::ClaudeChildMetadata
                && matches!(&snapshot.rows[id].record.kind, Kind::Lifecycle(event)
                    if event.finished == Some(true) || event.stopped == Some(true))
        }) {
            return false;
        }
        let Some(turn) = lane.current_turn.as_ref().and_then(|id| snapshot.turns.get(id)) else {
            return false;
        };
        let terminal = turn.ended.is_some() || turn.rows.iter().any(|id| {
            matches!(&snapshot.rows[id].record.kind, Kind::Lifecycle(event)
                if event.finished == Some(true) || event.stopped == Some(true)
                    || matches!(event.status.as_deref(), Some("end_turn" | "stop_sequence" | "tool_ends_turn" | "aborted" | "interrupted")))
        });
        if terminal {
            return false;
        }
        let start_is_fresh = turn.started
            .and_then(|(seconds, nanos)| {
                let seconds: u64 = seconds.checked_sub(SESSION_EPOCH)?.try_into().ok()?;
                UNIX_EPOCH.checked_add(Duration::new(seconds, nanos))
            })
            .is_some_and(|time| fresh(time, now));
        // For Claude an attributable open turn plus recent file activity is sufficient.
        // Codex index recency is advisory; its writer marker alone is also only a hint.
        start_is_fresh
            || (lane.id.session.provider == Provider::Claude && turn.started.is_some() && recent.contains(&lane.id.session))
    }).map(|lane| lane.id.clone()).collect()
}

pub(super) fn with_live_descendants(
    live: &BTreeSet<LaneId>,
    tree: &LaneTree<'_>,
) -> BTreeSet<LaneId> {
    let mut all = live.clone();
    for lane in live {
        let mut current = lane;
        while let Some(parent) = tree.parents.get(current) {
            if !all.insert(parent.clone()) {
                break;
            }
            current = parent;
        }
    }
    all
}

pub(super) fn period(
    entry: &CatalogEntry,
    lane: &LaneId,
    live: &BTreeSet<LaneId>,
    day_start: SystemTime,
) -> Period {
    if live.contains(lane) {
        Period::Live
    } else if entry.updated.is_some_and(|updated| updated >= day_start) {
        Period::Today
    } else {
        Period::Earlier
    }
}

pub(super) fn project<'a>(projection: &'a Projection, entry: &'a CatalogEntry) -> Option<&'a Path> {
    if let Some(session) = projection.snapshot.sessions.get(&entry.key) {
        return match &session.project {
            ProjectId::Local(path) | ProjectId::Recorded(path) => Some(path),
            ProjectId::Unresolved(_) => None,
        };
    }
    entry.cwd.as_deref().map(Path::new)
}

pub(super) fn title<'a>(projection: &'a Projection, entry: &'a CatalogEntry) -> Option<&'a str> {
    projection
        .snapshot
        .sessions
        .get(&entry.key)
        .and_then(|session| session.title.as_deref())
        .or(entry.title.as_deref())
}

pub(super) fn matches_scope(
    key: &SessionKey,
    profile: Option<&RootKind>,
    adapter: Option<Provider>,
) -> bool {
    profile.is_none_or(|profile| match (profile, &key.scope) {
        (RootKind::Observation(_), RootKind::Observation(_)) => true,
        _ => profile == &key.scope,
    }) && adapter.is_none_or(|adapter| key.provider == adapter)
}

pub(super) fn matches_search(
    projection: &Projection,
    entry: &CatalogEntry,
    display: Display,
    query: &str,
) -> bool {
    query.is_empty()
        || [
            title(projection, entry),
            project(projection, entry).and_then(Path::to_str),
            entry.cwd.as_deref(),
            Some(provider(entry.key.provider)),
            Some(display.profile(&entry.key.scope)),
        ]
        .into_iter()
        .flatten()
        .any(|text| display.content(text).to_lowercase().contains(query))
}

pub(super) fn transcript_missing(entry: &CatalogEntry, lane: &LaneId) -> bool {
    lane.agent.is_none()
        && !entry.sources.iter().any(|source| {
            transcript_source(source.class) && source.class != SourceClass::ClaudeChild
        })
}
