// Modified by ZoneTerm. See ../../N2N.md for the changes.
//! System notifications over the XDG notifications D-Bus interface.

use gpui_util::collections::FxHashMap;
use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;
use std::time::{Duration, Instant};

use futures::StreamExt as _;
use futures::channel::mpsc;
use gpui::{
    ForegroundExecutor, SharedString, SystemNotification, SystemNotificationResponse, Task,
};

/// The XDG action key invoked when the user activates the notification body
/// rather than a specific action button.
const DEFAULT_ACTION: &str = "default";

const SERVER: &str = "org.freedesktop.Notifications";
const SERVER_PATH: &str = "/org/freedesktop/Notifications";

/// A window that a click should raise asks for the token at once. Later the token no longer
/// stands for what the user did last.
const TOKEN_LIFETIME: Duration = Duration::from_secs(5);

/// A response with the activation token that the server sent for it.
type Response = (SystemNotificationResponse, Option<String>);

type ResponseCallback = Rc<RefCell<Option<Box<dyn FnMut(SystemNotificationResponse)>>>>;

pub(crate) struct SystemNotificationState {
    response_sender: mpsc::UnboundedSender<Response>,
    response_receiver: Option<mpsc::UnboundedReceiver<Response>>,
    callback: ResponseCallback,
    activation_token: Rc<RefCell<Option<(String, Instant)>>>,
    _response_task: Option<Task<()>>,
}

impl SystemNotificationState {
    pub(crate) fn new() -> Self {
        let (response_sender, response_receiver) = mpsc::unbounded();
        Self {
            response_sender,
            response_receiver: Some(response_receiver),
            callback: Rc::new(RefCell::new(None)),
            activation_token: Rc::default(),
            _response_task: None,
        }
    }

    pub(crate) fn show(&self, app_name: Option<&str>, notification: SystemNotification) {
        let app_name = app_name.map(str::to_owned).unwrap_or_else(executable_name);
        let mut actions = vec![DEFAULT_ACTION.to_string(), DEFAULT_ACTION.to_string()];
        let mut action_ids = FxHashMap::default();
        for (index, action) in notification.actions.iter().enumerate() {
            let transport_id = format!("gpui-action-{index}");
            actions.extend([transport_id.clone(), action.label.to_string()]);
            action_ids.insert(transport_id, action.id.clone());
        }

        let sender = self.response_sender.clone();
        let tag = notification.tag.clone();
        // This connects to the session bus and blocks until the notification
        // closes, so it runs off the UI thread.
        let spawn_result = std::thread::Builder::new()
            .name("system-notification".to_string())
            .spawn(move || {
                let (transport_id, token) =
                    match post(&app_name, &notification.title, &notification.body, &actions) {
                        Ok(Some(invoked)) => invoked,
                        Ok(None) => return,
                        Err(error) => {
                            log::warn!("failed to show system notification: {error}");
                            return;
                        }
                    };
                let Some(action_id) = response_action_id(&transport_id, &action_ids) else {
                    log::warn!("system notification returned unknown action {transport_id:?}");
                    return;
                };
                sender
                    .unbounded_send((SystemNotificationResponse { tag, action_id }, token))
                    .ok();
            });
        if let Err(error) = spawn_result {
            log::warn!("failed to spawn system notification thread: {error}");
        }
    }

    pub(crate) fn dismiss(&self, _tag: &str) {
        // The XDG notifications protocol only allows closing via the
        // server-assigned id, which only the thread that posted it knows;
        // stale notifications simply age out of the shade.
    }

    /// The token of the notification that the user just clicked. It lets one window
    /// take the focus.
    pub(crate) fn take_activation_token(&self) -> Option<String> {
        let (token, received) = self.activation_token.take()?;
        (received.elapsed() < TOKEN_LIFETIME).then_some(token)
    }

    pub(crate) fn on_response(
        &mut self,
        executor: &ForegroundExecutor,
        callback: Box<dyn FnMut(SystemNotificationResponse)>,
    ) {
        *self.callback.borrow_mut() = Some(callback);

        // Responses arrive from per-notification threads; this task hands
        // them to the registered callback on the main thread.
        if let Some(mut receiver) = self.response_receiver.take() {
            let callback = self.callback.clone();
            let activation_token = self.activation_token.clone();
            self._response_task = Some(executor.spawn(async move {
                while let Some((response, token)) = receiver.next().await {
                    *activation_token.borrow_mut() = token.map(|token| (token, Instant::now()));
                    // Take the callback out for the call: it may re-enter the
                    // platform or replace itself.
                    let taken = callback.borrow_mut().take();
                    if let Some(mut taken) = taken {
                        taken(response);
                        callback.borrow_mut().get_or_insert(taken);
                    }
                }
            }));
        }
    }
}

fn executable_name() -> String {
    std::env::current_exe()
        .ok()
        .and_then(|path| Some(path.file_name()?.to_string_lossy().into_owned()))
        .unwrap_or_default()
}

/// Posts a notification and waits until it closes. Returns the invoked action, if any, with the
/// activation token that the server sent before it.
fn post(
    app_name: &str,
    title: &str,
    body: &str,
    actions: &[String],
) -> zbus::Result<Option<(String, Option<String>)>> {
    let connection = zbus::blocking::Connection::session()?;
    // Listen before posting. GNOME sends the signals to this connection only, so they cannot be
    // read from another one.
    let rule = zbus::MatchRule::builder()
        .msg_type(zbus::message::Type::Signal)
        .interface(SERVER)?
        .path(SERVER_PATH)?
        .build();
    let signals = zbus::blocking::MessageIterator::for_match_rule(rule, &connection, None)?;
    let hints: HashMap<&str, zbus::zvariant::Value> = HashMap::new();
    let id: u32 = connection
        .call_method(
            Some(SERVER),
            SERVER_PATH,
            Some(SERVER),
            "Notify",
            &(app_name, 0u32, "", title, body, actions, hints, -1i32),
        )?
        .body()
        .deserialize()?;
    let mut token = None;
    for signal in signals {
        let signal = signal?;
        let header = signal.header();
        let body = signal.body();
        match header.member().map(|member| member.as_str()) {
            Some("ActivationToken") => {
                if let Ok((target, value)) = body.deserialize::<(u32, String)>()
                    && target == id
                {
                    token = Some(value);
                }
            }
            Some("ActionInvoked") => {
                if let Ok((target, action)) = body.deserialize::<(u32, String)>()
                    && target == id
                {
                    return Ok(Some((action, token)));
                }
            }
            Some("NotificationClosed") => {
                if let Ok((target, _)) = body.deserialize::<(u32, u32)>()
                    && target == id
                {
                    return Ok(None);
                }
            }
            _ => {}
        }
    }
    Ok(None)
}

fn response_action_id(
    transport_id: &str,
    action_ids: &FxHashMap<String, SharedString>,
) -> Option<Option<SharedString>> {
    if transport_id == DEFAULT_ACTION {
        Some(None)
    } else {
        action_ids.get(transport_id).cloned().map(Some)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn caller_action_ids_do_not_collide_with_transport_action_ids() {
        let action_ids = FxHashMap::from_iter([
            ("gpui-action-0".to_string(), SharedString::from("default")),
            ("gpui-action-1".to_string(), SharedString::from("__closed")),
        ]);

        assert_eq!(response_action_id(DEFAULT_ACTION, &action_ids), Some(None));
        assert_eq!(
            response_action_id("gpui-action-0", &action_ids),
            Some(Some("default".into()))
        );
        assert_eq!(
            response_action_id("gpui-action-1", &action_ids),
            Some(Some("__closed".into()))
        );
        assert_eq!(response_action_id("unknown", &action_ids), None);
    }
}
