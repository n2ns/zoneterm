//! Opt-in, quota-consuming test of real Pinyin drafts during four concurrent turns.
use super::*;
use windows_sys::Win32::UI::Input::Ime::*;

const SYLLABLES: [(&str, &str); 4] = [
    ("nihao", "你好"),
    ("shanghai", "上海"),
    ("xiexie", "谢谢"),
    ("zhongguo", "中国"),
];

fn visible(tab: &Tab) -> String {
    use alacritty_terminal::term::cell::Flags;
    tab.session
        .grid_lock()
        .grid()
        .display_iter()
        .filter(|cell| !cell.flags.contains(Flags::WIDE_CHAR_SPACER))
        .map(|c| c.c)
        .collect()
}

fn progress(tab: &Tab) -> usize {
    screen(tab)
        .split("ROW")
        .skip(1)
        .filter_map(|line| line.get(..3)?.parse::<usize>().ok())
        .max()
        .unwrap_or_default()
}

fn rows(app: &Workspace) -> [usize; 4] {
    std::array::from_fn(|i| progress(&app.tabs[i]))
}

fn sample(handle: Handle, cx: &mut gpui::AsyncApp) {
    handle
        .update(cx, |app, win, _| {
            let h = hwnd(win);
            // SAFETY: Query the current test window on its UI thread, then release the context.
            let mut c = CANDIDATEFORM::default();
            unsafe {
                let ctx = ImmGetContext(h);
                assert!(!ctx.is_null());
                let ok = ImmGetCandidateWindow(ctx, 0, &mut c);
                ImmReleaseContext(h, ctx);
                assert_ne!(ok, 0);
            }
            let caret = app.text.caret;
            let physical = |v: Pixels| (f32::from(v) * win.scale_factor()) as i32;
            let x = physical(caret.left());
            let y = physical(caret.top()) + physical(caret.size.height) / 2;
            let dx = c.ptCurrentPos.x - x;
            let dy = c.ptCurrentPos.y - y;
            assert!(
                dx.abs() <= 1 && dy.abs() <= 1,
                "IME position delta {dx}, {dy}"
            );
            eprintln!(
                "preedit={} delta=({dx},{dy}) rows={:?}",
                app.text.marked,
                rows(app)
            );
            assert!(
                app.tabs.iter().all(|tab| tab.status == Status::Running),
                "four live streams required"
            );
        })
        .unwrap()
}

fn letters(handle: Handle, cx: &mut gpui::AsyncApp, s: &str) {
    let keys: Vec<_> = s
        .bytes()
        .flat_map(|b| {
            let v = b.to_ascii_uppercase() as u16;
            [key(v, false), key(v, true)]
        })
        .collect();
    inject(handle, cx, &keys);
}

fn switch(handle: Handle, cx: &mut gpui::AsyncApp) {
    inject(
        handle,
        cx,
        &[
            key(VK_CONTROL, false),
            key(VK_TAB, false),
            key(VK_TAB, true),
            key(VK_CONTROL, true),
        ],
    );
}

pub(super) async fn run(handle: Handle, cx: &mut gpui::AsyncApp) {
    prepare_turns(handle,cx,|tag|format!("No tools. Print lines 001 to 130 like ROWnnn fn {tag}_nnn(x:i32)->i32{{x+n}}. Substitute digits. No gaps.")).await;
    // Start the shortest stream last so the input burst overlaps all four responses.
    submit_turns(handle, cx, [0]);
    until(handle, cx, "Codex output", |app| progress(&app.tabs[0]) > 0).await;
    submit_turns(handle, cx, [1, 3]);
    until(handle, cx, "Claude and agy output", |app| {
        progress(&app.tabs[1]) > 0 && progress(&app.tabs[3]) > 0
    })
    .await;
    submit_turns(handle, cx, [2]);
    until(handle, cx, "Pi output", |app| progress(&app.tabs[2]) > 0).await;
    let start = handle.update(cx, |app, _, _| rows(app)).unwrap();
    let mut expected = [const { String::new() }; 4];
    for round in 0..2 {
        for (i, draft) in expected.iter_mut().enumerate() {
            switch(handle, cx);
            let (pinyin, han) = SYLLABLES[(i + round) % 4];
            let tag = format!("{}{}", (b'a' + i as u8) as char, round + 1);
            letters(handle, cx, pinyin);
            pause(cx, 130).await;
            sample(handle, cx);
            handle
                .update(cx, |app, _, _| {
                    assert_eq!(app.current().unwrap().agent, Some(FOUR_CLIENTS[i].0));
                    assert_eq!(app.text.marked.replace(['\'', ' '], ""), pinyin);
                })
                .unwrap();
            if i == 0 && round == 0 {
                handle
                    .update(cx, |app, win, cx| app.toggle_sidebar(win, cx))
                    .unwrap();
                pause(cx, 140).await;
                sample(handle, cx);
                handle
                    .update(cx, |app, _, _| assert!(!app.sidebar.hidden))
                    .unwrap();
            }
            inject(handle, cx, &[key(VK_SPACE, false), key(VK_SPACE, true)]);
            pause(cx, 25).await;
            inject(handle, cx, &[key(VK_SHIFT, false), key(VK_SHIFT, true)]);
            pause(cx, 35).await;
            letters(handle, cx, &tag);
            pause(cx, 35).await;
            inject(handle, cx, &[key(VK_SHIFT, false), key(VK_SHIFT, true)]);
            pause(cx, 40).await;
            draft.push_str(han);
            draft.push_str(&tag);
        }
    }
    pause(cx, 350).await;
    let end = handle
        .update(cx, |app, _, _| {
            assert!(app.sidebar.hidden);
            rows(app)
        })
        .unwrap();
    eprintln!("streams {start:?} -> {end:?}");
    let check = |app: &Workspace| {
        for (i, tab) in app.tabs.iter().enumerate() {
            let text = visible(tab);
            assert_eq!(text.matches(&expected[i]).count(), 1);
            for (pinyin, han) in SYLLABLES {
                assert_eq!(
                    text.matches(han).count(),
                    expected[i].matches(han).count(),
                    "{pinyin}"
                );
            }
            for tag in ["a1", "b1", "c1", "d1", "a2", "b2", "c2", "d2"] {
                assert_eq!(
                    text.matches(tag).count(),
                    expected[i].matches(tag).count(),
                    "{tag}"
                );
            }
        }
    };
    handle.update(cx, |app, _, _| check(app)).unwrap();
    assert!(start.into_iter().zip(end).all(|(a, b)| a > 0 && b > a));
    until(handle, cx, "four completions", |app| {
        app.tabs.iter().all(|tab| tab.status == Status::Done)
    })
    .await;
    handle.update(cx, |app, _, _| check(app)).unwrap();
}
