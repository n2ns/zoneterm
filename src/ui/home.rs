//! What the window shows without a terminal: the locations to open one in and recent folders.
use super::*;
use crate::workspace::hosts::HostContext;
use zoneterm_engine::host::Host;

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
        let has_recent = self
            .hosts()
            .locations()
            .any(|host| !host.recent.is_empty() || !host.pinned.is_empty());
        let beside = has_recent && cards.is_some();
        let (cards, recent) = match cards.filter(|_| has_recent) {
            Some((cards, _)) => {
                let rest = width - cards - gap;
                (cards, rest.min(most))
            }
            None => {
                let three = (one * 3. + px(2. * CARD_GAP)).ceil();
                let columns =
                    if !has_recent && self.hosts().locations().count() >= 2 && width >= three {
                        three
                    } else if width >= two {
                        two
                    } else {
                        one
                    };
                (columns, width.min(most))
            }
        };
        // With a definite width, the line below the name is measured as it wraps.
        let whole = if beside {
            cards + gap + recent
        } else if has_recent {
            cards.max(recent)
        } else {
            cards
        };
        let title = row().w(whole).gap(px(18.)).child(app_icon(80.)).child(
            div()
                .flex_1()
                .min_w_0()
                .child(
                    div()
                        .text_size(settings.ui_px(style::text::WELCOME))
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(crate::WINDOW_TITLE),
                )
                .child(
                    div()
                        .text_size(settings.ui_px(style::text::HEADING))
                        .text_color(ink.rgb(MUTED))
                        .child(tr!(
                            "本地终端、SSH 主机和 AI 客户端，都在一个窗口里",
                            "Local shells, SSH hosts and AI clients in one window"
                        )),
                ),
        );
        let locations = div()
            .flex_none()
            .w(cards)
            .flex()
            .flex_wrap()
            .gap(px(CARD_GAP))
            .children(
                self.hosts()
                    .locations()
                    .enumerate()
                    .map(|(i, host)| self.location_card(i, host, cx)),
            )
            .child(
                self.card()
                    .id("start-connect")
                    .justify_center()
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
            .when(has_recent, |s| {
                s.child(div().flex_none().w(recent).child(self.recent_list(cx)))
            });
        #[cfg(any(test, feature = "window-test"))]
        let columns = columns.on_children_prepainted(|children, _, _| {
            CONTENT.set([
                CONTENT.get()[0],
                children[0],
                children.get(1).copied().unwrap_or_default(),
            ]);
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
                    .gap(px(28.))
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
                    .bg(ink.rgb(ACCENT_TINT))
                    .rounded(px(style::corner::LOGO))
                    .child(ink.glyph("terminal", 31., MINT)),
            )
            .child(
                div()
                    .flex_none()
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_size(self.settings().ui_px(style::text::BRAND))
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
                            .rounded(px(style::corner::FIELD))
                            .bg(ink.rgb(HOVER))
                            .hover(move |s| s.bg(ink.rgb(CARD_HOVER)))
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
            .rounded(px(style::corner::CARD))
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
                        .text_size(self.settings().ui_px(style::text::SMALL))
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
            None if matches!(host.id, Host::Wsl(_)) => tr!("默认", "Default"),
            None => "",
        };
        let detail = [host.kind(), state]
            .into_iter()
            .filter(|text| !text.is_empty())
            .collect::<Vec<_>>()
            .join(" · ");
        let name = host.id.clone();
        let menu = root::join(&host.id, self.directory_on(host));
        let saved = host.id.is_ssh().then(|| host.id.clone());
        let action = |id, primary| {
            row()
                .id((id, index))
                .h(px(30.).max(self.settings().ui_px(26.)))
                .px(px(6.))
                .whitespace_nowrap()
                .rounded(px(style::corner::CONTROL))
                .cursor_pointer()
                .text_size(self.settings().ui_px(style::text::SMALL))
                .when(primary, |s| {
                    s.bg(ink.rgb(ACTION_BG))
                        .text_color(ink.rgb(MINT))
                        .hover(move |s| s.bg(ink.rgb(ACTION_HOVER)))
                })
                .when(!primary, |s| {
                    s.bg(ink.rgb(HOVER))
                        .text_color(ink.rgb(TEXT))
                        .hover(move |s| s.bg(ink.rgb(CARD_HOVER)))
                })
        };
        let buttons = row()
            .gap(px(6.))
            .when(!offline, |s| {
                s.child(Self::launch_button(
                    action("start-location", true).child(crate::shortcuts::Action::New.label()),
                    LaunchTarget::Workspace(menu),
                    cx,
                ))
            })
            .child(
                action("start-folder", offline)
                    .on_click(cx.listener(move |this, _, win, cx| {
                        this.focus().focus(win, cx);
                        this.pick_folder(name.clone(), cx);
                    }))
                    .child(if offline {
                        tr!("连接", "Connect")
                    } else {
                        tr!("打开目录", "Open Folder")
                    }),
            );
        self.card()
            .id(("location", index))
            .group("location")
            .relative()
            .child(self.card_title(host.icon(), host.label().to_owned(), &detail))
            .child(buttons)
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
