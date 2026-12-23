use super::*;
use crate::settings::LaunchDefault;

impl Desktop {
    pub(super) fn new_shell(self, cx: &mut gpui::AsyncApp) {
        self.press(shortcut!("n"), cx);
        self.select_shell(cx);
    }

    pub(super) fn select_shell(self, cx: &mut gpui::AsyncApp) {
        self.handle
            .update(cx, |app, win, cx| {
                assert!(app.overlays.launcher.is_some());
                app.launch_from_launcher(None, win, cx);
            })
            .unwrap();
        self.window
            .update(cx, |_, win, cx| win.draw(cx).clear(cx))
            .unwrap();
    }
}

fn ssh_host_key_prompt(t: Desktop, cx: &mut gpui::AsyncApp) {
    use crate::workspace::ssh::Prompt;
    use n2n_terminal::host::ssh::{Kind, Question};
    for (key, trusted) in [("enter", true), ("escape", false)] {
        let kind = Kind::HostKey {
            server: "host".into(),
            algorithm: "ssh-ed25519".into(),
            fingerprint: "SHA256:x".into(),
        };
        let (question, answer) = Question::new(kind, None);
        let text = Default::default();
        t.handle
            .update(cx, |app, _, cx| {
                app.overlays.prompt = Some(Prompt { question, text });
                cx.notify();
            })
            .unwrap();
        t.press(key, cx);
        assert_eq!(answer.try_recv().is_ok(), trusted, "{key}");
        t.handle
            .update(cx, |app, _, _| assert!(app.overlays.prompt.is_none()))
            .unwrap();
    }
}

fn launcher_closes_with_its_pane(t: Desktop, cx: &mut gpui::AsyncApp) {
    t.handle
        .update(cx, |app, win, cx| {
            app.choose_launch_default(None, Some(LaunchDefault::Ask), cx);
            let id = app.tabs.active.unwrap();
            app.split_in_direction(id, false, win, cx);
            assert!(app.overlays.launcher.is_some());
            app.close_now(id, cx);
            assert!(app.overlays.launcher.is_none());
        })
        .unwrap();
}

pub(super) fn exercise(t: Desktop, cx: &mut gpui::AsyncApp) {
    let handle = t.handle;
    ssh_host_key_prompt(t, cx);
    t.press(shortcut!("n"), cx);
    let root = handle
        .update(cx, |app, _, cx| {
            assert!(matches!(
                app.overlays.launcher,
                Some((ui::LaunchTarget::Current(_), _))
            ));
            assert_eq!(app.tabs.len(), 1);
            app.choose_launch_default(None, Some(LaunchDefault::Shell), cx);
            app.project_root().unwrap().to_owned()
        })
        .unwrap();
    t.press("escape", cx);
    let plus = point(px(230.), px(86.));
    t.mouse_gesture(MouseButton::Right, plus, plus, cx);
    handle
        .update(cx, |app, _, _| {
            assert_eq!(
                app.overlays.launcher.as_ref().unwrap().0,
                ui::LaunchTarget::Workspace(root.clone())
            );
            assert_eq!(app.tabs.len(), 1);
        })
        .unwrap();
    t.press("escape", cx);
    t.gesture(plus, plus, cx);
    handle
        .update(cx, |app, _, cx| {
            assert_eq!(app.tabs.len(), 2);
            assert_eq!(app.current().unwrap().cwd, root);
            app.choose_launch_default(Some(&root), Some(LaunchDefault::Ask), cx);
        })
        .unwrap();
    t.open_root_launcher(cx);
    t.press("escape", cx);
    handle
        .update(cx, |app, _, cx| {
            app.host.agents.clear();
            app.choose_launch_default(Some(&root), Some(LaunchDefault::Agent(Agent::Pi)), cx);
        })
        .unwrap();
    t.open_root_launcher(cx);
    t.press("escape", cx);
    handle
        .update(cx, |app, _, cx| {
            assert_eq!(app.tabs.len(), 2);
            app.choose_launch_default(Some(&root), None, cx);
        })
        .unwrap();
    t.press(shortcut!("n"), cx);
    handle
        .update(cx, |app, _, _| {
            assert_eq!(app.tabs.len(), 3);
            assert!(app.overlays.launcher.is_none());
            assert_eq!(app.tabs.active, Some(3));
        })
        .unwrap();
    launcher_closes_with_its_pane(t, cx);
}

pub(super) async fn live_agent(t: Desktop, cx: &mut gpui::AsyncApp) {
    let h = t.handle;
    live::until(h, cx, "Pi detection", |app| {
        app.host.agents.contains(&Agent::Pi)
    })
    .await;
    h.update(cx, |app, _, cx| {
        let root = app.project_root().unwrap().to_owned();
        app.choose_launch_default(Some(&root), Some(LaunchDefault::Agent(Agent::Pi)), cx);
    })
    .unwrap();
    t.click(230., 86., cx);
    live::until(h, cx, "workspace Pi launch", |app| {
        app.tabs.len() == 2
            && app.tabs[0].agent.is_none()
            && app.tabs[1].agent == Some(Agent::Pi)
            && app.tabs[1].directory == app.tabs[0].directory
            && app.tabs.active == Some(2)
    })
    .await;
    // A new workspace starts the global default.
    h.update(cx, |app, win, cx| {
        app.choose_launch_default(None, Some(LaunchDefault::Agent(Agent::Pi)), cx);
        app.new_in_workspace(TMP.into(), win, cx);
        assert_eq!(app.project_root(), Some(TMP));
    })
    .unwrap();
    live::until(h, cx, "new workspace Pi launch", |app| {
        app.tabs.len() == 3 && app.current().unwrap().agent == Some(Agent::Pi)
    })
    .await;
    // So do a split and every pane an arrangement adds.
    h.update(cx, |app, win, cx| {
        app.split_in_direction(app.tabs.active.unwrap(), false, win, cx);
        assert_eq!(app.panes.len(), 2);
        app.arrange(crate::panes::Arrangement::Grid, win, cx);
        assert_eq!(app.panes.len(), 4);
    })
    .unwrap();
    live::until(h, cx, "Pi in every pane", |app| {
        app.panes
            .iter()
            .all(|&id| app.tabs.get(id).unwrap().agent == Some(Agent::Pi))
    })
    .await;
}
