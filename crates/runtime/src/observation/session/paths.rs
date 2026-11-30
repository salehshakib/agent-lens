use std::collections::BTreeMap;
use std::ffi::OsStr;
use std::fs::File;
use std::io;
use std::path::{Component, Path, PathBuf};
use std::sync::Arc;

use super::super::local::{self, Directory, Identity};
use super::super::privacy;
use super::{ProjectId, SessionKey};

pub(super) use local::path_key;

/// Project directories independently approved by the desktop. Observation data
/// can refer to a project but cannot grant access to its filesystem.
#[derive(Default)]
pub struct ApprovedProjects {
    roots: BTreeMap<PathBuf, (PathBuf, Identity)>,
}

impl ApprovedProjects {
    pub fn approve(&mut self, path: &Path) -> io::Result<()> {
        let root = project_path(path).ok_or_else(local::rejected)?;
        let directory = Directory::root(&root)?;
        self.roots
            .insert(path_key(&root), (root, directory.identity));
        Ok(())
    }

    pub fn revoke(&mut self, path: &Path) {
        if let Some(path) = project_path(path) {
            self.roots.remove(&path_key(&path));
        }
    }

    pub(super) fn project(&self, session: &SessionKey, cwd: Option<&str>) -> ProjectId {
        let Some(path) = cwd.and_then(|cwd| recorded_path(cwd, None)) else {
            return ProjectId::Unresolved(session.clone());
        };
        let key = path_key(&path);
        let Some((root, descendant)) = self.approved_root(&key) else {
            return ProjectId::Recorded(key);
        };
        let Ok(mut directory) = self.verified_root(root) else {
            return ProjectId::Recorded(key);
        };
        let mut repository = has_git_marker(&directory).then(|| path_key(&directory.path));
        for part in recorded_suffix(&path, descendant) {
            let Ok(child) = directory.child(part.as_os_str()) else {
                return ProjectId::Recorded(key);
            };
            directory = child;
            if has_git_marker(&directory) {
                repository = Some(path_key(&directory.path));
            }
        }
        ProjectId::Local(repository.unwrap_or(key))
    }

    pub(super) fn allows(&self, path: &Path) -> bool {
        let Some(path) = project_path(path) else {
            return false;
        };
        self.approved_root(&path_key(&path))
            .is_some_and(|(_, relative)| !relative.as_os_str().is_empty())
    }

    pub(super) fn open_file(&self, path: &Path) -> io::Result<File> {
        let path = project_path(path).ok_or_else(local::rejected)?;
        let key = path_key(&path);
        let (root, relative) = self.approved_root(&key).ok_or_else(local::rejected)?;
        // Take the suffix from the recorded path to preserve case on a
        // case-sensitive directory, while anchoring lookup at the approved handle.
        let suffix: PathBuf = recorded_suffix(&path, relative).collect();
        let parent = suffix.parent().ok_or_else(local::rejected)?;
        let leaf = suffix.file_name().ok_or_else(local::rejected)?;
        let root = self.verified_root(root)?;
        let directory = root.descendant(parent)?;
        directory.open(leaf, false, true).map(|(file, _, _)| file)
    }

    fn approved_root<'a, 'b>(&'a self, key: &'b Path) -> Option<(&'a Path, &'b Path)> {
        key.ancestors().find_map(|ancestor| {
            let (root, _) = self.roots.get_key_value(ancestor)?;
            Some((root.as_path(), key.strip_prefix(ancestor).ok()?))
        })
    }

    fn verified_root(&self, key: &Path) -> io::Result<Arc<Directory>> {
        let (path, identity) = self.roots.get(key).ok_or_else(local::rejected)?;
        let directory = Directory::root(path)?;
        if directory.identity != *identity {
            return Err(local::rejected());
        }
        Ok(directory)
    }
}

fn recorded_suffix<'a>(
    path: &'a Path,
    key_suffix: &Path,
) -> impl Iterator<Item = Component<'a>> + use<'a> {
    path.components()
        .skip(path.components().count() - key_suffix.components().count())
}

fn has_git_marker(directory: &Directory) -> bool {
    let git = OsStr::new(".git");
    directory.open(git, true, false).is_ok() || directory.open(git, false, false).is_ok()
}

fn project_path(path: &Path) -> Option<PathBuf> {
    let path = recorded_path(path.to_str()?, None)?;
    path.components()
        .all(|part| {
            ![".git", ".claude", ".codex"]
                .iter()
                .any(|private| part.as_os_str().eq_ignore_ascii_case(private))
        })
        .then_some(path)
}

/// Resolve recorded paths as data, including drive paths emitted by Git Bash.
/// No path is opened and no substitutions are expanded.
pub(super) fn recorded_path(value: &str, base: Option<&Path>) -> Option<PathBuf> {
    privacy::path(value)?;
    #[cfg(windows)]
    let value = windows_path(value);
    #[cfg(windows)]
    let value = value.as_str();
    #[cfg(unix)]
    if value.contains('\\') || value.starts_with("//") {
        return None;
    }
    let path = Path::new(value);
    let mut result = if path.is_absolute() {
        PathBuf::new()
    } else if path.has_root() || matches!(path.components().next(), Some(Component::Prefix(_))) {
        return None;
    } else {
        base.filter(|base| local::absolute(base))?.to_path_buf()
    };
    for part in path.components() {
        match part {
            Component::Prefix(_) | Component::RootDir => result.push(part.as_os_str()),
            Component::Normal(name) if local::segment(name) => result.push(name),
            Component::CurDir => {}
            Component::ParentDir if result.pop() => {}
            _ => return None,
        }
    }
    local::absolute(&result).then_some(result)
}

#[cfg(windows)]
fn windows_path(value: &str) -> String {
    let value = value.strip_prefix("\\\\?\\").filter(|disk| {
        matches!(disk.as_bytes(), [letter, b':', b'\\' | b'/', ..] if letter.is_ascii_alphabetic())
    }).unwrap_or(value);
    if let [b'/', letter, b'/', ..] = value.as_bytes()
        && letter.is_ascii_alphabetic()
    {
        format!("{}:{}", char::from(*letter), &value[2..]).replace('/', "\\")
    } else {
        value.replace('/', "\\")
    }
}
