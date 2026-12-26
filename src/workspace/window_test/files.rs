use super::*;
use gpui::{ExternalPaths, FileDropEvent, WindowHandle};

/// The path of a local file in the shell host. Local shells see it unchanged.
#[cfg(not(windows))]
pub(super) fn wsl_path(path: &std::path::Path) -> gpui::SharedString {
    path.to_str().unwrap().to_owned().into()
}

#[cfg(windows)]
pub(super) fn wsl_path(path: &std::path::Path) -> gpui::SharedString {
    let output =
        zoneterm_engine::host::command(&zoneterm_engine::host::Host::Wsl("Ubuntu_26".into()), "/")
            .unwrap()
            .args(["/usr/bin/wslpath", "-au"])
            .arg(path)
            .output()
            .unwrap();
    assert!(output.status.success());
    String::from_utf8(output.stdout)
        .unwrap()
        .trim()
        .to_owned()
        .into()
}

pub(super) async fn wait_for_preview<T>(
    handle: WindowHandle<Workspace>,
    cx: &mut gpui::AsyncApp,
    inspect: impl FnOnce(&crate::workspace::preview_content::Content) -> T,
) -> T {
    live::until(handle, cx, "WSL file preview", |app| {
        app.overlays
            .preview
            .as_ref()
            .is_some_and(|p| p.content.is_some())
    })
    .await;
    handle
        .update(cx, |app, _, cx| {
            let content = app
                .overlays
                .preview
                .as_ref()
                .unwrap()
                .content
                .as_ref()
                .unwrap();
            inspect(content.read(cx))
        })
        .unwrap()
}

// Real GPUI drag dispatch and Shell echo. Enter is sent separately only after
// the preview has loaded and the path has appeared on the command line.
pub(super) async fn drop_image(handle: WindowHandle<Workspace>, cx: &mut gpui::AsyncApp) {
    let path = std::env::temp_dir().join(format!("n2n drop-{} 中文.png", std::process::id()));
    remove_at_exit(&path);
    image::RgbImage::from_pixel(32, 16, image::Rgb([90, 165, 241]))
        .save(&path)
        .unwrap();
    handle
        .update(cx, |app, _, _| {
            app.active_session().unwrap().input(b"test -f ".to_vec());
        })
        .unwrap();
    let window: AnyWindowHandle = handle.into();
    window
        .update(cx, |_, win, cx| {
            let position = point(px(525.), px(212.));
            let paths = ExternalPaths([path.clone()].into_iter().collect());
            for event in [
                FileDropEvent::Entered { position, paths },
                FileDropEvent::Pending { position },
                FileDropEvent::Submit { position },
                FileDropEvent::Ended,
            ] {
                win.draw(cx).clear(cx);
                win.dispatch_event(PlatformInput::FileDrop(event), cx);
            }
        })
        .unwrap();
    for submitted in [false, true] {
        let start = Instant::now();
        loop {
            cx.background_executor()
                .timer(Duration::from_millis(65))
                .await;
            let done = handle
                .update(cx, |app, _, _| {
                    assert!(app.error.is_none(), "{:?}", app.error);
                    let tab = app.current().unwrap();
                    let screen: String = tab
                        .session
                        .grid_lock()
                        .grid()
                        .display_iter()
                        .map(|c| c.c)
                        .collect();
                    if submitted {
                        return screen.contains("@image-readable");
                    }
                    if !tab.view.previews.has_image() || !screen.contains(".png") {
                        if start.elapsed().as_secs() > 6 {
                            panic!(
                                "preview={}, screen={}",
                                tab.view.previews.has_image(),
                                screen.trim_end()
                            );
                        }
                        return false;
                    }
                    tab.session
                        .input(b" && printf '\\100image-readable\\n'\r".to_vec());
                    true
                })
                .unwrap();
            if done {
                break;
            }
            assert!(
                start.elapsed().as_secs() < 10,
                "file drop failed, submitted={submitted}"
            );
        }
    }
    let file = wsl_path(&path);
    handle
        .update(cx, |app, win, cx| {
            app.preview_file(file, win, cx);
        })
        .unwrap();
    let preview = wait_for_preview(handle, cx, |content| {
        let crate::workspace::preview_content::Content::Image(image) = content else {
            panic!("expected a WSL image preview");
        };
        std::sync::Arc::downgrade(image)
    })
    .await;
    window
        .update(cx, |_, win, cx| {
            win.draw(cx).clear(cx);
            let image = win.render_to_image().unwrap();
            assert_eq!(
                image.get_pixel(image.width() * 2 / 3, image.height() / 2).0[..3],
                [90, 165, 241]
            );
        })
        .unwrap();
    Desktop { handle, window }.press("escape", cx);
    live::until(handle, cx, "image preview released", |app| {
        app.overlays.preview.is_none() && preview.upgrade().is_none()
    })
    .await;
}
