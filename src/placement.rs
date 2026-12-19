#[cfg(windows)]
use crate::desktop::placement as native;
use crate::settings;
use gpui::{
    App, Bounds, DisplayId, Pixels, PlatformDisplay, Point, Size, Window, WindowBounds, px, size,
};
use serde::{Deserialize, Serialize};

mod slot;
pub(crate) use slot::slot;

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Placement {
    display: String,
    // Store logical pixels relative to the monitor work area so DPI or layout changes
    // cannot leave stale desktop coordinates.
    bounds: Bounds<Pixels>,
    maximized: bool,
}

pub(crate) fn min_size() -> Size<Pixels> {
    size(px(670.), px(360.))
}

// On Windows, GPUI allocates a normal window buffer before maximizing asynchronously.
// Use the minimum size on the target display until maximized, then set the restore bounds.
#[cfg(windows)]
pub(crate) fn initial_bounds(saved: WindowBounds) -> WindowBounds {
    match saved {
        WindowBounds::Maximized(mut rect) => {
            rect.size = rect.size.min(&min_size());
            WindowBounds::Maximized(rect)
        }
        _ => saved,
    }
}

fn work_area(display: &dyn PlatformDisplay) -> Bounds<Pixels> {
    let visible = display.visible_bounds();
    // GetWindowPlacement and SetWindowPlacement already account for top or left taskbars.
    if cfg!(windows) {
        Bounds::new(display.bounds().origin, visible.size)
    } else {
        visible
    }
}

impl Placement {
    fn fit(&self, area: Bounds<Pixels>, same_display: bool) -> WindowBounds {
        let size = self.bounds.size.max(&min_size()).min(&area.size);
        let origin = if same_display {
            let limit = Point::from(area.size - size);
            area.origin + self.bounds.origin.clamp(&Point::default(), &limit)
        } else {
            area.center() - size.center()
        };
        let bounds = Bounds::new(origin, size);
        if self.maximized {
            WindowBounds::Maximized(bounds)
        } else {
            WindowBounds::Windowed(bounds)
        }
    }
}

fn find_display(cx: &App, uuid: &str) -> Option<std::rc::Rc<dyn PlatformDisplay>> {
    cx.displays()
        .into_iter()
        .find(|display| display.uuid().is_ok_and(|id| id.to_string() == uuid))
}

// Window tests read only the preferred display and use a fixed client size and isolated layout.
#[cfg(any(test, feature = "window-test"))]
pub(crate) fn test_display(cx: &App) -> Option<DisplayId> {
    let data = std::fs::read(settings::user_config_dir()?.join("window.json")).ok()?;
    let saved: Placement = serde_json::from_slice(&data).ok()?;
    Some(find_display(cx, &saved.display)?.id())
}

pub(crate) fn restore(cx: &App) -> (WindowBounds, Option<DisplayId>) {
    if let Some(saved) = slot().and_then(|s| settings::read::<Option<Placement>>(&s.window)) {
        let matched = find_display(cx, &saved.display);
        let same_display = matched.is_some();
        if let Some(display) = matched.or_else(|| cx.primary_display()) {
            let bounds = saved.fit(work_area(display.as_ref()), same_display);
            return (bounds, Some(display.id()));
        }
    }
    (
        WindowBounds::centered(None, size(px(1160.), px(740.)), cx),
        None,
    )
}

pub(crate) fn observe(window: &mut Window, cx: &gpui::Context<crate::Workspace>) {
    let mut pending = None;
    let mut last = (window.bounds(), window.window_bounds());
    cx.observe_window_bounds(window, move |_, win, cx| {
        // Focus changes trigger this too. Save once after moving, resizing or maximizing.
        let current = (win.bounds(), win.window_bounds());
        if current == last {
            return;
        }
        last = current;
        pending.replace(cx.spawn_in(win, async |view, cx| {
            cx.background_executor()
                .timer(std::time::Duration::from_millis(200))
                .await;
            let _ = view.update_in(cx, |app, win, cx| save(win, cx, &app.storage));
        }));
    })
    .detach();
}

pub(crate) fn save(window: &Window, cx: &App, storage: &settings::Storage) {
    // The full monitor rectangle is temporary, including when closing via Alt+F4.
    if window.is_fullscreen() {
        return;
    }
    let Some(slot) = slot() else {
        return;
    };
    #[cfg(windows)]
    let Some((monitor, mut bounds, maximized)) = native::normal_bounds(window) else {
        return;
    };
    #[cfg(windows)]
    let Some(display) = cx.find_display(monitor) else {
        return;
    };
    #[cfg(not(windows))]
    let Some(display) = window.display(cx) else {
        return;
    };
    let Ok(id) = display.uuid() else { return };
    #[cfg(not(windows))]
    let (mut bounds, maximized) = {
        let state = window.window_bounds();
        (
            state.get_bounds(),
            matches!(state, WindowBounds::Maximized(_)),
        )
    };
    bounds.origin -= work_area(display.as_ref()).origin;
    let saved = Placement {
        display: id.to_string(),
        bounds,
        maximized,
    };
    storage.submit(move || {
        if let Err(e) = settings::write(&slot.window, &saved) {
            eprintln!(
                "{}",
                tr_fmt!(
                    "无法保存窗口位置 · {e}",
                    "Could not save window position · {e}"
                )
            );
        }
    });
}

#[cfg(windows)]
pub(crate) use native::apply;

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::point;

    fn rect(x: f32, y: f32, w: f32, h: f32) -> Bounds<Pixels> {
        Bounds::new(point(px(x), px(y)), size(px(w), px(h)))
    }

    #[test]
    fn restores_maximized_window_and_normal_size_on_rearranged_display() {
        let saved = Placement {
            display: "second".into(),
            bounds: rect(80., 40., 900., 600.),
            maximized: true,
        };
        let bounds = saved.fit(rect(-1600., -120., 1600., 900.), true);
        assert!(matches!(bounds, WindowBounds::Maximized(_)));
        assert_eq!(bounds.get_bounds(), rect(-1520., -80., 900., 600.));
        #[cfg(windows)]
        {
            let initial = initial_bounds(bounds);
            assert!(matches!(initial, WindowBounds::Maximized(_)));
            assert_eq!(initial.get_bounds(), rect(-1520., -80., 670., 360.));
            let normal = WindowBounds::Windowed(bounds.get_bounds());
            assert_eq!(initial_bounds(normal).get_bounds(), normal.get_bounds());
        }
    }

    #[test]
    fn fits_smaller_work_area_and_centers_when_monitor_is_missing() {
        let saved = Placement {
            display: "second".into(),
            bounds: rect(1000., -20., 960., 720.),
            maximized: false,
        };
        let smaller = rect(1280., 0., 1100., 650.);
        assert_eq!(
            saved.fit(smaller, true).get_bounds(),
            rect(1420., 0., 960., 650.)
        );
        let primary = rect(0., 0., 1920., 1040.);
        assert_eq!(
            saved.fit(primary, false).get_bounds(),
            rect(480., 160., 960., 720.)
        );
    }
}
