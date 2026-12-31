const EVIDENCE_TEXT_MAX_CHARS: usize = 2048;
#[must_use]
pub fn one_line(text: &str, max_chars: usize) -> String {
    let mut out = String::with_capacity(text.len().min(max_chars.saturating_mul(4)));
    let mut count = 0_usize;
    let mut pending_space = false;
    for character in text.chars() {
        if character.is_whitespace() || character.is_control() {
            pending_space = !out.is_empty();
            continue;
        }
        if is_invisible(character) {
            continue;
        }
        let needed = if pending_space { 2 } else { 1 };
        if count + needed > max_chars {
            break;
        }
        if pending_space {
            out.push(' ');
            count += 1;
            pending_space = false;
        }
        out.push(character);
        count += 1;
    }
    assert!(out.chars().count() <= max_chars);
    out
}

#[must_use]
pub fn bounded_text(text: &str, max_chars: usize) -> String {
    let mut out = String::with_capacity(text.len().min(max_chars.saturating_mul(4)));
    for (count, character) in text.chars().enumerate() {
        if count >= max_chars {
            break;
        }
        if character == '\n' {
            out.push('\n');
        } else if character.is_control() || is_invisible(character) {
            out.push(' ');
        } else {
            out.push(character);
        }
    }
    out
}

pub(crate) const fn is_invisible(character: char) -> bool {
    matches!(
        character,
        '\u{200B}'..='\u{200F}' | '\u{202A}'..='\u{202E}' | '\u{2066}'..='\u{2069}' | '\u{FEFF}'
    )
}
#[must_use]
pub fn code(text: &str) -> String {
    let flat = one_line(text, EVIDENCE_TEXT_MAX_CHARS);
    let fence = "`".repeat(longest_backtick_run(&flat) + 1);
    let pad =
        if flat.starts_with('`') || flat.ends_with('`') || flat.is_empty() { " " } else { "" };
    format!("{fence}{pad}{flat}{pad}{fence}")
}
fn longest_backtick_run(text: &str) -> usize {
    let mut longest = 0_usize;
    let mut current = 0_usize;
    for character in text.chars() {
        if character == '`' {
            current += 1;
            longest = longest.max(current);
        } else {
            current = 0;
        }
    }
    longest
}
pub(crate) fn non_empty(text: &str) -> Option<database::types::NonEmptyText> {
    let trimmed = text.replace('\0', "\u{FFFD}");
    database::types::NonEmptyText::try_from(trimmed).ok()
}
#[must_use]
pub fn fenced(text: &str, language: &str) -> String {
    let body = bounded_text(text, EVIDENCE_TEXT_MAX_CHARS * 8);
    let fence = "`".repeat((longest_backtick_run(&body) + 1).max(3));
    format!("{fence}{language}\n{}\n{fence}\n", body.trim_end_matches('\n'))
}
#[must_use]
pub fn format_value(value: f64) -> String {
    if !value.is_finite() {
        return value.to_string();
    }
    let shown = format!("{value:.3}");
    let trimmed = shown.trim_end_matches('0').trim_end_matches('.');
    if trimmed == "-0" { "0".to_owned() } else { trimmed.to_owned() }
}
