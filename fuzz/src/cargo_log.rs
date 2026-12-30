const SEGMENTS_MAX: usize = 64;
const CHUNKS_MAX: usize = 64;
const COMBINED_BYTES_MAX: usize = features::insights::suggest::CARGO_LOG_LINE_BYTES_MAX;

const _: () = assert!(SEGMENTS_MAX > 0);
const _: () = assert!(CHUNKS_MAX > 0);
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
    segments: Vec<Segment<'text>>,
    chunk_chars: u8,
    truncated_before_read: bool,
    markdown_budget: u16,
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

pub fn run(data: &[u8]) {
    if let Ok(text) = std::str::from_utf8(data) {
        let mut scanner = features::insights::suggest::CargoLogScanner::new();
        scanner.append_text(database::types::JobLogStream::Stderr, text);
        let scan = scanner.finish();
        verify_scan(&scan);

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

    let mut whole = features::insights::suggest::CargoLogScanner::new();
    let mut chunked = features::insights::suggest::CargoLogScanner::new();
    let requested_step = usize::from(input.chunk_chars).max(1);
    let mut combined = String::new();
    let mut remaining_chunks = CHUNKS_MAX;

    for segment in input.segments.iter().take(SEGMENTS_MAX) {
        let stream = segment.stream.to_job_log_stream();
        whole.append_text(stream, segment.text);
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
            chunked.append_text(stream, piece);
            remaining_chunks = remaining_chunks.saturating_sub(1);
            rest = tail;
        }
        if combined.len() < COMBINED_BYTES_MAX {
            combined.push_str(segment.text);
        }
    }

    let whole_scan = whole.finish();
    let chunked_scan = chunked.finish();
    verify_scan(&whole_scan);
    verify_scan(&chunked_scan);
    assert_eq!(whole_scan.restored, chunked_scan.restored);
    assert_eq!(whole_scan.slowest, chunked_scan.slowest);

    let budget = usize::from(input.markdown_budget);
    let markdown = features::github::format_log_tail_markdown(
        combined.as_bytes(),
        input.truncated_before_read,
        budget,
    );
    assert!(markdown.len() <= budget);
}
