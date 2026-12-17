//! Current-session-first Ratatui interface with live agent lifecycle rendering.

mod markdown;

#[cfg(test)]
use crate::interactive::safe_event_fields;
use crate::interactive::{
    apply_stream_event, claim_next_queued_follow_up_after_startup,
    display_stream_event_with_sensitive_values, execute_interactive_command_in_state,
    format_tui_interaction_chrome, interactive_completions, interactive_session_candidate,
    interactive_session_selection, is_legacy_thought_title, maybe_assign_session_display_name,
    meter_token_label, path_completions, persist_queued_follow_up, project_session_activities,
    queue_disposition_message, reduce_interaction, resolve_session,
    restore_queued_follow_up_after_start_failure, set_provider_model, thought_header_title,
    truncate_display_cells, unicode_display_width, validate_interactive_session_target,
    wrapped_display_rows, ActivityEntry, ActivityKind, DraftHistory, DraftHistorySearch,
    InteractionConsumer, InteractionDecision, InteractionInput, InteractionReduction,
    InteractionRunState, InteractionState, InteractionTerminalOutcome, InteractiveAgentMode,
    InteractiveCompletion, InteractiveEffect, InteractiveSessionCandidate,
    InteractiveSessionSelection, ModelChoice, ModelSelection, SelectorDetailKind, StreamDisplay,
    TranscriptViewport, TranscriptViewportAction, TuiChrome, MAX_DRAFT_HISTORY_QUERY_BYTES,
};
use crate::interactive::{bounded_public_text, control_safe_text};
use crate::llm::types::StreamEvent;
use crate::sandbox::SandboxLevel;
use crate::session::SessionStore;
use crossterm::event::{
    self, DisableMouseCapture, EnableMouseCapture, Event, KeyCode, KeyEventKind, KeyModifiers,
    MouseButton, MouseEvent, MouseEventKind,
};
use crossterm::event::{DisableBracketedPaste, EnableBracketedPaste};
use crossterm::execute;
use crossterm::terminal::{disable_raw_mode, LeaveAlternateScreen};
use ratatui::layout::{Alignment, Constraint, Direction, Layout, Position, Rect};
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Borders, Paragraph};
use ratatui::DefaultTerminal;
use std::io::{self, IsTerminal, Write};
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::mpsc;
use std::sync::Arc;
use std::thread::JoinHandle;
use std::time::{Duration, Instant};
use tokio::sync::oneshot;
use unicode_segmentation::UnicodeSegmentation;

use crate::agent::CancellationSignal;
use crate::tools::executor::{
    permission_mode_label, ApprovalContext, ApprovalHandler, ToolExecutor,
};
use crate::tools::models::{ApprovalDecision, ApprovalMode, PermissionLevel, ToolCall};

mod activity;
mod chrome;
mod clipboard;
mod draw;
mod editor;
mod input;
mod overlay;
mod pointer;
mod question;
mod reports;
mod restore;
mod state;
mod worker;

pub(crate) use activity::*;
pub(crate) use chrome::*;
pub(crate) use clipboard::*;
pub(crate) use draw::*;
pub(crate) use editor::*;
pub(crate) use input::*;
pub(crate) use overlay::*;
pub(crate) use pointer::*;
pub(crate) use question::*;
pub(crate) use reports::*;
pub(crate) use restore::*;
pub(crate) use state::*;
pub(crate) use worker::*;

pub use clipboard::copy_text_to_clipboard;
pub use state::{
    StartupUpdate, TuiApprovalHandler, TuiApprovalRequest, TuiQuestionHandler, TuiQuestionRequest,
};

/// Validate explicit startup posture before resolving or creating a session.
pub fn resolve_startup_session(
    project_root: &Path,
    profile_root: &Path,
    store: &SessionStore,
    requested_session: Option<&str>,
    permission_mode: Option<ApprovalMode>,
    sandbox: Option<SandboxLevel>,
) -> Result<crate::interactive::SessionResolution, String> {
    if let Some(level) = sandbox {
        let config =
            crate::config::load_nib_config_full(project_root).map_err(|error| error.to_string())?;
        let mut execution = config.execution;
        execution.sandbox = level.as_str().to_string();
        execution.sandbox_explicit = true;
        for root in std::iter::once(project_root)
            .chain((profile_root != project_root).then_some(profile_root))
        {
            if level == SandboxLevel::FullAccess
                && !crate::tools::permission_rules::project_trusted(root)
            {
                return Err(
                    "Sandbox full-access requires a trusted project (/permissions trust).".into(),
                );
            }
            let posture = ToolExecutor::effective_execution_posture(
                root,
                execution.clone(),
                &config.approvals,
            );
            if posture.sandbox != level {
                let reason = posture
                    .sandbox_note
                    .unwrap_or("the effective boundary keeps the sandbox in force");
                return Err(format!(
                    "--sandbox {} cannot apply here: {reason}",
                    level.as_str()
                ));
            }
        }
    }

    let resolution = resolve_session(store, requested_session)?;
    if permission_mode.is_some() || sandbox.is_some() {
        let id = resolution.session_id();
        let _idle = sandbox
            .map(|_| store.try_acquire_run_lease(id))
            .transpose()
            .map_err(|error| error.to_string())?;
        store
            .update_session(id, |session| {
                if let Some(mode) = permission_mode {
                    session.permission_mode = Some(permission_mode_label(mode).to_string());
                }
                if let Some(level) = sandbox {
                    session.sandbox = Some(level.as_str().to_string());
                }
                Ok(())
            })
            .map_err(|error| format!("failed to set session posture: {error}"))?;
    }
    Ok(resolution)
}

pub fn run_tui(
    project_root: &Path,
    run_goal: Option<String>,
    requested_session: Option<String>,
    update: Option<StartupUpdate>,
    worktree: bool,
) -> io::Result<()> {
    run_tui_with_permissions(
        project_root,
        run_goal,
        requested_session,
        update,
        worktree,
        None,
        None,
    )
}

pub fn run_tui_with_permissions(
    project_root: &Path,
    run_goal: Option<String>,
    requested_session: Option<String>,
    update: Option<StartupUpdate>,
    worktree: bool,
    permission_mode: Option<ApprovalMode>,
    sandbox: Option<SandboxLevel>,
) -> io::Result<()> {
    if let Some(session_id) = requested_session.as_deref() {
        crate::config::load_nib_config_full(project_root)
            .map_err(io::Error::other)?
            .validate_public_session_id(session_id)
            .map_err(io::Error::other)?;
    }
    preflight_tui()?;
    let terminal = match ratatui::try_init() {
        Ok(terminal) => terminal,
        Err(error) => {
            let _ = restore_terminal();
            return Err(io::Error::new(
                error.kind(),
                format!("failed to initialize the full-screen TUI: {error}; use --plain instead"),
            ));
        }
    };
    let mut restore_guard = TerminalRestoreGuard::active();
    if let Err(error) = enable_bracketed_paste() {
        let restoration = restore_guard.restore();
        return Err(match restoration {
            Ok(()) => io::Error::new(
                error.kind(),
                format!("failed to enable bracketed paste: {error}; use --plain instead"),
            ),
            Err(restoration) => io::Error::other(format!(
                "failed to enable bracketed paste: {error}; terminal restoration also failed: {restoration}"
            )),
        });
    }
    let _ = enable_mouse_capture();

    // Terminal ownership is established before session resolution. A terminal startup
    // failure therefore cannot create a session or submit the optional initial goal.
    let result = (|| {
        let profile_scope = crate::interactive::resolve_interactive_profile_scope(project_root)
            .map_err(io::Error::other)?;
        let profile_id = profile_scope.profile_id().to_string();
        let resolution = resolve_startup_session(
            project_root,
            profile_scope.root_path(),
            profile_scope.session_store(),
            requested_session.as_deref(),
            permission_mode,
            sandbox,
        )
        .map_err(io::Error::other)?;
        let store = profile_scope.into_session_store();
        let active_session_id = resolution.session_id().to_string();
        let session_origin = resolution.tui_origin().to_string();
        let mut session_notice = resolution.tui_notice();
        // `--worktree` (T080 phase 5c): the session works in its own worktree.
        if worktree {
            let summary =
                crate::interactive::start_in_worktree(project_root, &store, &active_session_id)
                    .map_err(io::Error::other)?;
            session_notice = Some(match session_notice {
                Some(notice) => format!("{notice} {summary}"),
                None => summary,
            });
        }
        let welcome = StartupWelcome::new(project_root, update);
        draw_loop(
            terminal,
            project_root,
            profile_id,
            store,
            run_goal,
            active_session_id,
            session_origin,
            session_notice,
            welcome,
        )
    })();
    let restoration = restore_guard.restore();
    match (result, restoration) {
        (Ok(notice), restoration) => {
            if let Some(notice) = notice {
                eprintln!("{notice}");
            }
            restoration
        }
        (Err(error), Ok(())) => Err(error),
        (Err(error), Err(restoration)) => Err(io::Error::other(format!(
            "{error}; terminal restoration also failed: {restoration}"
        ))),
    }
}

/// Validate the process-level terminal capabilities required by the full-screen UI.
/// This check is read-only and must run before authentication or session mutation.
pub fn preflight_tui() -> io::Result<()> {
    let term = std::env::var("TERM").ok();
    if let Some(reason) = tui_environment_rejection(
        io::stdin().is_terminal(),
        io::stdout().is_terminal(),
        term.as_deref(),
    ) {
        return Err(io::Error::other(format!("{reason}; use --plain instead")));
    }
    Ok(())
}

/// Return a stable rejection reason for terminal capabilities that cannot host the TUI.
pub fn tui_environment_rejection(
    input_is_terminal: bool,
    output_is_terminal: bool,
    term: Option<&str>,
) -> Option<&'static str> {
    if !input_is_terminal || !output_is_terminal {
        return Some("the full-screen TUI requires terminal input and output");
    }
    if term.is_some_and(|term| term.eq_ignore_ascii_case("dumb")) {
        return Some("TERM=dumb does not support the full-screen TUI");
    }
    None
}

fn enable_bracketed_paste_to(output: &mut impl io::Write) -> io::Result<()> {
    execute!(output, EnableBracketedPaste)
}

fn enable_bracketed_paste() -> io::Result<()> {
    enable_bracketed_paste_to(&mut io::stdout())
}

fn enable_mouse_capture_to(output: &mut impl io::Write) -> io::Result<()> {
    execute!(output, EnableMouseCapture)
}

fn enable_mouse_capture() -> io::Result<()> {
    enable_mouse_capture_to(&mut io::stdout())
}

#[cfg(test)]
mod tests;

#[cfg(test)]
mod startup_tests {
    use super::*;
    use crate::interactive::{execute_interactive_command, parse_interactive_command};
    use ratatui::{backend::TestBackend, Terminal};

    #[test]
    fn startup_refuses_full_access_pinned_in_the_execution_profile() {
        let _home = crate::paths::TestNibHome::isolated();
        let project = tempfile::tempdir().unwrap();
        let root = project.path();
        let profile = root.join("profile");
        std::fs::create_dir(&profile).unwrap();
        std::fs::write(profile.join("AGENTS.md"), "nib-sandbox: require-bwrap\n").unwrap();
        for dir in [root, profile.as_path()] {
            crate::tools::permission_rules::set_project_trust(dir, true).unwrap();
        }
        let store = SessionStore::for_project(root).unwrap();
        let error = resolve_startup_session(
            root,
            &profile,
            &store,
            None,
            Some(ApprovalMode::Off),
            Some(SandboxLevel::FullAccess),
        )
        .unwrap_err();
        assert!(
            error.starts_with("--sandbox full-access cannot apply here"),
            "{error}"
        );
        assert!(store.list_result().unwrap().is_empty());
    }

    #[test]
    fn startup_auto_warning_clears_after_switching_modes_and_finishing_the_request() {
        let _home = crate::paths::TestNibHome::isolated();
        let project = tempfile::tempdir().unwrap();
        let root = project.path();
        let store = SessionStore::for_project(root).unwrap();
        let resolution = resolve_startup_session(
            root,
            root,
            &store,
            None,
            Some(ApprovalMode::Off),
            Some(SandboxLevel::ReadOnly),
        )
        .unwrap();
        let id = resolution.session_id();
        let welcome = StartupWelcome::new(root, None);
        let mut started = None;
        let mut terminal = Terminal::new(TestBackend::new(100, 1)).unwrap();
        let mut draw_footer = |active| {
            let session = store.load(id).unwrap();
            let mut chrome = format_tui_interaction_chrome(root, Some(&session), id).unwrap();
            welcome.apply_permission_warning(&mut chrome, &mut started, active);
            let footer = footer_line(
                &chrome,
                &TranscriptViewport::default(),
                0,
                WaitingKind::None,
                None,
                false,
            );
            terminal
                .draw(|frame| frame.render_widget(Paragraph::new(footer.as_str()), frame.area()))
                .unwrap();
            terminal
                .backend()
                .buffer()
                .content
                .iter()
                .map(|cell| cell.symbol())
                .collect::<String>()
        };

        let initial = draw_footer(true);
        assert!(
            initial.contains("mode auto") && initial.contains("read-only"),
            "{initial}"
        );
        assert!(initial.contains("Prompts skipped"), "{initial}");

        let lease = store.try_acquire_run_lease(id).unwrap();
        let refusal = resolve_startup_session(
            root,
            root,
            &store,
            Some(id),
            Some(ApprovalMode::Plan),
            Some(SandboxLevel::WorkspaceWrite),
        )
        .unwrap_err();
        assert!(refusal.contains("active agent run"), "{refusal}");
        let session = store.load(id).unwrap();
        assert_eq!(session.permission_mode.as_deref(), Some("auto"));
        assert_eq!(session.sandbox.as_deref(), Some("read-only"));

        let command = parse_interactive_command("/mode ask").unwrap().unwrap();
        execute_interactive_command(command, root, &store, id).unwrap();
        let active = draw_footer(true);
        assert!(active.contains("ask (next request)"), "{active}");
        assert!(active.contains("Prompts skipped"), "{active}");

        drop(lease);
        let idle = draw_footer(false);
        assert!(
            idle.contains("mode ask") && idle.contains("read-only"),
            "{idle}"
        );
        assert!(!idle.contains("Prompts skipped"), "{idle}");
    }
}
