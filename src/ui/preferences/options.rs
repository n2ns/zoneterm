use super::*;
use crate::i18n::LanguagePreference;
use crate::settings::HistoryLimit;
use crate::workspace::CliState;
use engine::app_name;

impl Workspace {
    pub(super) fn toggle(&self, id: &'static str, enabled: bool) -> Stateful<Div> {
        let ink = self.ink();
        row()
            .id(id)
            .flex_none()
            .w(px(36.))
            .h(px(21.))
            .rounded_full()
            .px(px(3.))
            .cursor_pointer()
            .bg(ink.rgb(if enabled { MINT } else { QUIET }))
            .when(enabled, |s| s.justify_end())
            .child(
                div()
                    .size(px(15.))
                    .rounded_full()
                    .bg(if enabled && !self.light() {
                        ink.rgb(CANVAS)
                    } else {
                        ink.rgb(WHITE)
                    }),
            )
    }

    fn stack_options(&self, compact: bool) -> bool {
        compact && (self.settings().ui_size > 15 || self.settings().sidebar_size > 17)
    }

    pub(super) fn option(&self, title: &'static str, hint: &'static str, compact: bool) -> Div {
        self.option_row(title, (!compact).then(|| div().child(hint)), compact)
    }

    pub(super) fn option_row(&self, title: &'static str, hint: Option<Div>, compact: bool) -> Div {
        let ink = self.ink();
        let stack = self.stack_options(compact);
        row()
            .flex_none()
            .when(stack, |s| s.flex_col().items_start())
            .min_h(px(if compact { 68. } else { 88. }))
            .py(px(12.))
            .gap(px(18.))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .when(stack, |s| s.flex_none().w_full())
                    .min_w_0()
                    .gap(px(5.))
                    .child(div().child(title))
                    .when_some(hint, |s, hint| {
                        s.child(
                            hint.text_size(self.settings().ui_px(style::text::BODY))
                                .text_color(ink.rgb(MUTED)),
                        )
                    }),
            )
    }

    pub(super) fn choices<T: Copy + PartialEq + 'static>(
        &self,
        id: &'static str,
        choices: impl IntoIterator<Item = (T, &'static str, Option<&'static str>)>,
        selected: T,
        compact: bool,
        apply: fn(&mut Self, T, &mut Window, &mut Context<Self>),
        cx: &Context<Self>,
    ) -> Div {
        let ink = self.ink();
        row()
            .w(px(if compact { 348. } else { 402. }))
            .when(self.stack_options(compact), |s| s.w_full())
            .flex_none()
            .rounded(px(style::corner::CONTROL))
            .p(px(3.))
            .gap(px(3.))
            .bg(ink.rgb(CANVAS))
            .children(
                choices
                    .into_iter()
                    .enumerate()
                    .map(|(index, (value, label, icon))| {
                        let active = selected == value;
                        let color = if active { TEXT } else { MUTED };
                        row()
                            .id((id, index))
                            .flex_1()
                            .min_h(px(34.))
                            .justify_center()
                            .gap(px(6.))
                            .rounded(px(style::corner::SMALL))
                            .cursor_pointer()
                            .text_size(self.settings().ui_px(style::text::BODY))
                            .text_color(ink.rgb(color))
                            .when(active, |s| s.bg(ink.rgb(SELECTED)))
                            .when(!active, |s| {
                                s.hover(move |s| s.bg(ink.rgb(HOVER)).text_color(ink.rgb(TEXT)))
                            })
                            .on_click(
                                cx.listener(move |this, _, win, cx| apply(this, value, win, cx)),
                            )
                            .when_some(icon, |s, icon| s.child(ink.glyph(icon, 16., color)))
                            .child(div().min_w_0().text_center().child(label))
                    }),
            )
    }

    pub(super) fn general_options(&self, width: f32, cx: &Context<Self>) -> Div {
        let compact = width < f32::from(self.settings().ui_extent(700.));
        let options = div()
            .flex()
            .flex_col()
            .child(
                self.option(
                    tr!("界面语言", "Language"),
                    if cfg!(windows) {
                        tr!(
                            "跟随系统时，中文系统使用简体中文，其他系统使用英文。",
                            "Use Simplified Chinese when Windows is in Chinese, or English otherwise."
                        )
                    } else if cfg!(target_os = "macos") {
                        tr!(
                            "跟随系统时，中文系统使用简体中文，其他系统使用英文。",
                            "Use Simplified Chinese when macOS is in Chinese, or English otherwise."
                        )
                    } else {
                        tr!(
                            "跟随系统时，中文系统使用简体中文，其他系统使用英文。",
                            "Use Simplified Chinese when the system is in Chinese, or English otherwise."
                        )
                    },
                    compact,
                )
                .child(self.choices(
                    "language",
                    [
                        (
                            LanguagePreference::System,
                            tr!("跟随系统", "Follow system"),
                            None,
                        ),
                        (LanguagePreference::Zh, "简体中文", None),
                        (LanguagePreference::En, "English", None),
                    ],
                    self.settings().language,
                    compact,
                    |app, language, _, cx| app.set_language(language, cx),
                    cx,
                )),
            )
            .child(
                self.option(
                    tr!("展开终端侧边栏", "Show terminal sidebar"),
                    tr!(
                        "返回终端时显示选中的侧边栏面板。关闭后仅保留活动栏。",
                        "Show the selected sidebar panel when returning to the terminal. Turn off to keep only the activity bar."
                    ),
                    compact,
                )
                .child(
                    self.toggle("settings-sidebar", !self.sidebar_state().hidden)
                        .on_click(cx.listener(|app, _, win, cx| app.toggle_sidebar(win, cx))),
                ),
            )
            .child(
                self.option(
                    tr!("显示隐藏文件和目录", "Show hidden files and folders"),
                    tr!(
                        "在目录树和目录选择器中显示以点开头的项目。",
                        "Show dot-prefixed entries in Explorer and the folder picker."
                    ),
                    compact,
                )
                .child(
                    self.toggle(
                        "settings-hidden-directories",
                        self.settings().show_hidden_directories,
                    )
                    .on_click(cx.listener(|app, _, _, cx| app.toggle_hidden_directories(cx))),
                ),
            )
            .child(
                self.option(
                    tr!("显示 Git 忽略的文件和目录", "Show files and folders ignored by Git"),
                    tr!(
                        "在目录树和目录选择器中显示被 .gitignore 等规则忽略的项目。",
                        "Show entries that .gitignore and similar rules exclude in Explorer and the folder picker."
                    ),
                    compact,
                )
                .child(
                    self.toggle("settings-ignored-files", self.settings().show_ignored_files)
                        .on_click(cx.listener(|app, _, _, cx| app.toggle_ignored_files(cx))),
                ),
            )
            .child(
                self.option(
                    tr!("运行时阻止系统休眠", "Keep the computer awake"),
                    tr!(
                        concat!(app_name!(), " 打开期间，系统不会因空闲而自动睡眠或休眠。屏幕仍会照常关闭。"),
                        concat!("While ", app_name!(), " is open, the computer does not sleep when idle. The display can still turn off.")
                    ),
                    compact,
                )
                .child(
                    self.toggle("settings-keep-awake", self.settings().keep_awake)
                        .on_click(cx.listener(|app, _, _, cx| app.toggle_keep_awake(cx))),
                ),
            )
            .child(self.launch_options(cx))
            .child(
                self.option(
                    tr!("允许程序读取剪贴板", "Let programs read the clipboard"),
                    tr!(
                        "仅对新开的本地终端和 WSL 终端生效。开启后，终端中的程序可随时用 OSC 52 读取剪贴板，包括在其中用 ssh 连接的远端。",
                        "New local and WSL terminals only. Programs in them can then read the clipboard with OSC 52 at any time, including servers you reach with ssh there."
                    ),
                    compact,
                )
                .child(
                    self.toggle("settings-clipboard-read", self.settings().clipboard_read)
                        .on_click(cx.listener(|app, _, _, cx| app.toggle_clipboard_read(cx))),
                ),
            );
        #[cfg(windows)]
        let options = options.child(
            self.option(
                tr!("Windows 系统命令集成", "Windows system command integration"),
                tr!(
                    "在新开的 WSL 终端中，将缺少的 Windows、System32 和 Windows PowerShell 目录追加到 PATH 末尾。",
                    "Append the Windows, System32 and Windows PowerShell folders to PATH in new WSL terminals if missing."
                ),
                compact,
            )
            .child(
                self.toggle(
                    "settings-windows-system-path",
                    self.settings().append_windows_system_path,
                )
                .on_click(cx.listener(|app, _, _, cx| app.toggle_windows_system_path(cx))),
            ),
        );
        options
    }

    fn cli_option(&self, agent: Agent, cx: &Context<Self>) -> Div {
        let ink = self.ink();
        let state = self.cli_state(agent);
        let enabled = self.can_auto_approve(agent);
        let (notice, action) = match state {
            CliState::Installed if enabled => (None, None),
            CliState::Installed => (
                Some(tr!(
                    "当前登录 shell 中不支持",
                    "Not supported in this login shell yet"
                )),
                None,
            ),
            CliState::Checking => (Some(tr!("检测中…", "Checking…")), None),
            CliState::Missing => (None, Some(tr!("安装", "Install"))),
            CliState::Installing => (Some(tr!("安装中…", "Installing…")), None),
            CliState::Failed => (
                Some(tr!("安装失败", "Installation failed")),
                Some(tr!("重试", "Retry")),
            ),
            CliState::Unavailable => (
                Some(tr!("检测失败", "Detection failed")),
                Some(tr!("重新检测", "Recheck")),
            ),
            CliState::NotFound => (
                Some(tr!("未在 PATH 中找到", "Not found on PATH")),
                Some(tr!("重新检测", "Recheck")),
            ),
        };
        row()
            .flex_none()
            .min_h(px(58.))
            .gap(px(10.))
            .child(ink.session_icon(Some(agent)))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_w_0()
                    .child(div().truncate().child(agent.label()))
                    .when_some(notice, |s, message| {
                        s.child(
                            div()
                                .truncate()
                                .text_size(self.settings().ui_px(style::text::SMALL))
                                .text_color(ink.rgb(MUTED))
                                .child(message),
                        )
                    }),
            )
            .when_some(action, |s, label| {
                let install = matches!(state, CliState::Missing | CliState::Failed);
                let id = if install {
                    "install-cli"
                } else {
                    "recheck-cli"
                };
                s.child(
                    row()
                        .id((id, agent as usize))
                        .flex_none()
                        .min_w(self.settings().ui_extent(76.))
                        .min_h(px(30.))
                        .justify_center()
                        .rounded(px(style::corner::ROW))
                        .border_1()
                        .border_color(ink.rgb(BORDER))
                        .text_size(self.settings().ui_px(style::text::BODY))
                        .text_color(ink.rgb(MINT))
                        .cursor_pointer()
                        .hover(move |s| s.bg(ink.rgb(HOVER)))
                        .child(label)
                        .on_click(cx.listener(move |app, _, _, cx| {
                            if install {
                                app.install_cli(agent, cx);
                            } else {
                                app.recheck_cli(agent, cx);
                            }
                        })),
                )
            })
            .child(
                self.toggle(
                    agent.command(),
                    enabled && self.settings().auto_allow(agent),
                )
                .when(!enabled, |s| s.cursor_default().opacity(0.45))
                .when(enabled, |s| {
                    s.on_click(cx.listener(move |app, _, _, cx| {
                        app.toggle_auto_allow(agent, cx);
                    }))
                }),
            )
    }

    pub(super) fn ai_options(&self, compact: bool, cx: &Context<Self>) -> Div {
        let ink = self.ink();
        div().flex().flex_col()
            .child(self.option(
                tr!("AI 空闲休眠", "Hibernate AI"),
                tr!("仅休眠已完成且可恢复的后台 AI 终端，30 分钟后生效", "Suspend completed, resumable background AI sessions after 30 minutes of inactivity."),
                false
            ).child(self.toggle("settings-hibernate", self.settings().hibernate)
                .on_click(cx.listener(|app,_,_,cx| {
                    app.toggle_hibernate(cx);
                }))))
            .child(
                div().flex().flex_col().flex_none().min_h(px(100.)).py(px(16.)).gap(px(6.))
                    .child(div().font_weight(FontWeight::MEDIUM).child(tr!("AI 自动允许", "Auto-approve")))
                    .child(div().text_size(self.settings().ui_px(style::text::BODY)).text_color(ink.rgb(MUTED))
                        .child(tr!("仅对新终端生效，不修改 AI 配置。关闭后遵循各 CLI 的权限设置。", "New terminals only. CLI settings stay unchanged and apply when auto-approval is off.")))
                    .child(div().text_size(self.settings().ui_px(style::text::BODY)).text_color(ink.rgb(DANGER))
                        .child(tr!("开启后，AI 可跳过确认执行命令、删除文件、请求提权或访问工作区外的文件。", "When enabled, AI can run commands, delete files, request elevation or access files outside the workspace without confirmation.")))
            )
            .children(Agent::ALL.map(|agent| self.cli_option(agent, cx)))
            .child(
                self.option(
                    if cfg!(windows) {
                        tr!("Windows 系统通知", "Windows notifications")
                    } else {
                        tr!("系统通知", "System notifications")
                    },
                    tr!(
                        "后台 AI 完成任务、等待确认或运行失败时弹出通知。关闭后仍可在通知中心查看。",
                        "Show banners when a background AI finishes, needs input or fails. The in-app inbox still records these events when off."
                    ),
                    false,
                )
                .child(
                    self.toggle("settings-system-notifications", self.settings().system_notifications)
                        .on_click(cx.listener(|app, _, _, cx| app.toggle_system_notifications(cx))),
                ),
            )
            .child(
                self.option(
                    tr!("启动时恢复 AI 会话", "Restore AI sessions on startup"),
                    tr!(
                        "按会话 ID 恢复上次的对话。先恢复可见终端，后台终端在显示时恢复。",
                        "Resume each conversation by ID. Visible terminals resume first, and background terminals resume when shown."
                    ),
                    false,
                )
                .child(
                    self.toggle("settings-restore-ai", self.settings().restore_ai)
                        .on_click(cx.listener(|app, _, _, cx| app.toggle_restore_ai(cx))),
                ),
            )
            .child(
                self.option(
                    tr!("AI 历史保留数量", "AI history size"),
                    tr!(
                        "每个位置分别计算。超出后，下次更新历史时先移除最久未使用的会话。AI 客户端自己的记录不受影响。",
                        "Counted for each location. Above it, the next change to the history removes the least recently used sessions. The AI clients keep their own records."
                    ),
                    compact,
                )
                .child(self.choices(
                    "settings-history-limit",
                    [
                        (HistoryLimit::Few, "500", None),
                        (HistoryLimit::Normal, "1000", None),
                        (HistoryLimit::Many, "5000", None),
                        (HistoryLimit::Unlimited, tr!("不限制", "Unlimited"), None),
                    ],
                    self.settings().ai_history_limit,
                    compact,
                    |app, limit, _, cx| app.set_history_limit(limit, cx),
                    cx,
                )),
            )
    }
}
