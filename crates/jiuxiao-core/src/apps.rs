//! XDG Desktop Entry parsing, application discovery, search, and icon lookup.
//!
//! Discovery is data-driven: taskbars and launchers consume the catalog rather
//! than a hard-coded application list. Launch plans are argument vectors and
//! never pass through a shell.

use std::{
    collections::BTreeMap,
    ffi::OsStr,
    fs,
    path::{Path, PathBuf},
};

use thiserror::Error;

#[derive(Debug, Error, PartialEq, Eq)]
pub enum DesktopEntryError {
    #[error("desktop entry has no [Desktop Entry] section")]
    MissingDesktopSection,
    #[error("desktop entry is not Type=Application")]
    NotApplication,
    #[error("desktop entry has no Name")]
    MissingName,
    #[error("desktop entry has no Exec")]
    MissingExec,
    #[error("Exec contains an unterminated double quote")]
    UnterminatedQuote,
    #[error("Exec contains an unsupported field code %{0}")]
    InvalidFieldCode(char),
    #[error("Exec expands to an empty program")]
    EmptyProgram,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DesktopEntry {
    /// Desktop file ID, e.g. `org.gnome.Nautilus.desktop`.
    pub id: String,
    pub path: PathBuf,
    pub name: String,
    pub generic_name: Option<String>,
    pub comment: Option<String>,
    pub exec: String,
    pub icon: Option<String>,
    pub terminal: bool,
    pub categories: Vec<String>,
    pub keywords: Vec<String>,
    pub startup_wm_class: Option<String>,
    pub try_exec: Option<String>,
    pub no_display: bool,
    pub hidden: bool,
    pub only_show_in: Vec<String>,
    pub not_show_in: Vec<String>,
    pub mime_types: Vec<String>,
}

impl DesktopEntry {
    pub fn parse(
        id: impl Into<String>,
        path: impl Into<PathBuf>,
        contents: &str,
    ) -> Result<Self, DesktopEntryError> {
        let mut in_desktop_section = false;
        let mut saw_desktop_section = false;
        let mut fields = BTreeMap::new();

        for raw_line in contents.lines() {
            let line = raw_line.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            if line.starts_with('[') && line.ends_with(']') {
                let section = &line[1..line.len() - 1];
                in_desktop_section = section == "Desktop Entry";
                saw_desktop_section |= in_desktop_section;
                continue;
            }
            if !in_desktop_section {
                continue;
            }
            if let Some((key, value)) = line.split_once('=') {
                fields.insert(key.trim().to_string(), unescape_value(value.trim()));
            }
        }

        if !saw_desktop_section {
            return Err(DesktopEntryError::MissingDesktopSection);
        }
        if fields.get("Type").map(String::as_str) != Some("Application") {
            return Err(DesktopEntryError::NotApplication);
        }

        let name = fields
            .get("Name")
            .cloned()
            .ok_or(DesktopEntryError::MissingName)?;
        let exec = fields
            .get("Exec")
            .cloned()
            .ok_or(DesktopEntryError::MissingExec)?;

        let optional = |key: &str| fields.get(key).cloned().filter(|value| !value.is_empty());
        let list = |key: &str| {
            fields
                .get(key)
                .map(|value| {
                    value
                        .split(';')
                        .map(str::trim)
                        .filter(|item| !item.is_empty())
                        .map(str::to_string)
                        .collect()
                })
                .unwrap_or_default()
        };
        let flag = |key: &str| fields.get(key).map(|value| value == "true").unwrap_or(false);

        Ok(Self {
            id: id.into(),
            path: path.into(),
            name,
            generic_name: optional("GenericName"),
            comment: optional("Comment"),
            exec,
            icon: optional("Icon"),
            terminal: flag("Terminal"),
            categories: list("Categories"),
            keywords: list("Keywords"),
            startup_wm_class: optional("StartupWMClass"),
            try_exec: optional("TryExec"),
            no_display: flag("NoDisplay"),
            hidden: flag("Hidden"),
            only_show_in: list("OnlyShowIn"),
            not_show_in: list("NotShowIn"),
            mime_types: fields.get("MimeType").map(|v| v.split(';').filter(|m| !m.is_empty()).map(str::to_string).collect()).unwrap_or_default(),
        })
    }

    /// Apply the desktop-environment visibility rules.
    ///
    /// If `current_desktops` is `None`, the environment is unknown and
    /// OnlyShowIn/NotShowIn cannot be evaluated; the entry is retained.
    pub fn is_visible(&self, current_desktops: Option<&str>) -> bool {
        if self.no_display || self.hidden {
            return false;
        }
        let Some(current) = current_desktops else {
            return true;
        };
        let active: Vec<&str> = current.split(':').filter(|item| !item.is_empty()).collect();

        if !self.only_show_in.is_empty()
            && !self
                .only_show_in
                .iter()
                .any(|desktop| active.iter().any(|item| item.eq_ignore_ascii_case(desktop)))
        {
            return false;
        }
        if self
            .not_show_in
            .iter()
            .any(|desktop| active.iter().any(|item| item.eq_ignore_ascii_case(desktop)))
        {
            return false;
        }
        true
    }

    /// Build a safe argv-style launch plan, expanding the desktop entry field
    /// codes that can be resolved without a file selection or activation token.
    pub fn launch_plan(&self) -> Result<LaunchPlan, DesktopEntryError> {
        let tokens = split_exec(&self.exec)?;
        if tokens.is_empty() {
            return Err(DesktopEntryError::EmptyProgram);
        }

        let mut expanded = Vec::new();
        for token in &tokens {
            expand_token(token, self, &mut expanded)?;
        }
        let program = expanded
            .first()
            .cloned()
            .ok_or(DesktopEntryError::EmptyProgram)?;
        if program.is_empty() {
            return Err(DesktopEntryError::EmptyProgram);
        }
        Ok(LaunchPlan {
            program,
            args: expanded.into_iter().skip(1).collect(),
            terminal: self.terminal,
        })
    }

    /// True when the entry takes files: it has a `%f %F %u %U` field code and
    /// does not only register URL schemes.
    pub fn accepts_files(&self) -> bool {
        let takes_argument = split_exec(&self.exec)
            .is_ok_and(|tokens| tokens.iter().any(|t| has_file_code(t)));
        let only_schemes = !self.mime_types.is_empty()
            && self.mime_types.iter().all(|m| m.starts_with("x-scheme-handler/"));
        takes_argument && !only_schemes
    }

    /// Launch plans that open `files`: one process for `%F`/`%U`, one per file
    /// for `%f`/`%u`.
    pub fn launch_plans_for(&self, files: &[String]) -> Result<Vec<LaunchPlan>, DesktopEntryError> {
        let tokens = split_exec(&self.exec)?;
        let single = tokens.iter().any(|t| matches!(t.as_str(), "%f" | "%u"));
        let groups: Vec<&[String]> = if single {
            files.chunks(1).collect()
        } else {
            vec![files]
        };
        groups
            .into_iter()
            .map(|group| {
                let mut expanded = Vec::new();
                for token in &tokens {
                    if matches!(token.as_str(), "%f" | "%F" | "%u" | "%U") {
                        expanded.extend_from_slice(group);
                    } else if has_file_code(token) {
                        // Embedded, as in `--file=%f`.
                        for file in group {
                            let mut one = token.clone();
                            for code in ["%f", "%F", "%u", "%U"] {
                                one = one.replace(code, &file.replace('%', "%%"));
                            }
                            expand_token(&one, self, &mut expanded)?;
                        }
                    } else {
                        expand_token(token, self, &mut expanded)?;
                    }
                }
                let mut expanded = expanded.into_iter();
                match expanded.next() {
                    Some(program) if !program.is_empty() => Ok(LaunchPlan {
                        program,
                        args: expanded.collect(),
                        terminal: self.terminal,
                    }),
                    _ => Err(DesktopEntryError::EmptyProgram),
                }
            })
            .collect()
    }

    /// True when this desktop entry represents a Wayland `app_id`.
    pub fn matches_app_id(&self, app_id: &str) -> bool {
        let app_id = app_id.trim();
        if app_id.is_empty() {
            return false;
        }
        let stem = self.id.strip_suffix(".desktop").unwrap_or(&self.id);
        app_id.eq_ignore_ascii_case(stem)
            || app_id.eq_ignore_ascii_case(&self.id)
            || app_id.eq_ignore_ascii_case(&self.name)
            || self
                .startup_wm_class
                .as_deref()
                .map(|class| class.eq_ignore_ascii_case(app_id))
                .unwrap_or(false)
    }

    fn search_haystack(&self) -> String {
        let mut text = format!(
            "{} {} {} {} {}",
            self.name,
            self.id,
            self.generic_name.as_deref().unwrap_or(""),
            self.comment.as_deref().unwrap_or(""),
            self.categories.join(" ")
        );
        if !self.keywords.is_empty() {
            text.push(' ');
            text.push_str(&self.keywords.join(" "));
        }
        fold(&text)
    }
}

fn has_file_code(token: &str) -> bool {
    let mut chars = token.chars();
    while let Some(ch) = chars.next() {
        if ch == '%' && matches!(chars.next(), Some('f' | 'F' | 'u' | 'U')) {
            return true;
        }
    }
    false
}

fn unescape_value(value: &str) -> String {
    let mut output = String::with_capacity(value.len());
    let mut chars = value.chars();
    while let Some(ch) = chars.next() {
        if ch != '\\' {
            output.push(ch);
            continue;
        }
        match chars.next() {
            Some('s') => output.push(' '),
            Some('n') => output.push('\n'),
            Some('t') => output.push('\t'),
            Some('r') => output.push('\r'),
            Some('\\') => output.push('\\'),
            Some(other) => {
                output.push('\\');
                output.push(other);
            }
            None => output.push('\\'),
        }
    }
    output
}

/// An argv-style launch description. No shell interpretation is performed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LaunchPlan {
    pub program: String,
    pub args: Vec<String>,
    pub terminal: bool,
}

/// Split a desktop entry `Exec` value into arguments.
///
/// The specification permits double-quoted arguments and backslash escapes.
/// Single quotes have no special meaning and are kept literally.
pub fn split_exec(exec: &str) -> Result<Vec<String>, DesktopEntryError> {
    let mut tokens = Vec::new();
    let mut current = String::new();
    let mut started = false;
    let mut in_quotes = false;
    let mut chars = exec.chars();

    while let Some(ch) = chars.next() {
        match ch {
            '"' => {
                in_quotes = !in_quotes;
                started = true;
            }
            '\\' => {
                if let Some(next) = chars.next() {
                    current.push(next);
                    started = true;
                }
            }
            whitespace if whitespace.is_whitespace() && !in_quotes => {
                if started {
                    tokens.push(std::mem::take(&mut current));
                    started = false;
                }
            }
            other => {
                current.push(other);
                started = true;
            }
        }
    }

    if in_quotes {
        return Err(DesktopEntryError::UnterminatedQuote);
    }
    if started {
        tokens.push(current);
    }
    Ok(tokens)
}

fn expand_token(
    token: &str,
    entry: &DesktopEntry,
    output: &mut Vec<String>,
) -> Result<(), DesktopEntryError> {
    // %i expands to two arguments and therefore must be the entire token.
    if token == "%i" {
        if let Some(icon) = entry.icon.as_deref() {
            output.push("--icon".into());
            output.push(icon.into());
        }
        return Ok(());
    }

    let mut expanded = String::with_capacity(token.len());
    let mut chars = token.chars().peekable();
    while let Some(ch) = chars.next() {
        if ch != '%' {
            expanded.push(ch);
            continue;
        }
        let Some(code) = chars.next() else {
            return Err(DesktopEntryError::InvalidFieldCode('%'));
        };
        match code {
            '%' => expanded.push('%'),
            'f' | 'F' | 'u' | 'U' | 'd' | 'D' | 'n' | 'N' | 'v' | 'm' => {}
            'c' => expanded.push_str(&entry.name),
            'k' => expanded.push_str(&entry.path.to_string_lossy()),
            'i' => {
                // A two-argument expansion cannot be embedded in another argument.
                return Err(DesktopEntryError::InvalidFieldCode('i'));
            }
            other => return Err(DesktopEntryError::InvalidFieldCode(other)),
        }
    }

    // A token that consisted only of removed file/URI field codes disappears.
    if !expanded.is_empty() || token.is_empty() {
        output.push(expanded);
    }
    Ok(())
}

/// Resolve an executable name against a `PATH` value.
pub fn find_executable(name: &str, path_env: Option<&OsStr>) -> Option<PathBuf> {
    if name.is_empty() {
        return None;
    }
    let candidate = Path::new(name);
    if candidate.components().count() > 1 || candidate.is_absolute() {
        return candidate.is_file().then(|| candidate.to_path_buf());
    }

    let path_env = path_env?;
    let extensions: Vec<String> = if cfg!(windows) {
        std::env::var_os("PATHEXT")
            .map(|value| {
                value
                    .to_string_lossy()
                    .split(';')
                    .filter(|ext| !ext.is_empty())
                    .map(str::to_string)
                    .collect()
            })
            .unwrap_or_else(|| vec!["".into()])
    } else {
        vec!["".into()]
    };

    for dir in std::env::split_paths(path_env) {
        if dir.as_os_str().is_empty() {
            continue;
        }
        for extension in &extensions {
            let path = dir.join(format!("{name}{extension}"));
            if path.is_file() {
                return Some(path);
            }
        }
    }
    None
}

/// Discovered applications in display order.
#[derive(Debug, Clone, Default)]
pub struct ApplicationCatalog {
    entries: Vec<DesktopEntry>,
}

/// Lower-case and strip Vietnamese diacritics, so "cai dat" finds "Cài đặt".
pub fn fold(text: &str) -> String {
    const GROUPS: [(char, &str); 7] = [
        ('a', "àáảãạăằắẳẵặâầấẩẫậ"), ('e', "èéẻẽẹêềếểễệ"), ('i', "ìíỉĩị"),
        ('o', "òóỏõọôồốổỗộơờớởỡợ"), ('u', "ùúủũụưừứửữự"), ('y', "ỳýỷỹỵ"), ('d', "đ"),
    ];
    text.to_lowercase()
        .chars()
        // Combining marks from decomposed input.
        .filter(|c| !('\u{300}'..='\u{36f}').contains(c))
        .map(|c| GROUPS.iter().find(|(_, set)| set.contains(c)).map_or(c, |(base, _)| *base))
        .collect()
}

impl ApplicationCatalog {
    pub fn discover() -> Self {
        let data_dirs = crate::data_dirs();
        let current_desktop = std::env::var("XDG_CURRENT_DESKTOP").ok();
        let path_env = std::env::var_os("PATH");
        Self::discover_in(&data_dirs, current_desktop.as_deref(), path_env.as_deref())
    }

    pub fn discover_in(
        data_dirs: &[PathBuf],
        current_desktop: Option<&str>,
        path_env: Option<&OsStr>,
    ) -> Self {
        let mut seen = BTreeMap::<String, DesktopEntry>::new();
        let mut claimed = std::collections::BTreeSet::<String>::new();

        for data_dir in data_dirs {
            let applications = data_dir.join("applications");
            let mut files = Vec::new();
            collect_desktop_files(&applications, &applications, &mut files);
            files.sort();

            for (id, path) in files {
                if claimed.contains(&id) {
                    continue;
                }
                // The first file with an ID wins even when it hides the app, so a
                // user file can remove a system entry.
                claimed.insert(id.clone());
                let Ok(contents) = fs::read_to_string(&path) else {
                    continue;
                };
                let Ok(entry) = DesktopEntry::parse(&id, &path, &contents) else {
                    continue;
                };
                if !entry.is_visible(current_desktop) {
                    continue;
                }
                if let Some(try_exec) = entry.try_exec.as_deref() {
                    if find_executable(try_exec, path_env).is_none() {
                        continue;
                    }
                }
                seen.insert(id, entry);
            }
        }

        let mut entries: Vec<DesktopEntry> = seen.into_values().collect();
        entries.sort_by(|left, right| {
            left.name
                .to_lowercase()
                .cmp(&right.name.to_lowercase())
                .then_with(|| left.id.cmp(&right.id))
        });
        Self { entries }
    }

    pub fn entries(&self) -> &[DesktopEntry] {
        &self.entries
    }

    /// Build a catalog from already parsed entries. Useful for tests, embedded
    /// catalogs, and a future package database that has its own discovery
    /// source but wants the same launch and search behavior.
    pub fn from_entries(mut entries: Vec<DesktopEntry>) -> Self {
        entries.sort_by(|left, right| {
            left.name
                .to_lowercase()
                .cmp(&right.name.to_lowercase())
                .then_with(|| left.id.cmp(&right.id))
        });
        Self { entries }
    }

    /// Compatibility alias used by runtime tests.
    pub fn from_entries_for_test(entries: Vec<DesktopEntry>) -> Self {
        Self::from_entries(entries)
    }

    pub fn get(&self, id: &str) -> Option<&DesktopEntry> {
        self.entries.iter().find(|entry| entry.id == id)
    }

    pub fn for_app_id(&self, app_id: &str) -> Option<&DesktopEntry> {
        self.entries
            .iter()
            .find(|entry| entry.matches_app_id(app_id))
    }

    /// Ranked, case-insensitive search across names, comments, keywords,
    /// categories, and desktop IDs. Every whitespace-separated term must match.
    pub fn search(&self, query: &str) -> Vec<&DesktopEntry> {
        let query = fold(query.trim());
        if query.is_empty() {
            return self.entries.iter().collect();
        }
        let terms: Vec<&str> = query.split_whitespace().collect();
        let mut matches: Vec<(i32, &DesktopEntry)> = self
            .entries
            .iter()
            .filter_map(|entry| {
                let haystack = entry.search_haystack();
                if !terms.iter().all(|term| haystack.contains(term)) {
                    return None;
                }
                let name = fold(&entry.name);
                let id = fold(&entry.id);
                let mut score = 0;
                if name == query {
                    score += 200;
                } else if name.starts_with(&query) {
                    score += 120;
                } else if name.contains(&query) {
                    score += 80;
                }
                if id.starts_with(&query) {
                    score += 30;
                }
                score += entry
                    .keywords
                    .iter()
                    .filter(|keyword| terms.iter().any(|term| fold(keyword).contains(term)))
                    .count() as i32
                    * 10;
                Some((score, entry))
            })
            .collect();
        matches.sort_by(|(left_score, left), (right_score, right)| {
            right_score
                .cmp(left_score)
                .then_with(|| left.name.to_lowercase().cmp(&right.name.to_lowercase()))
        });
        matches.into_iter().map(|(_, entry)| entry).collect()
    }

    /// Resolve configured pinned IDs and ignore IDs that are not installed.
    pub fn pinned(&self, ids: &[String]) -> Vec<&DesktopEntry> {
        ids.iter()
            .filter_map(|id| self.get(id))
            .collect::<Vec<_>>()
    }
}

fn collect_desktop_files(root: &Path, dir: &Path, output: &mut Vec<(String, PathBuf)>) {
    let Ok(read_dir) = fs::read_dir(dir) else {
        return;
    };
    for item in read_dir.flatten() {
        let path = item.path();
        let Ok(file_type) = item.file_type() else {
            continue;
        };
        if file_type.is_dir() {
            collect_desktop_files(root, &path, output);
        } else if path.extension().and_then(OsStr::to_str) == Some("desktop") {
            let Ok(relative) = path.strip_prefix(root) else {
                continue;
            };
            let mut id = relative.to_string_lossy().replace(['/', '\\'], "-");
            if !id.ends_with(".desktop") {
                id.push_str(".desktop");
            }
            output.push((id, path));
        }
    }
}

/// Resolve an icon name or absolute path to a PNG/SVG file.
pub fn resolve_icon(icon: &str, data_dirs: &[PathBuf]) -> Option<PathBuf> {
    if icon.is_empty() {
        return None;
    }
    let direct = Path::new(icon);
    if direct.is_absolute() && direct.is_file() {
        return Some(direct.to_path_buf());
    }

    let candidates = if direct.extension().is_some() {
        vec![icon.to_string()]
    } else {
        vec![
            format!("{icon}.png"),
            format!("{icon}.svg"),
            format!("{icon}.svgz"),
        ]
    };
    let size_dirs = [
        "scalable/apps",
        "512x512/apps",
        "256x256/apps",
        "128x128/apps",
        "64x64/apps",
        "48x48/apps",
        "32x32/apps",
        "16x16/apps",
    ];

    for data_dir in data_dirs {
        for candidate in &candidates {
            for size_dir in size_dirs {
                let path = data_dir
                    .join("icons")
                    .join("hicolor")
                    .join(size_dir)
                    .join(candidate);
                if path.is_file() {
                    return Some(path);
                }
            }
            for base in ["icons", "pixmaps"] {
                let path = data_dir.join(base).join(candidate);
                if path.is_file() {
                    return Some(path);
                }
            }
            let path = data_dir.join(candidate);
            if path.is_file() {
                return Some(path);
            }
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn sample_entry() -> DesktopEntry {
        DesktopEntry::parse(
            "org.example.Editor.desktop",
            "/usr/share/applications/org.example.Editor.desktop",
            r#"
                [Desktop Entry]
                Type=Application
                Name=Example Editor
                GenericName=Text Editor
                Comment=Edit text files
                Exec=example-editor --new-window %U --name %c
                Icon=org.example.Editor
                Terminal=false
                Categories=Utility;TextEditor;
                Keywords=text;editor;code;
                StartupWMClass=ExampleEditor
            "#,
        )
        .unwrap()
    }

    #[test]
    fn parses_standard_fields() {
        let entry = sample_entry();
        assert_eq!(entry.name, "Example Editor");
        assert_eq!(entry.icon.as_deref(), Some("org.example.Editor"));
        assert_eq!(entry.categories, vec!["Utility", "TextEditor"]);
        assert_eq!(entry.keywords, vec!["text", "editor", "code"]);
        assert!(entry.matches_app_id("ExampleEditor"));
        assert!(entry.matches_app_id("org.example.Editor"));
    }

    #[test]
    fn builds_argv_without_a_shell() {
        let plan = sample_entry().launch_plan().unwrap();
        assert_eq!(plan.program, "example-editor");
        assert_eq!(
            plan.args,
            vec!["--new-window", "--name", "Example Editor"]
        );
        assert!(!plan.terminal);
    }

    #[test]
    fn split_exec_honors_double_quotes_and_backslashes() {
        let tokens = split_exec(r#"program "two words" escaped\ space "a\"b" "#).unwrap();
        assert_eq!(
            tokens,
            vec!["program", "two words", "escaped space", "a\"b"]
        );
    }

    #[test]
    fn unterminated_quote_is_an_error() {
        assert_eq!(
            split_exec("program \"unterminated"),
            Err(DesktopEntryError::UnterminatedQuote)
        );
    }

    #[test]
    fn unknown_field_code_is_rejected() {
        let mut entry = sample_entry();
        entry.exec = "program %z".into();
        assert_eq!(
            entry.launch_plan(),
            Err(DesktopEntryError::InvalidFieldCode('z'))
        );
    }

    #[test]
    fn percent_escape_and_icon_field_code_work() {
        let mut entry = sample_entry();
        entry.exec = "program %i --label 100%% %k".into();
        let plan = entry.launch_plan().unwrap();
        assert_eq!(
            plan.args,
            vec![
                "--icon",
                "org.example.Editor",
                "--label",
                "100%",
                "/usr/share/applications/org.example.Editor.desktop"
            ]
        );
    }

    #[test]
    fn visibility_rules_are_applied() {
        let mut entry = sample_entry();
        assert!(entry.is_visible(Some("GNOME")));
        entry.only_show_in = vec!["KDE".into()];
        assert!(!entry.is_visible(Some("GNOME")));
        assert!(entry.is_visible(Some("KDE")));
        assert!(entry.is_visible(None));
        entry.only_show_in.clear();
        entry.not_show_in = vec!["GNOME".into()];
        assert!(!entry.is_visible(Some("GNOME")));
        assert!(entry.is_visible(Some("sway")));
    }

    #[test]
    fn non_application_entries_are_ignored() {
        let error = DesktopEntry::parse(
            "link.desktop",
            "/tmp/link.desktop",
            "[Desktop Entry]\nType=Link\nName=Link\nURL=https://example.invalid\n",
        )
        .unwrap_err();
        assert_eq!(error, DesktopEntryError::NotApplication);
    }

    #[test]
    fn discovers_entries_in_precedence_order_and_deduplicates() {
        let dir = tempfile::tempdir().unwrap();
        let home = dir.path().join("home");
        let system = dir.path().join("system");
        fs::create_dir_all(home.join("applications")).unwrap();
        fs::create_dir_all(system.join("applications")).unwrap();
        fs::write(
            system.join("applications").join("demo.desktop"),
            "[Desktop Entry]\nType=Application\nName=System Demo\nExec=system-demo\n",
        )
        .unwrap();
        fs::write(
            home.join("applications").join("demo.desktop"),
            "[Desktop Entry]\nType=Application\nName=Home Demo\nExec=home-demo\n",
        )
        .unwrap();
        fs::write(
            system.join("applications").join("hidden.desktop"),
            "[Desktop Entry]\nType=Application\nName=Hidden\nExec=hidden\nNoDisplay=true\n",
        )
        .unwrap();

        let catalog = ApplicationCatalog::discover_in(
            &[home, system],
            Some("JiuXiao"),
            Some(OsStr::new("")),
        );
        assert_eq!(catalog.entries().len(), 1);
        assert_eq!(catalog.entries()[0].name, "Home Demo");
        assert_eq!(catalog.entries()[0].id, "demo.desktop");
    }

    #[test]
    fn hidden_user_override_keeps_the_system_entry_hidden() {
        let dir = tempfile::tempdir().unwrap();
        let home = dir.path().join("home");
        let system = dir.path().join("system");
        let desktop = "duplicate.desktop";
        fs::create_dir_all(home.join("applications")).unwrap();
        fs::create_dir_all(system.join("applications")).unwrap();
        fs::write(
            system.join("applications").join(desktop),
            "[Desktop Entry]\nType=Application\nName=File Manager\nExec=nautilus\n",
        )
        .unwrap();
        fs::write(
            home.join("applications").join(desktop),
            "[Desktop Entry]\nType=Application\nName=File Manager\nExec=true\nHidden=true\n",
        )
        .unwrap();

        let catalog = ApplicationCatalog::discover_in(
            &[home, system],
            Some("JiuXiao"),
            Some(OsStr::new("")),
        );
        assert!(catalog.entries().is_empty());
    }

    #[test]
    fn search_ranks_name_prefix_and_matches_all_terms() {
        let catalog = ApplicationCatalog {
            entries: vec![
                DesktopEntry::parse(
                    "demo.desktop",
                    "/tmp/demo.desktop",
                    "[Desktop Entry]\nType=Application\nName=Demo Browser\nExec=demo\nKeywords=web;internet;\n",
                )
                .unwrap(),
                DesktopEntry::parse(
                    "other.desktop",
                    "/tmp/other.desktop",
                    "[Desktop Entry]\nType=Application\nName=Other\nComment=Demo utility\nExec=other\n",
                )
                .unwrap(),
            ],
        };
        let results = catalog.search("demo");
        assert_eq!(results.len(), 2);
        assert_eq!(results[0].name, "Demo Browser");
        let results = catalog.search("demo browser");
        assert_eq!(results.len(), 1);
        let results = catalog.search("web");
        assert_eq!(results.len(), 1);
    }

    #[test]
    fn resolves_icon_from_hicolor_theme() {
        let dir = tempfile::tempdir().unwrap();
        let data = dir.path().join("share");
        let icon = data
            .join("icons")
            .join("hicolor")
            .join("64x64")
            .join("apps")
            .join("demo.png");
        fs::create_dir_all(icon.parent().unwrap()).unwrap();
        fs::write(&icon, b"not really a png").unwrap();
        assert_eq!(resolve_icon("demo", &[data]), Some(icon));
    }

    #[test]
    fn find_executable_uses_path() {
        let dir = tempfile::tempdir().unwrap();
        let exe = dir.path().join(if cfg!(windows) { "tool.exe" } else { "tool" });
        fs::write(&exe, b"").unwrap();
        let path = std::env::join_paths([dir.path()]).unwrap();
        let found = find_executable("tool", Some(&path)).expect("tool should resolve on PATH");
        assert!(found.is_file());
        assert_eq!(
            found.file_stem().and_then(OsStr::to_str),
            Some("tool")
        );
    }

    #[test]
    fn dropped_files_follow_field_codes() {
        let parse = |exec: &str, mime: &str| {
            let text = format!("[Desktop Entry]\nType=Application\nName=A\nExec={exec}\nMimeType={mime}\n");
            DesktopEntry::parse("a.desktop", "/a.desktop", &text).unwrap()
        };
        let files = ["/x y".to_string(), "/z".to_string()];
        assert!(!parse("app", "").accepts_files());
        assert!(!parse("app %u", "x-scheme-handler/a;").accepts_files());
        assert!(parse("app %F", "image/png;").accepts_files());

        let together = parse("app --new %F", "").launch_plans_for(&files).unwrap();
        assert_eq!(together.len(), 1);
        assert_eq!(together[0].args, ["--new", "/x y", "/z"]);

        let each = parse("app %f", "").launch_plans_for(&files).unwrap();
        assert_eq!(each.len(), 2);
        assert_eq!(each[1].args, ["/z"]);

        let embedded = parse("app --file=%f", "").launch_plans_for(&files[..1]).unwrap();
        assert_eq!(embedded[0].args, ["--file=/x y"]);
    }
}
