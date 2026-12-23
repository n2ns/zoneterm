//! Windows on SSH hosts: choosing a host, answering its login and connecting again.
use super::*;
use gpui::{ScrollStrategy, Task, UniformListScrollHandle};
use n2n_terminal::{
    host::ssh::{self, Kind, Question},
    platform,
};
use zeroize::Zeroizing;

/// The hosts of the user's SSH configuration.
pub(crate) struct HostPicker {
    /// `None` until the configuration is read.
    pub names: Option<Vec<String>>,
    pub selected: usize,
    pub scroll: UniformListScrollHandle,
    _load: Task<()>,
}

/// A question of the SSH login and the answer typed so far.
pub(crate) struct Prompt {
    pub question: Question,
    pub text: Zeroizing<String>,
}

impl Prompt {
    /// Whether the field shows the answer itself.
    pub fn echoes(&self) -> bool {
        matches!(self.question.kind, Kind::Secret { echo: true, .. })
    }

    /// `text` as the field shows it.
    pub fn shown(&self, text: &str) -> Zeroizing<String> {
        Zeroizing::new(if self.echoes() {
            text.to_owned()
        } else {
            "•".repeat(text.chars().count())
        })
    }

    pub(super) fn insert(&mut self, text: &str) {
        if matches!(self.question.kind, Kind::Secret { .. }) {
            self.text.extend(text.chars().filter(|c| !c.is_control()));
        }
    }
}

/// Log in and install the helper. Without it terminals open as plain shells.
pub(super) fn connect(host: &str) -> Result<(), String> {
    ssh::connect(host)?;
    n2n_terminal::host::start_helper(host);
    Ok(())
}

impl Workspace {
    pub(crate) fn choose_host(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.overlays.menu = None;
        self.focus.focus(window, cx);
        self.pointer.pressed.clear();
        self.text.cancel_composition();
        let read = cx.background_spawn(async { ssh::hosts() });
        let load = cx.spawn(async move |view, cx| {
            let names = read.await;
            let _ = view.update(cx, |app, cx| {
                if let Some(picker) = &mut app.overlays.hosts {
                    picker.names = Some(names);
                    cx.notify();
                }
            });
        });
        self.overlays.hosts = Some(HostPicker {
            names: None,
            selected: 0,
            scroll: Default::default(),
            _load: load,
        });
        cx.notify();
    }

    pub(crate) fn host_key(&mut self, key: &str, cx: &mut Context<Self>) {
        let Some(picker) = &mut self.overlays.hosts else {
            return;
        };
        let count = picker.names.as_ref().map_or(0, Vec::len);
        match key {
            "escape" => self.overlays.hosts = None,
            "down" | "up" if count > 0 => {
                picker.selected = if key == "down" {
                    (picker.selected + 1).min(count - 1)
                } else {
                    picker.selected.saturating_sub(1)
                };
                picker
                    .scroll
                    .scroll_to_item(picker.selected, ScrollStrategy::Nearest);
            }
            "enter" => {
                let selected = picker.selected;
                self.open_host(selected, cx);
            }
            _ => return,
        }
        cx.notify();
    }

    /// Open a window on the chosen host. Every window is a process of its own.
    pub(crate) fn open_host(&mut self, index: usize, cx: &mut Context<Self>) {
        let names = self.overlays.hosts.as_ref().and_then(|p| p.names.as_ref());
        let Some(host) = names.and_then(|names| names.get(index)) else {
            return;
        };
        let host = ssh::host_name(host);
        self.overlays.hosts = None;
        self.error = None;
        let start = cx.background_spawn(async move {
            let mut command = std::process::Command::new(std::env::current_exe()?);
            platform::start_independent(command.arg(host)).map(drop)
        });
        cx.spawn(async move |view, cx| {
            if let Err(e) = start.await {
                let _ = view.update(cx, |app, cx| {
                    app.error = Some(tr_fmt!(
                        "无法打开新窗口 · {e}",
                        "Could not open a window · {e}"
                    ));
                    cx.notify();
                });
            }
        })
        .detach();
        cx.notify();
    }

    /// Show what the SSH logins of this window ask.
    pub(super) fn watch_prompts(&self, window: &Window, cx: &mut Context<Self>) {
        if self.ssh_alias().is_none() {
            return;
        }
        let questions = ssh::questions();
        cx.spawn_in(window, async move |view, cx| {
            while let Ok(question) = questions.recv().await {
                let shown = view.update_in(cx, |app, window, cx| {
                    app.text.cancel_composition();
                    app.cancel_terminal_drag(window, cx);
                    app.focus.focus(window, cx);
                    app.overlays.prompt = Some(Prompt {
                        question,
                        // Growing would leave a copy of a password behind.
                        text: Zeroizing::new(String::with_capacity(1024)),
                    });
                    cx.notify();
                });
                if shown.is_err() {
                    break;
                }
            }
        })
        .detach();
    }

    pub(super) fn prompt_key(&mut self, event: &KeyDownEvent, cx: &mut Context<Self>) {
        let Some(prompt) = &mut self.overlays.prompt else {
            return;
        };
        if !self.text.marked.is_empty() {
            return;
        }
        let secret = matches!(prompt.question.kind, Kind::Secret { .. });
        let m = event.keystroke.modifiers;
        match event.keystroke.key.as_str() {
            // A held key must not answer the question that follows.
            "escape" if !event.is_held => self.cancel_prompt(cx),
            "enter" if !event.is_held => self.answer_prompt(cx),
            "escape" | "enter" => {}
            "backspace" => {
                prompt.text.pop();
            }
            "u" if m == Modifiers::control() => prompt.text.clear(),
            "v" if m == Modifiers::secondary_key(cx) => self.paste_clipboard(cx),
            "insert" if m == Modifiers::shift() => self.paste_clipboard(cx),
            // Plain text goes on to the text field.
            _ if secret && !m.platform && (!m.control || m.alt) => return,
            _ => {}
        }
        cx.stop_propagation();
        cx.notify();
    }

    pub(crate) fn answer_prompt(&mut self, cx: &mut Context<Self>) {
        if let Some(prompt) = self.overlays.prompt.take() {
            self.text.cancel_composition();
            prompt.question.answer(prompt.text);
            cx.notify();
        }
    }

    /// Dropping the question ends the login.
    pub(crate) fn cancel_prompt(&mut self, cx: &mut Context<Self>) {
        self.text.cancel_composition();
        self.overlays.prompt = None;
        cx.notify();
    }

    pub fn reconnecting(&self) -> bool {
        self.reconnecting
    }

    /// Log in once, then start a new shell in every terminal that lost its connection.
    pub(crate) fn reconnect(&mut self, cx: &mut Context<Self>) {
        if self.reconnecting {
            return;
        }
        self.reconnecting = true;
        self.error = None;
        let host = self.host.name.clone();
        let login = cx.background_spawn(async move { connect(&host) });
        cx.spawn(async move |view, cx| {
            let result = login.await;
            let _ = view.update(cx, |app, cx| {
                app.reconnecting = false;
                match result {
                    Ok(()) => {
                        app.retry_clients(cx);
                        app.replace_disconnected(cx);
                    }
                    Err(message) => app.error = Some(message),
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    fn replace_disconnected(&mut self, cx: &mut Context<Self>) {
        let lost = self.tabs.iter().filter(|tab| tab.disconnected);
        for id in lost.map(|tab| tab.id).collect::<Vec<_>>() {
            let tab = self.tabs.get_mut(id).unwrap();
            let (mut cwd, mut policy) = (tab.cwd.clone(), tab.launch_policy);
            if self.settings.restore_ai
                && let Some((agent, thread, managed)) = tab.lost_ai()
            {
                // As after a restart, the terminal checks and resumes its session when shown.
                policy.restrict_approval(agent, managed);
                if let Some(directory) = tab.lost_cwd() {
                    cwd = directory.to_owned();
                }
                tab.reconnect(Session::dormant(), policy, cwd);
                tab.track_launch(Some(crate::session::Launch::Resume(agent, thread)));
                tab.idle.sleeping = true;
                self.pty_changed(id);
                continue;
            }
            let size = tab.view.bounds.size;
            let size = self.initial_grid(size);
            let (session, rx) = match Session::launch(&self.host.name, &cwd, size, None, &policy) {
                Ok(session) => session,
                Err(e) => {
                    self.error = Some(tr_fmt!(
                        "无法打开终端 · {e}",
                        "Could not open the terminal · {e}"
                    ));
                    return;
                }
            };
            session.set_visible(self.panes.visible().contains(&id));
            self.tabs
                .get_mut(id)
                .unwrap()
                .reconnect(session, policy, cwd);
            self.pty_changed(id);
            self.watch_session(id, rx, cx);
        }
        self.sync_visible_tabs(cx);
    }
}

#[test]
fn a_prompt_hides_secrets_and_takes_text_only_for_an_answer() {
    let prompt = |kind| {
        let (question, answer) = Question::new(kind, None);
        let text = Default::default();
        (Prompt { question, text }, answer)
    };
    let secret = |echo| Kind::Secret {
        label: "Password".into(),
        echo,
    };
    let (mut password, answer) = prompt(secret(false));
    // A pasted password often ends with a line break.
    password.insert("p\u{e4}ss\r\n");
    assert_eq!(*password.shown(&password.text), "••••");
    password.question.answer(password.text);
    assert_eq!(*answer.try_recv().unwrap(), "p\u{e4}ss");
    assert_eq!(*prompt(secret(true)).0.shown("code"), "code");

    let (mut key, answer) = prompt(Kind::HostKey {
        server: "host".into(),
        algorithm: "ssh-ed25519".into(),
        fingerprint: "SHA256:x".into(),
    });
    key.insert("typed");
    assert!(key.text.is_empty());
    drop(key);
    assert!(answer.try_recv().is_err_and(|e| e.is_closed()));
}
