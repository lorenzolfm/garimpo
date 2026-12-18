pub const ANNOTATIONS_MAX: usize = 100;
pub const ANNOTATION_MESSAGE_BYTES_MAX: usize = 1_024;
pub const ANNOTATION_TITLE_BYTES_MAX: usize = 256;
pub const ANNOTATION_PATH_BYTES_MAX: usize = 512;
pub const SUMMARY_JSON_BYTES_MAX: usize = 65_536;

const _: () = assert!(ANNOTATIONS_MAX > 0);
const _: () = assert!(ANNOTATION_MESSAGE_BYTES_MAX > 0);
const _: () = assert!(ANNOTATION_TITLE_BYTES_MAX > 0);
const _: () = assert!(ANNOTATION_PATH_BYTES_MAX > 0);
const _: () = assert!(SUMMARY_JSON_BYTES_MAX > 0);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AnnotationLevel {
    Notice,
    Warning,
    Failure,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
pub struct DiagnosticAnnotation {
    pub path: String,
    pub start_line: u32,
    pub end_line: u32,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub start_column: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub end_column: Option<u32>,
    pub annotation_level: AnnotationLevel,
    pub message: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
}

#[must_use]
pub fn extract_annotations(
    raw_logs: &str,
    masker: &crate::secrets::SecretMasker,
) -> Vec<DiagnosticAnnotation> {
    if raw_logs.is_empty() {
        return Vec::new();
    }
    let masked_first = masker.mask_str(raw_logs);
    let cleaned = crate::secrets::strip_ansi(&masked_first);
    let sanitized = masker.mask_str(&cleaned);

    let mut results = Vec::new();
    let mut seen = std::collections::HashSet::new();
    let mut pending_rustc: Option<(AnnotationLevel, String, Option<String>)> = None;

    for raw_line in sanitized.lines() {
        if results.len() >= ANNOTATIONS_MAX {
            break;
        }
        let line = raw_line.trim_end_matches('\r');
        if let Some(annotation) = parse_workflow_command(line) {
            pending_rustc = None;
            if seen.insert(annotation.clone()) {
                results.push(annotation);
            }
            continue;
        }
        if let Some((level, message, title)) = pending_rustc.take()
            && let Some(annotation) =
                parse_rustc_location_line(line, level, &message, title.as_deref())
        {
            if seen.insert(annotation.clone()) {
                results.push(annotation);
            }
            continue;
        }
        if let Some(header) = parse_rustc_header(line) {
            pending_rustc = Some(header);
            continue;
        }
        if let Some(annotation) = parse_compiler_line(line)
            && seen.insert(annotation.clone())
        {
            results.push(annotation);
        }
    }

    assert!(results.len() <= ANNOTATIONS_MAX);
    results
}

#[must_use]
pub fn build_annotations_summary_json(annotations: &[DiagnosticAnnotation]) -> Option<String> {
    if annotations.is_empty() {
        return None;
    }
    let mut summary = serde_json::Map::new();
    summary.insert("annotations".to_owned(), serde_json::Value::Array(Vec::new()));
    let mut used_bytes = serde_json::Value::Object(summary.clone()).to_string().len();
    let mut entries = Vec::new();
    for annotation in annotations.iter().take(ANNOTATIONS_MAX) {
        let Ok(entry) = serde_json::to_value(annotation) else {
            continue;
        };
        let extra = entry.to_string().len().saturating_add(1);
        if used_bytes.saturating_add(extra) > SUMMARY_JSON_BYTES_MAX {
            break;
        }
        used_bytes = used_bytes.saturating_add(extra);
        entries.push(entry);
    }
    if entries.is_empty() {
        return None;
    }
    summary.insert("annotations".to_owned(), serde_json::Value::Array(entries));
    let serialized = serde_json::Value::Object(summary).to_string();
    assert!(
        serialized.len() <= SUMMARY_JSON_BYTES_MAX,
        "annotations summary_json exceeded {} bytes: {}",
        SUMMARY_JSON_BYTES_MAX,
        serialized.len(),
    );
    Some(serialized)
}

#[must_use]
pub fn normalize_repo_relative_path(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty()
        || trimmed.contains("://")
        || trimmed.bytes().any(|byte| byte.is_ascii_control())
    {
        return None;
    }
    let replaced = trimmed.replace('\\', "/");
    let mut normalized = replaced.as_str();
    while let Some(stripped) = normalized.strip_prefix("./") {
        normalized = stripped;
    }
    if normalized.is_empty()
        || normalized.len() > ANNOTATION_PATH_BYTES_MAX
        || normalized.starts_with('/')
        || has_windows_drive_prefix(normalized)
    {
        return None;
    }
    for segment in normalized.split('/') {
        if segment.is_empty() || segment == "." || segment == ".." {
            return None;
        }
    }
    Some(normalized.to_owned())
}

fn has_windows_drive_prefix(path: &str) -> bool {
    let bytes = path.as_bytes();
    bytes.len() >= 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':'
}

fn truncate_utf8_bytes(input: &str, max_bytes: usize) -> String {
    if input.len() <= max_bytes {
        return input.to_owned();
    }
    let boundary = input.floor_char_boundary(max_bytes);
    input[..boundary].to_owned()
}

fn build_annotation(
    raw_path: &str,
    start_line: u32,
    end_line: u32,
    start_column: Option<u32>,
    end_column: Option<u32>,
    annotation_level: AnnotationLevel,
    raw_message: &str,
    raw_title: Option<&str>,
) -> Option<DiagnosticAnnotation> {
    let path = normalize_repo_relative_path(raw_path)?;
    if start_line == 0 || end_line < start_line {
        return None;
    }
    let trimmed_message = raw_message.trim();
    if trimmed_message.is_empty() {
        return None;
    }
    let message = truncate_utf8_bytes(trimmed_message, ANNOTATION_MESSAGE_BYTES_MAX);
    let title = raw_title
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(|value| truncate_utf8_bytes(value, ANNOTATION_TITLE_BYTES_MAX));
    let (start_column, end_column) = if start_line == end_line {
        match start_column.filter(|&col| col > 0) {
            Some(start_col) => {
                let end_col = end_column.filter(|&col| col >= start_col);
                (Some(start_col), end_col)
            },
            None => (None, None),
        }
    } else {
        (None, None)
    };
    Some(DiagnosticAnnotation {
        path,
        start_line,
        end_line,
        start_column,
        end_column,
        annotation_level,
        message,
        title,
    })
}

fn unescape_workflow_data(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let bytes = input.as_bytes();
    let mut index = 0;
    while index < bytes.len() {
        if bytes[index] == b'%' && index + 2 < bytes.len() {
            let code = &input[index..index + 3];
            if code.eq_ignore_ascii_case("%25") {
                out.push('%');
                index += 3;
                continue;
            }
            if code.eq_ignore_ascii_case("%0A") {
                out.push('\n');
                index += 3;
                continue;
            }
            if code.eq_ignore_ascii_case("%0D") {
                out.push('\r');
                index += 3;
                continue;
            }
        }
        let Some(ch) = input[index..].chars().next() else {
            break;
        };
        out.push(ch);
        index += ch.len_utf8();
    }
    out
}

fn unescape_workflow_property(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let bytes = input.as_bytes();
    let mut index = 0;
    while index < bytes.len() {
        if bytes[index] == b'%' && index + 2 < bytes.len() {
            let code = &input[index..index + 3];
            if code.eq_ignore_ascii_case("%25") {
                out.push('%');
                index += 3;
                continue;
            }
            if code.eq_ignore_ascii_case("%0A") {
                out.push('\n');
                index += 3;
                continue;
            }
            if code.eq_ignore_ascii_case("%0D") {
                out.push('\r');
                index += 3;
                continue;
            }
            if code.eq_ignore_ascii_case("%3A") {
                out.push(':');
                index += 3;
                continue;
            }
            if code.eq_ignore_ascii_case("%2C") {
                out.push(',');
                index += 3;
                continue;
            }
        }
        let Some(ch) = input[index..].chars().next() else {
            break;
        };
        out.push(ch);
        index += ch.len_utf8();
    }
    out
}

fn parse_workflow_command(line: &str) -> Option<DiagnosticAnnotation> {
    let trimmed = line.trim_start();
    let rest = trimmed.strip_prefix("::")?;
    let (header, raw_message) = rest.split_once("::")?;
    let (cmd, params_str) = match header.split_once(' ') {
        Some((command, params)) => (command, params.trim()),
        None => (header, ""),
    };
    let level = match cmd {
        "error" => AnnotationLevel::Failure,
        "warning" => AnnotationLevel::Warning,
        "notice" => AnnotationLevel::Notice,
        _ => return None,
    };

    let mut file: Option<String> = None;
    let mut line_num: Option<u32> = None;
    let mut end_line: Option<u32> = None;
    let mut col: Option<u32> = None;
    let mut end_col: Option<u32> = None;
    let mut title: Option<String> = None;

    if !params_str.is_empty() {
        for pair in params_str.split(',') {
            let Some((key, value)) = pair.split_once('=') else {
                continue;
            };
            let key = key.trim();
            let value = unescape_workflow_property(value.trim());
            match key {
                "file" => file = Some(value),
                "line" => line_num = value.parse::<u32>().ok(),
                "endLine" => end_line = value.parse::<u32>().ok(),
                "col" => col = value.parse::<u32>().ok(),
                "endColumn" => end_col = value.parse::<u32>().ok(),
                "title" => title = Some(value),
                _ => {},
            }
        }
    }

    let path = file?;
    let start_line = line_num?;
    let end_line = end_line.unwrap_or(start_line);
    let message = unescape_workflow_data(raw_message);
    build_annotation(&path, start_line, end_line, col, end_col, level, &message, title.as_deref())
}

fn parse_rustc_header(line: &str) -> Option<(AnnotationLevel, String, Option<String>)> {
    let trimmed = line.trim_start();
    let (level, after_prefix) = if let Some(rest) = trimmed.strip_prefix("error") {
        (AnnotationLevel::Failure, rest)
    } else {
        let rest = trimmed.strip_prefix("warning")?;
        (AnnotationLevel::Warning, rest)
    };

    let (title, message) = if let Some(rest) = after_prefix.strip_prefix('[') {
        let (code, tail) = rest.split_once("]: ")?;
        let code = code.trim();
        let title = if code.is_empty() { None } else { Some(code.to_owned()) };
        (title, tail)
    } else {
        let tail = after_prefix.strip_prefix(": ")?;
        (None, tail)
    };

    let message = message.trim();
    if message.is_empty() {
        return None;
    }
    Some((level, message.to_owned(), title))
}

fn parse_rustc_location_line(
    line: &str,
    level: AnnotationLevel,
    message: &str,
    title: Option<&str>,
) -> Option<DiagnosticAnnotation> {
    let rest = line.trim_start().strip_prefix("--> ")?;
    let (path, line_num, col) = parse_location_spec(rest.trim())?;
    build_annotation(path, line_num, line_num, col, None, level, message, title)
}

fn parse_location_spec(spec: &str) -> Option<(&str, u32, Option<u32>)> {
    let (before_last, last) = spec.rsplit_once(':')?;
    let last_num = last.parse::<u32>().ok()?;
    if let Some((path, maybe_line)) = before_last.rsplit_once(':')
        && let Ok(line_num) = maybe_line.parse::<u32>()
    {
        return Some((path, line_num, Some(last_num)));
    }
    Some((before_last, last_num, None))
}

fn parse_compiler_line(line: &str) -> Option<DiagnosticAnnotation> {
    let trimmed = line.trim_start();
    let (loc_part, rest) = trimmed.split_once(": ")?;
    let (path, line_num, col) = parse_location_spec(loc_part)?;
    let (level, title, message) = parse_severity_and_message(rest)?;
    build_annotation(path, line_num, line_num, col, None, level, message, title)
}

fn parse_severity_and_message(rest: &str) -> Option<(AnnotationLevel, Option<&str>, &str)> {
    let trimmed = rest.trim_start();
    if let Some(after) = trimmed.strip_prefix("fatal error:") {
        return Some((AnnotationLevel::Failure, Some("fatal error"), after.trim()));
    }
    if let Some(after) = trimmed.strip_prefix("error") {
        if let Some(bracketed) = after.strip_prefix('[')
            && let Some((code, msg)) = bracketed.split_once("]:")
        {
            let title = (!code.trim().is_empty()).then_some(code.trim());
            return Some((AnnotationLevel::Failure, title, msg.trim()));
        }
        if let Some(msg) = after.strip_prefix(':') {
            return Some((AnnotationLevel::Failure, None, msg.trim()));
        }
        if let Some(space_rest) = after.strip_prefix(' ')
            && let Some((code, msg)) = space_rest.split_once(':')
            && !code.is_empty()
            && code.len() <= 32
            && code.bytes().all(|byte| byte.is_ascii_alphanumeric() || byte == b'_' || byte == b'-')
        {
            return Some((AnnotationLevel::Failure, Some(code), msg.trim()));
        }
    }
    if let Some(after) = trimmed.strip_prefix("warning") {
        if let Some(bracketed) = after.strip_prefix('[')
            && let Some((code, msg)) = bracketed.split_once("]:")
        {
            let title = (!code.trim().is_empty()).then_some(code.trim());
            return Some((AnnotationLevel::Warning, title, msg.trim()));
        }
        if let Some(msg) = after.strip_prefix(':') {
            return Some((AnnotationLevel::Warning, None, msg.trim()));
        }
        if let Some(space_rest) = after.strip_prefix(' ')
            && let Some((code, msg)) = space_rest.split_once(':')
            && !code.is_empty()
            && code.len() <= 32
            && code.bytes().all(|byte| byte.is_ascii_alphanumeric() || byte == b'_' || byte == b'-')
        {
            return Some((AnnotationLevel::Warning, Some(code), msg.trim()));
        }
    }
    if let Some(after) = trimmed.strip_prefix("note:") {
        return Some((AnnotationLevel::Notice, None, after.trim()));
    }
    None
}

#[cfg(test)]
mod tests {
    #[test]
    fn parses_github_workflow_commands_with_escaping_and_columns() {
        let logs = concat!(
            "::error file=./src/lib.rs,line=12,endLine=12,col=4,endColumn=9,",
            "title=Clippy%3A lint::bad%25value%0Aline2\n",
            "::warning file=src\\main.rs,line=20::unused variable\n",
            "::notice file=README.md,line=1,endLine=3,col=2::multi-line notice ignores col\n",
        );
        let annotations =
            crate::annotations::extract_annotations(logs, &crate::secrets::SecretMasker::empty());
        assert_eq!(annotations.len(), 3);
        assert_eq!(
            annotations[0],
            crate::annotations::DiagnosticAnnotation {
                path: "src/lib.rs".to_owned(),
                start_line: 12,
                end_line: 12,
                start_column: Some(4),
                end_column: Some(9),
                annotation_level: crate::annotations::AnnotationLevel::Failure,
                message: "bad%value\nline2".to_owned(),
                title: Some("Clippy: lint".to_owned()),
            }
        );
        assert_eq!(
            annotations[1],
            crate::annotations::DiagnosticAnnotation {
                path: "src/main.rs".to_owned(),
                start_line: 20,
                end_line: 20,
                start_column: None,
                end_column: None,
                annotation_level: crate::annotations::AnnotationLevel::Warning,
                message: "unused variable".to_owned(),
                title: None,
            }
        );
        assert_eq!(
            annotations[2],
            crate::annotations::DiagnosticAnnotation {
                path: "README.md".to_owned(),
                start_line: 1,
                end_line: 3,
                start_column: None,
                end_column: None,
                annotation_level: crate::annotations::AnnotationLevel::Notice,
                message: "multi-line notice ignores col".to_owned(),
                title: None,
            }
        );
    }

    #[test]
    fn parses_rustc_multiline_and_single_line_compiler_diagnostics() {
        let logs = "\
\x1b[1;31merror[E0308]\x1b[0m: mismatched types\n\
  --> src/github.rs:42:10\n\
warning: unused variable: `foo`\n\
  --> worker/src/step.rs:108:9\n\
src/main.c:15:3: warning: implicit declaration\n\
src/app.ts:9:2: error TS2322: Type 'number' is not assignable to type 'string'\n\
scripts/check.sh:7: note: consider quoting\n\
2026-12-18 12:34:56: not a diagnostic\n";
        let annotations =
            crate::annotations::extract_annotations(logs, &crate::secrets::SecretMasker::empty());
        assert_eq!(annotations.len(), 5);
        assert_eq!(annotations[0].path, "src/github.rs");
        assert_eq!(annotations[0].start_line, 42);
        assert_eq!(annotations[0].start_column, Some(10));
        assert_eq!(annotations[0].annotation_level, crate::annotations::AnnotationLevel::Failure);
        assert_eq!(annotations[0].title.as_deref(), Some("E0308"));
        assert_eq!(annotations[0].message, "mismatched types");

        assert_eq!(annotations[1].path, "worker/src/step.rs");
        assert_eq!(annotations[1].start_line, 108);
        assert_eq!(annotations[1].annotation_level, crate::annotations::AnnotationLevel::Warning);
        assert_eq!(annotations[1].message, "unused variable: `foo`");

        assert_eq!(annotations[2].path, "src/main.c");
        assert_eq!(annotations[2].start_line, 15);
        assert_eq!(annotations[2].start_column, Some(3));
        assert_eq!(annotations[2].annotation_level, crate::annotations::AnnotationLevel::Warning);

        assert_eq!(annotations[3].path, "src/app.ts");
        assert_eq!(annotations[3].title.as_deref(), Some("TS2322"));
        assert_eq!(annotations[3].annotation_level, crate::annotations::AnnotationLevel::Failure);

        assert_eq!(annotations[4].path, "scripts/check.sh");
        assert_eq!(annotations[4].start_line, 7);
        assert_eq!(annotations[4].start_column, None);
        assert_eq!(annotations[4].annotation_level, crate::annotations::AnnotationLevel::Notice);
    }

    #[test]
    fn masks_secrets_including_secrets_split_by_ansi_escapes() {
        let secret = crate::secrets::SecretValue::new("ghp_SuperSecretToken987654321");
        let masker = crate::secrets::SecretMasker::from_secrets([&secret]).unwrap();
        let logs = concat!(
            "::error file=src/auth.rs,line=5,title=token ghp_SuperSecretToken987654321::",
            "leaked ghp_Super\x1b[31mSecretToken987654321\x1b[0m\n",
        );
        let annotations = crate::annotations::extract_annotations(logs, &masker);
        assert_eq!(annotations.len(), 1);
        assert!(!annotations[0].message.contains("ghp_SuperSecretToken987654321"));
        assert!(annotations[0].message.contains("[REDACTED]"));
        assert!(
            !annotations[0].title.as_deref().unwrap().contains("ghp_SuperSecretToken987654321")
        );
    }

    #[test]
    fn drops_invalid_paths_zero_lines_and_inverted_bounds() {
        let logs = "\
::error file=/etc/passwd,line=1::absolute path\n\
::error file=../outside.rs,line=1::traversal\n\
::error file=src/../secret.rs,line=1::inner traversal\n\
::error file=C:/Windows/win.ini,line=1::windows drive\n\
::error file=src/lib.rs,line=0::zero line\n\
::error file=src/lib.rs,line=10,endLine=5::inverted range\n\
::error file=src/lib.rs,line=3::   \n\
::error file=././src/ok.rs,line=7::valid\n";
        let annotations =
            crate::annotations::extract_annotations(logs, &crate::secrets::SecretMasker::empty());
        assert_eq!(annotations.len(), 1);
        assert_eq!(annotations[0].path, "src/ok.rs");
        assert_eq!(annotations[0].start_line, 7);
    }

    #[test]
    fn caps_count_truncates_long_messages_and_bounds_summary_json() {
        let mut logs = String::new();
        let long_msg = "x".repeat(crate::annotations::ANNOTATION_MESSAGE_BYTES_MAX + 500);
        for line_num in 1..=150_u32 {
            let line = format!("::error file=src/big.rs,line={line_num}::{long_msg}\n");
            logs.push_str(&line);
        }
        let annotations =
            crate::annotations::extract_annotations(&logs, &crate::secrets::SecretMasker::empty());
        assert_eq!(annotations.len(), crate::annotations::ANNOTATIONS_MAX);
        assert!(
            annotations
                .iter()
                .all(|item| item.message.len() <= crate::annotations::ANNOTATION_MESSAGE_BYTES_MAX)
        );
        let summary_json =
            crate::annotations::build_annotations_summary_json(&annotations).unwrap();
        assert!(summary_json.len() <= crate::annotations::SUMMARY_JSON_BYTES_MAX);
        let parsed: serde_json::Value = serde_json::from_str(&summary_json).unwrap();
        let arr = parsed["annotations"].as_array().unwrap();
        assert_ne!(arr.len(), 0);
        assert!(arr.len() <= crate::annotations::ANNOTATIONS_MAX);
    }
}
