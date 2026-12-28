//! Names suggested by the CSV and translation exporters.
/// The longest part of a suggested file name made from interface text, in
/// characters.
const LONGEST_NAME_PART: usize = 80;

/// Interface text as part of a suggested file name: a character Windows does
/// not take in one, or one that is not shown, becomes `_`. The text need not
/// come from Argus's own catalogs, and a separator would name another folder.
pub(super) fn file_name_part(text: &str) -> String {
    text.trim()
        .chars()
        .take(LONGEST_NAME_PART)
        .map(|c| match c {
            '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*' => '_',
            c if c.is_control() || argus_plugin::is_hidden(c) => '_',
            c => c,
        })
        .collect()
}
