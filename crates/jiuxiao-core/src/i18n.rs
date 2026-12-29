//! Minimal interface translation.
//!
//! The Chinese source string is the lookup key, so a missing translation falls
//! back to the original text. Templates use positional `{0}`, `{1}` markers so
//! each language can reorder arguments.
//!
//! The active language is process-wide. It starts as Chinese (the source
//! language); every client calls [`set_language`] after loading its
//! configuration and again when the configuration changes.

use std::{
    collections::HashMap,
    fmt::Display,
    sync::{
        atomic::{AtomicU8, Ordering},
        OnceLock,
    },
};

use serde::{Deserialize, Serialize};

mod strings;

/// The language chosen in Settings.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum Language {
    /// Follow `LC_ALL` / `LC_MESSAGES` / `LANG`.
    #[default]
    #[serde(rename = "system")]
    System,
    #[serde(rename = "zh")]
    Chinese,
    #[serde(rename = "en")]
    English,
    #[serde(rename = "vi")]
    Vietnamese,
}

impl Language {
    pub const ALL: [Self; 4] = [Self::System, Self::Vietnamese, Self::English, Self::Chinese];

    /// Name shown in the language picker. Real languages keep their own name.
    pub fn label(self) -> &'static str {
        match self {
            Self::System => tr("跟随系统"),
            Self::Chinese => "中文",
            Self::English => "English",
            Self::Vietnamese => "Tiếng Việt",
        }
    }

    /// Replace [`Language::System`] with a concrete language.
    pub fn resolve(self) -> Self {
        if self != Self::System {
            return self;
        }
        let locale = ["LC_ALL", "LC_MESSAGES", "LANG"]
            .iter()
            .find_map(|name| std::env::var(name).ok().filter(|value| !value.is_empty()));
        Self::from_locale(locale.as_deref().unwrap_or(""))
    }

    /// Map a POSIX locale such as `vi_VN.UTF-8`. Unknown locales get English.
    pub fn from_locale(locale: &str) -> Self {
        match locale.split(['_', '.', '@', '-']).next().unwrap_or("") {
            "vi" => Self::Vietnamese,
            "zh" => Self::Chinese,
            _ => Self::English,
        }
    }
}

const ZH: u8 = 0;
const VI: u8 = 1;
const EN: u8 = 2;

static ACTIVE: AtomicU8 = AtomicU8::new(ZH);

/// Switch the process to `language`. Returns whether the visible text changed.
pub fn set_language(language: Language) -> bool {
    let code = match language.resolve() {
        Language::Vietnamese => VI,
        Language::English => EN,
        _ => ZH,
    };
    ACTIVE.swap(code, Ordering::Relaxed) != code
}

/// The language currently in effect; never [`Language::System`].
pub fn current() -> Language {
    match ACTIVE.load(Ordering::Relaxed) {
        VI => Language::Vietnamese,
        EN => Language::English,
        _ => Language::Chinese,
    }
}

fn table() -> &'static HashMap<&'static str, (&'static str, &'static str)> {
    static TABLE: OnceLock<HashMap<&'static str, (&'static str, &'static str)>> = OnceLock::new();
    TABLE.get_or_init(|| {
        strings::STRINGS
            .iter()
            .map(|&(zh, vi, en)| (zh, (vi, en)))
            .collect()
    })
}

fn lookup(key: &'static str, language: Language) -> &'static str {
    match (language, table().get(key)) {
        (Language::Vietnamese, Some(&(vi, _))) => vi,
        (Language::English, Some(&(_, en))) => en,
        _ => key,
    }
}

/// Translate a fixed interface string.
pub fn tr(key: &'static str) -> &'static str {
    lookup(key, current())
}

/// Translate a template and fill `{0}`, `{1}`, ... from `args`.
pub fn trf(key: &'static str, args: &[&dyn Display]) -> String {
    fill(tr(key), args)
}

/// Single pass, so braces inside an argument (a file name) stay literal.
fn fill(template: &str, args: &[&dyn Display]) -> String {
    let mut out = String::with_capacity(template.len());
    let mut rest = template;
    while let Some(open) = rest.find('{') {
        out.push_str(&rest[..open]);
        rest = &rest[open..];
        let marker = rest.find('}').and_then(|close| {
            let index: usize = rest[1..close].parse().ok()?;
            Some((args.get(index)?, close))
        });
        match marker {
            Some((value, close)) => {
                out.push_str(&value.to_string());
                rest = &rest[close + 1..];
            }
            None => {
                out.push('{');
                rest = &rest[1..];
            }
        }
    }
    out.push_str(rest);
    out
}

#[cfg(test)]
mod tests {
    // These tests never call `set_language`: the active language is global and
    // other tests in the same binary expect the Chinese default.
    use super::*;
    use std::collections::HashSet;

    fn markers(text: &str) -> Vec<String> {
        let mut found: Vec<String> = text
            .split('{')
            .skip(1)
            .filter_map(|part| part.split_once('}').map(|(name, _)| name.to_string()))
            .collect();
        found.sort();
        found
    }

    #[test]
    fn table_is_complete_and_consistent() {
        let mut keys = HashSet::new();
        for &(zh, vi, en) in strings::STRINGS {
            assert!(keys.insert(zh), "duplicate key {zh}");
            assert!(!vi.is_empty() && !en.is_empty(), "empty translation for {zh}");
            assert_eq!(markers(zh), markers(vi), "vi markers differ for {zh}");
            assert_eq!(markers(zh), markers(en), "en markers differ for {zh}");
        }
    }

    #[test]
    fn lookup_falls_back_to_the_source() {
        assert_eq!(lookup("设置", Language::Vietnamese), "Cài đặt");
        assert_eq!(lookup("设置", Language::English), "Settings");
        assert_eq!(lookup("设置", Language::Chinese), "设置");
        assert_eq!(lookup("没有这个词条", Language::Vietnamese), "没有这个词条");
    }

    #[test]
    fn templates_reorder_and_keep_argument_braces() {
        assert_eq!(fill("{1} / {0}", &[&"a{1}", &2]), "2 / a{1}");
        assert_eq!(fill("{x} {9}", &[]), "{x} {9}");
    }

    #[test]
    fn locales_map_to_languages() {
        assert_eq!(Language::from_locale("vi_VN.UTF-8"), Language::Vietnamese);
        assert_eq!(Language::from_locale("zh_CN"), Language::Chinese);
        assert_eq!(Language::from_locale("C"), Language::English);
    }
}
