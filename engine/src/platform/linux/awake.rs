//! Keep the computer from going to sleep on its own.
use std::{io, time::Duration};
use zbus::{
    blocking::{Connection, connection::Builder},
    zvariant::OwnedFd,
};

const APP: &str = crate::APP_NAME;
const TIMEOUT: Duration = Duration::from_secs(5);

/// Holds off idle sleep until it is dropped. The display may still turn off. The desktop and
/// logind end the request when its connection or descriptor closes, also when the process dies.
pub struct KeepAwake {
    session: Option<Connection>,
    _login: Option<OwnedFd>,
}

impl KeepAwake {
    /// Ask the desktop, whose own idle timer usually suspends the computer, or else logind, whose
    /// `IdleAction` can do so without a desktop. KDE keeps the display on while logind holds an
    /// `idle` lock, so take one only when no desktop accepts the request. This waits for D-Bus.
    pub fn start(reason: &str) -> io::Result<Self> {
        let desktop = match ask_desktop(reason) {
            Ok(session) => {
                return Ok(Self {
                    session: Some(session),
                    _login: None,
                });
            }
            Err(error) => error,
        };
        match ask_logind(reason) {
            Ok(login) => Ok(Self {
                session: None,
                _login: Some(login),
            }),
            Err(login) => Err(io::Error::other(format!("{desktop}, {login}"))),
        }
    }
}

impl Drop for KeepAwake {
    fn drop(&mut self) {
        if let Some(session) = self.session.take() {
            let _ = session.close();
        }
    }
}

fn ask_desktop(reason: &str) -> zbus::Result<Connection> {
    // The request ends with the connection, so it needs one of its own.
    let bus = Builder::session()?.method_timeout(TIMEOUT).build()?;
    // GNOME, Cinnamon and MATE. 4 inhibits suspending. 8 would also keep the display on.
    let gnome = bus.call_method(
        Some("org.gnome.SessionManager"),
        "/org/gnome/SessionManager",
        Some("org.gnome.SessionManager"),
        "Inhibit",
        &(APP, 0u32, reason, 4u32),
    );
    if gnome.is_err() {
        // KDE and Xfce.
        bus.call_method(
            Some("org.freedesktop.PowerManagement"),
            "/org/freedesktop/PowerManagement/Inhibit",
            Some("org.freedesktop.PowerManagement.Inhibit"),
            "Inhibit",
            &(APP, reason),
        )?;
    }
    Ok(bus)
}

fn ask_logind(reason: &str) -> zbus::Result<OwnedFd> {
    let bus = Builder::system()?.method_timeout(TIMEOUT).build()?;
    bus.call_method(
        Some("org.freedesktop.login1"),
        "/org/freedesktop/login1",
        Some("org.freedesktop.login1.Manager"),
        "Inhibit",
        &("idle", APP, reason, "block"),
    )?
    .body()
    .deserialize()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        io::{PipeWriter, Read},
        sync::mpsc,
    };
    use zbus::{interface, message::Header};

    type Calls = mpsc::Sender<(String, String)>;

    struct Gnome(Calls);
    #[interface(name = "org.gnome.SessionManager")]
    impl Gnome {
        fn inhibit(
            &self,
            app: &str,
            _window: u32,
            reason: &str,
            flags: u32,
            #[zbus(header)] header: Header<'_>,
        ) -> u32 {
            let sender = header.sender().unwrap().to_string();
            self.0
                .send((sender, format!("{app} {reason} {flags}")))
                .unwrap();
            1
        }
    }

    struct Freedesktop(Calls);
    #[interface(name = "org.freedesktop.PowerManagement.Inhibit")]
    impl Freedesktop {
        fn inhibit(&self, app: &str, reason: &str, #[zbus(header)] header: Header<'_>) -> u32 {
            let sender = header.sender().unwrap().to_string();
            self.0.send((sender, format!("{app} {reason}"))).unwrap();
            1
        }
    }

    struct Logind(Calls, Option<PipeWriter>);
    #[interface(name = "org.freedesktop.login1.Manager")]
    impl Logind {
        fn inhibit(
            &mut self,
            what: &str,
            who: &str,
            why: &str,
            mode: &str,
            #[zbus(header)] header: Header<'_>,
        ) -> OwnedFd {
            let sender = header.sender().unwrap().to_string();
            self.0
                .send((sender, format!("{what} {who} {why} {mode}")))
                .unwrap();
            std::os::fd::OwnedFd::from(self.1.take().unwrap()).into()
        }
    }

    fn check(server: Connection, calls: mpsc::Receiver<(String, String)>, expected: &str) {
        let bus = zbus::blocking::fdo::DBusProxy::new(&server).unwrap();
        let awake = KeepAwake::start("test").unwrap();
        let (sender, call) = calls.try_recv().unwrap();
        assert_eq!(call, expected);
        assert!(calls.try_recv().is_err());
        let connected = || bus.name_has_owner(sender.as_str().try_into().unwrap());
        assert!(connected().unwrap());
        drop(awake);
        let start = std::time::Instant::now();
        while connected().unwrap() {
            assert!(start.elapsed() < TIMEOUT, "the request outlived its owner");
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    // Serves stand-ins for the desktops, so it must not run on the bus of a real one.
    #[test]
    #[ignore = "run it with dbus-run-session"]
    fn the_desktop_or_else_logind_is_asked_until_the_request_is_dropped() {
        // Serve logind on the same private bus.
        let address = std::env::var_os("DBUS_SESSION_BUS_ADDRESS").unwrap();
        // SAFETY: This test runs alone, before it starts any thread.
        unsafe { std::env::set_var("DBUS_SYSTEM_BUS_ADDRESS", address) };
        let (login_tx, login_calls) = mpsc::channel();
        let (mut lock, writer) = io::pipe().unwrap();
        let _logind = Builder::session()
            .unwrap()
            .name("org.freedesktop.login1")
            .unwrap()
            .serve_at("/org/freedesktop/login1", Logind(login_tx, Some(writer)))
            .unwrap()
            .build()
            .unwrap();

        let (tx, calls) = mpsc::channel();
        let server = Builder::session()
            .unwrap()
            .name("org.gnome.SessionManager")
            .unwrap()
            .serve_at("/org/gnome/SessionManager", Gnome(tx))
            .unwrap()
            .build()
            .unwrap();
        check(
            server.clone(),
            calls,
            concat!(crate::app_name!(), " test 4"),
        );
        server.close().unwrap();

        let (tx, calls) = mpsc::channel();
        let server = Builder::session()
            .unwrap()
            .name("org.freedesktop.PowerManagement")
            .unwrap()
            .serve_at("/org/freedesktop/PowerManagement/Inhibit", Freedesktop(tx))
            .unwrap()
            .build()
            .unwrap();
        check(server.clone(), calls, concat!(crate::app_name!(), " test"));
        server.close().unwrap();

        // A desktop that accepted the request leaves logind alone.
        assert!(login_calls.try_recv().is_err());
        let awake = KeepAwake::start("test").unwrap();
        assert_eq!(
            login_calls.try_recv().unwrap().1,
            concat!("idle ", crate::app_name!(), " test block")
        );
        drop(awake);
        // The lock ends when every copy of its descriptor is closed.
        assert_eq!(lock.read(&mut [0]).unwrap(), 0);
    }
}
