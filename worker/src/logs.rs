use tokio::io::AsyncReadExt as _;

pub const DEFAULT_LOG_BYTE_CAP: u64 = 16 * 1024 * 1024;
pub const DEFAULT_TAIL_BUFFER_BYTES: usize = 64 * 1024;
const READ_CHUNK_SIZE: usize = 8 * 1024;
const PARTIAL_LINE_MAX_BYTES: usize = 8 * 1024;

const _: () = assert!(DEFAULT_LOG_BYTE_CAP > 0);
const _: () = assert!(DEFAULT_TAIL_BUFFER_BYTES > 0);
const _: () = assert!(READ_CHUNK_SIZE > 0);
const _: () = assert!(PARTIAL_LINE_MAX_BYTES > 0);

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LogStream {
    Stdout,
    Stderr,
    System,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LogChunk {
    pub stream: LogStream,
    pub seq: u64,
    pub byte_offset: u64,
    pub data: Vec<u8>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LogSummary {
    pub chunks_emitted: u64,
    pub total_bytes: u64,
    pub dropped_bytes: u64,
    pub truncated: bool,
    pub tail_text: String,
}

pub trait LogSink: Send + Sync {
    fn emit(&self, chunk: LogChunk);
}

#[derive(Debug, Default)]
pub struct MemoryLogSink {
    chunks: std::sync::Mutex<Vec<LogChunk>>,
}

impl MemoryLogSink {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    #[must_use]
    pub fn chunks(&self) -> Vec<LogChunk> {
        let guard = self.chunks.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        guard.clone()
    }

    #[must_use]
    pub fn combined_text(&self) -> String {
        let guard = self.chunks.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let mut combined = Vec::new();
        for chunk in guard.iter() {
            combined.extend_from_slice(&chunk.data);
        }
        String::from_utf8_lossy(&combined).into_owned()
    }

    #[must_use]
    pub fn stream_text(&self, stream: LogStream) -> String {
        let guard = self.chunks.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let mut combined = Vec::new();
        for chunk in guard.iter().filter(|chunk| chunk.stream == stream) {
            combined.extend_from_slice(&chunk.data);
        }
        String::from_utf8_lossy(&combined).into_owned()
    }
}

impl LogSink for MemoryLogSink {
    fn emit(&self, chunk: LogChunk) {
        let mut guard = self.chunks.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        guard.push(chunk);
    }
}

#[derive(Debug)]
pub struct ChannelLogSink {
    sender: tokio::sync::mpsc::UnboundedSender<LogChunk>,
}

impl ChannelLogSink {
    #[must_use]
    pub const fn new(sender: tokio::sync::mpsc::UnboundedSender<LogChunk>) -> Self {
        Self { sender }
    }
}

impl LogSink for ChannelLogSink {
    fn emit(&self, chunk: LogChunk) {
        drop(self.sender.send(chunk));
    }
}

#[derive(Debug)]
pub struct TerminalLogSink<W: std::io::Write + Send = std::io::Stderr> {
    writer: std::sync::Mutex<W>,
}

impl TerminalLogSink<std::io::Stderr> {
    #[must_use]
    pub fn stderr() -> Self {
        Self::new(std::io::stderr())
    }
}

impl<W: std::io::Write + Send> TerminalLogSink<W> {
    #[must_use]
    pub const fn new(writer: W) -> Self {
        Self { writer: std::sync::Mutex::new(writer) }
    }

    #[must_use]
    pub fn into_inner(self) -> W {
        self.writer.into_inner().unwrap_or_else(std::sync::PoisonError::into_inner)
    }
}

impl<W: std::io::Write + Send> LogSink for TerminalLogSink<W> {
    fn emit(&self, chunk: LogChunk) {
        if chunk.data.is_empty() {
            return;
        }
        let mut guard = self.writer.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        if guard.write_all(&chunk.data).is_ok() {
            drop(guard.flush());
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LogBudget {
    max_bytes: u64,
    tail_bytes: usize,
}

impl LogBudget {
    #[must_use]
    pub const fn new(max_bytes: u64, tail_bytes: usize) -> Self {
        Self { max_bytes, tail_bytes }
    }

    #[must_use]
    pub const fn max_bytes(self) -> u64 {
        self.max_bytes
    }

    #[must_use]
    pub const fn tail_bytes(self) -> usize {
        self.tail_bytes
    }
}

impl Default for LogBudget {
    fn default() -> Self {
        Self { max_bytes: DEFAULT_LOG_BYTE_CAP, tail_bytes: DEFAULT_TAIL_BUFFER_BYTES }
    }
}

struct RecorderState {
    next_seq: u64,
    total_bytes: u64,
    dropped_bytes: u64,
    truncated: bool,
    tail: std::collections::VecDeque<u8>,
}

pub struct BoundedLogRecorder<'a> {
    sink: &'a dyn LogSink,
    budget: LogBudget,
    state: std::sync::Mutex<RecorderState>,
}

impl<'a> BoundedLogRecorder<'a> {
    #[must_use]
    pub fn new(sink: &'a dyn LogSink, budget: LogBudget) -> Self {
        Self {
            sink,
            budget,
            state: std::sync::Mutex::new(RecorderState {
                next_seq: 0,
                total_bytes: 0,
                dropped_bytes: 0,
                truncated: false,
                tail: std::collections::VecDeque::with_capacity(budget.tail_bytes().min(8 * 1024)),
            }),
        }
    }

    pub fn push_masked(&self, stream: LogStream, data: Vec<u8>) {
        if data.is_empty() {
            return;
        }
        let mut state = self.state.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        if let Some(limit) = std::num::NonZeroUsize::new(self.budget.tail_bytes()) {
            append_tail(&mut state.tail, &data, limit);
        }

        let data_len = u64::try_from(data.len()).unwrap_or(u64::MAX);
        let remaining = self.budget.max_bytes().saturating_sub(state.total_bytes);
        if remaining == 0 {
            state.truncated = true;
            state.dropped_bytes = state.dropped_bytes.saturating_add(data_len);
            assert!(state.total_bytes <= self.budget.max_bytes());
            assert_eq!(state.truncated, state.dropped_bytes > 0);
            return;
        }

        let (slice, did_truncate) = if data_len > remaining {
            let take = usize::try_from(remaining).unwrap_or(data.len());
            state.dropped_bytes = state.dropped_bytes.saturating_add(data_len - remaining);
            (data[..take].to_vec(), true)
        } else {
            (data, false)
        };
        if did_truncate {
            state.truncated = true;
        }
        let seq = state.next_seq;
        let byte_offset = state.total_bytes;
        let slice_len = u64::try_from(slice.len()).unwrap_or(u64::MAX);
        state.next_seq = state.next_seq.saturating_add(1);
        state.total_bytes = state.total_bytes.saturating_add(slice_len);
        assert!(state.total_bytes <= self.budget.max_bytes());
        assert_eq!(state.truncated, state.dropped_bytes > 0);

        self.sink.emit(LogChunk { stream, seq, byte_offset, data: slice });
    }

    pub fn push_system_line(&self, masker: &crate::secrets::SecretMasker, line: &str) {
        let mut bytes = masker.mask_bytes(line.as_bytes());
        if !bytes.ends_with(b"\n") {
            bytes.push(b'\n');
        }
        self.push_masked(LogStream::System, bytes);
    }

    #[must_use]
    pub fn finish(&self) -> LogSummary {
        let state = self.state.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        assert!(state.total_bytes <= self.budget.max_bytes());
        assert_eq!(state.truncated, state.dropped_bytes > 0);
        let tail_bytes: Vec<u8> = state.tail.iter().copied().collect();
        LogSummary {
            chunks_emitted: state.next_seq,
            total_bytes: state.total_bytes,
            dropped_bytes: state.dropped_bytes,
            truncated: state.truncated,
            tail_text: String::from_utf8_lossy(&tail_bytes).into_owned(),
        }
    }
}

pub(crate) fn append_tail(
    tail: &mut std::collections::VecDeque<u8>,
    data: &[u8],
    limit: std::num::NonZeroUsize,
) {
    let limit = limit.get();
    assert!(tail.len() <= limit, "tail buffer exceeded its bound before append");
    if data.is_empty() {
        return;
    }
    if data.len() >= limit {
        tail.clear();
        tail.extend(&data[data.len() - limit..]);
    } else {
        let overflow = tail.len().saturating_add(data.len()).saturating_sub(limit);
        if overflow > 0 {
            drop(tail.drain(..overflow));
        }
        tail.extend(data);
    }
    assert!(tail.len() <= limit, "tail buffer exceeded its bound after append");
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChildExit {
    Exited(std::process::ExitStatus),
    TimedOut,
}

pub async fn record_child_output<O, E>(
    child: &mut tokio::process::Child,
    stdout: O,
    stderr: E,
    masker: &crate::secrets::SecretMasker,
    recorder: &BoundedLogRecorder<'_>,
    timeout: std::time::Duration,
) -> std::io::Result<ChildExit>
where
    O: tokio::io::AsyncRead + Unpin,
    E: tokio::io::AsyncRead + Unpin,
{
    let mut stdout_log = MaskedLogStream::new(LogStream::Stdout, masker);
    let mut stderr_log = MaskedLogStream::new(LogStream::Stderr, masker);
    let finished = tokio::time::timeout(timeout, async {
        let (stdout_res, stderr_res, wait_res) = tokio::join!(
            stdout_log.record_until_eof(stdout, recorder),
            stderr_log.record_until_eof(stderr, recorder),
            child.wait(),
        );
        stdout_res?;
        stderr_res?;
        wait_res
    })
    .await;
    stdout_log.finish(recorder);
    stderr_log.finish(recorder);
    if let Ok(exited) = finished {
        return exited.map(ChildExit::Exited);
    }
    drop(child.kill().await);
    drop(child.wait().await);
    Ok(ChildExit::TimedOut)
}

struct MaskedLogStream<'m> {
    stream: LogStream,
    masker: crate::secrets::StreamMasker<'m>,
    partial_line: Vec<u8>,
}

impl<'m> MaskedLogStream<'m> {
    #[must_use]
    fn new(stream: LogStream, masker: &'m crate::secrets::SecretMasker) -> Self {
        Self { stream, masker: masker.new_stream(), partial_line: Vec::new() }
    }

    async fn record_until_eof<R>(
        &mut self,
        mut reader: R,
        recorder: &BoundedLogRecorder<'_>,
    ) -> std::io::Result<()>
    where
        R: tokio::io::AsyncRead + Unpin,
    {
        let mut buffer = vec![0u8; READ_CHUNK_SIZE];
        loop {
            let read = reader.read(&mut buffer).await?;
            if read == 0 {
                return Ok(());
            }
            let redacted = self.masker.push(&buffer[..read]);
            self.push_whole_lines(recorder, &redacted);
        }
    }

    fn finish(mut self, recorder: &BoundedLogRecorder<'_>) {
        self.partial_line.extend_from_slice(&self.masker.finish());
        recorder.push_masked(self.stream, self.partial_line);
    }

    fn push_whole_lines(&mut self, recorder: &BoundedLogRecorder<'_>, redacted: &[u8]) {
        self.partial_line.extend_from_slice(redacted);
        if let Some(last_newline) = self.partial_line.iter().rposition(|&byte| byte == b'\n') {
            let rest = self.partial_line.split_off(last_newline + 1);
            recorder.push_masked(self.stream, std::mem::replace(&mut self.partial_line, rest));
        }
        if self.partial_line.len() >= PARTIAL_LINE_MAX_BYTES {
            recorder.push_masked(self.stream, std::mem::take(&mut self.partial_line));
        }
        assert!(self.partial_line.len() < PARTIAL_LINE_MAX_BYTES);
        assert!(!self.partial_line.contains(&b'\n'));
    }
}

#[cfg(test)]
mod tests {
    #[tokio::test]
    async fn enforces_hard_byte_cap_while_masking_and_keeping_tail() {
        let secret = crate::secrets::SecretValue::new("top_secret_value_12345");
        let masker = crate::secrets::SecretMasker::from_secrets([&secret]).unwrap();
        let sink = crate::logs::MemoryLogSink::new();
        let recorder =
            crate::logs::BoundedLogRecorder::new(&sink, crate::logs::LogBudget::new(32, 24));

        let payload = b"prefix top_secret_value_12345 middle suffix_tail_end\n";
        let mut stdout = crate::logs::MaskedLogStream::new(crate::logs::LogStream::Stdout, &masker);
        stdout.record_until_eof(&payload[..], &recorder).await.unwrap();
        stdout.finish(&recorder);

        let summary = recorder.finish();
        assert!(summary.truncated);
        assert_eq!(summary.total_bytes, 32);
        assert_eq!(summary.dropped_bytes, 9);
        let streamed = sink.combined_text();
        assert_eq!(streamed.len(), 32);
        assert!(!streamed.contains(secret.expose()));
        assert!(!summary.tail_text.contains(secret.expose()));
        assert!(summary.tail_text.ends_with("suffix_tail_end\n"));
    }

    #[tokio::test]
    async fn keeps_masked_lines_whole_when_the_other_stream_finishes_while_one_holds_back() {
        let secret = crate::secrets::SecretValue::new("ghp_VerySensitiveDeploySecret998877");
        let masker = crate::secrets::SecretMasker::from_secrets([&secret]).unwrap();
        let (sender, mut receiver) = tokio::sync::mpsc::unbounded_channel();
        let sink = crate::logs::ChannelLogSink::new(sender);
        let recorder =
            crate::logs::BoundedLogRecorder::new(&sink, crate::logs::LogBudget::default());
        let stdout_payload =
            format!("ALLOWED=visible_value\nSECRET={}\nHOST_USER=unset\n", secret.expose());
        let stderr_payload = format!("LEAK_ERR={}\n", secret.expose());
        let (mut stdout_writer, stdout_reader) = tokio::io::duplex(1024);
        let mut stdout = crate::logs::MaskedLogStream::new(crate::logs::LogStream::Stdout, &masker);

        let stderr_runs_while_stdout_holds_back = async {
            tokio::io::AsyncWriteExt::write_all(&mut stdout_writer, stdout_payload.as_bytes())
                .await
                .unwrap();
            let first_stdout_chunk = receiver.recv().await.unwrap();
            let mut stderr =
                crate::logs::MaskedLogStream::new(crate::logs::LogStream::Stderr, &masker);
            stderr.record_until_eof(stderr_payload.as_bytes(), &recorder).await.unwrap();
            stderr.finish(&recorder);
            tokio::io::AsyncWriteExt::shutdown(&mut stdout_writer).await.unwrap();
            first_stdout_chunk
        };
        let (stdout_result, first_stdout_chunk) = tokio::join!(
            stdout.record_until_eof(stdout_reader, &recorder),
            stderr_runs_while_stdout_holds_back,
        );
        stdout_result.unwrap();
        stdout.finish(&recorder);

        let mut combined = first_stdout_chunk.data;
        while let Ok(chunk) = receiver.try_recv() {
            combined.extend_from_slice(&chunk.data);
        }
        assert_eq!(
            String::from_utf8(combined).unwrap(),
            "ALLOWED=visible_value\nLEAK_ERR=[REDACTED]\nSECRET=[REDACTED]\nHOST_USER=unset\n",
        );
    }

    #[test]
    fn append_tail_enforces_limit_across_empty_overflow_and_large_chunks() {
        let limit = std::num::NonZeroUsize::new(5).unwrap();
        let mut tail = std::collections::VecDeque::new();

        crate::logs::append_tail(&mut tail, b"", limit);
        assert!(tail.is_empty());

        crate::logs::append_tail(&mut tail, b"abc", limit);
        assert_eq!(tail.iter().copied().collect::<Vec<_>>(), b"abc");

        crate::logs::append_tail(&mut tail, b"defg", limit);
        assert_eq!(tail.iter().copied().collect::<Vec<_>>(), b"cdefg");

        crate::logs::append_tail(&mut tail, b"0123456789", limit);
        assert_eq!(tail.iter().copied().collect::<Vec<_>>(), b"56789");
    }

    #[test]
    fn terminal_log_sink_writes_and_flushes_masked_chunks_immediately() {
        struct RecordingWriter {
            bytes: Vec<u8>,
            flushes: usize,
        }

        impl std::io::Write for RecordingWriter {
            fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
                self.bytes.extend_from_slice(buf);
                Ok(buf.len())
            }

            fn flush(&mut self) -> std::io::Result<()> {
                self.flushes += 1;
                Ok(())
            }
        }

        let secret = crate::secrets::SecretValue::new("super_secret_token_42");
        let masker = crate::secrets::SecretMasker::from_secrets([&secret]).unwrap();
        let sink =
            crate::logs::TerminalLogSink::new(RecordingWriter { bytes: Vec::new(), flushes: 0 });
        let recorder =
            crate::logs::BoundedLogRecorder::new(&sink, crate::logs::LogBudget::default());

        recorder.push_system_line(&masker, "starting super_secret_token_42");
        recorder.push_masked(crate::logs::LogStream::Stdout, b"line two\n".to_vec());
        crate::logs::LogSink::emit(
            &sink,
            crate::logs::LogChunk {
                stream: crate::logs::LogStream::Stdout,
                seq: 99,
                byte_offset: 0,
                data: Vec::new(),
            },
        );

        let writer = sink.into_inner();
        let output = String::from_utf8(writer.bytes).unwrap();
        assert_eq!(output, "starting [REDACTED]\nline two\n");
        assert!(!output.contains(secret.expose()));
        assert_eq!(writer.flushes, 2);
    }

    #[test]
    fn terminal_log_sink_skips_flush_when_write_fails() {
        struct FailingWriter {
            writes: usize,
            flushes: usize,
        }

        impl std::io::Write for FailingWriter {
            fn write(&mut self, _buf: &[u8]) -> std::io::Result<usize> {
                self.writes += 1;
                Err(std::io::Error::new(std::io::ErrorKind::BrokenPipe, "broken pipe"))
            }

            fn flush(&mut self) -> std::io::Result<()> {
                self.flushes += 1;
                Ok(())
            }
        }

        let sink = crate::logs::TerminalLogSink::new(FailingWriter { writes: 0, flushes: 0 });
        crate::logs::LogSink::emit(
            &sink,
            crate::logs::LogChunk {
                stream: crate::logs::LogStream::Stdout,
                seq: 0,
                byte_offset: 0,
                data: b"hello\n".to_vec(),
            },
        );

        let writer = sink.into_inner();
        assert_eq!(writer.writes, 1);
        assert_eq!(writer.flushes, 0);
    }
}
