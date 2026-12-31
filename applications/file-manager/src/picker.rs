//! "Choose a file" mode, used by the file chooser portal.
//!
//! `jiuxiao-file-manager --pick open|save [options]` prints the chosen paths,
//! NUL terminated, and exits 0. Cancelling exits 1.

use std::path::PathBuf;

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Filter {
    pub label: String,
    pub globs: Vec<String>,
}

#[derive(Debug, Default)]
pub struct Picker {
    pub save: bool,
    pub directory: bool,
    pub multiple: bool,
    pub title: String,
    pub accept_label: String,
    /// Suggested or typed file name when saving.
    pub name: String,
    pub folder: Option<PathBuf>,
    pub filters: Vec<Filter>,
    pub filter: usize,
    pub filter_open: bool,
    /// The existing file the next confirmation will replace.
    pub replace: Option<PathBuf>,
    pub result: Option<Vec<PathBuf>>,
}

impl Picker {
    /// `args` are the program arguments; `None` means a normal launch.
    pub fn parse(args: &[String]) -> Option<Self> {
        let mut rest = args.iter();
        if rest.next()? != "--pick" {
            return None;
        }
        let mut picker = Self { save: rest.next()? == "save", ..Self::default() };
        while let Some(flag) = rest.next() {
            match flag.as_str() {
                "--directory" => picker.directory = true,
                "--multiple" => picker.multiple = true,
                "--title" => picker.title = rest.next()?.clone(),
                "--accept" => picker.accept_label = rest.next()?.replace('_', ""),
                "--name" => picker.name = rest.next()?.clone(),
                "--folder" => picker.folder = Some(PathBuf::from(rest.next()?)),
                // --filter LABEL GLOB;GLOB
                "--filter" => {
                    let label = rest.next()?.clone();
                    let globs = rest.next()?.split(';').map(str::to_string).collect();
                    picker.filters.push(Filter { label, globs });
                }
                "--current-filter" => picker.filter = rest.next()?.parse().ok()?,
                _ => {}
            }
        }
        picker.filter = picker.filter.min(picker.filters.len().saturating_sub(1));
        Some(picker)
    }

    /// Whether a file (never a folder) is listed.
    pub fn shows_file(&self, name: &str) -> bool {
        if self.directory {
            return false;
        }
        let name: Vec<char> = name.to_lowercase().chars().collect();
        self.filters.get(self.filter).is_none_or(|filter| {
            filter.globs.iter().any(|glob| matches(&glob.to_lowercase().chars().collect::<Vec<_>>(), &name))
        })
    }
}

/// `*` and `?` wildcards.
fn matches(glob: &[char], name: &[char]) -> bool {
    let (mut g, mut n, mut star) = (0, 0, None);
    while n < name.len() {
        if g < glob.len() && glob[g] == '*' {
            star = Some((g, n));
            g += 1;
        } else if g < glob.len() && (glob[g] == '?' || glob[g] == name[n]) {
            g += 1;
            n += 1;
        } else if let Some((at, from)) = star {
            g = at + 1;
            n = from + 1;
            star = Some((at, from + 1));
        } else {
            return false;
        }
    }
    glob[g..].iter().all(|c| *c == '*')
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_arguments_and_filters_names() {
        let args: Vec<String> = ["--pick", "open", "--multiple", "--filter", "Images", "*.png;*.JPG"]
            .iter()
            .map(|s| s.to_string())
            .collect();
        let picker = Picker::parse(&args).unwrap();
        assert!(picker.multiple && !picker.save);
        assert!(picker.shows_file("Ảnh.PNG") && picker.shows_file("a.jpg"));
        assert!(!picker.shows_file("a.txt"));
        assert!(Picker::parse(&["/tmp".to_string()]).is_none());
    }
}
