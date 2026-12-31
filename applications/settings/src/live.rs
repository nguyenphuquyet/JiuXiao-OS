//! Pages backed by host tools. Every row reflects what the tool reports.
use std::{io::Write, process::{Command, Stdio}};

use jiuxiao_core::i18n::tr;
use jiuxiao_core::apps::ApplicationCatalog;
use jiuxiao_ui::{
    components::settings::{AppItem, LiveRow, Removal, SettingsPage as Page},
    controls::IconCache,
    typography::Fonts,
};

pub fn run(cmd: &[String], input: &str) -> Result<String, String> {
    let (program, args) = cmd.split_first().ok_or("empty command")?;
    let mut child = Command::new(program)
        .args(args)
        .env("LC_ALL", "C.UTF-8")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("{program}: {e}"))?;
    if let Some(mut stdin) = child.stdin.take() {
        let _ = stdin.write_all(input.as_bytes());
    }
    let out = child.wait_with_output().map_err(|e| e.to_string())?;
    if out.status.success() {
        Ok(String::from_utf8_lossy(&out.stdout).trim().to_string())
    } else {
        Err(String::from_utf8_lossy(&out.stderr).trim().to_string())
    }
}

fn words(cmd: &[&str]) -> Vec<String> {
    cmd.iter().map(|s| s.to_string()).collect()
}

fn get(cmd: &[&str]) -> Option<String> {
    run(&words(cmd), "").ok()
}

fn row(label: impl Into<String>, value: impl Into<String>, cmd: &[&str]) -> LiveRow {
    LiveRow { label: label.into(), value: value.into(), on: None, cmd: words(cmd) }
}

fn toggle(label: &str, on: bool, cmd: &[&str]) -> LiveRow {
    LiveRow { on: Some(on), ..row(label, "", cmd) }
}

fn missing(tool: &str) -> Vec<Vec<LiveRow>> {
    vec![vec![row(tr("服务不可用"), tool, &[])]]
}

/// `Device <address> <name>` lines from bluetoothctl.
fn devices(list: &str) -> impl Iterator<Item = (String, String)> + '_ {
    list.lines().filter_map(|line| {
        let (mac, name) = line.strip_prefix("Device ")?.split_once(' ')?;
        Some((mac.to_string(), name.to_string()))
    })
}

/// Discover for a few seconds and return the devices not yet paired.
pub fn scan_bluetooth() -> Result<Vec<(String, String)>, String> {
    // Exit status varies between BlueZ versions when the timeout ends a scan.
    let _ = run(&words(&["bluetoothctl", "--timeout", "8", "scan", "on"]), "");
    let paired = run(&words(&["bluetoothctl", "devices", "Paired"]), "")?;
    let paired: Vec<String> = devices(&paired).map(|(mac, _)| mac).collect();
    let all = run(&words(&["bluetoothctl", "devices"]), "")?;
    Ok(devices(&all)
        // Nameless devices are listed with their address as the name.
        .filter(|(mac, name)| !paired.contains(mac) && *name != mac.replace(':', "-"))
        .collect())
}

/// Pair, trust and connect. Discovery stays on so BlueZ keeps the device.
/// Devices that require typing a passkey are not supported.
pub fn pair_bluetooth(mac: &str) -> Result<(), String> {
    let script = "bluetoothctl --timeout 25 scan on >/dev/null 2>&1 & s=$!; sleep 2
bluetoothctl --agent NoInputNoOutput --timeout 20 pair \"$1\"
kill $s 2>/dev/null
if ! bluetoothctl info \"$1\" | grep -q 'Paired: yes'; then echo 'pairing failed' >&2; exit 1; fi
bluetoothctl trust \"$1\"
bluetoothctl --timeout 10 connect \"$1\"
exit 0";
    run(&words(&["sh", "-c", script, "sh", mac]), "").map(|_| ())
}

/// Create a profile for a network that does not broadcast its name, then join.
/// The password goes through stdin so it never shows up in `ps`.
pub fn connect_hidden(ssid: &str, key_mgmt: &str, password: &str) -> Result<(), String> {
    let script = "u=$(nmcli connection add type wifi ifname '*' con-name \"$1\" ssid \"$1\" 802-11-wireless.hidden yes ${2:+wifi-sec.key-mgmt \"$2\"} | grep -oE '[0-9a-f]{8}(-[0-9a-f]{4}){3}-[0-9a-f]{12}') || exit 1
if [ -n \"$2\" ]; then nmcli connection up uuid \"$u\" passwd-file /dev/stdin; else nmcli connection up uuid \"$u\"; fi || { nmcli connection delete uuid \"$u\" >/dev/null; exit 1; }";
    let secret = format!("802-11-wireless-security.psk:{password}\n");
    run(&words(&["sh", "-c", script, "sh", ssid, key_mgmt]), &secret).map(|_| ())
}

/// Packages the desktop cannot work without. pacman itself also refuses to
/// remove anything another package depends on.
const PROTECTED: [&str; 17] = [
    "base", "bash", "coreutils", "systemd", "pacman", "sudo", "polkit", "shadow", "util-linux",
    "linux", "mesa", "glib2", "networkmanager", "bluez", "pipewire", "wireplumber", "flatpak",
];

fn removal(id: &str, path: &str, package: Option<&str>) -> Removal {
    let home = std::env::var("HOME").unwrap_or_default();
    let in_home = !home.is_empty() && std::path::Path::new(path).starts_with(&home);
    if id.starts_with("org.jiuxiao.") {
        Removal::System
    } else if path.contains("/flatpak/") {
        let id = std::path::Path::new(path).file_stem().unwrap_or_default().to_string_lossy().into_owned();
        Removal::Flatpak { id, user: in_home }
    } else if let Some(name) = package {
        if name.starts_with("jiuxiao") || PROTECTED.contains(&name) {
            Removal::System
        } else {
            Removal::Package(name.to_string())
        }
    } else if in_home {
        Removal::Entry
    } else {
        Removal::System
    }
}

/// Slow (package manager): call off the UI thread.
pub fn uninstall(removal: &Removal, path: &str, password: &str) -> Result<(), String> {
    let cmd = match removal {
        Removal::System => return Err(tr("系统应用，无法卸载").into()),
        Removal::Entry => return std::fs::remove_file(path).map_err(|e| e.to_string()),
        Removal::Package(name) => words(&["sudo", "-S", "-k", "-p", "", "--", "pacman", "-R", "--noconfirm", "--", name]),
        Removal::Flatpak { id, user: true } => words(&["flatpak", "uninstall", "-y", "--user", id]),
        Removal::Flatpak { id, user: false } => words(&["sudo", "-S", "-k", "-p", "", "--", "flatpak", "uninstall", "-y", "--system", id]),
    };
    let input = if removal.needs_password() { format!("{password}\n") } else { String::new() };
    run(&cmd, &input).map(|_| ())
}

/// Visible applications with icons, versioned by their owning package.
pub fn apps() -> Vec<AppItem> {
    let catalog = ApplicationCatalog::discover();
    let entries: Vec<_> = catalog.entries().iter().filter(|e| e.is_visible(Some("JiuXiao"))).collect();
    // One pacman call for all files: "<path> is owned by <name> <version>".
    let mut query = words(&["pacman", "-Qo", "--"]);
    query.extend(entries.iter().map(|e| e.path.display().to_string()));
    let owners = Command::new(&query[0]).args(&query[1..]).env("LC_ALL", "C.UTF-8").output()
        .map(|o| String::from_utf8_lossy(&o.stdout).into_owned()).unwrap_or_default();
    let mut icons = IconCache::new(jiuxiao_core::data_dirs());
    let fonts = Fonts::new();
    let mut apps: Vec<AppItem> = entries.iter().map(|entry| {
        let path = entry.path.display().to_string();
        let owner = owners.lines()
            .find_map(|line| line.strip_prefix(&path)?.strip_prefix(" is owned by ")?.split_once(' '));
        let removal = removal(&entry.id, &path, owner.map(|(name, _)| name));
        let version = owner.map(|(_, version)| version)
            .map(|v| v.rsplit_once('-').map_or(v, |(v, _)| v).to_string())
            .or_else(|| entry.id.starts_with("org.jiuxiao.").then(|| env!("CARGO_PKG_VERSION").to_string()))
            .unwrap_or_default();
        let icon = icons.get(entry.icon.as_deref(), &entry.name, 28, &fonts).as_ref().clone();
        AppItem { name: entry.name.clone(), version, path, icon, removal }
    }).collect();
    apps.sort_by_key(|a| a.name.to_lowercase());
    apps
}

pub fn cards(page: Page) -> Vec<Vec<LiveRow>> {
    match page {
        Page::Wlan => {
            let Some(radio) = get(&["nmcli", "radio", "wifi"]) else { return missing("NetworkManager") };
            let on = radio == "enabled";
            let mut cards = vec![vec![toggle("WLAN", on, &["nmcli", "radio", "wifi", if on { "off" } else { "on" }])]];
            if on {
                let list = get(&["nmcli", "-t", "-f", "IN-USE,SIGNAL,SSID", "device", "wifi", "list"]).unwrap_or_default();
                let mut seen = Vec::new();
                cards.push(list.lines().filter_map(|line| {
                    let mut f = line.splitn(3, ':');
                    let (used, signal) = (f.next()?, f.next()?);
                    let ssid = f.next()?.replace("\\:", ":");
                    if ssid.is_empty() || seen.contains(&ssid) {
                        return None;
                    }
                    seen.push(ssid.clone());
                    let state = if used == "*" { tr("已连接").to_string() } else { format!("{signal}%") };
                    Some(row(ssid.clone(), state, &["nmcli", "--ask", "device", "wifi", "connect", &ssid]))
                }).take(12).collect());
            }
            cards
        }
        Page::Network => {
            let Some(list) = get(&["nmcli", "-t", "-f", "DEVICE,TYPE,CONNECTION", "device"]) else { return missing("NetworkManager") };
            list.lines().filter_map(|line| {
                let mut f = line.splitn(3, ':');
                let (device, kind, con) = (f.next()?, f.next()?, f.next()?);
                if kind != "ethernet" {
                    return None;
                }
                if con.is_empty() {
                    return Some(vec![row(device, tr("未连接"), &["nmcli", "device", "connect", device])]);
                }
                let auto = get(&["nmcli", "-g", "ipv4.method", "connection", "show", con]).as_deref() == Some("auto");
                let address = get(&["nmcli", "-g", "IP4.ADDRESS", "device", "show", device]).unwrap_or_default();
                let mut dhcp = row(tr("自动获取IP地址"), if auto { "✓" } else { "" }, &[]);
                dhcp.cmd = words(&["sh", "-c",
                    "nmcli connection modify \"$1\" ipv4.method auto ipv4.addresses '' ipv4.gateway '' && nmcli connection up \"$1\"",
                    "sh", con]);
                Some(vec![row(device, address, &[]), dhcp])
            }).collect()
        }
        Page::Bluetooth => {
            let Some(show) = get(&["bluetoothctl", "--timeout", "2", "show"]).filter(|s| s.contains("Powered:")) else { return missing("BlueZ") };
            let on = show.contains("Powered: yes");
            let mut cards = vec![vec![toggle(tr("蓝牙"), on, &["bluetoothctl", "power", if on { "off" } else { "on" }])]];
            if on {
                let list = get(&["bluetoothctl", "devices", "Paired"]).unwrap_or_default();
                cards.push(list.lines().filter_map(|line| {
                    let (mac, name) = line.strip_prefix("Device ")?.split_once(' ')?;
                    Some(row(name, tr("连接"), &["bluetoothctl", "connect", mac]))
                }).collect());
            }
            cards
        }
        Page::Distributed => match get(&["kdeconnect-cli", "-a", "--name-only"]) {
            Some(list) => vec![list.lines().map(|name| row(name, tr("已连接"), &[])).collect()],
            None => missing("KDE Connect"),
        },
        Page::Display => match get(&["brightnessctl", "-m", "--class=backlight"]) {
            Some(text) => vec![vec![
                row(tr("亮度调节"), text.split(',').nth(3).unwrap_or(""), &[]),
                row("+10%", "", &["brightnessctl", "--class=backlight", "set", "+10%"]),
                row("−10%", "", &["brightnessctl", "--class=backlight", "--min-value=1", "set", "10%-"]),
            ]],
            None => Vec::new(),
        },
        Page::Sound => [("sinks", "sink"), ("sources", "source")].iter().filter_map(|(list, one)| {
            let default = get(&["pactl", &format!("get-default-{one}")])?;
            let devices = get(&["pactl", "list", "short", list])?;
            Some(devices.lines().filter_map(|l| l.split('\t').nth(1))
                .filter(|name| !name.ends_with(".monitor"))
                .map(|name| row(name, if name == default { "✓" } else { "" }, &["pactl", &format!("set-default-{one}"), name]))
                .collect())
        }).collect(),
        Page::Language => {
            let Some(ntp) = get(&["timedatectl", "show", "-p", "NTP", "--value"]) else { return Vec::new() };
            let on = ntp == "yes";
            let zone = get(&["timedatectl", "show", "-p", "Timezone", "--value"]).unwrap_or_default();
            let zones = ["Asia/Ho_Chi_Minh", "Asia/Shanghai", "Asia/Tokyo", "Europe/London", "America/New_York", "UTC"];
            vec![
                vec![toggle(tr("自动设置时间"), on, &["timedatectl", "set-ntp", if on { "false" } else { "true" }])],
                zones.iter().map(|z| row(*z, if *z == zone { "✓" } else { "" }, &["timedatectl", "set-timezone", z])).collect(),
            ]
        }
        Page::Battery => match (get(&["powerprofilesctl", "get"]), get(&["powerprofilesctl", "list"])) {
            (Some(current), Some(list)) => vec![["performance", "balanced", "power-saver"].iter()
                .filter(|p| list.contains(**p))
                .map(|p| row(*p, if *p == current { "✓" } else { "" }, &["powerprofilesctl", "set", p]))
                .collect()],
            _ => Vec::new(),
        },
        Page::Permissions => match get(&["flatpak", "list", "--app", "--columns=application"]) {
            Some(list) => vec![list.lines().map(|id| row(id, tr("重置权限"), &["flatpak", "permission-reset", id])).collect()],
            None => missing("Flatpak"),
        },
        Page::Update => vec![vec![
            row(tr("检查更新"), "", &["checkupdates"]),
            row(tr("安装更新"), "", &["sh", "-c", "foot -e sudo pacman -Syu >/dev/null 2>&1 &"]),
        ]],
        _ => Vec::new(),
    }
}
