# Development Specifications

nib follows workspace-docs@7.0.0. Every current spec has one primary feature,
state and catalog row. Specs live at workspace/specs/<state>/<primary-feature>/.
Plan companions belong to their owning spec and have no separate catalog row.

## Lifecycle

backlog -> development -> test -> done. Shared test integration uses development;
completion uses main. Blocked work records previous state, kind, reason and resume
condition. Publication is separate. Historical done contracts are preserved;
new work requires verified main merge. See [SDLC](../instructions/tech/sdlc.md).

## Primary Features

- `agent-runtime`
- `architecture`
- `build-quality`
- `context-memory`
- `delegation`
- `documentation`
- `interactive`
- `llm-providers`
- `model-routing`
- `prompt-caching`
- `release-delivery`
- `skills-mcp`
- `tools-sandbox`
- `workspace-governance`

## Status Catalog

<!-- SPEC-CATALOG:START -->
| Spec | Primary feature | State | Status rationale |
| --- | --- | --- | --- |
| [T126](development/build-quality/T126_interrupted_start_tests_survive_a_stall.md) | build-quality | development | Active test-only follow-up to T124 on 2026-12-28: a stall while a test's child process opens the subagents folder, or while the subagents are listed after the kill, could still fail five tests, and three of them failed when run alone; no product code and no version; independent review approved 5ab520d; integration remains pending. |
| [T122](development/documentation/T122_guide_for_the_upgrade_from_0_3.md) | documentation | development | Active documentation work on 2026-12-28; the guide and the notice were tried on Linux with 0.3.1 and 0.8.3 and approved after two corrections; a section about blocked subagents was added, tried and approved; a second one about interrupted starts was added, tried and approved; member of patch 0.8.5 (nib-session-continuity), applied once with T112; integration remains pending. |
| [T121](backlog/agent-runtime/T121_message_during_history_compression.md) | agent-runtime | backlog | Found on 2026-12-28 while checking T115 and reproduced on Linux with 0.8.3: a message that arrives while the history is compressed ends the run with a misleading provider error; no message is lost; no implementation started and no version reserved. |
| [T119](backlog/agent-runtime/T119_report_tool_results_a_run_did_not_save.md) | agent-runtime | backlog | Found on 2026-12-28 while planning T115: the model does not learn the results of commands that were executed before a run was interrupted; reproduced for a background result and for a killed process, the others from reading; no implementation started and no version reserved. |
| [T116](backlog/tools-sandbox/T116_recover_an_interrupted_state_write.md) | tools-sandbox | backlog | Found on 2026-12-28 on Linux: a kill during a session write in a file-based store blocks every session of that profile, and the same code blocks a project after an interrupted configuration change; from reading, a time limit that expires during a write has the same effect; nothing is lost; no implementation started and no version reserved. |
| [T115](development/agent-runtime/T115_background_result_during_a_running_tool.md) | agent-runtime | development | Active implementation on 2026-12-28 after a background result stopped an active run on Linux with 0.3.1, 0.8.3 and the T114 commit; member of patch 0.8.5 (nib-session-continuity), applied once with T112; independent review approved 2b7d239; integration remains pending. |
| [T114](development/agent-runtime/T114_resume_a_session_that_ends_with_a_tool_result.md) | agent-runtime | development | Active implementation on 2026-12-28 after a session with a late background result accepted no new prompt on Linux with 0.3.1 and 0.8.3; member of patch 0.8.5 (nib-session-continuity), applied once with T112; independent review approved 2b7d239, which contains this change; integration remains pending. |
| [T112](development/tools-sandbox/T112_time_limits_of_the_offline_lock_migration.md) | tools-sandbox | development | Active implementation on 2026-12-28 after one macOS CI run on main failed on this; the misleading error is reproduced on Linux; patch 0.8.5 (nib-session-continuity) applied once; independent review approved 2b7d239, which contains this change; integration remains pending. |
| [T113](backlog/tools-sandbox/T113_recover_and_report_problems_after_an_upgrade.md) | tools-sandbox | backlog | Found on 2026-12-28 in an upgrade test from 0.3.1 to 0.8.3 on Linux and reproduced: running jobs of the old version end without a message, and the text of timers is removed without a warning; the recovery after a kill is in T116; the guide describes these problems; no implementation started and no version reserved. |
| [T125](backlog/tools-sandbox/T125_interrupted_start_blocks_subagents.md) | tools-sandbox | backlog | High priority, planned with T123. Found on 2026-12-28 in the review of T124: if nib is killed or paused at the end of a subagent start, every later list and start in that project fails until one file is moved by hand; reproduced on Linux and older than T124; no work is lost; no implementation started and no version reserved. |
| [T124](test/tools-sandbox/T124_keep_the_work_of_an_ended_subagent.md) | tools-sandbox | test | Confirmed shared development merge f50e4b9 via PR #99 on 2026-12-28, pinned to independently reviewed head 6857502 with an identical tree; hosted Linux/macOS CI passed on that head, and CI run 52378305083 passed on Linux, macOS and Windows for the same commit; data-integrity review approved 13decd8; member of patch 0.8.4 (nib-folder-name-fixes), applied once with T105; development publication of 0.8.4 verified at f50e4b9; an older block after an interrupted start is recorded as T125; main delivery remains pending. |
| [T123](backlog/tools-sandbox/T123_recover_state_left_by_an_interrupted_operation.md) | tools-sandbox | backlog | High priority, next after 0.8.4. Found on 2026-12-28 in the reviews of T120: after a failed start in a large repository (from about 20,000 files on the measured machine), the 3-second cleanup of its worktree does not finish, and listing and starting subagents in that project then fails until the folder is repaired by hand; the direction is recorded, three decisions are open, and rarer states left by a killed nib move to a later spec; no implementation started and no version reserved. |
| [T120](test/tools-sandbox/T120_complete_the_replacement_of_a_state_file.md) | tools-sandbox | test | Confirmed shared development merge f50e4b9 via PR #99 on 2026-12-28, pinned to independently reviewed head 6857502 with an identical tree; hosted Linux/macOS CI passed on that head, and CI run 52378305083 passed on Linux, macOS and Windows for the same commit; data-integrity review approved the second revision at 693faeb; member of patch 0.8.4 (nib-folder-name-fixes), applied once with T105; development publication of 0.8.4 verified at f50e4b9; it ships with a known block after a failed start in a large repository, which T123 covers; main delivery remains pending. |
| [T111](backlog/tools-sandbox/T111_redact_errors_in_state_files_and_on_stderr.md) | tools-sandbox | backlog | Found on 2026-12-28 in the combined review of T105 and T106: errors in some of nib's state files and on standard error are not redacted and can contain the project path; from reading only; no implementation started and no version reserved. |
| [T110](backlog/tools-sandbox/T110_show_skipped_prompts_with_run_yes.md) | tools-sandbox | backlog | Found on 2026-12-28 in the final review for the delivery of 0.8.3 to main and reproduced: nib run --yes shows permission=ask without saying that eligible prompts are skipped; older versions do the same; no implementation started and no version reserved. |
| [T109](backlog/tools-sandbox/T109_unclear_records_during_the_lease_check.md) | tools-sandbox | backlog | Found on 2026-12-28 in the review of T106: the lease check can miss a record that is being replaced, and a leftover temporary file stops the removal of unused leases; no implementation started and no version reserved. |
| [T108](backlog/tools-sandbox/T108_redact_timer_errors_in_sessions.md) | tools-sandbox | backlog | Found on 2026-12-28 in the security review of T105: the error of a timer that cannot be created is saved in the session without redaction and can contain the state folder's path; from reading only; no implementation started and no version reserved. |
| [T106](test/tools-sandbox/T106_list_subagents_when_one_needs_recovery.md) | tools-sandbox | test | Confirmed shared development merge f50e4b9 via PR #99 on 2026-12-28, pinned to independently reviewed head 6857502 with an identical tree; hosted Linux/macOS CI passed on that head, and CI run 52378305083 passed on Linux, macOS and Windows for the same commit; member of patch 0.8.4 (nib-folder-name-fixes), applied once with T105; development publication of 0.8.4 verified at f50e4b9; main delivery remains pending. |
| [T105](test/agent-runtime/T105_plan_verification_in_folders_named_like_a_secret.md) | agent-runtime | test | Confirmed shared development merge f50e4b9 via PR #99 on 2026-12-28, pinned to independently reviewed head 6857502 with an identical tree; hosted Linux/macOS CI passed on that head, and CI run 52378305083 passed on Linux, macOS and Windows for the same commit; security review approved ec0b24c; patch 0.8.4 (nib-folder-name-fixes) applied once; development publication of 0.8.4 verified at f50e4b9; main delivery remains pending. |
| [T104](done/tools-sandbox/T104_subagent_merge_with_redacted_paths.md) | tools-sandbox | done | Confirmed shared development merge e12c14a via PR #96 on 2026-12-28, pinned to head 6ee56c6 with an identical tree; independent security review at that head; hosted Linux/macOS CI passed on that head, and CI run 52230970954 passed on Linux, macOS and Windows for the same commit; member of patch 0.8.3 (nib-subagent-cleanup-lease), applied once; development publication of 0.8.3 verified at e12c14a; verified main delivery bf76e8e via PR #85 on 2026-12-28, pinned to head e4670d9 with an identical tree, after CI run 52273584995 passed on Linux, macOS and Windows at that head; publication tracked separately. |
| [T103](done/tools-sandbox/T103_reliable_subagent_cleanup_lease_removal.md) | tools-sandbox | done | Confirmed shared development merge e12c14a via PR #96 on 2026-12-28, pinned to head 6ee56c6 with an identical tree; independently reviewed at ebcd7f6 for locking and data integrity; hosted Linux/macOS CI passed on that head, and CI run 52230970954 passed on Linux, macOS and Windows for the same commit; patch 0.8.3 (nib-subagent-cleanup-lease) applied once; AC-3 narrowed on 2026-12-28 to reading a subagent and met on Linux, macOS and Windows; listing is T106; development publication of 0.8.3 verified at e12c14a; verified main delivery bf76e8e via PR #85 on 2026-12-28, pinned to head e4670d9 with an identical tree, after CI run 52273584995 passed on Linux, macOS and Windows at that head; publication tracked separately. |
| [T101](done/build-quality/T101_portable_windows_and_macos_tests.md) | build-quality | done | Confirmed shared development merge 035377b via PR #92 on 2026-12-28, pinned to independently reviewed head 1025011 with an identical tree; hosted Linux/macOS CI passed on that head, and CI run 52196160798 passed on Linux, macOS and Windows for the same code; test-only change without a version impact; verified main delivery bf76e8e via PR #85 on 2026-12-28, pinned to head e4670d9 with an identical tree, after CI run 52273584995 passed on Linux, macOS and Windows at that head; publication tracked separately. |
| [T100](done/interactive/T100_windows_home_folder_and_external_editor.md) | interactive | done | Confirmed shared development merge 035377b via PR #92 on 2026-12-28, pinned to independently reviewed head 1025011 with an identical tree; hosted Linux/macOS CI passed on that head, and CI run 52196160798 passed on Linux, macOS and Windows for the same code; member of patch 0.8.2 (nib-reliability-fixes), applied once; development publication of 0.8.2 verified at 035377b; verified main delivery bf76e8e via PR #85 on 2026-12-28, pinned to head e4670d9 with an identical tree, after CI run 52273584995 passed on Linux, macOS and Windows at that head; publication tracked separately. |
| [T099](done/architecture/T099_reliable_state_migration_resume.md) | architecture | done | Confirmed shared development merge 035377b via PR #92 on 2026-12-28, pinned to head 1025011 with an identical tree, whose code was independently reviewed at 3cf6037; hosted Linux/macOS CI passed on that head, and CI run 52196160798 passed on Linux, macOS and Windows for the same code; patch 0.8.2 (nib-reliability-fixes) applied once; development publication of 0.8.2 verified at 035377b; verified main delivery bf76e8e via PR #85 on 2026-12-28, pinned to head e4670d9 with an identical tree, after CI run 52273584995 passed on Linux, macOS and Windows at that head; publication tracked separately. |
| [T098](done/tools-sandbox/T098_session_change_posture_visibility.md) | tools-sandbox | done | Confirmed shared development merge 5b363af via PR #88 on 2026-12-27, pinned to independently reviewed head 3af063f with an identical tree; hosted Linux/macOS CI passed; patch 0.8.1 (nib-session-posture) applied once; development publication of 0.8.1 verified at 5b363af; AC-6 met on 2026-12-28 by CI run 52196160798 of 3cf6037, which contains this change; verified main delivery bf76e8e via PR #85 on 2026-12-28, pinned to head e4670d9 with an identical tree, after CI run 52273584995 passed on Linux, macOS and Windows at that head; publication tracked separately. |
| [T097](backlog/interactive/T097_complete_command_visibility_at_approval.md) | interactive | backlog | Accepted from the 2026-12-22 architecture review as a static, unreproduced finding; reproduction is the first development step and decides whether a fix follows; no version reserved. |
| [T096](backlog/documentation/T096_workspace_and_session_storage_documentation.md) | documentation | backlog | Accepted from the 2026-12-22 architecture review; README and architecture text contradict the in-place default (T080) and the session database (T082); no implementation started and no version reserved. |
| [T094](done/tools-sandbox/T094_cli_permission_flags_and_command_unification.md) | tools-sandbox | done | Confirmed shared development merge 6ecc8bb via PR #83 on 2026-12-17 after independent Claude Opus review, full host task verify/smoke:interactive, and hosted Linux/macOS CI; applied minor 0.8.0 (nib-cli-permissions); development publication of 0.8.0 verified at a7157c7; acceptance evidence recorded 2026-12-27; AC-2 and AC-5 completed by T098, integrated at 5b363af; Windows evidence recorded 2026-12-28 from CI run 52196160798 of 3cf6037, which contains this change; verified main delivery bf76e8e via PR #85 on 2026-12-28, pinned to head e4670d9 with an identical tree, after CI run 52273584995 passed on Linux, macOS and Windows at that head; publication tracked separately. |
| [T093](done/skills-mcp/T093_workspace_skill_pins_refresh.md) | skills-mcp | done | Confirmed development merge 1dba2e7 via PR82 on 2026-11-15 after independent CI and full verification; shares applied 0.7.3 patch target; verified main delivery dd57772 on 2026-11-20; publication tracked separately. |
| [T092](done/interactive/T092_default_keymap_label_and_skill_pins.md) | interactive | done | Confirmed development merge 52ce663 via PR81 on 2026-10-28 after independent review, full native verification and Linux/macOS CI; patch 0.7.3 applied once; verified main delivery dd57772 on 2026-11-20; publication tracked separately. |
| [T091](done/interactive/T091_stable_tall_transcript_selection.md) | interactive | done | Confirmed development merge 18705e72 via PR80 on 2026-10-26T15:50:03Z, pinned to branch tip e657398 with an identical tree; patch 0.7.2 applied once; verified main delivery dd57772 on 2026-11-20; publication tracked separately. |
| [T089](done/architecture/T089_long_lived_store_reresolve.md) | architecture | done | Confirmed shared development merge f2f0544 via PR77 on 2026-10-25T17:07:25Z, pinned to reviewed head e3b74ad; historical member of published development 0.7.0 at f2f0544; verified main delivery dd57772 on 2026-11-20; publication tracked separately. |
| [T087](done/build-quality/T087_dead_code_and_test_cleanup.md) | build-quality | done | Confirmed shared development merge 89156f6 via PR71 (pinned to reviewed d3dc959) on 2026-10-25 after full task verify and Linux/macOS CI; shared minor 0.6.0; verified main delivery dd57772 on 2026-11-20; publication tracked separately. |
| [T088](done/llm-providers/T088_all_provider_model_selection.md) | llm-providers | done | Confirmed shared development merge 76ed1bf via PR76 on 2026-10-25, pinned to independently reviewed and native/hosted-qualified 0d06470 with identical trees; minor 0.7.0; verified main delivery dd57772 on 2026-11-20; publication tracked separately. |
| [T086](done/interactive/T086_codex_style_startup_screen.md) | interactive | done | Confirmed shared development merge fc10185 via PR68 (pinned to verified ff70dee) on 2026-10-22 after independent exact review and Linux/macOS CI; patch 0.5.2; verified main delivery dd57772 on 2026-11-20; publication tracked separately. |
| [T083](done/skills-mcp/T083_progressive_skill_management.md) | skills-mcp | done | Confirmed shared development push at f83fc3874669e1ca1258381006c7f7434cd6dab6 after independent review and complete native verification; verified main delivery dd57772 on 2026-11-20; publication tracked separately. |
| [T085](done/interactive/T085_claude_style_waiting_indicator.md) | interactive | done | Confirmed shared development push93151e0 after exact review and full native task verify; verified main delivery dd57772 on 2026-11-20; publication tracked separately. |
| [T084](done/interactive/T084_codex_keymap_alignment.md) | interactive | done | Confirmed shared development merge 252c62b via PR58 after exact review and Linux/macOS CI38363488692; verified main delivery dd57772 on 2026-11-20; publication tracked separately. |
| [FT-021](done/model-routing/ft_021_cost_controlled_model_escalation.md) | model-routing | done | Confirmed shared development merge 272c18e via PR73 (pinned to verified afda4bd) on 2026-10-25 after review, full task verify and Linux/macOS CI; shared minor 0.6.0; verified main delivery dd57772 on 2026-11-20; live evaluation needs paid calls; publication tracked separately. |
| [FT-022](done/prompt-caching/ft_022_provider_prompt_caching.md) | prompt-caching | done | Confirmed shared development merge f8e30c0 via PR72 (pinned to verified d13711e) on 2026-10-25 after review, full task verify and Linux/macOS CI; shared minor 0.6.0; verified main delivery dd57772 on 2026-11-20; live savings measurement needs paid calls; publication tracked separately. |
| [T080](done/tools-sandbox/T080_workspace_sandbox_and_permission_modes.md) | tools-sandbox | done | All phases integrated into shared development after independent review and full native gates: phase 1 PR52 (045e0e2), 2a PR54 (21ccf1d), 2b PR55 (6e14f30), 3 PR56 (8c0eabb), 4 PR57 (2dd4591), 5a/5b PR61 (7b6d7e7), 5c PR63 (cafca21), 5d PR65 (82aadb7), 6 PR67 (fb54e71, 2026-10-22); member of released 0.4.0, later phases ship in 0.5.2; verified main delivery dd57772 on 2026-11-20; publication tracked separately. |
| [T081](done/agent-runtime/T081_clear_interrupted_plans.md) | agent-runtime | done | Confirmed shared development integration 90e49be0b90df60371d23eb2344378c173662fde (PR53) on 2026-10-09T08:29:15Z after three independent review rounds and fresh full native gates on the exact candidate; shared minor 0.4.0; verified main delivery dd57772 on 2026-11-20; publication tracked separately. |
| [T082](done/architecture/T082_user_home_runtime_state_and_sqlite_sessions.md) | architecture | done | Confirmed shared development merge f8861c5 via PR74 (pinned to verified eca593c) on 2026-10-25 after review, full task verify, both release smokes and Linux/macOS CI; shared minor 0.6.0; verified main delivery dd57772 on 2026-11-20; publication tracked separately. |
| [T061](done/interactive/T061_question_form.md) | interactive | done | Verified main delivery a3b99632ae8cb452d5bfaff5555a3728999e8ba5 on 2026-10-06 at 06:40:26 UTC follows actual development integration, independent acceptance/review and exact native/all-platform CI 37419726793; acceptance, catalog, versions and memory reconciled; publication separate. |
| [T067](done/interactive/T067_question_form_runtime_implementation.md) | interactive | done | Verified main delivery a3b99632ae8cb452d5bfaff5555a3728999e8ba5 on 2026-10-06 at 06:40:26 UTC follows actual development integration, independent acceptance/review and exact native/all-platform CI 37419726793; acceptance, catalog, versions and memory reconciled; publication separate. |
| [T073](done/llm-providers/T073_provider_specific_model_selection.md) | llm-providers | done | Confirmed shared development integration 81c37a1908ec1032809e97cdf0b0b39d5253603b on 2026-10-08T17:02:18Z after independent exact review and fresh full native gates; shared minor 0.4.0 with T080; T073 supersedes earlier retention contracts; verified main delivery dd57772 on 2026-11-20; publication tracked separately. |
| [T072](done/llm-providers/T072_latest_generation_model_catalog.md) | llm-providers | done | Confirmed shared development integration 81c37a1908ec1032809e97cdf0b0b39d5253603b on 2026-10-08T17:02:18Z after independent exact review and fresh full native gates; shared minor 0.4.0 with T080; T073 supersedes earlier retention contracts; verified main delivery dd57772 on 2026-11-20; publication tracked separately. |
| [T071](done/llm-providers/T071_two_generation_model_catalog.md) | llm-providers | done | Confirmed shared development integration 81c37a1908ec1032809e97cdf0b0b39d5253603b on 2026-10-08T17:02:18Z after independent exact review and fresh full native gates; shared minor 0.4.0 with T080; T073 supersedes earlier retention contracts; verified main delivery dd57772 on 2026-11-20; publication tracked separately. |
| [T070](done/llm-providers/T070_three_generation_model_catalog.md) | llm-providers | done | Confirmed shared development integration 81c37a1908ec1032809e97cdf0b0b39d5253603b on 2026-10-08T17:02:18Z after independent exact review and fresh full native gates; shared minor 0.4.0 with T080; T073 supersedes earlier retention contracts; verified main delivery dd57772 on 2026-11-20; publication tracked separately. |
| [T069](done/llm-providers/T069_current_model_catalog_refresh.md) | llm-providers | done | Confirmed shared development integration 81c37a1908ec1032809e97cdf0b0b39d5253603b on 2026-10-08T17:02:18Z after independent exact review and fresh full native gates; shared minor 0.4.0 with T080; T073 supersedes earlier retention contracts; verified main delivery dd57772 on 2026-11-20; publication tracked separately. |
| [T023](development/llm-providers/T023_live_llm_provider_model_integration_qualification.md) | llm-providers | development | Confirmed shared development merge 8d8ca89 via PR79 on 2026-11-20 adds tool-failure phase evidence, Darwin socket blocking normalization, ancestor executable traversal, and a bounded run proposal; live qualification incomplete; protected budget and live qualification gates remain open; no paid calls made. |
| [T068](done/llm-providers/T068_anthropic_stream_continuation_preservation.md) | llm-providers | done | Verified same-revision development/main delivery at 9762df5c10727889adff072045fcd8a8c1369dff via PR49; independent exact review and required native/all-platform gates passed; acceptance, versions and memory reconciled; publication separate. |
| [T062](done/workspace-governance/T062_workspace_docs_v7_upgrade.md) | workspace-governance | done | Verified main merge at 4b0245b9890bb15a4c99ff46ec7296d42bf9401f; independent exact review and required native/hosted qualification passed; acceptance, versions, catalog and memory reconciled; publication tracked separately. |
| [T063](done/tools-sandbox/T063_isolated_read_only_git_status.md) | tools-sandbox | done | Verified main merge at 4b0245b9890bb15a4c99ff46ec7296d42bf9401f; independent exact review and required native/hosted qualification passed; acceptance, versions, catalog and memory reconciled; publication tracked separately. |
| [T064](done/release-delivery/T064_interrupt_smoke_input_lifetime.md) | release-delivery | done | Verified main merge at 4b0245b9890bb15a4c99ff46ec7296d42bf9401f; independent exact review and required native/hosted qualification passed; acceptance, versions, catalog and memory reconciled; publication tracked separately. |
| [T001](done/agent-runtime/T001_implement_core_agent_tools.md) | agent-runtime | done | Preserved historical done under the prior 1.2.0 completion contract; no v7 main-merge event inferred. |
| [T002](done/agent-runtime/T002_agent_framework_runtime_and_orchestration_engine.md) | agent-runtime | done | Preserved historical done under the prior 1.2.0 completion contract; no v7 main-merge event inferred. |
| [T005](done/agent-runtime/T005_full_runtime_state_machine_and_lifecycle.md) | agent-runtime | done | Preserved historical done under the prior 1.2.0 completion contract; no v7 main-merge event inferred. |
| [T012](done/agent-runtime/T012_toolset_expansion.md) | agent-runtime | done | Preserved historical done under the prior 1.2.0 completion contract; no v7 main-merge event inferred. |
| [T040](done/agent-runtime/T040_resourceful_agent_loop_and_context.md) | agent-runtime | done | Preserved historical done under the prior 1.2.0 completion contract; no v7 main-merge event inferred. |
| [T041](done/agent-runtime/T041_task_aware_context_and_verified_completion.md) | agent-runtime | done | Preserved historical done under the prior 1.2.0 completion contract; no v7 main-merge event inferred. |
| [T057](done/agent-runtime/T057_contextual_answers_and_plan_progress.md) | agent-runtime | done | Preserved historical done under the prior 1.2.0 completion contract; no v7 main-merge event inferred. |
| [FT-001](done/agent-runtime/ft_001_basic_agent_tools.md) | agent-runtime | done | Preserved historical done under the prior 1.2.0 completion contract; no v7 main-merge event inferred. |
| [FT-004](done/agent-runtime/ft_004_llm_integration_and_agent_loop.md) | agent-runtime | done | Preserved historical done under the prior 1.2.0 completion contract; no v7 main-merge event inferred. |
| [FT-012](done/agent-runtime/ft_012_richer_planner.md) | agent-runtime | done | Preserved historical done under the prior 1.2.0 completion contract; no v7 main-merge event inferred. |
| [T009](done/architecture/T009_rust_module_layout_and_toml_config.md) | architecture | done | Preserved historical done under the prior 1.2.0 completion contract; no v7 main-merge event inferred. |
| [FT-002](done/architecture/ft_002_base_architecture.md) | architecture | done | Preserved historical done under the prior 1.2.0 completion contract; no v7 main-merge event inferred. |
| [FT-005](done/architecture/ft_005_pure_rust_core_migration.md) | architecture | done | Preserved historical done under the prior 1.2.0 completion contract; no v7 main-merge event inferred. |
| [T008](done/build-quality/T008_end_to_end_tests_and_sequence_diagram_validation.md) | build-quality | done | Preserved historical done under the prior 1.2.0 completion contract; no v7 main-merge event inferred. |
| [T035](done/build-quality/T035_fast_incremental_check_and_single_full_verification.md) | build-quality | done | Preserved historical done under the prior 1.2.0 completion contract; no v7 main-merge event inferred. |
| [T043](done/build-quality/T043_oversized_modules_and_coverage_artifact_hygiene.md) | build-quality | done | Preserved historical done under the prior 1.2.0 completion contract; no v7 main-merge event inferred. |
| [T044](done/build-quality/T044_strict_clippy_quality_gate.md) | build-quality | done | Preserved historical done under the prior 1.2.0 completion contract; no v7 main-merge event inferred. |
| [T003](done/context-memory/T003_context_engine_with_dynamic_compression_and_session_management.md) | context-memory | done | Preserved historical done under the prior 1.2.0 completion contract; no v7 main-merge event inferred. |
| [T004](done/context-memory/T004_profiles_discrete_memory_store_and_maintenance_daemons.md) | context-memory | done | Preserved historical done under the prior 1.2.0 completion contract; no v7 main-merge event inferred. |
| [T042](done/context-memory/T042_context_budgeting_and_live_visibility.md) | context-memory | done | Preserved historical done under the prior 1.2.0 completion contract; no v7 main-merge event inferred. |
| [T055](done/context-memory/T055_conversational_repository_aware_help.md) | context-memory | done | Preserved historical done under the prior 1.2.0 completion contract; no v7 main-merge event inferred. |
| [FT-013](done/context-memory/ft_013_advanced_session_memory.md) | context-memory | done | Preserved historical done under the prior 1.2.0 completion contract; no v7 main-merge event inferred. |
| [FT-015](done/delegation/ft_015_subagent_delegation.md) | delegation | done | Preserved historical done under the prior 1.2.0 completion contract; no v7 main-merge event inferred. |
| [FT-020](done/delegation/ft_020_protected_non_linux_production_delegation_authority.md) | delegation | done | Preserved historical done under the prior 1.2.0 completion contract; no v7 main-merge event inferred. |
| [T011](done/documentation/T011_end_user_documentation.md) | documentation | done | Preserved historical done under the prior 1.2.0 completion contract; no v7 main-merge event inferred. |
| [T018](done/interactive/T018_ratatui_tui_approval.md) | interactive | done | Preserved historical done under the prior 1.2.0 completion contract; no v7 main-merge event inferred. |
| [T025](done/interactive/T025_interactive_chat_tui_capability_parity.md) | interactive | done | Preserved historical done under the prior 1.2.0 completion contract; no v7 main-merge event inferred. |
| [T028](done/interactive/T028_current_session_first_tui_and_slash_command_completion.md) | interactive | done | Preserved historical done under the prior 1.2.0 completion contract; no v7 main-merge event inferred. |
| [T030](done/interactive/T030_unified_interactive_cli_and_plain_mode_fallback.md) | interactive | done | Preserved historical done under the prior 1.2.0 completion contract; no v7 main-merge event inferred. |
| [T031](done/interactive/T031_ft019_interaction_model_and_ledger_tui.md) | interactive | done | Preserved historical done under the prior 1.2.0 completion contract; no v7 main-merge event inferred. |
| [T032](done/interactive/T032_ft019_explicit_compaction_and_session_background_commands.md) | interactive | done | Preserved historical done under the prior 1.2.0 completion contract; no v7 main-merge event inferred. |
| [T033](done/interactive/T033_ft019_exact_run_live_steering.md) | interactive | done | Preserved historical done under the prior 1.2.0 completion contract; no v7 main-merge event inferred. |
| [T034](done/interactive/T034_ft019_native_terminal_qualification.md) | interactive | done | Preserved historical done under the prior 1.2.0 completion contract; no v7 main-merge event inferred. |
| [T036](done/interactive/T036_conversational_tui_visual_hierarchy.md) | interactive | done | Preserved historical done under the prior 1.2.0 completion contract; no v7 main-merge event inferred. |
| [T037](done/interactive/T037_tui_cancellation_modal_cleanup.md) | interactive | done | Preserved historical done under the prior 1.2.0 completion contract; no v7 main-merge event inferred. |
| [T038](done/interactive/T038_tui_block_transcript_and_key_contract.md) | interactive | done | Preserved historical done under the prior 1.2.0 completion contract; no v7 main-merge event inferred. |
| [T039](done/interactive/T039_visible_tool_blocks_and_explicit_approval.md) | interactive | done | Preserved historical done under the prior 1.2.0 completion contract; no v7 main-merge event inferred. |
| [T045](done/interactive/T045_codex_style_thought_and_tool_rows.md) | interactive | done | Preserved historical done under the prior 1.2.0 completion contract; no v7 main-merge event inferred. |
| [T047](done/interactive/T047_user_interaction_harmonization.md) | interactive | done | Preserved historical done under the prior 1.2.0 completion contract; no v7 main-merge event inferred. |
| [T048](done/interactive/T048_active_tui_render_responsiveness.md) | interactive | done | Preserved historical done under the prior 1.2.0 completion contract; no v7 main-merge event inferred. |
| [T049](done/interactive/T049_interaction_card.md) | interactive | done | Preserved historical done under the prior 1.2.0 completion contract; no v7 main-merge event inferred. |
| [T050](done/interactive/T050_plan_free_answers_decision_prompts_and_run_outcomes.md) | interactive | done | Preserved historical done under the prior 1.2.0 completion contract; no v7 main-merge event inferred. |
| [T052](done/interactive/T052_windows_tui_session_cache_refresh.md) | interactive | done | Preserved historical done under the prior 1.2.0 completion contract; no v7 main-merge event inferred. |
| [T053](done/interactive/T053_visible_stop_reasons.md) | interactive | done | Preserved historical done under the prior 1.2.0 completion contract; no v7 main-merge event inferred. |
| [FT-011](done/interactive/ft_011_llm_streaming_and_tui.md) | interactive | done | Preserved historical done under the prior 1.2.0 completion contract; no v7 main-merge event inferred. |
| [FT-019](done/interactive/ft_019_codex_inspired_chat_and_tui_interactions.md) | interactive | done | Preserved historical done under the prior 1.2.0 completion contract; no v7 main-merge event inferred. |
| [T007](done/llm-providers/T007_configuration_schema_alignment_and_nib_doctor_validation.md) | llm-providers | done | Preserved historical done under the prior 1.2.0 completion contract; no v7 main-merge event inferred. |
| [T021](done/llm-providers/T021_openai_compatible_reasoning_and_tool_transport_compatibility.md) | llm-providers | done | Preserved historical done under the prior 1.2.0 completion contract; no v7 main-merge event inferred. |
| [T022](done/llm-providers/T022_provider_neutral_llm_contract_and_adapter_conformance.md) | llm-providers | done | Preserved historical done under the prior 1.2.0 completion contract; no v7 main-merge event inferred. |
| [T024](done/llm-providers/T024_configurable_provider_model_catalog_and_curated_defaults.md) | llm-providers | done | Preserved historical done under the prior 1.2.0 completion contract; no v7 main-merge event inferred. |
| [T026](done/llm-providers/T026_actionable_redaction_safe_llm_failure_reporting.md) | llm-providers | done | Preserved historical done under the prior 1.2.0 completion contract; no v7 main-merge event inferred. |
| [T027](done/llm-providers/T027_doctor_guided_openai_transport_repair.md) | llm-providers | done | Preserved historical done under the prior 1.2.0 completion contract; no v7 main-merge event inferred. |
| [T051](done/llm-providers/T051_windows_mcp_provider_failure_stack.md) | llm-providers | done | Preserved historical done under the prior 1.2.0 completion contract; no v7 main-merge event inferred. |
| [T010](done/release-delivery/T010_release_process.md) | release-delivery | done | Preserved historical done under the prior 1.2.0 completion contract; no v7 main-merge event inferred. |
| [T029](done/release-delivery/T029_explicit_self_update_channel_switching.md) | release-delivery | done | Preserved historical done under the prior 1.2.0 completion contract; no v7 main-merge event inferred. |
| [T046](done/release-delivery/T046_cross_platform_ci_repairs.md) | release-delivery | done | Preserved historical done under the prior 1.2.0 completion contract; no v7 main-merge event inferred. |
| [T059](done/release-delivery/T059_development_ci_without_windows_tests.md) | release-delivery | done | Preserved historical done under the prior 1.2.0 completion contract; no v7 main-merge event inferred. |
| [FT-018](done/release-delivery/ft_018_self_update_and_update_notifications.md) | release-delivery | done | Preserved historical done under the prior 1.2.0 completion contract; no v7 main-merge event inferred. |
| [T006](done/skills-mcp/T006_enhanced_skills_framework_and_mcp_gateway_alignment.md) | skills-mcp | done | Preserved historical done under the prior 1.2.0 completion contract; no v7 main-merge event inferred. |
| [T020](done/skills-mcp/T020_mcp_client_integration.md) | skills-mcp | done | Preserved historical done under the prior 1.2.0 completion contract; no v7 main-merge event inferred. |
| [FT-006](done/skills-mcp/ft_006_skills_management.md) | skills-mcp | done | Preserved historical done under the prior 1.2.0 completion contract; no v7 main-merge event inferred. |
| [FT-016](done/skills-mcp/ft_016_mcp_server_exposure.md) | skills-mcp | done | Preserved historical done under the prior 1.2.0 completion contract; no v7 main-merge event inferred. |
| [T054](done/tools-sandbox/T054_reconcile_local_preflight_failures.md) | tools-sandbox | done | Preserved historical done under the prior 1.2.0 completion contract; no v7 main-merge event inferred. |
| [T056](done/tools-sandbox/T056_session_worktree_preflight_recovery.md) | tools-sandbox | done | Preserved historical done under the prior 1.2.0 completion contract; no v7 main-merge event inferred. |
| [T058](done/tools-sandbox/T058_preflight_diagnostics_and_independent_read_progress.md) | tools-sandbox | done | Preserved historical done under the prior 1.2.0 completion contract; no v7 main-merge event inferred. |
| [T060](done/tools-sandbox/T060_terminal_listing_instruction_preflight.md) | tools-sandbox | done | Preserved historical done under the prior 1.2.0 completion contract; no v7 main-merge event inferred. |
| [FT-003](done/tools-sandbox/ft_003_adopt_codex_sandboxing.md) | tools-sandbox | done | Preserved historical done under the prior 1.2.0 completion contract; no v7 main-merge event inferred. |
| [FT-014](done/tools-sandbox/ft_014_smart_approval_classifier.md) | tools-sandbox | done | Preserved historical done under the prior 1.2.0 completion contract; no v7 main-merge event inferred. |
| [FT-017](done/tools-sandbox/ft_017_managed_process_supervisor.md) | tools-sandbox | done | Preserved historical done under the prior 1.2.0 completion contract; no v7 main-merge event inferred. |
| [D001](done/workspace-governance/D001_workspace_docs_adoption_and_foundational_spec_alignment.md) | workspace-governance | done | Preserved historical done under the prior 1.2.0 completion contract; no v7 main-merge event inferred. |
| [T065](done/workspace-governance/T065_preserve_workspace_checkout_bytes.md) | workspace-governance | done | Verified main merge at 4b0245b9890bb15a4c99ff46ec7296d42bf9401f; independent exact review and required native/hosted qualification passed; acceptance, versions, catalog and memory reconciled; publication tracked separately. |
| [T066](done/build-quality/T066_scoped_delegation_failure_fixture.md) | build-quality | done | Verified main merge at 4b0245b9890bb15a4c99ff46ec7296d42bf9401f; independent exact review and required native/hosted qualification passed; acceptance, versions, catalog and memory reconciled; publication tracked separately. |
| [T090](done/agent-runtime/T090_tool_history_and_status_recovery.md) | agent-runtime | done | Confirmed development merge ea889ae via PR78 on 2026-10-26, pinned to reviewed and locally/hosted-qualified head 96a2e07; 0.7.1 applied once; verified main delivery dd57772 on 2026-11-20; publication tracked separately. |
<!-- SPEC-CATALOG:END -->

## Version and Memory Impact

Follow [versioning](versioning.md) and [release reservations](../releases.json).
Historical done specs retain their prior evidence and use historical reservations.
Completed tasks classify memory as updated or none; unresolved active work may
remain pending. No integration, main merge or publication is inferred by migration.

## Preserved Audit History

The following pre-v7 audit records retain their original completion semantics.

## Implementation Audit Status

T060 corrects Task listing instruction preflight, terminal scope recovery, and
home-installed Task availability under bwrap. See [T060](done/tools-sandbox/T060_terminal_listing_instruction_preflight.md).
T061 and linked [T067](done/interactive/T067_question_form_runtime_implementation.md)
are done after verified main delivery of independently accepted candidate
`a3b99632ae8cb452d5bfaff5555a3728999e8ba5` on 2026-10-06 at 06:40:26 UTC,
following confirmed development integration at 06:37:20 UTC. Native frozen gates
and Linux/macOS/Windows CI 37419726793 passed on that exact revision. Question
forms, conversational recovery, Esc interruption and proposal chat are delivered;
`/plan` and `/questions` are removed from interactive commands. See
[T061](done/interactive/T061_question_form.md) for criterion evidence and actual events.
Current catalog: **78 done, 20 test, 1 development, and 0 backlog**. Publication is separate.

The 2026-07-15 audit inspected all 27 specs that had claimed completion. Unsupported
claims moved through `development/`; missing feasible behavior was implemented and
historical proposal text was reconciled. Repeated compliance and quality/security
reviews reopened owning specs whenever completion claims exceeded the implementation.
That earlier audit snapshot recorded **70 done, 2 development, and 2 backlog**.

Exact implementation run
[33683995100](https://github.com/skills-yaml/nib/actions/runs/33683995100)
closed the remaining ordinary implementation and native-platform gates for T003, T004,
T006, T007, T020, T021, T022, T026, T029, T034, T035, FT-015, FT-016, FT-017, and
FT-019. The clean Linux, macOS, and Windows jobs passed their complete serial suites,
native all-target checks, exact release-binary qualification, and platform smokes.
The final Linux coverage result was 85.87 percent (102,061/118,862).

T042 ships complete-request `/context` snapshots, input-allowance admission,
chunked compression coverage, continuation accounting, `ctx ~Nk/Mk` occupancy,
and session `--json` inspection. Live-model quality and billed usage remain T023.
T023 remains in development. Its offline harness is implemented, and the protected
six-provider catalog passed on 2026-09-25. Reviewed OpenRouter IDs and retained
paid canary reports are recorded in the spec. Canary tool-continuation failures
remain open, including Anthropic's final-response refusal; selected and full
exact-revision qualification have not passed. The 2026-10-01 decision is to retain
the current Anthropic default and fix the continuation failure rather than replace
the selected model. Further live runs still require the protected approvals,
budgets, and privacy-reviewed evidence described in T023. T036 completed the
conversation-first TUI hierarchy refinement with local verification and native PTY smoke.
T037 closes a cancellation modal-cleanup race identified while qualifying the revised
interaction on hosted macOS, with deterministic regression and native local evidence.
T038 and T039 complete the block transcript, safe key contract, visible tool lifecycle,
under-composer decisions, compact chrome, markdown speech, and startup workspace
consent. Live tool blocks use exact invocation identity, so repeated same-name calls
remain distinct through streaming and completion. T045 restyles thought and tool
rows into a scan list (`▸ Thought for Ns`, quiet `●` tool hints, nested running
spinner) without changing T038 keys.
FT-020 is done with a fail-closed Windows/macOS production contract: Windows Job
creation uses a protected cleanup owner, macOS production stays fail-closed without
a bootstrap reaper, and Linux FT-015/FT-017 production is unchanged. Enabling
Windows or macOS `production()` remains a later independent native qualification.
Remote MCP transport remains separate future scope; shipped MCP v1 is stdio-only.

Each audited file has an `Implementation Reconciliation (2026-07-15)` section that
supersedes older proposal text. Later dated remediation sections and their unchecked
criteria supersede that reconciliation snapshot wherever they identify additional
work or narrower guarantees.

### Documentation and task specs

- [T060: Terminal Listing Instruction Preflight](done/tools-sandbox/T060_terminal_listing_instruction_preflight.md)

- [T059: Development CI Without Windows Tests](done/release-delivery/T059_development_ci_without_windows_tests.md)
- [D001: Workspace Docs Adoption](done/workspace-governance/D001_workspace_docs_adoption_and_foundational_spec_alignment.md)
- [T001: Core Agent Tools](done/agent-runtime/T001_implement_core_agent_tools.md)
- [T002: Runtime and Orchestration](done/agent-runtime/T002_agent_framework_runtime_and_orchestration_engine.md)
- [T003: Context and Compression](done/context-memory/T003_context_engine_with_dynamic_compression_and_session_management.md)
- [T004: Profiles, Memory, and Daemons](done/context-memory/T004_profiles_discrete_memory_store_and_maintenance_daemons.md)
- [T005: Runtime State Machine](done/agent-runtime/T005_full_runtime_state_machine_and_lifecycle.md)
- [T006: Skills and MCP Gateway](done/skills-mcp/T006_enhanced_skills_framework_and_mcp_gateway_alignment.md)
- [T007: Configuration and Doctor](done/llm-providers/T007_configuration_schema_alignment_and_nib_doctor_validation.md)
- [T008: End-to-End Validation](done/build-quality/T008_end_to_end_tests_and_sequence_diagram_validation.md)
- [T009: Rust Module Layout and TOML Config](done/architecture/T009_rust_module_layout_and_toml_config.md)
- [T010: Release Process](done/release-delivery/T010_release_process.md)
- [T011: End-User Documentation](done/documentation/T011_end_user_documentation.md)
- [T012: Toolset Expansion](done/agent-runtime/T012_toolset_expansion.md)
- [T018: ratatui Approval Flow](done/interactive/T018_ratatui_tui_approval.md)
- [T020: MCP Client Integration](done/skills-mcp/T020_mcp_client_integration.md)
- [T021: OpenAI-Compatible Reasoning and Tool Transport Compatibility](done/llm-providers/T021_openai_compatible_reasoning_and_tool_transport_compatibility.md)
- [T022: Provider-Neutral LLM Contract and Adapter Conformance](done/llm-providers/T022_provider_neutral_llm_contract_and_adapter_conformance.md)
- [T023: Live LLM Provider and Model Integration Qualification](development/llm-providers/T023_live_llm_provider_model_integration_qualification.md)
- [T057: Contextual Answers and Plan Progress](done/agent-runtime/T057_contextual_answers_and_plan_progress.md) — direct answers and saved multi-step checklist progress.
- [T024: Configurable Provider Model Catalog and Curated Defaults](done/llm-providers/T024_configurable_provider_model_catalog_and_curated_defaults.md)
- [T025: Interactive Chat and TUI Capability Parity](done/interactive/T025_interactive_chat_tui_capability_parity.md)
- [T026: Actionable, Redaction-Safe LLM Failure Reporting](done/llm-providers/T026_actionable_redaction_safe_llm_failure_reporting.md)
- [T027: Doctor-Guided OpenAI Transport Repair](done/llm-providers/T027_doctor_guided_openai_transport_repair.md)
- [T028: Current-Session-First TUI and Slash-Command Completion](done/interactive/T028_current_session_first_tui_and_slash_command_completion.md)
- [T029: Explicit Self-Update Channel Switching](done/release-delivery/T029_explicit_self_update_channel_switching.md)
- [T030: Unified Interactive CLI and Plain-Mode Fallback](done/interactive/T030_unified_interactive_cli_and_plain_mode_fallback.md)
- [T031: FT-019 Interaction Model, Ledger TUI, and Queue-Only Live Input](done/interactive/T031_ft019_interaction_model_and_ledger_tui.md)
- [T032: FT-019 Explicit Compaction and Session Background Commands](done/interactive/T032_ft019_explicit_compaction_and_session_background_commands.md)
- [T033: FT-019 Exact-Run Live Steering](done/interactive/T033_ft019_exact_run_live_steering.md)
- [T034: FT-019 Native Terminal Qualification](done/interactive/T034_ft019_native_terminal_qualification.md)
- [T035: Fast Incremental Check and Single Full Verification](done/build-quality/T035_fast_incremental_check_and_single_full_verification.md)
- [T036: Conversational TUI Visual Hierarchy](done/interactive/T036_conversational_tui_visual_hierarchy.md)
- [T037: TUI Cancellation Modal Cleanup](done/interactive/T037_tui_cancellation_modal_cleanup.md)
- [T038: TUI Block Transcript and Key Contract](done/interactive/T038_tui_block_transcript_and_key_contract.md)
- [T039: Visible Tool Blocks and Explicit Approval Card](done/interactive/T039_visible_tool_blocks_and_explicit_approval.md)
- [T040: Resourceful Agent Loop and Context](done/agent-runtime/T040_resourceful_agent_loop_and_context.md)
- [T041: Task-Aware Context and Verified Completion](done/agent-runtime/T041_task_aware_context_and_verified_completion.md)
- [T042: Context Budgeting and Live Visibility](done/context-memory/T042_context_budgeting_and_live_visibility.md)
- [T043: Oversized Modules and Coverage-Artifact Hygiene](done/build-quality/T043_oversized_modules_and_coverage_artifact_hygiene.md)
- [T044: Strict Clippy Quality Gate](done/build-quality/T044_strict_clippy_quality_gate.md)
- [T045: Codex-Style Thought and Tool Rows](done/interactive/T045_codex_style_thought_and_tool_rows.md)
- [T046: Cross-platform CI repairs](done/release-delivery/T046_cross_platform_ci_repairs.md)
- [T047: User Interaction Harmonization](done/interactive/T047_user_interaction_harmonization.md)
  ([implementation plan](done/interactive/T047_user_interaction_harmonization.plan.md))
- [T048: Active TUI Render Responsiveness](done/interactive/T048_active_tui_render_responsiveness.md)
- [T049: Command Approval Card](done/interactive/T049_interaction_card.md)
- [T050: Plan-Free Answers, Decision Prompts, and Run Outcomes](done/interactive/T050_plan_free_answers_decision_prompts_and_run_outcomes.md)
- [T051: Windows MCP Provider-Failure Test Stack](done/llm-providers/T051_windows_mcp_provider_failure_stack.md)
- [T052: Windows TUI Session Cache Refresh](done/interactive/T052_windows_tui_session_cache_refresh.md)
- [T053: Visible Stop Reasons](done/interactive/T053_visible_stop_reasons.md)
- [T054: Reconcile Local Preflight Failures](done/tools-sandbox/T054_reconcile_local_preflight_failures.md)
- [T055: Conversational Repository-Aware Help](done/context-memory/T055_conversational_repository_aware_help.md)
- [T056: Session Worktree Preflight Recovery](done/tools-sandbox/T056_session_worktree_preflight_recovery.md)
- [T058: Preflight Diagnostics and Independent Read Progress](done/tools-sandbox/T058_preflight_diagnostics_and_independent_read_progress.md)
- [T061: Question Form](done/interactive/T061_question_form.md) — one `ask_question` call may carry one question or a set; runtime implementation and exact native/all-platform gates passed under T067; development/main delivery and all nine criteria are reconciled.

### Feature specs

- [FT-022: Provider Prompt Caching](done/prompt-caching/ft_022_provider_prompt_caching.md)
  — implemented and integrated into development; provider cache controls and
  offline validation are in test. Live savings measurement still requires
  protected provider calls; main delivery remains separate.
- [FT-021: Cost-Controlled Model Escalation](done/model-routing/ft_021_cost_controlled_model_escalation.md)
  — implemented and integrated into development with bounded escalation and
  offline validation; live quality/cost evaluation still requires protected
  provider calls. Main delivery remains separate.
- [FT-001: Basic Agent Tools](done/agent-runtime/ft_001_basic_agent_tools.md)
- [FT-002: Base Architecture](done/architecture/ft_002_base_architecture.md)
- [FT-003: Hybrid Sandboxing](done/tools-sandbox/ft_003_adopt_codex_sandboxing.md)
- [FT-004: LLM Integration and Agent Loop](done/agent-runtime/ft_004_llm_integration_and_agent_loop.md)
- [FT-005: Pure Rust Core Migration](done/architecture/ft_005_pure_rust_core_migration.md)
- [FT-006: Skills Management](done/skills-mcp/ft_006_skills_management.md)
- [FT-011: LLM Streaming and TUI](done/interactive/ft_011_llm_streaming_and_tui.md)
- [FT-012: Richer Planner](done/agent-runtime/ft_012_richer_planner.md)
- [FT-013: Advanced Session Memory](done/context-memory/ft_013_advanced_session_memory.md)
- [FT-014: Smart Approval Classifier](done/tools-sandbox/ft_014_smart_approval_classifier.md)
- [FT-015: Subagent Delegation](done/delegation/ft_015_subagent_delegation.md)
- [FT-016: MCP Server Exposure](done/skills-mcp/ft_016_mcp_server_exposure.md)
- [FT-017: Managed Process Supervisor](done/tools-sandbox/ft_017_managed_process_supervisor.md)
- [FT-018: Self-Update Command and Update Availability Notices](done/release-delivery/ft_018_self_update_and_update_notifications.md)
- [FT-019: Codex-Inspired Chat and TUI Interactions](done/interactive/ft_019_codex_inspired_chat_and_tui_interactions.md)
- [FT-020: Protected Non-Linux Production Delegation Authority](done/delegation/ft_020_protected_non_linux_production_delegation_authority.md)

## Current Validation (2026-09-02)

- Local `task verify` passed 1,062 library tests, 86 CLI tests, every integration suite,
  and doctests; the paid live-provider and exact release qualification entrypoints
  remained explicitly gated from the ordinary suite.
- Exact hosted run `33683995100` passed Validate, macOS Tests, and Windows Tests for
  head `c3b88564da4f6f654a8618e4fa544b353ece86f5` at clean merge checkout
  `0479b72ad3d11fd7221632f042736b8489b6443b`.
- The hosted Linux coverage gate passed at 85.87 percent (102,061/118,862). Linux and
  macOS native PTY/redirected smokes and the Windows ConPTY/`TERM=dumb`/redirected smoke
  passed with terminal restoration and bounded execution.
- Exact release qualification passed the credential-free structured planning,
  Responses tool continuation, failure reconciliation, doctor, identity, and stability
  matrix. Binary SHA-256 values were
  `e9b56b4c2b527ab04bd4e40932c83a632ae5bd5931010dee6152012b421e4276`
  (Linux), `e7bbf6ea23d87a3e00b1447fc7880f2c93e6c67a27239f0068bcb599d18fb739`
  (macOS), and
  `e9250200aa0b06188e3e05d062ccd39115eb98311d0dc9b691cfdc5e9a324423`
  (Windows); every report recorded `source_worktree_clean = true`.

## Authoritative Runtime Decisions

- Runtime workload truth is profile-scoped session JSON with structured `PlanStep`
  state, lifecycle events, and audited tool calls, plus profile-scoped durable daemon
  task records. The historical SQLite/global backlog proposal is superseded.
- Shipped v1 MCP client and server transport is stdio. HTTP/SSE and OAuth remain
  future work unless separately specified and implemented.
- Telegram, Slack, and Discord authentication, listeners, and reply delivery live in
  external adapters. nib accepts only their normalized, tool-schema-closed gateway
  payloads.

See [the workspace inventory](../docs/work/inventory.md) for adoption and validation
details.
