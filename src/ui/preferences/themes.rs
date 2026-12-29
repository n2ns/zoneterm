use super::*;
use crate::{settings::Settings, theme::Theme};

impl Workspace {
    pub(super) fn appearance_options(&self, width: f32, scope: Scope, cx: &Context<Self>) -> Div {
        let compact = width < f32::from(self.settings().ui_extent(700.));
        let density = self.settings().terminal_density();
        let (size, height) = density;
        let title = match density {
            Settings::STANDARD_DENSITY | Settings::COMPACT_DENSITY => {
                tr!("终端密度", "Terminal density")
            }
            _ => tr!("终端密度 · 自定义", "Terminal density · Custom"),
        };
        let hint = div().child(if compact {
            format!("{size} px · {height}%")
        } else {
            tr_fmt!(
                "字号 {size} px，行高 {height}%。可在“字体”中单独调整。",
                "{size} px at {height}% line height. Adjust each in Fonts."
            )
        });
        div()
            .flex()
            .flex_col()
            .child(
                self.option_row(title, Some(hint), compact).child(
                    self.choices(
                        "terminal-density",
                        [
                            (Settings::STANDARD_DENSITY, tr!("标准", "Standard"), None),
                            (Settings::COMPACT_DENSITY, tr!("紧凑", "Compact"), None),
                        ],
                        density,
                        compact,
                        |app, preset, _, cx| app.set_terminal_density(preset, cx),
                        cx,
                    )
                    .when(compact, |s| {
                        s.w(self.settings().ui_extent(208.).min(px(width)))
                    }),
                ),
            )
            .child(
                self.option(
                    tr!("紧凑界面", "Compact interface"),
                    tr!(
                        "缩小侧边栏、菜单、搜索、通知和选择列表的行距。不影响标签栏和终端。",
                        "Use less space in the sidebar, menus, search, notifications and pickers. Tab bars and terminals stay the same."
                    ),
                    compact,
                )
                .child(
                    self.toggle("settings-compact-ui", self.settings().compact_ui)
                        .on_click(cx.listener(|app, _, _, cx| app.toggle_compact_ui(cx))),
                ),
            )
            .child(self.theme_options(width, compact, scope, cx))
    }

    fn theme_options(&self, width: f32, compact: bool, scope: Scope, cx: &Context<Self>) -> Div {
        let selected = self.selected_theme(scope);
        let scopes = [
            (Scope::App, tr!("程序", "App"), None),
            (Scope::Terminals, tr!("终端默认", "Terminals"), None),
            (Scope::Folder, tr!("当前工作区", "Workspace"), None),
            (Scope::Tab, tr!("当前终端", "This tab"), None),
        ];
        let available = if self.current().is_some() {
            scopes.len()
        } else if self.project_root().is_some() {
            3
        } else {
            2
        };
        let hint = match scope {
            Scope::Folder => self.project_root().map(|root| {
                div().truncate().child(format!(
                    "{} · {}",
                    self.host().label(),
                    root::folder(&self.host().id, root::path(root))
                ))
            }),
            Scope::Tab => self
                .current()
                .map(|tab| div().truncate().child(tab.display_name())),
            Scope::App => (!compact).then(|| {
                div().child(tr!(
                    "标题栏、侧边栏、菜单和设置页",
                    "Title bar, sidebar, menus and settings"
                ))
            }),
            Scope::Terminals => (!compact)
                .then(|| div().child(tr!("未单独指定主题的终端", "Terminals without an override"))),
        };
        div()
            .flex()
            .flex_col()
            .flex_none()
            .child(
                self.option_row(tr!("主题范围", "Theme scope"), hint, compact)
                    .child(self.choices(
                        "theme-scope",
                        scopes.into_iter().take(available),
                        scope,
                        compact,
                        |app, scope, _, cx| app.select_theme_scope(scope, cx),
                        cx,
                    )),
            )
            .child(
                self.option(
                    tr!("主题", "Theme"),
                    tr!(
                        "选择浅色、深色、跟随系统或下方的预设主题。",
                        "Use light, dark, system, or a preset below."
                    ),
                    compact,
                )
                .child(self.choices(
                    "theme",
                    [
                        (Theme::Light, tr!("浅色", "Light"), Some("sun")),
                        (Theme::Dark, tr!("深色", "Dark"), Some("moon")),
                        (Theme::System, tr!("跟随系统", "System"), Some("system")),
                    ],
                    selected,
                    compact,
                    Self::set_theme,
                    cx,
                )),
            )
            .child(self.theme_presets(width, scope, selected, cx))
    }

    fn theme_presets(&self, width: f32, scope: Scope, selected: Theme, cx: &Context<Self>) -> Div {
        let gap = 10.;
        let (count, limit) = if scope == Scope::App {
            (Theme::PRESETS.len(), 4.)
        } else {
            (Theme::PRESETS.len() + Theme::TERMINAL_PRESETS.len(), 5.)
        };
        let min_width = f32::from(self.settings().ui_extent(164.));
        let columns = ((width + gap) / (min_width + gap)).clamp(1., limit) as usize;
        let mut presets = Theme::PRESETS
            .into_iter()
            .chain(Theme::TERMINAL_PRESETS)
            .take(count);
        div()
            .flex()
            .flex_col()
            .flex_none()
            .pt(px(18.))
            .pb(px(12.))
            .gap(px(gap))
            .child(self.theme_heading(scope, cx))
            .children((0..count).step_by(columns).map(|start| {
                let filled = (count - start).min(columns);
                row()
                    .flex_none()
                    .gap(px(gap))
                    .children(
                        presets.by_ref().take(filled).map(|(theme, name)| {
                            self.theme_card(theme, name, theme == selected, cx)
                        }),
                    )
                    .children((filled..columns).map(|_| div().flex_1().min_w_0()))
            }))
    }

    fn theme_heading(&self, scope: Scope, cx: &Context<Self>) -> Div {
        let header = row().flex_wrap().gap(px(8.)).child(
            div()
                .flex_1()
                .font_weight(FontWeight::MEDIUM)
                .child(tr!("预设主题", "Theme presets")),
        );
        let reset = match scope {
            Scope::App => return header,
            Scope::Terminals => tr!("跟随程序", "Follow app"),
            Scope::Folder => tr!("继承上级", "Inherit parent"),
            Scope::Tab => tr!("继承目录", "Inherit folder"),
        };
        let ink = self.ink();
        let button = |id: &'static str, label: &'static str, active: bool| {
            div()
                .id(id)
                .cursor_pointer()
                .px(px(10.))
                .py(px(4.))
                .rounded(px(style::corner::ROW))
                .text_size(self.settings().ui_px(style::text::BODY))
                .text_color(ink.rgb(if active { MINT } else { MUTED }))
                .when(active, |s| s.bg(ink.rgb(SELECTED)))
                .hover(move |s| s.bg(ink.rgb(HOVER)))
                .child(label)
        };
        header
            .child(
                button("inherit-theme", reset, self.theme_inherited(scope))
                    .on_click(cx.listener(move |app, _, win, cx| app.reset_theme(scope, win, cx))),
            )
            .when(scope == Scope::Folder, |s| {
                let rule = self.project_root().and_then(|root| {
                    self.settings()
                        .directory_themes
                        .get(&self.host().id, root::path(root))
                });
                s.child(
                    button(
                        "folder-default",
                        tr!("跟随终端默认", "Use terminal default"),
                        rule == Some(None),
                    )
                    .on_click(cx.listener(|app, _, _, cx| app.set_folder_theme(Some(None), cx))),
                )
            })
    }

    fn theme_card(
        &self,
        theme: Theme,
        name: &'static str,
        active: bool,
        cx: &Context<Self>,
    ) -> Stateful<Div> {
        let ink = self.ink();
        let colors = theme.palette(false);
        div()
            .id(("code-theme", theme as usize))
            .flex_1()
            .min_w_0()
            .flex()
            .flex_col()
            .gap(px(7.))
            .px(px(12.))
            .py(px(8.))
            .rounded(px(style::corner::ROW))
            .bg(rgb(colors.background))
            .border_1()
            .border_color(ink.rgb(if active { MINT } else { BORDER }))
            .cursor_pointer()
            .hover(move |s| s.border_color(ink.rgb(MINT)))
            .child(
                row()
                    .gap(px(6.))
                    .text_color(rgb(colors.foreground))
                    .text_size(self.settings().ui_px(style::text::BODY))
                    .child(div().flex_1().min_w_0().truncate().child(name))
                    .when(active, |s| {
                        s.child(glyph("check", 15., colors.foreground).flex_none())
                    }),
            )
            .child(row().gap(px(5.)).children([1, 3, 2, 6, 4, 5].map(|i| {
                div()
                    .flex_1()
                    .h(px(5.))
                    .rounded(px(style::corner::SWATCH))
                    .bg(rgb(colors.ansi[i]))
            })))
            .on_click(cx.listener(move |app, _, win, cx| app.set_theme(theme, win, cx)))
    }
}
