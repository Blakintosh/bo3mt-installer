//! Small wording helpers, so every sentence the model builds reads the same way.

use gsi_manifest::RelPath;

/// "a", "a and b", "a, b and c".
pub fn and_list<S: AsRef<str>>(items: &[S]) -> String {
    joined(items, "and")
}

/// "a", "a or b", "a, b or c".
pub fn or_list<S: AsRef<str>>(items: &[S]) -> String {
    joined(items, "or")
}

fn joined<S: AsRef<str>>(items: &[S], word: &str) -> String {
    match items {
        [] => String::new(),
        [one] => one.as_ref().to_owned(),
        [rest @ .., last] => {
            let head: Vec<&str> = rest.iter().map(AsRef::as_ref).collect();
            format!("{} {word} {}", head.join(", "), last.as_ref())
        }
    }
}

/// "Map compiler hook" → "map compiler hook", for the middle of a sentence.
pub fn lower_first(s: &str) -> String {
    let mut chars = s.chars();
    match chars.next() {
        Some(c) => c.to_lowercase().chain(chars).collect(),
        None => String::new(),
    }
}

/// "is" or "are", for `count` things.
pub fn is_are(count: usize) -> &'static str {
    if count == 1 { "is" } else { "are" }
}

/// A relative path the way Windows shows it: `bin\jansson64r.dll`.
pub fn win_path(rel: &RelPath) -> String {
    rel.as_str().replace('/', "\\")
}

/// The file name of a relative path.
pub fn file_name(rel: &RelPath) -> String {
    rel.as_str().rsplit('/').next().unwrap_or(rel.as_str()).to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lists_read_naturally() {
        assert_eq!(and_list::<&str>(&[]), "");
        assert_eq!(and_list(&["a"]), "a");
        assert_eq!(and_list(&["a", "b"]), "a and b");
        assert_eq!(and_list(&["a", "b", "c"]), "a, b and c");
        assert_eq!(lower_first("Map compiler hook"), "map compiler hook");
    }
}
