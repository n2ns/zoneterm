//! Connecting to an SSH server: checking its key and logging in as the user.
use super::config::{Config, Target, Unknown};
use super::known_hosts::{self, Records, Trust};
use super::proxy::{self, Complaint, Proxy};
use super::question::{Kind, ask};
use crate::app_name;
use russh::client::{self, AuthResult, KeyboardInteractiveAuthResponse as Interactive};
use russh::keys::agent::AgentIdentity;
use russh::keys::agent::client::{AgentClient, AgentStream};
use russh::keys::{
    Algorithm, HashAlg, PrivateKey, PrivateKeyWithHashAlg, PublicKey, PublicKeyOrCertificate,
    decode_secret_key,
};
use russh::{MethodKind, MethodSet};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::pin::Pin;
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::io::{AsyncRead, AsyncWrite};
use tokio::sync::watch;
use zeroize::Zeroizing;

/// Attempts per password, passphrase or interactive login, as in OpenSSH.
const ATTEMPTS: usize = 3;
/// How long the server may take to judge one login attempt.
const AUTH_TIMEOUT: Duration = Duration::from_secs(if cfg!(test) { 3 } else { 60 });

/// What the user has entered or accepted for one server. It opens further connections in the
/// same window and is never stored.
#[derive(Default)]
pub(super) struct Secrets {
    /// The user and server they belong to. The configuration can change in the meantime.
    server: String,
    password: Option<Zeroizing<String>>,
    /// Decrypted private keys by file.
    keys: HashMap<PathBuf, Arc<PrivateKey>>,
    /// The server key accepted in this window, in case it could not be recorded.
    accepted: Option<PublicKey>,
}

/// Why a login or one of its steps failed.
#[derive(Debug)]
pub(super) struct Failure(String);

impl From<russh::Error> for Failure {
    fn from(error: russh::Error) -> Self {
        Self(message(&error))
    }
}

impl From<russh::SendError> for Failure {
    fn from(_: russh::SendError) -> Self {
        Self(message(&russh::Error::SendError))
    }
}

/// Tells whether a question to the user is open. Dropping the receiver abandons the login.
type Asking = Arc<watch::Sender<bool>>;

/// Wait for the user, which does not count as the server's time.
async fn waiting<T>(asking: &Asking, question: impl Future<Output = T>) -> T {
    asking.send_replace(true);
    let answer = question.await;
    asking.send_replace(false);
    answer
}

/// Run `work`, or return `None` when the server takes longer than `limit`. The time starts
/// again after each question to the user.
async fn limited<T>(
    limit: Duration,
    asked: &mut watch::Receiver<bool>,
    work: impl Future<Output = T>,
) -> Option<T> {
    let late = async {
        loop {
            let _ = asked.wait_for(|asked| !asked).await;
            if tokio::time::timeout(limit, asked.wait_for(|asked| *asked))
                .await
                .is_err()
            {
                break;
            }
        }
    };
    tokio::select! {
        result = work => Some(result),
        () = late => None,
    }
}

fn cancelled() -> String {
    tr!("已取消登录", "Login cancelled").into()
}

pub(super) fn message(error: &russh::Error) -> String {
    use russh::Error;
    match error {
        Error::NoCommonAlgo { .. } => tr!(
            concat!("SSH 服务器只支持 ", app_name!(), " 不接受的旧加密算法"),
            concat!(
                "The SSH server supports only old encryption algorithms that ",
                app_name!(),
                " does not accept."
            )
        )
        .into(),
        Error::Disconnect | Error::HUP | Error::SendError | Error::RecvError => tr!(
            "SSH 服务器关闭了连接",
            "The SSH server closed the connection."
        )
        .into(),
        error => tr_fmt!("SSH 连接出错 · {error}", "SSH connection error · {error}"),
    }
}

fn revoked(position: &str) -> Failure {
    Failure(tr_fmt!(
        "已拒绝连接：服务器的密钥已被吊销（{position}）",
        "Connection refused: the server's key is revoked ({position})."
    ))
}

/// Checks the server's key while connecting.
pub(super) struct Client {
    config: Arc<Config>,
    records: Records,
    accepted: Arc<Mutex<Option<PublicKey>>>,
    asking: Asking,
}

impl client::Handler for Client {
    type Error = Failure;

    async fn check_server_key(&mut self, key: &PublicKeyOrCertificate) -> Result<bool, Failure> {
        let PublicKeyOrCertificate::PublicKey { key, .. } = key else {
            return Ok(false);
        };
        for file in &self.config.revoked {
            let position = file.display();
            if known_hosts::revoked(file, key).map_err(|error| {
                Failure(tr_fmt!(
                    "已拒绝连接：无法读取 RevokedHostKeys 指定的吊销列表 · {error}\n{position}",
                    "Connection refused: the list of revoked keys that RevokedHostKeys names cannot be read · {error}\n{position}"
                ))
            })? {
                return Err(revoked(&position.to_string()));
            }
        }
        match self.records.check(key) {
            Trust::Known => return Ok(true),
            Trust::Revoked(position) => {
                return Err(revoked(&position));
            }
            Trust::Changed(record) => {
                let own = &self.config.known_hosts[..self.config.own_files];
                // ZoneTerm does not edit the files of the system.
                let fixed = self.records.outside(own);
                if fixed.is_none() && self.config.unknown != Unknown::Refuse {
                    self.confirm_new_key(&record.key, key).await?;
                    self.save_records(key, true)?;
                    *self.accepted.lock().unwrap() = Some(key.clone());
                    return Ok(true);
                }
                let position = fixed.unwrap_or(&record).position();
                return Err(Failure(tr_fmt!(
                    "已拒绝连接：服务器的密钥与记录不一致，可能有人冒充这台服务器。若服务器确实换了密钥，请先删除旧记录：\n{position}",
                    "Connection refused: the server's key does not match the recorded one, so someone may be impersonating it. If the server really has a new key, delete the old record first:\n{position}"
                )));
            }
            Trust::Unknown => {}
        }
        let accepted = self.accepted.lock().unwrap().clone();
        match accepted {
            Some(accepted) if accepted == *key => return Ok(true),
            Some(accepted) if self.config.unknown != Unknown::Refuse => {
                self.confirm_new_key(&accepted, key).await?;
                // The accepted key could not be recorded either.
                self.save_records(key, false)?;
                *self.accepted.lock().unwrap() = Some(key.clone());
                return Ok(true);
            }
            _ => {}
        }
        // As in OpenSSH, the same key recorded without the port is trusted too.
        if let Some(name) = &self.config.portless_name
            && let Trust::Known = Records::read(&self.config.known_hosts, name).check(key)
        {
            return Ok(true);
        }
        // The login has timed out in the meantime.
        if self.asking.is_closed() {
            return Err(Failure(cancelled()));
        }
        match self.config.unknown {
            Unknown::Accept => {}
            Unknown::Refuse => {
                return Err(Failure(
                    tr!(
                        "已拒绝连接：没有这台服务器的密钥记录，而 SSH 配置要求必须有记录",
                        "Connection refused: the server's key is not recorded, and the SSH configuration requires a record."
                    )
                    .into(),
                ));
            }
            Unknown::Ask => {
                let kind = Kind::HostKey {
                    server: self.config.known_name.clone(),
                    algorithm: key.algorithm().to_string(),
                    fingerprint: key.fingerprint(HashAlg::Sha256).to_string(),
                };
                if waiting(&self.asking, ask(&self.config, kind, None))
                    .await
                    .is_none()
                {
                    return Err(Failure(cancelled()));
                }
            }
        }
        self.save_records(key, false)?;
        *self.accepted.lock().unwrap() = Some(key.clone());
        Ok(true)
    }
}

impl Client {
    /// Let the user decide whether `key` replaces `old`, the key this server had before.
    async fn confirm_new_key(&self, old: &PublicKey, key: &PublicKey) -> Result<(), Failure> {
        // The login has timed out in the meantime.
        if self.asking.is_closed() {
            return Err(Failure(cancelled()));
        }
        let describe = |key: &PublicKey| {
            let fingerprint = key.fingerprint(HashAlg::Sha256);
            (key.algorithm().to_string(), fingerprint.to_string())
        };
        let kind = Kind::ChangedKey {
            server: self.config.known_name.clone(),
            old: describe(old),
            new: describe(key),
        };
        let answer = waiting(&self.asking, ask(&self.config, kind, None)).await;
        answer.map(drop).ok_or_else(|| Failure(cancelled()))
    }

    fn save_records(&self, key: &PublicKey, replacing: bool) -> Result<(), Failure> {
        let config = &self.config;
        match self.records.save(
            &config.known_hosts,
            config.own_files,
            config.record.as_deref(),
            &config.known_name,
            key,
            config.hash_names,
        ) {
            Ok(false) => Err(Failure(
                tr!(
                    "确认期间服务器密钥记录已更改，请重新连接",
                    "The host key record changed during confirmation. Please reconnect."
                )
                .into(),
            )),
            Err(error) if replacing => Err(Failure(tr_fmt!(
                "无法更新 known_hosts 中的密钥记录 · {error}",
                "Could not update the key record in known_hosts · {error}"
            ))),
            // As in OpenSSH, failure to record a first key does not end the login.
            _ => Ok(()),
        }
    }
}

/// Connect to the first address that answers within `limit`. `None` if the last one timed out.
pub(super) async fn connect_any(
    addresses: impl IntoIterator<Item = std::net::SocketAddr>,
    limit: Duration,
) -> Option<std::io::Result<tokio::net::TcpStream>> {
    let mut last = None;
    for address in addresses {
        let connect = tokio::net::TcpStream::connect(address);
        last = tokio::time::timeout(limit, connect).await.ok();
        if let Some(Ok(_)) = last {
            break;
        }
    }
    last
}

/// The way to a server: a connection of its own, a jump host's or a command's.
trait Stream: AsyncRead + AsyncWrite + Send + Unpin {}
impl<T: AsyncRead + AsyncWrite + Send + Unpin> Stream for T {}

fn timed_out(config: &Config) -> String {
    tr_fmt!(
        "连接 {}:{} 超时",
        "Connecting to {}:{} timed out.",
        config.host,
        config.port
    )
}

async fn connect_directly(config: &Config) -> Result<tokio::net::TcpStream, String> {
    let address = (config.host.as_str(), config.port);
    let addresses = tokio::time::timeout(config.timeout, tokio::net::lookup_host(address))
        .await
        .map_err(|_| timed_out(config))?;
    let stream = match addresses {
        Ok(addresses) => connect_any(addresses, config.timeout)
            .await
            .ok_or_else(|| timed_out(config))?,
        Err(error) => Err(error),
    };
    let stream = stream.map_err(|error| {
        tr_fmt!(
            "无法连接 {}:{} · {error}",
            "Could not connect to {}:{} · {error}",
            config.host,
            config.port
        )
    })?;
    let _ = stream.set_nodelay(true);
    Ok(stream)
}

/// Connect to the server at the start of `route` through those that follow it.
async fn reach(route: &[Arc<Config>]) -> Result<(Box<dyn Stream>, Option<Complaint>), String> {
    let config = &route[0];
    Ok(match &config.proxy {
        None => (Box::new(connect_directly(config).await?), None),
        Some(Proxy::Jump(_)) => {
            let limit = config.timeout;
            let tunnel = super::tunnel(&route[1..], &config.host, config.port, limit).await?;
            (Box::new(tunnel), None)
        }
        Some(Proxy::Command(line)) => {
            let (tunnel, complaint) = proxy::run(line).map_err(|error| {
                tr_fmt!(
                    "无法运行 ProxyCommand · {error}",
                    "Could not run the ProxyCommand · {error}"
                )
            })?;
            (Box::new(tunnel), Some(complaint))
        }
    })
}

/// Connect to the server that the user's configuration names `alias` and log in.
pub(super) async fn connect(
    alias: &str,
    secrets: &mut Secrets,
) -> Result<client::Handle<Client>, String> {
    let target = Target::new(alias);
    let route = tokio::task::spawn_blocking(move || super::config::route(target))
        .await
        .map_err(|error| error.to_string())??;
    connect_along(&route, secrets).await
}

/// Log in to the server at the start of `route`, and before that to the jump hosts that follow
/// it unless they are connected.
pub(super) fn connect_along<'a>(
    route: &'a [Arc<Config>],
    secrets: &'a mut Secrets,
) -> Pin<Box<dyn Future<Output = Result<client::Handle<Client>, String>> + Send + 'a>> {
    Box::pin(connect_once(route, secrets))
}

async fn connect_once(
    route: &[Arc<Config>],
    secrets: &mut Secrets,
) -> Result<client::Handle<Client>, String> {
    let config = route[0].clone();
    let (stream, complaint) = reach(route).await?;
    let records = Records::read(&config.known_hosts, &config.known_name);
    // SHA-1 signatures are not accepted, as in OpenSSH.
    let mut preferred = russh::Preferred::DEFAULT;
    let mut algorithms = preferred.key.to_vec();
    algorithms.retain(|a| *a != russh::keys::Algorithm::Rsa { hash: None });
    // A key recorded without the port counts too, but one recorded with it comes first.
    if let Some(name) = &config.portless_name {
        Records::read(&config.known_hosts, name).prefer(&mut algorithms);
    }
    records.prefer(&mut algorithms);
    preferred.key = algorithms.into();
    let settings = client::Config {
        preferred,
        nodelay: true,
        keepalive_interval: Some(Duration::from_secs(15)),
        keepalive_max: 3,
        ..Default::default()
    };
    let server = format!("{}@{}", config.user, config.known_name);
    if secrets.server != server {
        *secrets = Secrets {
            server,
            ..Default::default()
        };
    }
    let accepted = Arc::new(Mutex::new(secrets.accepted.clone()));
    let (asking, mut open) = watch::channel(false);
    let asking = Arc::new(asking);
    let client = Client {
        config: config.clone(),
        records,
        accepted: accepted.clone(),
        asking: asking.clone(),
    };
    let handshake = client::connect_stream(settings.into(), stream, client);
    let handshake = limited(config.timeout, &mut open, handshake)
        .await
        .unwrap_or_else(|| Err(Failure(timed_out(&config))));
    let accepted = accepted.lock().unwrap().clone();
    let decided = accepted != secrets.accepted;
    secrets.accepted = accepted;
    let started = match handshake {
        Ok(mut handle) => match verdict(handle.authenticate_none(&config.user)).await {
            // russh reports a closed connection as a refusal.
            Ok(AuthResult::Failure { .. }) if handle.is_closed() => {
                Err(message(&russh::Error::Disconnect))
            }
            Ok(result) => Ok((handle, result)),
            Err(message) if handle.is_closed() => Err(message),
            Err(message) => return Err(message),
        },
        Err(Failure(message)) => Err(message),
    };
    let (mut handle, result) = match started {
        Ok(started) => started,
        // The server did not wait for the user to decide about its key. That is settled now.
        Err(_) if decided => return connect_along(route, secrets).await,
        Err(mut message) => {
            // Only the command knows why it brought no connection.
            if let Some(complaint) = complaint {
                let text = printable(&complaint.text().await);
                if !text.is_empty() {
                    message.push_str(" · ");
                    message.push_str(&text);
                }
            }
            return Err(message);
        }
    };
    log_in(&mut handle, result, &config, secrets, &asking, &mut open).await?;
    Ok(handle)
}

/// Wait for the server's verdict on a login attempt that asks the user nothing.
async fn verdict<T, E: Into<Failure>>(
    attempt: impl Future<Output = Result<T, E>>,
) -> Result<T, String> {
    match tokio::time::timeout(AUTH_TIMEOUT, attempt).await {
        Ok(result) => result.map_err(|error| error.into().0),
        Err(_) => Err(login_timed_out()),
    }
}

fn login_timed_out() -> String {
    tr!("SSH 登录超时", "The SSH login timed out.").into()
}

async fn log_in(
    handle: &mut client::Handle<Client>,
    mut result: AuthResult,
    config: &Config,
    secrets: &mut Secrets,
    asking: &Asking,
    asked: &mut watch::Receiver<bool>,
) -> Result<(), String> {
    let user = config.user.as_str();
    let mut keys = None;
    let mut attempts = vec![0; config.methods.len()];
    let mut problem = None;
    loop {
        let (methods, partial) = match result {
            AuthResult::Success => return Ok(()),
            AuthResult::Failure {
                remaining_methods,
                partial_success,
            } => (remaining_methods, partial_success),
        };
        if handle.is_closed() {
            return Err(message(&russh::Error::Disconnect));
        }
        // The server accepted one method and wants another.
        if partial {
            attempts.fill(0);
        }
        let mut tried = None;
        for (method, attempts) in config.methods.iter().zip(&mut attempts) {
            if !methods.contains(method) {
                continue;
            }
            let retry = (*attempts > 0)
                .then(|| tr!("登录未通过，请重试", "That was not accepted. Try again."));
            tried = match method {
                MethodKind::PublicKey => {
                    if keys.is_none() {
                        keys = Some(Keys::load(config, secrets, &mut problem).await);
                    }
                    let Some(next) = keys.as_mut().and_then(Keys::next) else {
                        continue;
                    };
                    match next.offer(handle, config, secrets, asking, asked).await {
                        Ok(result) => Some(result),
                        Err(Refusal::Failed(reason)) => return Err(reason),
                        // Nothing was decided, so the same methods remain.
                        Err(Refusal::Skipped(reason)) => {
                            problem = Some(reason);
                            Some(unchanged(methods.clone()))
                        }
                    }
                }
                _ if *attempts >= ATTEMPTS => continue,
                MethodKind::KeyboardInteractive => {
                    *attempts += 1;
                    let (result, answered) = interactive(handle, config, retry).await?;
                    // Without a question, another attempt would end the same.
                    if !answered {
                        *attempts = ATTEMPTS;
                    }
                    Some(result)
                }
                _ => {
                    let password = match secrets.password.take() {
                        Some(password) => password,
                        None => {
                            *attempts += 1;
                            let label =
                                tr_fmt!("{user}@{} 的密码", "Password for {user}@{}", config.host);
                            ask(config, Kind::Secret { label, echo: false }, retry)
                                .await
                                .ok_or_else(cancelled)?
                        }
                    };
                    let result =
                        verdict(handle.authenticate_password(user, password.as_str())).await?;
                    if matches!(
                        result,
                        AuthResult::Success
                            | AuthResult::Failure {
                                partial_success: true,
                                ..
                            }
                    ) {
                        secrets.password = Some(password);
                    }
                    Some(result)
                }
            };
            break;
        }
        let Some(next) = tried else {
            let mut text = tr_fmt!(
                "{user}@{} 拒绝登录",
                "{user}@{} refused the login",
                config.host
            );
            if let Some(problem) = problem {
                text.push_str(" · ");
                text.push_str(&problem);
            }
            return Err(text);
        };
        result = next;
    }
}

fn unchanged(remaining_methods: MethodSet) -> AuthResult {
    AuthResult::Failure {
        remaining_methods,
        partial_success: false,
    }
}

/// Answer the server's own questions, such as a one-time code. Also tells whether there were any.
async fn interactive(
    handle: &mut client::Handle<Client>,
    config: &Config,
    mut note: Option<&'static str>,
) -> Result<(AuthResult, bool), String> {
    let user = config.user.as_str();
    let mut asked = false;
    let mut step = verdict(handle.authenticate_keyboard_interactive_start(user, None)).await?;
    loop {
        let (instructions, prompts) = match step {
            Interactive::Success => return Ok((AuthResult::Success, asked)),
            Interactive::Failure {
                remaining_methods,
                partial_success,
            } => {
                let result = AuthResult::Failure {
                    remaining_methods,
                    partial_success,
                };
                return Ok((result, asked));
            }
            Interactive::InfoRequest {
                instructions,
                prompts,
                ..
            } => (instructions, prompts),
        };
        asked = true;
        let mut answers = Vec::new();
        let notice = printable(&instructions);
        if prompts.is_empty() && !notice.is_empty() {
            ask(config, Kind::Notice(notice), None)
                .await
                .ok_or_else(cancelled)?;
        }
        for prompt in prompts {
            let label = printable(&format!("{instructions}\n{}", prompt.prompt));
            let echo = prompt.echo;
            let answer = ask(config, Kind::Secret { label, echo }, note.take()).await;
            answers.push(answer.ok_or_else(cancelled)?);
        }
        let answers = answers.iter_mut().map(|a| std::mem::take(&mut **a));
        let answers = answers.collect();
        step = verdict(handle.authenticate_keyboard_interactive_respond(answers)).await?;
    }
}

/// Text from the server, on one line and of a length that fits a dialog.
fn printable(text: &str) -> String {
    let words = text.split(|c: char| c.is_whitespace() || c.is_control());
    let line = words
        .filter(|w| !w.is_empty())
        .collect::<Vec<_>>()
        .join(" ");
    line.chars().take(300).collect()
}

type Agent = AgentClient<Box<dyn AgentStream + Send + Unpin>>;

/// Why a key brought no verdict from the server.
enum Refusal {
    /// The login cannot go on.
    Failed(String),
    /// This key cannot be used.
    Skipped(String),
}

enum Key {
    Agent(PublicKey),
    File(Arc<PrivateKey>),
    /// An encrypted file. Its passphrase is asked for once the server accepts the key.
    Locked {
        path: PathBuf,
        text: Zeroizing<String>,
        public: PublicKey,
    },
}

/// The keys to offer, in order.
struct Keys {
    agent: Option<Agent>,
    keys: std::vec::IntoIter<Key>,
}

struct Offer<'a> {
    agent: Option<&'a mut Agent>,
    key: Key,
}

impl Keys {
    /// As in OpenSSH, the agent's keys come before the files, and keys that the configuration
    /// names come before the agent's others.
    async fn load(config: &Config, secrets: &Secrets, problem: &mut Option<String>) -> Self {
        let mut files = Vec::new();
        let mut named = Vec::new();
        for path in &config.identities {
            if let Some(key) = secrets.keys.get(path) {
                named.push(key.public_key().clone());
                files.push(Key::File(key.clone()));
                continue;
            }
            // The agent may hold a key of which only the public half is a file.
            let public = read_public(path);
            named.extend(public.clone());
            let Ok(text) = std::fs::read_to_string(path).map(Zeroizing::new) else {
                continue;
            };
            if let Ok(public) = PublicKey::from_openssh(&text) {
                named.push(public);
                continue;
            }
            match read_private(path, text, public) {
                Ok(key) => {
                    named.push(key.public().clone());
                    files.push(key);
                }
                Err(reason) => *problem = Some(reason),
            }
        }
        let named = |key: &PublicKey| named.iter().any(|n| n.key_data() == key.key_data());
        let mut agent = connect_agent(config.agent.as_deref()).await;
        let mut held = Vec::new();
        if let Some(client) = &mut agent {
            let listed = tokio::time::timeout(AUTH_TIMEOUT, client.request_identities()).await;
            for identity in listed.ok().and_then(Result::ok).unwrap_or_default() {
                if let AgentIdentity::PublicKey { key, .. } = identity
                    && (!config.identities_only || named(&key))
                {
                    held.push(key);
                }
            }
            held.sort_by_key(|key| !named(key));
        }
        files.retain(|file| {
            if held
                .iter()
                .any(|k| k.key_data() == file.public().key_data())
            {
                return false;
            }
            let hardware = matches!(
                file.public().algorithm(),
                Algorithm::SkEd25519 | Algorithm::SkEcdsaSha2NistP256
            );
            if hardware {
                // The file only refers to the key, and russh cannot use the hardware.
                *problem = Some(
                    tr!(
                        "硬件密钥要先用 ssh-add 加入密钥代理",
                        "A hardware key has to be added to the key agent with ssh-add"
                    )
                    .into(),
                );
            }
            !hardware
        });
        let keys: Vec<_> = held.into_iter().map(Key::Agent).chain(files).collect();
        Self {
            agent,
            keys: keys.into_iter(),
        }
    }

    fn next(&mut self) -> Option<Offer<'_>> {
        let key = self.keys.next()?;
        Some(Offer {
            agent: self.agent.as_mut(),
            key,
        })
    }
}

#[cfg(windows)]
async fn connect_agent(path: Option<&Path>) -> Option<Agent> {
    let agent = AgentClient::connect_named_pipe(path?).await.ok()?;
    Some(agent.dynamic())
}

#[cfg(unix)]
async fn connect_agent(path: Option<&Path>) -> Option<Agent> {
    Some(AgentClient::connect_uds(path?).await.ok()?.dynamic())
}

fn read_public(path: &Path) -> Option<PublicKey> {
    let mut file = path.as_os_str().to_owned();
    file.push(".pub");
    PublicKey::from_openssh(&std::fs::read_to_string(file).ok()?).ok()
}

fn read_private(
    path: &Path,
    text: Zeroizing<String>,
    public: Option<PublicKey>,
) -> Result<Key, String> {
    match decode_secret_key(&text, None) {
        Ok(key) => Ok(Key::File(key.into())),
        Err(russh::keys::Error::KeyIsEncrypted) => {
            // Only OpenSSH's own format keeps the public half readable.
            let public = PrivateKey::from_openssh(&text)
                .map(|key| key.public_key().clone())
                .ok()
                .or(public);
            match public {
                Some(public) => Ok(Key::Locked {
                    path: path.to_owned(),
                    text,
                    public,
                }),
                None => Err(tr_fmt!(
                    "加密的密钥 {} 旁边缺少 .pub 公钥文件",
                    "The encrypted key {} has no .pub file next to it",
                    path.display()
                )),
            }
        }
        Err(error) => Err(tr_fmt!(
            "无法读取密钥 {} · {error}",
            "Could not read the key {} · {error}",
            path.display()
        )),
    }
}

impl Key {
    fn public(&self) -> &PublicKey {
        match self {
            Key::Agent(public) | Key::Locked { public, .. } => public,
            Key::File(key) => key.public_key(),
        }
    }
}

impl Offer<'_> {
    async fn offer(
        self,
        handle: &mut client::Handle<Client>,
        config: &Config,
        secrets: &mut Secrets,
        asking: &Asking,
        asked: &mut watch::Receiver<bool>,
    ) -> Result<AuthResult, Refusal> {
        let user = config.user.as_str();
        let hash = if self.key.public().algorithm().is_rsa() {
            let best = verdict(handle.best_supported_rsa_hash()).await;
            best.map_err(Refusal::Failed)?.flatten()
        } else {
            None
        };
        match self.key {
            Key::File(key) => {
                let key = PrivateKeyWithHashAlg::new(key, hash);
                verdict(handle.authenticate_publickey(user, key))
                    .await
                    .map_err(Refusal::Failed)
            }
            Key::Agent(public) => {
                let Some(agent) = self.agent else {
                    return Err(Refusal::Skipped(String::new()));
                };
                // Hardware keys and agents that confirm each use wait for the user.
                let mut signer = Unhurried {
                    signer: agent,
                    asking,
                };
                let login = handle.authenticate_publickey_with(user, public, hash, &mut signer);
                limited(AUTH_TIMEOUT, asked, login)
                    .await
                    .ok_or_else(|| Refusal::Failed(login_timed_out()))?
                    .map_err(|error| {
                        Refusal::Skipped(tr_fmt!(
                            "密钥代理未能签名 · {error}",
                            "The key agent could not sign · {error}"
                        ))
                    })
            }
            Key::Locked { path, text, public } => {
                let mut locked = Locked {
                    config,
                    path: &path,
                    text,
                    key: None,
                };
                let mut signer = Unhurried {
                    signer: &mut locked,
                    asking,
                };
                let login = handle.authenticate_publickey_with(user, public, hash, &mut signer);
                let result = limited(AUTH_TIMEOUT, asked, login)
                    .await
                    .ok_or_else(|| Refusal::Failed(login_timed_out()))?
                    .map_err(|refusal: LockedError| refusal.0)?;
                if let Some(key) = locked.key {
                    secrets.keys.insert(path, key);
                }
                Ok(result)
            }
        }
    }
}

/// A signer that waits for the user.
struct Unhurried<'a, S> {
    signer: &'a mut S,
    asking: &'a Asking,
}

impl<S: russh::Signer + Send> russh::Signer for Unhurried<'_, S> {
    type Error = S::Error;

    async fn auth_sign(
        &mut self,
        key: &AgentIdentity,
        hash: Option<HashAlg>,
        data: Vec<u8>,
    ) -> Result<Vec<u8>, S::Error> {
        waiting(self.asking, self.signer.auth_sign(key, hash, data)).await
    }
}

/// Signs with an encrypted key after asking for its passphrase.
struct Locked<'a> {
    config: &'a Config,
    path: &'a Path,
    text: Zeroizing<String>,
    key: Option<Arc<PrivateKey>>,
}

struct LockedError(Refusal);

impl From<russh::SendError> for LockedError {
    fn from(error: russh::SendError) -> Self {
        Self(Refusal::Skipped(Failure::from(error).0))
    }
}

impl russh::Signer for Locked<'_> {
    type Error = LockedError;

    async fn auth_sign(
        &mut self,
        _: &AgentIdentity,
        hash: Option<HashAlg>,
        mut data: Vec<u8>,
    ) -> Result<Vec<u8>, LockedError> {
        let key = self.unlock().await.map_err(LockedError)?;
        let signature = sign(&key, hash, &data)
            .map_err(|error| LockedError(Refusal::Skipped(error.to_string())))?;
        // The packet ends with the signature as an SSH string.
        data.extend((signature.len() as u32).to_be_bytes());
        data.extend(signature);
        self.key = Some(key);
        Ok(data)
    }
}

impl Locked<'_> {
    async fn unlock(&self) -> Result<Arc<PrivateKey>, Refusal> {
        let mut note = None;
        for _ in 0..ATTEMPTS {
            let label = tr_fmt!(
                "密钥 {} 的口令",
                "Passphrase for the key {}",
                self.path.display()
            );
            let passphrase = ask(self.config, Kind::Secret { label, echo: false }, note)
                .await
                .ok_or_else(|| Refusal::Failed(cancelled()))?;
            let text = self.text.clone();
            // Deriving the key is slow on purpose.
            let key =
                tokio::task::spawn_blocking(move || decode_secret_key(&text, Some(&passphrase)))
                    .await;
            if let Ok(Ok(key)) = key {
                return Ok(key.into());
            }
            note = Some(tr!("口令不正确，请重试", "Wrong passphrase. Try again."));
        }
        Err(Refusal::Skipped(tr_fmt!(
            "密钥 {} 的口令不正确",
            "Wrong passphrase for the key {}",
            self.path.display()
        )))
    }
}

/// The encoded SSH signature of `data`.
fn sign(
    key: &PrivateKey,
    hash: Option<HashAlg>,
    data: &[u8],
) -> Result<Vec<u8>, Box<dyn std::error::Error>> {
    use russh::keys::signature::Signer;
    use russh::keys::ssh_encoding::Encode;
    use russh::keys::ssh_key::{Signature, private::KeypairData};
    let signature: Signature = match key.key_data() {
        KeypairData::Rsa(pair) => (pair, hash).try_sign(data)?,
        _ => key.try_sign(data)?,
    };
    let mut bytes = Vec::new();
    signature.encode(&mut bytes)?;
    Ok(bytes)
}
