use super::*;
use crate::settings::FontTarget;
use crate::theme::Scope;

pub(crate) mod fonts;
mod launch;
pub(crate) mod options;
pub(crate) mod shortcuts;
mod themes;
use shortcuts::Editor;

#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub(crate) enum Section {
    #[default]
    General,
    Fonts,
    Appearance,
    Ai,
    Shortcuts,
}

impl Section {
    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::General => tr!("常规", "General"),
            Self::Fonts => tr!("字体", "Fonts"),
            Self::Appearance => tr!("外观", "Appearance"),
            Self::Ai => tr!("AI 助手", "AI Agents"),
            Self::Shortcuts => tr!("快捷键", "Shortcuts"),
        }
    }

    pub(crate) fn icon(self) -> &'static str {
        match self {
            Self::General => "system",
            Self::Fonts => "edit",
            Self::Appearance => "sun",
            Self::Ai => "sparkles",
            Self::Shortcuts => "keyboard",
        }
    }
}

#[derive(Default)]
pub(crate) struct Preferences {
    pub(crate) theme_scope: Scope,
    pub(crate) section: Section,
    pub(crate) fonts: Vec<String>,
    pub(crate) choosing: Option<FontTarget>,
    pub(crate) query: String,
    pub(crate) shortcuts: Option<Editor>,
}

impl Preferences {
    pub(crate) fn select(&mut self, section: Section) {
        self.section = section;
        self.choosing = None;
        self.query.clear();
        self.shortcuts = (section == Section::Shortcuts).then(Editor::default);
    }

    #[cfg(any(test, feature = "window-test"))]
    pub(crate) fn query(&self) -> &str {
        &self.query
    }

    pub(crate) fn searching(&self) -> bool {
        self.choosing.is_some() || self.shortcuts.as_ref().is_some_and(Editor::searching)
    }

    pub(crate) fn recording(&self) -> bool {
        self.shortcuts
            .as_ref()
            .is_some_and(|editor| editor.recording.is_some())
    }

    pub(crate) fn insert_query(&mut self, text: &str) {
        if self.searching() {
            self.query.extend(text.chars().filter(|c| !c.is_control()));
            self.query_changed();
        }
    }

    pub(crate) fn query_changed(&mut self) {
        if let Some(editor) = &mut self.shortcuts {
            editor.query_changed();
        }
    }
}

impl Workspace {
    pub(crate) fn settings_search(
        &self,
        page: &Preferences,
        placeholder: &'static str,
        cx: &Context<Self>,
    ) -> Div {
        let ink = self.ink();
        let view = cx.entity();
        let composed = self.composed();
        let (marked, caret) =
            crate::workspace::input::marked_text(&composed, self.text().marked_selection.end);
        let (before, after) = marked.split_at(caret);
        row()
            .h(px(34.))
            .gap(px(8.))
            .px(px(10.))
            .rounded(px(6.))
            .bg(ink.rgb(colors::BACKGROUND))
            .child(ink.glyph("search", 16., MUTED))
            .when(!page.searching(), |s| {
                s.child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .text_color(ink.rgb(MUTED))
                        .child(if page.query.is_empty() {
                            placeholder.to_owned()
                        } else {
                            page.query.clone()
                        }),
                )
            })
            .when(page.searching(), |s| {
                s.child(
                    row()
                        .flex_1()
                        .min_w_0()
                        .overflow_hidden()
                        .child(
                            div()
                                .min_w_0()
                                .text_ellipsis_start()
                                .overflow_hidden()
                                .whitespace_nowrap()
                                .child(format!("{}{before}", page.query)),
                        )
                        .child(
                            canvas(
                                |_, _, _| (),
                                move |bounds, _, win, cx| {
                                    let app = view.read(cx);
                                    if app.overlays().pending_close.is_some() {
                                        return;
                                    }
                                    win.handle_input(
                                        app.focus(),
                                        ElementInputHandler::new(bounds, view.clone()),
                                        cx,
                                    );
                                    view.update(cx, |app, _| app.set_caret(bounds));
                                    win.paint_quad(gpui::fill(bounds, ink.rgb(MINT)));
                                },
                            )
                            .w(px(1.))
                            .h(self.settings().ui_px(18.))
                            .flex_none(),
                        )
                        .when(!after.is_empty(), |s| s.child(after.to_owned()))
                        .when(page.query.is_empty() && marked.is_empty(), |s| {
                            s.child(
                                div()
                                    .ml(px(4.))
                                    .flex_1()
                                    .min_w_0()
                                    .truncate()
                                    .text_color(ink.rgb(QUIET))
                                    .child(placeholder),
                            )
                        }),
                )
            })
    }

    pub(crate) fn settings_sidebar(
        &self,
        page: &Preferences,
        width: f32,
        header: f32,
        cx: &Context<Self>,
    ) -> scrollbar::Scrolled {
        let ink = self.ink();
        let size = FontTarget::Sidebar.size(self.settings()) as f32;
        let icons_only = width < 56. + 6. * size;
        div()
            .id("settings-sidebar-scroll")
            .font(FontTarget::Sidebar.font(self.settings()))
            .flex()
            .flex_col()
            .flex_none()
            .h_full()
            .w(px(width))
            .px(px(if icons_only { 5. } else { 10. }))
            .bg(ink.rgb(STRIP))
            .border_r_1()
            .border_color(ink.rgb(BORDER))
            .child(
                row()
                    .flex_none()
                    .h(px(header))
                    .when(icons_only, |s| s.justify_center())
                    .when(!icons_only, |s| s.pl(px(12.)))
                    .gap(px(10.))
                    .child(ink.glyph("settings", 18., MUTED))
                    .when(!icons_only, |s| {
                        s.child(
                            div()
                                .font_weight(FontWeight::MEDIUM)
                                .text_size(px(size + 3.))
                                .line_height(px(size + 11.))
                                .child(tr!("设置", "Settings")),
                        )
                    }),
            )
            .children(
                [
                    Section::General,
                    Section::Fonts,
                    Section::Appearance,
                    Section::Ai,
                    Section::Shortcuts,
                ]
                .map(|section| {
                    let active = page.section == section;
                    row()
                        .id(("settings-section", section as usize))
                        .flex_none()
                        .min_h(px(40.))
                        .mb(px(4.))
                        .rounded(px(5.))
                        .gap(px(9.))
                        .when(icons_only, |s| s.justify_center())
                        .when(!icons_only, |s| s.pl(px(11.)))
                        .text_size(px(size))
                        .line_height(px(size + 6.))
                        .cursor_pointer()
                        .text_color(ink.rgb(if active { TEXT } else { MUTED }))
                        .when(active, |s| s.bg(ink.rgb(0x262b2e)))
                        .when(!active, |s| {
                            s.hover(move |s| s.bg(ink.rgb(HOVER)).text_color(ink.rgb(TEXT)))
                        })
                        .on_click(cx.listener(move |app, _, win, cx| {
                            app.select_settings_section(section, win, cx)
                        }))
                        .child(ink.glyph(section.icon(), 17., if active { MINT } else { MUTED }))
                        .when(!icons_only, |s| {
                            s.child(div().flex_1().min_w_0().child(section.label()))
                        })
                }),
            )
            .map(|area| scrollbar::scrolled(ink, area))
    }

    pub(crate) fn settings_content(
        &self,
        page: &Preferences,
        width: f32,
        cx: &Context<Self>,
    ) -> gpui::AnyElement {
        if let Some(editor) = &page.shortcuts {
            return self
                .shortcut_list(page, editor, width, cx)
                .into_any_element();
        }
        if let Some(target) = page.choosing {
            return self.font_selector(page, target, cx).into_any_element();
        }
        let compact = width < 700.;
        let content = match page.section {
            Section::General => self.general_options(width, cx),
            Section::Appearance => self.appearance_options(width, page.theme_scope, cx),
            Section::Fonts => self.font_options(compact, cx),
            Section::Ai => self.ai_options(cx),
            Section::Shortcuts => unreachable!("the shortcut editor is active"),
        };
        div()
            .id(("settings-options", page.section as usize))
            .flex_1()
            .min_h_0()
            // The scrollbar is beside the controls, in the margin of the page.
            .mr(px(-scrollbar::WIDTH))
            .pr(px(scrollbar::WIDTH))
            .child(content)
            .map(|area| scrollbar::scrolled(self.ink(), area))
            .into_any_element()
    }

    pub(crate) fn settings_page(
        &self,
        page: &Preferences,
        sidebar: f32,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let ink = self.ink();
        let caption = row()
            .flex_none()
            .w_full()
            .h(px(TITLE))
            .bg(ink.rgb(crate::theme::TITLE_BG))
            .pl(px(2.))
            .child(titlebar::brand())
            .child(
                row()
                    .id("settings-back")
                    .h(px(26.))
                    .px(px(8.))
                    .gap(px(6.))
                    .rounded(px(5.))
                    .cursor_pointer()
                    .text_size(self.settings().ui_px(13.))
                    .hover(move |s| s.bg(ink.rgb(HOVER)))
                    .on_click(cx.listener(|this, _, _, cx| this.preference_key("back", cx)))
                    .child(ink.glyph("back", 15., MUTED))
                    .child(if page.choosing.is_some() {
                        tr!("返回设置", "Back to Settings")
                    } else {
                        tr!("返回终端", "Back to Terminal")
                    }),
            )
            .child(window_controls::drag_region())
            .child(window_controls::controls(win, ink, cx));
        let width = f32::from(win.viewport_size().width) - sidebar;
        let padding = if width < 600. {
            12.
        } else if width < 700. {
            18.
        } else {
            32.
        };
        // Keep labels and their controls close together on wide displays.
        let content_width = (width - 2. * padding).min(1080.);
        let header = if win.viewport_size().height < px(500.) {
            56.
        } else {
            80.
        };
        let title = page
            .choosing
            .map_or_else(|| page.section.label(), FontTarget::label);
        div()
            .flex_1()
            .min_h_0()
            .w_full()
            .flex()
            .flex_col()
            .bg(ink.rgb(PANEL))
            .text_color(ink.rgb(TEXT))
            .child(caption)
            .child(
                row()
                    .w_full()
                    .flex_1()
                    .min_h_0()
                    .child(self.activity_rail(cx))
                    .child(self.settings_sidebar(page, sidebar - sidebar::RAIL_WIDTH, header, cx))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .flex_1()
                            .max_w(px(content_width + 2. * padding))
                            .mx_auto()
                            .min_w_0()
                            .h_full()
                            .px(px(padding))
                            .child(
                                row()
                                    .h(px(header))
                                    .flex_none()
                                    .gap(px(10.))
                                    .border_b_1()
                                    .border_color(ink.rgb(BORDER))
                                    .child(
                                        div()
                                            .flex_1()
                                            .text_size(self.settings().ui_px(19.))
                                            .font_weight(FontWeight::MEDIUM)
                                            .child(title),
                                    )
                                    .when(
                                        content_width > f32::from(self.settings().ui_px(452.)),
                                        |s| {
                                            s.child(
                                                div()
                                                    .text_size(self.settings().ui_px(12.))
                                                    .text_color(ink.rgb(QUIET))
                                                    .child(tr!(
                                                        "更改自动保存",
                                                        "Changes save automatically"
                                                    )),
                                            )
                                        },
                                    )
                                    .when(!page.searching() && !page.recording(), |s| {
                                        s.child(
                                            div()
                                                .ml(px(12.))
                                                .text_size(self.settings().ui_px(12.))
                                                .text_color(ink.rgb(QUIET))
                                                .child("Esc"),
                                        )
                                    })
                                    .child(
                                        ink.tool(3, "close", tr!("关闭设置", "Close settings"))
                                            .on_click(cx.listener(|app, _, win, cx| {
                                                app.focus_workspace(win, cx)
                                            })),
                                    ),
                            )
                            .child(self.settings_content(page, content_width, cx)),
                    ),
            )
    }
}

#[test]
pub(crate) fn font_search_accepts_unicode_and_keeps_pastes_on_one_line() {
    let mut page = Preferences::default();
    page.insert_query("ignored");
    assert!(page.query.is_empty());
    page.choosing = Some(FontTarget::Sidebar);
    page.insert_query("微软");
    page.insert_query("雅黑 UI\r\n");
    assert_eq!(page.query, "微软雅黑 UI");
}
