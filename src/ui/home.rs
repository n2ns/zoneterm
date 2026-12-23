//! What the window shows without a terminal: the locations to open one in and recent folders.
use super::*;
use crate::workspace::hosts::HostContext;

const CARD_WIDTH: f32 = 208.;
const CARD_GAP: f32 = 12.;
const CARDS_WIDTH: f32 = 3. * CARD_WIDTH + 2. * CARD_GAP;

/// Between the cards and the recent folders beside them.
const COLUMN_GAP: f32 = 32.;
const RECENT_WIDTH: f32 = 320.;
/// Beside two cards in a row, the folders have room for their paths.
const RECENT_WIDE: f32 = 500.;
const RECENT_MAX_WIDTH: f32 = 640.;

#[cfg(any(test, feature = "window-test"))]
thread_local! {
    /// Where the start page, its cards and its recent folders were last painted, for the window
    /// test.
    pub(crate) static CONTENT: std::cell::Cell<[Bounds<gpui::Pixels>; 3]> = Default::default();
}

impl Workspace {
    /// The page of a window without terminals: the locations and, beside them, recent folders.
    pub(super) fn start_page(&self, width: f32, cx: &Context<Self>) -> scrollbar::Scrolled {
        let ink = self.ink();
        let settings = self.settings();
        let width = px(width - 32.);
        let gap = px(COLUMN_GAP);
        let one = settings.ui_extent(CARD_WIDTH);
        // Rounded up, so that the second card does not wrap.
        let two = (one * 2. + px(CARD_GAP)).ceil();
        let most = settings.ui_extent(RECENT_MAX_WIDTH);
        // As many cards in a row as leave room for the folders, which go below in a narrow window.
        let cards = [(two, RECENT_WIDE), (one, RECENT_WIDTH)]
            .into_iter()
            .find(|(cards, recent)| *cards + gap + settings.ui_extent(*recent) <= width);
        let beside = cards.is_some();
        let (cards, recent) = match cards {
            Some((cards, _)) => {
                let rest = width - cards - gap;
                (cards, rest.min(most))
            }
            None => (width.min(two), width.min(most)),
        };
        let title = div()
            .text_size(settings.ui_px(20.))
            .font_weight(FontWeight::SEMIBOLD)
            .child(tr!("在哪里打开终端？", "Where do you want a terminal?"));
        let locations = div()
            .flex_none()
            .w(cards)
            .flex()
            .flex_wrap()
            .gap(px(CARD_GAP))
            .children(
                self.host()
                    .locations()
                    .enumerate()
                    .map(|(i, host)| self.location_card(i, host, cx)),
            )
            .child(
                self.card()
                    .id("start-connect")
                    .border_dashed()
                    .border_color(ink.rgb(QUIET))
                    .cursor_pointer()
                    .hover(move |s| s.bg(ink.rgb(HOVER)))
                    .on_click(cx.listener(|this, e: &gpui::ClickEvent, win, cx| {
                        // Removing the last host moves this card under a double click.
                        if e.click_count() <= 1 {
                            this.choose_host(win, cx);
                        }
                    }))
                    .child(self.card_title(
                        "plus",
                        tr!("连接 SSH 主机", "Connect to SSH Host").to_owned(),
                        tr!("从 SSH 配置里选", "From your SSH configuration"),
                    )),
            );
        let columns = div()
            .flex()
            .map(|s| {
                if beside {
                    s.items_start()
                } else {
                    s.flex_col()
                }
            })
            .gap(gap)
            .child(locations)
            .child(div().flex_none().w(recent).child(self.recent_list(cx)));
        #[cfg(any(test, feature = "window-test"))]
        let columns = columns.on_children_prepainted(|children, _, _| {
            CONTENT.set([CONTENT.get()[0], children[0], children[1]]);
        });
        let content = div();
        #[cfg(any(test, feature = "window-test"))]
        let content = content.on_children_prepainted(|children, _, _| {
            let [_, cards, recent] = CONTENT.get();
            CONTENT.set([children[0].union(&children[1]), cards, recent]);
        });
        div()
            .id("start-page")
            .flex_1()
            .min_h_0()
            .w_full()
            .flex()
            .flex_col()
            .items_center()
            .py(px(40.))
            .child(
                content
                    .flex_none()
                    // Unlike centering in the page, a margin leaves the top in reach when the
                    // content does not fit.
                    .my_auto()
                    .flex()
                    .flex_col()
                    .gap(px(18.))
                    .child(title)
                    .child(columns),
            )
            .map(|area| scrollbar::scrolled(ink, area))
    }

    /// The page of a workspace without terminals while others have some.
    pub(super) fn empty_workspace(&self, width: f32, cx: &Context<Self>) -> scrollbar::Scrolled {
        let ink = self.ink();
        let column = px(width - 32.).min(self.settings().ui_extent(CARDS_WIDTH));
        div()
            .id("empty-workspace")
            .flex_1()
            .min_h_0()
            .w_full()
            .flex()
            .flex_col()
            .items_center()
            .py(px(40.))
            .gap(px(16.))
            .child(
                row()
                    .flex_none()
                    .mt_auto()
                    .size(px(54.))
                    .justify_center()
                    .bg(ink.rgb(0x182e2c))
                    .rounded(px(15.))
                    .child(ink.glyph("terminal", 31., MINT)),
            )
            .child(
                div()
                    .flex_none()
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_size(self.settings().ui_px(18.))
                    .child(tr!("此工作区暂无终端", "No terminals in this workspace")),
            )
            .child(
                row()
                    .gap_2()
                    .flex_none()
                    .child(self.home_launch_button(cx))
                    .child(
                        row()
                            .id("browse")
                            .cursor_pointer()
                            .rounded(px(7.))
                            .bg(ink.rgb(HOVER))
                            .hover(move |s| s.bg(ink.rgb(0x303b48)))
                            .px_3()
                            .py_2()
                            .gap_2()
                            .on_click(cx.listener(|this, _, win, cx| this.choose_folder(win, cx)))
                            .child(ink.glyph("folder-open", 15., TEXT))
                            .child(crate::shortcuts::Action::Open.label()),
                    ),
            )
            .child(
                div()
                    .flex_none()
                    .mb_auto()
                    .w(column)
                    .child(self.recent_list(cx)),
            )
            .map(|area| scrollbar::scrolled(ink, area))
    }

    fn card(&self) -> Div {
        let ink = self.ink();
        div()
            .flex_none()
            .w(self.settings().ui_extent(CARD_WIDTH))
            .h(self.settings().ui_extent(108.))
            .p(px(12.))
            .flex()
            .flex_col()
            .justify_between()
            .rounded(px(9.))
            .border_1()
            .border_color(ink.rgb(BORDER))
            .bg(ink.rgb(PANEL))
    }

    fn card_title(&self, icon: &'static str, name: String, detail: &str) -> Div {
        let ink = self.ink();
        row().gap(px(10.)).child(ink.glyph(icon, 20., MINT)).child(
            div()
                .flex_1()
                .min_w_0()
                .child(
                    div()
                        .truncate()
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(name),
                )
                .child(
                    div()
                        .truncate()
                        .text_size(self.settings().ui_px(12.))
                        .text_color(ink.rgb(MUTED))
                        .child(detail.to_owned()),
                ),
        )
    }

    fn location_card(&self, index: usize, host: &HostContext, cx: &Context<Self>) -> Stateful<Div> {
        let ink = self.ink();
        let offline = host.connected() == Some(false);
        let state = match host.connected() {
            Some(true) => tr!("已连接", "Connected"),
            Some(false) if host.connecting => tr!("正在连接…", "Connecting…"),
            Some(false) => tr!("未连接", "Not connected"),
            None if host.kind() == "WSL" => tr!("默认", "Default"),
            None => "",
        };
        let detail = [host.kind(), state]
            .into_iter()
            .filter(|text| !text.is_empty())
            .collect::<Vec<_>>()
            .join(" · ");
        let name = host.name.clone();
        let menu = root::join(&host.name, &host.directory);
        let saved = (host.kind() == "SSH").then(|| host.name.clone());
        let button = Self::measured_button(|bounds| {
            row()
                .id(("start-location", index))
                .h(px(30.).max(self.settings().ui_px(26.)))
                .px(px(11.))
                .gap(px(6.))
                .rounded(px(6.))
                .cursor_pointer()
                .bg(ink.rgb(0x203e38))
                .hover(move |s| s.bg(ink.rgb(0x2c534a)))
                .text_size(self.settings().ui_px(13.))
                .text_color(ink.rgb(MINT))
                .on_click(cx.listener(move |this, _, win, cx| {
                    this.focus().focus(win, cx);
                    this.pick_folder(name.clone(), cx);
                }))
                .when(!offline, |s| {
                    s.on_mouse_down(
                        MouseButton::Right,
                        cx.listener(move |this, _, win, cx| {
                            cx.stop_propagation();
                            let target = LaunchTarget::Workspace(menu.clone());
                            this.open_launcher(target, bounds.get(), win, cx);
                        }),
                    )
                })
                .child(if offline {
                    tr!("连接", "Connect")
                } else {
                    crate::shortcuts::Action::New.label()
                })
        });
        self.card()
            .id(("location", index))
            .group("location")
            .relative()
            .child(self.card_title(host.icon(), host.label().to_owned(), &detail))
            .child(row().child(button))
            .when_some(saved, |s, host| {
                s.child(
                    ink.tool(index, "close", tr!("从列表移除", "Remove from List"))
                        .absolute()
                        .top(px(6.))
                        .right(px(6.))
                        .bg(ink.rgb(PANEL))
                        .opacity(0.)
                        .group_hover("location", |s| s.opacity(1.))
                        .on_click(cx.listener(move |this, e: &gpui::ClickEvent, _, cx| {
                            // The next card moves under the second click of a double click.
                            if e.click_count() <= 1 {
                                this.forget_host(&host, cx);
                            }
                        })),
                )
            })
    }
}
