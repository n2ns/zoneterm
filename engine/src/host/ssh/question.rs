//! Questions that logging in asks the user.
use super::config::Config;
use std::sync::LazyLock;
use zeroize::Zeroizing;

pub enum Kind {
    /// The server is not known yet. Any answer trusts its key.
    HostKey {
        server: String,
        algorithm: String,
        fingerprint: String,
    },
    /// The server has another key than the recorded one, which `old` describes like `new`: by its
    /// type and fingerprint. Any answer trusts the new key and drops the old one.
    ChangedKey {
        server: String,
        old: (String, String),
        new: (String, String),
    },
    /// A password, passphrase or other answer. `echo` tells whether it may be shown.
    Secret { label: String, echo: bool },
    /// Something the server asks the user to do elsewhere. Any answer goes on.
    Notice(String),
}

/// Dropping a question without an answer cancels the login.
pub struct Question {
    /// The configuration entry that is being logged in to.
    pub alias: String,
    /// The jump host on the way to it that asks, if it is not the host itself.
    pub jump: Option<String>,
    pub kind: Kind,
    /// Why the previous answer to the same question did not work.
    pub note: Option<&'static str>,
    reply: async_channel::Sender<Zeroizing<String>>,
}

type Queue = (
    async_channel::Sender<Question>,
    async_channel::Receiver<Question>,
);
static QUESTIONS: LazyLock<Queue> = LazyLock::new(async_channel::unbounded);

/// The questions of every login in this process. The window answers them.
pub fn questions() -> async_channel::Receiver<Question> {
    QUESTIONS.1.clone()
}

impl Question {
    /// A question and where its answer arrives.
    pub fn new(
        alias: &str,
        kind: Kind,
        note: Option<&'static str>,
    ) -> (Self, async_channel::Receiver<Zeroizing<String>>) {
        let (reply, answer) = async_channel::bounded(1);
        let alias = alias.to_owned();
        let question = Self {
            alias,
            jump: None,
            kind,
            note,
            reply,
        };
        (question, answer)
    }

    pub fn answer(self, text: Zeroizing<String>) {
        let _ = self.reply.try_send(text);
    }
}

/// The user's answer, or `None` when they cancel.
pub(super) async fn ask(
    config: &Config,
    kind: Kind,
    note: Option<&'static str>,
) -> Option<Zeroizing<String>> {
    let (mut question, answer) = Question::new(&config.opens, kind, note);
    let asks = &config.target.alias;
    question.jump = (*asks != config.opens).then(|| asks.clone());
    QUESTIONS.0.send(question).await.ok()?;
    answer.recv().await.ok()
}
