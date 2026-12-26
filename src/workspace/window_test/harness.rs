//! Shared input dispatch and checks for one native GPUI window.
use super::*;
type Point = gpui::Point<Pixels>;

// GPUI rounds both edges to physical pixels before reporting logical bounds.
fn aligned(actual: Pixels, expected: Pixels, scale: f32) -> bool {
    f32::from((actual - expected).abs()) * scale <= 1.001
}

#[test]
fn rail_spacing_accepts_pixel_rounding_but_not_a_missing_gap() {
    for scale in [1.25_f32, 1.5, 2.] {
        let snap = |y: f32| px((y * scale).round() / scale);
        assert!(aligned(snap(96.) - snap(86.), px(10.), scale));
        assert!(!aligned(px(0.), px(10.), scale));
        assert!(!aligned(px(10. + 2. / scale), px(10.), scale));
    }
}

#[derive(Clone, Copy)]
enum Tool {
    Workspace,
    Explorer,
    Activity,
    Layout = 4, // The flexible spacer follows Activity.
    Settings,
}

impl Desktop {
    pub(super) fn sidebar_row(self, index: usize, cx: &mut gpui::AsyncApp) -> gpui::Bounds<Pixels> {
        self.window
            .update(cx, |_, win, cx| win.draw(cx).clear(cx))
            .unwrap();
        self.handle
            .update(cx, |app, _, _| {
                let mut bounds = app.scroll.bounds_for_item(index).unwrap();
                bounds.origin += app.scroll.offset();
                bounds
            })
            .unwrap()
    }

    pub(super) fn assert_logos(self, codex: bool, claude: bool, cx: &mut gpui::AsyncApp) {
        let handle = self.handle;
        let window = self.window;

        let sidebar_width = handle
            .update(cx, |app, win, _| app.pane_area(win).left)
            .unwrap();
        let icon_x = if sidebar_width < 224. { 61. } else { 84. };
        let panes = handle
            .update(cx, |app, _, _| {
                app.tabs
                    .iter()
                    .filter(|tab| app.panes().contains(&tab.id))
                    .map(|tab| (tab.view.bounds, app.active() == Some(tab.id)))
                    .collect::<Vec<_>>()
            })
            .unwrap();
        window
            .update(cx, |_, win, cx| {
                win.draw(cx).clear(cx);
                let image = win.render_to_image().unwrap();
                let scale = image.width() as f32 / f32::from(win.viewport_size().width);
                // After a resize or split, only the active
                // column should have a highlight at both edges.
                for (bounds, active) in panes {
                    for edge in [bounds.left() + px(12.), bounds.right() - px(12.)] {
                        let x = (f32::from(edge) * scale) as u32;
                        let y = (crate::workspace::geometry::TITLE + ui::TAB_TOP) * scale;
                        let highlighted = appearance::focus_edge(&image, x, y);
                        assert_eq!(highlighted, active, "x={x}, y={y}");
                    }
                }
                for (color, visible) in [([0xff, 0xff, 0xff], codex), ([0xd9, 0x77, 0x57], claude)]
                {
                    let mut tab = false;
                    let mut sidebar = false;
                    for (x, y, _) in image
                        .enumerate_pixels()
                        .filter(|(_, _, p)| p.0[..3] == color)
                    {
                        let (x, y) = (x as f32 / scale, y as f32 / scale);
                        tab |= (crate::workspace::geometry::TITLE
                            ..crate::workspace::geometry::TITLE + crate::workspace::geometry::HEAD)
                            .contains(&y)
                            && x > 210.;
                        sidebar |=
                            (icon_x..icon_x + 18.).contains(&x) && (102. ..168.).contains(&y);
                    }
                    assert_eq!((tab, sidebar), (visible, visible), "logo {color:?}");
                }
            })
            .unwrap();
    }

    pub(super) fn press(self, key: &'static str, cx: &mut gpui::AsyncApp) {
        let window = self.window;

        window
            .update(cx, |_, win, cx| {
                win.draw(cx).clear(cx);
                assert!(
                    win.dispatch_keystroke(Keystroke::parse(key).unwrap(), cx),
                    "{key}"
                );
            })
            .unwrap();
    }

    pub(super) fn footer_count(self, cx: &mut gpui::AsyncApp) -> Vec<u8> {
        let window = self.window;

        window
            .update(cx, |_, win, cx| {
                win.draw(cx).clear(cx);
                let image = win.render_to_image().unwrap();
                let scale = image.width() as f32 / f32::from(win.viewport_size().width);
                let w = (100. * scale) as u32;
                let h = (20. * scale) as u32;
                image::imageops::crop_imm(
                    &image,
                    image.width() - w - (32. * scale) as u32,
                    image.height() - h,
                    w,
                    h,
                )
                .to_image()
                .into_raw()
            })
            .unwrap()
    }

    pub(super) fn pointer(
        self,
        button: MouseButton,
        start: Point,
        end: Point,
        check: bool,
        cancel: bool,
        cx: &mut gpui::AsyncApp,
    ) -> Option<(f32, f32)> {
        let window = self.window;

        let mut edges = None;
        window
            .update(cx, |_, win, cx| {
                if cancel {
                    win.dispatch_event(
                        PlatformInput::MouseMove(MouseMoveEvent {
                            position: start,
                            ..Default::default()
                        }),
                        cx,
                    );
                }
                win.draw(cx).clear(cx);
                let before = cancel.then(|| win.render_to_image().unwrap());
                win.dispatch_event(
                    PlatformInput::MouseDown(MouseDownEvent {
                        button,
                        position: start,
                        click_count: 1,
                        ..Default::default()
                    }),
                    cx,
                );
                if start != end {
                    for position in [start + point(px(4.), px(0.)), end] {
                        win.dispatch_event(
                            PlatformInput::MouseMove(MouseMoveEvent {
                                position,
                                pressed_button: Some(button),
                                ..Default::default()
                            }),
                            cx,
                        );
                        win.draw(cx).clear(cx);
                    }
                }
                if check {
                    assert!(cx.has_active_drag());
                    win.draw(cx).clear(cx);
                    let image = win.render_to_image().unwrap();
                    let scale = image.width() as f32 / f32::from(win.viewport_size().width);
                    if let Some(before) = before {
                        // Previewing a split to the right of a
                        // single pane must leave the original tab's
                        // new, split, close and more buttons intact.
                        let left = image.width() - (116. * scale) as u32;
                        let middle = crate::workspace::geometry::TITLE
                            + crate::workspace::geometry::HEAD / 2.;
                        for y in ((middle - 9.) * scale) as u32..((middle + 9.) * scale) as u32 {
                            for x in left..image.width() {
                                assert_eq!(
                                    image.get_pixel(x, y),
                                    before.get_pixel(x, y),
                                    "tab actions at ({x}, {y})"
                                );
                            }
                        }
                    }
                    edges = appearance::split_preview_edges(&image, scale);
                }
                if cancel {
                    assert!(win.dispatch_keystroke(Keystroke::parse("escape").unwrap(), cx));
                    win.draw(cx).clear(cx);
                    assert!(!cx.has_active_drag());
                }
                win.dispatch_event(
                    PlatformInput::MouseUp(MouseUpEvent {
                        button,
                        position: end,
                        click_count: 1,
                        ..Default::default()
                    }),
                    cx,
                );
                win.draw(cx).clear(cx);
            })
            .unwrap();
        edges
    }

    pub(super) fn mouse_gesture(
        self,
        button: MouseButton,
        start: Point,
        end: Point,
        cx: &mut gpui::AsyncApp,
    ) {
        self.pointer(button, start, end, false, false, cx);
    }

    pub(super) fn drag(
        self,
        start: Point,
        end: Point,
        expected: Option<usize>,
        cx: &mut gpui::AsyncApp,
    ) {
        let handle = self.handle;

        let edges = self.pointer(MouseButton::Left, start, end, true, false, cx);
        handle
            .update(cx, |app, win, cx| {
                assert!(!cx.has_active_drag() && app.pointer.drag.is_none());
                let Some(id) = expected else {
                    assert_eq!(edges, None);
                    return;
                };
                let (left, right) = edges.expect("missing drop preview");
                assert_eq!(app.active(), Some(id));
                // Compare the preview with the tab highlight after the
                // drop so content padding cannot skew the bounds.
                let image = win.render_to_image().unwrap();
                let scale = image.width() as f32 / f32::from(win.viewport_size().width);
                let y = (crate::workspace::geometry::TITLE + ui::TAB_TOP) * scale;
                let mut line = (0..image.width()).filter(|&x| appearance::focus_edge(&image, x, y));
                let x1 = line.next().unwrap() as f32 / scale;
                let x2 = (line.next_back().unwrap() + 1) as f32 / scale;
                assert!(
                    (left - x1).abs() <= 1. && (right - x2).abs() <= 1.,
                    "preview {left}..{right}, actual {x1}..{x2}"
                );
            })
            .unwrap();
    }

    pub(super) fn gesture(self, start: Point, end: Point, cx: &mut gpui::AsyncApp) {
        self.mouse_gesture(MouseButton::Left, start, end, cx);
    }

    pub(super) fn click(self, x: f32, y: f32, cx: &mut gpui::AsyncApp) {
        let p = point(px(x), px(y));
        self.gesture(p, p, cx);
    }

    pub(super) fn viewport(self, cx: &mut gpui::AsyncApp) -> (f32, f32) {
        let handle = self.handle;

        let size = handle.update(cx, |_, win, _| win.viewport_size()).unwrap();
        (f32::from(size.width), f32::from(size.height))
    }

    /// How far the title bar tools move right where ZoneTerm draws no caption buttons: on macOS, and
    /// on Linux with the title bar of the window manager. This window asks for one, but Weston and
    /// GNOME Shell have none for Wayland windows.
    pub(super) fn caption(self, cx: &mut gpui::AsyncApp) -> f32 {
        let handle = self.handle;
        let own = handle.update(cx, |_, win, _| ui::window_controls::shown(win));
        if own.unwrap() { 0. } else { 159. }
    }

    fn click_tool(self, tool: Tool, cx: &mut gpui::AsyncApp) -> gpui::Bounds<Pixels> {
        let rail = self
            .handle
            .update(cx, |app, _, _| app.sidebar.rail_bounds.clone())
            .unwrap();
        rail.set(None);
        let scale = self
            .window
            .update(cx, |_, win, cx| {
                win.draw(cx).clear(cx);
                win.scale_factor()
            })
            .unwrap();
        let buttons = rail.take().expect("activity rail is visible");
        let check = |actual, expected| {
            assert!(
                aligned(actual, expected, scale),
                "rail geometry: {actual:?}, expected {expected:?} at scale {scale}"
            )
        };
        let [workspace, explorer, activity, _, layout, settings] = buttons;
        for button in [explorer, activity, layout, settings] {
            check(button.size.height, workspace.size.height);
            check(button.size.width, workspace.size.width);
            check(button.left(), workspace.left());
        }
        for (a, b) in [
            (workspace, explorer),
            (explorer, activity),
            (layout, settings),
        ] {
            check(b.top() - a.bottom(), px(10.));
        }
        let (top, height) = self
            .handle
            .update(cx, |app, win, _| {
                (
                    if app.fullscreen() && app.overlays.preferences.is_none() {
                        0.
                    } else {
                        crate::workspace::geometry::TITLE
                    },
                    win.viewport_size().height,
                )
            })
            .unwrap();
        check(workspace.top() - px(top), px(12.));
        check(
            height - px(crate::workspace::geometry::FOOT) - settings.bottom(),
            px(12.),
        );
        check(height - layout.top(), px(ui::sidebar::LAYOUT_FROM_BOTTOM));
        let bounds = buttons[tool as usize];
        self.gesture(bounds.center(), bounds.center(), cx);
        bounds
    }

    pub(super) fn open_workspace_panel(self, cx: &mut gpui::AsyncApp) {
        self.click_tool(Tool::Workspace, cx);
    }

    pub(super) fn open_explorer(self, cx: &mut gpui::AsyncApp) {
        self.click_tool(Tool::Explorer, cx);
    }

    pub(super) fn open_activity(self, cx: &mut gpui::AsyncApp) {
        self.click_tool(Tool::Activity, cx);
    }

    pub(super) fn open_settings(self, cx: &mut gpui::AsyncApp) {
        self.click_tool(Tool::Settings, cx);
    }

    pub(super) fn open_layout(self, cx: &mut gpui::AsyncApp) -> f32 {
        let handle = self.handle;

        let y = f32::from(self.click_tool(Tool::Layout, cx).top());
        handle
            .update(cx, |app, _, _| {
                assert!(app.overlays.menu == Some(crate::workspace::Menu::Layout))
            })
            .unwrap();
        y
    }

    pub(super) fn click_count(self, cx: &mut gpui::AsyncApp) {
        let (right, bottom) = self.viewport(cx);
        self.click(right - 82., bottom - 11., cx);
    }

    pub(super) fn open_terminals(self, cx: &mut gpui::AsyncApp) {
        let handle = self.handle;

        self.click_count(cx);
        handle
            .update(cx, |app, _, _| {
                assert!(app.overlays.menu == Some(crate::workspace::Menu::Terminals))
            })
            .unwrap();
    }

    pub(super) fn open_root_launcher(self, cx: &mut gpui::AsyncApp) {
        let handle = self.handle;

        self.click(230., 86., cx);
        handle
            .update(cx, |app, _, _| {
                assert_eq!(
                    app.overlays.launcher.as_ref().unwrap().0,
                    crate::workspace::LaunchTarget::Workspace(
                        app.project_root().unwrap().to_owned()
                    )
                );
            })
            .unwrap();
    }

    pub(super) fn cycle_sidebar(self, key: Option<&'static str>, cx: &mut gpui::AsyncApp) {
        let handle = self.handle;

        for hidden in [true, false] {
            if let Some(key) = key {
                self.press(key, cx);
            } else {
                self.open_workspace_panel(cx);
            }
            handle
                .update(cx, |app, win, _| {
                    assert_eq!(app.sidebar.hidden, hidden);
                    assert_eq!(app.settings.sidebar_hidden, hidden);
                    assert_eq!(app.active(), Some(2));
                    assert!(app.focus.is_focused(win));
                })
                .unwrap();
        }
    }

    pub(super) fn workspace_arrow(self, forward: bool, id: Option<usize>, cx: &mut gpui::AsyncApp) {
        let handle = self.handle;

        // In a narrow window, the menus push the search box right. macOS has none there.
        let search_left = if self.viewport(cx).0 > 1100. {
            382.
        } else if cfg!(target_os = "macos") {
            242.
        } else {
            352.
        };
        let x = search_left - if forward { 20. } else { 52. };
        let arrow = point(px(x), px(18.));
        self.gesture(arrow, arrow, cx);
        handle
            .update(cx, |app, win, _| {
                assert_eq!(app.active(), id);
                assert!(app.focus.is_focused(win));
            })
            .unwrap();
    }

    pub(super) fn send_title(self, index: usize, title: &str, cx: &mut gpui::AsyncApp) {
        let handle = self.handle;

        handle
            .update(cx, |app, _, _| {
                let mut parser: alacritty_terminal::vte::ansi::Processor = Default::default();
                parser.advance(
                    &mut *app.tabs[index].session.grid_lock(),
                    format!("\x1b]2;{title}\x07").as_bytes(),
                );
            })
            .unwrap();
    }

    pub(super) async fn foreground(
        self,
        index: usize,
        agent: Option<Agent>,
        cx: &mut gpui::AsyncApp,
    ) {
        let handle = self.handle;

        let input = match agent {
            Some(agent) => format!(
                " /bin/bash -c 'exec -a {} /bin/sleep 300'\r",
                agent.command()
            )
            .into_bytes(),
            None => vec![3],
        };
        handle
            .update(cx, |app, _, _| app.tabs[index].session.input(input))
            .unwrap();
        let start = Instant::now();
        while handle
            .update(cx, |app, _, _| app.tabs[index].agent != agent)
            .unwrap()
        {
            assert!(
                start.elapsed() < Duration::from_secs(5),
                "foreground {agent:?}"
            );
            cx.background_executor()
                .timer(Duration::from_millis(50))
                .await;
        }
        self.send_title(index, "", cx);
    }

    pub(super) fn choose_layout(self, row: usize, cx: &mut gpui::AsyncApp) {
        let top = self.open_layout(cx) - 4. - 157.;
        self.click(120., top + 22. + row as f32 * 34., cx);
    }

    /// Choose a File menu item. macOS has the menu in the menu bar, where the item runs the
    /// same shortcut.
    pub(super) fn file_action(self, y: f32, shortcut: &'static str, cx: &mut gpui::AsyncApp) {
        let handle = self.handle;
        if cfg!(target_os = "macos") {
            self.press(shortcut, cx);
            return;
        }
        let file = point(px(76.), px(18.));
        self.gesture(file, file, cx);
        handle
            .update(cx, |app, _, _| assert!(app.overlays.menu.is_some()))
            .unwrap();
        let item = point(px(216.), px(y));
        self.gesture(item, item, cx);
    }
}
