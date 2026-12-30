//! Which link the taskbar's network icon should show, read from sysfs/procfs.

use jiuxiao_ui::NetworkStatus;
use std::{fs, path::Path};

struct Link {
    name: String,
    wireless: bool,
}

/// The connection carrying traffic: the default route's interface when it is a
/// physical one, otherwise (no route yet, or a VPN) a cable before Wi-Fi.
pub fn status() -> NetworkStatus {
    let links = connected_links(Path::new("/sys/class/net"));
    let route = fs::read_to_string("/proc/net/route").unwrap_or_default();
    let wireless = fs::read_to_string("/proc/net/wireless").unwrap_or_default();
    pick(&links, default_interface(&route), &wireless)
}

/// Physical Ethernet and Wi-Fi interfaces that are up.
fn connected_links(root: &Path) -> Vec<Link> {
    let Ok(entries) = fs::read_dir(root) else {
        return Vec::new();
    };
    entries
        .flatten()
        .filter_map(|entry| {
            let path = entry.path();
            let read = |file: &str| fs::read_to_string(path.join(file)).unwrap_or_default();
            // Bridges, tunnels and loopback have no backing device.
            if !path.join("device").exists() || read("type").trim() != "1" || read("carrier").trim() != "1" {
                return None;
            }
            Some(Link {
                name: entry.file_name().to_string_lossy().into_owned(),
                wireless: path.join("wireless").exists() || path.join("phy80211").exists(),
            })
        })
        .collect()
}

/// Interface of the IPv4 default route with the lowest metric.
fn default_interface(route: &str) -> Option<&str> {
    route
        .lines()
        .skip(1)
        .filter_map(|line| {
            let field: Vec<&str> = line.split_whitespace().collect();
            (field.len() > 7 && field[1] == "00000000" && field[7] == "00000000")
                .then(|| (field[6].parse::<u32>().unwrap_or(u32::MAX), field[0]))
        })
        .min_by_key(|(metric, _)| *metric)
        .map(|(_, name)| name)
}

/// Signal bars (1 to 3) from the link quality in /proc/net/wireless, which is
/// out of 70. Drivers that report nothing show full bars.
fn signal_level(wireless: &str, name: &str) -> u8 {
    let quality = wireless.lines().find_map(|line| {
        let (interface, rest) = line.split_once(':')?;
        if interface.trim() != name {
            return None;
        }
        rest.split_whitespace().nth(1)?.trim_end_matches('.').parse::<f32>().ok()
    });
    match quality.map(|quality| quality / 70.0) {
        Some(strength) if strength < 0.4 => 1,
        Some(strength) if strength < 0.66 => 2,
        _ => 3,
    }
}

fn pick(links: &[Link], default: Option<&str>, wireless: &str) -> NetworkStatus {
    let link = links
        .iter()
        .find(|link| Some(link.name.as_str()) == default)
        .or_else(|| links.iter().find(|link| !link.wireless))
        .or_else(|| links.first());
    match link {
        None => NetworkStatus::Offline,
        Some(link) if link.wireless => NetworkStatus::Wifi(signal_level(wireless, &link.name)),
        Some(_) => NetworkStatus::Wired,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn link(name: &str, wireless: bool) -> Link {
        Link { name: name.into(), wireless }
    }

    #[test]
    fn default_route_decides_between_cable_and_wifi() {
        let links = [link("enp3s0", false), link("wlan0", true)];
        let route = "Iface\tDestination\tGateway\tFlags\tRefCnt\tUse\tMetric\tMask\n\
            enp3s0\t00000000\t0101A8C0\t0003\t0\t0\t600\t00000000\n\
            wlan0\t00000000\t0101A8C0\t0003\t0\t0\t100\t00000000\n";
        let wireless = " wlan0: 0000   30.  -80.  -256        0      0      0\n";
        assert_eq!(pick(&links, default_interface(route), wireless), NetworkStatus::Wifi(2));
        assert_eq!(pick(&links, None, wireless), NetworkStatus::Wired);
        assert_eq!(pick(&links, Some("tun0"), wireless), NetworkStatus::Wired);
        assert_eq!(pick(&[], None, ""), NetworkStatus::Offline);
    }

    #[test]
    fn quality_maps_to_bars() {
        for (quality, bars) in [(10, 1), (35, 2), (60, 3)] {
            let text = format!("wlan0: 0000 {quality}. -60. -256 0");
            assert_eq!(signal_level(&text, "wlan0"), bars);
        }
        assert_eq!(signal_level("", "wlan0"), 3);
    }
}
