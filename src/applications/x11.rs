// A Wayland session can expose only a subset of its windows through XWayland.
// This fallback may focus a known window, never authorize a launch.
use super::{Mode, Target};
use anyhow::{Result, ensure};
use x11rb::{
    connection::Connection,
    protocol::xproto::{AtomEnum, ClientMessageEvent, ConnectionExt, EventMask},
};

x11rb::atom_manager! {
    Atoms: AtomCookies {
        _NET_CLIENT_LIST_STACKING,
        _NET_ACTIVE_WINDOW,
        _NET_WM_NAME,
        _NET_WM_STATE,
        _NET_WM_STATE_FULLSCREEN,
        _GTK_APPLICATION_ID,
        WM_CHANGE_STATE,
    }
}

pub(super) struct Fullscreen {
    conn: x11rb::rust_connection::RustConnection,
    root: u32,
    atoms: Atoms,
}

impl Fullscreen {
    pub(super) fn connect() -> Result<Self> {
        let (conn, screen) = x11rb::connect(None)?;
        let root = conn.setup().roots[screen].root;
        let atoms = Atoms::new(&conn)?.reply()?;
        Ok(Self { conn, root, atoms })
    }
    pub(super) fn names(&self) -> Result<Vec<String>> {
        let a = &self.atoms;
        let active = self
            .conn
            .get_property(
                false,
                self.root,
                a._NET_ACTIVE_WINDOW,
                AtomEnum::WINDOW,
                0,
                1,
            )?
            .reply()?;
        let Some(win) = active
            .value32()
            .and_then(|mut v| v.next())
            .filter(|w| *w != 0)
        else {
            return Ok(vec![]);
        };
        let state = self
            .conn
            .get_property(false, win, a._NET_WM_STATE, AtomEnum::ATOM, 0, 128)?
            .reply()?;
        if !state
            .value32()
            .is_some_and(|mut v| v.any(|id| id == a._NET_WM_STATE_FULLSCREEN))
        {
            return Ok(vec![]);
        }
        let mut names = Vec::new();
        for atom in [AtomEnum::WM_CLASS.into(), a._GTK_APPLICATION_ID] {
            let data = self
                .conn
                .get_property(false, win, atom, AtomEnum::ANY, 0, 256)?
                .reply()?;
            names.extend(
                data.value
                    .split(|b| *b == 0)
                    .filter_map(|n| std::str::from_utf8(n).ok())
                    .map(str::to_owned),
            );
        }
        Ok(names)
    }
}

fn matches(target: &Target, class: &[u8], app_id: &[u8]) -> bool {
    let desktop = target
        .desktop
        .strip_suffix(".desktop")
        .unwrap_or(&target.desktop);
    class
        .split(|&b| b == 0)
        .chain(app_id.split(|&b| b == 0))
        .any(|name| {
            !name.is_empty()
                && (name.eq_ignore_ascii_case(desktop.as_bytes())
                    || name.eq_ignore_ascii_case(target.class.as_bytes()))
        })
}

pub(super) fn activate(t: &Target) -> Result<()> {
    ensure!(std::env::var_os("DISPLAY").is_some(), "没有 X11 会话");
    let (conn, screen) = x11rb::connect(None)?;
    let root = conn.setup().roots[screen].root;
    let a = Atoms::new(&conn)?.reply()?;
    let read = |win, atom: u32| -> Result<Vec<u8>> {
        Ok(conn
            .get_property(false, win, atom, AtomEnum::ANY, 0, 4096)?
            .reply()?
            .value)
    };
    let windows = conn
        .get_property(
            false,
            root,
            a._NET_CLIENT_LIST_STACKING,
            AtomEnum::WINDOW,
            0,
            16384,
        )?
        .reply()?;
    let mut ids = Vec::new();
    for w in windows.value32().into_iter().flatten() {
        let Ok(class) = read(w, AtomEnum::WM_CLASS.into()) else {
            continue;
        };
        let app = read(w, a._GTK_APPLICATION_ID).unwrap_or_default();
        if !matches(t, &class, &app) {
            continue;
        }
        if !t.title.is_empty() {
            let name = read(w, a._NET_WM_NAME).unwrap_or_default();
            if !String::from_utf8_lossy(&name).contains(&t.title) {
                continue;
            }
        }
        ids.push(w);
    }
    let Some(&top) = ids.last() else {
        anyhow::bail!("没有匹配的 X11 窗口")
    };
    let active = conn
        .get_property(false, root, a._NET_ACTIVE_WINDOW, AtomEnum::WINDOW, 0, 1)?
        .reply()?
        .value32()
        .and_then(|mut v| v.next());
    let mut win = top;
    let mut message = a._NET_ACTIVE_WINDOW;
    let mut data = [2, 0, 0, 0, 0];
    if let Some(current) = active.filter(|id| ids.contains(id)) {
        match t.mode {
            Mode::Toggle => {
                win = current;
                message = a.WM_CHANGE_STATE;
                data[0] = 3;
            }
            Mode::Cycle => {
                ids.sort_unstable();
                win = ids
                    .iter()
                    .find(|&&id| id > current)
                    .copied()
                    .unwrap_or(ids[0]);
            }
            Mode::Focus => return Ok(()),
        }
    }
    let event = ClientMessageEvent::new(32, win, message, data);
    conn.send_event(
        false,
        root,
        EventMask::SUBSTRUCTURE_REDIRECT | EventMask::SUBSTRUCTURE_NOTIFY,
        event,
    )?
    .check()?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn exact_application_or_class_only() {
        let app = Target {
            desktop: "org.example.Test.desktop".into(),
            class: "Example".into(),
            ..Default::default()
        };
        assert!(matches(&app, b"app\0EXAMPLE\0", b""));
        assert!(matches(&app, b"", b"org.example.Test"));
        assert!(!matches(&app, b"Examples\0ExampleBeta\0", b""));
        assert!(!matches(&Target::default(), b"\0", b""));
    }
}
