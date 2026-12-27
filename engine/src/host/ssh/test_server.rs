//! An SSH server on this machine with its own keys, for tests.
use russh::keys::{Algorithm, PrivateKey, PublicKey, key::safe_rng};
use russh::server::{self, Auth, ChannelOpenHandle, Msg, Session, VerifiedPublicKey};
use russh::{Channel, ChannelId, MethodKind, MethodSet, Pty};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, LazyLock, Mutex};
use std::time::Duration;
use tokio::io::{AsyncReadExt, AsyncWriteExt};

static CONFIGURATIONS: LazyLock<Mutex<HashMap<String, String>>> = LazyLock::new(Mutex::default);

/// What `ssh -G` would print for the server of a test. Options come before the configuration.
pub(super) fn configuration(target: &super::config::Target) -> Option<String> {
    let mut text = String::new();
    let arguments = target.arguments();
    for option in arguments[1..arguments.len() - 1].chunks(2) {
        let name = match option[0].as_str() {
            "-l" => "user",
            "-p" => "port",
            _ => "proxyjump",
        };
        text.push_str(&format!("{name} {}\n", option[1]));
    }
    text.push_str(CONFIGURATIONS.lock().unwrap().get(&target.alias)?);
    Some(text)
}

pub(crate) const PASSWORD: &str = "correct horse";
pub(super) const CODE: &str = "123456";
/// Channels per connection.
pub(super) const CHANNELS: usize = 2;

pub(crate) fn new_key() -> PrivateKey {
    PrivateKey::random(&mut safe_rng(), Algorithm::Ed25519).unwrap()
}

/// How the server lets a user in.
#[derive(Clone, Default)]
pub(crate) struct Policy {
    pub password: bool,
    /// The server closes a connection that sends nothing for this long.
    pub patience: Option<Duration>,
    pub interactive: bool,
    pub key: Option<PublicKey>,
    /// The key alone is not enough. The password must follow.
    pub key_and_password: bool,
    /// The interactive login only tells the user something.
    pub notice: bool,
    /// Connect clients to other servers.
    pub forwards: bool,
    /// How much the client may send before the server has read it.
    pub window: Option<u32>,
    /// Commands run in WSL with this home, or with the user's own when it is empty.
    #[cfg(windows)]
    pub linux: Option<String>,
}

impl Policy {
    /// OpenSSH keeps offering its methods, unlike russh by default.
    fn refuse(&self) -> Auth {
        let mut methods = MethodSet::empty();
        if self.password {
            methods.push(MethodKind::Password);
        }
        if self.interactive {
            methods.push(MethodKind::KeyboardInteractive);
        }
        Auth::Reject {
            proceed_with_methods: Some(methods),
            partial_success: false,
        }
    }
}

#[derive(Default)]
pub(super) struct Log {
    pub connections: usize,
    pub passwords: Vec<String>,
    /// Where clients asked to be connected to.
    pub forwarded: Vec<String>,
}

pub(crate) struct Server {
    alias: String,
    pub directory: PathBuf,
    pub(super) log: Arc<Mutex<Log>>,
    task: tokio::task::JoinHandle<()>,
    port: u16,
}

impl Server {
    pub fn start(policy: Policy) -> Self {
        Self::with_key(policy, new_key())
    }

    pub fn with_key(policy: Policy, key: PrivateKey) -> Self {
        Self::with_keys(policy, vec![key])
    }

    pub fn with_keys(policy: Policy, keys: Vec<PrivateKey>) -> Self {
        let mut methods = MethodSet::empty();
        for (method, enabled) in [
            (MethodKind::PublicKey, policy.key.is_some()),
            (MethodKind::Password, policy.password),
            (MethodKind::KeyboardInteractive, policy.interactive),
        ] {
            if enabled {
                methods.push(method);
            }
        }
        let config = Arc::new(server::Config {
            methods,
            keys,
            auth_rejection_time: Duration::from_millis(10),
            inactivity_timeout: policy.patience,
            window_size: policy.window.unwrap_or(2 * 1024 * 1024),
            auth_rejection_time_initial: Some(Duration::ZERO),
            ..Default::default()
        });
        let id = uuid::Uuid::new_v4();
        let directory = std::env::temp_dir().join(format!("n2n-ssh-{id}"));
        std::fs::create_dir_all(&directory).unwrap();
        let log = Arc::new(Mutex::new(Log::default()));
        let listener = super::RUNTIME
            .block_on(tokio::net::TcpListener::bind(("127.0.0.1", 0)))
            .unwrap();
        let port = listener.local_addr().unwrap().port();
        let seen = log.clone();
        let task = super::RUNTIME.spawn(async move {
            while let Ok((stream, _)) = listener.accept().await {
                seen.lock().unwrap().connections += 1;
                let handler = Handler {
                    policy: policy.clone(),
                    log: seen.clone(),
                    ..Default::default()
                };
                let config = config.clone();
                tokio::spawn(async move {
                    if let Ok(session) = server::run_stream(config, stream, handler).await {
                        let _ = session.await;
                    }
                });
            }
        });
        let server = Self {
            alias: format!("test-{id}"),
            directory,
            log,
            task,
            port,
        };
        server.configure("");
        server
    }

    pub fn alias(&self) -> String {
        self.alias.clone()
    }

    pub fn host(&self) -> crate::host::Host {
        crate::host::Host::Ssh(self.alias.clone())
    }

    pub fn known_hosts(&self) -> PathBuf {
        self.directory.join("known_hosts")
    }

    pub fn port(&self) -> u16 {
        self.port
    }

    /// Add lines to the configuration that `ssh -G` would print.
    pub fn configure(&self, extra: &str) {
        let text = format!(
            "{extra}\nhostname 127.0.0.1\nport {}\nuser tester\nidentityagent none\n\
             connecttimeout 5\nuserknownhostsfile {}\n",
            self.port,
            self.known_hosts().display()
        );
        CONFIGURATIONS
            .lock()
            .unwrap()
            .insert(self.alias.clone(), text);
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        self.task.abort();
        super::REMOTES.lock().unwrap().remove(&self.alias);
        let _ = std::fs::remove_dir_all(&self.directory);
    }
}

#[derive(Default)]
struct Handler {
    policy: Policy,
    log: Arc<Mutex<Log>>,
    key_accepted: bool,
    channels: usize,
    /// Channels that are connections to other servers, which have no limit.
    forwards: std::collections::HashSet<ChannelId>,
    size: (u32, u32),
    pasted: usize,
    /// What terminals have received of their scripts so far.
    scripts: HashMap<ChannelId, Vec<u8>>,
    /// The next command gets a terminal.
    #[cfg(windows)]
    terminal: bool,
    /// The input of the commands in WSL.
    #[cfg(windows)]
    commands: HashMap<ChannelId, std::sync::mpsc::Sender<Vec<u8>>>,
}

/// Run `command` in WSL and move its bytes, as an SSH server on Linux would.
#[cfg(windows)]
fn run_in_wsl(
    home: &str,
    terminal: Option<(u32, u32)>,
    command: &str,
    channel: ChannelId,
    session: &Session,
) -> std::sync::mpsc::Sender<Vec<u8>> {
    use std::io::{Read, Write};
    use std::process::Stdio;
    let mut process = crate::host::command(&crate::host::test_host(), "~").unwrap();
    // Bash reads .bashrc for a command of an SSH server.
    process.args(["/usr/bin/env", "-u", "SHLVL"]);
    if !home.is_empty() {
        process.args(["-C", home, &format!("HOME={home}")]);
    }
    process.args(["SSH_CLIENT=127.0.0.1 1 22", "TERM=xterm-256color"]);
    process.arg("SHELL=/bin/bash");
    match terminal {
        Some((cols, rows)) => process
            .args(["python3", "-c", include_str!("test_pty.py")])
            .args([&cols.to_string(), &rows.to_string(), command]),
        None => process.args(["/bin/bash", "-c", command]),
    };
    let mut child = process
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::inherit())
        .spawn()
        .unwrap();
    let (sender, input) = std::sync::mpsc::channel::<Vec<u8>>();
    let mut stdin = child.stdin.take().unwrap();
    std::thread::spawn(move || {
        for bytes in input {
            if stdin.write_all(&bytes).is_err() {
                break;
            }
        }
    });
    let mut stdout = child.stdout.take().unwrap();
    let handle = session.handle();
    std::thread::spawn(move || {
        let mut buffer = vec![0; 1 << 16];
        while let Ok(length @ 1..) = stdout.read(&mut buffer) {
            let _ =
                crate::host::ssh::RUNTIME.block_on(handle.data(channel, buffer[..length].to_vec()));
        }
        let code = child.wait().unwrap().code().unwrap_or(255);
        crate::host::ssh::RUNTIME.block_on(async {
            let _ = handle.exit_status_request(channel, code as u32).await;
            let _ = handle.eof(channel).await;
            let _ = handle.close(channel).await;
        });
    });
    sender
}

fn verdict(accepted: bool) -> Auth {
    if accepted {
        Auth::Accept
    } else {
        Auth::reject()
    }
}

impl Handler {
    #[cfg_attr(not(windows), allow(unused_variables))]
    fn end_input(&mut self, channel: ChannelId) {
        #[cfg(windows)]
        self.commands.remove(&channel);
    }
}

impl server::Handler for Handler {
    type Error = russh::Error;

    async fn auth_password(&mut self, _: &str, password: &str) -> Result<Auth, Self::Error> {
        self.log.lock().unwrap().passwords.push(password.to_owned());
        let allowed = !self.policy.key_and_password || self.key_accepted;
        if allowed && password == PASSWORD {
            return Ok(Auth::Accept);
        }
        Ok(self.policy.refuse())
    }

    async fn auth_publickey_offered(
        &mut self,
        _: &str,
        offer: server::PublicKeyOffer<'_>,
    ) -> Result<Auth, Self::Error> {
        let key = self.policy.key.as_ref();
        Ok(verdict(key.is_some_and(|key| {
            key.key_data() == offer.public_key.key_data()
        })))
    }

    async fn auth_publickey(
        &mut self,
        _: &str,
        key: VerifiedPublicKey<'_>,
    ) -> Result<Auth, Self::Error> {
        let accepted = self.policy.key.as_ref().map(PublicKey::key_data);
        self.key_accepted = accepted == Some(key.public_key.key_data());
        if self.key_accepted && self.policy.key_and_password {
            return Ok(Auth::Reject {
                proceed_with_methods: Some(MethodSet::from(&[MethodKind::Password][..])),
                partial_success: true,
            });
        }
        Ok(verdict(self.key_accepted))
    }

    async fn auth_keyboard_interactive<'a>(
        &'a mut self,
        _: &str,
        _: &str,
        response: Option<server::Response<'a>>,
    ) -> Result<Auth, Self::Error> {
        Ok(match response {
            None if self.policy.notice => Auth::Partial {
                name: "".into(),
                instructions: "Approve on your phone".into(),
                prompts: Vec::new().into(),
            },
            Some(_) if self.policy.notice => Auth::Accept,
            None => Auth::Partial {
                name: "".into(),
                instructions: "Two\r\nsteps".into(),
                prompts: vec![("Code:\x1b ".into(), true), ("Password: ".into(), false)].into(),
            },
            Some(answers) => {
                let answers: Vec<_> = answers.collect();
                if answers == [CODE.as_bytes(), PASSWORD.as_bytes()] {
                    Auth::Accept
                } else {
                    self.policy.refuse()
                }
            }
        })
    }

    async fn channel_open_session(
        &mut self,
        _: Channel<Msg>,
        reply: ChannelOpenHandle,
        _: &mut Session,
    ) -> Result<(), Self::Error> {
        #[cfg(windows)]
        let limit = if self.policy.linux.is_some() {
            10
        } else {
            CHANNELS
        };
        #[cfg(not(windows))]
        let limit = CHANNELS;
        if self.channels < limit {
            self.channels += 1;
            reply.accept().await;
        }
        Ok(())
    }

    async fn channel_open_direct_tcpip(
        &mut self,
        channel: Channel<Msg>,
        host: &str,
        port: u32,
        _: &str,
        _: u32,
        reply: ChannelOpenHandle,
        _: &mut Session,
    ) -> Result<(), Self::Error> {
        if !self.policy.forwards {
            return Ok(());
        }
        let address = format!("{host}:{port}");
        self.log.lock().unwrap().forwarded.push(address.clone());
        match tokio::net::TcpStream::connect(address).await {
            Ok(mut stream) => {
                self.forwards.insert(channel.id());
                reply.accept().await;
                let mut channel = channel.into_stream();
                tokio::spawn(async move {
                    let _ = tokio::io::copy_bidirectional(&mut channel, &mut stream).await;
                });
            }
            Err(_) => {
                let reason = russh::ChannelOpenFailure::ConnectFailed;
                reply.reject(reason).await;
            }
        }
        Ok(())
    }

    async fn channel_close(
        &mut self,
        channel: ChannelId,
        _: &mut Session,
    ) -> Result<(), Self::Error> {
        if !self.forwards.remove(&channel) {
            self.channels -= 1;
        }
        self.end_input(channel);
        Ok(())
    }

    async fn channel_eof(
        &mut self,
        channel: ChannelId,
        _: &mut Session,
    ) -> Result<(), Self::Error> {
        self.end_input(channel);
        Ok(())
    }

    async fn pty_request(
        &mut self,
        channel: ChannelId,
        _: &str,
        cols: u32,
        rows: u32,
        _: u32,
        _: u32,
        _: &[(Pty, u32)],
        session: &mut Session,
    ) -> Result<(), Self::Error> {
        self.size = (cols, rows);
        #[cfg(windows)]
        {
            self.terminal = true;
        }
        session.channel_success(channel)
    }

    /// `pwd` prints a directory. Anything else is a shell that receives its script and then
    /// repeats its input.
    async fn exec_request(
        &mut self,
        channel: ChannelId,
        command: &[u8],
        session: &mut Session,
    ) -> Result<(), Self::Error> {
        session.channel_success(channel)?;
        let command = String::from_utf8_lossy(command);
        #[cfg(windows)]
        if let Some(home) = &self.policy.linux {
            let terminal = std::mem::take(&mut self.terminal).then_some(self.size);
            let input = run_in_wsl(home, terminal, &command, channel, session);
            self.commands.insert(channel, input);
            return Ok(());
        }
        if command.contains("; pwd") {
            self.channels -= 1;
            session.data(channel, "Welcome\n/srv/data\n")?;
            session.exit_status_request(channel, 0)?;
            session.eof(channel)?;
            return session.close(channel);
        }
        self.scripts.insert(channel, Vec::new());
        session.data(channel, "banner ")?;
        // The marker can arrive in parts.
        let (first, rest) = super::READY.split_at(5);
        session.data(channel, first.to_vec())?;
        session.data(channel, rest.to_vec())
    }

    async fn window_change_request(
        &mut self,
        channel: ChannelId,
        cols: u32,
        rows: u32,
        _: u32,
        _: u32,
        session: &mut Session,
    ) -> Result<(), Self::Error> {
        session.data(channel, format!("size {cols}x{rows}\r\n"))
    }

    async fn data(
        &mut self,
        channel: ChannelId,
        data: &[u8],
        session: &mut Session,
    ) -> Result<(), Self::Error> {
        #[cfg(windows)]
        if let Some(input) = self.commands.get(&channel) {
            let _ = input.send(data.to_vec());
            return Ok(());
        }
        if self.forwards.contains(&channel) {
            return Ok(());
        }
        if let Some(script) = self.scripts.get_mut(&channel) {
            script.extend_from_slice(data);
            if !script.ends_with(b"\nend\n") {
                return Ok(());
            }
            self.scripts.remove(&channel);
            let (cols, rows) = self.size;
            return session.data(channel, format!("ready {cols}x{rows}\r\n"));
        }
        match data {
            b"exit\r" => {
                self.channels -= 1;
                session.exit_status_request(channel, 3)?;
                session.close(channel)
            }
            // The network fails.
            b"cut\r" => Err(russh::Error::Disconnect),
            // Echoing a large paste could block both ends, because russh does not read while
            // it writes. OpenSSH does.
            data if data.len() > 1024 || self.pasted > 0 => {
                self.pasted += data.len();
                if !data.ends_with(b"!") {
                    return Ok(());
                }
                session.data(channel, format!("pasted {}!", self.pasted))
            }
            data => session.data(channel, data.to_vec()),
        }
    }
}

/// Forwards connections to a server and can hold back what the server sends.
pub(super) struct Relay {
    pub port: u16,
    /// How many bytes of the server reach the client.
    pub limit: tokio::sync::watch::Sender<usize>,
}

impl Relay {
    pub fn start(target: u16) -> Self {
        let listener = super::RUNTIME
            .block_on(tokio::net::TcpListener::bind(("127.0.0.1", 0)))
            .unwrap();
        let port = listener.local_addr().unwrap().port();
        let (limit, limits) = tokio::sync::watch::channel(usize::MAX);
        super::RUNTIME.spawn(async move {
            while let Ok((client, _)) = listener.accept().await {
                let server = tokio::net::TcpStream::connect(("127.0.0.1", target)).await;
                let (mut from_client, mut to_client) = client.into_split();
                let (mut from_server, mut to_server) = server.unwrap().into_split();
                tokio::spawn(
                    async move { tokio::io::copy(&mut from_client, &mut to_server).await },
                );
                let mut limits = limits.clone();
                tokio::spawn(async move {
                    let mut sent = 0;
                    while let Ok(byte) = from_server.read_u8().await {
                        if limits.wait_for(|limit| sent < *limit).await.is_err()
                            || to_client.write_u8(byte).await.is_err()
                        {
                            break;
                        }
                        sent += 1;
                    }
                });
            }
        });
        Self { port, limit }
    }
}

/// A key agent that holds `key`, at the path that this returns. On Unix the path is in a
/// directory to keep until the test ends.
pub(super) fn start_agent(key: PrivateKey) -> (PathBuf, Option<tempfile::TempDir>) {
    let _runtime = super::RUNTIME.enter();
    #[cfg(windows)]
    {
        let id = uuid::Uuid::new_v4();
        let path = PathBuf::from(format!(r"\\.\pipe\n2n-agent-{id}"));
        let pipe = tokio::net::windows::named_pipe::ServerOptions::new()
            .create(&path)
            .unwrap();
        super::RUNTIME.spawn(async move {
            pipe.connect().await.unwrap();
            serve_agent(pipe, key).await
        });
        (path, None)
    }
    #[cfg(unix)]
    {
        // The path of a socket must be short.
        let directory = tempfile::tempdir_in("/tmp").unwrap();
        let path = directory.path().join("agent");
        let listener = tokio::net::UnixListener::bind(&path).unwrap();
        super::RUNTIME.spawn(async move {
            let (stream, _) = listener.accept().await.unwrap();
            serve_agent(stream, key).await
        });
        (path, Some(directory))
    }
}

async fn serve_agent<S>(mut stream: S, key: PrivateKey) -> std::io::Result<()>
where
    S: tokio::io::AsyncRead + tokio::io::AsyncWrite + Unpin,
{
    use russh::keys::signature::Signer;
    use russh::keys::ssh_encoding::Encode;
    let string = |bytes: &[u8]| [&(bytes.len() as u32).to_be_bytes()[..], bytes].concat();
    let blob = key.public_key().to_bytes().unwrap();
    loop {
        let length = stream.read_u32().await?;
        let mut request = vec![0; length as usize];
        stream.read_exact(&mut request).await?;
        let reply = match request[0] {
            // List the keys.
            11 => [&[12, 0, 0, 0, 1][..], &string(&blob), &string(b"")].concat(),
            // Sign: the key, the data and flags.
            13 => {
                let data = &request[1 + 4 + blob.len() + 4..request.len() - 4];
                let signature: russh::keys::ssh_key::Signature = key.try_sign(data).unwrap();
                let mut bytes = Vec::new();
                signature.encode(&mut bytes).unwrap();
                [&[14][..], &string(&bytes)].concat()
            }
            _ => vec![5],
        };
        stream.write_all(&string(&reply)).await?;
    }
}
