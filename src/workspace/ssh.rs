//! SSH hosts: choosing one, answering its login and connecting again.
use super::*;
use crate::root;
use gpui::{ScrollHandle, Task};
use zeroize::Zeroizing;
use zoneterm_engine::host::Host;
use zoneterm_engine::host::ssh::{self, Kind, Question};

/// The hosts of the user's SSH configuration.
pub(crate) struct HostPicker {
    /// The names of each host. `None` until the configuration is read.
    pub names: Option<Vec<Vec<String>>>,
    pub selected: usize,
    pub scroll: ScrollHandle,
    /// Always start a terminal in the folder chosen next.
    pub new_terminal: bool,
    _load: Task<()>,
}

#[cfg(any(test, feature = "window-test"))]
impl HostPicker {
    pub(super) fn of(names: Vec<Vec<String>>) -> Self {
        Self {
            names: Some(names),
            selected: 0,
            scroll: Default::default(),
            new_terminal: false,
            _load: Task::ready(()),
        }
    }
}

/// A question of the SSH login and the answer typed so far.
pub(crate) struct Prompt {
    pub question: Question,
    pub text: Zeroizing<String>,
    /// Of the message, which may be longer than the window has room for.
    pub scroll: ScrollHandle,
    pub grip: crate::scroll::Grip,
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

impl Workspace {
    pub(crate) fn choose_host(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.overlays.menu = None;
        self.overlays.search = None;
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
        self.overlays.resize = None;
        self.overlays.clicked = false;
        self.overlays.hosts = Some(HostPicker {
            names: None,
            selected: 0,
            scroll: Default::default(),
            new_terminal: false,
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
                picker.scroll.scroll_to_item(picker.selected);
            }
            "enter" => {
                let selected = picker.selected;
                self.open_host(selected, cx);
            }
            _ => return,
        }
        cx.notify();
    }

    /// Choose a host, then a folder on it, and start a terminal there whatever it has already.
    pub(crate) fn choose_terminal_host(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.choose_host(window, cx);
        if let Some(picker) = &mut self.overlays.hosts {
            picker.new_terminal = true;
        }
    }

    /// Choose a folder on the chosen host.
    pub(crate) fn open_host(&mut self, index: usize, cx: &mut Context<Self>) {
        let names = self.overlays.hosts.as_ref().and_then(|p| p.names.as_ref());
        let Some(names) = names.and_then(|names| names.get(index)) else {
            return;
        };
        // One host is one location, whichever of its names was used before.
        let mut hosts = names.iter().map(|name| Host::Ssh(name.clone()));
        let used = hosts.clone().find(|host| self.hosts.get(host).is_some());
        let Some(host) = used.or_else(|| hosts.next()) else {
            return;
        };
        let new_terminal = self.overlays.hosts.take().is_some_and(|p| p.new_terminal);
        self.error = None;
        if new_terminal {
            self.pick_terminal_folder(host, cx);
        } else {
            self.pick_folder(host, cx);
        }
        cx.notify();
    }

    /// Show what the SSH logins of this window ask.
    pub(super) fn watch_prompts(&self, window: &Window, cx: &mut Context<Self>) {
        let questions = ssh::questions();
        cx.spawn_in(window, async move |view, cx| {
            while let Ok(question) = questions.recv().await {
                let shown = view.update_in(cx, |app, window, cx| {
                    if app.awaits(&Host::Ssh(question.alias.clone())) {
                        app.cancel_terminal_drag(window, cx);
                        app.focus.focus(window, cx);
                    }
                    app.overlays.questions.push_back(question);
                    app.next_prompt(cx);
                });
                if shown.is_err() {
                    break;
                }
            }
        })
        .detach();
    }

    /// Whether the folder picker or a terminal needs `host` now. A terminal that has not
    /// started needs it only while it is shown.
    fn awaits(&self, host: &Host) -> bool {
        let picker = self.overlays.picker.as_ref();
        let launcher = self.overlays.launcher.as_ref();
        picker.is_some_and(|picker| picker.host == *host)
            || launcher.is_some_and(|(target, _)| self.target_host(target).id == *host)
            || self.tabs.iter().any(|tab| {
                self.hosts.host_of(&tab.directory) == *host
                    && (!tab.idle.sleeping && !tab.disconnected
                        || self.projects.panes().visible().contains(&tab.id))
            })
    }

    /// Ask the next question once the one on screen is answered.
    pub(super) fn next_prompt(&mut self, cx: &mut Context<Self>) {
        while self.overlays.prompt.is_none()
            && let Some(question) = self.overlays.questions.pop_front()
        {
            // Nobody waits for this login any more. Dropping the question ends it.
            if !self.awaits(&Host::Ssh(question.alias.clone())) {
                continue;
            }
            self.text.cancel_composition();
            self.overlays.prompt = Some(Prompt {
                question,
                // Growing would leave a copy of a password behind.
                text: Zeroizing::new(String::with_capacity(1024)),
                scroll: Default::default(),
                grip: Default::default(),
            });
            self.overlays.clicked = false;
        }
        cx.notify();
    }

    pub(super) fn prompt_key(&mut self, event: &KeyDownEvent, cx: &mut Context<Self>) {
        let Some(prompt) = &mut self.overlays.prompt else {
            return;
        };
        if !self.text.marked.is_empty() {
            return;
        }
        let secret = matches!(prompt.question.kind, Kind::Secret { .. });
        let changed = matches!(prompt.question.kind, Kind::ChangedKey { .. });
        let m = event.keystroke.modifiers;
        match event.keystroke.key.as_str() {
            // A held key must not answer the question that follows.
            "escape" if !event.is_held => self.cancel_prompt(cx),
            // A click has to decide about a changed key, so that Enter from before does not.
            "enter" if !event.is_held && !changed => self.answer_prompt(cx),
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
            self.next_prompt(cx);
        }
    }

    /// Dropping the question ends the login.
    pub(crate) fn cancel_prompt(&mut self, cx: &mut Context<Self>) {
        self.text.cancel_composition();
        self.overlays.prompt = None;
        self.next_prompt(cx);
    }

    /// Log in to `host` once for everything that waits for it: the folder picker, terminals
    /// that lost their connection and restored terminals that have not started yet.
    pub(crate) fn connect_host(&mut self, host: &Host, cx: &mut Context<Self>) {
        self.hosts.ensure(host);
        let Some(context) = self.hosts.get_mut(host) else {
            return;
        };
        if context.connecting {
            return;
        }
        context.connecting = true;
        let loaded = context.loaded;
        self.error = None;
        let name = host.to_owned();
        let login = cx.background_spawn(async move {
            ssh::connect(name.alias().unwrap_or_default())?;
            // Without the helper, terminals open as plain shells.
            zoneterm_engine::host::start_helper(&name);
            if loaded {
                return Ok(None);
            }
            let context = HostContext::load(name, None).ok_or_else(|| {
                tr!(
                    "无法获取 SSH 主机的启动目录",
                    "Could not resolve the startup directory of the SSH host."
                )
                .to_owned()
            })?;
            Ok(Some(context))
        });
        let host = host.to_owned();
        cx.spawn(async move |view, cx| {
            let result = login.await;
            let _ = view.update(cx, |app, cx| {
                match result {
                    Ok(context) => app.host_connected(host, context, cx),
                    Err(message) => app.host_unreachable(&host, message, cx),
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    fn host_connected(&mut self, host: Host, loaded: Option<HostContext>, cx: &mut Context<Self>) {
        if !host.is_reachable() {
            let message = tr!("SSH 连接已断开", "The SSH connection was lost.");
            return self.host_unreachable(&host, message.into(), cx);
        }
        let Some(context) = self.hosts.get_mut(&host) else {
            return;
        };
        context.connecting = false;
        if let Some(loaded) = loaded {
            context.recent = loaded.recent;
            context.pinned = loaded.pinned;
            context.history = loaded.history;
            context.loaded = true;
            self.set_start_directory(&host, loaded.start_directory);
            self.refresh_clients(&host, cx);
        } else {
            self.retry_clients(&host, cx);
        }
        self.replace_disconnected(&host, cx);
        if self.hosts.current().id == host {
            self.refresh_tree(cx);
        }
        let picker = self.overlays.picker.as_ref();
        if picker.is_some_and(|picker| picker.connecting && picker.host == host) {
            self.browse_host(host, cx);
        }
    }

    fn host_unreachable(&mut self, host: &Host, message: String, cx: &mut Context<Self>) {
        let awaited = self.awaits(host);
        let Some(context) = self.hosts.get_mut(host) else {
            return;
        };
        context.connecting = false;
        // The terminals on screen offer to connect again. The others ask when they are shown.
        for index in 0..self.tabs.len() {
            let tab = &mut self.tabs[index];
            if tab.idle.sleeping
                && self.projects.panes().visible().contains(&tab.id)
                && root::host(&tab.directory).as_ref() == Some(host)
            {
                let session = tab.pending_resume();
                match session.or_else(|| tab.agent.zip(tab.thread.clone())) {
                    Some((agent, thread)) => tab.lose(agent, thread),
                    None => tab.cut_off(),
                }
                // A shell below the client reports itself whether it is lost too.
                self.return_to_shell(index, cx);
            }
        }
        match &mut self.overlays.picker {
            Some(picker) if picker.connecting && picker.host == *host => {
                picker.loading = false;
                picker.error = Some(message);
            }
            _ if awaited => self.error = Some(message),
            _ => {}
        }
    }

    /// Whether the host of terminal `id` is being logged in to.
    pub fn reconnecting(&self, id: usize) -> bool {
        self.tabs
            .get(id)
            .is_some_and(|tab| self.hosts.of(&tab.directory).connecting)
    }

    /// Log in once, then start a new shell in every terminal of that host that lost its
    /// connection.
    pub(crate) fn reconnect(&mut self, id: usize, cx: &mut Context<Self>) {
        if let Some(tab) = self.tabs.get(id) {
            let host = self.hosts.host_of(&tab.directory).to_owned();
            if host.is_ssh() {
                self.connect_host(&host, cx);
            } else {
                // Only a session that could not be checked is lost on this computer.
                self.error = None;
                self.replace_disconnected(&host, cx);
            }
        }
    }

    fn replace_disconnected(&mut self, host: &Host, cx: &mut Context<Self>) {
        let lost = self
            .tabs
            .iter()
            .filter(|tab| tab.disconnected && self.hosts.host_of(&tab.directory) == *host);
        for id in lost.map(|tab| tab.id).collect::<Vec<_>>() {
            let tab = self.tabs.get_mut(id).unwrap();
            let (mut cwd, mut policy) = (tab.cwd.clone(), tab.launch_policy);
            let local = !host.is_ssh();
            if (self.settings.restore_ai || local)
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
                tab.idle.manual_resume = local;
                self.pty_changed(id);
                continue;
            }
            let size = tab.view.bounds.size;
            let size = self.initial_grid(size);
            let (session, rx) = match Session::launch(host, &cwd, size, None, &policy) {
                Ok(session) => session,
                Err(e) => {
                    self.error = Some(tr_fmt!(
                        "无法打开终端 · {e}",
                        "Could not open the terminal · {e}"
                    ));
                    return;
                }
            };
            session.set_visible(self.projects.panes().visible().contains(&id));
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
        let (question, answer) = Question::new("dev", kind, None);
        let text = Default::default();
        let scroll = Default::default();
        (
            Prompt {
                question,
                text,
                scroll,
                grip: Default::default(),
            },
            answer,
        )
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
