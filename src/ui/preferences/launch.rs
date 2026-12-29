use super::*;
use crate::{settings::LaunchDefault, workspace::CliState};

impl Workspace {
    pub(super) fn launch_options(&self, cx: &Context<Self>) -> Div {
        div()
            .flex()
            .flex_col()
            .flex_none()
            .py(px(20.))
            .gap(px(12.))
            .child(
                div()
                    .font_weight(FontWeight::MEDIUM)
                    .child(tr!("新建终端", "New terminal")),
            )
            .child(
                div()
                    .text_color(self.ink().rgb(MUTED))
                    .text_size(self.settings().ui_px(style::text::BODY))
                    .child(tr!(
                        "点击 +、打开新工作区或分屏时使用默认选项，右键点击 + 可临时选择其他类型。",
                        "The default applies to +, new workspaces and new panes. Right-click + to choose another type."
                    )),
            )
            .child(self.launch_choices(None, cx))
            .when_some(self.project_root(), |s, root| {
                s.child(self.launch_choices(Some(root), cx))
            })
    }

    fn launch_choices(&self, root: Option<&str>, cx: &Context<Self>) -> Div {
        let ink = self.ink();
        let host = &self.host().id;
        let (id, title, selected) = match root {
            None => (
                "launch-global",
                tr!("全局默认", "Global default").to_owned(),
                Some(self.settings().launch_default(host, None)),
            ),
            Some(root) => (
                "launch-workspace",
                tr_fmt!(
                    "当前工作区 · {}",
                    "Current workspace · {}",
                    root::label(root)
                ),
                self.settings().launch_override(host, root::path(root)),
            ),
        };
        let fixed = [
            (None, tr!("跟随全局", "Use global default")),
            (Some(LaunchDefault::Ask), tr!("每次询问", "Always ask")),
            (Some(LaunchDefault::Shell), tr!("普通终端", "Shell")),
        ];
        let agents = Agent::ALL
            .into_iter()
            .map(|agent| (Some(LaunchDefault::Agent(agent)), agent.label()));
        let choices = fixed
            .into_iter()
            .skip(usize::from(root.is_none()))
            .chain(agents);
        let root = root.map(Arc::<str>::from);
        let mut buttons = row().flex_wrap().gap(px(6.));
        for (index, (value, label)) in choices.enumerate() {
            let active = value == selected;
            let state = match value {
                Some(LaunchDefault::Agent(agent)) => self.cli_state(agent),
                _ => CliState::Installed,
            };
            let available = state == CliState::Installed;
            if !available && !active {
                continue;
            }
            let root = root.clone();
            buttons = buttons.child(
                row()
                    .id((id, index))
                    .min_h(px(34.))
                    .px(px(10.))
                    .rounded(px(style::corner::ROW))
                    .text_size(self.settings().ui_px(style::text::BODY))
                    .text_color(ink.rgb(if active { MINT } else { TEXT }))
                    .bg(ink.rgb(if active { SELECTED } else { CANVAS }))
                    .when(available && !active, |s| {
                        s.cursor_pointer()
                            .hover(move |s| s.bg(ink.rgb(HOVER)))
                            .on_click(cx.listener(move |app, _, _, cx| {
                                app.choose_launch_default(root.as_deref(), value, cx);
                            }))
                    })
                    .child(label)
                    .when(!available, |s| {
                        s.child(match state {
                            CliState::Checking => tr!(" · 检测中…", " · Checking…"),
                            _ => tr!(" · 不可用", " · Unavailable"),
                        })
                    }),
            );
        }
        div()
            .flex()
            .flex_col()
            .gap(px(6.))
            .child(div().truncate().child(title))
            .child(buttons)
    }
}
