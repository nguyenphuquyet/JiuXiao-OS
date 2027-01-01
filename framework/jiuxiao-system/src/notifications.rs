//! `org.freedesktop.Notifications` server: applications send, the owner of this
//! [`Server`] shows them.

use std::{
    collections::HashMap,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

use zbus::{blocking::Connection, interface, zvariant::OwnedValue};

const PATH: &str = "/org/freedesktop/Notifications";
const NAME: &str = "org.freedesktop.Notifications";
const HISTORY: usize = 100;
const MAX_TEXT: usize = 512;

#[derive(Debug, Clone, PartialEq)]
pub struct Notification {
    pub id: u32,
    pub app: String,
    pub title: String,
    pub body: String,
    /// `(key, label)` pairs, without the implicit "default" action.
    pub actions: Vec<(String, String)>,
    /// When the popup should go away; `None` stays until dismissed.
    pub popup_until: Option<Instant>,
}

#[derive(Debug, Default)]
pub struct Store {
    /// Newest first.
    pub items: Vec<Notification>,
    pub do_not_disturb: bool,
    /// Bumped on every change so that a UI knows when to redraw.
    pub revision: u64,
    next_id: u32,
}

/// Plain text only: drop markup and control characters and cap the length.
fn clean(text: &str) -> String {
    let mut out = String::new();
    let mut tag = false;
    for c in text.chars() {
        match c {
            '<' => tag = true,
            '>' if tag => tag = false,
            _ if tag => {}
            c if c.is_control() => out.push(' '),
            c => out.push(c),
        }
        if out.len() >= MAX_TEXT {
            break;
        }
    }
    out.replace("&lt;", "<").replace("&gt;", ">").replace("&quot;", "\"").replace("&amp;", "&")
}

impl Store {
    #[allow(clippy::too_many_arguments)]
    pub fn add(&mut self, replaces: u32, app: &str, title: &str, body: &str, actions: &[String],
        timeout_ms: i32, now: Instant) -> u32 {
        let existing = self.items.iter().position(|n| replaces != 0 && n.id == replaces);
        let id = match existing {
            Some(at) => {
                self.items.remove(at);
                replaces
            }
            None => {
                self.next_id = self.next_id.checked_add(1).unwrap_or(1);
                self.next_id
            }
        };
        let popup_until = if self.do_not_disturb {
            Some(now)
        } else {
            match timeout_ms {
                0 => None,
                t if t < 0 => Some(now + Duration::from_secs(5)),
                t => Some(now + Duration::from_millis(t as u64)),
            }
        };
        let actions = actions.chunks_exact(2)
            .filter(|pair| pair[0] != "default")
            .map(|pair| (pair[0].clone(), clean(&pair[1])))
            .collect();
        self.items.insert(0, Notification {
            id,
            app: clean(app),
            title: clean(title),
            body: clean(body),
            actions,
            popup_until,
        });
        self.items.truncate(HISTORY);
        self.revision += 1;
        id
    }

    pub fn remove(&mut self, id: u32) -> bool {
        let before = self.items.len();
        self.items.retain(|n| n.id != id);
        let removed = before != self.items.len();
        self.revision += u64::from(removed);
        removed
    }

    /// Returns the removed ids.
    pub fn clear(&mut self) -> Vec<u32> {
        let ids = self.items.drain(..).map(|n| n.id).collect();
        self.revision += 1;
        ids
    }

    pub fn popups(&self, now: Instant) -> impl Iterator<Item = &Notification> {
        self.items.iter().filter(move |n| n.popup_until.is_none_or(|until| until > now))
    }
}

/// Why a notification closed, as numbered by the specification.
#[derive(Debug, Clone, Copy)]
pub enum Closed {
    Dismissed = 2,
    ByRequest = 3,
}

struct Service(Arc<Mutex<Store>>);

#[interface(name = "org.freedesktop.Notifications")]
impl Service {
    #[allow(clippy::too_many_arguments)]
    fn notify(&self, app_name: &str, replaces_id: u32, _app_icon: &str, summary: &str, body: &str,
        actions: Vec<String>, _hints: HashMap<String, OwnedValue>, expire_timeout: i32) -> u32 {
        let mut store = self.0.lock().unwrap_or_else(|e| e.into_inner());
        store.add(replaces_id, app_name, summary, body, &actions, expire_timeout, Instant::now())
    }

    async fn close_notification(&self, id: u32,
        #[zbus(signal_emitter)] emitter: zbus::object_server::SignalEmitter<'_>) -> zbus::fdo::Result<()> {
        let removed = self.0.lock().unwrap_or_else(|e| e.into_inner()).remove(id);
        if removed {
            Self::notification_closed(&emitter, id, Closed::ByRequest as u32).await?;
        }
        Ok(())
    }

    fn get_capabilities(&self) -> Vec<&'static str> {
        vec!["body", "actions", "persistence"]
    }

    fn get_server_information(&self) -> (&'static str, &'static str, &'static str, &'static str) {
        ("JiuXiao", "JiuXiao OS", env!("CARGO_PKG_VERSION"), "1.2")
    }

    #[zbus(signal)]
    async fn notification_closed(emitter: &zbus::object_server::SignalEmitter<'_>, id: u32,
        reason: u32) -> zbus::Result<()>;

    #[zbus(signal)]
    async fn action_invoked(emitter: &zbus::object_server::SignalEmitter<'_>, id: u32,
        action_key: &str) -> zbus::Result<()>;
}

pub struct Server {
    pub store: Arc<Mutex<Store>>,
    connection: Connection,
}

impl Server {
    /// Fails when another notification daemon already owns the name.
    pub fn start() -> zbus::Result<Self> {
        let store = Arc::new(Mutex::new(Store::default()));
        let connection = zbus::blocking::connection::Builder::session()?
            .serve_at(PATH, Service(store.clone()))?
            .build()?;
        connection.request_name_with_flags(NAME, zbus::fdo::RequestNameFlags::DoNotQueue.into())?;
        Ok(Self { store, connection })
    }

    pub fn lock(&self) -> std::sync::MutexGuard<'_, Store> {
        self.store.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn closed(&self, id: u32, reason: Closed) {
        let _ = self.connection.emit_signal(None::<&str>, PATH, NAME, "NotificationClosed",
            &(id, reason as u32));
    }

    pub fn dismiss(&self, id: u32) {
        let removed = self.lock().remove(id);
        if removed {
            self.closed(id, Closed::Dismissed);
        }
    }

    pub fn dismiss_all(&self) {
        let ids = self.lock().clear();
        ids.into_iter().for_each(|id| self.closed(id, Closed::Dismissed));
    }

    /// Tell the sender an action was chosen, then close the notification.
    pub fn invoke(&self, id: u32, action: &str) {
        let _ = self.connection.emit_signal(None::<&str>, PATH, NAME, "ActionInvoked", &(id, action));
        self.dismiss(id);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn replaces_expires_and_strips_markup() {
        let (mut store, now) = (Store::default(), Instant::now());
        let a = store.add(0, "app", "one", "<b>bold</b> &amp; more", &[], 1000, now);
        assert_eq!(store.items[0].body, "bold & more");
        assert_eq!(store.add(a, "app", "two", "", &[], 0, now), a);
        assert_eq!(store.items.len(), 1);
        assert_eq!(store.popups(now + Duration::from_secs(60)).count(), 1);
        store.do_not_disturb = true;
        store.add(0, "app", "quiet", "", &[], 0, now);
        assert_eq!((store.items.len(), store.popups(now).count()), (2, 1));
        assert!(store.remove(a) && !store.remove(a));
    }

    #[test]
    fn history_is_capped() {
        let mut store = Store::default();
        for _ in 0..HISTORY + 5 {
            store.add(0, "a", "t", "", &[], 0, Instant::now());
        }
        assert_eq!(store.items.len(), HISTORY);
    }
}
