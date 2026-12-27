use super::*;
#[test]
fn editor_success_failure_and_invalid_output_recover_draft() {
    assert_eq!(
        edit_draft_with("original", "editor", |_, p| {
            std::fs::write(p, "edited\r\ntext")?;
            Ok(true)
        })
        .unwrap(),
        "edited\ntext"
    );
    assert!(edit_draft_with("original", "editor", |_, _| Ok(false)).is_err());
    assert!(edit_draft_with("original", "", |_, _| panic!("must not invoke")).is_err());
    assert!(edit_draft_with("original", "editor", |_, p| {
        std::fs::write(p, [0xff])?;
        Ok(true)
    })
    .is_err());
}
/// Windows PowerShell cannot load its own modules when it inherits the module
/// path of PowerShell 7.
#[cfg(windows)]
#[test]
#[serial_test::serial]
fn editor_opens_with_a_powershell_7_module_path() {
    let program_files =
        std::env::var_os("ProgramFiles").unwrap_or_else(|| r"C:\Program Files".into());
    let modules = std::path::PathBuf::from(program_files).join(r"PowerShell\7\Modules");
    let previous = std::env::var_os("PSModulePath");
    std::env::set_var("PSModulePath", modules);

    let edited = edit_draft_with("original", "editor", |_, path| {
        std::fs::write(path, "edited")?;
        Ok(true)
    });

    match previous {
        Some(value) => std::env::set_var("PSModulePath", value),
        None => std::env::remove_var("PSModulePath"),
    }
    assert_eq!(edited.expect("private editor directory"), "edited");
}
#[test]
fn private_editor_directory_failure_shows_a_bounded_reason() {
    let retained = "cannot create a private editor directory; original draft retained";
    assert_eq!(private_directory_error(b" \r\n").to_string(), retained);
    assert_eq!(
        private_directory_error(b"Set-Acl : The module could\r\nnot be \x1bloaded.\r\n")
            .to_string(),
        format!("{retained}: Set-Acl : The module could not be loaded.")
    );
    let long = private_directory_error("\u{e9}".repeat(1000).as_bytes()).to_string();
    assert_eq!(long.chars().count(), retained.chars().count() + 2 + 300);
}
#[cfg(unix)]
#[test]
fn editor_symlink_replacement_is_rejected() {
    assert!(edit_draft_with("original", "editor", |_, p| {
        std::fs::remove_file(p)?;
        std::os::unix::fs::symlink("/etc/passwd", p)?;
        Ok(true)
    })
    .is_err());
}

#[test]
fn editor_terminal_resume_is_attempted_on_suspend_and_launch_failures() {
    let calls = std::cell::Cell::new(0);
    let result = editor_handoff(
        || Err(io::Error::other("suspend failed")),
        || panic!("must not launch"),
        || {
            calls.set(calls.get() + 1);
            Ok(())
        },
    );
    assert!(result.unwrap().is_err());
    assert_eq!(calls.get(), 1);
    assert!(editor_handoff(
        || Ok(()),
        || Err(io::Error::other("launch failed")),
        || Ok(())
    )
    .unwrap()
    .is_err());
    assert!(editor_handoff(
        || Ok(()),
        || Ok(true),
        || Err(io::Error::other("resume failed"))
    )
    .is_err());
}

#[test]
fn clear_view_preserves_persisted_session_and_removes_live_output() {
    let root = tempdir().unwrap();
    let store = SessionStore::at_dir(root.path().join("sessions"));
    let session = store.try_create_session().unwrap();
    let mut timeline = ActiveTimeline::from_session(&session, vec![]);
    timeline.push_status("visible evidence".into());
    timeline.live.text = "last output".into();
    clear_visible_transcript(&mut timeline);
    assert!(timeline.activities.is_empty() && timeline.live.text.is_empty());
    assert_eq!(store.load_result(&session.id).unwrap().unwrap(), session);
}

#[test]
fn completion_consumes_tab_before_running_queue_binding() {
    use crate::config::keymap::{KeyAction, TuiConfig};
    let keymap = TuiConfig::default();
    assert_eq!(
        keymap.resolve("running", KeyCode::Tab, KeyModifiers::NONE),
        Some(KeyAction::Queue)
    );
    let mut composer = Composer::from_text("/sta");
    let mut menu = CompletionMenu::default();
    menu.sync(&composer.input);
    assert_eq!(
        menu.handle_key(&mut composer, KeyCode::Tab),
        CompletionKeyResult::Consumed
    );
    assert!(composer.input.starts_with("/status"));
}

#[cfg(unix)]
#[test]
fn editor_directory_protects_replacement_files_and_backups() {
    use std::os::unix::fs::PermissionsExt;
    edit_draft_with("private draft", "editor", |_, path| {
        let parent = path.parent().unwrap();
        assert_eq!(std::fs::metadata(parent)?.permissions().mode() & 0o077, 0);
        let backup = parent.join("backup");
        std::fs::write(&backup, "private backup")?;
        std::fs::set_permissions(&backup, std::fs::Permissions::from_mode(0o644))?;
        // The private containing directory still prevents access to backups.
        assert_eq!(std::fs::metadata(parent)?.permissions().mode() & 0o077, 0);
        Ok(true)
    })
    .unwrap();
}

#[test]
fn completion_respects_newlines_unbound_enter_and_semantic_shortcuts() {
    use crate::config::keymap::{KeyAction, TuiConfig};
    let mut map = TuiConfig::default();
    let mut composer = Composer::from_text("/sta");
    let mut menu = CompletionMenu::default();
    menu.sync(&composer.input);
    let action = map.resolve("composer", KeyCode::Enter, KeyModifiers::SHIFT);
    assert_eq!(
        completion_keymap_action(
            &mut menu,
            &mut composer,
            action,
            KeyCode::Enter,
            KeyModifiers::SHIFT
        ),
        CompletionKeyResult::Ignored
    );
    assert_eq!(
        composer_keymap_action(&mut composer, action, KeyCode::Enter, KeyModifiers::SHIFT),
        ComposerAction::Pending
    );
    assert_eq!(composer.input, "/sta\n");
    map.keymap
        .entry("composer".into())
        .or_default()
        .insert("send".into(), vec![]);
    composer.set_text("/sta".into());
    menu.sync(&composer.input);
    let action = map.resolve("composer", KeyCode::Enter, KeyModifiers::NONE);
    assert_eq!(action, None);
    assert_eq!(
        completion_keymap_action(
            &mut menu,
            &mut composer,
            action,
            KeyCode::Enter,
            KeyModifiers::NONE
        ),
        CompletionKeyResult::Ignored
    );
    assert_eq!(
        composer_keymap_action(&mut composer, action, KeyCode::Enter, KeyModifiers::NONE),
        ComposerAction::Pending
    );
    assert_eq!(composer.input, "/sta");
    for (code, expected) in [
        ('a', KeyAction::Start),
        ('e', KeyAction::End),
        ('g', KeyAction::Editor),
        ('l', KeyAction::ClearView),
    ] {
        let action = map.resolve("composer", KeyCode::Char(code), KeyModifiers::CONTROL);
        assert_eq!(action, Some(expected));
        assert_eq!(
            completion_keymap_action(
                &mut menu,
                &mut composer,
                action,
                KeyCode::Char(code),
                KeyModifiers::CONTROL
            ),
            CompletionKeyResult::Ignored
        );
    }
    map.keymap
        .get_mut("composer")
        .unwrap()
        .insert("send".into(), vec!["alt-s".into()]);
    let action = map.resolve("composer", KeyCode::Char('s'), KeyModifiers::ALT);
    assert_eq!(
        completion_keymap_action(
            &mut menu,
            &mut composer,
            action,
            KeyCode::Char('s'),
            KeyModifiers::ALT
        ),
        CompletionKeyResult::Submit
    );
    assert!(composer.input.starts_with("/status"));
}

#[test]
fn running_file_completion_preserves_current_turn_steering_action() {
    use crate::config::keymap::{KeyAction, TuiConfig};
    let root = tempdir().unwrap();
    std::fs::write(root.path().join("README.md"), "reference").unwrap();
    let mut composer = Composer::from_text("review @REA");
    let mut menu = CompletionMenu::default();
    menu.sync_for(&composer.input, Some(root.path()));
    let action = TuiConfig::default().resolve("running", KeyCode::Enter, KeyModifiers::NONE);
    assert_eq!(action, Some(KeyAction::Steer));
    assert_eq!(
        completion_keymap_action(
            &mut menu,
            &mut composer,
            action,
            KeyCode::Enter,
            KeyModifiers::NONE
        ),
        CompletionKeyResult::Submit
    );
    assert_eq!(action, Some(KeyAction::Steer));
    assert!(composer.input.contains("@README.md"));
    assert_eq!(
        reduce_interaction(
            &InteractionState {
                run: InteractionRunState::Running,
                ..InteractionState::default()
            },
            InteractionInput::SteerCurrent(&composer.input)
        ),
        InteractionReduction::SteerCurrent(composer.input.clone())
    );
}

#[test]
fn modified_composer_shortcuts_do_not_answer_pending_approvals() {
    let (reply, mut receive) = oneshot::channel();
    let mut approval = Some(approval_request(
        ToolCall {
            invocation_id: crate::tools::ToolInvocationId::new(),
            tool_name: "run_terminal".into(),
            arguments: json!({"command":"task test"}),
            session_id: None,
            project_root: None,
        },
        PermissionLevel::Destructive,
        reply,
    ));
    let mut question = None;
    handle_pending_interaction_key_with_modifiers(
        &mut approval,
        &mut question,
        KeyCode::Char('y'),
        KeyModifiers::ALT,
    );
    handle_pending_interaction_key_with_modifiers(
        &mut approval,
        &mut question,
        KeyCode::Enter,
        KeyModifiers::ALT,
    );
    assert!(approval.is_some());
    assert!(receive.try_recv().is_err());
    handle_pending_interaction_key_with_modifiers(
        &mut approval,
        &mut question,
        KeyCode::Esc,
        KeyModifiers::NONE,
    );
    assert!(!receive.try_recv().unwrap().granted);
}

#[test]
fn footer_hints_follow_context_modal_ownership_and_overrides() {
    let mut map = crate::config::keymap::TuiConfig::default();
    let hint = |map: &crate::config::keymap::TuiConfig, layer, focus, running, consent| {
        keymap_context_hint(map, layer, focus, running, consent)
    };
    let idle = hint(
        &map,
        InteractionLayer::Composer,
        TuiFocus::Composer,
        false,
        false,
    );
    assert!(idle.contains("Enter send"));
    assert!(!idle.contains("steer"));
    let running = hint(
        &map,
        InteractionLayer::Composer,
        TuiFocus::Composer,
        true,
        false,
    );
    assert!(running.contains("Enter/Ctrl+S steer"));
    assert!(running.contains("Tab queue"));
    let transcript = hint(
        &map,
        InteractionLayer::Composer,
        TuiFocus::Transcript,
        true,
        false,
    );
    assert!(transcript.contains("copy selection"));
    assert!(!transcript.contains("steer"));
    for layer in [
        InteractionLayer::Approval,
        InteractionLayer::Question,
        InteractionLayer::Completion,
        InteractionLayer::HistorySearch,
        InteractionLayer::Model,
    ] {
        assert_eq!(
            hint(&map, layer, TuiFocus::Composer, true, false),
            "Default"
        );
    }
    assert_eq!(
        hint(
            &map,
            InteractionLayer::Composer,
            TuiFocus::Composer,
            true,
            true
        ),
        "Default"
    );
    map.keymap
        .entry("running".into())
        .or_default()
        .insert("steer".into(), vec!["ctrl-x".into()]);
    map.keymap
        .entry("running".into())
        .or_default()
        .insert("queue".into(), vec![]);
    let custom = hint(
        &map,
        InteractionLayer::Composer,
        TuiFocus::Composer,
        true,
        false,
    );
    assert!(custom.contains("Ctrl+X steer"));
    assert!(!custom.contains("Enter"));
    assert!(!custom.contains("queue"));
}

#[test]
fn legacy_preset_keeps_its_display_label() {
    let map = crate::config::keymap::TuiConfig {
        preset: crate::config::keymap::KeymapPreset::Legacy,
        ..Default::default()
    };
    let hint = crate::tui::chrome::keymap_context_hint(
        &map,
        InteractionLayer::Approval,
        TuiFocus::Composer,
        false,
        false,
    );
    assert_eq!(hint, "Legacy");
}
