//! Pane reading: classifying a captured tmux pane into a state and a
//! permission mode, and taking a reading through the `CommandRunner` seam.
//!
//! Fixtures in `tests/fixtures/pane/` are real Claude Code screens with the
//! conversation text, paths and ids replaced by filler. Every marker line is
//! as captured.

use std::sync::Mutex;
use std::time::Duration;

use botsignal::pane::{
    BranchPattern, CAPTURE_TIMEOUT, Classification, PaneReading, UnreadableReason,
};
use botsignal::routes::VALID_STATES;
use botsignal::tmux::CommandRunner;

fn fixture(name: &str) -> String {
    let path = format!(
        "{}/tests/fixtures/pane/{}.txt",
        env!("CARGO_MANIFEST_DIR"),
        name
    );
    std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("reading {path}: {e}"))
}

/// Classify with the default branch pattern.
fn classify(text: &str) -> Classification {
    botsignal::pane::classify(text, &BranchPattern::default())
}

/// Read a pane with the default branch pattern.
fn read_pane(pane: &str, runner: &dyn CommandRunner) -> PaneReading {
    botsignal::pane::read_pane(pane, runner, &BranchPattern::default())
}

/// The reported state, with `"unrecognised"` standing for no state (PANE-018).
fn state_of(text: &str) -> &'static str {
    classify(text).state.unwrap_or("unrecognised")
}

fn mode_of(text: &str) -> Option<&'static str> {
    classify(text).permission_mode
}

const RULE: &str = "────────────────────────────────────────────────────────────────────";

/// A screen with an input box and a status bar, the shape Claude Code draws
/// when no dialog is open.
fn screen(above_input: &[&str], input: &str, status: &[&str]) -> String {
    let mut lines: Vec<String> = above_input.iter().map(|s| s.to_string()).collect();
    lines.push(String::new());
    lines.push(RULE.into());
    lines.push(format!("❯ {input}"));
    lines.push(RULE.into());
    lines.extend(status.iter().map(|s| s.to_string()));
    lines.join("\n")
}

// ---------------------------------------------------------------------------
// Every fixture reads as the state its name says
// ---------------------------------------------------------------------------

const FIXTURES: &[(&str, &str, Option<&str>)] = &[
    ("active-compacting", "active", Some("auto")),
    ("active-subagent", "active", Some("auto")),
    ("active-thinking", "active", Some("auto")),
    ("active-tool", "active", Some("auto")),
    ("ask-multi", "waiting_for_user", None),
    ("ask-single", "waiting_for_user", None),
    ("idle-compacted", "idle", Some("auto")),
    ("idle-done", "idle", Some("auto")),
    ("idle-fresh", "idle", Some("auto")),
    ("idle-interrupted", "idle", Some("auto")),
    ("idle-renamed", "idle", Some("auto")),
    ("idle-shell-mode", "idle", None),
    ("idle-typing", "idle", Some("auto")),
    ("mode-accept-edits", "idle", Some("acceptEdits")),
    ("mode-auto", "idle", Some("auto")),
    ("mode-bypass", "idle", Some("bypassPermissions")),
    ("mode-default", "idle", Some("default")),
    ("mode-plan", "idle", Some("plan")),
    ("perm-bash", "waiting_for_permission", None),
    ("perm-edit", "waiting_for_permission", None),
    ("perm-plan", "waiting_for_user", None),
];

// @spec PANE-010, PANE-011, PANE-012, PANE-013, PANE-014, PANE-015, PANE-016, PANE-020, PANE-021, PANE-022, PANE-024
#[test]
fn every_fixture_reads_as_its_named_state_mode_and_branch() {
    for (name, state, mode) in FIXTURES {
        let got = classify(&fixture(name));
        assert_eq!(got.state, Some(*state), "state of {name}");
        assert_eq!(got.permission_mode, *mode, "permission mode of {name}");
        // Every screen was captured on `main`; a dialog hides the status line.
        let branch = (!state.starts_with("waiting")).then_some("main");
        assert_eq!(got.branch.as_deref(), branch, "branch of {name}");
    }
}

#[test]
fn the_fixture_table_names_every_capture_in_the_directory() {
    let dir = format!("{}/tests/fixtures/pane", env!("CARGO_MANIFEST_DIR"));
    let mut on_disk: Vec<String> = std::fs::read_dir(&dir)
        .unwrap()
        .filter_map(|e| {
            let name = e.unwrap().file_name().into_string().unwrap();
            name.strip_suffix(".txt").map(str::to_string)
        })
        .collect();
    on_disk.sort();
    let mut listed: Vec<String> = FIXTURES.iter().map(|(n, _, _)| n.to_string()).collect();
    listed.sort();
    assert_eq!(
        on_disk, listed,
        "every fixture file must have a row in FIXTURES"
    );
}

// Relies on session-state § Context and Current State (SESS-002): the values
// a reading reports are session-state's state values.
#[test]
fn every_reported_state_is_a_session_state_value() {
    for (name, _, _) in FIXTURES {
        let state = classify(&fixture(name)).state.unwrap();
        assert!(
            VALID_STATES.contains(&state),
            "{name} reported {state}, not a session state"
        );
    }
}

// ---------------------------------------------------------------------------
// Normalizing the capture
// ---------------------------------------------------------------------------

// @spec PANE-002
#[test]
fn blank_lines_at_the_bottom_do_not_change_the_reading() {
    for name in ["active-tool", "perm-bash", "ask-single", "idle-done"] {
        let base = fixture(name);
        let padded = format!("{base}\n{}", "   \n".repeat(60));
        assert_eq!(
            classify(&padded),
            classify(&base),
            "{name} with blank lines appended"
        );
    }
}

/// A rule line with `esc to interrupt` directly below it, then `after` plain
/// lines, so the rule line is `after + 2` lines from the bottom.
fn rule_then_lines(after: usize) -> String {
    let mut lines = vec![RULE.to_string(), "  esc to interrupt".to_string()];
    lines.extend((0..after).map(|i| format!("plain output line {i}")));
    lines.join("\n")
}

// @spec PANE-002
#[test]
fn only_the_last_forty_lines_are_classified() {
    // Rule line exactly 40 lines from the bottom: inside the window.
    assert_eq!(state_of(&rule_then_lines(38)), "active");
    // Rule line 41 lines from the bottom: outside it, so nothing marks the
    // screen.
    assert_eq!(state_of(&rule_then_lines(39)), "unrecognised");
}

// @spec PANE-002
#[test]
fn trailing_whitespace_does_not_hide_a_rule_line() {
    let text = screen(
        &["✽ Baking… (3s)"],
        "",
        &["  ⏵⏵ auto mode on (shift+tab to cycle)"],
    )
    .replace(RULE, &format!("{RULE}      "));
    assert_eq!(state_of(&text), "active");
    assert_eq!(mode_of(&text), Some("auto"));
}

// ---------------------------------------------------------------------------
// Landmarks
// ---------------------------------------------------------------------------

// @spec PANE-006
#[test]
fn an_indented_rule_line_counts_and_a_blank_line_does_not() {
    // Indented rules still mark the bottom region.
    let indented =
        screen(&["done"], "", &["  esc to interrupt"]).replace(RULE, &format!("   {RULE}"));
    assert_eq!(state_of(&indented), "active");

    // A blank line between the status bar lines is not a rule line, so the
    // bottom region still holds `esc to interrupt`.
    let with_blank = screen(&["done"], "", &["", "  esc to interrupt"]);
    assert_eq!(state_of(&with_blank), "active");
}

// @spec PANE-006
#[test]
fn a_labelled_input_box_border_is_a_rule_line() {
    // After `/rename`, the input box's top border carries the session name.
    assert_eq!(state_of(&fixture("idle-renamed")), "idle");
    let working = screen(
        &["✽ Baking… (3s)"],
        "",
        &["  ⏵⏵ auto mode on (shift+tab to cycle)"],
    )
    .replacen(RULE, "──────────────────────────────── my-session ─", 1);
    assert_eq!(state_of(&working), "active");

    // Lines that only resemble a labelled border are not rule lines.
    for not_a_rule in [
        "── x ─",
        "──── label",
        "label ────",
        "────  ─",
        "──── a ─ b ─",
    ] {
        // Taken for a rule line, it would hide the spinner paragraph below it.
        let text = [not_a_rule, "", "✽ Baking… (3s)"].join("\n");
        assert_eq!(
            state_of(&text),
            "active",
            "{not_a_rule:?} was taken for a rule line"
        );
    }
}

// @spec PANE-007
#[test]
fn text_above_the_last_rule_line_is_not_the_bottom_region() {
    // `esc to interrupt` in old output above the input box does not count.
    let text = screen(
        &["  esc to interrupt", "", "⏺ All done."],
        "",
        &["  ⏵⏵ auto mode on (shift+tab to cycle)"],
    );
    assert_eq!(state_of(&text), "idle");
}

// @spec PANE-008
#[test]
fn the_latest_block_is_the_paragraph_directly_above_the_input_box() {
    let spinner_latest = screen(&["⏺ Earlier reply.", "", "✻ Pondering… (2s)"], "", &[]);
    assert_eq!(state_of(&spinner_latest), "active");

    // A spinner line in an earlier paragraph is not the latest block.
    let spinner_earlier = screen(&["✻ Pondering… (2s)", "", "⏺ Finished reply."], "", &[]);
    assert_eq!(state_of(&spinner_earlier), "idle");
}

// @spec PANE-008
#[test]
fn with_one_rule_line_the_latest_block_is_above_it() {
    let text = [
        "⏺ Earlier reply.",
        "",
        "✢ Thinking… (1s)",
        "",
        RULE,
        "  something below the rule",
    ]
    .join("\n");
    assert_eq!(state_of(&text), "active");
}

// @spec PANE-008
#[test]
fn with_no_rule_line_the_latest_block_is_the_windows_last_paragraph() {
    let text = ["⏺ Earlier reply.", "", "✳ Wandering… (4s)"].join("\n");
    assert_eq!(state_of(&text), "active");
}

// @spec PANE-009
#[test]
fn matching_is_case_sensitive() {
    let wrong_case = screen(&["done"], "", &["  Esc To Interrupt"]);
    assert_eq!(state_of(&wrong_case), "idle");

    let mode_wrong_case = screen(&["done"], "", &["  ⏵⏵ Auto Mode On"]);
    assert_eq!(mode_of(&mode_wrong_case), None);
}

// ---------------------------------------------------------------------------
// Waiting
// ---------------------------------------------------------------------------

// @spec PANE-010
#[test]
fn a_question_menu_reads_waiting_for_user() {
    assert_eq!(state_of(&fixture("ask-single")), "waiting_for_user");
    assert_eq!(state_of(&fixture("ask-multi")), "waiting_for_user");
}

// @spec PANE-011
#[test]
fn plan_approval_reads_waiting_for_user() {
    assert_eq!(state_of(&fixture("perm-plan")), "waiting_for_user");
}

// @spec PANE-012
#[test]
fn a_permission_dialog_reads_waiting_for_permission() {
    assert_eq!(state_of(&fixture("perm-bash")), "waiting_for_permission");
    assert_eq!(state_of(&fixture("perm-edit")), "waiting_for_permission");
}

// @spec PANE-012
#[test]
fn a_question_in_earlier_output_does_not_make_a_dialog() {
    // "Do you want to continue?" in prose above the rule, with a footer that
    // ends in `esc to cancel`, is not a permission dialog: the question is
    // not in the bottom region.
    let text = [
        "⏺ Do you want to continue?",
        "",
        RULE,
        " Pick a model",
        " ❯ 1. Opus",
        "   2. Sonnet",
        "",
        " ↑/↓ to choose · esc to cancel",
    ]
    .join("\n");
    assert_eq!(state_of(&text), "unrecognised");
}

// @spec PANE-012
#[test]
fn a_permission_question_wrapped_over_lines_still_matches() {
    let dialog = |question: &[&str]| {
        let mut lines = vec![RULE, " Create file"];
        lines.extend_from_slice(question);
        lines.extend_from_slice(&[" ❯ 1. Yes", "   2. No", "", " esc to cancel · tab to amend"]);
        lines.join("\n")
    };
    let wrapped = dialog(&[
        " Do you want to create some/fairly/long/path/to/a_module_",
        " name.rs?",
    ]);
    assert_eq!(state_of(&wrapped), "waiting_for_permission");

    // The question has to end before the options start.
    let cut_off = dialog(&[" Do you want to create some/fairly/long/path/to/a_module_"]);
    assert_ne!(state_of(&cut_off), "waiting_for_permission");
    // A blank line ends it too.
    let broken = dialog(&[" Do you want to create a_module_", "", " name.rs?"]);
    assert_ne!(state_of(&broken), "waiting_for_permission");
}

// @spec PANE-007, PANE-016
#[test]
fn a_shell_mode_prompt_is_an_input_box() {
    assert_eq!(state_of(&fixture("idle-shell-mode")), "idle");
}

// @spec PANE-007, PANE-018
#[test]
fn an_old_input_box_above_an_unknown_dialog_is_not_the_input_box() {
    // Claude was restarted in the same pane: the previous session's box and
    // status bar are still on screen when the new session opens a dialog
    // with one rule line and a footer the rules don't know.
    let text = [
        "⏺ Earlier reply.",
        "",
        RULE,
        "❯ ",
        RULE,
        "  ⏵⏵ auto mode on (shift+tab to cycle)",
        "",
        "$ claude",
        "",
        RULE,
        " Pick a theme",
        " ❯ 1. Dark",
        "   2. Light",
        "",
        " ↑/↓ to choose · enter to confirm",
    ]
    .join("\n");
    assert_eq!(state_of(&text), "unrecognised");
}

// @spec PANE-008
#[test]
fn without_an_input_box_the_latest_block_is_above_the_last_rule_line() {
    let text = [
        RULE,
        "❯ ",
        RULE,
        "",
        "✽ Baking… (3s)",
        "",
        RULE,
        " some panel",
    ]
    .join("\n");
    assert_eq!(state_of(&text), "active");
}

// @spec PANE-018
#[test]
fn a_dialog_taller_than_the_window_is_unrecognised() {
    // The dialog's rule line has scrolled out of the window, so there is no
    // bottom region and no input box.
    let mut lines: Vec<String> = (0..45).map(|i| format!("+ diff line {i}")).collect();
    lines.extend([
        " Do you want to make this edit to main.rs?".to_string(),
        " ❯ 1. Yes".to_string(),
        "   2. No".to_string(),
        "".to_string(),
        " Esc to cancel · Tab to amend".to_string(),
    ]);
    let text = lines.join("\n").replace("Esc to cancel", "esc to cancel");
    assert_eq!(state_of(&text), "unrecognised");
}

// @spec PANE-016, PANE-018
#[test]
fn a_screen_that_is_not_claude_codes_is_unrecognised() {
    // An external editor opened from a prompt: no input box, no markers.
    let editor = ["~", "~", "\"plan.md\" 12L, 340B", "-- INSERT --"].join("\n");
    assert_eq!(state_of(&editor), "unrecognised");
    assert_eq!(classify(&editor).state, None);
}

// @spec PANE-018
#[test]
fn an_unrecognized_esc_to_cancel_dialog_is_unrecognised() {
    let text = [
        RULE,
        " Select a session to resume",
        " ❯ 1. yesterday",
        "   2. last week",
        "",
        " ↑/↓ to choose · esc to cancel",
    ]
    .join("\n");
    assert_eq!(state_of(&text), "unrecognised");
}

// ---------------------------------------------------------------------------
// Active
// ---------------------------------------------------------------------------

// @spec PANE-013
#[test]
fn esc_to_interrupt_in_the_status_bar_reads_active() {
    // No spinner line: only the status bar says Claude is working.
    let text = screen(
        &["⏺ Reply in progress."],
        "",
        &["  ⏵⏵ auto mode on (shift+tab to cycle) · esc to interrupt"],
    );
    assert_eq!(state_of(&text), "active");
}

// @spec PANE-014
#[test]
fn a_spinner_line_reads_active_without_esc_to_interrupt() {
    for line in [
        "· Fermenting… (10s · ↓ 656 tokens · thinking)",
        "✽ Baking… (16s · ↓ 80 tokens)",
        "✶ Compacting conversation… (1s)",
        "✻  Thinking… (2s)",
        "  ✢ Moseying…",
    ] {
        let text = screen(
            &["⏺ Earlier.", "", line, "  ⎿  Tip: something"],
            "",
            &["  ⏵⏵ auto mode on (shift+tab to cycle)"],
        );
        assert_eq!(state_of(&text), "active", "spinner line {line:?}");
    }
}

// @spec PANE-014
#[test]
fn lines_that_only_look_like_a_spinner_do_not_read_active() {
    for line in [
        "✻ Brewed for 1m 47s · done 6:48 PM",
        "✻ Thinking... (2s)",
        "Thinking… (2s)",
        "✻ …",
    ] {
        let text = screen(
            &["⏺ Earlier.", "", line],
            "",
            &["  ⏵⏵ auto mode on (shift+tab to cycle)"],
        );
        assert_eq!(state_of(&text), "idle", "line {line:?}");
    }
}

// @spec PANE-015
#[test]
fn a_background_agent_line_reads_active() {
    assert_eq!(state_of(&fixture("active-subagent")), "active");

    let text = screen(
        &[
            "⏺ Started two agents.",
            "",
            "✻ Waiting for 2 background agents to finish",
        ],
        "",
        &[],
    );
    assert_eq!(state_of(&text), "active");
}

// ---------------------------------------------------------------------------
// Idle and the input box
// ---------------------------------------------------------------------------

// @spec PANE-016
#[test]
fn a_screen_with_no_marker_reads_idle() {
    for name in [
        "idle-fresh",
        "idle-done",
        "idle-interrupted",
        "idle-compacted",
    ] {
        assert_eq!(state_of(&fixture(name)), "idle", "{name}");
    }
}

// @spec PANE-017
#[test]
fn input_box_text_does_not_change_the_state() {
    assert_eq!(state_of(&fixture("idle-typing")), "idle");

    for typed in [
        "esc to interrupt",
        "Do you want to proceed?",
        "✻ Pondering… (2s)",
        "enter to select · esc to cancel",
    ] {
        let text = screen(
            &["⏺ All done."],
            typed,
            &["  ⏵⏵ auto mode on (shift+tab to cycle)"],
        );
        assert_eq!(state_of(&text), "idle", "typed {typed:?}");
    }
}

// ---------------------------------------------------------------------------
// Permission mode
// ---------------------------------------------------------------------------

// @spec PANE-020
#[test]
fn the_status_bar_phrase_maps_to_the_hook_permission_mode() {
    for (phrase, mode) in [
        ("⏸ manual mode on", "default"),
        ("⏵⏵ accept edits on (shift+tab to cycle)", "acceptEdits"),
        ("⏸ plan mode on (shift+tab to cycle)", "plan"),
        ("⏵⏵ auto mode on (shift+tab to cycle)", "auto"),
        (
            "⏵⏵ bypass permissions on (shift+tab to cycle) · ← for agents",
            "bypassPermissions",
        ),
    ] {
        let text = screen(&["done"], "", &[&format!("  {phrase}")]);
        assert_eq!(mode_of(&text), Some(mode), "phrase {phrase:?}");
    }
}

// @spec PANE-020
#[test]
fn the_lowest_mode_phrase_wins() {
    let text = screen(&["done"], "", &["  ⏸ plan mode on", "  ⏵⏵ auto mode on"]);
    assert_eq!(mode_of(&text), Some("auto"));
}

// @spec PANE-021
#[test]
fn no_mode_when_a_dialog_hides_the_status_bar() {
    for name in [
        "perm-bash",
        "perm-edit",
        "perm-plan",
        "ask-single",
        "ask-multi",
    ] {
        assert_eq!(mode_of(&fixture(name)), None, "{name}");
    }
    let no_rule = "just some output\nand more";
    assert_eq!(mode_of(no_rule), None);
}

// ---------------------------------------------------------------------------
// Git branch from the status line
// ---------------------------------------------------------------------------

const MODE_LINE: &str = "  ⏵⏵ auto mode on (shift+tab to cycle)";

/// The branch read from an idle screen with these rows below the input box.
fn branch_with(pattern: &BranchPattern, status: &[&str]) -> Option<String> {
    botsignal::pane::classify(&screen(&["done"], "", status), pattern).branch
}

fn branch_of(status: &[&str]) -> Option<String> {
    branch_with(&BranchPattern::default(), status)
}

/// The pattern the daemon uses when its settings file holds `settings`.
fn pattern_from(settings: &str) -> BranchPattern {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("settings.toml");
    std::fs::write(&path, settings).unwrap();
    BranchPattern::load(&path)
}

// @spec PANE-025
#[test]
fn every_default_symbol_marks_a_branch() {
    for symbol in ['\u{E0A0}', '\u{E725}', '\u{F418}', '\u{F126}', '\u{2387}'] {
        for space in [" ", "   ", "\u{A0}"] {
            let line = format!("  ~/code on {symbol}{space}feat/new-thing | Opus");
            assert_eq!(
                branch_of(&[&line, MODE_LINE]).as_deref(),
                Some("feat/new-thing"),
                "{line:?}"
            );
        }
    }
}

// @spec PANE-024, PANE-025
#[test]
fn a_name_needs_a_symbol_and_whitespace_before_it() {
    assert_eq!(branch_of(&["  main | Opus", MODE_LINE]), None);
    assert_eq!(branch_of(&["  \u{E0A0}main", MODE_LINE]), None);
    assert_eq!(branch_of(&["  \u{E0A0} ", MODE_LINE]), None);
}

// @spec PANE-025
#[test]
fn a_name_ends_at_a_character_git_forbids_in_branch_names() {
    for (shown, name) in [
        ("main*", "main"),
        ("main~1", "main"),
        ("main:x", "main"),
        ("fix(api)-login", "fix(api)-login"),
        ("main)", "main)"),
    ] {
        let line = format!("  \u{E0A0} {shown}");
        assert_eq!(branch_of(&[&line]).as_deref(), Some(name), "{shown}");
    }
}

// @spec PANE-022
#[test]
fn the_topmost_then_leftmost_match_decides() {
    let rows = [
        "  no branch here",
        "  \u{E0A0} first | \u{E0A0} second",
        MODE_LINE,
        "  ◯ general-purpose  \u{E0A0} third",
    ];
    assert_eq!(branch_of(&rows).as_deref(), Some("first"));
}

// @spec PANE-022
#[test]
fn a_match_does_not_span_lines() {
    assert_eq!(branch_of(&["  on \u{E0A0}", "  main"]), None);
}

// @spec PANE-023
#[test]
fn a_name_cut_short_is_not_reported_and_no_later_match_is_tried() {
    assert_eq!(branch_of(&["  \u{E0A0} feat/new-th…", MODE_LINE]), None);
    assert_eq!(branch_of(&["  \u{E0A0} …", MODE_LINE]), None);
    assert_eq!(
        branch_of(&["  \u{E0A0} feat…", "  \u{E0A0} other"]),
        None,
        "a later match says nothing about the first"
    );
    let stops_early = pattern_from(r"branch_pattern = 'on ([\w/-]+)'");
    assert_eq!(branch_with(&stops_early, &["  on feat/new-th…"]), None);
    assert_eq!(
        branch_with(&stops_early, &["  on feat/new …"]).as_deref(),
        Some("feat/new"),
        "only what follows directly cuts the name"
    );
}

// @spec PANE-022, PANE-024
#[test]
fn text_in_a_dialog_or_the_conversation_is_not_a_branch() {
    let dialog = fixture("perm-bash").replace("touch /tmp/bs-test", "echo \u{E0A0} fake");
    assert!(dialog.contains('\u{E0A0}'));
    assert_eq!(classify(&dialog).branch, None);
    assert_eq!(classify("\u{E0A0} fake").branch, None, "no input box");
    let above = screen(&["\u{E0A0} fake"], "\u{E0A0} typed", &[MODE_LINE]);
    assert_eq!(classify(&above).branch, None);
}

// Relies on settings § Schema and loading (CFG-005): the pattern is read from
// the `branch_pattern` key.
// @spec PANE-026
#[test]
fn a_configured_pattern_replaces_the_default() {
    let custom = pattern_from(r"branch_pattern = 'git:\(([^)]+)\)'");
    let line = "  \u{E0A0} default-shape git:(feat/custom)";
    assert_eq!(
        branch_with(&custom, &[line]).as_deref(),
        Some("feat/custom")
    );
    assert_eq!(branch_with(&custom, &["  \u{E0A0} main"]), None);
}

// The pattern the README gives for a bracket or separator touching the name.
// @spec PANE-026
#[test]
fn the_readme_pattern_ends_a_name_at_a_bracket_or_separator() {
    let custom = pattern_from(r"branch_pattern = '⎇ ([^\s)|]+)'");
    for line in ["  (⎇ main)", "  ⎇ main|Opus"] {
        assert_eq!(branch_with(&custom, &[line]).as_deref(), Some("main"));
    }
}

// @spec PANE-024
#[test]
fn an_empty_or_unused_capture_group_reports_no_branch() {
    let empty = pattern_from("branch_pattern = 'on (x*)'");
    assert_eq!(branch_with(&empty, &["  on main"]), None);
    let unused = pattern_from("branch_pattern = 'detached|on (x+)'");
    assert_eq!(branch_with(&unused, &["  detached"]), None);
}

// @spec PANE-025, PANE-027
#[test]
fn an_absent_empty_or_unusable_setting_leaves_the_default() {
    for settings in [
        "",
        "branch_pattern = ''",
        "branch_pattern = '('",
        "branch_pattern = 'no group'",
        "branch_pattern = '(?<=on )(x)'",
    ] {
        let pattern = pattern_from(settings);
        assert_eq!(
            branch_with(&pattern, &["  \u{E0A0} main"]).as_deref(),
            Some("main"),
            "{settings}"
        );
    }
}

// ---------------------------------------------------------------------------
// Taking a reading through the CommandRunner seam
// ---------------------------------------------------------------------------

/// What the fake runner returns for `run_with_output_timeout`.
enum Reply {
    Output { code: i32, stdout: String },
    Error(std::io::ErrorKind),
}

struct FakeRunner {
    reply: Reply,
    calls: Mutex<Vec<(String, Vec<String>, Duration)>>,
}

impl FakeRunner {
    fn new(reply: Reply) -> Self {
        Self {
            reply,
            calls: Mutex::new(Vec::new()),
        }
    }
}

fn exit_status(code: i32) -> std::process::ExitStatus {
    use std::os::unix::process::ExitStatusExt;
    std::process::ExitStatus::from_raw(code << 8)
}

impl CommandRunner for FakeRunner {
    fn run(&self, _program: &str, _args: &[&str]) -> Result<(), std::io::Error> {
        panic!("pane reading must use run_with_output_timeout");
    }

    fn run_with_output(
        &self,
        _program: &str,
        _args: &[&str],
    ) -> Result<std::process::Output, std::io::Error> {
        panic!("pane reading must use run_with_output_timeout");
    }

    fn run_with_output_timeout(
        &self,
        program: &str,
        args: &[&str],
        timeout: Duration,
    ) -> Result<std::process::Output, std::io::Error> {
        self.calls.lock().unwrap().push((
            program.to_string(),
            args.iter().map(|a| a.to_string()).collect(),
            timeout,
        ));
        match &self.reply {
            Reply::Output { code, stdout } => Ok(std::process::Output {
                status: exit_status(*code),
                stdout: stdout.clone().into_bytes(),
                stderr: Vec::new(),
            }),
            Reply::Error(kind) => Err(std::io::Error::from(*kind)),
        }
    }
}

// @spec PANE-001
#[test]
fn a_reading_captures_the_visible_screen_with_a_one_second_timeout() {
    let runner = FakeRunner::new(Reply::Output {
        code: 0,
        stdout: fixture("active-tool"),
    });
    let reading = read_pane("%42", &runner);

    let calls = runner.calls.lock().unwrap();
    assert_eq!(calls.len(), 1);
    let (program, args, timeout) = &calls[0];
    assert_eq!(program, "tmux");
    assert_eq!(args, &["capture-pane", "-p", "-J", "-t", "%42"]);
    assert_eq!(*timeout, Duration::from_secs(1));
    assert_eq!(CAPTURE_TIMEOUT, Duration::from_secs(1));

    assert_eq!(
        reading,
        PaneReading::Readable(Classification {
            state: Some("active"),
            permission_mode: Some("auto"),
            branch: Some("main".into()),
        })
    );
}

// @spec PANE-003
#[test]
fn a_capture_that_exits_non_zero_is_unreadable() {
    let runner = FakeRunner::new(Reply::Output {
        code: 1,
        stdout: fixture("active-tool"),
    });
    assert_eq!(
        read_pane("%42", &runner),
        PaneReading::Unreadable(UnreadableReason::ExitedNonZero)
    );
}

// @spec PANE-003
#[test]
fn a_capture_that_cannot_start_is_unreadable() {
    let runner = FakeRunner::new(Reply::Error(std::io::ErrorKind::NotFound));
    assert_eq!(
        read_pane("%42", &runner),
        PaneReading::Unreadable(UnreadableReason::CaptureFailed)
    );
}

// @spec PANE-003, PANE-005
#[test]
fn an_invalid_pane_id_is_unreadable_without_running_tmux() {
    for bad in ["", "%", "42", "%4a", "main:1", "%1;ls", "-t"] {
        let runner = FakeRunner::new(Reply::Output {
            code: 0,
            stdout: fixture("active-tool"),
        });
        assert_eq!(
            read_pane(bad, &runner),
            PaneReading::Unreadable(UnreadableReason::InvalidPaneId),
            "pane id {bad:?}"
        );
        assert!(
            runner.calls.lock().unwrap().is_empty(),
            "ran tmux for {bad:?}"
        );
    }
}

// @spec PANE-004, PANE-005
#[test]
fn a_capture_that_times_out_is_unreadable_with_no_state_mode_or_branch() {
    let runner = FakeRunner::new(Reply::Error(std::io::ErrorKind::TimedOut));
    let reading = read_pane("%42", &runner);
    assert_eq!(reading, PaneReading::Unreadable(UnreadableReason::TimedOut));
    assert_eq!(reading.state(), None);
    assert_eq!(reading.permission_mode(), None);
    assert_eq!(reading.branch(), None);
}
