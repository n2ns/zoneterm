use super::*;

// A monospaced font installed with the system.
#[cfg(windows)]
const MONO: &str = "Consolas";
#[cfg(windows)]
const MONO_KEYS: [&str; 5] = ["c", "o", "n", "s", "o"];
#[cfg(target_os = "macos")]
const MONO: &str = "Menlo";
#[cfg(target_os = "macos")]
const MONO_KEYS: [&str; 5] = ["m", "e", "n", "l", "o"];
#[cfg(target_os = "linux")]
const MONO: &str = "DejaVu Sans Mono";
#[cfg(target_os = "linux")]
const MONO_KEYS: [&str; 5] = ["s", " ", "m", "o", "n"];
// A proportional font installed with the system.
#[cfg(not(target_os = "linux"))]
const SANS: &str = "Arial";
#[cfg(not(target_os = "linux"))]
const SANS_KEYS: [&str; 5] = ["a", "r", "i", "a", "l"];
#[cfg(target_os = "linux")]
const SANS: &str = "DejaVu Sans";
#[cfg(target_os = "linux")]
const SANS_KEYS: [&str; 5] = ["d", "e", "j", "a", "v"];

pub(super) async fn exercise(t: Desktop, cx: &mut gpui::AsyncApp) {
    let handle = t.handle;
    let window = t.window;
    // Reset must restore the faces resolved at startup, including platform fallbacks.
    let initial_faces = handle
        .update(cx, |app, _, _| {
            FontTarget::ALL.map(|target| target.family(&app.settings).clone())
        })
        .unwrap();
    // The activity bar is the only space reserved outside Settings.
    let settings_width = 1160. + 48.;
    fit_viewport(window, settings_width, 740., cx).await;
    let click_window = |x, y, cx: &mut gpui::AsyncApp| t.click(x, y, cx);
    let click = |x: f32, y, cx: &mut gpui::AsyncApp| {
        click_window(48. + x, y, cx);
    };
    // The macOS menu bar can start these while another field has the text input.
    handle
        .update(cx, |app, win, cx| {
            app.open_find(win, cx);
            app.begin_edit(cx);
            app.commit("name", cx);
            assert_eq!(app.renaming(), Some("name"));
            app.text.edit = None;
            app.open_search(win, cx);
            app.open_settings(win, cx);
            assert!(app.overlays.search.is_none(), "search stayed over Settings");
        })
        .unwrap();
    t.press("escape", cx);
    handle
        .update(cx, |app, _, _| assert!(app.overlays.preferences.is_none()))
        .unwrap();
    // Settings covers the terminals, so the menu bar must not act on them.
    #[cfg(target_os = "macos")]
    let menu_command = |name: &str, cx: &mut gpui::AsyncApp| {
        window
            .update(cx, |_, win, cx| {
                win.draw(cx).clear(cx);
                let actions = win.available_actions(cx);
                actions.iter().any(|action| action.name() == name)
            })
            .unwrap()
    };
    #[cfg(target_os = "macos")]
    assert!(menu_command("n2n::Rename", cx));
    t.open_settings(cx);
    #[cfg(target_os = "macos")]
    for name in ["n2n::Rename", "n2n::Close", "n2n::New", "n2n::About"] {
        assert!(!menu_command(name, cx), "{name} in Settings");
    }
    #[cfg(target_os = "macos")]
    for name in ["n2n::Paste", "n2n::Fullscreen"] {
        assert!(menu_command(name, cx), "{name} in Settings");
    }
    let assert_settings_page = |light: bool, cx: &mut gpui::AsyncApp| {
        window
            .update(cx, |_, win, cx| {
                win.draw(cx).clear(cx);
                let image = win.render_to_image().unwrap();
                let scale = image.width() as f32 / f32::from(win.viewport_size().width);
                let margin = (12. * scale) as u32;
                let categories = (48. * scale) as u32 + margin;
                let bg = if light {
                    [0xf6, 0xf7, 0xfa]
                } else {
                    [0x17, 0x18, 0x1c]
                };
                for x in [categories, image.width() - margin] {
                    for y in [
                        (48. * scale) as u32,
                        image.height() - (crate::workspace::geometry::FOOT * scale) as u32 - margin,
                    ] {
                        assert_eq!(
                            image.get_pixel(x, y).0[..3],
                            if x == categories {
                                if light {
                                    [0xef, 0xf1, 0xf5]
                                } else {
                                    [0x15, 0x16, 0x1a]
                                }
                            } else {
                                bg
                            },
                            "settings edge {x},{y}"
                        );
                    }
                }
            })
            .unwrap();
    };
    assert_settings_page(false, cx);
    // Switch a running workspace without renaming user-defined tabs.
    use crate::i18n::{self, Language, LanguagePreference};
    handle
        .update(cx, |app, _, _| {
            assert_eq!(app.settings.language, LanguagePreference::System);
            assert_eq!(i18n::language(), i18n::system_language());
        })
        .unwrap();
    for (x, language, resolved) in [
        (1060., LanguagePreference::En, Language::En),
        (793., LanguagePreference::System, i18n::system_language()),
        (927., LanguagePreference::Zh, Language::Zh),
    ] {
        click(x, 158., cx);
        if language == LanguagePreference::En {
            // The category list must remain usable at the smallest supported size.
            fit_viewport(window, 670., 360., cx).await;
            click_window(72., 286., cx);
            click_window(300., 261., cx);
            handle
                .update(cx, |app, _, _| {
                    assert!(app.overlays.preferences.as_ref().unwrap().recording())
                })
                .unwrap();
            click_window(72., 110., cx);
            handle
                .update(cx, |app, _, _| {
                    let page = app.overlays.preferences.as_ref().unwrap();
                    assert!(!page.recording() && !page.searching());
                })
                .unwrap();
            fit_viewport(window, settings_width, 740., cx).await;
        }
        let default_name = if resolved == Language::Zh {
            "终端 1"
        } else {
            "Terminal 1"
        };
        assert_eq!(i18n::language(), resolved);
        handle
            .update(cx, |app, _, _| {
                assert_eq!(app.settings.language, language);
                assert_eq!(app.tabs[0].label(), default_name);
                assert_eq!(app.current().unwrap().label(), "第二个会话");
                assert_eq!(app.active(), Some(2));
            })
            .unwrap();
        t.press("escape", cx);
        t.open_settings(cx);
    }
    // Keep processing PTY data without repainting
    // Settings for output from covered terminals.
    handle
        .update(cx, |app, win, cx| {
            let tab = app.current().unwrap();
            let index = app.tabs.index_of(tab.id).unwrap();
            let mut parser: alacritty_terminal::vte::ansi::Processor = Default::default();
            parser.advance(&mut *tab.session.grid_lock(), b"\x1b7\x1b[4;1H#\x1b8\x07");
            assert!(app.refresh_tab(index, win, cx));
            assert!(!app.frame.dirty);
        })
        .unwrap();
    t.press("escape", cx);
    window
        .update(cx, |_, win, cx| win.draw(cx).clear(cx))
        .unwrap();
    handle
        .update(cx, |app, _, _| {
            assert_eq!(
                app.current().unwrap().view.frame.painted_char(3, 0),
                Some('#')
            );
        })
        .unwrap();
    t.open_settings(cx);
    // Each permission switch affects only its own CLI. Restore the defaults.
    let general = |cx: &mut gpui::AsyncApp| click(86., 134., cx);
    let fonts = |cx: &mut gpui::AsyncApp| click(86., 178., cx);
    let appearance = |cx: &mut gpui::AsyncApp| click(86., 222., cx);
    let ai = |cx: &mut gpui::AsyncApp| click(86., 266., cx);
    let open_shortcuts = |cx: &mut gpui::AsyncApp| click(86., 310., cx);
    ai(cx);
    let permission_y = |index: usize| 352. + 58. * index as f32;
    let permissions_end = permission_y(Agent::ALL.len());
    fit_viewport(window, settings_width, permissions_end + 156., cx).await;
    live::until(handle, cx, "settings CLI detection", |app| {
        !app.hosts.current().clients.checking && app.hosts.current().clients.probed()
    })
    .await;
    // Hide one discovery result. The test build never downloads software.
    handle
        .update(cx, |app, _, cx| {
            app.hosts
                .current_mut()
                .agents
                .retain(|a| *a != Agent::Codex);
            assert_eq!(app.cli_state(Agent::Codex), CliState::Missing);
            cx.notify();
        })
        .unwrap();
    click(1110., permission_y(0), cx);
    click(1044., permission_y(0), cx);
    handle
        .update(cx, |app, _, _| {
            assert!(app.settings.auto_allow(Agent::Codex));
            assert_eq!(app.cli_state(Agent::Codex), CliState::Installing);
        })
        .unwrap();
    live::until(handle, cx, "post-install CLI detection", |app| {
        matches!(
            app.cli_state(Agent::Codex),
            CliState::Installed | CliState::Failed
        )
    })
    .await;
    for enabled in [false, true] {
        click(1110., permissions_end + 103., cx);
        handle
            .update(cx, |app, _, _| assert_eq!(app.settings.restore_ai, enabled))
            .unwrap();
    }
    for enabled in [true, false] {
        click(1110., permissions_end + 15., cx);
        handle
            .update(cx, |app, _, _| {
                assert_eq!(app.settings.system_notifications, enabled)
            })
            .unwrap();
    }
    for (index, agent) in Agent::ALL.into_iter().enumerate() {
        if handle
            .update(cx, |app, _, _| app.cli_state(agent) != CliState::Installed)
            .unwrap()
        {
            continue;
        }
        // The switch has no effect without a wrapper in the login shell, so it stays as it is.
        let wrapped = handle
            .update(cx, |app, _, _| {
                std::mem::take(&mut app.hosts.current_mut().clients.wrapped)
            })
            .unwrap();
        click(1110., permission_y(index), cx);
        handle
            .update(cx, |app, _, _| {
                assert!(!app.can_auto_approve(agent) && app.settings.auto_allow(agent));
                app.hosts.current_mut().clients.wrapped = Agent::ALL.to_vec();
            })
            .unwrap();
        for enabled in [false, true] {
            click(1110., permission_y(index), cx);
            handle
                .update(cx, |app, _, _| {
                    for item in Agent::ALL {
                        assert_eq!(app.settings.auto_allow(item), item != agent || enabled);
                    }
                })
                .unwrap();
        }
        handle
            .update(cx, |app, _, _| {
                app.hosts.current_mut().clients.wrapped = wrapped
            })
            .unwrap();
    }
    fit_viewport(window, settings_width, 740., cx).await;
    // Recording must suppress existing commands and
    // preserve the original binding on conflict.
    use crate::shortcuts::Action;
    let next_key = |cx: &mut gpui::AsyncApp| click(754., 440., cx);
    let filter_keys = |query: &str, cx: &mut gpui::AsyncApp| {
        click(500., 139., cx);
        handle
            .update(cx, |app, _, cx| app.commit(query, cx))
            .unwrap();
    };
    open_shortcuts(cx);
    next_key(cx);
    t.press(shortcut!("n"), cx);
    handle
        .update(cx, |app, _, _| {
            assert!(app.overlays.preferences.as_ref().unwrap().recording());
            assert!(app.overlays.launcher.is_none());
            assert_eq!(app.tabs.len(), 2);
            assert_eq!(app.settings.shortcuts.key(Action::Next), "Ctrl+Tab");
        })
        .unwrap();
    t.press("escape", cx);
    next_key(cx);
    t.press("f6", cx);
    click(1011., 440., cx);
    handle
        .update(cx, |app, _, _| {
            assert_eq!(app.settings.shortcuts.key(Action::Next), "")
        })
        .unwrap();
    click(1088., 440., cx);
    handle
        .update(cx, |app, _, _| {
            assert_eq!(app.settings.shortcuts.key(Action::Next), "Ctrl+Tab")
        })
        .unwrap();
    // Search by a shortcut containing spaces and
    // by action name. Edit only the matching row.
    filter_keys("ctrl + tab", cx);
    click(754., 264., cx);
    t.press("f6", cx);
    handle
        .update(cx, |app, _, _| {
            assert_eq!(app.settings.shortcuts.key(Action::Next), "F6")
        })
        .unwrap();
    click(951., 139., cx);
    filter_keys("侧边栏", cx);
    click(754., 264., cx);
    t.press("f7", cx);
    handle
        .update(cx, |app, _, _| {
            assert_eq!(app.settings.shortcuts.key(Action::ToggleSidebar), "F7");
            assert_eq!(app.settings.shortcuts.key(Action::Next), "F6");
            assert!(!app.overlays.preferences.as_ref().unwrap().recording());
        })
        .unwrap();
    click(951., 139., cx);
    t.press("escape", cx);
    t.cycle_sidebar(Some("f7"), cx);
    for id in [1, 2] {
        t.press("f6", cx);
        handle
            .update(cx, |app, win, _| {
                assert_eq!(app.active(), Some(id));
                assert!(app.focus.is_focused(win));
            })
            .unwrap();
    }
    t.open_settings(cx);
    open_shortcuts(cx);
    // Canceling keeps both edits. Confirming a reset
    // must also reset rows hidden by the filter.
    filter_keys("F7", cx);
    click(1066., 139., cx);
    t.press("escape", cx);
    handle
        .update(cx, |app, _, _| {
            assert_eq!(app.settings.shortcuts.key(Action::ToggleSidebar), "F7");
            assert_eq!(app.settings.shortcuts.key(Action::Next), "F6");
        })
        .unwrap();
    click(1066., 139., cx);
    click(1066., 139., cx);
    handle
        .update(cx, |app, _, _| {
            assert_eq!(app.settings.shortcuts, Default::default());
            assert_eq!(app.settings.shortcuts.key(Action::ToggleSidebar), "");
            assert_eq!(app.settings.shortcuts.key(Action::Next), "Ctrl+Tab");
        })
        .unwrap();
    general(cx);
    // Clicks where the menu and tabs used to be must not reach the underlying window.
    click_window(180., 18., cx);
    click_window(335., 51., cx);
    handle
        .update(cx, |app, _, _| {
            assert!(app.overlays.preferences.is_some() && app.overlays.menu.is_none());
            assert_eq!(app.active(), Some(2));
        })
        .unwrap();
    appearance(cx);
    // Allow room for the third row of presets at the default font size.
    fit_viewport(window, settings_width, 938., cx).await;
    for enabled in [true, false] {
        click(1110., 246., cx);
        handle
            .update(cx, |app, _, _| assert_eq!(app.settings.compact_ui, enabled))
            .unwrap();
    }
    for (x, theme) in [
        (350., crate::theme::Theme::ZedOneDark),
        (575., crate::theme::Theme::ZedOneLight),
    ] {
        click(x, 545., cx);
        handle
            .update(cx, |app, win, _| {
                assert_eq!(app.settings.theme, theme);
                assert_eq!(
                    app.terminal_palette(2).background,
                    theme.terminal_palette(win.appearance()).background
                );
            })
            .unwrap();
    }
    click(927., 422., cx);
    // A folder override changes terminal colors without recoloring the application.
    click(976., 334., cx);
    click(793., 422., cx);
    assert_settings_page(false, cx);
    handle
        .update(cx, |app, _, _| {
            assert_eq!(
                app.selected_theme(crate::theme::Scope::Tab),
                crate::theme::Theme::Light
            );
            assert_eq!(app.settings.theme, crate::theme::Theme::Dark);
            assert!(app.terminal_palette(2).light);
        })
        .unwrap();
    click(973., 496., cx);
    handle
        .update(cx, |app, _, _| {
            assert_eq!(
                app.selected_theme(crate::theme::Scope::Tab),
                crate::theme::Theme::Dark
            );
        })
        .unwrap();
    click(802., 334., cx);
    click(793., 422., cx);
    assert_settings_page(true, cx);
    handle
        .update(cx, |app, _, _| {
            assert!(app.light && app.metrics.palette.light)
        })
        .unwrap();
    click(875., 334., cx);
    click(575., 677., cx);
    handle
        .update(cx, |app, _, _| {
            assert!(app.light && !app.metrics.palette.light);
            assert_eq!(app.metrics.palette.background, 0x282a36);
        })
        .unwrap();
    // A tab override stays local even when two terminals share a directory.
    click(1076., 334., cx);
    click(350., 677., cx);
    handle
        .update(cx, |app, _, _| {
            assert_eq!(app.terminal_palette(2).background, 0xfdf6e3);
            assert_eq!(app.terminal_palette(1).background, 0x282a36);
            assert_eq!(app.ink().color(crate::theme::PANEL), 0xf6f7fa);
        })
        .unwrap();
    click(1080., 497., cx);
    handle
        .update(cx, |app, _, _| {
            assert_eq!(app.terminal_palette(2).background, 0x282a36);
        })
        .unwrap();
    click(775., 334., cx);
    click(1060., 422., cx);
    handle
        .update(cx, |app, win, _| {
            assert_eq!(app.settings.theme, crate::theme::Theme::System);
            assert_eq!(
                app.light,
                crate::theme::Theme::System.is_light(win.appearance())
            );
        })
        .unwrap();
    click(927., 422., cx);
    general(cx);
    click(1110., 246., cx);
    for expected in [true, false] {
        click(1110., 334., cx);
        handle
            .update(cx, |app, _, _| {
                assert_eq!(app.settings.show_hidden_directories, expected);
            })
            .unwrap();
        click(1110., 422., cx);
        handle
            .update(cx, |app, _, _| {
                assert_eq!(app.settings.show_ignored_files, expected);
            })
            .unwrap();
    }
    appearance(cx);
    click(875., 334., cx);
    click(350., 677., cx);
    fonts(cx);
    use settings::FontTarget;
    let original_height = handle.update(cx, |app, _, _| app.metrics.cell_h).unwrap();
    for (x, percent) in [(1000., 110), (1000., 115), (1079., 105)] {
        click(x, 510., cx);
        handle
            .update(cx, |app, _, _| {
                assert_eq!(app.settings.terminal_line_height, percent);
                if percent == 105 {
                    assert_eq!(app.metrics.cell_h, original_height);
                } else {
                    assert!(app.metrics.cell_h > original_height);
                }
            })
            .unwrap();
    }
    for visible in [false, true] {
        click(1110., 664., cx);
        handle
            .update(cx, |app, _, _| {
                assert_eq!(app.settings.preview_line_numbers, visible);
            })
            .unwrap();
    }
    let font_rows = [142., 250., 358., 466., 618., 726.];
    for y in font_rows {
        click(1000., y, cx);
    }
    handle
        .update(cx, |app, _, _| {
            assert!(!app.light && app.sidebar.hidden);
            assert_eq!(app.metrics.palette.background, 0xfdf6e3);
            assert_eq!((app.settings.ui_size, app.settings.tab_size), (17, 16));
            assert_eq!(FontTarget::Preview.size(&app.settings), 17);
            assert_eq!(FontTarget::Markdown.size(&app.settings), 17);
            assert_eq!(
                (app.settings.sidebar_size, app.settings.terminal_size),
                (17, 19)
            );
        })
        .unwrap();
    general(cx);
    click(1110., 246., cx);
    fit_viewport(window, settings_width, 840., cx).await;
    fonts(cx);
    for y in font_rows {
        click(904., y, cx);
    }
    for (y, keys) in [
        (142., SANS_KEYS),
        (250., SANS_KEYS),
        (358., MONO_KEYS),
        (466., MONO_KEYS),
        (618., MONO_KEYS),
        (726., SANS_KEYS),
    ] {
        click(535., y, cx);
        handle
            .update(cx, |app, win, cx| {
                use gpui::EntityInputHandler;
                app.replace_and_mark_text_in_range(None, "a😃中", Some(3..3), win, cx);
                assert_eq!(app.selected_text_range(false, win, cx).unwrap().range, 3..3);
                assert_eq!(app.marked_text_range(win, cx), Some(0..4));
                app.replace_text_in_range(None, "中文", win, cx);
                app.paste_text("测试", cx);
                assert!(app.text.marked.is_empty());
                assert_eq!(
                    app.overlays.preferences.as_ref().unwrap().query(),
                    "中文测试"
                );
            })
            .unwrap();
        for _ in 0..4 {
            t.press("backspace", cx);
        }
        for key in keys {
            t.press(key, cx);
        }
        click(381., 185., cx);
    }
    handle
        .update(cx, |app, _, _| {
            assert_eq!(
                FontTarget::ALL.map(|t| t.face(&app.settings)),
                [SANS, SANS, MONO, MONO, MONO, SANS]
            );
            assert_eq!(
                FontTarget::ALL.map(|t| t.size(&app.settings)),
                [16, 16, 15, 18, 16, 16]
            );
        })
        .unwrap();
    click(535., 250., cx);
    // Escape clears the query first, as on the page with the shortcuts.
    t.press("a", cx);
    t.press("escape", cx);
    handle
        .update(cx, |app, _, _| {
            let page = app.overlays.preferences.as_ref().unwrap();
            assert!(page.searching() && page.query().is_empty());
        })
        .unwrap();
    click_window(96., 17., cx);
    handle
        .update(cx, |app, _, _| {
            assert!(!app.overlays.preferences.as_ref().unwrap().searching())
        })
        .unwrap();
    click_window(96., 17., cx);
    handle
        .update(cx, |app, _, _| assert!(app.overlays.preferences.is_none()))
        .unwrap();
    // The grid and its padding should retain the
    // selected palette across theme and font changes.
    window
        .update(cx, |_, win, cx| {
            win.draw(cx).clear(cx);
            let image = win.render_to_image().unwrap();
            let scale = image.width() as f32 / f32::from(win.viewport_size().width);
            for x in [6., 48.] {
                let pixel = image.get_pixel(
                    image.width() - (x * scale) as u32,
                    image.height() - (75. * scale) as u32,
                );
                assert_eq!(pixel.0[..3], [0xfd, 0xf6, 0xe3]);
            }
        })
        .unwrap();
    // The tab action opens Appearance directly. Changing density must preserve the chosen face.
    let initial_height = handle
        .update(cx, |app, win, cx| {
            app.open_tab_theme(2, win, cx);
            let page = app.overlays.preferences.as_ref().unwrap();
            assert!(page.section == crate::workspace::preferences::page::Section::Appearance);
            assert!(page.theme_scope == crate::theme::Scope::Tab);
            app.metrics.cell_h
        })
        .unwrap();
    for (x, size, height) in [(1024., 16, 100), (837., 18, 105)] {
        click(x, 158., cx);
        handle
            .update(cx, |app, _, _| {
                assert_eq!(app.settings.terminal_density(), (size, height));
                assert_eq!(FontTarget::Terminal.face(&app.settings), MONO);
                if size == 16 {
                    assert!(app.metrics.cell_h < initial_height);
                } else {
                    assert_eq!(app.metrics.cell_h, initial_height);
                }
            })
            .unwrap();
    }
    click(875., 334., cx);
    click(1080., 497., cx);
    fonts(cx);
    for y in font_rows {
        click(1000., y, cx);
    }
    for (i, y) in font_rows.into_iter().enumerate() {
        click(1079., y, cx);
        handle
            .update(cx, |app, _, _| {
                for (index, target) in FontTarget::ALL.into_iter().enumerate() {
                    assert_eq!(
                        target.size(&app.settings),
                        target.defaults().1 + u32::from(index > i)
                    );
                    if index <= i {
                        assert_eq!(target.family(&app.settings), &initial_faces[index]);
                    }
                }
            })
            .unwrap();
    }
    {
        fit_viewport(window, settings_width, 620., cx).await;
        general(cx);
        // Scroll to the last option regardless of how many CLI launch choices are available.
        window
            .update(cx, |_, win, cx| {
                win.draw(cx).clear(cx);
                win.dispatch_event(
                    PlatformInput::Scroll(gpui::ScrollEvent {
                        position: point(px(450.), px(189.)),
                        delta: gpui::ScrollDelta::Lines(point(0., -100.)),
                        ..Default::default()
                    }),
                    cx,
                );
                win.draw(cx).clear(cx);
            })
            .unwrap();
        let y = t.viewport(cx).1 - crate::workspace::geometry::FOOT - 44.;
        for enabled in [false, true] {
            click(1110., y, cx);
            handle
                .update(cx, |app, _, _| {
                    let next = app.settings.launch_policy();
                    let current = app.current().unwrap().launch_policy;
                    #[cfg(windows)]
                    {
                        assert_eq!(next.append_windows_system_path, enabled);
                        assert!(current.append_windows_system_path);
                    }
                    #[cfg(not(windows))]
                    {
                        assert_eq!(next.clipboard_read, !enabled);
                        assert!(!current.clipboard_read);
                    }
                })
                .unwrap();
        }
    }
    t.press("escape", cx);
    handle
        .update(cx, |app, win, _| {
            assert!(app.overlays.preferences.is_none() && app.focus.is_focused(win));
            assert_eq!(app.metrics.palette.background, colors::BACKGROUND);
            assert_eq!(
                (app.settings.sidebar_size, app.settings.terminal_size),
                (16, 18)
            );
        })
        .unwrap();
    fit_viewport(window, 1160., 740., cx).await;
    for (dy, expected) in [(1., 19), (-1., 18)] {
        window
            .update(cx, |_, win, cx| {
                win.draw(cx).clear(cx);
                win.dispatch_event(
                    PlatformInput::Scroll(gpui::ScrollEvent {
                        position: point(px(450.), px(189.)),
                        modifiers: gpui::Modifiers::secondary_key(cx),
                        delta: gpui::ScrollDelta::Lines(point(0., dy)),
                        ..Default::default()
                    }),
                    cx,
                );
                win.draw(cx).clear(cx);
            })
            .unwrap();
        handle
            .update(cx, |app, _, _| {
                assert_eq!(app.settings.terminal_size, expected)
            })
            .unwrap();
    }
}
