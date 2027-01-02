//! Built-in lock screen: the compositor hides every client, swallows input
//! and only unlocks after PAM accepts the password.
use std::{ffi::{c_char, c_int, c_void, CString}, path::Path, sync::mpsc, thread};

use chrono::{Datelike, Local, Timelike};
use jiuxiao_core::{account, i18n::{tr, trf}};
use jiuxiao_ui::{components::lock, typography::Fonts};
use jiuxiao_gfx::Pixmap;

#[repr(C)]
struct Message { style: c_int, text: *const c_char }
#[repr(C)]
struct Response { text: *mut c_char, code: c_int }
#[repr(C)]
struct Conversation {
    conv: extern "C" fn(c_int, *mut *const Message, *mut *mut Response, *mut c_void) -> c_int,
    data: *mut c_void,
}

#[link(name = "pam")]
extern "C" {
    fn pam_start(service: *const c_char, user: *const c_char, conv: *const Conversation, handle: *mut *mut c_void) -> c_int;
    fn pam_authenticate(handle: *mut c_void, flags: c_int) -> c_int;
    fn pam_acct_mgmt(handle: *mut c_void, flags: c_int) -> c_int;
    fn pam_end(handle: *mut c_void, status: c_int) -> c_int;
}

/// Answers hidden prompts with the password. PAM frees the replies.
extern "C" fn converse(count: c_int, messages: *mut *const Message, out: *mut *mut Response, data: *mut c_void) -> c_int {
    if count <= 0 || count > 32 {
        return 19; // PAM_CONV_ERR
    }
    // SAFETY: PAM passes `count` messages; `data` is the C string given to pam_start.
    unsafe {
        let replies = libc::calloc(count as usize, std::mem::size_of::<Response>()) as *mut Response;
        if replies.is_null() {
            return 5; // PAM_BUF_ERR
        }
        for i in 0..count as usize {
            if (**messages.add(i)).style == 1 {
                (*replies.add(i)).text = libc::strdup(data as *const c_char);
            }
        }
        *out = replies;
    }
    0
}

pub fn authenticate(user: &str, password: &str) -> bool {
    let service = ["jiuxiao-lock", "system-auth"]
        .into_iter()
        .find(|s| Path::new("/etc/pam.d").join(s).exists())
        .unwrap_or("login");
    let (Ok(service), Ok(user), Ok(password)) =
        (CString::new(service), CString::new(user), CString::new(password))
    else {
        return false;
    };
    let conversation = Conversation { conv: converse, data: password.as_ptr() as *mut c_void };
    let mut handle = std::ptr::null_mut();
    // SAFETY: all pointers outlive the PAM transaction, which ends here.
    unsafe {
        if pam_start(service.as_ptr(), user.as_ptr(), &conversation, &mut handle) != 0 {
            return false;
        }
        let mut status = pam_authenticate(handle, 0);
        if status == 0 {
            status = pam_acct_mgmt(handle, 0);
        }
        pam_end(handle, status);
        status == 0
    }
}

pub struct LockScreen {
    user: String,
    name: String,
    avatar: Option<Pixmap>,
    password: Option<String>,
    status: String,
    pending: Option<mpsc::Receiver<bool>>,
    fonts: Fonts,
    pub buffer: Option<Pixmap>,
    size: (i32, i32),
    minute: u32,
    clock_12h: bool,
    system: lock::LockSystem,
    menu: Option<lock::LockMenu>,
}

impl LockScreen {
    pub fn new() -> Self {
        let account = account::load();
        Self {
            user: account.user,
            name: account.display_name,
            avatar: Pixmap::load_png(account::avatar_path()).ok(),
            password: None,
            status: String::new(),
            pending: None,
            fonts: Fonts::new(),
            buffer: None,
            size: (0, 0),
            system: Default::default(),
            menu: None,
            minute: 60,
            clock_12h: jiuxiao_core::config::load_or_default(&jiuxiao_core::default_config_path()).0.session.clock_12h,
        }
    }

    /// Repaint when the output size or the clock changed.
    pub fn prepare(&mut self, width: i32, height: i32, system: lock::LockSystem) {
        if self.system != system || self.size != (width, height) || self.minute != Local::now().minute() {
            self.size = (width, height);
            self.system = system;
            self.paint();
        }
    }

    fn paint(&mut self) {
        let now = Local::now();
        self.minute = now.minute();
        let weekday = ["星期一", "星期二", "星期三", "星期四", "星期五", "星期六", "星期日"]
            [now.weekday().num_days_from_monday() as usize];
        let date = format!("{}  {}", trf("{0}年{1}月{2}日", &[&now.year(), &now.month(), &now.day()]), tr(weekday));
        let hour = if self.clock_12h { (now.hour() + 11) % 12 + 1 } else { now.hour() };
        let view = lock::LockView {
            time: &format!("{:02}:{:02}", hour, now.minute()),
            date: &date,
            name: &self.name,
            avatar: self.avatar.as_ref(),
            password_len: self.password.as_ref().map(|p| p.chars().count()),
            status: &self.status,
            system: self.system,
            menu: self.menu,
        };
        self.buffer = lock::render(&view, self.size.0, self.size.1, &self.fonts);
    }

    /// Returns what the compositor should do for a click on a menu row.
    pub fn click(&mut self, x: f64, y: f64) -> Option<lock::LockAction> {
        let (w, h) = self.size;
        let (x, y) = (x as f32, y as f32);
        let mut action = None;
        if let Some(menu) = lock::button_at(&self.system, w, h, x, y) {
            self.menu = (self.menu != Some(menu)).then_some(menu);
        } else if let Some(menu) = self.menu.take() {
            action = lock::action_at(menu, &self.system, w, h, x, y);
        } else if self.password.is_some() && lock::submit_at(w, h, x, y) {
            self.key(true, false, false, None);
        } else {
            let (cx, cy, r) = lock::avatar_circle(w, h);
            if (x - cx).hypot(y - cy) <= r {
                self.password.get_or_insert_with(String::new);
            }
        }
        self.paint();
        action
    }

    /// `ch` is the typed character for printable keys.
    pub fn key(&mut self, enter: bool, backspace: bool, escape: bool, ch: Option<char>) {
        if self.pending.is_some() {
            return;
        }
        self.status.clear();
        if escape && self.menu.take().is_some() {
            // Escape closes an open menu first.
        } else if escape {
            self.password = None;
        } else {
            let password = self.password.get_or_insert_with(String::new);
            if backspace {
                password.pop();
            } else if enter && !password.is_empty() {
                let (user, secret) = (self.user.clone(), std::mem::take(password));
                let (sender, receiver) = mpsc::channel();
                // PAM delays failures, so never block the compositor on it.
                thread::spawn(move || sender.send(authenticate(&user, &secret)));
                self.pending = Some(receiver);
                self.status = tr("正在验证…").into();
            } else if let Some(ch) = ch.filter(|c| !c.is_control()) {
                password.push(ch);
            }
        }
        self.paint();
    }

    /// Returns true once the password has been accepted.
    pub fn poll(&mut self) -> bool {
        let Some(result) = self.pending.as_ref().map(|r| r.try_recv()) else {
            return false;
        };
        match result {
            Ok(true) => true,
            Err(mpsc::TryRecvError::Empty) => false,
            _ => {
                self.pending = None;
                self.status = tr("密码错误").into();
                self.paint();
                false
            }
        }
    }

    pub fn waiting(&self) -> bool {
        self.pending.is_some()
    }
}
