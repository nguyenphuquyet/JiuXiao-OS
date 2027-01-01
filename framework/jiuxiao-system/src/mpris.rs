//! Media players, read and controlled over MPRIS.

use std::collections::HashMap;

use zbus::{blocking::{Connection, Proxy}, zvariant::{OwnedValue, Value}};

const PREFIX: &str = "org.mpris.MediaPlayer2.";
const PATH: &str = "/org/mpris/MediaPlayer2";
const PLAYER: &str = "org.mpris.MediaPlayer2.Player";

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Playing {
    /// Bus name, used to send commands back.
    pub bus: String,
    pub title: String,
    pub artist: String,
    pub playing: bool,
    /// Seconds; zero when the player does not say.
    pub position: u32,
    pub length: u32,
}

#[derive(Debug, Clone, Copy)]
pub enum Command {
    Previous,
    PlayPause,
    Next,
}

fn text(value: Option<&OwnedValue>) -> String {
    let Some(value) = value else { return String::new() };
    match &**value {
        Value::Str(s) => s.to_string(),
        Value::Array(items) => items.iter()
            .filter_map(|v| match v { Value::Str(s) => Some(s.to_string()), _ => None })
            .collect::<Vec<_>>()
            .join(", "),
        _ => String::new(),
    }
}

fn seconds(micros: i64) -> u32 {
    (micros.max(0) / 1_000_000).min(u32::MAX as i64) as u32
}

fn read(connection: &Connection, bus: &str) -> zbus::Result<Playing> {
    let proxy: Proxy = zbus::blocking::proxy::Builder::new(connection)
        .destination(bus.to_string())?
        .path(PATH)?
        .interface(PLAYER)?
        .cache_properties(zbus::proxy::CacheProperties::No)
        .build()?;
    let status: String = proxy.get_property("PlaybackStatus")?;
    let meta: HashMap<String, OwnedValue> = proxy.get_property("Metadata").unwrap_or_default();
    let length = meta.get("mpris:length").map_or(0, |v| match &**v {
        Value::I64(n) => *n,
        Value::U64(n) => (*n).min(i64::MAX as u64) as i64,
        _ => 0,
    });
    Ok(Playing {
        bus: bus.to_string(),
        title: text(meta.get("xesam:title")),
        artist: text(meta.get("xesam:artist")),
        playing: status == "Playing",
        position: seconds(proxy.get_property("Position").unwrap_or(0)),
        length: seconds(length),
    })
}

/// The player that is playing, else the first one found.
pub fn current(connection: &Connection) -> Option<Playing> {
    let dbus = zbus::blocking::fdo::DBusProxy::new(connection).ok()?;
    let mut names: Vec<String> = dbus.list_names().ok()?.into_iter()
        .map(|n| n.to_string())
        .filter(|n| n.starts_with(PREFIX))
        .collect();
    names.sort();
    let players: Vec<Playing> = names.iter().filter_map(|n| read(connection, n).ok()).collect();
    players.iter().find(|p| p.playing).or_else(|| players.first()).cloned()
}

pub fn send(connection: &Connection, bus: &str, command: Command) -> zbus::Result<()> {
    let method = match command {
        Command::Previous => "Previous",
        Command::PlayPause => "PlayPause",
        Command::Next => "Next",
    };
    connection.call_method(Some(bus), PATH, Some(PLAYER), method, &())?;
    Ok(())
}
