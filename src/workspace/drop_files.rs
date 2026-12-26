//! Dropping Windows files onto a terminal.

use super::*;
use crate::ui::drop_files::{LIMIT, Preview, paths};
use gpui::ExternalPaths;
use zoneterm_engine::host::{ssh, windows};

impl Workspace {
    pub(crate) fn drop_files(
        &mut self,
        id: usize,
        paths: &ExternalPaths,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if paths.paths().is_empty()
            || self.overlays.blocks_text()
            || self.text.edit.is_some()
            || self.overlays.search.is_some()
            || self.overlays.find.is_some()
            || self.overlays.preferences.is_some()
        {
            return;
        }
        let Some(tab) = self.tabs.get(id) else {
            return;
        };
        let host = self.host.name_of(&tab.directory).to_owned();
        if ssh::alias(&host).is_some() {
            self.error = Some(
                tr!(
                    "SSH 终端暂不支持拖入文件",
                    "Dropping files is not supported in SSH terminals yet."
                )
                .into(),
            );
            cx.notify();
            return;
        }
        let Some(tab) = self.tabs.live_mut(id) else {
            return;
        };
        let cmd = tab.cmd;
        let files = paths.paths().to_vec();
        let Some(target) = tab.session.input_target(tab.agent, tab.thread.clone()) else {
            return;
        };
        // Paste in drop order within each terminal. Closing
        // the terminal cancels pending deliveries.
        if tab.view.previews.bind(target.generation()) {
            cx.notify();
        }
        let previous = tab.view.previews.pending.take();
        tab.view.previews.pending = Some(cx.spawn(async move |view, cx| {
            if let Some(previous) = previous {
                previous.await;
            }
            let (owner, query) = zoneterm_engine::host::Query::cancellable();
            let (text, files) = cx
                .background_spawn(async move {
                    let text = if host == windows::NAME {
                        paths::windows_words(&files, cmd)
                    } else {
                        paths::convert(&query, &host, &files)
                    };
                    (text, files)
                })
                .await;
            drop(owner);
            let delivered = view.update(cx, |app, cx| {
                let Some(tab) = app.tabs.live(id).filter(|t| target.matches(&t.session)) else {
                    return false;
                };
                match text {
                    Ok(text) => {
                        if !target.deliver(&tab.session, |mode| {
                            paste_bytes(&text, mode.contains(TermMode::BRACKETED_PASTE))
                        }) {
                            return false;
                        }
                        cx.notify();
                    }
                    Err(message) => {
                        app.error = Some(message.into());
                        cx.notify();
                        return false;
                    }
                }
                true
            });
            if !delivered.unwrap_or(false) {
                return;
            }
            let previews = cx
                .background_spawn(async move {
                    files
                        .iter()
                        .rev()
                        .filter_map(|p| Preview::load(p))
                        .take(LIMIT)
                        .collect::<Vec<_>>()
                })
                .await;
            if !previews.is_empty() {
                let _ = view.update(cx, |app, cx| {
                    if let Some(tab) = app.tabs.live_mut(id)
                        && target.matches(&tab.session)
                    {
                        tab.view.previews.append(previews, cx);
                        cx.notify();
                    }
                });
            }
        }));
        self.focus.focus(window, cx);
        self.activate(id, cx);
    }

    /// Remove one dropped-image thumbnail. The inserted path stays in the terminal.
    pub(crate) fn remove_preview(&mut self, id: usize, key: usize, cx: &mut Context<Self>) {
        cx.stop_propagation();
        if let Some(tab) = self.tabs.get_mut(id) {
            tab.view
                .previews
                .images
                .retain(|item| item.read(cx).image.id.0 != key);
            cx.notify();
        }
    }
}
