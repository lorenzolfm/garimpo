const SEGMENTS_MAX: usize = 64;
const CHUNKS_MAX: usize = 64;
const COMBINED_BYTES_MAX: usize = features::insights::suggest::CARGO_LOG_LINE_BYTES_MAX;

const _: () = assert!(SEGMENTS_MAX > 0);
const _: () = assert!(CHUNKS_MAX >= SEGMENTS_MAX);
const _: () = assert!(COMBINED_BYTES_MAX > 0);

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, arbitrary::Arbitrary)]
enum Stream {
    Stdout,
    Stderr,
    System,
}

impl Stream {
    const fn to_job_log_stream(self) -> database::types::JobLogStream {
        match self {
            Self::Stdout => database::types::JobLogStream::Stdout,
            Self::Stderr => database::types::JobLogStream::Stderr,
            Self::System => database::types::JobLogStream::System,
        }
    }
}

#[derive(Debug, arbitrary::Arbitrary)]
struct Segment<'text> {
    stream: Stream,
    text: &'text str,
}

#[derive(Debug, arbitrary::Arbitrary)]
struct Input<'text> {
    #[arbitrary(with = bounded_segments)]
    segments: Vec<Segment<'text>>,
    chunk_bytes: u8,
    truncated_before_read: bool,
    markdown_budget: u16,
}

fn bounded_segments<'text>(
    input: &mut arbitrary::Unstructured<'text>,
) -> arbitrary::Result<Vec<Segment<'text>>> {
    input.arbitrary_iter()?.take(SEGMENTS_MAX).collect()
}

fn verify_scan(scan: &features::insights::suggest::CargoScan) {
    assert!(scan.restored.len() <= features::insights::suggest::CARGO_LOG_COMMANDS_MAX);
    for run in &scan.restored {
        assert!(run.seconds.is_finite());
        assert!(run.seconds >= 0.0);
        assert_ne!(run.command, "");
    }
    if let Some((step, seconds)) = &scan.slowest {
        assert_ne!(step, "");
        assert!(seconds.is_finite());
        assert!(*seconds >= 0.0);
    }
}

fn scan_text(text: &str) -> features::insights::suggest::CargoScan {
    let mut scanner = features::insights::suggest::CargoLogScanner::new();
    let mut stderr = text;
    if text.starts_with("[garimpo-worker] ")
        && let Some(end) = text.find('\n')
    {
        let (header, body) = text.split_at(end + 1);
        scanner.append_text(database::types::JobLogStream::System, header);
        stderr = body;
    }
    scanner.append_text(database::types::JobLogStream::Stderr, stderr);
    scanner.finish()
}

pub fn run(data: &[u8]) {
    if let Ok(text) = std::str::from_utf8(data) {
        verify_scan(&scan_text(text));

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

    verify_segments(&input);
}

fn verify_segments(input: &Input<'_>) -> usize {
    assert!(input.segments.len() <= SEGMENTS_MAX);
    let mut whole = features::insights::suggest::CargoLogScanner::new();
    let mut chunked = features::insights::suggest::CargoLogScanner::new();
    let requested_step = usize::from(input.chunk_bytes).max(1);
    let mut combined = String::new();
    let mut remaining_chunks = CHUNKS_MAX;

    for (index, segment) in input.segments.iter().enumerate() {
        let stream = segment.stream.to_job_log_stream();
        whole.append_text(stream, segment.text);
        let mut rest = segment.text;
        let later_segments = input.segments.len() - index - 1;
        let available = remaining_chunks - later_segments;
        assert!(available > 0);
        let step = requested_step.max(rest.len().div_ceil(available));
        for _ in 0..available {
            if rest.is_empty() {
                break;
            }
            let split = rest.ceil_char_boundary(step);
            let (piece, tail) = rest.split_at(split);
            assert_ne!(piece, "");
            chunked.append_text(stream, piece);
            remaining_chunks -= 1;
            rest = tail;
        }
        assert_eq!(rest, "");
        assert!(remaining_chunks >= later_segments);
        let space = COMBINED_BYTES_MAX - combined.len();
        combined.push_str(&segment.text[..segment.text.floor_char_boundary(space)]);
    }
    assert!(combined.len() <= COMBINED_BYTES_MAX);

    let whole_scan = whole.finish();
    let chunked_scan = chunked.finish();
    verify_scan(&whole_scan);
    verify_scan(&chunked_scan);
    assert_eq!(whole_scan.restored, chunked_scan.restored);
    assert_eq!(whole_scan.slowest, chunked_scan.slowest);
    assert_eq!(whole_scan.builds, chunked_scan.builds);

    let budget = usize::from(input.markdown_budget);
    let markdown = features::github::format_log_tail_markdown(
        combined.as_bytes(),
        input.truncated_before_read,
        budget,
    );
    assert!(markdown.len() <= budget);
    CHUNKS_MAX - remaining_chunks
}

#[cfg(test)]
mod tests {
    #[test]
    fn worker_seed_tracks_the_command_across_streams() {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("corpus/cargo_log/worker_running_and_minutes");
        let text = std::fs::read_to_string(path).unwrap();
        let (command, seconds) = super::scan_text(&text).slowest.unwrap();
        assert_eq!(command, "cargo test --workspace");
        assert!((seconds - 83.45).abs() < 1e-9);
    }

    #[test]
    fn every_segment_fits_in_the_chunk_budget_even_with_a_long_first_segment() {
        let long = "🦀".repeat(super::COMBINED_BYTES_MAX);
        let segments = (0..super::SEGMENTS_MAX)
            .map(|index| super::Segment {
                stream: super::Stream::Stderr,
                text: if index == 0 { &long } else { "cargo test\n" },
            })
            .collect();
        let chunks = super::verify_segments(&super::Input {
            segments,
            chunk_bytes: 1,
            truncated_before_read: false,
            markdown_budget: 128,
        });
        assert_eq!(chunks, super::CHUNKS_MAX);
    }
}
