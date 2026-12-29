use super::*;
use gpui::{ElementId, Entity, StyleRefinement, WeakEntity};
use zoneterm_engine::host::Host;

#[derive(PartialEq)]
pub(super) enum Strip {
    Session {
        id: usize,
        compact: bool,
        dense: bool,
        title: String,
        agent: Option<Agent>,
        status: crate::Status,
        sleeping: bool,
        exited: bool,
        pinned: bool,
        active: bool,
        ink: Ink,
    },
    Navigation {
        ink: Ink,
        menu: Option<Menu>,
        compact: bool,
    },
    Tools {
        ink: Ink,
        id: usize,
        tools: panes::PaneTools,
        zoomed: bool,
        cwd: String,
    },
    Footer {
        ink: Ink,
        live: bool,
        count: usize,
        menu: Option<Menu>,
        unread: bool,
        host: Host,
        path: Option<gpui::SharedString>,
    },
}

struct StripView {
    face: gpui::SharedString,
    size: u32,
    language: crate::i18n::Language,
    strip: Strip,
    workspace: WeakEntity<Workspace>,
}

impl Strip {
    // GPUI checks geometry and hover invalidation. Keep native window controls
    // outside cached views because their hitboxes must be registered every frame.
    pub(super) fn cached<I: Into<ElementId>>(
        self,
        id: I,
        style: StyleRefinement,
        settings: &crate::settings::Settings,
        window: &mut Window,
        cx: &mut Context<Workspace>,
    ) -> impl IntoElement + use<I> {
        window.with_global_id(id.into(), |key, window| {
            window.with_element_state(key, |previous: Option<Entity<StripView>>, _| {
                let language = crate::i18n::language();
                let (face, size) = match self {
                    Strip::Session { .. } => (&settings.sidebar_font, settings.sidebar_size),
                    _ => (&settings.ui_font, settings.ui_size),
                };
                if let Some(view) = &previous {
                    let old = view.read(cx);
                    if old.language == language
                        && old.size == size
                        && &old.face == face
                        && old.strip == self
                    {
                        return (view.clone().cached(style), view.clone());
                    }
                }
                let state = StripView {
                    face: face.clone(),
                    size,
                    language,
                    strip: self,
                    workspace: cx.weak_entity(),
                };
                // Keep the row's GPUI identity through a pending mouse gesture.
                // Paint changed content immediately, then resume caching.
                if let Some(view) = previous
                    && matches!(state.strip, Strip::Session { .. })
                {
                    view.update(cx, |row, _| *row = state);
                    return (view.clone().into_element(), view);
                }
                let view = cx.new(|_| state);
                (view.clone().cached(style), view)
            })
        })
    }
}

impl Render for StripView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.workspace
            .update(cx, |app, cx| match self.strip {
                Strip::Session { id, compact, .. } => app
                    .tabs()
                    .get(id)
                    .map(|tab| app.tab_row(tab, compact, cx).into_any_element())
                    .unwrap_or_else(|| div().into_any_element()),
                Strip::Navigation { .. } => app.navigation(window, cx).into_any_element(),
                Strip::Tools { id, tools, ink, .. } => {
                    app.pane_tools(id, tools, ink, cx).into_any_element()
                }
                Strip::Footer {
                    live,
                    count,
                    ref path,
                    ..
                } => app.status(live, path.clone(), count, cx).into_any_element(),
            })
            .unwrap_or_else(|_| div().into_any_element())
    }
}
