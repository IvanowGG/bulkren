//! Case conversions for file names.

use clap::ValueEnum;

#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum Case {
    /// all lowercase
    Lower,
    /// ALL UPPERCASE
    Upper,
    /// Title Case Words
    Title,
    /// Sentence case words
    Sentence,
    /// snake_case_words
    Snake,
    /// kebab-case-words
    Kebab,
    /// camelCaseWords
    Camel,
    /// PascalCaseWords
    Pascal,
}

/// Splits a name into words at spaces, `_`, `-`, `.` and lower→upper camel boundaries.
pub fn words(s: &str) -> Vec<String> {
    let mut words = Vec::new();
    let mut current = String::new();
    let chars: Vec<char> = s.chars().collect();
    for (i, &c) in chars.iter().enumerate() {
        if c.is_whitespace() || matches!(c, '_' | '-' | '.') {
            if !current.is_empty() {
                words.push(std::mem::take(&mut current));
            }
            continue;
        }
        let boundary = i > 0
            && !current.is_empty()
            && c.is_uppercase()
            && (chars[i - 1].is_lowercase()
                || chars[i - 1].is_ascii_digit()
                || (chars[i - 1].is_uppercase()
                    && chars.get(i + 1).is_some_and(|n| n.is_lowercase())));
        if boundary {
            words.push(std::mem::take(&mut current));
        }
        current.push(c);
    }
    if !current.is_empty() {
        words.push(current);
    }
    words
}

fn capitalize(w: &str) -> String {
    let mut chars = w.chars();
    match chars.next() {
        Some(first) => first
            .to_uppercase()
            .chain(chars.flat_map(char::to_lowercase))
            .collect(),
        None => String::new(),
    }
}

pub fn convert(s: &str, case: Case) -> String {
    match case {
        Case::Lower => s.to_lowercase(),
        Case::Upper => s.to_uppercase(),
        Case::Title => words(s)
            .iter()
            .map(|w| capitalize(w))
            .collect::<Vec<_>>()
            .join(" "),
        Case::Sentence => {
            let lower = words(s).join(" ").to_lowercase();
            capitalize_first(&lower)
        }
        Case::Snake => words(s).join("_").to_lowercase(),
        Case::Kebab => words(s).join("-").to_lowercase(),
        Case::Camel => {
            let ws = words(s);
            ws.iter()
                .enumerate()
                .map(|(i, w)| {
                    if i == 0 {
                        w.to_lowercase()
                    } else {
                        capitalize(w)
                    }
                })
                .collect()
        }
        Case::Pascal => words(s).iter().map(|w| capitalize(w)).collect(),
    }
}

fn capitalize_first(s: &str) -> String {
    let mut chars = s.chars();
    match chars.next() {
        Some(first) => first.to_uppercase().chain(chars).collect(),
        None => String::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn splits_words() {
        assert_eq!(
            words("myHolidayPhotos_2024-final"),
            ["my", "Holiday", "Photos", "2024", "final"]
        );
        assert_eq!(words("HTTPServer v2"), ["HTTP", "Server", "v2"]);
        assert_eq!(words("  "), Vec::<String>::new());
    }

    #[test]
    fn converts() {
        let s = "My holiday_Photos-2024";
        assert_eq!(convert(s, Case::Lower), "my holiday_photos-2024");
        assert_eq!(convert(s, Case::Upper), "MY HOLIDAY_PHOTOS-2024");
        assert_eq!(convert(s, Case::Title), "My Holiday Photos 2024");
        assert_eq!(convert(s, Case::Sentence), "My holiday photos 2024");
        assert_eq!(convert(s, Case::Snake), "my_holiday_photos_2024");
        assert_eq!(convert(s, Case::Kebab), "my-holiday-photos-2024");
        assert_eq!(convert(s, Case::Camel), "myHolidayPhotos2024");
        assert_eq!(convert(s, Case::Pascal), "MyHolidayPhotos2024");
    }

    #[test]
    fn unicode() {
        assert_eq!(convert("élan vital", Case::Title), "Élan Vital");
        assert_eq!(convert("ÜBER grün", Case::Kebab), "über-grün");
    }
}
