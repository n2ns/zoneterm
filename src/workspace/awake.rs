//! Keeps the computer awake while the window is open, if the setting is on.
use super::Workspace;
use engine::app_name;
use engine::platform::awake::KeepAwake;
use gpui::{AppContext, Context};

#[derive(Default)]
pub(super) struct Awake {
    request: Option<KeepAwake>,
    /// The system is being asked, which can take seconds on Linux.
    pending: bool,
}

impl Workspace {
    /// Follow the setting, also when it changed while the system was being asked.
    pub(super) fn sync_awake(&mut self, cx: &mut Context<Self>) {
        let wanted = self.settings.keep_awake;
        if self.awake.pending || wanted == self.awake.request.is_some() {
            return;
        }
        self.awake.pending = true;
        let old = self.awake.request.take();
        let change = cx.background_spawn(async move {
            drop(old);
            wanted
                .then(|| KeepAwake::start(concat!(app_name!(), " is running")))
                .transpose()
        });
        cx.spawn(async move |view, cx| {
            let result = change.await;
            let _ = view.update(cx, |app, cx| {
                app.awake.pending = false;
                match result {
                    Ok(request) => {
                        app.awake.request = request;
                        app.sync_awake(cx);
                    }
                    // Not asked again until the setting changes or ZoneTerm restarts.
                    Err(e) => {
                        app.error = Some(tr_fmt!(
                            "无法阻止系统休眠 · {e}",
                            "Could not keep the computer awake · {e}"
                        ));
                        cx.notify();
                    }
                }
            });
        })
        .detach();
    }
}
