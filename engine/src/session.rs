use std::io;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

pub use crate::ai::{Launch, LaunchPolicy};
use crate::ai::{
    identity::Binding,
    protocol::{self, Effect},
};
use crate::host::{self, Host};
use crate::{
    Agent, SessionId,
    activity::{Activity, Status},
};
use alacritty_terminal::Term;
use alacritty_terminal::event::{Event, EventListener, Notify, WindowSize};
use alacritty_terminal::event_loop::{EventLoop, Msg, Notifier};
use alacritty_terminal::grid::Scroll;
use alacritty_terminal::sync::FairMutex;
use alacritty_terminal::term::test::TermSize;
use alacritty_terminal::tty;
use async_channel::Sender;

mod access;
mod replies;
use replies::Replies;
pub mod find;
#[cfg(windows)]
use crate::platform::job;
pub use access::{InputTarget, SessionIdentity};
mod remote;
mod viewport;

#[cfg(all(windows, test))]
mod exit_test;
#[cfg(test)]
mod scrollback;
#[cfg(all(windows, test))]
mod windows_test;

#[cfg(test)]
mod claude_test;
#[cfg(test)]
mod codex_test;

/// A title at this limit may be only a prefix of the shell's original title.
pub const TITLE_LIMIT: usize = 256;

/// A PTY that exits this soon after Ctrl+D ended because of it. The shell can take a moment to
/// read the key and run its logout files.
const EOF_LIMIT: Duration = Duration::from_secs(5);

#[derive(Default)]
pub struct Update {
    /// The last signed foreground transition back to the shell, independent of live ownership.
    pub ended: Option<EndedAi>,
    /// A foreground change can be coalesced with a return to the same client.
    pub input_generation: u64,
    pub output: bool,
    pub exited: bool,
    /// The PTY exited because the user sent EOF to the shell.
    pub shell_eof: bool,
    /// The requested CLI finished, even when the PTY stays open as a shell.
    pub command_exited: bool,
    pub start_error: Option<String>,
    /// The connection to the SSH server was lost or never opened.
    pub disconnected: bool,
    pub title: Option<String>,
    pub conversation_title: Option<Arc<str>>,
    pub reply_preview: Option<Arc<str>>,
    pub cwd: Option<String>,
    pub agent: Option<Agent>,
    pub thread: Option<SessionId>,
    /// Text a program copied with OSC 52.
    pub copy: Option<String>,
    /// The client may show a conversation that no signed report confirmed.
    pub unverified: bool,
    pub status: Status,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EndedAi {
    pub agent: Agent,
    pub thread: Option<SessionId>,
    pub managed: bool,
    pub cwd: Option<String>,
}

#[derive(Default)]
struct State {
    /// When the user sent EOF, if nothing was sent after it.
    eof_sent: Option<Instant>,
    /// A shell of Windows itself reports its folder without the ZoneTerm bridge.
    windows: bool,
    /// An OSC 52 copy the UI has not yet written to the clipboard. Reads return it.
    pending_copy: Option<Arc<str>>,
    input_generation: u64,
    launcher: Option<u32>,
    binding: Binding,
    activity: Activity,
    update: Update,
    replies: Replies,
    retry_grid: bool,
    hidden_since_wake: Option<Instant>,
}

impl State {
    // Sample *before* clearing the binding, even when start and exit share one UI wake.
    fn note_exit(&mut self, (agent, thread): (Agent, Option<SessionId>)) {
        self.update.ended = Some(EndedAi {
            agent,
            thread,
            managed: self.launcher.is_some(),
            cwd: self.update.cwd.clone(),
        });
    }

    // Process signals in order on the parser thread. Forward only the latest title, directory
    // and status so rapid output cannot build up a UI backlog.
    fn record(&mut self, event: Event) -> bool {
        // Keep updating the grid for hidden shells. Coalesce only output notifications
        // that refresh the idle timer.
        if matches!(event, Event::Wakeup)
            && let Some(last) = &mut self.hidden_since_wake
            && self.activity.agent().is_none()
        {
            self.update.output = true;
            if last.elapsed() < Duration::from_millis(250) {
                return false;
            }
            *last = Instant::now();
            return true;
        }
        if matches!(event, Event::Exit | Event::ChildExit(_) | Event::PtyError)
            && let Some(ended) = self.binding.exit_target(&self.activity)
        {
            self.note_exit(ended);
        }
        if let Some(title) = self.activity.event(&event) {
            self.update.title = Some(
                title
                    .chars()
                    .filter(|c| !c.is_control())
                    .take(TITLE_LIMIT)
                    .collect(),
            );
            return true;
        }
        match event {
            Event::Wakeup | Event::Bell => self.update.output = true,
            // Status hints can change activity without replacing the visible title.
            Event::Title(_) => {}
            Event::ColorRequest(..) => return self.replies.push(event),
            Event::ClipboardStore(_, text) => {
                self.pending_copy = Some(Arc::from(text.as_str()));
                self.update.copy = Some(text);
            }
            // ChildExit can precede the last PTY bytes. Keep reading until Exit.
            Event::Exit | Event::PtyError => {
                self.update.exited = true;
                self.update.shell_eof = matches!(event, Event::Exit)
                    && self.eof_sent.is_some_and(|at| at.elapsed() < EOF_LIMIT);
            }
            _ => return false,
        }
        true
    }

    fn take(&mut self) -> Update {
        let mut update = std::mem::take(&mut self.update);
        // A later OSC 52 write must not replace the value an earlier read
        // is still fetching. Subsequent reads already captured pending_copy.
        if self.replies.reading_system() {
            self.update.copy = update.copy.take();
        }
        if update.exited && !self.replies.is_empty() {
            self.update.exited = true;
            self.update.shell_eof = std::mem::take(&mut update.shell_eof);
            update.exited = false;
        }
        update.agent = self.activity.agent();
        update.input_generation = self.input_generation;
        update.conversation_title = self.activity.conversation_title.clone();
        update.reply_preview = self.activity.reply_preview();
        update.thread = self.thread();
        update.unverified = self.activity.unverified();
        update.status = self.activity.current();
        update
    }
}

enum Writer {
    Starting(Vec<u8>),
    Ready {
        writer: Notifier,
        #[cfg(windows)]
        _job: job::Job,
    },
    Remote(host::ssh::Input),
    Closed,
}

struct Endpoint {
    size: WindowSize,
    writer: Writer,
}

impl Endpoint {
    fn send(&mut self, bytes: Vec<u8>) {
        match &mut self.writer {
            Writer::Starting(pending) if pending.is_empty() => *pending = bytes,
            Writer::Starting(pending) => pending.extend(bytes),
            Writer::Ready { writer, .. } => writer.notify(bytes),
            Writer::Remote(input) => input.send(bytes),
            Writer::Closed => {}
        }
    }
}

#[derive(Clone)]
pub struct Proxy {
    wake: Sender<()>,
    revision: Arc<AtomicU64>,
    // Changes when existing rows may move: a resize can reflow them.
    layout: Arc<AtomicU64>,
    state: Arc<FairMutex<State>>,
    endpoint: Arc<FairMutex<Endpoint>>,
}

impl Proxy {
    fn new(size: WindowSize) -> (Self, async_channel::Receiver<()>) {
        let (wake, rx) = async_channel::bounded(1);
        (
            Self {
                wake,
                revision: Arc::default(),
                layout: Arc::default(),
                state: Arc::new(FairMutex::new(State::default())),
                endpoint: Arc::new(FairMutex::new(Endpoint {
                    size,
                    writer: Writer::Starting(Vec::new()),
                })),
            },
            rx,
        )
    }

    /// Take over what a report changed.
    fn apply(&self, mut state: impl std::ops::DerefMut<Target = State>, change: protocol::Change) {
        if state.activity.agent().is_some() {
            state.update.ended = None;
        } else if let Some(ended) = change.ended {
            state.note_exit(ended);
        }
        match change.effect {
            Effect::None => {}
            Effect::Launcher(pid) => state.launcher = Some(pid),
            Effect::Cwd(path) => state.update.cwd = Some(path),
            Effect::ClearTitle => state.update.title = Some(String::new()),
            Effect::Exit => {
                state.update.command_exited = true;
                state.launcher = None;
                state.update.title = Some(String::new());
            }
        }
        if change.switched {
            state.input_generation = state.input_generation.wrapping_add(1);
        }
        drop(state);
        if change.notify {
            let _ = self.wake.try_send(());
        }
    }

    /// The session could not start.
    fn fail(&self, message: String) {
        self.endpoint.lock().writer = Writer::Closed;
        let mut state = self.state.lock();
        state.update.start_error = Some(message);
        state.update.exited = true;
        drop(state);
        let _ = self.wake.try_send(());
    }
}

impl EventListener for Proxy {
    fn private_osc_limit(&self, code: &[u8]) -> u16 {
        protocol::packet_limit(code)
    }

    fn private_osc(&self, payload: &[u8]) {
        let mut state = self.state.lock();
        if state.windows
            && let Some(path) = host::windows::reported_directory(payload)
        {
            state.update.cwd = Some(path);
            let State {
                binding, activity, ..
            } = &mut *state;
            let change = binding.prompt(activity);
            self.apply(state, change);
            let _ = self.wake.try_send(());
            return;
        }
        let State {
            binding, activity, ..
        } = &mut *state;
        let change = binding.dispatch(activity, payload);
        self.apply(state, change);
    }

    fn send_event(&self, event: Event) {
        // The parser may request a reply under the terminal lock. Avoid relocking it.
        let response = match event {
            Event::PtyWrite(text) => text,
            Event::TextAreaSizeRequest(format) => format(self.endpoint.lock().size),
            Event::ClipboardLoad(_, format) => {
                self.read_clipboard(format);
                return;
            }
            other => {
                if matches!(other, Event::Wakeup) {
                    self.revision.fetch_add(1, Ordering::Relaxed);
                }
                if matches!(other, Event::PtyError) {
                    // Stop this job before the worker drops ConPTY, which can block on output.
                    self.endpoint.lock().writer = Writer::Closed;
                }
                if self.state.lock().record(other) {
                    let _ = self.wake.try_send(());
                }
                return;
            }
        };
        let mut state = self.state.lock();
        if !state.replies.is_empty() {
            state.replies.push(Event::PtyWrite(response));
            return;
        }
        drop(state);
        self.endpoint.lock().send(response.into_bytes());
    }
}

pub struct Session {
    anchor: std::cell::RefCell<Option<viewport::Anchor>>,
    term: Arc<FairMutex<Term<Proxy>>>,
    proxy: Proxy,
}

fn grid_size(size: WindowSize) -> TermSize {
    TermSize::new(size.num_cols.into(), size.num_lines.into())
}

impl Session {
    /// Establish child ownership before starting any WSL query or terminal.
    pub fn prepare_processes() -> io::Result<()> {
        #[cfg(windows)]
        job::Job::ensure_application()?;
        Ok(())
    }

    pub fn launch(
        host: &Host,
        directory: &str,
        size: WindowSize,
        launch: Option<Launch>,
        policy: &LaunchPolicy,
    ) -> io::Result<(Self, async_channel::Receiver<()>)> {
        Self::launch_in_tab(host, directory, size, launch, policy, false)
    }

    /// An overlay borrows a tab while its existing shell keeps its jobs and draft.
    pub fn launch_in_tab(
        host: &Host,
        directory: &str,
        size: WindowSize,
        launch: Option<Launch>,
        policy: &LaunchPolicy,
        overlay: bool,
    ) -> io::Result<(Self, async_channel::Receiver<()>)> {
        if *host == Host::Windows {
            use host::windows::Start;
            let start = match launch {
                None => Start::PowerShell,
                Some(Launch::Cmd) => Start::CommandPrompt,
                Some(launch) => Start::Client {
                    args: launch.windows_arguments()?,
                    overlay,
                },
            };
            let directory = directory.to_owned();
            let shell = move || host::windows::shell(&directory, start);
            let started = Self::start(shell, size, *policy, Some(Host::Windows))?;
            started.0.allow_clipboard(policy);
            return Ok(started);
        }
        let mut args = Vec::new();
        if let Some(launch) = launch {
            if overlay {
                args.extend(["--return-to-shell".into(), directory.to_owned()]);
            }
            args.extend(launch.arguments(directory)?);
        }
        if let Host::Ssh(alias) = host {
            return Self::start_remote(alias, directory, size, &args, *policy);
        }
        let mut shell = monitored(host::shell(host, directory)?, &[]);
        shell.args.extend(args);
        host::check_command_size(shell.program, &shell.args)?;
        let started = Self::start(move || shell, size, *policy, Some(host.clone()))?;
        started.0.allow_clipboard(policy);
        Ok(started)
    }

    /// Let programs read the clipboard if the user has turned that on. A program in a local shell
    /// can be `ssh`, so its output is no more trusted than that of an SSH terminal.
    fn allow_clipboard(&self, policy: &LaunchPolicy) {
        if policy.clipboard_read {
            self.term
                .lock()
                .set_options(alacritty_terminal::term::Config {
                    osc52: alacritty_terminal::term::Osc52::CopyPaste,
                    ..Default::default()
                });
        }
    }

    fn pending(size: WindowSize) -> (Self, async_channel::Receiver<()>) {
        let (proxy, rx) = Proxy::new(size);
        // Programs may write the clipboard with OSC 52, but not read what the user copied elsewhere.
        let config = alacritty_terminal::term::Config {
            osc52: alacritty_terminal::term::Osc52::OnlyCopy,
            ..Default::default()
        };
        let term = Arc::new(FairMutex::new(Term::new(
            config,
            &grid_size(size),
            proxy.clone(),
        )));
        (
            Self {
                term,
                proxy,
                anchor: Default::default(),
            },
            rx,
        )
    }

    /// Start `shell`, which may read the disk. With a `host`, its helper commands are made
    /// available first. A shell of Windows itself gets them without the ZoneTerm bridge.
    fn start(
        shell: impl FnOnce() -> host::Shell + Send + 'static,
        size: WindowSize,
        policy: LaunchPolicy,
        host: Option<Host>,
    ) -> io::Result<(Self, async_channel::Receiver<()>)> {
        Self::prepare_processes()?;
        let (session, rx) = Self::pending(size);
        let proxy = session.proxy.clone();
        let term = session.term.clone();
        std::thread::Builder::new()
            .name("PTY reader".into())
            .spawn(move || {
                let windows = host == Some(Host::Windows);
                if let Some(host) = host.filter(|_| !windows) {
                    host::start_helper(&host);
                }
                let shell = shell();
                let options = tty::Options {
                    shell: Some(tty::Shell::new(shell.program.into(), shell.args)),
                    working_directory: shell.directory,
                    #[cfg(windows)]
                    escape_args: true,
                    #[cfg(windows)]
                    leave_job: windows,
                    // WSL sets these on Windows. A local PTY inherits only ZoneTerm's own environment,
                    // which has no TERM and no locale when the app starts from the Dock.
                    #[cfg(unix)]
                    env: [("TERM", "xterm-256color"), ("COLORTERM", "truecolor")]
                        .into_iter()
                        .chain(crate::platform::locale::shell_lang().map(|lang| ("LANG", lang)))
                        .map(|(key, value)| (key.to_owned(), value.to_owned()))
                        .collect(),
                    #[cfg(windows)]
                    env: shell.env.into_iter().collect(),
                    ..Default::default()
                };
                if let Err(error) = Self::connect(term, &proxy, options, policy, windows) {
                    proxy.fail(error.to_string());
                }
            })?;
        Ok((session, rx))
    }

    fn connect(
        term: Arc<FairMutex<Term<Proxy>>>,
        proxy: &Proxy,
        mut options: tty::Options,
        policy: LaunchPolicy,
        windows: bool,
    ) -> io::Result<()> {
        let size = {
            let endpoint = proxy.endpoint.lock();
            if matches!(endpoint.writer, Writer::Closed) {
                return Ok(());
            }
            endpoint.size
        };
        // Creating and releasing ConPTY can block. Hold no locks shared with the UI.
        #[cfg(windows)]
        let job = if windows {
            job::Job::for_windows_shell()?
        } else {
            job::Job::new()?
        };
        // Its directory lasts as long as the terminal. Without it, the shell still works.
        #[cfg(windows)]
        let integration = windows
            .then(|| host::windows::clients::Integration::new(&mut options.env, &policy).ok())
            .flatten();
        #[cfg(windows)]
        let token = integration.as_ref().map(|new| new.token.clone());
        #[cfg(not(windows))]
        let token = None;
        let token = match token {
            _ if !windows => protocol::configure(&mut options, policy)?,
            token => token.unwrap_or_default(),
        };
        let pty = std::panic::catch_unwind(|| tty::new(&options, size, 0)).map_err(|_| {
            io::Error::other(tr!("无法创建伪终端", "Could not create a pseudoterminal"))
        })??;
        #[cfg(windows)]
        job.attach(&pty)?;
        {
            let mut state = proxy.state.lock();
            state.windows = windows;
            state.binding = Binding::new(token);
        }
        let mut io = EventLoop::new(term, proxy.clone(), pty, true, false)?;
        // On early return, stop session processes before dropping ConPTY, which may wait
        // for output to drain.
        #[cfg(windows)]
        let session_job = job;
        {
            let mut endpoint = proxy.endpoint.lock();
            // If the tab closed during startup, drop the new PTY on this thread.
            let Writer::Starting(pending) = &mut endpoint.writer else {
                return Ok(());
            };
            let pending = std::mem::take(pending);
            let writer = Notifier(io.channel());
            if size.num_cols != endpoint.size.num_cols || size.num_lines != endpoint.size.num_lines
            {
                let _ = writer.0.send(Msg::Resize(endpoint.size));
            }
            writer.notify(pending);
            endpoint.writer = Writer::Ready {
                writer,
                #[cfg(windows)]
                _job: session_job,
            };
        }
        io.run();
        Ok(())
    }

    pub fn input(&self, bytes: Vec<u8>) {
        self.input_checked(None, |_| Some(bytes));
    }

    fn input_checked(
        &self,
        target: Option<&InputTarget>,
        encode: impl FnOnce(alacritty_terminal::term::TermMode) -> Option<Vec<u8>>,
    ) -> bool {
        let mut term = self.term.lock();
        if target.is_some_and(|target| !target.matches(self)) {
            return false;
        }
        let Some(bytes) = encode(*term.mode()) else {
            return false;
        };
        self.anchor.take();
        term.selection = None;
        if term.grid().display_offset() != 0 {
            term.scroll_display(Scroll::Bottom);
        }
        // Targeted input must reach the non-blocking queue before the parser
        // can publish another foreground change. Ordinary typing releases early.
        if target.is_none() {
            drop(term);
        }
        let wake = {
            let mut state = self.proxy.state.lock();
            // Readline can consume Ctrl+D as delete, and a child may consume EOF.
            // Wait for the actual exit and cancel the intent on subsequent input. Do not check
            // for a client here: one that just ended seems to run until the next report.
            state.eof_sent = (bytes == b"\x04").then(Instant::now);
            state.activity.input(&bytes)
        };
        if wake {
            let _ = self.proxy.wake.try_send(());
        }
        self.reply(bytes);
        true
    }

    pub fn idle_launcher(&self, agent: Agent, thread: &SessionId) -> Option<u32> {
        let state = self.proxy.state.lock();
        if state.update.output
            || state.update.exited
            || state.activity.signed_id() != Some(thread)
            || !state.activity.completed(agent, thread)
        {
            return None;
        }
        state.launcher
    }

    pub fn dormant() -> Self {
        let (session, _) = Self::pending(WindowSize {
            num_cols: 2,
            num_lines: 1,
            cell_width: 1,
            cell_height: 1,
        });
        session.proxy.endpoint.lock().writer = Writer::Closed;
        session
    }

    pub fn set_visible(&self, visible: bool) {
        let mut state = self.proxy.state.lock();
        state.hidden_since_wake = (!visible).then(Instant::now);
        if visible && state.update.output {
            let _ = self.proxy.wake.try_send(());
        }
    }

    pub fn request_update(&self) {
        let _ = self.proxy.wake.try_send(());
    }

    pub fn take_update(&self, palette: &crate::colors::Palette) -> Option<Update> {
        // Skip grid scans for ordinary shells and input-state or title-only updates.
        let retry = {
            let mut state = self.proxy.state.lock();
            let retry = std::mem::take(&mut state.retry_grid);
            if !state.replies.ready()
                && !state.activity.check_stop()
                && (state.activity.agent().is_none() || !state.update.output)
            {
                return Some(state.take());
            }
            retry
        };
        // If the parser is writing, keep pending updates and yield once. Queue fairly on retry
        // to prevent starvation under continuous output.
        let term = if retry {
            self.term.lock()
        } else if let Some(term) = self.term.try_lock_unfair() {
            term
        } else {
            self.proxy.state.lock().retry_grid = true;
            let _ = self.proxy.wake.try_send(());
            return None;
        };
        let mut state = self.proxy.state.lock();
        state.activity.status(term.grid());
        if !state.replies.ready() {
            return Some(state.take());
        }
        let queries = state.replies.batch();
        let update = state.take();
        drop(state);
        let mut response = String::new();
        for event in queries {
            match event {
                Event::ColorRequest(i, format) => {
                    response.push_str(&format(crate::colors::palette(i, palette)));
                }
                Event::PtyWrite(text) => response.push_str(&text),
                _ => {}
            }
        }
        // The parser waits for the terminal, so its next reply cannot overtake these.
        self.reply(response.into_bytes());
        self.proxy.continue_replies();
        drop(term);
        Some(update)
    }

    /// Install the host application's OSC 52 reader before starting any sessions.
    pub fn set_clipboard_reader(read: fn() -> String) {
        replies::CLIPBOARD_READER
            .set(read)
            .expect("clipboard reader already installed");
    }

    /// The UI wrote an OSC 52 copy to the clipboard.
    pub fn copied(&self, text: &str) {
        let mut state = self.proxy.state.lock();
        if state.pending_copy.as_deref() == Some(text) {
            state.pending_copy = None;
        }
    }

    pub fn reply(&self, bytes: Vec<u8>) {
        self.proxy.endpoint.lock().send(bytes);
    }

    pub fn resize(&self, size: WindowSize) {
        self.resize_grid(size, true);
    }

    pub fn resize_grid(&self, size: WindowSize, notify_pty: bool) {
        {
            let current = self.proxy.endpoint.lock().size;
            if current.num_lines == size.num_lines
                && current.num_cols == size.num_cols
                && current.cell_width == size.cell_width
                && current.cell_height == size.cell_height
            {
                return;
            }
        }
        let mut term = self.term.lock();
        let mut endpoint = self.proxy.endpoint.lock();
        let changed =
            endpoint.size.num_lines != size.num_lines || endpoint.size.num_cols != size.num_cols;
        endpoint.size = size;
        if changed && notify_pty {
            match &endpoint.writer {
                Writer::Ready { writer, .. } => {
                    let _ = writer.0.send(Msg::Resize(size));
                }
                Writer::Remote(input) => input.resize(size),
                Writer::Starting(_) | Writer::Closed => {}
            }
        }
        drop(endpoint);
        if changed {
            self.remember_viewport(&term);
            term.resize(grid_size(size));
            self.proxy.revision.fetch_add(1, Ordering::Relaxed);
            self.proxy.layout.fetch_add(1, Ordering::Relaxed);
        }
    }

    pub fn scroll(&self, lines: i32) {
        self.scroll_display(Scroll::Delta(lines));
    }
}

/// Run the ZoneTerm bridge on the host, then `shell` or the user's login shell.
fn monitored(mut host_shell: host::Shell, shell: &[&str]) -> host::Shell {
    host_shell.args.extend(
        ["/bin/sh", "-c", crate::ai::launch::BOOTSTRAP, "zoneterm"]
            .into_iter()
            .chain(shell.iter().copied())
            .map(str::to_owned),
    );
    host_shell
}

impl Drop for Session {
    fn drop(&mut self) {
        let old = std::mem::replace(&mut self.proxy.endpoint.lock().writer, Writer::Closed);
        if let Writer::Ready { ref writer, .. } = old {
            let _ = writer.0.send(Msg::Shutdown);
        }
    }
}

#[cfg(test)]
mod tests {
    fn test_id(n: u128) -> crate::SessionId {
        crate::SessionId::parse(crate::Agent::Pi, &uuid::Uuid::from_u128(n).to_string()).unwrap()
    }
    use super::*;
    use alacritty_terminal::vte::ansi::{Color, NamedColor, Rgb};
    use async_channel::Receiver;
    use std::collections::HashSet;
    use std::time::{Duration, Instant};

    // ConPTY limits the command line. A Unix PTY passes arguments unchanged.
    #[cfg(windows)]
    #[test]
    fn long_restore_keeps_the_bridge_out_of_the_command_line() {
        let cwd = format!("/{}", "a".repeat(4094));
        let host::Shell {
            program, mut args, ..
        } = monitored(
            host::shell(&Host::Wsl("Ubuntu_26".into()), &cwd).unwrap(),
            &[],
        );
        assert!(args.iter().all(|arg| arg == &cwd || arg.len() < 256));
        args.extend(
            Launch::Restore(Agent::Codex, test_id(7))
                .arguments(&cwd)
                .unwrap(),
        );
        assert_eq!(args.iter().filter(|arg| *arg == &cwd).count(), 2);
        assert!(host::check_command_size(program, &args).is_ok());
        args.push("😀".repeat(13_000));
        assert!(host::check_command_size(program, &args).is_err());
    }

    #[test]
    fn each_client_resumes_the_exact_thread_with_its_own_syntax() {
        let cwd = "/home/test/project with spaces";
        let id = test_id(23);
        let key = id.to_string();
        for (agent, command, flag) in [
            (Agent::Codex, "codex", "resume"),
            (Agent::Claude, "claude", "--resume"),
            (Agent::Pi, "pi", "--session"),
            (Agent::Antigravity, "agy", "--conversation"),
        ] {
            assert_eq!(
                Launch::New(agent).arguments(cwd).unwrap(),
                ["--agent", command, cwd]
            );
            assert_eq!(
                Launch::Resume(agent, id.clone()).arguments(cwd).unwrap(),
                ["--agent", command, cwd, flag, &key]
            );
            assert_eq!(
                Launch::Restore(agent, id.clone()).arguments(cwd).unwrap(),
                ["--restore-agent", command, cwd, flag, &key]
            );
        }
    }

    #[cfg(windows)]
    #[test]
    #[ignore = "requires Windows ConPTY"]
    fn failed_start_wakes_ui_and_closes_endpoint() {
        let size = WindowSize {
            num_cols: 80,
            num_lines: 24,
            cell_width: 8,
            cell_height: 16,
        };
        let shell = host::Shell {
            program: r"C:\<>\invalid.exe",
            args: Vec::new(),
            directory: None,
            env: Vec::new(),
        };
        let (session, rx) =
            Session::start(move || shell, size, LaunchPolicy::default(), None).unwrap();
        wait_for_update(&session, &rx, |update| {
            update.exited && update.start_error.is_some()
        });
        assert!(matches!(
            session.proxy.endpoint.lock().writer,
            Writer::Closed
        ));
    }

    #[cfg(windows)]
    #[test]
    #[ignore = "requires Windows ConPTY"]
    fn windows_shells_start_in_their_folder_and_report_the_next_one() {
        use host::windows::from_native;
        let size = WindowSize {
            num_cols: 100,
            num_lines: 24,
            cell_width: 8,
            cell_height: 16,
        };
        let temporary = tempfile::tempdir().unwrap();
        // The temporary directory can be a short name, which PowerShell reports as it is.
        let first = temporary.path().join("it's 目录 1");
        std::fs::create_dir_all(first.join("next")).unwrap();
        let first = from_native(first.to_str().unwrap()).unwrap();
        for launch in [None, Some(Launch::Cmd)] {
            let cmd = launch.is_some();
            let (session, rx) =
                Session::launch(&Host::Windows, &first, size, launch, &Default::default()).unwrap();
            let reported = |path: &str| {
                wait_for_update(&session, &rx, |update| update.cwd.as_deref() == Some(path));
            };
            reported(&first);
            session.input(b"cd next\r".to_vec());
            reported(&format!("{first}/next"));
            session.input(b"echo %OS%\r".to_vec());
            wait_for(&session, if cmd { "Windows_NT" } else { "PS " });
            session.input(b"exit\r".to_vec());
            wait_for_update(&session, &rx, |update| update.exited);
        }
    }

    #[cfg(windows)]
    #[test]
    #[ignore = "requires Windows ConPTY"]
    fn closing_a_windows_shell_spares_the_programs_with_a_window_of_their_own() {
        use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
        use windows_sys::Win32::Foundation::{WAIT_OBJECT_0, WAIT_TIMEOUT};
        use windows_sys::Win32::System::Threading::{
            OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_SYNCHRONIZE, PROCESS_TERMINATE,
            TerminateProcess, WaitForSingleObject,
        };
        let size = WindowSize {
            num_cols: 100,
            num_lines: 24,
            cell_width: 8,
            cell_height: 16,
        };
        let temporary = tempfile::tempdir().unwrap();
        let folder = host::windows::from_native(temporary.path().to_str().unwrap()).unwrap();
        let (session, rx) =
            Session::launch(&Host::Windows, &folder, size, None, &Default::default()).unwrap();
        wait_for_update(&session, &rx, |update| update.cwd.is_some());
        // Each process writes its ID and waits.
        let script = |file: &str| format!("Set-Content {file} $PID; Start-Sleep 60");
        let own = script("own.txt").replace('$', "`$");
        session.input(
            format!(
                "Start-Process powershell.exe -WindowStyle Hidden \"-NoProfile -Command {own}\"\r"
            )
            .into(),
        );
        session.input(format!("powershell.exe -NoProfile {{ {} }}\r", script("tab.txt")).into());
        let process = |file: &str| {
            let deadline = Instant::now() + Duration::from_secs(20);
            loop {
                let id = std::fs::read_to_string(temporary.path().join(file));
                if let Some(id) = id.ok().and_then(|id| id.trim().parse().ok()) {
                    let rights =
                        PROCESS_SYNCHRONIZE | PROCESS_TERMINATE | PROCESS_QUERY_LIMITED_INFORMATION;
                    let handle = unsafe { OpenProcess(rights, 0, id) };
                    assert!(!handle.is_null(), "{file} ended");
                    // SAFETY: The new handle has no other owner.
                    return unsafe { OwnedHandle::from_raw_handle(handle) };
                }
                assert!(Instant::now() < deadline, "{file} did not start");
                std::thread::sleep(Duration::from_millis(50));
            }
        };
        let (own, tab) = (process("own.txt"), process("tab.txt"));
        drop(session);
        let wait = |process: &OwnedHandle, limit| unsafe {
            WaitForSingleObject(process.as_raw_handle(), limit)
        };
        let ended = wait(&tab, 10_000);
        let spared = wait(&own, 1_000);
        // It must not end with ZoneTerm either.
        let bound = job::Job::owns(own.as_raw_handle());
        unsafe { TerminateProcess(own.as_raw_handle(), 0) };
        wait(&own, 10_000);
        assert_eq!(
            ended, WAIT_OBJECT_0,
            "a program of the closed terminal runs on"
        );
        assert_eq!(
            spared, WAIT_TIMEOUT,
            "a program with its own window was ended"
        );
        assert!(!bound);
    }

    const KEY: &str = "test-monitor-key";

    #[test]
    fn restart_survives_an_early_shell_marker_only_until_the_next_owner() {
        let session = Session::dormant();
        let proxy = &session.proxy;
        proxy.state.lock().binding = Binding::new(KEY.into());
        let id = test_id(42);
        let finish = || {
            proxy.private_osc(monitor("fg:pi:42").as_bytes());
            proxy.private_osc(monitor(&format!("source:pi:42:start:{id}")).as_bytes());
            proxy.private_osc(b"633;D;0");
            let update = proxy.state.lock().take();
            assert!(update.agent.is_none() && update.ended.is_none());
        };
        finish();
        proxy.private_osc(monitor("fg:").as_bytes());
        assert_eq!(
            proxy.state.lock().take().ended.unwrap().thread,
            Some(id.clone())
        );
        finish();
        proxy.private_osc(monitor("fg:claude:43").as_bytes());
        proxy.private_osc(monitor("fg:").as_bytes());
        let ended = proxy.state.lock().take().ended.unwrap();
        assert_eq!(ended.agent, Agent::Claude);
        assert!(ended.thread.is_none());
    }

    #[test]
    fn claude_session_end_only_clears_the_matching_signed_owner() {
        let session = Session::dormant();
        let proxy = &session.proxy;
        proxy.state.lock().binding = Binding::new(KEY.into());
        let send = |body: &str| proxy.private_osc(monitor(body).as_bytes());
        let id = test_id(42);
        let other = test_id(43);
        send("fg:claude:42");
        send(&format!("source:claude:42:start:{id}"));
        send(&format!("source:claude:42:waiting:{id};WA=="));
        send(&format!("source:claude:43:end:{id}"));
        send(&format!("source:claude:42:end:{other}"));
        send("source:claude:42:end:");
        proxy.private_osc(format!("7502;claude;end;{id}").as_bytes());
        let update = proxy.state.lock().take();
        assert_eq!(update.thread.as_ref(), Some(&id));
        assert_eq!(update.status, Status::Waiting);
        assert_eq!(update.reply_preview.as_deref(), Some("X"));
        send(&format!("source:claude:42:end:{id}"));
        send(&format!("source:claude:42:done:{id}"));
        let update = proxy.state.lock().take();
        assert!(update.thread.is_none() && update.reply_preview.is_none());
        assert_eq!(update.status, Status::Idle);
        assert!(update.ended.is_none());
        send("fg:");
        assert_eq!(proxy.state.lock().take().ended.unwrap().thread, Some(id));
    }

    #[test]
    fn claude_session_end_does_not_replace_a_pending_or_new_session() {
        let session = Session::dormant();
        let proxy = &session.proxy;
        proxy.state.lock().binding = Binding::new(KEY.into());
        let send = |body: &str| proxy.private_osc(monitor(body).as_bytes());
        let id = test_id(42);
        let next = test_id(43);
        send(&format!("source:claude:42:start:{id}"));
        send(&format!("source:claude:41:end:{id}"));
        send("fg:claude:42");
        assert_eq!(proxy.state.lock().take().thread.as_ref(), Some(&id));
        send(&format!("source:claude:42:end:{id}"));
        send(&format!("source:claude:42:start:{next}"));
        send(&format!("source:claude:42:running:{next}"));
        send(&format!("source:claude:42:pre_tool:{id}"));
        send(&format!("source:claude:42:post_tool:{id}"));
        send(&format!("source:claude:42:end:{id}"));
        let update = proxy.state.lock().take();
        assert_eq!(update.thread.as_ref(), Some(&next));
        assert_eq!(update.status, Status::Running);
        send(&format!("source:claude:42:end:{next}"));
        assert!(proxy.state.lock().take().thread.is_none());
        send("exit:0");
        assert_eq!(proxy.state.lock().take().ended.unwrap().thread, Some(next));
    }

    #[test]
    fn claude_unsigned_interrupts_check_the_prompt_without_claiming_ownership() {
        for (event, expected) in [("clear", Status::Idle), ("failed", Status::Failed)] {
            for signed in [false, true] {
                let session = Session::dormant();
                let proxy = &session.proxy;
                proxy.state.lock().binding = Binding::new(KEY.into());
                let id = test_id(52);
                proxy.private_osc(monitor("fg:claude:42").as_bytes());
                let current = "A".repeat(43) + "=";
                let old = "B".repeat(42) + "A=";
                let unsigned = |event: &str, detail: &str| {
                    proxy.private_osc(format!("7502;claude;{event};{id}{detail}").as_bytes());
                    proxy.state.lock().take()
                };
                if signed {
                    proxy.private_osc(
                        monitor(&format!("source:claude:42:running:{id};{current}")).as_bytes(),
                    );
                    proxy.private_osc(
                        monitor(&format!("source:claude:42:approval:{id};key;WA==")).as_bytes(),
                    );
                } else {
                    unsigned("running", &format!(";{current}"));
                    unsigned("approval", "");
                }
                proxy.private_osc(format!("7502;claude;{event};;{old}").as_bytes());
                assert_eq!(proxy.state.lock().take().status, Status::Waiting);
                for key in [&old[..], "bad", "extra;data"] {
                    let update = unsigned(event, &format!(";{key}"));
                    assert_eq!(update.status, Status::Waiting);
                    assert_eq!(update.thread.is_some(), signed);
                }
                assert_eq!(unsigned(event, &format!(";{current}")).status, expected);
            }
        }
    }

    #[test]
    fn claude_compaction_preserves_the_current_prompt_and_approval() {
        for (event, expected) in [("clear", Status::Idle), ("failed", Status::Failed)] {
            let session = Session::dormant();
            let proxy = &session.proxy;
            proxy.state.lock().binding = Binding::new(KEY.into());
            let id = test_id(50);
            let other = test_id(51);
            proxy.private_osc(monitor("fg:claude:42").as_bytes());
            let send = |event: &str, data: &str| {
                let body = format!("source:claude:42:{event}:{id}{data}");
                proxy.private_osc(monitor(&body).as_bytes());
                proxy.state.lock().take()
            };
            assert_eq!(send("compact", "").thread.as_ref(), Some(&id));
            for prompt in [";a", ";b", ";c"] {
                assert_eq!(send("running", prompt).status, Status::Running);
            }
            assert_eq!(send("compact", "").status, Status::Running);
            send("pre_tool", ";call;key");
            send("approval", ";key;WA==");
            for update in [send("compact", ""), send(event, ";a"), send(event, ";b")] {
                assert_eq!(update.status, Status::Waiting);
                assert_eq!(update.reply_preview.as_deref(), Some("X"));
            }
            assert_eq!(send("post_tool", ";call").status, Status::Running);
            send("approval", ";new");
            assert_eq!(send(event, ";c").status, expected);
            send("running", ";d");
            assert_eq!(send(event, "").status, expected);
            send("running", ";e");
            send("running", "");
            assert_eq!(send(event, ";f").status, expected);
            send("running", ";g");
            assert_eq!(send("start", "").status, Status::Idle);
            assert_eq!(send(event, ";h").status, expected);
            send("running", ";i");
            proxy.private_osc(monitor(&format!("source:claude:42:compact:{other}")).as_bytes());
            let switched = proxy.state.lock().take();
            assert_eq!(switched.thread.as_ref(), Some(&other));
            assert_eq!(switched.status, Status::Idle);
        }
    }

    #[test]
    fn claude_parallel_approvals_track_calls_until_the_batch_ends() {
        let session = Session::dormant();
        let proxy = &session.proxy;
        proxy.state.lock().binding = Binding::new(KEY.into());
        let id = test_id(44);
        proxy.private_osc(monitor("fg:claude:42").as_bytes());
        let send = |event: &str, data: &str| {
            let body = format!("source:claude:42:{event}:{id}{data}");
            proxy.private_osc(monitor(&body).as_bytes());
            proxy.state.lock().take()
        };
        send("start", "");
        send("pre_tool", ";a;shell-one");
        send("pre_tool", ";b;shell-two");
        send("pre_tool", ";c;shell-three");
        send("approval", ";shell-one;WA==");
        send("approval", ";shell-two;WQ==");
        proxy.private_osc(format!("7502;claude;post_tool;{id}").as_bytes());
        assert_eq!(proxy.state.lock().take().status, Status::Waiting);
        let pending = send("post_tool", ";c");
        assert_eq!(pending.status, Status::Waiting);
        assert_eq!(pending.reply_preview.as_deref(), Some("X"));
        let remaining = send("post_tool", ";a");
        assert_eq!(remaining.status, Status::Waiting);
        assert_eq!(remaining.reply_preview.as_deref(), Some("Y"));
        assert_eq!(send("post_tool", ";b").status, Status::Running);
        send("batch", "");

        send("pre_tool", ";d;identical");
        send("approval", ";identical");
        send("pre_tool", ";e;identical");
        assert_eq!(send("post_tool", ";e").status, Status::Waiting);
        assert_eq!(send("post_tool", ";d").status, Status::Waiting);
        assert_eq!(send("batch", "").status, Status::Running);
        send("pre_tool", ";a;duplicate");
        send("approval", ";duplicate");
        send("approval", ";duplicate");
        assert_eq!(send("post_tool", ";a").status, Status::Waiting);
        assert_eq!(send("batch", "").status, Status::Running);
        send("pre_tool", ";g;reused");
        send("post_tool", ";g");
        send("pre_tool", ";h;reused");
        send("approval", ";reused");
        assert_eq!(send("post_tool", ";h").status, Status::Running);
        send("approval", ";unknown");
        assert_eq!(send("post_tool", ";unknown").status, Status::Waiting);
        send("clear", "");
        assert_eq!(send("pre_tool", ";f;identical").status, Status::Running);
        send("approval", ";identical");
        send("done", ";Wg==");
        assert_eq!(send("post_tool", ";f").status, Status::Done);
        assert_eq!(send("batch", "").reply_preview.as_deref(), Some("Z"));
    }

    #[test]
    fn claude_tool_reports_cannot_switch_sessions_or_preempt_a_question() {
        let session = Session::dormant();
        let proxy = &session.proxy;
        proxy.state.lock().binding = Binding::new(KEY.into());
        let send = |body: &str| proxy.private_osc(monitor(body).as_bytes());
        let id = test_id(42);
        let other = test_id(43);
        send("fg:claude:42");
        send(&format!("source:claude:42:pre_tool:{id}"));
        assert!(proxy.state.lock().take().thread.is_none());
        send(&format!("source:claude:42:start:{id}"));
        send(&format!("source:claude:42:pre_tool:{id}"));
        assert_eq!(proxy.state.lock().take().status, Status::Running);
        send(&format!("source:claude:42:waiting:{id};WA=="));
        send(&format!("source:claude:42:pre_tool:{id}"));
        send(&format!("source:claude:42:post_tool:{other}"));
        send(&format!("source:claude:41:post_tool:{id}"));
        let update = proxy.state.lock().take();
        assert_eq!(update.thread.as_ref(), Some(&id));
        assert_eq!(update.status, Status::Waiting);
        assert_eq!(update.reply_preview.as_deref(), Some("X"));
        send(&format!("source:claude:42:post_tool:{id}"));
        let update = proxy.state.lock().take();
        assert_eq!(update.status, Status::Running);
        assert!(update.reply_preview.is_none());
    }

    #[test]
    fn restart_requires_the_exact_signed_owner_at_exit() {
        let session = Session::dormant();
        let proxy = &session.proxy;
        proxy.state.lock().binding = Binding::new(KEY.into());
        let id = test_id(42);
        let start = || {
            proxy.private_osc(monitor("fg:pi:42").as_bytes());
            proxy.private_osc(monitor(&format!("source:pi:42:start:{id}")).as_bytes());
        };
        start();
        assert!(!session.can_restart());
        proxy.private_osc(monitor("cwd:L3RtcA==").as_bytes());
        proxy.private_osc(monitor("fg:").as_bytes());
        proxy.private_osc(monitor("exit:0").as_bytes());
        proxy.private_osc(monitor("cwd:Lw==").as_bytes());
        assert!(!session.can_restart());
        let update = proxy.state.lock().take();
        assert!(session.can_restart());
        assert!(update.agent.is_none() && update.thread.is_none());
        let ended = update.ended.unwrap();
        assert_eq!(ended.cwd.as_deref(), Some("/tmp"));
        assert_eq!(ended.thread.as_ref(), Some(&id));
        assert!(proxy.state.lock().take().ended.is_none());

        proxy.private_osc(monitor("fg:pi:43").as_bytes());
        proxy.private_osc(format!("7502;pi;start;{id}").as_bytes());
        proxy.private_osc(monitor("exit:1").as_bytes());
        assert!(proxy.state.lock().take().ended.unwrap().thread.is_none());

        start();
        proxy.private_osc(monitor("source:pi:43").as_bytes());
        proxy.private_osc(monitor("fg:").as_bytes());
        assert!(proxy.state.lock().take().ended.unwrap().thread.is_none());

        start();
        proxy.private_osc(monitor("exit:0").as_bytes());
        proxy.private_osc(monitor("fg:claude:44").as_bytes());
        assert!(proxy.state.lock().take().ended.is_none());
        proxy.send_event(Event::PtyError);
        let update = proxy.state.lock().take();
        assert!(update.exited);
        assert_eq!(update.ended.unwrap().agent, Agent::Claude);
    }

    #[test]
    fn shell_eof_requires_an_exit_and_no_later_input() {
        for (later, event, closes) in [
            (false, Event::Exit, true),
            (false, Event::PtyError, false),
            (true, Event::Exit, false),
        ] {
            let session = Session::dormant();
            session.input(vec![4]);
            assert!(!session.proxy.state.lock().take().exited);
            if later {
                session.input(b"exit\r".to_vec());
            }
            session.proxy.send_event(event);
            let update = session.proxy.state.lock().take();
            assert!(update.exited);
            assert_eq!(update.shell_eof, closes);
        }
    }

    #[test]
    fn shell_eof_counts_while_a_client_that_ended_still_seems_to_run() {
        // The monitor only samples the foreground. The shell can read Ctrl+D before the sample
        // that shows the end of the client, and exit before or after it.
        for sampled in [false, true] {
            let session = Session::dormant();
            let proxy = &session.proxy;
            proxy.state.lock().binding = Binding::new(KEY.into());
            proxy.private_osc(monitor("fg:claude:42").as_bytes());
            session.input(vec![4]);
            if sampled {
                proxy.private_osc(monitor("fg:").as_bytes());
            }
            proxy.send_event(Event::Exit);
            let update = proxy.state.lock().take();
            assert!(update.exited && update.shell_eof, "sampled: {sampled}");
        }
    }

    #[test]
    fn a_client_that_took_eof_does_not_close_a_shell_that_ends_later() {
        let session = Session::dormant();
        session.input(vec![4]);
        let mut state = session.proxy.state.lock();
        state.eof_sent = state.eof_sent.unwrap().checked_sub(EOF_LIMIT);
        assert!(state.eof_sent.is_some());
        state.record(Event::Exit);
        let update = state.take();
        assert!(update.exited && !update.shell_eof);
    }

    #[test]
    fn reply_preview_stays_with_its_signed_turn_and_out_of_the_title() {
        let session = Session::dormant();
        let proxy = &session.proxy;
        proxy.state.lock().binding = Binding::new(KEY.into());
        let send = |body: &str| proxy.private_osc(monitor(body).as_bytes());
        let first = test_id(42);
        let other = test_id(43);
        for agent in ["pi", "claude"] {
            let event = |value: &str| send(&format!("source:{agent}:42:{value}"));
            send(&format!("fg:{agent}:42"));
            event(&format!("running:{first}"));
            event(&format!("done:{other};WA=="));
            assert!(proxy.state.lock().take().reply_preview.is_none());
            event(&format!("done:{first};5Lit5paH"));
            let update = proxy.state.lock().take();
            assert_eq!(update.status, Status::Done);
            assert_eq!(update.thread, Some(first.clone()));
            assert_eq!(update.reply_preview.as_deref(), Some("中文"));
            assert!(update.conversation_title.is_none());
            event(&format!("running:{first}"));
            assert!(proxy.state.lock().take().reply_preview.is_none());
            event(&format!("done:{first};CgBh"));
            assert!(proxy.state.lock().take().reply_preview.is_none());
            event(&format!("done:{first};WA=="));
            event(&format!("start:{other}"));
            assert!(proxy.state.lock().take().reply_preview.is_none());
            event(&format!("done:{other};WA=="));
            send("fg:");
            assert!(proxy.state.lock().take().reply_preview.is_none());
        }
    }

    #[test]
    fn automatic_resume_requires_the_signed_foreground_conversation() {
        let session = Session::dormant();
        let proxy = &session.proxy;
        proxy.state.lock().binding = Binding::new(KEY.into());
        let first = test_id(42);
        let other = test_id(43);
        let start = |id: &SessionId| proxy.private_osc(format!("7502;pi;start;{id}").as_bytes());
        proxy.private_osc(monitor(&format!("source:pi:42:start:{first}")).as_bytes());
        proxy.private_osc(monitor(&format!("source:pi:42:done:{other}")).as_bytes());
        assert!(session.resume_target(None).is_none());
        proxy.private_osc(monitor("fg:pi:42").as_bytes());
        assert_eq!(
            session.resume_target(None),
            Some((Agent::Pi, first.clone(), false))
        );
        proxy.private_osc(monitor(&format!("source:pi:42:done:{other}")).as_bytes());
        assert_eq!(
            session.resume_target(None),
            Some((Agent::Pi, first.clone(), false))
        );
        start(&other);
        assert!(session.resume_target(None).is_none());
        proxy.private_osc(monitor("fg:pi:43").as_bytes());
        start(&first);
        assert!(session.resume_target(None).is_none());
        proxy.private_osc(monitor("exit:0").as_bytes());
        assert!(session.resume_target(Some((Agent::Pi, first))).is_none());
    }

    #[test]
    fn an_unverified_conversation_blocks_old_resume_targets_and_late_bindings() {
        let session = Session::dormant();
        let proxy = &session.proxy;
        proxy.state.lock().binding = Binding::new(KEY.into());
        let restored = test_id(42);
        let other = test_id(43);
        let pending = Some((Agent::Pi, restored.clone()));
        proxy.private_osc(monitor("fg:pi:42").as_bytes());
        assert!(session.resume_target(pending.clone()).is_some());
        // Signing failed: the client reports another conversation without proof.
        proxy.private_osc(format!("7502;pi;start;{other}").as_bytes());
        assert!(session.resume_target(pending.clone()).is_none());
        let update = proxy.state.lock().take();
        assert_eq!(
            (update.agent, update.thread.as_ref()),
            (Some(Agent::Pi), None)
        );
        assert!(update.unverified);
        // A late signed report of the old conversation cannot bind it again.
        proxy.private_osc(monitor(&format!("source:pi:42:done:{restored}")).as_bytes());
        assert!(session.resume_target(pending.clone()).is_none());
        // A signed switch is proof again.
        proxy.private_osc(monitor(&format!("source:pi:42:start:{other}")).as_bytes());
        assert_eq!(
            session.resume_target(pending),
            Some((Agent::Pi, other, false))
        );
    }

    fn monitor(body: &str) -> String {
        let mac = n2n_protocol::reports::signature(body, KEY.as_bytes());
        format!("7506;{body}:{mac}")
    }

    #[test]
    fn delayed_input_stops_at_an_early_adapter_or_non_uuid_switch() {
        let (session, _) = Session::pending(WindowSize {
            num_cols: 20,
            num_lines: 4,
            cell_width: 8,
            cell_height: 16,
        });
        let proxy = &session.proxy;
        proxy.state.lock().binding = Binding::new(KEY.into());
        proxy.private_osc(monitor("fg:claude:42").as_bytes());
        let claude = session.input_target(Some(Agent::Claude), None).unwrap();
        proxy.private_osc(monitor("source:pi:43").as_bytes());
        proxy.private_osc(monitor("source:pi:43:start:sid_a").as_bytes());
        assert!(!claude.deliver(&session, |_| b"old".to_vec()));
        assert!(session.input_target(Some(Agent::Claude), None).is_none());
        proxy.private_osc(monitor("fg:pi:43").as_bytes());
        let pi = session.input_target(Some(Agent::Pi), None).unwrap();
        proxy.private_osc(monitor("source:pi:43:start:sid_b").as_bytes());
        assert!(!pi.deliver(&session, |_| b"old".to_vec()));
        // A new Pi session can replace a candidate before the first monitor tick.
        proxy.private_osc(monitor("fg:").as_bytes());
        proxy.private_osc(monitor("source:pi:44").as_bytes());
        proxy.private_osc(monitor("source:pi:44:start:sid_a").as_bytes());
        proxy.state.lock().take();
        let pending = session.input_target(None, None).unwrap();
        proxy.private_osc(monitor("source:pi:44").as_bytes());
        proxy.private_osc(monitor("source:pi:44:start:sid_b").as_bytes());
        assert!(!pending.deliver(&session, |_| b"stale".to_vec()));
        assert_ne!(
            proxy.state.lock().take().input_generation,
            pending.generation()
        );
        assert!(
            matches!(&proxy.endpoint.lock().writer, Writer::Starting(bytes) if bytes.is_empty())
        );
    }

    #[test]
    fn handoff_requires_the_same_idle_client_and_bracketed_paste_at_delivery() {
        let (session, _) = Session::pending(WindowSize {
            num_cols: 20,
            num_lines: 4,
            cell_width: 8,
            cell_height: 16,
        });
        let proxy = &session.proxy;
        proxy.state.lock().binding = Binding::new(KEY.into());
        let send = |body: &str| proxy.private_osc(monitor(body).as_bytes());
        let id = test_id(1);
        send("fg:pi:42");
        send(&format!("source:pi:42:start:{id}"));
        let target = session
            .input_target(Some(Agent::Pi), Some(id.clone()))
            .unwrap();
        let deliver = || target.deliver_handoff(&session, b"draft".to_vec());
        assert!(!deliver());
        let mut parser: alacritty_terminal::vte::ansi::Processor = Default::default();
        parser.advance(&mut *session.grid_lock(), b"\x1b[?2004h");
        send(&format!("source:pi:42:running:{id}"));
        assert!(!deliver());
        send(&format!("source:pi:42:done:{id}"));
        assert!(deliver());
        send("fg:");
        assert!(!deliver());
        send("fg:claude:43");
        send(&format!("source:claude:43:start:{id}"));
        send(&format!("source:claude:43:end:{id}"));
        assert!(session.input_target(Some(Agent::Claude), None).is_none());
        let next = test_id(2);
        send(&format!("source:claude:43:start:{next}"));
        assert!(
            session
                .input_target(Some(Agent::Claude), Some(next))
                .unwrap()
                .deliver_handoff(&session, b"new".to_vec())
        );
        assert!(
            matches!(&proxy.endpoint.lock().writer, Writer::Starting(bytes) if bytes == b"draftnew")
        );
    }

    #[test]
    fn delayed_input_is_bound_to_one_pty_group_and_conversation() {
        let (session, _) = Session::pending(WindowSize {
            num_cols: 20,
            num_lines: 4,
            cell_width: 8,
            cell_height: 16,
        });
        let proxy = &session.proxy;
        proxy.state.lock().binding = Binding::new(KEY.into());
        let shell = session.input_target(None, None).unwrap();
        assert!(!shell.matches(&Session::dormant()));
        proxy.private_osc(monitor("fg:pi:42").as_bytes());
        let agent = Some(Agent::Pi);
        let first = test_id(1);
        let second = test_id(2);
        let report = |group: u32, event: &str, id: &SessionId| {
            proxy.private_osc(monitor(&format!("source:pi:{group}:{event}:{id}")).as_bytes())
        };
        let start = |id: &SessionId| report(42, "start", id);
        start(&first);
        let target = session.input_target(agent, Some(first.clone())).unwrap();
        report(42, "running", &first);
        assert!(target.deliver(&session, |_| b"ok".to_vec()));
        start(&second);
        assert!(session.input_target(agent, Some(first.clone())).is_none());
        assert!(!target.matches(&session));
        start(&first);
        assert!(!target.deliver(&session, |_| b"stale".to_vec()));
        let resumed = session.input_target(agent, Some(first.clone())).unwrap();
        proxy.state.lock().take();
        proxy.private_osc(monitor("fg:pi:43").as_bytes());
        report(43, "start", &first);
        assert!(!resumed.matches(&session));
        assert_ne!(
            proxy.state.lock().take().input_generation,
            resumed.generation()
        );
        proxy.private_osc(monitor("fg:").as_bytes());
        assert!(!shell.matches(&session));
        assert!(matches!(&proxy.endpoint.lock().writer, Writer::Starting(bytes) if bytes == b"ok"));
    }

    #[test]
    fn control_signals_require_the_owning_pty_and_valid_fields() {
        use base64::{Engine as _, engine::general_purpose::STANDARD};
        let (proxy, _) = Proxy::new(WindowSize {
            num_cols: 20,
            num_lines: 4,
            cell_width: 8,
            cell_height: 16,
        });
        let path = "/tmp/目录:project;1";
        let cwd = format!("cwd:{}", STANDARD.encode(path));
        let check_unchanged = || {
            let mut state = proxy.state.lock();
            let update = state.take();
            assert_eq!(update.cwd, None);
            assert_eq!(update.title, None);
            assert_eq!(update.agent, Some(Agent::Pi));
            assert_eq!(update.status, Status::Running);
            assert_eq!(state.launcher, Some(42));
        };
        {
            let mut state = proxy.state.lock();
            state.binding = Binding::new("another-pty".into());
            state.launcher = Some(42);
            state.activity.foreground(Some(Agent::Pi));
            state.activity.report("pi", "running", "");
        }
        for title in ["n2n:fg:claude", "n2n:fg:", "n2n:cwd:/tmp", "n2n:exit:1"] {
            proxy.send_event(Event::Title(title.into()));
            check_unchanged();
        }
        for body in ["fg:claude", "fg:", &cwd, "exit:1"] {
            proxy.private_osc(monitor(body).as_bytes());
            check_unchanged();
        }
        proxy.state.lock().binding = Binding::new(KEY.into());
        for body in [
            "fg:other",
            "fg:pi:0",
            "fg:pi:bad",
            "fg:pi:42:1",
            "exit:256",
            "cwd:!",
            "cwd:Ly8=",
            "cwd:Lwo=",
            "cwd:Li4=",
        ] {
            proxy.private_osc(monitor(body).as_bytes());
            check_unchanged();
        }
        proxy.private_osc(monitor("fg:pi").replace("fg:pi", "fg:agy").as_bytes());
        check_unchanged();
        proxy.private_osc(monitor(&cwd).as_bytes());
        assert_eq!(proxy.state.lock().take().cwd.as_deref(), Some(path));
        proxy.private_osc(monitor("exit:127").as_bytes());
        let mut state = proxy.state.lock();
        let update = state.take();
        assert_eq!(update.agent, None);
        assert_eq!(update.status, Status::Failed);
        assert_eq!(state.launcher, None);
        assert!(update.command_exited);
        assert!(!state.take().command_exited);
    }

    #[test]
    fn replacing_the_foreground_group_clears_only_the_previous_client() {
        let (proxy, _) = Proxy::new(WindowSize {
            num_cols: 20,
            num_lines: 4,
            cell_width: 8,
            cell_height: 16,
        });
        proxy.state.lock().binding = Binding::new(KEY.into());
        let send = |body: &str| proxy.private_osc(monitor(body).as_bytes());
        let id = test_id(7);
        send("fg:pi");
        send("fg:pi:42");
        send(&format!("source:pi:42:start:{id}"));
        proxy.private_osc(format!("7505;pi;{id};VGVzdA==").as_bytes());
        proxy.private_osc(format!("7502;pi;waiting;{id}").as_bytes());
        proxy.private_osc(monitor("fg:pi:42").replace("42:", "43:").as_bytes());
        let first = proxy.state.lock().take();
        assert_eq!(first.thread.as_ref(), Some(&id));
        assert_eq!(first.conversation_title.as_deref(), Some("Test"));
        assert_eq!(first.status, Status::Waiting);

        // The next Pi bypassed the extension, with no shell sample between them.
        send("fg:pi:43");
        let second = proxy.state.lock().take();
        assert_eq!(second.agent, Some(Agent::Pi));
        assert_eq!(second.thread, None);
        assert_eq!(second.conversation_title, None);
        assert_eq!(second.title.as_deref(), Some(""));
        assert_eq!(second.status, Status::Idle);

        // A short-lived adapter may start and exit between two shell samples.
        send("fg:");
        send("source:pi:43");
        proxy.private_osc(format!("7502;pi;start;{id}").as_bytes());
        let shell = proxy.state.lock().take();
        assert_eq!((shell.agent, shell.thread), (None, None));

        // An early adapter report and the next monitor tick name the same owner.
        send("source:pi:44");
        let next = test_id(8);
        send(&format!("source:pi:44:start:{next}"));
        send(&format!("source:pi:44:running:{next}"));
        assert_eq!(proxy.state.lock().take().thread, None);
        send("fg:pi:44");
        send("source:pi:44");
        let third = proxy.state.lock().take();
        assert_eq!(third.thread, Some(next));
        assert_eq!(third.status, Status::Running);
    }

    #[test]
    fn claude_stop_checks_the_live_footer_even_before_wakeup() {
        let (session, _rx) = Session::pending(WindowSize {
            num_cols: 80,
            num_lines: 4,
            cell_width: 8,
            cell_height: 16,
        });
        let proxy = &session.proxy;
        proxy.state.lock().binding = Binding::new(KEY.into());
        let send = |body: &str| proxy.private_osc(monitor(body).as_bytes());
        let id = test_id(42);
        send("fg:claude:42");
        send(&format!("source:claude:42:running:{id}"));
        let mut parser: alacritty_terminal::vte::ansi::Processor =
            alacritty_terminal::vte::ansi::Processor::new();
        parser.advance(
            &mut *session.term.lock(),
            "❯ \r\n  esc to interrupt".as_bytes(),
        );
        send(&format!("source:claude:42:done:{id};WA=="));
        let update = session.take_update(&crate::colors::DARK).unwrap();
        assert!(!update.output);
        assert_eq!(update.status, Status::Running);
        assert!(update.reply_preview.is_none());
        parser.advance(&mut *session.term.lock(), b"\r\x1b[2K? for shortcuts");
        proxy.send_event(Event::Wakeup);
        let update = session.take_update(&crate::colors::DARK).unwrap();
        assert_eq!(update.status, Status::Done);
        assert_eq!(update.reply_preview.as_deref(), Some("X"));
    }

    #[test]
    fn native_events_follow_foreground_changes_at_every_read_boundary() {
        use alacritty_terminal::vte::ansi::Processor;
        let id = test_id(7);
        let packet = format!(
            "\x1b]{}\x07\x1b]7502;claude;running;old\x07\
             \x1b]633;D;0\x07\x1b]{}\x07\x1b]{}\x07\
             \x1b]7505;pi;{id};VGVzdA==\x1b\\\x1b]7502;pi;waiting;{id}\x07\
             \x1b]7502;claude;done;old\x07",
            monitor("fg:claude"),
            monitor("fg:pi:42"),
            monitor(&format!("source:pi:42:start:{id}")),
        );
        let exit = format!(
            "\x1b[?2026h\x1b]7502;pi;done;\x07\x1b]{}\x07",
            monitor("exit:0")
        );
        for i in 0..=packet.len() {
            let (session, _) = Session::pending(WindowSize {
                num_cols: 20,
                num_lines: 4,
                cell_width: 8,
                cell_height: 16,
            });
            session.proxy.state.lock().binding = Binding::new(KEY.into());
            let mut parser: Processor = Processor::new();
            let (left, right) = packet.as_bytes().split_at(i);
            for chunk in [left, right] {
                parser.advance(&mut *session.term.lock(), chunk);
            }
            let update = session.take_update(&crate::colors::DARK).unwrap();
            assert_eq!(update.agent, Some(Agent::Pi), "split at {i}");
            assert_eq!(update.thread, Some(id.clone()), "split at {i}");
            assert_eq!(update.conversation_title.as_deref(), Some("Test"));
            assert_eq!(update.status, Status::Waiting);
            parser.advance(&mut *session.term.lock(), exit.as_bytes());
            assert_eq!(
                session.proxy.state.lock().activity.current(),
                Status::Waiting
            );
            parser.advance(&mut *session.term.lock(), b"\x1b[?2026l");
            assert_eq!(session.proxy.state.lock().activity.agent(), None);
        }
    }

    #[test]
    fn osc_52_copies_to_the_clipboard() {
        let (session, _rx) = Session::pending(WindowSize {
            num_cols: 80,
            num_lines: 24,
            cell_width: 8,
            cell_height: 16,
        });
        let mut parser: alacritty_terminal::vte::ansi::Processor =
            alacritty_terminal::vte::ansi::Processor::new();
        // base64 of "copied".
        parser.advance(&mut *session.term.lock(), b"\x1b]52;c;Y29waWVk\x07");
        let update = session.take_update(&crate::colors::DARK).unwrap();
        assert_eq!(update.copy.as_deref(), Some("copied"));
    }

    fn wait_for_replies(session: &Session) {
        let start = Instant::now();
        while !session.proxy.state.lock().replies.is_empty() {
            assert!(start.elapsed() < Duration::from_secs(5));
            session.take_update(&crate::colors::DARK);
            std::thread::sleep(Duration::from_millis(1));
        }
    }

    const READS: LaunchPolicy = LaunchPolicy {
        auto_approve: [false; Agent::ALL.len()],
        clipboard_read: true,
        #[cfg(windows)]
        append_windows_system_path: true,
        isolate_extensions: false,
    };

    #[test]
    fn osc_52_reads_are_ignored_unless_the_user_allows_them() {
        for (policy, answered) in [(LaunchPolicy::default(), false), (READS, true)] {
            let (session, _rx) = Session::pending(WindowSize {
                num_cols: 80,
                num_lines: 24,
                cell_width: 8,
                cell_height: 16,
            });
            session.allow_clipboard(&policy);
            let mut parser: alacritty_terminal::vte::ansi::Processor = Default::default();
            // The device attributes request shows that the rest of the output was handled.
            parser.advance(&mut *session.term.lock(), b"\x1b]52;c;?\x07\x1b[c");
            wait_for_replies(&session);
            let Writer::Starting(sent) = &session.proxy.endpoint.lock().writer else {
                panic!("the session started");
            };
            let sent = String::from_utf8_lossy(sent);
            assert_eq!(sent.starts_with("\x1b]52;"), answered, "{sent:?}");
            assert!(sent.ends_with("\x1b[?6c"), "{sent:?}");
        }
    }

    #[test]
    fn osc_52_reads_return_a_copy_the_ui_has_not_written_yet() {
        let (session, _rx) = Session::pending(WindowSize {
            num_cols: 80,
            num_lines: 24,
            cell_width: 8,
            cell_height: 16,
        });
        session.allow_clipboard(&READS);
        let mut parser: alacritty_terminal::vte::ansi::Processor =
            alacritty_terminal::vte::ansi::Processor::new();
        // base64 of "copied", written and read back in one batch.
        parser.advance(
            &mut *session.term.lock(),
            b"\x1b]52;c;Y29waWVk\x07\x1b]52;c;?\x07",
        );
        wait_for_replies(&session);
        let Writer::Starting(sent) = &session.proxy.endpoint.lock().writer else {
            panic!("the session started");
        };
        assert_eq!(String::from_utf8_lossy(sent), "\x1b]52;c;Y29waWVk\x07");
    }

    #[test]
    fn osc_52_reads_are_answered_in_order() {
        let (session, _rx) = Session::pending(WindowSize {
            num_cols: 80,
            num_lines: 24,
            cell_width: 8,
            cell_height: 16,
        });
        session.allow_clipboard(&READS);
        let mut parser: alacritty_terminal::vte::ansi::Processor =
            alacritty_terminal::vte::ansi::Processor::new();
        // Programs probe OSC 52 reads with a device attributes request as a sentinel.
        parser.advance(&mut *session.term.lock(), b"\x1b]52;c;?\x07\x1b[c");
        wait_for_replies(&session);
        let Writer::Starting(sent) = &session.proxy.endpoint.lock().writer else {
            panic!("the session started");
        };
        let sent = String::from_utf8_lossy(sent).into_owned();
        assert!(sent.starts_with("\x1b]52;c;"), "{sent:?}");
        assert!(sent.ends_with("\x1b[?6c"), "{sent:?}");
    }

    #[test]
    fn clipboard_store_waits_for_an_earlier_system_read() {
        use alacritty_terminal::term::ClipboardType;
        let (session, _rx) = Session::pending(WindowSize {
            num_cols: 80,
            num_lines: 24,
            cell_width: 8,
            cell_height: 16,
        });
        let (resume, blocked) = async_channel::bounded(1);
        session
            .proxy
            .send_event(Event::ColorRequest(1, Arc::new(|_| "color".into())));
        session.proxy.read_clipboard(Arc::new(move |_| {
            blocked.recv_blocking().unwrap();
            "before".into()
        }));
        session.proxy.send_event(Event::ClipboardStore(
            ClipboardType::Clipboard,
            "after".into(),
        ));
        session.proxy.read_clipboard(Arc::new(str::to_owned));
        assert!(
            session
                .take_update(&crate::colors::DARK)
                .unwrap()
                .copy
                .is_none()
        );
        resume.send_blocking(()).unwrap();
        let start = Instant::now();
        while !session.proxy.state.lock().replies.is_empty() {
            assert!(start.elapsed() < Duration::from_secs(5));
            std::thread::sleep(Duration::from_millis(1));
        }
        assert_eq!(
            session
                .take_update(&crate::colors::DARK)
                .unwrap()
                .copy
                .as_deref(),
            Some("after")
        );
        let Writer::Starting(sent) = &session.proxy.endpoint.lock().writer else {
            panic!()
        };
        assert_eq!(sent, b"colorbeforeafter");
    }

    #[test]
    fn blocked_clipboard_does_not_stall_input_or_reorder_replies() {
        let (session, _rx) = Session::pending(WindowSize {
            num_cols: 80,
            num_lines: 24,
            cell_width: 8,
            cell_height: 16,
        });
        let (started, reading) = std::sync::mpsc::channel();
        let (resume, blocked) = async_channel::bounded(1);
        session.proxy.state.lock().pending_copy = Some("first".into());
        {
            let _grid = session.term.lock();
            session.proxy.read_clipboard(Arc::new(move |copy| {
                started.send(()).unwrap();
                blocked.recv_blocking().unwrap();
                copy.into()
            }));
            session
                .proxy
                .send_event(Event::ColorRequest(1, Arc::new(|_| "color".into())));
            session.proxy.state.lock().pending_copy = Some("second".into());
            session.proxy.read_clipboard(Arc::new(str::to_owned));
            session.proxy.send_event(Event::PtyWrite("end".into()));
        }
        reading.recv_timeout(Duration::from_secs(3)).unwrap();
        session.input(b"key".to_vec());
        session.take_update(&crate::colors::DARK).unwrap();
        resume.send_blocking(()).unwrap();
        wait_for_replies(&session);
        let Writer::Starting(sent) = &session.proxy.endpoint.lock().writer else {
            panic!()
        };
        assert_eq!(sent, b"keyfirstcolorsecondend");
    }

    #[test]
    fn replies_follow_a_pending_color_reply() {
        let (session, _rx) = Session::pending(WindowSize {
            num_cols: 80,
            num_lines: 24,
            cell_width: 8,
            cell_height: 16,
        });
        let mut parser: alacritty_terminal::vte::ansi::Processor =
            alacritty_terminal::vte::ansi::Processor::new();
        // Programs probe colors with a device attributes request as a sentinel.
        parser.advance(&mut *session.term.lock(), b"\x1b]11;?\x07\x1b[c");
        session.take_update(&crate::colors::DARK).unwrap();
        let Writer::Starting(sent) = &session.proxy.endpoint.lock().writer else {
            panic!("the session started");
        };
        let sent = String::from_utf8_lossy(sent).into_owned();
        assert!(sent.starts_with("\x1b]11;rgb:"), "{sent:?}");
        assert!(sent.ends_with("\x1b[?6c"), "{sent:?}");
    }

    #[test]
    fn a_reply_parsed_while_colors_are_answered_waits_for_them() {
        let (session, _rx) = Session::pending(WindowSize {
            num_cols: 80,
            num_lines: 24,
            cell_width: 8,
            cell_height: 16,
        });
        let term = Arc::clone(&session.term);
        let program = std::thread::spawn(move || {
            let mut parser: alacritty_terminal::vte::ansi::Processor =
                alacritty_terminal::vte::ansi::Processor::new();
            // A program can write the query and its sentinel separately.
            for _ in 0..20000 {
                parser.advance(&mut *term.lock(), b"\x1b]11;?\x07");
                parser.advance(&mut *term.lock(), b"\x1b[c");
            }
        });
        while !program.is_finished() {
            session.take_update(&crate::colors::DARK);
        }
        program.join().unwrap();
        while !session.proxy.state.lock().replies.is_empty() {
            session.take_update(&crate::colors::DARK);
        }
        let Writer::Starting(sent) = &session.proxy.endpoint.lock().writer else {
            panic!("the session started");
        };
        let sent = String::from_utf8_lossy(sent).into_owned();
        // The flood limit drops color queries when the UI falls behind. Every color reply
        // that is sent must still come before the reply parsed after it.
        let colors = sent.matches("\x1b]11;rgb:").count();
        let pair = "\x1b]11;rgb:1010/1111/1414\x07\x1b[?6c";
        assert_eq!(sent.matches("\x1b[?6c").count(), 20000);
        assert!(colors > 0);
        assert_eq!(
            sent.matches(pair).count(),
            colors,
            "a reply overtook a color reply"
        );
    }

    #[test]
    fn color_requests_follow_scheme_and_osc_overrides() {
        let (session, _rx) = Session::pending(WindowSize {
            num_cols: 80,
            num_lines: 24,
            cell_width: 8,
            cell_height: 16,
        });
        let mut parser: alacritty_terminal::vte::ansi::Processor =
            alacritty_terminal::vte::ansi::Processor::new();
        parser.advance(
            &mut *session.term.lock(),
            b"\x1b]11;?\x07\x1b]12;?\x07\x1b]4;1;?\x07",
        );
        session
            .take_update(crate::colors::Scheme::OneDark.palette(true))
            .unwrap();
        parser.advance(
            &mut *session.term.lock(),
            b"\x1b]4;1;#123456\x07\x1b]4;1;?\x07\x1b]10;?\x07",
        );
        session
            .take_update(crate::colors::Scheme::Dracula.palette(false))
            .unwrap();
        let endpoint = session.proxy.endpoint.lock();
        let Writer::Starting(bytes) = &endpoint.writer else {
            panic!("expected a pending session");
        };
        let output = String::from_utf8_lossy(bytes);
        for code in [
            "2828/2c2c/3434",
            "6161/afaf/efef",
            "e0e0/6c6c/7575",
            "1212/3434/5656",
            "f8f8/f8f8/f2f2",
        ] {
            assert!(output.contains(code), "{output:?}");
        }
    }

    #[test]
    fn color_queries_snapshot_each_override_and_reset_in_one_read() {
        let (session, _) = Session::pending(WindowSize {
            num_cols: 80,
            num_lines: 24,
            cell_width: 8,
            cell_height: 16,
        });
        let mut parser: alacritty_terminal::vte::ansi::Processor = Default::default();
        parser.advance(
            &mut *session.term.lock(),
            b"\x1b]4;1;?\x07\x1b]4;1;#123456\x07\x1b]4;1;?\x07\
              \x1b]104;1\x07\x1b]4;1;?\x07\x1b]4;1;#abcdef\x07\x1b]4;1;?\x07\
              \x1b]11;#010203\x07\x1b]11;?\x1b\\\x1b]111\x07\x1b]11;?\x07",
        );
        session
            .take_update(crate::colors::Scheme::OneDark.palette(false))
            .unwrap();
        let endpoint = session.proxy.endpoint.lock();
        let Writer::Starting(bytes) = &endpoint.writer else {
            panic!("expected a pending session");
        };
        assert_eq!(
            bytes,
            b"\x1b]4;1;rgb:e0e0/6c6c/7575\x07\x1b]4;1;rgb:1212/3434/5656\x07\
              \x1b]4;1;rgb:e0e0/6c6c/7575\x07\x1b]4;1;rgb:abab/cdcd/efef\x07\
              \x1b]11;rgb:0101/0202/0303\x1b\\\x1b]11;rgb:2828/2c2c/3434\x07"
        );
    }

    #[test]
    fn only_hidden_shell_output_is_coalesced() {
        let size = WindowSize {
            num_cols: 80,
            num_lines: 24,
            cell_width: 8,
            cell_height: 16,
        };
        let (session, rx) = Session::pending(size);
        let proxy = &session.proxy;
        session.set_visible(false);
        proxy.send_event(Event::Wakeup);
        assert!(rx.is_empty());
        session.set_visible(true);
        rx.try_recv().unwrap();
        assert!(session.take_update(&crate::colors::DARK).unwrap().output);
        proxy.send_event(Event::Wakeup);
        rx.try_recv().unwrap();
        session.set_visible(false);
        proxy.state.lock().hidden_since_wake = Some(Instant::now() - Duration::from_secs(1));
        proxy.send_event(Event::Wakeup);
        rx.try_recv().unwrap();
        proxy.send_event(Event::Wakeup);
        assert!(rx.is_empty());
        proxy.state.lock().binding = Binding::new(KEY.into());
        proxy.private_osc(monitor("fg:codex").as_bytes());
        rx.try_recv().unwrap();
        proxy.send_event(Event::Wakeup);
        rx.try_recv().unwrap();
        let update = session.take_update(&crate::colors::DARK).unwrap();
        assert_eq!(update.agent, Some(Agent::Codex));
        assert!(update.output);
        proxy.private_osc(monitor("fg:").as_bytes());
        rx.try_recv().unwrap();
        proxy.send_event(Event::Exit);
        rx.try_recv().unwrap();
        assert!(session.take_update(&crate::colors::DARK).unwrap().exited);
    }

    #[test]
    fn busy_grid_defers_ai_refresh_without_losing_output() {
        let size = WindowSize {
            num_cols: 80,
            num_lines: 24,
            cell_width: 8,
            cell_height: 16,
        };
        let (session, rx) = Session::pending(size);
        let proxy = session.proxy.clone();
        let guard = session.term.lock();
        proxy.state.lock().binding = Binding::new(KEY.into());
        proxy.private_osc(monitor("fg:codex").as_bytes());
        proxy.send_event(Event::Wakeup);
        rx.try_recv().unwrap();
        assert!(session.take_update(&crate::colors::DARK).is_none());
        drop(guard);
        proxy.send_event(Event::Title("新标题".into()));
        rx.try_recv().unwrap();
        let update = session.take_update(&crate::colors::DARK).unwrap();
        assert!(update.output);
        assert_eq!(update.agent, Some(Agent::Codex));
        assert_eq!(update.title.as_deref(), Some("新标题"));
        assert!(rx.is_empty());
    }

    #[test]
    fn starting_session_keeps_input_and_latest_size_until_closed() {
        let size = WindowSize {
            num_cols: 80,
            num_lines: 24,
            cell_width: 8,
            cell_height: 16,
        };
        let (session, _rx) = Session::pending(size);
        let proxy = session.proxy.clone();
        session.input(b"co".to_vec());
        session.resize(WindowSize {
            num_cols: 100,
            ..size
        });
        session.input(b"dex\r".to_vec());
        session.resize(WindowSize {
            num_cols: 120,
            ..size
        });
        {
            let endpoint = proxy.endpoint.lock();
            assert_eq!(endpoint.size.num_cols, 120);
            assert!(matches!(&endpoint.writer, Writer::Starting(bytes) if bytes == b"codex\r"));
        }
        drop(session);
        proxy.send_event(Event::PtyWrite("late".into()));
        assert!(matches!(proxy.endpoint.lock().writer, Writer::Closed));
    }

    #[test]
    fn high_volume_output_preserves_latest_state_and_final_exit() {
        let (proxy, rx) = Proxy::new(WindowSize {
            num_cols: 80,
            num_lines: 24,
            cell_width: 8,
            cell_height: 16,
        });
        proxy.state.lock().binding = Binding::new(KEY.into());
        proxy.private_osc(monitor("cwd:L3RtcA==").as_bytes());
        proxy.private_osc(monitor("fg:codex").as_bytes());
        for i in 0..100_000 {
            proxy.send_event(Event::Wakeup);
            proxy.send_event(Event::Title(format!("任务 {i}")));
        }
        proxy.send_event(Event::Bell);
        proxy.send_event(Event::Title("Codex · Waiting for input".into()));
        proxy.send_event(Event::ColorRequest(1, Arc::new(|_| String::new())));
        assert_eq!(rx.len(), 1);
        rx.try_recv().unwrap();
        let update = proxy.state.lock().take();
        assert!(update.output && !update.exited);
        assert_eq!(update.title.as_deref(), Some("任务 99999"));
        assert_eq!(update.cwd.as_deref(), Some("/tmp"));
        assert_eq!(update.agent, Some(Agent::Codex));
        assert_eq!(update.status, Status::Waiting);
        assert_eq!(proxy.state.lock().replies.batch().len(), 1);
        assert!(rx.is_empty());
        proxy.send_event(Event::Exit);
        proxy.send_event(Event::Wakeup);
        rx.try_recv().unwrap();
        let update = proxy.state.lock().take();
        assert!(update.exited && update.output);
        assert_eq!(update.agent, None);
        assert_eq!(update.cwd, None);
        assert_eq!(update.title, None);
    }

    #[test]
    fn excessive_color_queries_cannot_starve_updates() {
        let mut state = State::default();
        let format = Arc::new(|_: Rgb| String::new());
        for _ in 0..Replies::MAX_REQUESTS * 2 {
            state.record(Event::ColorRequest(1, format.clone()));
        }
        assert_eq!(state.replies.len(), Replies::MAX_REQUESTS);
        state.record(Event::Title("新标题".into()));
        state.record(Event::Wakeup);
        let update = state.take();
        assert!(update.output);
        assert_eq!(update.title.as_deref(), Some("新标题"));
        state.replies.batch();
        assert!(state.record(Event::ColorRequest(2, format)));
    }

    #[test]
    fn color_bursts_keep_order_and_exit_after_the_last_batch() {
        let mut state = State::default();
        for n in 0..600 {
            state.record(Event::ColorRequest(
                n % 256,
                Arc::new(move |_| n.to_string()),
            ));
        }
        state.record(Event::Exit);
        let mut index = 0;
        for len in [256, 256, 88] {
            let queries = state.replies.batch();
            assert_eq!(queries.len(), len);
            for event in queries {
                let Event::ColorRequest(_, format) = event else {
                    panic!()
                };
                assert_eq!(format(Rgb::default()), index.to_string());
                index += 1;
            }
            assert_eq!(state.take().exited, index == 600);
        }
    }

    fn test_session(size: WindowSize) -> (Session, Receiver<()>) {
        // Bash and zsh pass the hangup to their background jobs. dash, the sh of Debian and
        // Ubuntu, does not.
        let shell: &[&str] = if cfg!(target_os = "linux") {
            &["/bin/bash", "--norc", "-i"]
        } else {
            &["/bin/sh", "-i"]
        };
        // Use an isolated shell with history disabled and no interactive startup files.
        let shell = monitored(
            host::shell(&host::test_host(), "/").unwrap(),
            // A plain sh reads no login profile, which sets the locale on macOS. Without
            // it, the line editor mangles non-ASCII input.
            &[
                &[
                    "/usr/bin/env",
                    "LANG=C.UTF-8",
                    "HISTFILE=/dev/null",
                    "PS1=n2n-ready>",
                ],
                shell,
            ]
            .concat(),
        );
        let (session, rx) =
            Session::start(move || shell, size, LaunchPolicy::default(), None).unwrap();
        // Send chunks before the prompt appears to verify that startup preserves their order.
        session.input(b"printf 'n2n-%s".to_vec());
        session.input(b"\\n' started\r".to_vec());
        wait_for(&session, "n2n-started");
        (session, rx)
    }

    fn wait_for(session: &Session, expected: &str) {
        let deadline = Instant::now() + Duration::from_secs(30);
        loop {
            let term = session.term.lock();
            let screen: String = term.grid().display_iter().map(|cell| cell.c).collect();
            drop(term);
            if screen.contains(expected) {
                return;
            }
            assert!(
                Instant::now() < deadline,
                "missing {expected:?} on {screen:?}"
            );
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    fn wait_for_update(session: &Session, rx: &Receiver<()>, check: impl Fn(&Update) -> bool) {
        let deadline = Instant::now() + Duration::from_secs(5);
        loop {
            if rx.try_recv().is_ok()
                && session
                    .take_update(&crate::colors::DARK)
                    .as_ref()
                    .is_some_and(&check)
            {
                return;
            }
            assert!(Instant::now() < deadline, "missing session update");
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    #[test]
    #[cfg(windows)]
    #[ignore = "requires the Ubuntu_26 WSL distribution"]
    fn closing_busy_tab_reaps_its_shell_and_foreground_process() {
        let size = WindowSize {
            num_cols: 96,
            num_lines: 24,
            cell_width: 8,
            cell_height: 16,
        };
        let (survivor, _rx) = test_session(size);
        // WSL starts wslhost.exe and its console after the prompt can appear.
        let baseline = settled_processes();
        let (busy, busy_rx) = test_session(size);
        assert!(job::Job::active_processes() > baseline);
        // Octal escapes keep the markers out of echoed input. Use exec to preserve the
        // foreground PID for verification.
        busy.input(
            b"sh -c 'printf \"\\100pids:%s:%s:\\100ready\\n\" \"$PPID\" \"$$\"; exec sleep 90'\r"
                .to_vec(),
        );
        wait_for(&busy, "@ready");
        let screen: String = busy
            .term
            .lock()
            .grid()
            .display_iter()
            .map(|cell| cell.c)
            .collect();
        let mut ids = screen.split_once("@pids:").unwrap().1.split([':', ' ']);
        let shell: u32 = ids.next().unwrap().parse().unwrap();
        let foreground: u32 = ids.next().unwrap().parse().unwrap();
        // Check /proc from the other terminal to avoid starting another WSL client.
        survivor.input(format!(
            "test -d /proc/{shell} && test -d /proc/{foreground} && printf '\\100both-running\\n'\r"
        ).into_bytes());
        wait_for(&survivor, "@both-running");
        drop(busy);
        wait_for_cleanup(&[busy_rx], baseline);
        survivor.input(format!(
            "for i in 1 2 3 4 5 6 7 8 9 10; do if [ ! -d /proc/{shell} ] && [ ! -d /proc/{foreground} ]; then printf '\\100both-exited\\n'; break; fi; sleep 0.2; done\r"
        ).into_bytes());
        wait_for(&survivor, "@both-exited");
        survivor.input(b"printf '\\100alive\\n'\r".to_vec());
        wait_for(&survivor, "@alive");
    }

    #[cfg(windows)]
    #[test]
    #[ignore = "requires the Ubuntu_26 WSL distribution"]
    fn closing_during_pty_startup_leaves_no_processes() {
        let size = WindowSize {
            num_cols: 80,
            num_lines: 24,
            cell_width: 8,
            cell_height: 16,
        };
        let mut receivers = Vec::new();
        for delay in [0, 1, 3, 5, 10, 20, 40, 80] {
            let (session, rx) =
                Session::launch(&host::test_host(), "/", size, None, &Default::default()).unwrap();
            std::thread::sleep(Duration::from_millis(delay));
            drop(session);
            receivers.push(rx);
        }
        wait_for_cleanup(&receivers, 1);
    }

    #[cfg(windows)]
    #[test]
    #[ignore = "requires the Ubuntu_26 WSL distribution"]
    fn large_input_reaches_the_shell_intact() {
        use sha2::{Digest, Sha256};

        let (session, _rx) = test_session(WindowSize {
            num_cols: 96,
            num_lines: 24,
            cell_width: 8,
            cell_height: 16,
        });
        let bytes = vec![b'a'; 256 * 1024];
        let mut digest = String::new();
        for byte in Sha256::digest(&bytes) {
            use std::fmt::Write;
            write!(digest, "{byte:02x}").unwrap();
        }
        session.input(
            format!(
                "stty raw -echo && printf '\\100raw-ready' && head -c {} | sha256sum; stty sane\r",
                bytes.len()
            )
            .into_bytes(),
        );
        wait_for(&session, "@raw-ready");
        session.input(bytes);
        wait_for(&session, &digest);
    }

    #[cfg(windows)]
    #[test]
    #[ignore = "requires the Ubuntu_26 WSL distribution"]
    fn large_output_burst_delivers_tail_without_more_input() {
        use alacritty_terminal::{grid::Dimensions, index::Line};

        let (session, _rx) = test_session(WindowSize {
            num_cols: 96,
            num_lines: 24,
            cell_width: 8,
            cell_height: 16,
        });
        session.input(
            b"yes 0123456789abcdef | head -c 4194304; printf '\\n'; seq -w 1 10500; printf '\\100burst-done\\n'\r"
                .to_vec(),
        );
        wait_for(&session, "@burst-done");
        let mut term = session.term.lock();
        assert_eq!(term.grid().history_size(), 10_000);
        assert_eq!(term.compact_history(0, 10_000), (9744, 9744));
        let grid = term.grid();
        // Verify continuity in the scrollback content. A line count alone can miss lost data.
        let mut previous = None;
        for row in -10_000..0 {
            let text: String = grid[Line(row)][..].iter().map(|cell| cell.c).collect();
            let number = text.trim().parse::<usize>().unwrap();
            if let Some(last) = previous {
                assert_eq!(number, last + 1, "gap at scrollback row {row}");
            }
            previous = Some(number);
        }
    }

    #[cfg(windows)]
    #[test]
    #[ignore = "requires Ubuntu_26 and --test-threads=1 for process-wide handle counts"]
    fn closing_terminals_releases_windows_handles() {
        let handles = job::process_handles;
        let cycle = || {
            let (session, rx) = test_session(WindowSize {
                num_cols: 80,
                num_lines: 24,
                cell_width: 8,
                cell_height: 16,
            });
            drop(session);
            wait_for_cleanup(&[rx], 1);
        };
        // The first launch initializes the application job and the system thread pool.
        cycle();
        let baseline = handles();
        for _ in 0..10 {
            cycle();
        }
        let after = handles();
        eprintln!("PTY handles: {baseline} -> {after}");
        assert!(
            after <= baseline + 4,
            "handle count grew from {baseline} to {after}"
        );
    }

    #[test]
    #[ignore = "requires the shell host"]
    fn closing_during_startup_leaves_no_private_directory() {
        // Without the helper, the launch script creates no directory.
        crate::host::start_helper(&host::test_host());
        let directories = || {
            let output = crate::host::command(&host::test_host(), "/tmp")
                .unwrap()
                .args(["/usr/bin/find", ".", "-maxdepth", "1", "-name", "n2n-ai.*"])
                .output()
                .unwrap();
            let names = String::from_utf8(output.stdout).unwrap();
            names.lines().map(str::to_owned).collect::<HashSet<_>>()
        };
        let size = WindowSize {
            num_cols: 80,
            num_lines: 24,
            cell_width: 8,
            cell_height: 16,
        };
        let before = directories();
        // Cover the whole launch script on a fast and a slow host.
        for delay in (0..160).step_by(5).cycle().take(96) {
            let (session, _rx) =
                Session::launch(&host::test_host(), "/", size, None, &Default::default()).unwrap();
            std::thread::sleep(Duration::from_millis(delay));
            drop(session);
        }
        // The monitor removes a directory within one poll of its shell's exit.
        std::thread::sleep(Duration::from_secs(2));
        let left: Vec<_> = directories().difference(&before).cloned().collect();
        assert!(left.is_empty(), "{left:?}");
    }

    /// The active process count once it has stayed the same for two seconds.
    #[cfg(windows)]
    fn settled_processes() -> u32 {
        let deadline = Instant::now() + Duration::from_secs(15);
        let mut count = job::Job::active_processes();
        let mut since = Instant::now();
        while since.elapsed() < Duration::from_secs(2) {
            assert!(Instant::now() < deadline, "process count kept changing");
            std::thread::sleep(Duration::from_millis(100));
            let now = job::Job::active_processes();
            if now != count {
                count = now;
                since = Instant::now();
            }
        }
        count
    }

    #[cfg(windows)]
    fn wait_for_cleanup(receivers: &[Receiver<()>], limit: u32) {
        let deadline = Instant::now() + Duration::from_secs(10);
        while receivers.iter().any(|rx| !rx.is_closed()) || job::Job::active_processes() > limit {
            assert!(
                Instant::now() < deadline,
                "PTY teardown timed out, {} Windows processes still active, expected {limit}",
                job::Job::active_processes()
            );
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    // Started from the macOS Dock, ZoneTerm has no locale, and the system Bash reads no file that sets one.
    // Run this test without LANG, LC_ALL and LC_CTYPE to check that.
    #[test]
    #[cfg(not(windows))]
    #[ignore = "starts local shells"]
    fn local_shells_get_a_utf8_locale() {
        let size = WindowSize {
            num_cols: 80,
            num_lines: 24,
            cell_width: 8,
            cell_height: 16,
        };
        let shell = monitored(
            host::shell(&host::test_host(), "/").unwrap(),
            &[
                "/bin/bash",
                "--noprofile",
                "--norc",
                "-c",
                "printf '<%s>' \"$(locale charmap)\"; read -r line",
            ],
        );
        let (session, _rx) =
            Session::start(move || shell, size, LaunchPolicy::default(), None).unwrap();
        wait_for(&session, "<UTF-8>");
    }

    // A login shell can miss the only HUP while it starts, so closing must also end its input.
    #[test]
    #[cfg(unix)]
    #[ignore = "starts local shells"]
    fn closing_ends_a_shell_that_missed_the_hangup_signal() {
        let size = WindowSize {
            num_cols: 80,
            num_lines: 24,
            cell_width: 8,
            cell_height: 16,
        };
        let shell = monitored(
            host::shell(&host::test_host(), "/").unwrap(),
            &[
                "/bin/sh",
                "-c",
                "trap '' HUP; printf '@ready'; while read -r line; do :; done",
            ],
        );
        let (session, rx) =
            Session::start(move || shell, size, LaunchPolicy::default(), None).unwrap();
        wait_for(&session, "@ready");
        // A later terminal must not keep the earlier one open.
        let _later = test_session(size);
        drop(session);
        let deadline = Instant::now() + Duration::from_secs(5);
        while !rx.is_closed() {
            assert!(Instant::now() < deadline, "PTY teardown timed out");
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    #[test]
    #[cfg(unix)]
    #[ignore = "starts local shells"]
    fn closing_busy_tab_reaps_its_shell_and_its_jobs() {
        let size = WindowSize {
            num_cols: 96,
            num_lines: 24,
            cell_width: 8,
            cell_height: 16,
        };
        let (survivor, _rx) = test_session(size);
        let (busy, busy_rx) = test_session(size);
        // Octal escapes keep the markers out of echoed input. A background job and a
        // foreground program both belong to the closed terminal.
        busy.input(b"sleep 90 & sh -c 'printf \"\\100pids:%s:%s:%s:\\100ready\\n\" \"$PPID\" \"$$\" \"$!\"; exec sleep 90'\r".to_vec());
        wait_for(&busy, "@ready");
        let screen: String = busy
            .term
            .lock()
            .grid()
            .display_iter()
            .map(|cell| cell.c)
            .collect();
        let ids: Vec<u32> = screen
            .split_once("@pids:")
            .unwrap()
            .1
            .split(':')
            .take(2)
            .map(|id| id.trim().parse().unwrap())
            .collect();
        let jobs = std::process::Command::new("/bin/sh")
            .args(["-c", &format!("pgrep -P {} sleep", ids[0])])
            .output()
            .unwrap();
        let mut pids = ids.clone();
        pids.extend(
            String::from_utf8(jobs.stdout)
                .unwrap()
                .split_whitespace()
                .map(|id| id.parse::<u32>().unwrap())
                // The foreground program is also a sleep child of the shell.
                .filter(|id| *id != ids[1]),
        );
        assert_eq!(
            pids.len(),
            3,
            "shell, foreground program and background job: {pids:?}"
        );
        let list = pids
            .iter()
            .map(u32::to_string)
            .collect::<Vec<_>>()
            .join(" ");
        survivor.input(format!("for p in {list}; do kill -0 $p || printf '\\147one-%s\\n' $p; done; printf '\\100checked\\n'\r").into_bytes());
        wait_for(&survivor, "@checked");
        let before: String = survivor
            .term
            .lock()
            .grid()
            .display_iter()
            .map(|cell| cell.c)
            .collect();
        assert!(
            !before.contains("gone-"),
            "a process exited before the close"
        );
        drop(busy);
        let deadline = Instant::now() + Duration::from_secs(10);
        while !busy_rx.is_closed() {
            assert!(Instant::now() < deadline, "PTY teardown timed out");
            std::thread::sleep(Duration::from_millis(20));
        }
        // The init process of a container can take seconds to reap an orphan.
        survivor.input(format!(
            "for i in 1 2 3 4 5 6 7 8 9 10 11 12 13 14 15 16 17 18 19 20 21 22 23 24 25; do alive=; for p in {list}; do kill -0 $p 2>/dev/null && alive=\"$alive $p\"; done; [ -z \"$alive\" ] && break; sleep 0.2; done; printf '\\100alive:%s:\\n' \"$alive\"\r"
        ).into_bytes());
        wait_for(&survivor, "@alive:");
        let screen: String = survivor
            .term
            .lock()
            .grid()
            .display_iter()
            .map(|cell| cell.c)
            .collect();
        let alive = screen
            .rsplit_once("@alive:")
            .unwrap()
            .1
            .split_once(':')
            .unwrap()
            .0
            .trim();
        assert_eq!(alive, "", "processes of the closed terminal survived");
        survivor.input(b"printf '\\100survivor-ok\\n'\r".to_vec());
        wait_for(&survivor, "@survivor-ok");
    }

    #[test]
    #[ignore = "requires the shell host"]
    fn login_shell_defines_the_client_wrappers() {
        let size = WindowSize {
            num_cols: 96,
            num_lines: 24,
            cell_width: 8,
            cell_height: 16,
        };
        // The user's own login shell, Bash in WSL and zsh on macOS.
        let (session, _rx) =
            Session::launch(&host::test_host(), "~", size, None, &Default::default()).unwrap();
        session.input(
            b"for n in claude codex; do type $n | head -1; done; printf '\\100%s\\n' typed\r"
                .to_vec(),
        );
        wait_for(&session, "@typed");
        let screen: String = session
            .term
            .lock()
            .grid()
            .display_iter()
            .map(|cell| cell.c)
            .collect();
        for name in ["claude", "codex"] {
            let line = screen.split_once(&format!("{name} is a")).unwrap().1;
            assert!(
                line.split_whitespace().take(2).any(|w| w == "function"),
                "{screen}"
            );
        }
    }

    #[test]
    #[ignore = "requires the shell host"]
    fn shells_get_a_terminal_type() {
        let size = WindowSize {
            num_cols: 96,
            num_lines: 24,
            cell_width: 8,
            cell_height: 16,
        };
        let (session, _rx) = test_session(size);
        session.input(b"printf 'term-%s-%s\\n' \"$TERM\" \"$COLORTERM\"\r".to_vec());
        // WSL sets TERM but not COLORTERM.
        wait_for(
            &session,
            if cfg!(windows) {
                "term-xterm-256color-"
            } else {
                "term-xterm-256color-truecolor"
            },
        );
    }

    #[test]
    #[ignore = "requires the shell host"]
    fn a_suspended_client_has_not_exited() {
        // The monitor runs from the installed server.
        crate::host::start_helper(&host::test_host());
        let size = WindowSize {
            num_cols: 96,
            num_lines: 24,
            cell_width: 8,
            cell_height: 16,
        };
        let (session, rx) = test_session(size);
        session.input(b"bash -c 'exec -a claude sleep 60'\r".to_vec());
        wait_for_update(&session, &rx, |u| u.agent == Some(Agent::Claude));
        session.input(b"\x1a".to_vec());
        wait_for_update(&session, &rx, |u| {
            assert!(u.ended.is_none(), "suspending is not an exit");
            u.agent.is_none()
        });
        std::thread::sleep(Duration::from_secs(1));
        while let Ok(()) = rx.try_recv() {
            let update = session.take_update(&crate::colors::DARK);
            assert!(update.is_none_or(|u| u.ended.is_none()));
        }
        session.input(b"fg\r".to_vec());
        wait_for_update(&session, &rx, |u| u.agent == Some(Agent::Claude));
        session.input(b"\x03".to_vec());
        wait_for_update(&session, &rx, |u| u.ended.is_some());
    }

    #[test]
    #[ignore = "requires the shell host"]
    fn interactive_resize_and_exit() {
        let size = WindowSize {
            num_cols: 96,
            num_lines: 24,
            cell_width: 8,
            cell_height: 16,
        };
        let (session, rx) = test_session(size);
        let (other, other_rx) = test_session(size);
        session.input(
            b"test -z \"$N2N_BRIDGE$N2N_PTY_TOKEN\" && printf 'clean-%s\\n' environment\r".to_vec(),
        );
        wait_for(&session, "clean-environment");
        // macOS reports /tmp as /private/tmp. /usr is a real directory on both hosts.
        session.input(b"cd /usr\r".to_vec());
        wait_for_update(&session, &rx, |u| u.cwd.as_deref() == Some("/usr"));
        for (agent, expected) in [
            ("codex", Agent::Codex),
            ("claude", Agent::Claude),
            ("pi", Agent::Pi),
            ("agy", Agent::Antigravity),
        ] {
            // Use a short-lived sleep process with the same name as the AI client.
            session.input(format!("bash -c 'exec -a {agent} sleep 1'\r").into_bytes());
            wait_for_update(&session, &rx, |u| u.agent == Some(expected));
            wait_for_update(&session, &rx, |u| u.agent.is_none());
        }
        for (osc, title) in [(0, "Codex · 修复登录"), (2, "Claude · 新建分屏")] {
            session.input(format!("printf '\\033]{osc};{title}\\007'\r").into_bytes());
            wait_for_update(&session, &rx, |u| u.title.as_deref() == Some(title));
        }
        // Only shell output contains @. Echoed input contains the octal escape.
        other.input(b"printf '\\033[31m\\100\\033[0m\\n'\r".to_vec());
        wait_for(&other, "@");
        assert!(other.term.lock().grid().display_iter().any(|cell| {
            cell.c == '@' && matches!(cell.fg, Color::Named(NamedColor::Red) | Color::Indexed(1))
        }));
        assert!(
            !session
                .term
                .lock()
                .grid()
                .display_iter()
                .any(|cell| cell.c == '@')
        );
        other.input(
            b"printf '\\033[38;5;201m\\043\\033[48;2;17;66;123m\\045\\033[0m\\n'\r".to_vec(),
        );
        wait_for(&other, "#%");
        let term = other.term.lock();
        assert!(term.grid().display_iter().any(|cell| cell.c == '#'
            && matches!(
                cell.fg,
                Color::Indexed(201)
                    | Color::Spec(Rgb {
                        r: 255,
                        g: 0,
                        b: 255
                    })
            )));
        assert!(term.grid().display_iter().any(|cell| cell.c == '%'
            && cell.bg
                == Color::Spec(Rgb {
                    r: 17,
                    g: 66,
                    b: 123
                })));
        drop(term);
        drop(other);
        let deadline = Instant::now() + Duration::from_secs(10);
        while !other_rx.is_closed() {
            assert!(Instant::now() < deadline, "second session did not close");
            std::thread::sleep(Duration::from_millis(20));
        }
        session.input(b"test -t 0 && test -t 1 && printf 'tty:%s\\n' \"$(stty size)\"\r".to_vec());
        wait_for(&session, "tty:24 96");
        session.resize(WindowSize {
            num_cols: 110,
            num_lines: 32,
            ..size
        });
        session.input(b"printf 'size:%s\\n' \"$(stty size)\"\r".to_vec());
        wait_for(&session, "size:32 110");
        session.input(
            b" yes 12345678 | head -c 262144; printf '\\n\\100last-frame\\n'; exit 0\r".to_vec(),
        );
        wait_for_update(&session, &rx, |u| u.exited && u.status != Status::Failed);
        wait_for(&session, "@last-frame");
        session.resize_grid(
            WindowSize {
                num_cols: 48,
                num_lines: 8,
                ..size
            },
            false,
        );
        use alacritty_terminal::grid::Dimensions;
        let term = session.term.lock();
        assert_eq!((term.columns(), term.screen_lines()), (48, 8));
        drop(term);
        wait_for(&session, "@last-frame");
    }
}
