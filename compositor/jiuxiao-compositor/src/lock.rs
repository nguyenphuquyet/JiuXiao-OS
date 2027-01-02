//! Built-in lock screen: the compositor hides every client, swallows input
//! and only unlocks after PAM accepts the password.
use std::{ffi::{c_char, c_int, c_void, CString}, path::Path, sync::mpsc, thread, time::Instant};

use chrono::{Datelike, Local, Timelike};
use jiuxiao_core::{account, i18n::{tr, trf}};
use jiuxiao_ui::{
    components::lock::{self, LockStatus},
    themes::{parse_hex, resolve, Palette, ThemeMode},
    tokens::harmony::BRAND,
    typography::Fonts,
    window::RectF,
};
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

fn inside(r: RectF, x: f32, y: f32) -> bool {
    x >= r.x && x < r.right() && y >= r.y && y < r.bottom()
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

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum PowerChoice {
    Sleep,
    Reboot,
    PowerOff,
}

const CHOICES: [PowerChoice; 3] = [PowerChoice::Sleep, PowerChoice::Reboot, PowerChoice::PowerOff];
const FADE_SECONDS: f32 = 0.25;

pub struct LockScreen {
    power_open: bool,
    power_hover: Option<usize>,
    opened: Instant,
    /// A full-opacity frame has been painted.
    faded_in: bool,
    user: String,
    name: String,
    avatar: Option<Pixmap>,
    password: Option<String>,
    /// The last password was rejected.
    failed: bool,
    /// When the running password check began, and the last repaint.
    checking_since: Instant,
    painted: Instant,
    palette: Palette,
    reduce_motion: bool,
    pending: Option<mpsc::Receiver<bool>>,
    fonts: Fonts,
    pub buffer: Option<Pixmap>,
    size: (i32, i32),
    minute: u32,
    clock_12h: bool,
}

impl LockScreen {
    pub fn new() -> Self {
        let account = account::load();
        let config = jiuxiao_core::config::load_or_default(&jiuxiao_core::default_config_path()).0;
        let appearance = &config.appearance;
        Self {
            power_open: false,
            power_hover: None,
            opened: Instant::now(),
            faded_in: false,
            user: account.user,
            name: account.display_name,
            avatar: Pixmap::load_png(account::avatar_path()).ok(),
            password: None,
            failed: false,
            checking_since: Instant::now(),
            painted: Instant::now(),
            // Always dark: the text sits on a scrim over the wallpaper.
            palette: resolve(ThemeMode::Dark, true, appearance.high_contrast,
                parse_hex(&appearance.accent, BRAND)),
            reduce_motion: appearance.reduce_motion,
            pending: None,
            fonts: Fonts::new(),
            buffer: None,
            size: (0, 0),
            minute: 60,
            clock_12h: config.session.clock_12h,
        }
    }

    /// Forget the surface of a lost GL context; `prepare` repaints it.
    pub fn reset_gpu_resources(&mut self) {
        self.buffer = None;
        self.size = (0, 0);
    }

    /// Repaint when the output size or the clock changed, or the spinner moves.
    pub fn prepare(&mut self, width: i32, height: i32) {
        let spinning = self.pending.is_some()
            && !self.reduce_motion
            && self.painted.elapsed().as_millis() >= 50;
        if spinning || !self.faded_in || self.size != (width, height) || self.minute != Local::now().minute() {
            self.size = (width, height);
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
        self.painted = Instant::now();
        let (status, message) = if self.pending.is_some() {
            let turns = if self.reduce_motion { 0.0 } else { self.checking_since.elapsed().as_secs_f32() };
            (LockStatus::Checking(turns.fract()), tr("正在验证…"))
        } else if self.failed {
            (LockStatus::Failed, tr("密码错误"))
        } else {
            (LockStatus::Idle, "")
        };
        let fade = if self.reduce_motion {
            1.0
        } else {
            (self.opened.elapsed().as_secs_f32() / FADE_SECONDS).min(1.0)
        };
        self.faded_in = fade >= 1.0;
        let view = lock::LockView {
            power_open: self.power_open,
            power_hover: self.power_hover,
            power_labels: [tr("睡眠"), tr("重启"), tr("关机")],
            fade,
            time: &format!("{:02}:{:02}", hour, now.minute()),
            date: &date,
            name: &self.name,
            avatar: self.avatar.as_ref(),
            password_len: self.password.as_ref().map(|p| p.chars().count()),
            status,
            placeholder: tr("输入密码"),
            message,
        };
        self.buffer = lock::render(&view, &self.palette, self.size.0, self.size.1, &self.fonts);
    }

    pub fn animating(&self) -> bool {
        !self.faded_in
    }

    pub fn toggle_power_menu(&mut self) {
        self.power_open = !self.power_open;
        self.power_hover = None;
        self.paint();
    }

    pub fn motion(&mut self, x: f64, y: f64) {
        if !self.power_open {
            return;
        }
        let hover = lock::power_menu().1.iter().position(|r| inside(*r, x as f32, y as f32));
        if hover != self.power_hover {
            self.power_hover = hover;
            self.paint();
        }
    }

    /// Returns a power request; the caller runs it. Power controls work even
    /// while a password is being checked and never touch the password.
    pub fn click(&mut self, x: f64, y: f64) -> Option<PowerChoice> {
        let (px, py) = (x as f32, y as f32);
        if inside(lock::power_button(), px, py) {
            self.toggle_power_menu();
            return None;
        }
        if self.power_open {
            let (_, rows) = lock::power_menu();
            let choice = rows.iter().position(|r| inside(*r, px, py)).map(|i| CHOICES[i]);
            // A press outside only closes the menu.
            if choice.is_some() || !inside(lock::power_menu().0, px, py) {
                self.toggle_power_menu();
            }
            return choice;
        }
        if self.pending.is_some() {
            return None;
        }
        let layout = lock::layout(self.size.0, self.size.1);
        let (x, y) = (x as f32, y as f32);
        let (cx, cy, r) = layout.avatar;
        let b = layout.submit;
        if (x - cx).hypot(y - cy) <= r {
            self.password.get_or_insert_with(String::new);
            self.paint();
        } else if self.password.is_some()
            && x >= b.x && x < b.x + b.width && y >= b.y && y < b.y + b.height
        {
            self.submit();
            self.paint();
        }
        None
    }

    /// Tab opens the power menu; while it is open it owns the keyboard.
    /// `step` is -1 or 1 for the Up and Down keys.
    pub fn power_key(&mut self, tab: bool, step: i32, enter: bool, escape: bool)
        -> (bool, Option<PowerChoice>) {
        if tab || (self.power_open && escape) {
            self.toggle_power_menu();
            return (true, None);
        }
        if !self.power_open {
            return (false, None);
        }
        let mut choice = None;
        if step != 0 {
            let from = self.power_hover.map_or(if step > 0 { -1 } else { 0 }, |i| i as i32);
            self.power_hover = Some((from + step).rem_euclid(3) as usize);
        } else if enter {
            choice = self.power_hover.map(|i| CHOICES[i]);
            if choice.is_some() {
                self.power_open = false;
            }
        }
        self.paint();
        (true, choice)
    }

    /// `ch` is the typed character for printable keys.
    pub fn key(&mut self, enter: bool, backspace: bool, escape: bool, ch: Option<char>) {
        if self.pending.is_some() {
            return;
        }
        self.failed = false;
        if escape {
            self.password = None;
        } else {
            let password = self.password.get_or_insert_with(String::new);
            if backspace {
                password.pop();
            } else if enter {
                self.submit();
            } else if let Some(ch) = ch.filter(|c| !c.is_control()) {
                password.push(ch);
            }
        }
        self.paint();
    }

    /// Check a non-empty password. PAM delays failures, so it runs on its own
    /// thread and never blocks the compositor.
    fn submit(&mut self) {
        let Some(password) = self.password.as_mut().filter(|p| !p.is_empty()) else {
            return;
        };
        let (user, secret) = (self.user.clone(), std::mem::take(password));
        let (sender, receiver) = mpsc::channel();
        thread::spawn(move || sender.send(authenticate(&user, &secret)));
        self.pending = Some(receiver);
        self.failed = false;
        self.checking_since = Instant::now();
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
                self.failed = true;
                self.paint();
                false
            }
        }
    }

    pub fn waiting(&self) -> bool {
        self.pending.is_some()
    }
}
