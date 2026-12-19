//! Opt-in Microsoft Pinyin test. Send virtual keys only while this test owns focus.
//! Text must travel through Windows IME, GPUI, and the real WSL PTY.
use super::*;
#[path = "ime_stream.rs"]
mod stream;
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use windows_sys::Win32::UI::{
    Input::KeyboardAndMouse::*, WindowsAndMessaging::GetForegroundWindow,
};

fn hwnd(window: &Window) -> windows_sys::Win32::Foundation::HWND {
    let RawWindowHandle::Win32(raw) = HasWindowHandle::window_handle(window).unwrap().as_raw()
    else {
        panic!()
    };
    raw.hwnd.get() as _
}

async fn pause(cx: &mut gpui::AsyncApp, ms: u64) {
    cx.background_executor()
        .timer(Duration::from_millis(ms))
        .await;
}

fn key(vk: u16, up: bool) -> INPUT {
    let mut event = INPUT {
        r#type: INPUT_KEYBOARD,
        ..Default::default()
    };
    event.Anonymous.ki = KEYBDINPUT {
        wVk: vk,
        wScan: unsafe { MapVirtualKeyW(vk.into(), MAPVK_VK_TO_VSC) as u16 },
        dwFlags: if up { KEYEVENTF_KEYUP } else { 0 },
        ..Default::default()
    };
    event
}

async fn press(handle: Handle, cx: &mut gpui::AsyncApp, keys: &[u16]) {
    let events: Vec<_> = keys
        .iter()
        .map(|v| key(*v, false))
        .chain(keys.iter().rev().map(|v| key(*v, true)))
        .collect();
    send(handle, cx, &events).await;
}

async fn send(handle: Handle, cx: &mut gpui::AsyncApp, events: &[INPUT]) {
    inject(handle, cx, events);
    pause(cx, 85).await;
}

fn inject(handle: Handle, cx: &mut gpui::AsyncApp, events: &[INPUT]) {
    handle
        .update(cx, |app, win, _| {
            let target = hwnd(win);
            assert!(app.focus.is_focused(win));
            // SAFETY: Check both foreground and keyboard focus before each key chord.
            // The contiguous buffer includes key-up events and remains live through SendInput.
            unsafe {
                assert_eq!(GetForegroundWindow(), target, "test window lost foreground");
                assert_eq!(GetFocus(), target);
                assert_eq!(GetKeyboardLayout(0) as usize & 0xffff, 0x804);
                for vk in [VK_CONTROL, VK_MENU, VK_SHIFT, VK_LWIN, VK_RWIN] {
                    assert!(GetAsyncKeyState(vk.into()) >= 0, "modifier held");
                }
                let count = events.len() as u32;
                assert_eq!(
                    SendInput(count, events.as_ptr(), size_of::<INPUT>() as i32),
                    count
                );
            }
        })
        .unwrap();
}

async fn spell(handle: Handle, cx: &mut gpui::AsyncApp, pinyin: &str) {
    for ch in pinyin.bytes() {
        press(handle, cx, &[u16::from(ch.to_ascii_uppercase())]).await;
    }
    pause(cx, 150).await;
    handle
        .update(cx, |app, _, _| {
            assert_eq!(
                app.text.marked.replace(['\'', ' '], ""),
                pinyin,
                "unexpected IME composition"
            );
        })
        .unwrap();
}

async fn click(handle: Handle, cx: &mut gpui::AsyncApp, x: f32, y: f32) {
    use windows_sys::Win32::{
        Foundation::POINT, Graphics::Gdi::ClientToScreen, UI::WindowsAndMessaging::*,
    };
    handle
        .update(cx, |_, win, _| {
            let hwnd = hwnd(win);
            // SAFETY: Only click inside the test's own window. Check occlusion first.
            unsafe {
                let mut target = POINT {
                    x: (x * win.scale_factor()) as i32,
                    y: (y * win.scale_factor()) as i32,
                };
                assert_ne!(ClientToScreen(hwnd, &mut target), 0);
                assert_eq!(WindowFromPoint(target), hwnd);
                assert_ne!(SetCursorPos(target.x, target.y), 0);
                let mut cursor = POINT::default();
                assert_ne!(GetCursorPos(&mut cursor), 0);
                assert_eq!(WindowFromPoint(cursor), hwnd);
                let events = [MOUSEEVENTF_LEFTDOWN, MOUSEEVENTF_LEFTUP].map(|flags| {
                    let mut event = INPUT::default();
                    event.Anonymous.mi = MOUSEINPUT {
                        dwFlags: flags,
                        ..Default::default()
                    };
                    event
                });
                assert_eq!(SendInput(2, events.as_ptr(), size_of::<INPUT>() as i32), 2);
            }
        })
        .unwrap();
    pause(cx, 180).await;
}

async fn word(handle: Handle, cx: &mut gpui::AsyncApp, text: &str) {
    spell(handle, cx, text).await;
    press(handle, cx, &[VK_SPACE]).await;
    pause(cx, 200).await;
}

fn chinese(tab: &Tab) -> String {
    screen(tab)
        .chars()
        .filter(|c| ('一'..='鿿').contains(c))
        .collect()
}

pub(super) async fn run(handle: Handle, cx: &mut gpui::AsyncApp) {
    handle
        .update(cx, |app, win, cx| {
            cx.activate(true);
            win.activate_window();
            use windows_sys::Win32::UI::WindowsAndMessaging::*;
            // Keep the opt-in test above other windows until it closes.
            unsafe {
                SetWindowPos(hwnd(win), HWND_TOPMOST, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE);
            }
            app.focus.focus(win, cx);
        })
        .unwrap();
    pause(cx, 600).await;
    click(handle, cx, 450., 350.).await;
    handle.update(cx, |app, _, cx| app.begin_edit(cx)).unwrap();
    pause(cx, 150).await;
    press(handle, cx, &[VK_N]).await;
    pause(cx, 300).await;
    let english = handle
        .update(cx, |app, _, _| app.text.edit.as_deref() == Some("n"))
        .unwrap();
    if english {
        press(handle, cx, &[VK_BACK]).await;
        press(handle, cx, &[VK_SHIFT]).await;
    } else {
        press(handle, cx, &[VK_ESCAPE]).await;
    }
    word(handle, cx, "nihao").await;
    handle
        .update(cx, |app, _, _| {
            assert_eq!(app.text.edit.as_deref(), Some("你好"))
        })
        .unwrap();
    press(handle, cx, &[VK_RETURN]).await;
    handle
        .update(cx, |app, _, _| {
            assert_eq!(app.current().unwrap().name.as_deref(), Some("你好"));
        })
        .unwrap();
    if std::env::var("N2N_TEST_LIVE").as_deref() == Ok("ime-stream") {
        stream::run(handle, cx).await;
    } else {
        shells(handle, cx).await;
        ai_drafts(handle, cx).await;
    }
    if english {
        press(handle, cx, &[VK_SHIFT]).await;
    }
    handle.update(cx, |_, win, _| win.remove_window()).unwrap();
}

async fn shells(handle: Handle, cx: &mut gpui::AsyncApp) {
    word(handle, cx, "zhongguo").await;
    press(handle, cx, &[VK_CONTROL, VK_N]).await;
    until(handle, cx, "second shell", |app| {
        app.tabs.len() == 2 && screen(app.current().unwrap()).contains('$')
    })
    .await;
    word(handle, cx, "xiexie").await;
    press(handle, cx, &[VK_CONTROL, VK_TAB]).await;
    handle
        .update(cx, |app, _, _| {
            assert_eq!(app.tabs.active, Some(1));
            assert_eq!(chinese(&app.tabs[0]), "中国");
            assert_eq!(chinese(&app.tabs[1]), "谢谢");
        })
        .unwrap();
    spell(handle, cx, "ni").await;
    click(handle, cx, 80., 118.).await;
    handle
        .update(cx, |app, _, _| assert_eq!(app.text.marked, "ni"))
        .unwrap();
    click(handle, cx, 80., 152.).await;
    handle
        .update(cx, |app, _, _| assert_eq!(app.tabs.active, Some(2)))
        .unwrap();
    word(handle, cx, "shanghai").await;
    handle
        .update(cx, |app, _, _| {
            assert_eq!(chinese(&app.tabs[0]), "中国");
            assert_eq!(chinese(&app.tabs[1]), "谢谢上海");
        })
        .unwrap();
    spell(handle, cx, "ni").await;
    press(handle, cx, &[VK_CONTROL, VK_TAB]).await;
    handle
        .update(cx, |app, _, _| assert_eq!(app.tabs.active, Some(1)))
        .unwrap();
    word(handle, cx, "tianqi").await;
    spell(handle, cx, "ni").await;
    handle.update(cx, |app, _, cx| app.begin_edit(cx)).unwrap();
    pause(cx, 150).await;
    word(handle, cx, "zhongwen").await;
    click(handle, cx, 1100., 52.).await;
    handle
        .update(cx, |app, _, _| {
            assert_eq!(app.current().unwrap().name.as_deref(), Some("中文"));
            assert_eq!(chinese(&app.tabs[0]), "中国天气");
            assert_eq!(chinese(&app.tabs[1]), "谢谢上海");
        })
        .unwrap();
    handle.update(cx, |app, _, cx| app.begin_edit(cx)).unwrap();
    pause(cx, 150).await;
    spell(handle, cx, "ni").await;
    click(handle, cx, 80., 152.).await;
    word(handle, cx, "nihao").await;
    handle
        .update(cx, |app, _, _| {
            assert_eq!(app.tabs[0].name.as_deref(), Some("中文"));
            assert_eq!(chinese(&app.tabs[1]), "谢谢上海你好");
        })
        .unwrap();
    eprintln!("Shell switches and label edits passed");
    spell(handle, cx, "ni").await;
    // Release Ctrl first while the IME owns the Tab key-down.
    send(
        handle,
        cx,
        &[
            key(VK_CONTROL, false),
            key(VK_TAB, false),
            key(VK_CONTROL, true),
            key(VK_TAB, true),
        ],
    )
    .await;
    handle
        .update(cx, |app, _, _| {
            assert_eq!(app.tabs.active, Some(1), "Ctrl released first")
        })
        .unwrap();
}

async fn ai_drafts(handle: Handle, cx: &mut gpui::AsyncApp) {
    open_four(handle, cx).await;
    const DRAFTS: [(&str, &str); 4] = [
        ("nihao", "你好"),
        ("shanghai", "上海"),
        ("xiexie", "谢谢"),
        ("zhongguo", "中国"),
    ];
    for (i, (pinyin, expected)) in DRAFTS.iter().enumerate() {
        press(handle, cx, &[VK_CONTROL, VK_TAB]).await;
        handle
            .update(cx, |app, _, _| {
                assert_eq!(app.current().unwrap().agent, Some(FOUR_CLIENTS[i].0));
            })
            .unwrap();
        word(handle, cx, pinyin).await;
        until(handle, cx, "Chinese draft", |app| {
            chinese(&app.tabs[i]).contains(expected)
        })
        .await;
        eprintln!("{:?}: {expected}", FOUR_CLIENTS[i].0);
        spell(handle, cx, "ni").await;
    }
    press(handle, cx, &[VK_CONTROL, VK_TAB]).await;
    click(handle, cx, 74., 18.).await;
    handle
        .update(cx, |app, _, _| assert!(app.sidebar.hidden))
        .unwrap();
    for (i, (_, expected)) in DRAFTS.iter().enumerate() {
        handle
            .update(cx, |app, _, _| {
                assert_eq!(app.tabs.active, Some(app.tabs[i].id))
            })
            .unwrap();
        word(handle, cx, "tianqi").await;
        until(handle, cx, "appended draft", |app| {
            chinese(&app.tabs[i]).contains(&format!("{expected}天气"))
        })
        .await;
        press(handle, cx, &[VK_CONTROL, VK_TAB]).await;
    }
    handle
        .update(cx, |app, _, _| {
            for (i, tab) in app.tabs.iter().enumerate() {
                let text = chinese(tab);
                for (j, (_, expected)) in DRAFTS.iter().enumerate() {
                    assert_eq!(text.matches(expected).count(), usize::from(i == j));
                }
                assert_ne!(tab.status, Status::Running);
            }
            eprintln!(
                "All four drafts verified after another switch cycle with the sidebar collapsed"
            );
        })
        .unwrap();
}
