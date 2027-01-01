//! Connects the view to the session bus and the file system.

use std::{
    process::Command as Process,
    sync::{Arc, Mutex},
    time::Duration,
};

use jiuxiao_core::{config, default_config_path, i18n::set_language};
use jiuxiao_system::{files, mpris, notifications};
use zbus::blocking::Connection;

use crate::view::{Center, Command};

pub struct Host {
    pub center: Center,
    notices: Option<notifications::Server>,
    session: Option<Connection>,
    /// Filled by a thread so that a stuck player cannot freeze the window.
    playing: Arc<Mutex<Option<mpris::Playing>>>,
    revision: u64,
}

impl Host {
    pub fn start() -> Self {
        let config = config::load_or_default(&default_config_path()).0;
        set_language(config.appearance.language);
        let center = Center::new(config.dark_mode(false), config.appearance.accent.clone(),
            config.appearance.reduce_motion);
        let notices = notifications::Server::start()
            .map_err(|e| eprintln!("jiuxiao-center: notifications unavailable: {e}")).ok();
        let session = Connection::session().ok();
        let playing = Arc::new(Mutex::new(None));
        if let Some(bus) = session.clone() {
            let playing = playing.clone();
            std::thread::spawn(move || loop {
                let now = mpris::current(&bus);
                *playing.lock().unwrap_or_else(|e| e.into_inner()) = now;
                std::thread::sleep(Duration::from_secs(1));
            });
        }
        let mut host = Self { center, notices, session, playing, revision: 0 };
        host.refresh();
        host
    }

    /// True when a notification arrived or went away.
    pub fn changed(&self) -> bool {
        self.notices.as_ref().is_some_and(|s| s.lock().revision != self.revision)
    }

    pub fn refresh(&mut self) {
        let data = &mut self.center.data;
        data.notices_available = self.notices.is_some();
        if let Some(server) = &self.notices {
            let store = server.lock();
            data.notices = store.items.clone();
            data.do_not_disturb = store.do_not_disturb;
            self.revision = store.revision;
        }
        data.playing = self.playing.lock().unwrap_or_else(|e| e.into_inner()).clone();
        let home = files::data_home();
        data.recent = files::recent(&home, 100);
        data.trash = files::trash(&home);
        data.disk = files::disk_usage(std::path::Path::new(&std::env::var_os("HOME").unwrap_or("/".into())));
    }

    pub fn run(&mut self, command: Command) {
        let ok = match command {
            Command::ToggleDnd => self.notices.as_ref().map(|s| {
                let mut store = s.lock();
                store.do_not_disturb = !store.do_not_disturb;
                store.revision += 1;
            }).is_some(),
            Command::Dismiss(id) => self.notices.as_ref().map(|s| s.dismiss(id)).is_some(),
            Command::DismissAll => self.notices.as_ref().map(|s| s.dismiss_all()).is_some(),
            Command::Invoke(id, action) => self.notices.as_ref().map(|s| s.invoke(id, &action)).is_some(),
            Command::Media(which) => {
                let playing = self.center.data.playing.as_ref();
                match (&self.session, playing) {
                    (Some(bus), Some(player)) => {
                        let command = [mpris::Command::Previous, mpris::Command::PlayPause,
                            mpris::Command::Next][which.min(2) as usize];
                        mpris::send(bus, &player.bus, command).is_ok()
                    }
                    _ => false,
                }
            }
            Command::Open(path) => match Process::new("gio").arg("open").arg(&path).spawn() {
                Ok(mut child) => {
                    std::thread::spawn(move || child.wait());
                    true
                }
                Err(_) => false,
            },
            Command::EmptyTrash => files::empty_trash(&files::data_home()).is_ok(),
            Command::Close => true,
        };
        self.center.failed = !ok;
        self.refresh();
    }
}
