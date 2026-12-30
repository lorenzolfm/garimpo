const CHARS_MAX: usize = 64 * 1024;
const LINE_CHARS_MAX: usize = 4096;
const BUILDS_MAX: usize = 64;
const COMMANDS_MAX: usize = 256;
const SEGMENTS_MAX: usize = 64;
const CHUNKS_MAX: usize = 64;

const _: () = assert!(CHARS_MAX > 0);
const _: () = assert!(LINE_CHARS_MAX > 0);
const _: () = assert!(BUILDS_MAX > 0);
const _: () = assert!(COMMANDS_MAX > 0);
const _: () = assert!(SEGMENTS_MAX > 0);
const _: () = assert!(CHUNKS_MAX > 0);

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, arbitrary::Arbitrary)]
enum Stream {
    Stdout,
    Stderr,
    System,
}

#[derive(Debug, arbitrary::Arbitrary)]
struct Segment<'text> {
    stream: Stream,
    text: &'text str,
}

#[derive(Debug, arbitrary::Arbitrary)]
struct Input<'text> {
    segments: Vec<Segment<'text>>,
    chunk_chars: u8,
    truncated_before_read: bool,
    markdown_budget: u16,
}

#[derive(Debug, Clone, PartialEq)]
struct CargoTiming {
    derivation: String,
    command: String,
    seconds: f64,
    external: u32,
    rebuilt: bool,
}

#[derive(Debug, Clone)]
struct Build {
    restored: bool,
    command: String,
    external: u32,
}

struct CargoLog {
    remaining: usize,
    completed: usize,
    tails: std::collections::BTreeMap<Stream, String>,
    builds: std::collections::BTreeMap<String, Build>,
}

impl CargoLog {
    fn new() -> Self {
        Self {
            remaining: CHARS_MAX,
            completed: 0,
            tails: std::collections::BTreeMap::new(),
            builds: std::collections::BTreeMap::new(),
        }
    }

    fn append(&mut self, stream: Stream, text: &str) -> Vec<CargoTiming> {
        let mut timings = Vec::new();
        if self.remaining == 0 || self.completed == COMMANDS_MAX {
            return timings;
        }
        let chunk: String = text.chars().take(self.remaining).collect();
        let taken = chunk.chars().count();
        self.remaining = self.remaining.saturating_sub(taken);

        let mut buffer = self.tails.remove(&stream).unwrap_or_default();
        buffer.push_str(&chunk);

        let mut start = 0_usize;
        while start < buffer.len() && self.completed < COMMANDS_MAX {
            let Some(rel_end) = buffer[start..].find('\n') else {
                break;
            };
            let end = start + rel_end;
            let raw_line = &buffer[start..end];
            if raw_line.chars().count() <= LINE_CHARS_MAX {
                let cleaned = strip_sgr(raw_line);
                if let Some(timing) = self.line(stream, cleaned.trim()) {
                    timings.push(timing);
                    self.completed += 1;
                }
            }
            start = end + 1;
        }
        let tail: String = buffer[start..].chars().take(LINE_CHARS_MAX + 1).collect();
        if !tail.is_empty() {
            drop(self.tails.insert(stream, tail));
        }
        assert!(self.completed <= COMMANDS_MAX);
        assert!(self.builds.len() <= BUILDS_MAX);
        timings
    }

    fn line(&mut self, stream: Stream, line: &str) -> Option<CargoTiming> {
        if stream == Stream::System {
            if line.starts_with("[garimpo-worker] running `")
                || line.starts_with("[garimpo-worker] building derivation `")
                || line.starts_with("[garimpo-worker] fetching ")
            {
                self.builds.clear();
                self.tails.clear();
                if let Some(command) = parse_worker_command(line) {
                    drop(self.builds.insert(
                        String::new(),
                        Build { restored: false, command: command.to_owned(), external: 0 },
                    ));
                }
            }
            return None;
        }

        let (derivation, body) = split_derivation_prefix(line);
        if body.starts_with("cargoArtifacts not set") || body == "Running phase: unpackPhase" {
            drop(self.builds.remove(derivation));
            return None;
        }
        let has_build = self.builds.contains_key(derivation);
        if !has_build && self.builds.len() >= BUILDS_MAX {
            return None;
        }

        if body.starts_with("decompressing cargo artifacts from ")
            || body.starts_with("copying cargo artifacts from ")
        {
            let restored = !is_deps_derivation(derivation);
            drop(self.builds.insert(
                derivation.to_owned(),
                Build { restored, command: "cargo".to_owned(), external: 0 },
            ));
            return None;
        }

        let restored = self.builds.get(derivation).is_some_and(|build| build.restored);
        if let Some(command) = parse_cargo_command(body) {
            drop(self.builds.insert(
                derivation.to_owned(),
                Build { restored, command: command.to_owned(), external: 0 },
            ));
            return None;
        }

        if let Some(source) = parse_crate_line(body) {
            let is_external = match source {
                CrateSource::Registry => true,
                CrateSource::Location(path_or_url) => {
                    path_or_url.starts_with("http://")
                        || path_or_url.starts_with("https://")
                        || path_or_url.starts_with("ssh://")
                        || path_or_url.starts_with("git://")
                },
            };
            if is_external {
                if let Some(build) = self.builds.get_mut(derivation) {
                    build.external = build.external.saturating_add(1);
                } else {
                    drop(self.builds.insert(
                        derivation.to_owned(),
                        Build { restored, command: "cargo".to_owned(), external: 1 },
                    ));
                }
            }
            return None;
        }

        let finished = parse_finished_seconds(body);
        if finished.is_none() && !body.starts_with("error: could not compile ") {
            return None;
        }

        let previous = self.builds.get(derivation).cloned();
        if restored {
            drop(self.builds.insert(
                derivation.to_owned(),
                Build { restored, command: "cargo".to_owned(), external: 0 },
            ));
        } else {
            drop(self.builds.remove(derivation));
        }

        let seconds = finished?;
        let external = previous.as_ref().map_or(0, |build| build.external);
        let command = previous.map_or_else(|| "cargo".to_owned(), |build| build.command);
        Some(CargoTiming {
            derivation: derivation.to_owned(),
            command,
            seconds,
            external,
            rebuilt: restored && external > 0,
        })
    }
}

fn strip_sgr(line: &str) -> String {
    let bytes = line.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut index = 0_usize;
    while index < bytes.len() {
        if bytes[index] == 0x1b && bytes.get(index + 1) == Some(&b'[') {
            let mut scan = index + 2;
            while scan < bytes.len() && (bytes[scan].is_ascii_digit() || bytes[scan] == b';') {
                scan += 1;
            }
            if bytes.get(scan) == Some(&b'm') {
                index = scan + 1;
                continue;
            }
        }
        out.push(bytes[index]);
        index += 1;
    }
    String::from_utf8(out)
        .unwrap_or_else(|error| unreachable!("stripping ASCII SGR keeps valid UTF-8: {error}"))
}

fn parse_worker_command(line: &str) -> Option<&str> {
    let inner = line.strip_prefix("[garimpo-worker] running `")?.strip_suffix('`')?;
    if inner.starts_with("cargo ") && !inner.contains('`') { Some(inner) } else { None }
}

fn split_derivation_prefix(line: &str) -> (&str, &str) {
    let Some((prefix, rest)) = line.split_once('>') else {
        return ("", line);
    };
    if prefix.is_empty()
        || prefix.len() > 192
        || !prefix
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'.' | b'+' | b'-'))
    {
        return ("", line);
    }
    (prefix, rest.trim_start())
}

fn is_deps_derivation(derivation: &str) -> bool {
    derivation.split('-').any(|part| part == "deps")
}

fn parse_cargo_command(body: &str) -> Option<&str> {
    let stripped = if let Some(rest) = body.strip_prefix("$ ") {
        rest
    } else if body.starts_with('+') {
        let plus_len = body.bytes().take_while(|&byte| byte == b'+').count();
        let after = &body[plus_len..];
        if let Some(rest) = after.strip_prefix(" command ") {
            rest
        } else {
            after.strip_prefix(' ')?
        }
    } else {
        body
    };
    let rest = stripped.strip_prefix("cargo ")?;
    let after_toolchain = if let Some(tc) = rest.strip_prefix('+') {
        let (name, tail) = tc.split_once(' ')?;
        if name.is_empty() || name.chars().any(char::is_whitespace) {
            return None;
        }
        tail
    } else {
        rest
    };
    let subcommand = after_toolchain.split_once(' ').map_or(after_toolchain, |(head, _)| head);
    let mut bytes = subcommand.bytes();
    let first = bytes.next()?;
    if !first.is_ascii_lowercase() {
        return None;
    }
    if !bytes.all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-')) {
        return None;
    }
    Some(stripped)
}

enum CrateSource<'text> {
    Registry,
    Location(&'text str),
}

fn parse_crate_line(body: &str) -> Option<CrateSource<'_>> {
    let rest = body.strip_prefix("Compiling ").or_else(|| body.strip_prefix("Checking "))?;
    let (name, after_name) = rest.split_once(" v")?;
    if name.is_empty()
        || !name.bytes().all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-'))
    {
        return None;
    }
    let (version, source) = match after_name.split_once(" (") {
        Some((ver, tail)) => {
            let inner = tail.strip_suffix(')')?;
            if inner.is_empty() {
                return None;
            }
            (ver, CrateSource::Location(inner))
        },
        None => (after_name, CrateSource::Registry),
    };
    let mut parts = version.splitn(3, '.');
    let major = parts.next()?;
    let minor = parts.next()?;
    let patch_and_rest = parts.next()?;
    if major.is_empty()
        || !major.bytes().all(|byte| byte.is_ascii_digit())
        || minor.is_empty()
        || !minor.bytes().all(|byte| byte.is_ascii_digit())
    {
        return None;
    }
    let patch_digits = patch_and_rest.bytes().take_while(u8::is_ascii_digit).count();
    if patch_digits == 0 {
        return None;
    }
    if !patch_and_rest[patch_digits..]
        .bytes()
        .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'.' | b'+' | b'-'))
    {
        return None;
    }
    Some(source)
}

fn parse_finished_seconds(body: &str) -> Option<f64> {
    let rest = body.strip_prefix("Finished `")?;
    let (profile, after_profile) = rest.split_once("` profile [")?;
    if profile.is_empty() || profile.contains('`') {
        return None;
    }
    let (flags, after_flags) = after_profile.split_once("] target(s) in ")?;
    if flags.is_empty() || flags.contains(']') {
        return None;
    }
    let duration = after_flags.strip_suffix('s')?;
    let (minutes, secs_str) = match duration.split_once("m ") {
        Some((min_str, sec_str)) => {
            if min_str.is_empty()
                || min_str.len() > 5
                || !min_str.bytes().all(|byte| byte.is_ascii_digit())
            {
                return None;
            }
            (min_str.parse::<u64>().ok()?, sec_str)
        },
        None => (0_u64, duration),
    };
    let (whole, frac) = match secs_str.split_once('.') {
        Some((head, tail)) => (head, Some(tail)),
        None => (secs_str, None),
    };
    if whole.is_empty() || whole.len() > 6 || !whole.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    if let Some(frac) = frac
        && (frac.is_empty() || !frac.bytes().all(|byte| byte.is_ascii_digit()))
    {
        return None;
    }
    let secs: f64 = secs_str.parse().ok()?;
    let minutes_u32 = u32::try_from(minutes).ok()?;
    let total = f64::from(minutes_u32) * 60.0 + secs;
    total.is_finite().then_some(total)
}

fn verify_timings(timings: &[CargoTiming]) {
    assert!(timings.len() <= COMMANDS_MAX);
    for timing in timings {
        assert!(timing.seconds.is_finite());
        assert!(timing.seconds >= 0.0);
        assert_ne!(timing.command, "");
        if timing.rebuilt {
            assert!(timing.external > 0);
        }
    }
}

pub fn run(data: &[u8]) {
    if let Ok(text) = std::str::from_utf8(data) {
        let mut parser = CargoLog::new();
        let timings = parser.append(Stream::Stderr, text);
        verify_timings(&timings);

        let stripped = features::github::strip_ansi(text);
        assert_eq!(features::github::strip_ansi(&stripped), stripped);
        assert!(!stripped.as_bytes().contains(&0x1b));
        assert!(!stripped.as_bytes().contains(&b'\r'));

        let failed_outcome = features::performance::classify_job_outcome(
            database::types::JobState::Failed,
            None,
            Some(text),
        );
        assert!(matches!(
            failed_outcome,
            features::performance::JobOutcomeClass::CodeFailure
                | features::performance::JobOutcomeClass::InfrastructureFailure(
                    database::types::FailureCause::Deploy
                        | database::types::FailureCause::Infrastructure
                        | database::types::FailureCause::Network,
                )
        ));
        assert_eq!(
            features::performance::classify_job_outcome(
                database::types::JobState::Succeeded,
                None,
                Some(text),
            ),
            features::performance::JobOutcomeClass::Succeeded
        );
        assert_eq!(
            features::performance::classify_job_outcome(
                database::types::JobState::Cancelled,
                None,
                Some(text),
            ),
            features::performance::JobOutcomeClass::Cancelled
        );
    }

    let Ok(input) = <Input<'_> as arbitrary::Arbitrary>::arbitrary_take_rest(
        arbitrary::Unstructured::new(data),
    ) else {
        return;
    };

    let mut whole = CargoLog::new();
    let mut chunked = CargoLog::new();
    let mut whole_timings = Vec::new();
    let mut chunked_timings = Vec::new();
    let requested_step = usize::from(input.chunk_chars).max(1);
    let mut combined = String::new();

    let mut remaining_chunks = CHUNKS_MAX;
    for segment in input.segments.iter().take(SEGMENTS_MAX) {
        whole_timings.extend(whole.append(segment.stream, segment.text));
        let mut rest = segment.text;
        let step = requested_step.max(rest.len().div_ceil(remaining_chunks.max(1))).max(1);
        while !rest.is_empty() {
            let split = if remaining_chunks <= 1 || rest.len() <= step {
                rest.len()
            } else {
                let mut end = rest.floor_char_boundary(step);
                if end == 0 {
                    end = rest.ceil_char_boundary(step);
                }
                end
            };
            let (piece, tail) = rest.split_at(split);
            chunked_timings.extend(chunked.append(segment.stream, piece));
            remaining_chunks = remaining_chunks.saturating_sub(1);
            rest = tail;
        }
        if combined.len() < LINE_CHARS_MAX {
            combined.push_str(segment.text);
        }
    }

    verify_timings(&whole_timings);
    verify_timings(&chunked_timings);
    assert_eq!(whole_timings, chunked_timings);

    let budget = usize::from(input.markdown_budget);
    let markdown = features::github::format_log_tail_markdown(
        combined.as_bytes(),
        input.truncated_before_read,
        budget,
    );
    assert!(markdown.len() <= budget);
}
