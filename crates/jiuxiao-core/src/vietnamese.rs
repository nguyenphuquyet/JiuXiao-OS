//! Telex / VNI composition for text fields the compositor draws itself, which
//! external input methods cannot reach.

use crate::ime::{ImeConfig, ImeInputMethod, ImeToneStyle};

/// Each vowel: no tone, sắc, huyền, hỏi, ngã, nặng.
const VOWELS: [&str; 12] = [
    "aáàảãạ", "ăắằẳẵặ", "âấầẩẫậ", "eéèẻẽẹ", "êếềểễệ", "iíìỉĩị",
    "oóòỏõọ", "ôốồổỗộ", "ơớờởỡợ", "uúùủũụ", "ưứừửữự", "yýỳỷỹỵ",
];
const ONSETS: [&str; 28] = [
    "", "b", "c", "ch", "d", "đ", "g", "gh", "gi", "h", "k", "kh", "l", "m", "n", "ng", "ngh",
    "nh", "p", "ph", "qu", "r", "s", "t", "th", "tr", "v", "x",
];
const CODAS: [&str; 9] = ["", "c", "ch", "m", "n", "ng", "nh", "p", "t"];

#[derive(Clone, Copy)]
struct Letter {
    base: char,
    upper: bool,
}

struct Word {
    letters: Vec<Letter>,
    tone: usize,
}

fn is_vowel(c: char) -> bool {
    VOWELS.iter().any(|forms| forms.starts_with(c))
}

impl Word {
    fn parse(text: &str) -> Self {
        let mut tone = 0;
        let letters = text
            .chars()
            .map(|c| {
                let lower = c.to_lowercase().next().unwrap_or(c);
                let mut base = lower;
                for forms in VOWELS {
                    if let Some(i) = forms.chars().position(|f| f == lower) {
                        base = forms.chars().next().unwrap_or(lower);
                        if i > 0 {
                            tone = i;
                        }
                    }
                }
                Letter { base, upper: c.is_uppercase() }
            })
            .collect();
        Self { letters, tone }
    }

    /// Vowel range, treating the u of "qu" and the i of "gi" as consonants.
    fn vowels(&self) -> (usize, usize) {
        let l = &self.letters;
        let mut start = l.iter().position(|x| is_vowel(x.base)).unwrap_or(l.len());
        if start == 1
            && start + 1 < l.len()
            && is_vowel(l[start + 1].base)
            && matches!((l[0].base, l[1].base), ('q', 'u') | ('g', 'i'))
        {
            start += 1;
        }
        let end = start + l[start..].iter().take_while(|x| is_vowel(x.base)).count();
        (start, end)
    }

    /// Whether this can be (the beginning of) a Vietnamese syllable.
    fn valid(&self) -> bool {
        let (start, end) = self.vowels();
        let text = |r: &[Letter]| r.iter().map(|x| x.base).collect::<String>();
        ONSETS.contains(&text(&self.letters[..start]).as_str())
            && CODAS.contains(&text(&self.letters[end..]).as_str())
            && end - start <= 3
    }

    fn tone_index(&self, modern: bool) -> Option<usize> {
        let (start, end) = self.vowels();
        if start == end {
            return None;
        }
        if let Some(i) = (start..end).rev().find(|&i| "ăâêôơư".contains(self.letters[i].base)) {
            return Some(i);
        }
        let closed = end < self.letters.len();
        Some(match end - start {
            1 => start,
            2 => {
                let pair = (self.letters[start].base, self.letters[start + 1].base);
                let late = modern && matches!(pair, ('o', 'a') | ('o', 'e') | ('u', 'y'));
                start + usize::from(closed || late)
            }
            _ => start + if closed { 2 } else { 1 },
        })
    }

    fn render(&self, modern: bool) -> String {
        let at = self.tone_index(modern);
        self.letters
            .iter()
            .enumerate()
            .map(|(i, l)| {
                let tone = if Some(i) == at { self.tone } else { 0 };
                let c = VOWELS
                    .iter()
                    .find(|forms| forms.starts_with(l.base))
                    .and_then(|forms| forms.chars().nth(tone))
                    .unwrap_or(l.base);
                if l.upper { c.to_uppercase().next().unwrap_or(c) } else { c }
            })
            .collect()
    }

    /// Change marks inside the vowels. `Some(true)` applied, `Some(false)`
    /// undone (the key is then typed as itself), `None` not applicable.
    fn mark(&mut self, table: &[(char, char)]) -> Option<bool> {
        let (start, end) = self.vowels();
        let found = (start..end).rev().find_map(|i| {
            table.iter().find(|(from, to)| {
                self.letters[i].base == *from || self.letters[i].base == *to
            })
            .map(|&(from, to)| (i, from, to))
        });
        let (i, from, to) = found?;
        if self.letters[i].base == to {
            self.letters[i].base = from;
            Some(false)
        } else {
            self.letters[i].base = to;
            Some(true)
        }
    }

    /// The w / 7 / 8 keys.
    fn horn(&mut self, breve: bool, horn: bool) -> Option<bool> {
        let (start, end) = self.vowels();
        if horn {
            for i in start..end.saturating_sub(1) {
                let (a, b) = (self.letters[i].base, self.letters[i + 1].base);
                if matches!(a, 'u' | 'ư') && matches!(b, 'o' | 'ơ') {
                    let done = a == 'ư' && b == 'ơ';
                    self.letters[i].base = if done { 'u' } else { 'ư' };
                    self.letters[i + 1].base = if done { 'o' } else { 'ơ' };
                    return Some(!done);
                }
                if matches!(a, 'u' | 'ư') && b == 'a' {
                    let done = a == 'ư';
                    self.letters[i].base = if done { 'u' } else { 'ư' };
                    return Some(!done);
                }
            }
        }
        if breve {
            if let Some(result) = self.mark(&[('a', 'ă')]) {
                return Some(result);
            }
        }
        if horn {
            return self.mark(&[('o', 'ơ')]).or_else(|| self.mark(&[('u', 'ư')]));
        }
        None
    }
}

/// Add one typed character to `text`, composing it into the last word.
pub fn type_char(text: &mut String, key: char, config: &ImeConfig) {
    let vni = config.input_method == ImeInputMethod::Vni;
    let lower = key.to_ascii_lowercase();
    if !config.enabled || !(key.is_ascii_alphabetic() || (vni && key.is_ascii_digit())) {
        text.push(key);
        return;
    }
    let modern = config.tone_style == ImeToneStyle::Modern;
    let start = text
        .char_indices()
        .rev()
        .take_while(|(_, c)| c.is_alphabetic())
        .last()
        .map_or(text.len(), |(i, _)| i);
    let mut word = Word::parse(&text[start..]);
    let has_vowel = word.vowels().0 < word.vowels().1;

    let tone = if vni {
        "12345".find(lower).map(|i| i + 1).or((lower == '0').then_some(0))
    } else {
        "sfrxj".find(lower).map(|i| i + 1).or((lower == 'z').then_some(0))
    };
    let stroke = if vni { lower == '9' } else { lower == 'd' };

    let result = if !word.valid() {
        None
    } else if let Some(tone) = tone.filter(|&t| has_vowel && (t > 0 || word.tone > 0)) {
        if tone > 0 && word.tone == tone {
            word.tone = 0;
            Some(false)
        } else {
            word.tone = tone;
            Some(true)
        }
    } else if stroke {
        match word.letters.first_mut() {
            Some(first) if first.base == 'd' => {
                first.base = 'đ';
                Some(true)
            }
            Some(first) if first.base == 'đ' => {
                first.base = 'd';
                Some(false)
            }
            _ => None,
        }
    } else if vni {
        match lower {
            '6' => word.mark(&[('a', 'â'), ('e', 'ê'), ('o', 'ô')]),
            '7' => word.horn(false, true),
            '8' => word.horn(true, false),
            _ => None,
        }
    } else {
        match lower {
            'a' => word.mark(&[('a', 'â')]),
            'e' => word.mark(&[('e', 'ê')]),
            'o' => word.mark(&[('o', 'ô')]),
            'w' if has_vowel => word.horn(true, true),
            'w' => {
                word.letters.push(Letter { base: 'ư', upper: key.is_uppercase() });
                word.valid().then_some(true).or_else(|| {
                    word.letters.pop();
                    None
                })
            }
            _ => None,
        }
    };

    if result != Some(true) {
        word.letters.push(Letter { base: lower, upper: key.is_uppercase() });
    }
    let composed = word.render(modern);
    text.truncate(start);
    text.push_str(&composed);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn typed(keys: &str, method: ImeInputMethod) -> String {
        let config = ImeConfig { enabled: true, input_method: method, ..ImeConfig::default() };
        let mut out = String::new();
        keys.chars().for_each(|c| type_char(&mut out, c, &config));
        out
    }

    #[test]
    fn telex() {
        for (keys, want) in [
            ("Caif ddawtj", "Cài đặt"), ("tieengs Vieetj", "tiếng Việt"),
            ("nguoiwf", "người"), ("hoas toans", "hoá toán"), ("quas gias gif", "quá giá gì"),
            ("cuar thuw mucj", "của thư mục"), ("ass", "as"), ("aaa", "aa"), ("firefox", "firefox"),
        ] {
            assert_eq!(typed(keys, ImeInputMethod::Telex), want, "{keys}");
        }
    }

    #[test]
    fn vni() {
        assert_eq!(typed("Cai2 d9a8t5", ImeInputMethod::Vni), "Cài đặt");
        assert_eq!(typed("nguoi72", ImeInputMethod::Vni), "người");
    }

    #[test]
    fn disabled_input_is_unchanged() {
        let mut out = String::new();
        "as".chars().for_each(|c| type_char(&mut out, c, &ImeConfig::default()));
        assert_eq!(out, "as");
    }
}
