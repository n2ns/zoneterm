//! Linux implementations.
use gpui::App;
use zoneterm_engine::platform::clipboard;

/// Answer the clipboard reads of terminals. Wayland lets only a focused window read.
pub(crate) fn serve_clipboard(cx: &mut App) {
    let requests = clipboard::requests();
    cx.spawn(async move |cx| {
        while let Ok(request) = requests.recv().await {
            let text = cx.update(|cx| cx.read_from_clipboard().and_then(|item| item.text()));
            if let Some(text) = text {
                let _ = request.send(text);
            }
        }
    })
    .detach();
}
