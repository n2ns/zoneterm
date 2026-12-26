//! Deliver PTY updates to their owning session and coalesce screen invalidations.
use super::*;
use crate::{Status, tabs::updates::UpdateAction};

/// Coalesces terminal output into at most one repaint per frame.
#[derive(Default)]
pub(super) struct OutputFrame {
    pub(super) pending: bool,
    pub(super) dirty: bool,
}

impl OutputFrame {
    /// Mark new output. Returns true when no frame callback is pending yet, so the
    /// caller should schedule one.
    fn request(&mut self) -> bool {
        self.dirty = true;
        !std::mem::replace(&mut self.pending, true)
    }

    /// The scheduled frame arrived. Returns whether output is still unpainted.
    fn arrive(&mut self) -> bool {
        self.pending = false;
        self.dirty
    }

    /// A render paints all pending output.
    fn painted(&mut self) {
        self.dirty = false;
    }
}

impl Workspace {
    /// Called at the start of each render: the frame paints all pending output, and a
    /// tab drag that GPUI no longer tracks is over.
    pub(crate) fn begin_render(&mut self, cx: &mut Context<Self>) {
        self.sync_sidebar_visibility();
        if !self.sidebar.hidden
            || self.text.edit.is_some()
            || self.fullscreen()
            || self.overlays.preferences.is_some()
            || self.overlays.menu.is_some()
            || self.overlays.search.is_some()
            || self.overlays.blocks_chrome()
        {
            self.sidebar.peek_timer = None;
            self.sidebar.peeking = false;
        }
        self.sync_activity_clock(cx);
        self.frame.painted();
        if !cx.has_active_drag() {
            self.pointer.drag = None;
        }
        self.report_focus();
    }

    // The activity panel and decision menu share a single visible timer.
    fn sync_activity_clock(&mut self, cx: &mut Context<Self>) {
        let decisions = self.overlays.menu == Some(crate::ui::Menu::Tasks(Status::Waiting));
        if decisions
            && !crate::tabs::activity::live(&self.tabs).any(|t| t.status == Status::Waiting)
        {
            self.overlays.menu = None;
        }
        let visible = self.sidebar.activity
            && self.overlays.preferences.is_none()
            && if self.fullscreen() {
                self.fullscreen_sidebar_visible()
            } else {
                !self.sidebar.hidden
            };
        if !(decisions && self.overlays.menu.is_some()
            || visible && self.tabs.iter().any(Tab::activity_timed))
        {
            self.sidebar.activity_clock = None;
        } else if self.sidebar.activity_clock.is_none() {
            self.sidebar.activity_clock = Some(cx.spawn(async move |view, cx| {
                loop {
                    cx.background_executor()
                        .timer(std::time::Duration::from_secs(1))
                        .await;
                    if view.update(cx, |_, cx| cx.notify()).is_err() {
                        break;
                    }
                }
            }));
        }
    }

    pub(crate) fn watch_session(
        &self,
        id: usize,
        rx: async_channel::Receiver<()>,
        cx: &mut Context<Self>,
    ) {
        let Some(tab) = self.tabs.get(id) else {
            return;
        };
        let identity = tab.session.identity();
        cx.spawn(async move |view, cx| {
            while rx.recv().await.is_ok() {
                if !matches!(
                    view.update_in(cx, |this, window, cx| {
                        let Some(index) = this
                            .tabs
                            .iter()
                            .position(|t| t.id == id && identity.matches(&t.session))
                        else {
                            // Keep the original shell's watcher until its overlay exits.
                            return this.tabs.get(id).is_some_and(|tab| {
                                tab.shell
                                    .as_ref()
                                    .is_some_and(|shell| identity.matches(&shell.session))
                            });
                        };
                        this.refresh_tab(index, window, cx)
                    }),
                    Ok(true)
                ) {
                    break;
                }
                // Let the UI executor handle input and painting even during continuous output.
                if !rx.is_empty() {
                    cx.background_executor()
                        .timer(std::time::Duration::from_millis(4))
                        .await;
                }
            }
        })
        .detach();
    }

    pub(super) fn refresh_tab(
        &mut self,
        index: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let active = self.tabs.active;
        let focused = self.focused_terminal();
        let palette = self.tab_palette(&self.tabs[index]);
        let tab = &mut self.tabs[index];
        let id = tab.id;
        let Some(update) = tab.session.take_update(palette) else {
            return true;
        };
        if let Some(text) = &update.copy {
            clipboard::write(cx, text.clone());
            tab.session.copied(text);
        }
        if let Some(message) = &update.start_error {
            let name = tab.display_name();
            self.error = Some(if update.disconnected {
                tr_fmt!(
                    "{name} · 无法打开终端 · {message}",
                    "{name} · Could not open the terminal · {message}"
                )
            } else {
                let error = self.hosts.of(&tab.directory).start_error(message);
                format!("{name} · {error}")
            });
        }
        let result = tab.apply_update(update);
        if result.restart_interrupted {
            self.error = Some(super::restart::state_changed());
        }
        let changes = match result.action {
            UpdateAction::ReturnToShell => {
                self.return_to_shell(index, cx);
                return false;
            }
            UpdateAction::Close => {
                self.close_now(id, cx);
                return false;
            }
            UpdateAction::Refresh(changes) => changes,
        };
        // Settings covers terminal output but still shows the status bar.
        let mut redraw = changes.redraw
            || (changes.output
                && self.overlays.preferences.is_none()
                && self.overlays.preview.is_none()
                && self.projects.panes().visible().contains(&id));
        if changes.reported_cwd && active == Some(id) && self.hosts.current().directory != tab.cwd {
            self.hosts.current_mut().directory.clone_from(&tab.cwd);
            redraw = true;
        }
        if changes.status_changed {
            self.alerts.status_changed(
                tab,
                focused != Some(id),
                &self.hosts.host_of(&tab.directory),
                &self.settings,
            );
        }
        let running = !tab.exited;
        if changes.record_history {
            self.record_history(id);
        }
        if changes.output {
            self.refresh_find(id, cx);
        }
        if changes.refresh_search {
            redraw |= self.refresh_search_tab(id);
        }
        if redraw {
            self.schedule_output_frame(window, cx);
        }
        running
    }

    // GPUI redraws invalidated windows synchronously before dispatching keys.
    // Schedule output for the next frame so it can include both new focus and fresh content.
    fn schedule_output_frame(&mut self, window: &mut Window, cx: &Context<Self>) {
        if !self.frame.request() {
            return;
        }
        cx.on_next_frame(window, |this, _, cx| {
            if this.frame.arrive() {
                cx.notify();
            }
        });
    }
}
