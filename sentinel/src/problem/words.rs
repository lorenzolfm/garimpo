pub const NAME_MAX_CHARS: usize = 48;

const CUT: char = '…';

fn tail<'n>(name: &'n str, separator: &str) -> Option<&'n str> {
    let mut starts: Vec<usize> =
        name.match_indices(separator).map(|(at, found)| at + found.len()).collect();
    starts.retain(|at| {
        let left = name[*at..].chars().count();
        left > 0 && left <= NAME_MAX_CHARS
    });
    starts.first().map(|at| &name[*at..])
}

#[must_use]
pub fn short(name: &str) -> String {
    let name = crate::finding::one_line(name, crate::finding::EVIDENCE_TEXT_MAX_CHARS);
    if name.chars().count() <= NAME_MAX_CHARS {
        return name;
    }
    if let Some(tail) = tail(&name, "::").or_else(|| tail(&name, "/")) {
        return tail.to_owned();
    }
    let mut cut: String = name.chars().take(NAME_MAX_CHARS - 1).collect();
    cut.push(CUT);
    cut
}

#[must_use]
pub fn fitting(text: &str, max_chars: usize) -> String {
    let clean = crate::finding::one_line(text, crate::finding::EVIDENCE_TEXT_MAX_CHARS);
    if clean.chars().count() <= max_chars {
        return clean;
    }
    let mut shown = String::new();
    for word in clean.split(' ') {
        if shown.chars().count() + word.chars().count() + 2 > max_chars {
            break;
        }
        if !shown.is_empty() {
            shown.push(' ');
        }
        shown.push_str(word);
    }
    if shown.is_empty() {
        shown = clean.chars().take(max_chars - 1).collect();
    }
    shown.push(CUT);
    shown
}

fn with_separators(digits: &str) -> String {
    let mut out = String::with_capacity(digits.len() + digits.len() / 3);
    for (index, digit) in digits.chars().enumerate() {
        if index > 0 && (digits.len() - index).is_multiple_of(3) {
            out.push(',');
        }
        out.push(digit);
    }
    out
}

#[must_use]
pub fn number(value: f64) -> String {
    if !value.is_finite() {
        return "an unknown amount".to_owned();
    }
    let size = value.abs();
    let sign = if value < 0.0 { "-" } else { "" };
    if size >= 10.0 {
        return format!("{sign}{}", with_separators(&format!("{size:.0}")));
    }
    let shown = if size >= 1.0 { format!("{size:.1}") } else { format!("{size:.2}") };
    let trimmed = shown.trim_end_matches('0').trim_end_matches('.');
    if trimmed.is_empty() || trimmed == "0" { "0".to_owned() } else { format!("{sign}{trimmed}") }
}

#[must_use]
pub fn reported(comparison: crate::config::Comparison, limit: f64) -> String {
    let limit = number(limit);
    match comparison {
        crate::config::Comparison::Above => format!("garimpo reports more than {limit}"),
        crate::config::Comparison::AtLeast => format!("garimpo reports {limit} or more"),
        crate::config::Comparison::Below => format!("garimpo reports less than {limit}"),
        crate::config::Comparison::AtMost => format!("garimpo reports {limit} or less"),
    }
}

#[must_use]
pub fn count(value: f64, one: &str, many: &str) -> String {
    count_exact(value.round(), one, many)
}

#[must_use]
pub fn count_exact(value: f64, one: &str, many: &str) -> String {
    let shown = number(value);
    if shown == "1" { format!("1 {one}") } else { format!("{shown} {many}") }
}

#[must_use]
pub fn times(value: f64) -> String {
    match number(value.round()).as_str() {
        "1" => "once".to_owned(),
        "2" => "twice".to_owned(),
        shown => format!("{shown} times"),
    }
}

#[must_use]
pub fn percent(value: f64) -> String {
    if value > 0.0 && value < 1.0 {
        "under 1%".to_owned()
    } else {
        format!("{}%", number(value.round()))
    }
}

#[must_use]
pub fn lasting(minutes: f64) -> String {
    if !minutes.is_finite() || minutes < 1.0 {
        "less than a minute".to_owned()
    } else if minutes < 120.0 {
        count(minutes, "minute", "minutes")
    } else if minutes < 48.0 * 60.0 {
        count(minutes / 60.0, "hour", "hours")
    } else {
        count_exact(minutes / (24.0 * 60.0), "day", "days")
    }
}

fn period(text: &str) -> Option<String> {
    let digits = text.bytes().take_while(u8::is_ascii_digit).count();
    let (amount, rest) = text.split_at(digits);
    let amount: u32 = amount.parse().ok()?;
    let (one, many) = match rest.chars().next()? {
        'm' if !rest.starts_with("ms") => ("a minute", "minutes"),
        'h' => ("an hour", "hours"),
        'd' => ("a day", "days"),
        _ => return None,
    };
    Some(if amount == 1 { one.to_owned() } else { format!("{amount} {many}") })
}

#[must_use]
pub fn window(query: &str) -> Option<String> {
    let after = |mark: &str| {
        query
            .match_indices(mark)
            .find_map(|(at, _)| period(query[at + mark.len()..].trim_start_matches(' ')))
    };
    after("offset ").or_else(|| after("["))
}

#[must_use]
pub fn clock(at: time::OffsetDateTime) -> String {
    let utc = at.to_offset(time::UtcOffset::UTC);
    format!("{:02}:{:02}", utc.hour(), utc.minute())
}

#[must_use]
pub fn moment(at: time::OffsetDateTime) -> String {
    let utc = at.to_offset(time::UtcOffset::UTC);
    let month = utc.month().to_string();
    format!("{} UTC on {} {}", clock(at), &month[..3], utc.day())
}

#[must_use]
pub fn list(names: &[String]) -> String {
    match names {
        [] => String::new(),
        [only] => only.clone(),
        [before @ .., last] => format!("{} and {last}", before.join(", ")),
    }
}

#[must_use]
pub fn capital(text: &str) -> String {
    let mut characters = text.chars();
    let first_word = text.split(' ').next().unwrap_or_default();
    let is_name = first_word
        .chars()
        .any(|found| found.is_ascii_digit() || matches!(found, '-' | '_' | '.' | '/' | ':'));
    match characters.next() {
        Some(first) if !is_name => first.to_uppercase().collect::<String>() + characters.as_str(),
        _ => text.to_owned(),
    }
}

#[must_use]
pub fn uncapital(text: &str) -> String {
    let mut characters = text.chars();
    let first_word: Vec<char> = text.chars().take_while(|found| found.is_alphabetic()).collect();
    let is_plain = first_word.iter().skip(1).all(|found| found.is_lowercase());
    match characters.next() {
        Some(first) if is_plain => first.to_lowercase().collect::<String>() + characters.as_str(),
        _ => text.to_owned(),
    }
}

#[must_use]
pub fn spoken(identifier: &str) -> String {
    let characters: Vec<char> = identifier.chars().collect();
    let mut out = String::with_capacity(identifier.len() + 8);
    for (index, found) in characters.iter().enumerate() {
        let before = index.checked_sub(1).map(|at| characters[at]);
        let after = characters.get(index + 1);
        let starts_word = found.is_uppercase()
            && before.is_some_and(|before| {
                before.is_lowercase()
                    || (before.is_uppercase() && after.is_some_and(|after| after.is_lowercase()))
            });
        if starts_word && !out.ends_with(' ') {
            out.push(' ');
        }
        if matches!(found, '-' | '_' | ' ') {
            if !out.is_empty() && !out.ends_with(' ') {
                out.push(' ');
            }
        } else if starts_word && after.is_some_and(|after| after.is_lowercase()) {
            out.extend(found.to_lowercase());
        } else {
            out.push(*found);
        }
    }
    out.trim_end().to_owned()
}

#[must_use]
pub fn sentence(text: &str) -> String {
    let text = text.trim();
    let mut out = capital(text);
    if !out.ends_with(['.', '!', '?', '…']) {
        out.push('.');
    }
    out
}

#[cfg(test)]
mod tests {
    #[test]
    fn numbers_are_rounded_for_people() {
        let number = super::number;
        assert_eq!(number(3_022.0), "3,022");
        assert_eq!(number(1_234_567.8), "1,234,568");
        assert_eq!(number(11.0), "11");
        assert_eq!(number(3.004), "3");
        assert_eq!(number(3.24), "3.2");
        assert_eq!(number(0.25), "0.25");
        assert_eq!(number(0.001), "0");
        assert_eq!(number(-12.6), "-13");
        assert_eq!(super::percent(0.4), "under 1%");
        assert_eq!(super::percent(7.6), "8%");
        assert_eq!(super::times(1.0), "once");
        assert_eq!(super::times(3_022.0), "3,022 times");
        assert_eq!(super::count(1.0, "job", "jobs"), "1 job");
    }

    #[test]
    fn a_duration_uses_the_unit_that_people_use() {
        assert_eq!(super::lasting(0.2), "less than a minute");
        assert_eq!(super::lasting(1.0), "1 minute");
        assert_eq!(super::lasting(75.0), "75 minutes");
        assert_eq!(super::lasting(540.0), "9 hours");
        assert_eq!(super::lasting(4_320.0), "3 days");
        assert_eq!(super::lasting(3_600.0), "2.5 days");
    }

    #[test]
    fn the_window_comes_from_the_query() {
        let window = |query| super::window(query);
        assert_eq!(window("increase(up[1h])").as_deref(), Some("an hour"));
        assert_eq!(window("up - up[2h] offset 1h").as_deref(), Some("an hour"));
        assert_eq!(window("max_over_time(up[10m:1m])").as_deref(), Some("10 minutes"));
        assert_eq!(window("delta(size[1d])").as_deref(), Some("a day"));
        assert_eq!(window("up"), None);
    }

    #[test]
    fn a_long_name_loses_its_start_and_never_half_a_word() {
        let test = "worker::tests::integration::a_worker_that_went_away_gives_its_job_back";
        assert_eq!(super::short(test), "a_worker_that_went_away_gives_its_job_back");
        assert_eq!(super::short("elo"), "elo");
        let long = "word ".repeat(40);
        let fitted = super::fitting(&long, 21);
        assert_eq!(fitted, "word word word word…");
    }

    #[test]
    fn identifiers_are_read_as_words() {
        assert_eq!(super::spoken("KubePodCrashLooping"), "Kube pod crash looping");
        assert_eq!(super::spoken("checkout_latency-high"), "checkout latency high");
        assert_eq!(super::spoken("HTTPErrors"), "HTTP errors");
        assert_eq!(super::spoken("Public site is unreachable"), "Public site is unreachable");
        assert_eq!(super::capital("elo-web is down"), "elo-web is down");
        assert_eq!(super::sentence("the pool is empty"), "The pool is empty.");
    }
}
