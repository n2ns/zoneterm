use super::*;
use alacritty_terminal::index::{Column, Line};

fn screen(lines: &[&str]) -> Grid<Cell> {
    let mut grid: Grid<Cell> = Grid::new(lines.len(), 80, 0);
    for (row, line) in lines.iter().enumerate() {
        for (column, c) in line.chars().enumerate() {
            grid[Line(row as i32)][Column(column)].c = c;
        }
    }
    grid
}

#[test]
fn only_the_selected_adapter_interprets_its_custom_footer() {
    let spinner = screen(&["⠋ Working", "────────"]);
    let shortcuts = screen(&["esc to cancel   auto"]);
    for agent in Agent::ALL {
        assert_eq!(
            agent.footer(&spinner),
            (agent == Agent::Pi).then_some(Status::Running),
            "{agent:?}"
        );
        assert_eq!(
            agent.footer(&shortcuts),
            (agent == Agent::Antigravity).then_some(Status::Running),
            "{agent:?}"
        );
    }
}

#[test]
fn status_titles_are_scoped_to_the_current_client() {
    for foreground in Agent::ALL {
        for source in Agent::ALL {
            for label in [source.command(), source.label()] {
                let mut activity = Activity::default();
                activity.foreground(Some(foreground));
                if source != foreground {
                    let stale = Event::Title(format!("⠙ {label} · Working"));
                    assert_eq!(activity.event(&stale), None);
                    assert_eq!(activity.current(), Status::Idle);
                }
                activity.input(b"\r");
                if source != foreground {
                    activity.event(&Event::Title(format!("⠙ {label}")));
                    activity.event(&Event::Title(label.into()));
                    // Enter alone starts no turn.
                    assert_eq!(
                        activity.current(),
                        Status::Idle,
                        "{label} -> {foreground:?}"
                    );
                }
                activity.event(&Event::Title("⠋ Working".into()));
                if source != foreground {
                    assert_eq!(activity.event(&Event::Title(label.into())), None);
                    assert_eq!(activity.current(), Status::Running);
                }
                let title = Event::Title(format!("{label}: Done"));
                assert_eq!(activity.event(&title), None);
                assert_eq!(
                    activity.current(),
                    if source == foreground {
                        Status::Done
                    } else {
                        Status::Running
                    },
                    "{label} -> {foreground:?}"
                );
            }
        }
    }
}

#[test]
fn codex_thread_changes_are_isolated_from_turn_status() {
    let mut terminal = Activity::default();
    terminal.report("codex", "owner", "first");
    terminal.report("codex", "running", "");
    terminal.report("codex", "thread", "second");
    assert_eq!(terminal.session_id(), Some("second"));
    assert_eq!(terminal.current(), Status::Running);
    terminal.report("codex", "thread", "");
    assert_eq!(terminal.session_id(), None);
    assert_eq!(terminal.current(), Status::Running);
    terminal.foreground(Some(Agent::Claude));
    assert!(!terminal.report("codex", "thread", "late"));
    assert_eq!(terminal.agent(), Some(Agent::Claude));
    assert_eq!(terminal.session_id(), None);
}

fn pi_id(value: u128) -> SessionId {
    SessionId::parse(Agent::Pi, &uuid::Uuid::from_u128(value).to_string()).unwrap()
}

#[test]
fn transient_and_unsigned_owners_cannot_inherit_a_signature() {
    let mut a = Activity::default();
    let first = pi_id(7);
    let second = pi_id(8);
    a.foreground(Some(Agent::Pi));
    a.signed_event(Agent::Pi, Reported::Running, first.as_str());
    assert_eq!(a.signed_id(), Some(&first));
    a.signed_event(Agent::Pi, Reported::Start, "draft");
    let owner = a.input_owner();
    assert_eq!(a.session_id(), Some("draft"));
    assert!(a.thread().is_none() && a.signed_id().is_none());
    a.report("pi", "running", "other");
    assert!(owner != a.input_owner());
    a.report("pi", "running", second.as_str());
    a.signed_event(Agent::Pi, Reported::Done, first.as_str());
    assert_eq!(a.thread(), Some(&second));
    assert!(a.signed_id().is_none());
    a.signed_event(Agent::Pi, Reported::Done, second.as_str());
    assert_eq!(a.signed_id(), Some(&second));
}

#[test]
fn signed_turn_requires_confirmation_before_releasing_a_draft() {
    let mut a = Activity::default();
    let agent = Agent::OpenCode;
    let id = SessionId::parse(agent, "ses_012345abcdefABCxyz01234567").unwrap();
    a.foreground(Some(agent));
    a.signed_event(agent, Reported::Route, id.as_str());
    a.signed_event(agent, Reported::Done, id.as_str());
    a.input(b"@file");
    a.input(b"\r");
    assert!(!a.completed(agent, &id));
    a.signed_event(agent, Reported::Running, id.as_str());
    a.signed_event(agent, Reported::Done, id.as_str());
    assert!(a.completed(agent, &id));
    a.input(b"first");
    a.input(b"\r");
    a.input(b"next");
    a.signed_event(agent, Reported::Running, id.as_str());
    a.signed_event(agent, Reported::Done, id.as_str());
    assert!(!a.completed(agent, &id));
}

#[test]
fn unsent_draft_prevents_sleep_even_if_completion_arrives_later() {
    let mut a = Activity::default();
    let id = pi_id(7);
    let thread = id.as_str();
    a.foreground(Some(Agent::Pi));
    assert!(a.report("pi", "running", thread));
    a.input(b"draft");
    assert!(a.report("pi", "done", thread));
    assert!(!a.completed(Agent::Pi, &id));
    a.input(b"\r");
    a.report("pi", "running", thread);
    a.report("pi", "done", thread);
    assert!(a.completed(Agent::Pi, &id));
    assert!(!a.completed(Agent::Pi, &pi_id(8)));
    a.input(b"\x1b[200~draft\x1b[201~");
    assert!(!a.completed(Agent::Pi, &id));
}

#[test]
fn authoritative_turns_ignore_stale_grid_titles_and_other_sessions() {
    let mut a = Activity::default();
    a.foreground(Some(Agent::Pi));
    assert!(a.report("pi", "start", "old"));
    assert!(a.report("pi", "running", "new"));
    assert!(!a.report("pi", "done", "old"));
    assert!(!a.report("claude", "done", "new"));
    a.event(&Event::Title("Pi · Done".into()));
    assert_eq!(a.status(&screen(&["error: old output"])), Status::Running);
    assert!(a.report("pi", "done", "new"));
    a.event(&Event::Bell);
    assert_eq!(a.status(&screen(&["⠙ Working"])), Status::Done);
    assert!(a.input(b"x"));
    assert_eq!(a.current(), Status::Idle);
    a.report("pi", "running", "new");
    assert!(a.report("pi", "clear", "new"));
    assert_eq!(a.current(), Status::Idle);
    assert!(a.report("shell", "end", ""));
    assert!(a.session_id.is_none() && a.agent().is_none());
    assert!(!a.report("pi", "done", "new"));
}

#[test]
fn startup_confirmation_is_not_a_submission() {
    let mut a = Activity::default();
    a.foreground(Some(Agent::Codex));
    a.report("codex", "waiting", "");
    a.input(b"\r");
    assert!(!a.submitted);
    a.report("codex", "clear", "");
    a.report("codex", "idle", "");
    assert_eq!(a.current(), Status::Idle);

    a.input(b"\r");
    a.report("codex", "running", "");
    a.report("codex", "waiting", "");
    a.input(b"\r");
    a.report("codex", "clear", "");
    assert_eq!(a.current(), Status::Running);
    a.report("codex", "running", "");
    a.report("codex", "done", "");
    assert_eq!(a.current(), Status::Done);
}

#[test]
fn approval_preserves_an_existing_draft_but_does_not_create_one() {
    let id = pi_id(7);
    let thread = id.as_str();
    for draft in [false, true] {
        let mut a = Activity::default();
        a.foreground(Some(Agent::Pi));
        a.report("pi", "running", thread);
        if draft {
            a.input(b"next turn");
        }
        a.report("pi", "waiting", thread);
        a.input(b"\r");
        a.report("pi", "running", thread);
        a.report("pi", "done", thread);
        assert_eq!(a.completed(Agent::Pi, &id), !draft);
    }
}

fn after_approval_clear(agent: &str, draft: bool) -> Activity {
    let mut a = Activity::default();
    a.foreground(Agent::from_command(agent));
    a.input(b"\r");
    a.report(agent, "running", "");
    if draft {
        a.input(b"next turn");
    }
    a.report(agent, "waiting", "");
    a.input(b"\r");
    a.report(agent, "clear", "");
    assert_eq!(a.current(), Status::Running);
    a
}

#[test]
fn cleared_approval_preserves_footer_fallback_and_ignores_late_idle() {
    for agent in ["codex", "agy"] {
        let mut a = after_approval_clear(agent, false);
        assert_eq!(a.status(&screen(&["API Error: 403"])), Status::Failed);
        assert!(!a.report(agent, "idle", ""));
        assert_eq!(a.current(), Status::Failed);
        a.input(b"\r");
        assert!(!a.report(agent, "idle", ""));
        assert_eq!(a.current(), Status::Failed);
        a.report(agent, "running", "");
        assert_eq!(a.current(), Status::Running);
    }
}

#[test]
fn cleared_approval_can_return_to_idle_or_resume_without_losing_a_draft() {
    for agent in ["codex", "agy"] {
        for resume in [false, true] {
            let mut a = after_approval_clear(agent, true);
            if resume {
                a.report(agent, "running", "");
                a.report(agent, "done", "");
                assert_eq!(a.current(), Status::Done, "{agent}");
            } else {
                a.report(agent, "idle", "");
                assert_eq!(a.current(), Status::Idle, "{agent}");
            }
            assert!(!a.submitted && a.draft_input);
        }
    }
}

#[test]
fn claude_question_stays_with_its_signed_wait() {
    let mut a = Activity::default();
    let id = uuid::Uuid::from_u128(5).to_string();
    let other = uuid::Uuid::from_u128(6).to_string();
    a.foreground(Some(Agent::Claude));
    a.signed_event(Agent::Claude, Reported::Start, &id);
    a.signed_event(Agent::Claude, Reported::Waiting, &format!("{id};5Lit5paH"));
    assert_eq!(a.current(), Status::Waiting);
    assert_eq!(a.reply_preview().as_deref(), Some("中文"));
    a.signed_event(Agent::Claude, Reported::Waiting, &format!("{other};WA=="));
    assert_eq!(a.reply_preview().as_deref(), Some("中文"));
    a.signed_event(Agent::Claude, Reported::Waiting, &id);
    assert!(a.reply_preview().is_none());
    a.signed_event(Agent::Claude, Reported::Waiting, &format!("{id};WA=="));
    a.signed_event(Agent::Claude, Reported::Done, &id);
    assert!(a.reply_preview().is_none());
    a.signed_event(Agent::Claude, Reported::Done, &format!("{id};WA=="));
    a.input(b"\r");
    a.event(&Event::Title("Claude Code · Waiting for input".into()));
    assert_eq!(a.current(), Status::Waiting);
    assert!(a.reply_preview().is_none());
}

#[test]
fn claude_enter_waits_for_the_submit_hook() {
    let prompt = screen(&["❯ ", "? for shortcuts"]);
    let mut a = Activity::default();
    a.foreground(Some(Agent::Claude));
    a.report("claude", "start", &uuid::Uuid::from_u128(5).to_string());
    assert_eq!(a.status(&prompt), Status::Idle);
    a.input(b"\r");
    for _ in 0..100 {
        a.status(&prompt);
    }
    assert_eq!(a.status(&prompt), Status::Idle);
    let id = uuid::Uuid::from_u128(5).to_string();
    a.input(b"\r");
    a.report("claude", "running", &id);
    assert_eq!(a.status(&prompt), Status::Running);
    a.report("claude", "done", &id);
    assert_eq!(a.status(&prompt), Status::Done);
    a.input(b"\r");
    assert_eq!(a.status(&prompt), Status::Done);
}

#[test]
fn an_empty_enter_starts_no_turn_in_any_client() {
    let prompt = screen(&["› Ask anything", "? for shortcuts"]);
    for agent in [Agent::Codex, Agent::Pi, Agent::Antigravity] {
        let id = uuid::Uuid::from_u128(5).to_string();
        let name = agent.command();
        let mut a = Activity::default();
        a.foreground(Some(agent));
        a.report(name, "idle", &id);
        a.status(&prompt);
        a.input(b"\r");
        a.report(name, "idle", &id);
        assert_eq!(a.status(&prompt), Status::Idle, "{agent:?}");
        a.report(name, "running", &id);
        a.report(name, "done", &id);
        a.input(b"\r");
        assert_eq!(a.status(&prompt), Status::Done, "{agent:?}");
    }
}

#[test]
fn enter_does_not_report_old_text_above_the_prompt() {
    let id = uuid::Uuid::from_u128(5).to_string();
    for line in ["■ Conversation interrupted", "─ Worked for 3s"] {
        let prompt = screen(&[line, "› Ask anything", "? for shortcuts"]);
        let busy = screen(&["• Working (esc to interrupt)", "› Ask anything"]);
        let mut a = Activity::default();
        a.foreground(Some(Agent::Codex));
        a.report("codex", "running", &id);
        a.report("codex", "idle", &id);
        assert_eq!(a.status(&prompt), Status::Idle);
        a.input(b"\r");
        assert_eq!(a.status(&prompt), Status::Idle, "{line}");
        assert_eq!(a.status(&prompt), Status::Idle, "{line}");
        // The footer still reports a turn whose native event was lost, and its result.
        assert_eq!(a.status(&busy), Status::Running);
        assert_ne!(a.status(&prompt), Status::Running);
    }
}

const APPROVAL: [&str; 6] = [
    "──────────",
    "Bash command",
    "Do you want to proceed?",
    "❯ 1. Yes",
    "  2. No",
    "tab to amend · esc to cancel",
];

#[test]
fn claude_runs_again_as_soon_as_an_approval_is_answered() {
    let id = uuid::Uuid::from_u128(5).to_string();
    let busy = screen(&[
        "──────────",
        "❯ ",
        "──────────",
        "manual mode on · esc to interrupt",
    ]);
    let mut a = Activity::default();
    a.foreground(Some(Agent::Claude));
    a.bind_foreground(Some(Agent::Claude), Some(42));
    a.signed_event(Agent::Claude, Reported::Running, &id);
    a.status(&busy);
    for call in ["a", "b"] {
        a.tool_event(
            Agent::Claude,
            42,
            Reported::PreTool,
            &format!("{id};{call};{call}"),
        );
        a.tool_event(
            Agent::Claude,
            42,
            Reported::Approval,
            &format!("{id};{call}"),
        );
    }
    // The hook can report before Claude draws the dialog.
    assert_eq!(a.status(&busy), Status::Waiting);
    assert_eq!(a.status(&screen(&APPROVAL)), Status::Waiting);
    assert_eq!(a.status(&busy), Status::Running);
    // The next queued dialog waits again.
    assert_eq!(a.status(&screen(&APPROVAL)), Status::Waiting);
    assert_eq!(a.status(&busy), Status::Running);
    a.tool_event(Agent::Claude, 42, Reported::PostTool, &format!("{id};a"));
    a.tool_event(Agent::Claude, 42, Reported::PostTool, &format!("{id};b"));
    assert_eq!(
        (a.status(&busy), a.native),
        (Status::Running, Some(Status::Running))
    );
    a.tool_event(Agent::Claude, 42, Reported::Approval, &format!("{id};c"));
    assert_eq!(a.status(&busy), Status::Waiting);
}

#[test]
fn claude_subagent_approval_waits_while_its_dialog_is_visible() {
    let id = uuid::Uuid::from_u128(5).to_string();
    let idle = screen(&[
        "──────────",
        "❯ 1. my draft",
        "──────────",
        "? for shortcuts",
    ]);
    for signed in [true, false] {
        for event in [Reported::Running, Reported::Done] {
            let mut a = Activity::default();
            a.foreground(Some(Agent::Claude));
            a.bind_foreground(Some(Agent::Claude), Some(42));
            a.signed_event(Agent::Claude, Reported::Running, &id);
            a.signed_event(Agent::Claude, event, &id);
            let before = a.status(&idle);
            assert_eq!(a.status(&screen(&APPROVAL)), before);
            if signed {
                a.tool_event(Agent::Claude, 42, Reported::Subagent, &id);
            } else {
                a.unsigned_event(Agent::Claude, Reported::Subagent, &id);
            }
            assert_eq!(a.status(&idle), before);
            assert_eq!(a.status(&screen(&APPROVAL)), Status::Waiting);
            assert!(!a.completed(Agent::Claude, a.thread().unwrap()));
            assert_eq!(a.status(&idle), before);
        }
    }
}

#[test]
fn claude_subagent_approval_ends_with_its_dialog() {
    let id = uuid::Uuid::from_u128(5).to_string();
    let idle = screen(&["──────────", "❯ ", "──────────", "? for shortcuts"]);
    let mut a = Activity::default();
    a.foreground(Some(Agent::Claude));
    a.bind_foreground(Some(Agent::Claude), Some(42));
    a.signed_event(Agent::Claude, Reported::Running, &id);
    a.signed_event(Agent::Claude, Reported::Done, &id);
    assert_eq!(a.status(&idle), Status::Done);
    // Two agents ask at once. Claude can redraw between or during their dialogs.
    a.tool_event(Agent::Claude, 42, Reported::Subagent, &id);
    a.tool_event(Agent::Claude, 42, Reported::Subagent, &id);
    for _ in 0..4 {
        assert_eq!(a.status(&screen(&APPROVAL)), Status::Waiting);
        assert_eq!(a.status(&idle), Status::Done);
    }
    // A menu that lists numbered options is no approval.
    let menu = screen(&["Select model", "❯ 1. Default", "  2. Opus", "esc to exit"]);
    assert_eq!(a.status(&menu), Status::Done);
    // A local command such as /usage leaves only the footer to report.
    a.input(b"/usage");
    a.input(b"\r");
    let before = a.status(&idle);
    a.tool_event(Agent::Claude, 42, Reported::Subagent, &id);
    assert_eq!(a.status(&screen(&APPROVAL)), Status::Waiting);
    a.input(b"1");
    assert_eq!(a.status(&idle), before);
    // Claude can draw the dialog before the hook reports.
    let mut a = Activity::default();
    a.foreground(Some(Agent::Claude));
    a.bind_foreground(Some(Agent::Claude), Some(42));
    a.signed_event(Agent::Claude, Reported::Running, &id);
    a.signed_event(Agent::Claude, Reported::Done, &id);
    a.input(b"/usage");
    a.input(b"\r");
    a.status(&idle);
    assert_eq!(a.status(&screen(&APPROVAL)), Status::Waiting);
    a.tool_event(Agent::Claude, 42, Reported::Subagent, &id);
    assert_eq!(a.status(&screen(&APPROVAL)), Status::Waiting);
    a.input(b"1");
    assert_eq!(a.status(&idle), Status::Idle);
    // Interrupting the turn under the dialog must not bring it back.
    a.signed_event(Agent::Claude, Reported::Running, &id);
    assert_eq!(a.status(&screen(&APPROVAL)), Status::Waiting);
    a.input(b"\x03");
    assert_eq!(a.status(&idle), Status::Idle);
}

#[test]
fn claude_without_hooks_keeps_its_status_on_an_empty_enter() {
    // Claude started with arguments runs without ZoneTerm's hooks. Only its screen reports.
    let prompt = screen(&["❯ ", "? for shortcuts"]);
    let busy = screen(&["✻ Thinking… (esc to interrupt)", "❯ "]);
    let mut a = Activity::default();
    a.foreground(Some(Agent::Claude));
    a.input(b"\r");
    assert_eq!(a.status(&busy), Status::Running);
    assert_eq!(a.status(&prompt), Status::Done);
    a.input(b"\r");
    for _ in 0..100 {
        a.status(&prompt);
    }
    assert_eq!(a.status(&prompt), Status::Done);
    a.input(b"\r");
    assert_eq!(a.status(&busy), Status::Running);
    assert_eq!(a.status(&prompt), Status::Done);
}

#[test]
fn claude_stop_can_continue_without_a_new_submit() {
    let id = uuid::Uuid::from_u128(5).to_string();
    let mut a = Activity::default();
    a.foreground(Some(Agent::Claude));
    a.signed_event(Agent::Claude, Reported::Running, &id);
    a.signed_event(Agent::Claude, Reported::Done, &format!("{id};WA=="));
    let busy = screen(&[
        "✻ Thinking…",
        "❯ ",
        "bypass permissions on · esc to interrupt",
    ]);
    assert_eq!(a.status(&busy), Status::Running);
    assert!(a.reply_preview().is_none());
    assert!(!a.completed(Agent::Claude, a.thread().unwrap()));
    a.signed_event(Agent::Claude, Reported::Done, &format!("{id};WQ=="));
    assert_eq!(a.status(&busy), Status::Running);
    let idle = screen(&["esc to interrupt", "❯ ", "? for shortcuts"]);
    assert_eq!(a.status(&idle), Status::Done);
    assert_eq!(a.reply_preview().as_deref(), Some("Y"));
    assert!(a.completed(Agent::Claude, a.thread().unwrap()));
    a.signed_event(Agent::Claude, Reported::Waiting, &id);
    assert_eq!(a.status(&busy), Status::Waiting);
    a.signed_event(Agent::Claude, Reported::Failed, &id);
    assert_eq!(a.status(&busy), Status::Failed);
}

#[test]
fn claude_footer_still_shows_a_turn_whose_submit_hook_was_lost() {
    let id = uuid::Uuid::from_u128(5).to_string();
    let prompt = screen(&["❯ ", "? for shortcuts"]);
    let busy = screen(&["✻ Thinking… (esc to interrupt)", "❯ "]);
    let mut a = Activity::default();
    a.foreground(Some(Agent::Claude));
    a.report("claude", "start", &id);
    a.input(b"\r");
    a.report("claude", "running", &id);
    a.report("claude", "done", &id);
    assert_eq!(a.status(&prompt), Status::Done);
    // The next submit hook times out; only the screen shows the turn.
    a.input(b"\r");
    assert_eq!(a.status(&prompt), Status::Done);
    assert_eq!(a.status(&busy), Status::Running);
    a.report("claude", "done", &id);
    assert_eq!(a.status(&prompt), Status::Done);
}

#[test]
fn unsigned_claude_approval_waits_for_its_batch() {
    use crate::ai::identity::Binding;
    let mut binding = Binding::new("this-pty".into());
    let mut a = Activity::default();
    a.foreground(Some(Agent::Claude));
    binding.dispatch(&mut a, b"7502;claude;approval;one");
    binding.dispatch(&mut a, b"7502;claude;post_tool;one");
    binding.dispatch(&mut a, b"7502;claude;batch;two");
    assert_eq!(a.current(), Status::Waiting);
    binding.dispatch(&mut a, b"7502;claude;batch;one");
    assert_eq!((a.current(), a.session_id()), (Status::Running, None));
    binding.dispatch(&mut a, b"7502;claude;approval;one");
    binding.dispatch(&mut a, b"7502;claude;done;one");
    binding.dispatch(&mut a, b"7502;claude;batch;one");
    assert_eq!(a.current(), Status::Done);
}

#[test]
fn unsigned_claude_tool_result_clears_waiting_without_switching_sessions() {
    use crate::ai::identity::Binding;
    let mut binding = Binding::new("this-pty".into());
    let mut a = Activity::default();
    a.foreground(Some(Agent::Claude));
    binding.dispatch(&mut a, b"7502;claude;waiting;one");
    assert_eq!(a.current(), Status::Waiting);
    binding.dispatch(&mut a, b"7502;claude;post_tool;one");
    assert_eq!((a.current(), a.session_id()), (Status::Running, None));

    let id = uuid::Uuid::from_u128(1).to_string();
    a.signed_event(Agent::Claude, Reported::Start, &id);
    a.signed_event(Agent::Claude, Reported::Waiting, &id);
    binding.dispatch(&mut a, b"7502;claude;post_tool;other");
    assert_eq!(a.current(), Status::Waiting);
    binding.dispatch(&mut a, format!("7502;claude;post_tool;{id}").as_bytes());
    assert_eq!(a.current(), Status::Running);
    assert_eq!(a.signed_id().map(SessionId::as_str), Some(id.as_str()));
}

#[test]
fn unsigned_reports_never_change_the_conversation() {
    use crate::ai::identity::Binding;
    use n2n_protocol::reports::signature;
    let x = uuid::Uuid::from_u128(1).to_string();
    let y = uuid::Uuid::from_u128(2).to_string();
    let mut a = Activity::default();
    let mut binding = Binding::new("this-pty".into());
    let mut send = |a: &mut Activity, body: &str| {
        binding.dispatch(a, body.as_bytes());
    };
    let signed = |body: &str| format!("7506;{body}:{}", signature(body, b"this-pty"));
    send(&mut a, &signed("fg:claude:13"));
    send(&mut a, &signed(&format!("source:claude:13:start:{x}")));
    assert_eq!(a.signed_id().map(SessionId::as_str), Some(x.as_str()));
    // Terminal output can carry these bytes. A late or forged report of another
    // conversation changes nothing.
    send(&mut a, &format!("7502;claude;done;{y}"));
    assert_eq!(a.signed_id().map(SessionId::as_str), Some(x.as_str()));
    send(&mut a, &format!("7502;claude;running;{x}"));
    assert_eq!(a.current(), Status::Running);
    assert_eq!(a.signed_id().map(SessionId::as_str), Some(x.as_str()));
    // A reported switch ends the verified binding but never sets another one.
    send(&mut a, &format!("7502;claude;start;{y}"));
    assert_eq!((a.session_id(), a.signed_id()), (None, None));
    send(&mut a, &format!("7502;claude;running;{y}"));
    assert_eq!((a.session_id(), a.current()), (None, Status::Running));
    // A late signed report of the old conversation cannot bind it again.
    send(&mut a, &signed(&format!("source:claude:13:done:{x}")));
    assert_eq!((a.session_id(), a.signed_id()), (None, None));
    send(&mut a, &signed(&format!("source:claude:13:running:{y}")));
    assert_eq!(a.signed_id().map(SessionId::as_str), Some(y.as_str()));
    let mut b = Activity::default();
    b.foreground(Some(Agent::Claude));
    Binding::new("this-pty".into()).dispatch(&mut b, format!("7502;claude;running;{y}").as_bytes());
    assert_eq!((b.session_id(), b.current()), (None, Status::Running));
    assert!(b.unverified());
    // Another client's report, e.g. a log printed in the shell, says nothing here.
    let mut c = Activity::default();
    c.foreground(Some(Agent::Claude));
    Binding::new("this-pty".into()).dispatch(&mut c, format!("7502;pi;idle;{y}").as_bytes());
    assert!(!c.unverified());
}

#[test]
fn agy_switches_only_on_an_idle_report_of_another_uuid() {
    let x = uuid::Uuid::from_u128(1).to_string();
    let y = uuid::Uuid::from_u128(2).to_string();
    let mut a = Activity::default();
    a.foreground(Some(Agent::Antigravity));
    a.report("agy", "running", &x);
    for (event, id) in [
        ("waiting", y.as_str()),
        ("failed", y.as_str()),
        ("idle", "not-a-uuid"),
    ] {
        a.report("agy", event, id);
        assert_eq!(a.session_id(), Some(x.as_str()), "{event} {id}");
    }
    a.report("agy", "idle", &y);
    assert_eq!(a.session_id(), Some(y.as_str()));
}

#[test]
fn agy_resume_follows_the_conversation_its_status_line_shows() {
    let x = uuid::Uuid::from_u128(1).to_string();
    let y = uuid::Uuid::from_u128(2).to_string();
    let mut a = Activity::default();
    a.foreground(Some(Agent::Antigravity));
    a.input(b"\r");
    a.report("agy", "running", &x);
    a.report("agy", "idle", &x);
    a.conversation_title = Some("old".into());
    assert_eq!(a.session_id(), Some(x.as_str()));
    // /resume reported no conversation, then the resumed one, both idle.
    a.report("agy", "idle", "");
    assert_eq!(a.session_id(), Some(x.as_str()));
    a.report("agy", "idle", &y);
    assert_eq!(a.session_id(), Some(y.as_str()));
    assert!(a.conversation_title.is_none());
    assert_eq!(a.current(), Status::Done);
    // Claude still keeps its ID until a new session or turn.
    let mut c = Activity::default();
    c.foreground(Some(Agent::Claude));
    c.report("claude", "start", &x);
    c.report("claude", "done", &y);
    assert_eq!(c.session_id(), Some(x.as_str()));
}

#[test]
fn waiting_progress_clear_is_not_completion() {
    let mut a = Activity::default();
    a.foreground(Some(Agent::Antigravity));
    a.report("agy", "waiting", "");
    assert!(a.report("agy", "idle", ""));
    assert_eq!(a.current(), Status::Idle);
    a.input(b"\r");
    a.report("agy", "running", "one");
    assert!(!a.report("agy", "clear", ""));
    assert_eq!(a.current(), Status::Running);
    assert!(a.report("agy", "waiting", "one"));
    assert_eq!(a.current(), Status::Waiting);
    assert!(a.report("agy", "clear", ""));
    assert_eq!(a.current(), Status::Running);
    a.report("agy", "running", "one");
    assert!(a.report("agy", "idle", "one"));
    assert_eq!(a.current(), Status::Done);
    assert!(!a.report("agy", "idle", "one"));
    a.foreground(Some(Agent::Codex));
    assert!(a.session_id.is_none());
    a.report("codex", "running", "");
    a.report("codex", "failed", "");
    assert_eq!(a.current(), Status::Failed);
}

#[test]
fn cancelling_approval_is_not_a_successful_turn() {
    for (agent, events) in [
        ("codex", ["running", "idle"]),
        ("agy", ["idle", "clear"]),
        ("agy", ["clear", "idle"]),
    ] {
        let mut a = Activity::default();
        a.foreground(Agent::from_command(agent));
        a.input(b"\r");
        a.report(agent, "running", "one");
        a.report(agent, "waiting", "one");
        a.input(b"\x1b");
        for event in events {
            a.report(agent, event, "one");
        }
        assert_eq!(a.current(), Status::Idle, "{agent}");
        assert!(!a.submitted);
        a.input(b"\r");
        a.report(agent, "running", "one");
        a.report(agent, "done", "one");
        a.report(agent, "idle", "one");
        assert_eq!(a.current(), Status::Done);
    }
}

#[test]
fn pi_permission_prompt_and_old_errors_do_not_mask_a_new_draft() {
    let mut a = Activity::default();
    a.foreground(Some(Agent::Pi));
    a.report("pi", "running", "one");
    a.report("pi", "waiting", "one");
    assert_eq!(a.status(&screen(&["⠋ Working"])), Status::Waiting);
    a.report("pi", "running", "one");
    assert_eq!(a.current(), Status::Running);
    a.report("pi", "failed", "one");
    assert_eq!(a.current(), Status::Failed);
    assert!(a.input(b"z"));
    assert_eq!(
        a.status(&screen(&["Error: Retry failed", "────────"])),
        Status::Idle
    );
    a.input(b"\r");
    a.report("pi", "running", "one");
    a.report("pi", "failed", "one");
    assert_eq!(a.current(), Status::Failed);
}

#[test]
fn agy_footer_tracks_consecutive_turns_even_above_blank_rows() {
    for row in [8, 47] {
        let mut lines = [""; 48];
        lines[row] = "  ? for shortcuts   auto · Gemini 4 Neon · high";
        let idle = screen(&lines);
        lines[row] = "  esc to cancel   auto · Gemini 4 Neon · high";
        let busy = screen(&lines);
        let mut a = Activity::default();
        a.foreground(Some(Agent::Antigravity));
        assert_eq!(a.status(&idle), Status::Idle);
        for _ in 0..2 {
            a.input(b"\r");
            assert_ne!(a.status(&idle), Status::Running);
            assert_eq!(a.status(&busy), Status::Running);
            assert_eq!(a.status(&idle), Status::Done);
            assert_eq!(a.status(&idle), Status::Done);
        }
    }
}

#[test]
fn agy_shortcut_phrases_in_answers_are_not_footer_signals() {
    for line in [
        "Use esc to cancel a running request.",
        "Press ? for shortcuts in the command line.",
        "esc to cancel a request",
        "? for shortcuts in the menu",
    ] {
        assert_eq!(Agent::Antigravity.footer(&screen(&[line])), None);
    }
    let grid = screen(&["esc to cancel", "? for shortcuts", "another line"]);
    assert_eq!(Agent::Antigravity.footer(&grid), None);
}

#[test]
fn agy_directory_prompt_can_appear_above_the_footer() {
    let mut lines = [""; 24];
    lines[4] = "Do you trust this directory?";
    assert_eq!(Agent::Antigravity.footer(&screen(&lines)), None);
    lines[9] = "Confirm";
    assert_eq!(
        Agent::Antigravity.footer(&screen(&lines)),
        Some(Status::Waiting)
    );
}

#[test]
fn only_foreground_agents_track_turns() {
    let mut a = Activity::default();
    let busy = screen(&["• Working (4s • esc to interrupt)", "› "]);
    let prompt = screen(&["› "]);
    a.event(&Event::Bell);
    assert_eq!(a.status(&busy), Status::Idle);
    a.foreground(Some(Agent::Codex));
    assert_eq!(a.status(&prompt), Status::Idle);
    a.input(b"\r");
    assert_eq!(a.status(&prompt), Status::Idle);
    assert_eq!(a.status(&busy), Status::Running);
    assert_eq!(a.status(&screen(&["Enter to confirm"])), Status::Waiting);
    assert!(a.input(b"\r"));
    assert_eq!(a.status(&screen(&["Enter to confirm"])), Status::Running);
    assert_eq!(a.status(&busy), Status::Running);
    assert_eq!(a.status(&prompt), Status::Done);
    a.event(&Event::Bell);
    assert_eq!(a.status(&prompt), Status::Done);
    assert!(a.input(b"x"));
    assert_eq!(a.status(&prompt), Status::Idle);
    a.foreground(None);
    assert_eq!(a.status(&busy), Status::Idle);
}

#[test]
fn title_animation_tracks_the_turn_across_cwd_updates() {
    let mut a = Activity::default();
    let grid = screen(&["› "]);
    a.foreground(Some(Agent::Codex));
    a.event(&Event::Title("⠙ Codex".into()));
    a.event(&Event::Title("Codex".into()));
    assert_eq!(a.status(&grid), Status::Idle);
    a.input(b"\r");
    a.event(&Event::Title("⠏ 修复登录流程".into()));
    assert_eq!(a.status(&grid), Status::Running);
    a.event(&Event::Title("n2n:cwd:/tmp".into()));
    assert_eq!(a.status(&grid), Status::Running);
    a.event(&Event::Title("修复登录流程".into()));
    assert_eq!(a.status(&grid), Status::Done);
}

#[test]
fn pi_working_indicator_and_title_signals() {
    let mut a = Activity::default();
    a.foreground(Some(Agent::Pi));
    a.input(b"\r");
    a.event(&Event::Title("Pi · Working".into()));
    let idle = screen(&["──────────"]);
    assert_eq!(a.status(&idle), Status::Running);
    assert_eq!(
        a.status(&screen(&["⠙ Working", "──────────"])),
        Status::Running
    );
    a.event(&Event::Bell);
    assert_eq!(a.status(&idle), Status::Done);
    a.command_exit(0);
    assert_eq!(a.status(&idle), Status::Idle);
}

#[test]
fn explicit_notifications_and_command_failures() {
    let mut a = Activity::default();
    let grid = screen(&["error handling is done"]);
    a.foreground(Some(Agent::Claude));
    a.event(&Event::Bell);
    assert_eq!(a.status(&grid), Status::Waiting);
    a.event(&Event::Title("Working · 项目".into()));
    assert_eq!(a.status(&grid), Status::Running);
    a.event(&Event::Title("n2n:cwd:/done".into()));
    assert_eq!(a.status(&grid), Status::Running);
    assert_eq!(a.status(&screen(&["API Error: 403"])), Status::Failed);
    a.command_exit(127);
    a.foreground(None);
    assert_eq!(a.status(&grid), Status::Failed);
    assert!(a.input(b"x"));
    assert_eq!(a.status(&grid), Status::Idle);
}
