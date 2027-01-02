//! `org.freedesktop.impl.portal.FileChooser`: other applications ask
//! xdg-desktop-portal for a file, and this opens the File Manager as a dialog.

use std::{
    collections::HashMap,
    ffi::OsString,
    os::unix::ffi::{OsStrExt, OsStringExt},
    path::{Path, PathBuf},
    process::{Command, Stdio},
};

use zbus::{
    interface,
    zvariant::{ObjectPath, OwnedValue, Value},
    ObjectServer,
};

type Options = HashMap<String, OwnedValue>;
type Results = HashMap<&'static str, Value<'static>>;
/// Label and `(0, glob)` or `(1, mime type)` rules.
type Filter = (String, Vec<(u32, String)>);

const OK: u32 = 0;
const CANCELLED: u32 = 1;
const FAILED: u32 = 2;

fn get<T: TryFrom<OwnedValue>>(options: &Options, key: &str) -> Option<T> {
    options.get(key)?.try_clone().ok()?.try_into().ok()
}

/// Paths arrive as NUL-terminated byte strings.
fn path_from(mut bytes: Vec<u8>) -> PathBuf {
    if bytes.last() == Some(&0) {
        bytes.pop();
    }
    PathBuf::from(OsString::from_vec(bytes))
}

fn file_uri(path: &Path) -> String {
    let mut uri = String::from("file://");
    for &byte in path.as_os_str().as_bytes() {
        if byte.is_ascii_alphanumeric() || b"/-_.~".contains(&byte) {
            uri.push(byte as char);
        } else {
            uri.push_str(&format!("%{byte:02X}"));
        }
    }
    uri
}

/// Globs for a filter; MIME types are looked up in the shared MIME database.
fn globs(filter: &Filter, database: &str) -> String {
    let mut found = Vec::new();
    for (kind, rule) in &filter.1 {
        if *kind == 0 {
            found.push(rule.clone());
            continue;
        }
        let prefix = rule.strip_suffix('*');
        for line in database.lines().filter(|l| !l.starts_with('#')) {
            if let Some((mime, glob)) = line.split_once(':') {
                if mime == rule || prefix.is_some_and(|p| mime.starts_with(p)) {
                    found.push(glob.to_string());
                }
            }
        }
    }
    if found.is_empty() {
        found.push("*".into());
    }
    found.join(";")
}

/// The File Manager arguments for one request.
fn arguments(mode: &str, title: &str, options: &Options, database: &str) -> Vec<OsString> {
    let mut args: Vec<OsString> = ["--pick", mode, "--title", title].map(OsString::from).into();
    let mut push = |flag: &str, value: OsString| args.extend([flag.into(), value]);
    if let Some(label) = get::<String>(options, "accept_label") {
        push("--accept", label.into());
    }
    let file = get::<Vec<u8>>(options, "current_file").map(path_from);
    let folder = get::<Vec<u8>>(options, "current_folder")
        .map(path_from)
        .or_else(|| Some(file.as_ref()?.parent()?.to_path_buf()));
    if let Some(folder) = folder {
        push("--folder", folder.into());
    }
    if let Some(name) = get::<String>(options, "current_name")
        .map(OsString::from)
        .or_else(|| Some(file.as_ref()?.file_name()?.to_os_string()))
    {
        push("--name", name);
    }
    let filters: Vec<Filter> = get(options, "filters").unwrap_or_default();
    for filter in &filters {
        args.extend(["--filter".into(), filter.0.clone().into(), globs(filter, database).into()]);
    }
    if let Some((label, _)) = get::<Filter>(options, "current_filter") {
        if let Some(index) = filters.iter().position(|f| f.0 == label) {
            args.extend(["--current-filter".into(), index.to_string().into()]);
        }
    }
    for (key, flag) in [("directory", "--directory"), ("multiple", "--multiple")] {
        if get::<bool>(options, key) == Some(true) {
            args.push(flag.into());
        }
    }
    args
}

/// Lets the caller close a dialog that is still open.
struct Request {
    pid: u32,
}

#[interface(name = "org.freedesktop.impl.portal.Request")]
impl Request {
    fn close(&self) {
        // SAFETY: plain signal to the dialog process started below.
        unsafe { libc::kill(self.pid as i32, libc::SIGTERM) };
    }
}

/// Run the dialog; returns the chosen filter and paths, or a response code.
async fn run(server: &ObjectServer, handle: &ObjectPath<'_>, args: Vec<OsString>) -> Result<(usize, Vec<PathBuf>), u32> {
    let program = std::env::var_os("JIUXIAO_FILE_MANAGER").unwrap_or_else(|| "jiuxiao-file-manager".into());
    let child = Command::new(program).args(args).stdout(Stdio::piped()).spawn().map_err(|error| {
        eprintln!("cannot start the File Manager: {error}");
        FAILED
    })?;
    let _ = server.at(handle, Request { pid: child.id() }).await;
    let output = blocking::unblock(move || child.wait_with_output()).await;
    let _ = server.remove::<Request, _>(handle).await;
    let output = output.map_err(|_| FAILED)?;
    if !output.status.success() {
        return Err(CANCELLED);
    }
    let mut parts = output.stdout.split(|b| *b == 0).filter(|p| !p.is_empty());
    let filter = parts.next().and_then(|p| std::str::from_utf8(p).ok()?.parse().ok()).ok_or(FAILED)?;
    Ok((filter, parts.map(|p| path_from(p.to_vec())).collect()))
}

async fn choose(server: &ObjectServer, handle: ObjectPath<'_>, mode: &str, title: &str, options: Options) -> (u32, Results) {
    let database = std::fs::read_to_string("/usr/share/mime/globs").unwrap_or_default();
    let args = arguments(mode, title, &options, &database);
    match run(server, &handle, args).await {
        Ok((index, paths)) => {
            let mut results = Results::new();
            results.insert("uris", Value::from(paths.iter().map(|p| file_uri(p)).collect::<Vec<_>>()));
            if let Some(filter) = get::<Vec<Filter>>(&options, "filters").and_then(|f| f.into_iter().nth(index)) {
                results.insert("current_filter", Value::from(filter));
            }
            (OK, results)
        }
        Err(code) => (code, Results::new()),
    }
}

struct FileChooser;

#[interface(name = "org.freedesktop.impl.portal.FileChooser")]
impl FileChooser {
    async fn open_file(
        &self,
        #[zbus(object_server)] server: &ObjectServer,
        handle: ObjectPath<'_>,
        _app_id: &str,
        _parent_window: &str,
        title: &str,
        options: Options,
    ) -> (u32, Results) {
        choose(server, handle, "open", title, options).await
    }

    async fn save_file(
        &self,
        #[zbus(object_server)] server: &ObjectServer,
        handle: ObjectPath<'_>,
        _app_id: &str,
        _parent_window: &str,
        title: &str,
        options: Options,
    ) -> (u32, Results) {
        choose(server, handle, "save", title, options).await
    }

    /// Several files are saved into one chosen folder.
    async fn save_files(
        &self,
        #[zbus(object_server)] server: &ObjectServer,
        handle: ObjectPath<'_>,
        _app_id: &str,
        _parent_window: &str,
        title: &str,
        mut options: Options,
    ) -> (u32, Results) {
        let names: Vec<Vec<u8>> = get(&options, "files").unwrap_or_default();
        if let Ok(yes) = OwnedValue::try_from(Value::from(true)) {
            options.insert("directory".into(), yes);
        }
        let database = String::new();
        match run(server, &handle, arguments("open", title, &options, &database)).await {
            Ok((_, folders)) => {
                let Some(folder) = folders.first() else {
                    return (FAILED, Results::new());
                };
                let uris: Vec<String> = names
                    .into_iter()
                    .filter_map(|name| Some(file_uri(&folder.join(path_from(name).file_name()?))))
                    .collect();
                (OK, Results::from([("uris", Value::from(uris))]))
            }
            Err(code) => (code, Results::new()),
        }
    }
}

/// `org.freedesktop.FileManager1`: "Show in folder" in browsers and other apps.
struct FileManager1;

fn open_file_manager(args: Vec<String>) -> zbus::fdo::Result<()> {
    let program = std::env::var_os("JIUXIAO_FILE_MANAGER").unwrap_or_else(|| "jiuxiao-file-manager".into());
    let mut child = Command::new(program)
        .args(args)
        .spawn()
        .map_err(|error| zbus::fdo::Error::Failed(error.to_string()))?;
    // Reap the window when it closes.
    std::thread::spawn(move || child.wait());
    Ok(())
}

fn show(uris: Vec<String>) -> zbus::fdo::Result<()> {
    // Only local files and the trash can be shown.
    let mut args = vec![String::from("--show")];
    args.extend(uris.into_iter().filter(|uri| uri.starts_with("file://") || uri.starts_with("trash:")));
    if args.len() == 1 {
        return Ok(());
    }
    open_file_manager(args)
}

#[interface(name = "org.freedesktop.FileManager1")]
impl FileManager1 {
    fn show_items(&self, uris: Vec<String>, _startup_id: &str) -> zbus::fdo::Result<()> {
        show(uris)
    }

    fn show_item_properties(&self, uris: Vec<String>, _startup_id: &str) -> zbus::fdo::Result<()> {
        show(uris)
    }

    fn show_folders(&self, uris: Vec<String>, _startup_id: &str) -> zbus::fdo::Result<()> {
        for uri in uris.into_iter().filter(|uri| uri.starts_with("file://") || uri.starts_with("trash:")) {
            open_file_manager(vec![uri])?;
        }
        Ok(())
    }
}

fn main() -> zbus::Result<()> {
    if std::env::args().any(|a| a == "--file-manager1") {
        let _connection = zbus::blocking::connection::Builder::session()?
            .serve_at("/org/freedesktop/FileManager1", FileManager1)?
            .name("org.freedesktop.FileManager1")?
            .build()?;
        loop {
            std::thread::park();
        }
    }
    let _connection = zbus::blocking::connection::Builder::session()?
        .serve_at("/org/freedesktop/portal/desktop", FileChooser)?
        .name("org.freedesktop.impl.portal.desktop.jiuxiao")?
        .build()?;
    loop {
        std::thread::park();
    }
}
