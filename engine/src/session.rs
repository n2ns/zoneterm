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
        ["/bin/sh", "-c", crate::ai::launch::BOOTSTRAP, crate::APP_ID]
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
mod tests;
