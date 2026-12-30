pub const CRASH_HASH_MIN_HEX_LEN: usize = 8;
pub const CRASH_HASH_MAX_HEX_LEN: usize = crate::layout::SHA256_HEX_LEN;
pub const ERROR_LINES_MAX: usize = 128;
pub const ARTIFACT_PATHS_MAX: usize = 256;
pub const STAT_LINE_TOKENS_MAX: usize = 64;
pub const LOG_LINES_MAX: usize = 100_000;
pub const ERROR_LINE_BYTES_MAX: usize = 4_096;
pub const ARTIFACT_PATH_BYTES_MAX: usize = 4_096;
pub const STACK_FRAMES_MAX: usize = 64;
pub const STACK_FRAME_BYTES_MAX: usize = 512;
pub const SIGNATURE_FRAMES_MAX: usize = 5;
pub const CRASH_SIGNATURE_HASH_LEN: usize = 16;

const ASCII_U64_DIGITS_MAX: usize = 20;
const ERROR_DISPLAY_LINES_MAX: usize = 8;
const LOG_HEAD_LINES_MAX: usize = LOG_LINES_MAX / 4;
const LOG_TAIL_LINES_MAX: usize = LOG_LINES_MAX - LOG_HEAD_LINES_MAX;

const _: () = assert!(CRASH_HASH_MIN_HEX_LEN <= CRASH_HASH_MAX_HEX_LEN);
const _: () = assert!(CRASH_HASH_MAX_HEX_LEN == crate::layout::SHA256_HEX_LEN);
const _: () = assert!(ERROR_LINES_MAX > 0);
const _: () = assert!(ARTIFACT_PATHS_MAX > 0);
const _: () = assert!(STAT_LINE_TOKENS_MAX >= 16);
const _: () = assert!(LOG_LINES_MAX > 0);
const _: () = assert!(LOG_HEAD_LINES_MAX > 0);
const _: () = assert!(LOG_TAIL_LINES_MAX > 0);
const _: () = assert!(LOG_HEAD_LINES_MAX + LOG_TAIL_LINES_MAX == LOG_LINES_MAX);
const _: () = assert!(ERROR_LINE_BYTES_MAX > 0);
const _: () = assert!(ARTIFACT_PATH_BYTES_MAX > 0);
const _: () = assert!(STACK_FRAMES_MAX > 0);
const _: () = assert!(STACK_FRAME_BYTES_MAX > 0);
const _: () = assert!(SIGNATURE_FRAMES_MAX > 0);
const _: () = assert!(CRASH_SIGNATURE_HASH_LEN > 0);
const _: () = assert!(CRASH_SIGNATURE_HASH_LEN <= crate::layout::SHA256_HEX_LEN);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CrashKind {
    Panic,
    Asan,
    Oom,
    Timeout,
    Leak,
    SlowUnit,
    Crash,
}

impl CrashKind {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Panic => "panic",
            Self::Asan => "asan",
            Self::Oom => "oom",
            Self::Timeout => "timeout",
            Self::Leak => "leak",
            Self::SlowUnit => "slow_unit",
            Self::Crash => "crash",
        }
    }

    pub fn parse(value: &str) -> Result<Self, CrashNameError> {
        if value.eq_ignore_ascii_case("panic") {
            return Ok(Self::Panic);
        }
        if value.eq_ignore_ascii_case("asan") {
            return Ok(Self::Asan);
        }
        if value.eq_ignore_ascii_case("oom") || value.eq_ignore_ascii_case("out-of-memory") {
            return Ok(Self::Oom);
        }
        if value.eq_ignore_ascii_case("timeout") {
            return Ok(Self::Timeout);
        }
        if value.eq_ignore_ascii_case("leak") {
            return Ok(Self::Leak);
        }
        if value.eq_ignore_ascii_case("slow_unit") || value.eq_ignore_ascii_case("slow-unit") {
            return Ok(Self::SlowUnit);
        }
        if value.eq_ignore_ascii_case("crash") || value.eq_ignore_ascii_case("deadly-signal") {
            return Ok(Self::Crash);
        }
        Err(CrashNameError::UnknownKind(value.to_owned()))
    }

    const fn priority(self) -> u8 {
        match self {
            Self::Panic => 7,
            Self::Asan => 6,
            Self::Oom => 5,
            Self::Timeout => 4,
            Self::Leak => 3,
            Self::Crash => 2,
            Self::SlowUnit => 1,
        }
    }
}

impl std::fmt::Display for CrashKind {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(self.as_str())
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CrashNameError {
    InvalidFormat,
    TooLong { len: usize, max: usize },
    InvalidTarget,
    InvalidCommit,
    UnknownKind(String),
    InvalidHash,
}

impl std::fmt::Display for CrashNameError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::InvalidFormat => {
                formatter.write_str("crash name must match <target>-<commit>-<kind>-<hash>")
            },
            Self::TooLong { len, max } => {
                write!(formatter, "crash name length {len} exceeds maximum of {max} bytes")
            },
            Self::InvalidTarget => formatter.write_str("invalid target name in crash artifact"),
            Self::InvalidCommit => formatter.write_str("invalid commit hash in crash artifact"),
            Self::UnknownKind(kind) => write!(formatter, "unknown crash kind '{kind}'"),
            Self::InvalidHash => formatter.write_str("invalid artifact hash in crash artifact"),
        }
    }
}

impl std::error::Error for CrashNameError {}

#[derive(Debug, Clone, PartialEq, Eq, Hash, serde::Serialize)]
pub struct CrashArtifactName {
    target: String,
    commit: String,
    kind: CrashKind,
    hash: String,
}

impl CrashArtifactName {
    pub fn new(
        target: &str,
        commit: &str,
        kind: CrashKind,
        hash: &str,
    ) -> Result<Self, CrashNameError> {
        if crate::layout::validate_component(target, "target").is_err() || target.ends_with('-') {
            return Err(CrashNameError::InvalidTarget);
        }
        if crate::layout::validate_hex(
            commit,
            "commit",
            crate::layout::COMMIT_MIN_HEX_LEN,
            crate::layout::COMMIT_MAX_HEX_LEN,
        )
        .is_err()
        {
            return Err(CrashNameError::InvalidCommit);
        }
        if crate::layout::validate_hex(hash, "hash", CRASH_HASH_MIN_HEX_LEN, CRASH_HASH_MAX_HEX_LEN)
            .is_err()
        {
            return Err(CrashNameError::InvalidHash);
        }

        let formatted_len = target
            .len()
            .saturating_add(1)
            .saturating_add(commit.len())
            .saturating_add(1)
            .saturating_add(kind.as_str().len())
            .saturating_add(1)
            .saturating_add(hash.len());
        if formatted_len > crate::layout::SEGMENT_BYTES_MAX {
            return Err(CrashNameError::TooLong {
                len: formatted_len,
                max: crate::layout::SEGMENT_BYTES_MAX,
            });
        }

        Ok(Self {
            target: target.to_owned(),
            commit: commit.to_ascii_lowercase(),
            kind,
            hash: hash.to_ascii_lowercase(),
        })
    }

    pub fn parse(name: &str) -> Result<Self, CrashNameError> {
        if name.len() > crate::layout::SEGMENT_BYTES_MAX {
            return Err(CrashNameError::TooLong {
                len: name.len(),
                max: crate::layout::SEGMENT_BYTES_MAX,
            });
        }
        if name.is_empty()
            || name.contains('/')
            || name.contains('\\')
            || name.bytes().any(|byte| byte < 0x20 || byte == 0x7f)
        {
            return Err(CrashNameError::InvalidFormat);
        }

        let (before_hash, hash) = name.rsplit_once('-').ok_or(CrashNameError::InvalidFormat)?;
        if crate::layout::validate_hex(hash, "hash", CRASH_HASH_MIN_HEX_LEN, CRASH_HASH_MAX_HEX_LEN)
            .is_err()
        {
            return Err(CrashNameError::InvalidHash);
        }

        let (before_kind, kind) = split_crash_kind(before_hash)?;
        let (target, commit) = before_kind.rsplit_once('-').ok_or(CrashNameError::InvalidFormat)?;

        Self::new(target, commit, kind, hash)
    }

    #[must_use]
    pub fn target(&self) -> &str {
        &self.target
    }

    #[must_use]
    pub fn commit(&self) -> &str {
        &self.commit
    }

    #[must_use]
    pub const fn kind(&self) -> CrashKind {
        self.kind
    }

    #[must_use]
    pub fn hash(&self) -> &str {
        &self.hash
    }
}

impl<'de> serde::Deserialize<'de> for CrashArtifactName {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        #[derive(serde::Deserialize)]
        struct RawCrashArtifactName {
            target: String,
            commit: String,
            kind: CrashKind,
            hash: String,
        }

        let raw = <RawCrashArtifactName as serde::Deserialize>::deserialize(deserializer)?;
        Self::new(&raw.target, &raw.commit, raw.kind, &raw.hash).map_err(serde::de::Error::custom)
    }
}

pub fn parse_crash_name(name: &str) -> Result<CrashArtifactName, CrashNameError> {
    CrashArtifactName::parse(name)
}

fn split_crash_kind(before_hash: &str) -> Result<(&str, CrashKind), CrashNameError> {
    const HYPHENATED_KINDS: [(&str, CrashKind); 3] = [
        ("-slow-unit", CrashKind::SlowUnit),
        ("-out-of-memory", CrashKind::Oom),
        ("-deadly-signal", CrashKind::Crash),
    ];

    for (suffix, kind) in HYPHENATED_KINDS {
        if let Some(prefix_len) = before_hash.len().checked_sub(suffix.len())
            && before_hash.is_char_boundary(prefix_len)
            && before_hash[prefix_len..].eq_ignore_ascii_case(suffix)
        {
            return Ok((&before_hash[..prefix_len], kind));
        }
    }

    let (before_kind, kind_str) =
        before_hash.rsplit_once('-').ok_or(CrashNameError::InvalidFormat)?;
    let kind = CrashKind::parse(kind_str)?;
    Ok((before_kind, kind))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct LibFuzzerStats {
    pub executions: u64,
    pub coverage_edges: u64,
    pub features: u64,
    pub corpus_count: u64,
    pub corpus_bytes: u64,
    pub execs_per_sec: u64,
    pub rss_mb: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct LibFuzzerReport {
    pub stats: Option<LibFuzzerStats>,
    pub completed: bool,
    pub crash_kind: Option<CrashKind>,
    pub error_summary: Option<String>,
    pub error_lines: Vec<String>,
    pub artifact_paths: Vec<String>,
    #[serde(default)]
    pub stack_frames: Vec<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ErrorLineRole {
    Panic,
    ErrorHeader,
    Summary,
    Detail,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum StatKey {
    Cov,
    Ft,
    Corp,
    ExecsPerSec,
    Rss,
}

fn parse_stat_line_with_event(line: &str) -> Option<(LibFuzzerStats, bool)> {
    let mut tokens = line.split_whitespace();
    let first = tokens.next()?;
    let executions = parse_ascii_u64(first.strip_prefix('#')?)?;
    let event = tokens.next()?;
    let is_done = event == "DONE";

    let mut coverage_edges = None;
    let mut features = None;
    let mut corpus = None;
    let mut execs_per_sec = None;
    let mut rss_mb = None;
    let mut seen_tokens: usize = 0;
    let mut pending_key: Option<StatKey> = None;

    for token in tokens {
        seen_tokens += 1;
        if seen_tokens > STAT_LINE_TOKENS_MAX {
            return None;
        }
        if let Some(key) = pending_key.take() {
            match key {
                StatKey::Cov => coverage_edges = parse_ascii_u64(token),
                StatKey::Ft => features = parse_ascii_u64(token),
                StatKey::Corp => corpus = parse_corpus_pair(token),
                StatKey::ExecsPerSec => execs_per_sec = parse_ascii_u64(token),
                StatKey::Rss => rss_mb = parse_rss_mb(token),
            }
            continue;
        }
        pending_key = match token {
            "cov:" => {
                coverage_edges = None;
                Some(StatKey::Cov)
            },
            "ft:" => {
                features = None;
                Some(StatKey::Ft)
            },
            "corp:" => {
                corpus = None;
                Some(StatKey::Corp)
            },
            "exec/s:" => {
                execs_per_sec = None;
                Some(StatKey::ExecsPerSec)
            },
            "rss:" => {
                rss_mb = None;
                Some(StatKey::Rss)
            },
            _ => None,
        };
    }

    let (corpus_count, corpus_bytes) = corpus?;
    Some((
        LibFuzzerStats {
            executions,
            coverage_edges: coverage_edges?,
            features: features?,
            corpus_count,
            corpus_bytes,
            execs_per_sec: execs_per_sec?,
            rss_mb: rss_mb?,
        },
        is_done,
    ))
}

fn parse_ascii_u64(value: &str) -> Option<u64> {
    if value.is_empty()
        || value.len() > ASCII_U64_DIGITS_MAX
        || !value.bytes().all(|byte| byte.is_ascii_digit())
    {
        return None;
    }
    value.parse::<u64>().ok()
}

fn split_number_and_unit(value: &str) -> (&str, &str) {
    let split = value.bytes().position(|byte| !byte.is_ascii_digit()).unwrap_or(value.len());
    value.split_at(split)
}

fn parse_corpus_pair(value: &str) -> Option<(u64, u64)> {
    let (count_str, size_str) = value.split_once('/')?;
    let count = parse_ascii_u64(count_str)?;
    let bytes = parse_byte_size(size_str)?;
    Some((count, bytes))
}

fn parse_byte_size(value: &str) -> Option<u64> {
    let (digits, unit) = split_number_and_unit(value);
    let number = parse_ascii_u64(digits)?;
    if unit.eq_ignore_ascii_case("gb") {
        return number.checked_mul(1024 * 1024 * 1024);
    }
    if unit.eq_ignore_ascii_case("mb") {
        return number.checked_mul(1024 * 1024);
    }
    if unit.eq_ignore_ascii_case("kb") {
        return number.checked_mul(1024);
    }
    if unit.is_empty() || unit.eq_ignore_ascii_case("b") {
        return Some(number);
    }
    None
}

fn parse_rss_mb(value: &str) -> Option<u64> {
    let (digits, unit) = split_number_and_unit(value);
    let number = parse_ascii_u64(digits)?;
    if unit.is_empty() || unit.eq_ignore_ascii_case("mb") {
        return Some(number);
    }
    if unit.eq_ignore_ascii_case("gb") {
        return number.checked_mul(1024);
    }
    if unit.eq_ignore_ascii_case("kb") {
        return Some(floor_div_u64(number, 1024));
    }
    if unit.eq_ignore_ascii_case("b") {
        return Some(floor_div_u64(number, 1024 * 1024));
    }
    None
}

fn floor_div_u64(dividend: u64, divisor: u64) -> u64 {
    assert!(divisor > 0);
    dividend / divisor
}

fn truncate_utf8(value: &str, max_bytes: usize) -> &str {
    if value.len() <= max_bytes {
        return value;
    }
    let mut end = max_bytes;
    while end > 0 && !value.is_char_boundary(end) {
        end -= 1;
    }
    &value[..end]
}

#[derive(Default)]
struct LogParserState {
    stats: Option<LibFuzzerStats>,
    completed: bool,
    crash_kind: Option<CrashKind>,
    inferred_artifact_kind: Option<CrashKind>,
    panic_summary: Option<String>,
    primary_error: Option<(CrashKind, String)>,
    summary_line: Option<(CrashKind, String)>,
    error_lines: Vec<String>,
    artifact_paths: Vec<String>,
    stack_frames: Vec<String>,
    in_rust_backtrace: bool,
    scanned_lines: usize,
}

impl LogParserState {
    fn scan_lines<'a, I>(&mut self, iter: I, line_budget: usize)
    where
        I: IntoIterator<Item = &'a str>,
    {
        let mut lines = iter.into_iter().peekable();
        let mut window_scanned = 0_usize;

        while window_scanned < line_budget
            && let Some(raw_line) = lines.next()
        {
            window_scanned = window_scanned.saturating_add(1);
            self.scanned_lines = self.scanned_lines.saturating_add(1);
            let trimmed = raw_line.trim();
            if let Some((parsed, is_done)) = parse_stat_line_with_event(trimmed) {
                self.in_rust_backtrace = false;
                self.stats = Some(parsed);
                if is_done {
                    self.completed = true;
                }
                continue;
            }

            if let Some((_, path)) = trimmed.split_once("Test unit written to ") {
                self.in_rust_backtrace = false;
                let candidate = truncate_utf8(path.trim(), ARTIFACT_PATH_BYTES_MAX);
                if !candidate.is_empty() {
                    if let Some(inferred) = infer_kind_from_artifact_path(candidate) {
                        update_crash_kind(&mut self.inferred_artifact_kind, inferred);
                    }
                    if self.artifact_paths.len() < ARTIFACT_PATHS_MAX {
                        self.artifact_paths.push(candidate.to_owned());
                    }
                }
                continue;
            }

            if trimmed == "stack backtrace:" {
                self.in_rust_backtrace = true;
                continue;
            }

            if self.in_rust_backtrace {
                if is_rust_backtrace_frame(trimmed) {
                    let mut frame = truncate_utf8(trimmed, STACK_FRAME_BYTES_MAX).to_owned();
                    if window_scanned < line_budget
                        && let Some(&next_line) = lines.peek()
                    {
                        let next_trimmed = next_line.trim();
                        if next_trimmed.starts_with("at ") {
                            let consumed = lines.next();
                            assert!(consumed.is_some());
                            window_scanned = window_scanned.saturating_add(1);
                            self.scanned_lines = self.scanned_lines.saturating_add(1);
                            let suffix = format!(" ({next_trimmed})");
                            if frame.len() < STACK_FRAME_BYTES_MAX {
                                let remaining = STACK_FRAME_BYTES_MAX.saturating_sub(frame.len());
                                frame.push_str(truncate_utf8(&suffix, remaining));
                            }
                        }
                    }
                    push_bounded(&mut self.stack_frames, frame, STACK_FRAMES_MAX);
                    continue;
                }
                self.in_rust_backtrace = false;
            }

            if is_sanitizer_frame(trimmed) {
                let bounded_frame = truncate_utf8(trimmed, STACK_FRAME_BYTES_MAX);
                push_bounded(&mut self.stack_frames, bounded_frame.to_owned(), STACK_FRAMES_MAX);
            }

            if let Some((kind, role)) = classify_error_line(trimmed) {
                let bounded_line = truncate_utf8(trimmed, ERROR_LINE_BYTES_MAX);
                update_crash_kind(&mut self.crash_kind, kind);
                push_bounded(&mut self.error_lines, bounded_line.to_owned(), ERROR_LINES_MAX);

                match role {
                    ErrorLineRole::Panic => {
                        let mut combined = bounded_line.to_owned();
                        if trimmed.ends_with(':')
                            && window_scanned < line_budget
                            && let Some(&next_line) = lines.peek()
                        {
                            let next_trimmed = next_line.trim();
                            if is_panic_message_continuation(next_trimmed) {
                                let consumed = lines.next();
                                assert!(consumed.is_some());
                                window_scanned = window_scanned.saturating_add(1);
                                self.scanned_lines = self.scanned_lines.saturating_add(1);
                                let bounded_next =
                                    truncate_utf8(next_trimmed, ERROR_LINE_BYTES_MAX);
                                push_bounded(
                                    &mut self.error_lines,
                                    bounded_next.to_owned(),
                                    ERROR_LINES_MAX,
                                );
                                if combined.len() < ERROR_LINE_BYTES_MAX {
                                    combined.push(' ');
                                    let remaining =
                                        ERROR_LINE_BYTES_MAX.saturating_sub(combined.len());
                                    combined.push_str(truncate_utf8(bounded_next, remaining));
                                }
                            }
                        }
                        if self.panic_summary.is_none() {
                            self.panic_summary = Some(combined);
                        }
                    },
                    ErrorLineRole::ErrorHeader => {
                        update_prioritized_line(&mut self.primary_error, kind, bounded_line);
                    },
                    ErrorLineRole::Summary => {
                        update_prioritized_line(&mut self.summary_line, kind, bounded_line);
                    },
                    ErrorLineRole::Detail => {},
                }
            }
        }
    }
}

#[must_use]
pub fn parse_log(log: &str) -> LibFuzzerReport {
    let mut state = LogParserState::default();
    let has_overflow = log.lines().nth(LOG_LINES_MAX).is_some();

    if has_overflow {
        state.scan_lines(log.lines().take(LOG_HEAD_LINES_MAX), LOG_HEAD_LINES_MAX);
        state.in_rust_backtrace = false;
        let mut tail_lines: Vec<&str> = log.lines().rev().take(LOG_TAIL_LINES_MAX).collect();
        tail_lines.reverse();
        state.scan_lines(tail_lines, LOG_TAIL_LINES_MAX);
    } else {
        state.scan_lines(log.lines(), LOG_LINES_MAX);
    }

    assert!(state.scanned_lines <= LOG_LINES_MAX);

    let crash_kind = state.crash_kind.or(state.inferred_artifact_kind);

    let error_summary = state
        .panic_summary
        .or_else(|| state.primary_error.map(|(_, line)| line))
        .or_else(|| state.summary_line.map(|(_, line)| line))
        .or_else(|| state.error_lines.first().cloned());

    assert!(state.error_lines.len() <= ERROR_LINES_MAX);
    assert!(state.artifact_paths.len() <= ARTIFACT_PATHS_MAX);
    assert!(state.stack_frames.len() <= STACK_FRAMES_MAX);
    if error_summary.is_some() {
        assert!(crash_kind.is_some());
    }

    LibFuzzerReport {
        stats: state.stats,
        completed: state.completed,
        crash_kind,
        error_summary,
        error_lines: state.error_lines,
        artifact_paths: state.artifact_paths,
        stack_frames: state.stack_frames,
    }
}

#[must_use]
pub fn format_stack_lines(
    error_summary: Option<&str>,
    error_lines: &[String],
    stack_frames: &[String],
) -> Vec<String> {
    let mut out = Vec::new();
    if let Some(summary) = error_summary.map(str::trim).filter(|s| !s.is_empty()) {
        push_bounded(
            &mut out,
            truncate_utf8(summary, STACK_FRAME_BYTES_MAX).to_owned(),
            STACK_FRAMES_MAX,
        );
    }
    let mut added_error_lines = 0_usize;
    for line in error_lines.iter().take(ERROR_LINES_MAX) {
        if added_error_lines >= ERROR_DISPLAY_LINES_MAX || out.len() >= STACK_FRAMES_MAX {
            break;
        }
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let bounded = truncate_utf8(trimmed, STACK_FRAME_BYTES_MAX);
        if out.iter().any(|existing| existing == bounded || existing.contains(bounded)) {
            continue;
        }
        out.push(bounded.to_owned());
        added_error_lines = added_error_lines.saturating_add(1);
    }
    for frame in stack_frames.iter().take(STACK_FRAMES_MAX) {
        if out.len() >= STACK_FRAMES_MAX {
            break;
        }
        let trimmed = frame.trim();
        if trimmed.is_empty() {
            continue;
        }
        out.push(truncate_utf8(trimmed, STACK_FRAME_BYTES_MAX).to_owned());
    }
    assert!(out.len() <= STACK_FRAMES_MAX);
    out
}

#[must_use]
pub fn crash_signature(
    target: &str,
    kind: CrashKind,
    error_summary: Option<&str>,
    stack_frames: &[String],
    sha256_hex: &str,
) -> String {
    let normalized_frames: Vec<String> = stack_frames
        .iter()
        .take(STACK_FRAMES_MAX)
        .filter(|frame| !is_boilerplate_frame(frame))
        .map(|frame| normalize_signature_line(frame))
        .filter(|frame| !frame.is_empty())
        .take(SIGNATURE_FRAMES_MAX)
        .collect();

    let mut material = String::new();
    material.push_str(target);
    material.push('\n');
    material.push_str(kind.as_str());
    material.push('\n');

    if !normalized_frames.is_empty() {
        material.push_str("frames\n");
        for frame in &normalized_frames {
            material.push_str(frame);
            material.push('\n');
        }
    } else if let Some(summary) =
        error_summary.map(normalize_signature_line).filter(|line| !line.is_empty())
    {
        material.push_str("error\n");
        material.push_str(&summary);
        material.push('\n');
    } else {
        material.push_str("input\n");
        material.push_str(&sha256_hex.to_ascii_lowercase());
        material.push('\n');
    }

    let digest = crate::layout::Sha256Hex::digest(material.as_bytes());
    let prefix = &digest.as_str()[..CRASH_SIGNATURE_HASH_LEN];
    assert_eq!(prefix.len(), CRASH_SIGNATURE_HASH_LEN);
    let sig = format!("{target}-{}-{prefix}", kind.as_str());
    assert!(sig.ends_with(prefix));
    sig
}

fn is_sanitizer_frame(line: &str) -> bool {
    let Some(rest) = line.strip_prefix('#') else {
        return false;
    };
    let digits = rest.bytes().take_while(u8::is_ascii_digit).count();
    if digits == 0 || digits > 4 {
        return false;
    }
    let after_digits = &rest[digits..];
    if !after_digits.starts_with(' ') {
        return false;
    }
    let after_space = after_digits.trim_start_matches(' ');
    let Some(hex_rest) = after_space.strip_prefix("0x").or_else(|| after_space.strip_prefix("0X"))
    else {
        return false;
    };
    let hex_digits = hex_rest.bytes().take_while(u8::is_ascii_hexdigit).count();
    if hex_digits == 0 {
        return false;
    }
    let after_addr = &hex_rest[hex_digits..];
    after_addr.is_empty() || after_addr.starts_with(' ')
}

fn is_rust_backtrace_frame(line: &str) -> bool {
    let digits = line.bytes().take_while(u8::is_ascii_digit).count();
    if digits == 0 || digits > 4 {
        return false;
    }
    let Some(rest) = line[digits..].strip_prefix(':') else {
        return false;
    };
    rest.starts_with(' ') && !rest.trim().is_empty()
}

fn is_boilerplate_frame(frame: &str) -> bool {
    const SKIP: &[&str] = &[
        "__asan_",
        "__lsan_",
        "__ubsan_",
        "__sanitizer_",
        "fuzzer::",
        "libfuzzer",
        "llvmfuzzertestoneinput",
        "rust_begin_unwind",
        "core::panicking::",
        "std::panicking::",
        "std::sys::backtrace::",
        "std::backtrace::",
        "__rust_start_panic",
        "__libc_start_main",
        " _start",
    ];
    let lower = frame.to_ascii_lowercase();
    SKIP.iter().any(|needle| lower.contains(needle))
}

fn strip_frame_index_prefix(line: &str) -> &str {
    let trimmed = line.trim();
    if let Some(rest) = trimmed.strip_prefix('#') {
        let digits = rest.bytes().take_while(u8::is_ascii_digit).count();
        if digits > 0 && rest[digits..].starts_with(' ') {
            return rest[digits..].trim_start();
        }
    }
    let digits = trimmed.bytes().take_while(u8::is_ascii_digit).count();
    if digits > 0
        && let Some(rest) = trimmed[digits..].strip_prefix(':')
        && rest.starts_with(' ')
    {
        return rest.trim_start();
    }
    trimmed
}

fn strip_pid_marker(line: &str) -> &str {
    let Some(rest) = line.strip_prefix("==") else {
        return line;
    };
    let digits = rest.bytes().take_while(u8::is_ascii_digit).count();
    if digits > 0
        && let Some(after) = rest[digits..].strip_prefix("==")
    {
        return after.trim_start();
    }
    line
}

fn normalize_signature_line(raw: &str) -> String {
    let bounded = truncate_utf8(raw.trim(), ERROR_LINE_BYTES_MAX);
    let without_pid = strip_pid_marker(bounded);
    let without_index = strip_frame_index_prefix(without_pid);
    let mut tokens = Vec::new();
    for token in without_index.split_whitespace() {
        let normalized = replace_hex_addresses(token);
        if normalized == "0xADDR" {
            continue;
        }
        tokens.push(normalized);
    }
    tokens.join(" ")
}

fn replace_hex_addresses(token: &str) -> String {
    let bytes = token.as_bytes();
    let mut out = String::with_capacity(token.len());
    let mut idx = 0_usize;
    while idx < bytes.len() {
        if bytes[idx] == b'0'
            && idx + 2 < bytes.len()
            && (bytes[idx + 1] == b'x' || bytes[idx + 1] == b'X')
            && bytes[idx + 2].is_ascii_hexdigit()
        {
            let mut end = idx + 2;
            while end < bytes.len() && bytes[end].is_ascii_hexdigit() {
                end += 1;
            }
            out.push_str("0xADDR");
            idx = end;
        } else {
            let Some(ch) = token[idx..].chars().next() else {
                break;
            };
            out.push(ch);
            idx = idx.saturating_add(ch.len_utf8());
        }
    }
    out
}

fn push_bounded(target: &mut Vec<String>, value: String, max_len: usize) {
    if target.len() < max_len {
        target.push(value);
    }
}

fn is_panic_message_continuation(line: &str) -> bool {
    !line.is_empty()
        && !line.starts_with("note:")
        && !line.starts_with("stack backtrace:")
        && !line.starts_with("==")
        && !line.contains("Test unit written to ")
        && classify_error_line(line).is_none()
        && parse_stat_line_with_event(line).is_none()
}

fn update_crash_kind(current: &mut Option<CrashKind>, candidate: CrashKind) {
    match *current {
        Some(existing) if existing.priority() >= candidate.priority() => {},
        _ => *current = Some(candidate),
    }
}

fn update_prioritized_line(current: &mut Option<(CrashKind, String)>, kind: CrashKind, line: &str) {
    match current {
        Some((existing_kind, _)) if existing_kind.priority() >= kind.priority() => {},
        _ => *current = Some((kind, line.to_owned())),
    }
}

fn classify_error_line(line: &str) -> Option<(CrashKind, ErrorLineRole)> {
    if line.contains("panicked at ") {
        return Some((CrashKind::Panic, ErrorLineRole::Panic));
    }
    if line.contains("ERROR: AddressSanitizer:") {
        return Some((CrashKind::Asan, ErrorLineRole::ErrorHeader));
    }
    if line.contains("SUMMARY: AddressSanitizer:") {
        return Some((CrashKind::Asan, ErrorLineRole::Summary));
    }
    if line.contains("ERROR: LeakSanitizer:") {
        return Some((CrashKind::Leak, ErrorLineRole::ErrorHeader));
    }
    if line.contains("SUMMARY: LeakSanitizer:") {
        return Some((CrashKind::Leak, ErrorLineRole::Summary));
    }
    if line.contains("ERROR: libFuzzer: out-of-memory") {
        return Some((CrashKind::Oom, ErrorLineRole::ErrorHeader));
    }
    if line.contains("SUMMARY: libFuzzer: out-of-memory") {
        return Some((CrashKind::Oom, ErrorLineRole::Summary));
    }
    if line.contains("ERROR: libFuzzer: timeout") {
        return Some((CrashKind::Timeout, ErrorLineRole::ErrorHeader));
    }
    if line.contains("SUMMARY: libFuzzer: timeout") {
        return Some((CrashKind::Timeout, ErrorLineRole::Summary));
    }
    if line.starts_with("ALARM: working on the last Unit") {
        return Some((CrashKind::Timeout, ErrorLineRole::Detail));
    }
    if line.contains("ERROR: libFuzzer: deadly signal")
        || line.contains("ERROR: libFuzzer: fuzz target exited")
    {
        return Some((CrashKind::Crash, ErrorLineRole::ErrorHeader));
    }
    if line.contains("SUMMARY: libFuzzer:") {
        return Some((CrashKind::Crash, ErrorLineRole::Summary));
    }
    if line.contains("runtime error:") {
        return Some((CrashKind::Asan, ErrorLineRole::ErrorHeader));
    }
    None
}

fn infer_kind_from_artifact_path(path: &str) -> Option<CrashKind> {
    let file_name = match path.rsplit_once(['/', '\\']) {
        Some((_, name)) => name,
        None => path,
    };
    if file_name.starts_with("oom-") {
        return Some(CrashKind::Oom);
    }
    if file_name.starts_with("timeout-") {
        return Some(CrashKind::Timeout);
    }
    if file_name.starts_with("leak-") {
        return Some(CrashKind::Leak);
    }
    if file_name.starts_with("slow-unit-") {
        return Some(CrashKind::SlowUnit);
    }
    if file_name.starts_with("crash-") {
        return Some(CrashKind::Crash);
    }
    None
}

#[cfg(test)]
mod tests {
    #[test]
    fn parse_log_scans_head_and_tail_when_lines_exceed_limit() {
        let mut log = String::new();
        log.push_str("#2\tINITED cov: 12 ft: 24 corp: 2/16b lim: 4 exec/s: 0 rss: 32Mb\n");
        for _ in 0..(super::LOG_LINES_MAX + 500) {
            log.push_str("noise line\n");
        }
        log.push_str("#99999\tDONE   cov: 512 ft: 1024 corp: 40/8192b exec/s: 4096 rss: 96Mb\n");
        log.push_str("thread '<unnamed>' panicked at src/parser.rs:42:9:\n");
        log.push_str("index out of bounds\n");
        log.push_str("stack backtrace:\n");
        log.push_str("   0: demo::parse_frame\n");
        log.push_str("             at src/parser.rs:42:9\n");
        log.push_str("Test unit written to ./crash-1111111111111111111111111111111111111111\n");

        let report = super::parse_log(&log);
        assert!(report.completed);
        let stats = report.stats.unwrap();
        assert_eq!(stats.executions, 99_999);
        assert_eq!(stats.coverage_edges, 512);
        assert_eq!(report.crash_kind, Some(super::CrashKind::Panic));
        assert_eq!(
            report.error_summary.as_deref(),
            Some("thread '<unnamed>' panicked at src/parser.rs:42:9: index out of bounds"),
        );
        assert_eq!(report.artifact_paths, vec!["./crash-1111111111111111111111111111111111111111"]);
        assert_eq!(report.stack_frames, vec!["0: demo::parse_frame (at src/parser.rs:42:9)"]);
    }

    #[test]
    fn parse_log_resets_rust_backtrace_across_skipped_middle() {
        let mut log = String::new();
        for _ in 0..(super::LOG_HEAD_LINES_MAX - 1) {
            log.push_str("head filler\n");
        }
        log.push_str("stack backtrace:\n");
        for _ in 0..500 {
            log.push_str("skipped middle line\n");
        }
        log.push_str("0: not_a_real_backtrace_frame\n");
        for _ in 1..super::LOG_TAIL_LINES_MAX {
            log.push_str("tail filler\n");
        }

        let report = super::parse_log(&log);
        assert!(report.stack_frames.is_empty(), "{:?}", report.stack_frames);
    }
}
