use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::thread;

use agent_lens_runtime::observation::Provider;
use agent_lens_ui::components::{
    Notice, agent_badge, badge, button, caption, card, notice, primary_button, ui_label,
};
use agent_lens_ui::tokens::Tokens;
use rune::{El, col, row, text_input};

use super::super::projects::shared::{Action, brand, provider};
use super::super::transcript::Workspace;
use super::accounts::compact_home_path;

#[derive(Default)]
pub(crate) struct FolderPickerMailbox {
    state: Mutex<FolderPickerState>,
}

#[derive(Default)]
enum FolderPickerState {
    #[default]
    Idle,
    Browsing,
    Ready(Option<PathBuf>),
}

impl FolderPickerMailbox {
    pub(crate) fn take(&self) -> Option<Option<PathBuf>> {
        let mut state = self.state.lock().expect("folder picker lock");
        let FolderPickerState::Ready(path) = &mut *state else {
            return None;
        };
        let picked = path.take();
        *state = FolderPickerState::Idle;
        Some(picked)
    }

    pub(crate) fn spawn_browse(mailbox: Arc<Self>, wake: Option<rune::AppHandle<Workspace>>) {
        {
            let mut state = mailbox.state.lock().expect("folder picker lock");
            if !matches!(*state, FolderPickerState::Idle) {
                return;
            }
            *state = FolderPickerState::Browsing;
        }
        thread::spawn(move || {
            let picked = browse_folder_native();
            *mailbox.state.lock().expect("folder picker lock") = FolderPickerState::Ready(picked);
            if let Some(handle) = wake {
                handle.wake();
            }
        });
    }
}

#[cfg(windows)]
fn browse_folder_native() -> Option<PathBuf> {
    use std::os::windows::process::CommandExt;
    let system_root = std::env::var_os("SystemRoot")?;
    let shell = PathBuf::from(system_root).join(r"System32\WindowsPowerShell\v1.0\powershell.exe");
    let script = concat!(
        "$ErrorActionPreference = 'Stop'; ",
        "[Console]::OutputEncoding = [System.Text.UTF8Encoding]::new($false); ",
        "Add-Type -AssemblyName System.Windows.Forms; ",
        "$dialog = [System.Windows.Forms.FolderBrowserDialog]::new(); ",
        "$dialog.Description = 'Select a Claude Code or Codex history folder'; ",
        "$dialog.ShowNewFolderButton = $false; ",
        "if ($dialog.ShowDialog() -eq [System.Windows.Forms.DialogResult]::OK) { ",
        "[Console]::Write($dialog.SelectedPath) ",
        "}"
    );
    let output = std::process::Command::new(shell)
        .creation_flags(0x0800_0000)
        .args(["-NoProfile", "-NonInteractive", "-STA", "-Command", script])
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    let path = String::from_utf8(output.stdout).ok()?;
    (!path.is_empty()).then(|| PathBuf::from(path))
}

#[cfg(not(windows))]
fn browse_folder_native() -> Option<PathBuf> {
    None
}

pub(crate) fn welcome_card(state: &Workspace, t: Tokens) -> El {
    let mut body = col().w_full().gap(t.gap);

    if state.detected_homes.is_empty() {
        body = body.child(notice(
            t,
            Notice::Empty,
            "No default agent folders found",
            "Choose a Claude Code or Codex folder below, or select Not now.",
        ));
    } else {
        let mut homes_col = col().w_full().gap(t.compact);
        for (idx, home) in state.detected_homes.iter().enumerate() {
            let b = brand(home.provider);
            let sessions_text = if home.session_estimate == 1 {
                "About 1 session".to_owned()
            } else {
                format!("About {} sessions", home.session_estimate)
            };
            let path = home.path.to_string_lossy();
            let full_path = path.strip_prefix(r"\\?\").unwrap_or(&path);
            let path_text = if state.display.private {
                "Hidden in Private display".to_owned()
            } else {
                compact_home_path(full_path)
            };
            homes_col = homes_col.child(
                row()
                    .key(format!("r1f-detected-home-{idx}"))
                    .role("group")
                    .label(format!("{} {}", b.name(), sessions_text))
                    .description(if state.display.private { "" } else { full_path })
                    .w_full()
                    .padding(t.gap)
                    .gap(t.gap)
                    .center_y()
                    .radius(t.radius)
                    .fill(t.panel)
                    .child(agent_badge(t, b))
                    .child(
                        col()
                            .grow(1.0)
                            .min_w(0.0)
                            .gap(2.0)
                            .child(ui_label(t, b.name(), 600.0, t.text))
                            .child(caption(t, path_text).truncate()),
                    )
                    .child(badge(t, &sessions_text, t.muted)),
            );
        }
        body = body.child(homes_col);
    }

    let mut actions = row().w_full().gap(t.gap).flex_wrap().center_y();
    if !state.detected_homes.is_empty() {
        actions = actions.child(
            primary_button(t, "r1f-approve-detected", "Show my sessions")
                .description(
                    "Approve the detected history folders and start reading sessions immediately.",
                )
                .on_press_tx(|state: &mut Workspace, tx| {
                    state.act(Action::ApproveDetectedHomes, tx);
                }),
        );
    }
    actions = actions
        .child(
            button(t, "r1f-choose-folder", "Choose another folder")
                .expanded(state.custom_folder_open)
                .on_press_tx(|state: &mut Workspace, tx| {
                    state.act(Action::ToggleCustomFolderForm, tx);
                }),
        )
        .child(
            button(t, "r1f-not-now", "Not now").on_press_tx(|state: &mut Workspace, tx| {
                state.act(Action::DismissFirstRun, tx);
            }),
        );
    body = body.child(actions);

    if state.custom_folder_open {
        body = body.child(custom_folder_form(state, t));
    }

    if let Some(feedback) = &state.onboarding_feedback {
        body = body.child(notice(
            t,
            Notice::Error,
            "Folder approval",
            state.display.content(feedback),
        ));
    }

    body = body.child(caption(
        t,
        "Approval covers local session history files only. Credentials and token files are never read.",
    ));

    col()
        .key("r1f-welcome-shell")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .center()
        .padding(t.section)
        .child(col().w_full().max_w(520.0).child(card(
            t,
            "r1f-welcome-card",
            "Welcome to Agent Lens",
            "Approve Claude Code and Codex history folders to view your sessions.",
            body,
        )))
}

fn custom_folder_form(state: &Workspace, t: Tokens) -> El {
    let prov_name = match state.custom_folder_provider {
        Provider::Claude => "Claude Code",
        Provider::Codex => "Codex",
    };
    let browse_btn = if rune::is_headless() || !cfg!(windows) {
        button(t, "r1f-custom-browse", "Browse…")
            .disabled(true)
            .description("Enter the folder path directly when running headless.")
    } else {
        button(t, "r1f-custom-browse", "Browse…").on_press_tx(|state: &mut Workspace, tx| {
            state.act(Action::BrowseCustomFolder, tx);
        })
    };

    col()
        .key("r1f-custom-folder-form")
        .role("group")
        .label("Choose custom folder")
        .w_full()
        .gap(t.gap)
        .padding(t.padding)
        .radius(t.radius)
        .fill(t.panel)
        .child(
            row()
                .w_full()
                .gap(t.gap)
                .center_y()
                .child(caption(t, "Agent"))
                .child(button(t, "r1f-custom-provider", prov_name).on_press_tx(
                    |state: &mut Workspace, tx| {
                        state.act(Action::ToggleCustomFolderProvider, tx);
                    },
                )),
        )
        .child(
            row()
                .w_full()
                .gap(t.compact)
                .center_y()
                .child(
                    text_input(&state.custom_folder_path, t.ui_font(t.body, 400.0))
                        .key("r1f-custom-path")
                        .label("Folder path")
                        .placeholder(
                            format!(
                                "Absolute {} home folder path",
                                provider(state.custom_folder_provider)
                            ),
                            t.muted,
                        )
                        .single_line()
                        .color(t.text)
                        .caret(t.focus, t.selected)
                        .padding(t.gap)
                        .fill(t.surface)
                        .radius(t.radius)
                        .focus_ring(t.focus_width, -t.focus_width, t.focus)
                        .grow(1.0)
                        .min_w(0.0)
                        .on_edit(|state: &mut Workspace| &mut state.custom_folder_path),
                )
                .child(browse_btn),
        )
        .child(
            text_input(&state.custom_folder_label, t.ui_font(t.body, 400.0))
                .key("r1f-custom-label")
                .label("Folder label (optional)")
                .placeholder("Profile label (optional)", t.muted)
                .single_line()
                .color(t.text)
                .caret(t.focus, t.selected)
                .padding(t.gap)
                .fill(t.surface)
                .radius(t.radius)
                .focus_ring(t.focus_width, -t.focus_width, t.focus)
                .w_full()
                .on_edit(|state: &mut Workspace| &mut state.custom_folder_label),
        )
        .child(
            primary_button(t, "r1f-custom-approve", "Approve folder")
                .self_start()
                .on_press_tx(|state: &mut Workspace, tx| {
                    state.act(Action::ApproveCustomFolder, tx);
                }),
        )
}
