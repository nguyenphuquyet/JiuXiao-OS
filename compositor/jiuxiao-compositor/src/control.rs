//! Volume, brightness and radio state, polled off the compositor thread
//! because wpctl and nmcli are external processes.
use jiuxiao_ui::ControlState;
use std::{fs, process::Command, sync::{Mutex, Once}, thread, time::Duration};

static STATE: Mutex<Option<ControlState>> = Mutex::new(None);
static START: Once = Once::new();

pub fn latest() -> Option<ControlState> {
    START.call_once(|| {
        thread::spawn(|| loop {
            let state = read();
            if let Ok(mut slot) = STATE.lock() { *slot = Some(state); }
            thread::sleep(Duration::from_secs(1));
        });
    });
    STATE.lock().ok().and_then(|slot| *slot)
}

fn output(program: &str, args: &[&str]) -> String {
    Command::new(program).args(args).env("LC_ALL", "C").output()
        .map(|out| String::from_utf8_lossy(&out.stdout).into_owned()).unwrap_or_default()
}

fn read() -> ControlState {
    let volume = output("wpctl", &["get-volume", "@DEFAULT_AUDIO_SINK@"]);
    let level = volume.split_whitespace().nth(1).and_then(|v| v.parse::<f32>().ok()).unwrap_or(0.0);
    let number = |path: std::path::PathBuf| fs::read_to_string(path).ok()?.trim().parse::<u32>().ok();
    let brightness = fs::read_dir("/sys/class/backlight").ok()
        .and_then(|mut dirs| dirs.next()?.ok())
        .and_then(|dir| Some(number(dir.path().join("brightness"))? * 100 / number(dir.path().join("max_brightness"))?.max(1)))
        .unwrap_or(100);
    // (present, any unblocked) for one rfkill type.
    let radios: Vec<(String, bool)> = fs::read_dir("/sys/class/rfkill").into_iter().flatten().flatten()
        .map(|entry| {
            let read = |file: &str| fs::read_to_string(entry.path().join(file)).unwrap_or_default().trim().to_owned();
            (read("type"), read("soft") == "0" && read("hard") != "1")
        })
        .collect();
    let on = |kind: &str| radios.iter().any(|(k, on)| k == kind && *on);
    ControlState {
        volume: (level * 100.0).round().clamp(0.0, 100.0) as u8,
        muted: volume.contains("MUTED"),
        brightness: brightness.min(100) as u8,
        wlan: output("nmcli", &["radio", "wifi"]).trim() == "enabled",
        bluetooth: on("bluetooth"),
        airplane: !radios.is_empty() && radios.iter().all(|(_, on)| !on),
    }
}
