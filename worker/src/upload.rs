use tracing::Instrument as _;

pub const CHUNK_BYTES_MAX: usize = 65_536;
pub const FLUSH_BYTES: usize = 256 * 1024;
pub const FLUSH_EVERY: std::time::Duration = std::time::Duration::from_millis(300);
pub const CHUNKS_PER_UPLOAD_MAX: usize = 512;
pub const UPLOAD_BYTES_MAX: usize = 1024 * 1024;
pub const BUFFER_BYTES_MAX: usize = 4 * 1024 * 1024;
pub const BUFFER_CHUNKS_MAX: usize = 8192;
const QUEUE_PIECES: usize = 64;
const TAIL_BYTES: std::num::NonZeroUsize = std::num::NonZeroUsize::new(8 * 1024).unwrap();
const TAIL_LINES: usize = 40;
const UPLOAD_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(30);

const _: () = assert!(FLUSH_BYTES.div_ceil(CHUNK_BYTES_MAX) + 2 <= CHUNKS_PER_UPLOAD_MAX);
const _: () = assert!(CHUNK_BYTES_MAX <= UPLOAD_BYTES_MAX);
const _: () = assert!(FLUSH_BYTES <= UPLOAD_BYTES_MAX);
const _: () = assert!(UPLOAD_BYTES_MAX <= BUFFER_BYTES_MAX);
const _: () = assert!(CHUNKS_PER_UPLOAD_MAX <= BUFFER_CHUNKS_MAX);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Retries {
    pub attempts_max: std::num::NonZeroU32,
    pub backoff: std::time::Duration,
    pub window: std::time::Duration,
}

impl Retries {
    pub const DEFAULT: Self = Self {
        attempts_max: std::num::NonZeroU32::new(6).unwrap(),
        backoff: std::time::Duration::from_millis(500),
        window: std::time::Duration::from_secs(45),
    };

    pub const AFTER_THE_END: Self = Self {
        attempts_max: std::num::NonZeroU32::MIN,
        backoff: std::time::Duration::ZERO,
        window: std::time::Duration::from_secs(10),
    };

    fn backoff_after(self, attempt: u32) -> Option<std::time::Duration> {
        assert!(attempt >= 1, "attempts count from 1");
        (attempt < self.attempts_max.get())
            .then(|| self.backoff.saturating_mul(1_u32 << (attempt - 1).min(31)))
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Delivery {
    Once(Retries),
    Unpositioned,
}

impl Delivery {
    #[must_use]
    pub const fn of_lease(log_positions: bool) -> Self {
        if log_positions { Self::Once(Retries::DEFAULT) } else { Self::Unpositioned }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Stream {
    Stdout,
    Stderr,
    System,
}

impl Stream {
    fn input(self) -> crate::proto::JobLogStreamInput {
        let stream = match self {
            Self::Stdout => crate::proto::job_log_stream_input::Stream::Stdout(()),
            Self::Stderr => crate::proto::job_log_stream_input::Stream::Stderr(()),
            Self::System => crate::proto::job_log_stream_input::Stream::System(()),
        };
        crate::proto::JobLogStreamInput { stream: Some(stream) }
    }
}

#[derive(Debug, PartialEq, Eq)]
struct Chunk {
    received_at: std::time::SystemTime,
    stream: Stream,
    data: Vec<u8>,
    offset: u64,
    lost_before: u64,
}

impl Chunk {
    fn begin(&self) -> u64 {
        assert!(self.lost_before <= self.offset, "{} > {}", self.lost_before, self.offset);
        self.offset - self.lost_before
    }

    fn end(&self) -> u64 {
        self.offset + length(self.data.len())
    }
}

fn length(bytes: usize) -> u64 {
    u64::try_from(bytes).unwrap_or_else(|_| unreachable!("a buffer's length fits in u64"))
}

fn data_bytes(chunks: &[Chunk]) -> u64 {
    chunks.iter().map(|chunk| length(chunk.data.len())).sum()
}

#[derive(Debug, Default, PartialEq, Eq)]
pub struct Pending {
    chunks: std::collections::VecDeque<Chunk>,
    bytes: usize,
    next_offset: u64,
    lost: u64,
}

impl Pending {
    pub fn push(&mut self, stream: Stream, mut bytes: &[u8], received_at: std::time::SystemTime) {
        while !bytes.is_empty() {
            let room = match self.chunks.back() {
                Some(last)
                    if last.stream == stream
                        && self.lost == 0
                        && received_at
                            .duration_since(last.received_at)
                            .is_ok_and(|age| age < FLUSH_EVERY) =>
                {
                    CHUNK_BYTES_MAX - last.data.len()
                },
                _ => 0,
            };
            let take = bytes.len().min(if room == 0 { CHUNK_BYTES_MAX } else { room });
            let (head, tail) = bytes.split_at(take);
            match self.chunks.back_mut() {
                Some(last) if room > 0 => last.data.extend_from_slice(head),
                _ => self.chunks.push_back(Chunk {
                    received_at,
                    stream,
                    data: head.to_vec(),
                    offset: self.next_offset,
                    lost_before: std::mem::take(&mut self.lost),
                }),
            }
            self.bytes += take;
            self.next_offset += length(take);
            bytes = tail;
        }
        assert!(self.chunks.back().is_none_or(|last| !last.data.is_empty()));
        assert!(self.chunks.back().is_none_or(|last| last.data.len() <= CHUNK_BYTES_MAX));
    }

    #[must_use]
    pub const fn bytes(&self) -> usize {
        self.bytes
    }

    #[must_use]
    pub fn is_full(&self) -> bool {
        self.bytes >= FLUSH_BYTES || self.chunks.len() + 2 >= CHUNKS_PER_UPLOAD_MAX
    }

    fn has_room(&self, bytes: usize) -> bool {
        let divisor = if self.lost > 0 { 2 } else { 1 };
        self.bytes + bytes <= BUFFER_BYTES_MAX / divisor
            && self.chunks.len() + bytes.div_ceil(CHUNK_BYTES_MAX) < BUFFER_CHUNKS_MAX / divisor
    }

    fn push_or_lose(
        &mut self,
        stream: Stream,
        bytes: &[u8],
        received_at: std::time::SystemTime,
    ) -> u64 {
        if self.has_room(bytes.len()) {
            self.push(stream, bytes, received_at);
            return 0;
        }
        let lost = length(bytes.len());
        self.next_offset += lost;
        self.lost += lost;
        lost
    }

    fn take(&mut self) -> Option<Vec<Chunk>> {
        let mut batch = Vec::new();
        let mut bytes = 0;
        while let Some(chunk) = self.chunks.pop_front_if(|chunk| {
            batch.len() < CHUNKS_PER_UPLOAD_MAX && bytes + chunk.data.len() <= UPLOAD_BYTES_MAX
        }) {
            bytes += chunk.data.len();
            batch.push(chunk);
        }
        self.bytes -= bytes;
        (!batch.is_empty()).then_some(batch)
    }

    fn give_up(&mut self, batch: &[Chunk]) {
        let (Some(first), Some(last)) = (batch.first(), batch.last()) else { return };
        if let Some(next) = self.chunks.front_mut() {
            assert_eq!(next.begin(), last.end(), "a batch is given up before the next one");
            next.lost_before = next.offset - first.begin();
        } else {
            assert_eq!(self.next_offset - self.lost, last.end(), "nothing follows the batch");
            self.lost = self.next_offset - first.begin();
        }
    }
}

#[expect(
    clippy::disallowed_methods,
    reason = "log receipt happens on the worker before any server transaction"
)]
pub(crate) fn receipt_time() -> std::time::SystemTime {
    std::time::SystemTime::now()
}

#[derive(Clone)]
pub struct Sender {
    queue: tokio::sync::mpsc::Sender<(Stream, Vec<u8>, std::time::SystemTime)>,
    masker: std::sync::Arc<std::sync::OnceLock<std::sync::Arc<crate::secrets::SecretMasker>>>,
    tail: std::sync::Arc<std::sync::Mutex<Vec<u8>>>,
}

impl Sender {
    pub fn mask_with(&self, masker: std::sync::Arc<crate::secrets::SecretMasker>) {
        assert!(self.masker.set(masker).is_ok(), "a job's secrets are known once");
    }

    #[must_use]
    pub fn masker(&self) -> std::sync::Arc<crate::secrets::SecretMasker> {
        self.masker.get().map_or_else(
            || std::sync::Arc::new(crate::secrets::SecretMasker::empty()),
            std::sync::Arc::clone,
        )
    }

    pub async fn send(&self, stream: Stream, bytes: Vec<u8>) {
        self.send_at(stream, bytes, receipt_time()).await;
    }

    pub(crate) async fn send_at(&self, stream: Stream, bytes: Vec<u8>, at: std::time::SystemTime) {
        if bytes.is_empty() {
            return;
        }
        crate::process::push_bounded_tail(
            &mut self.tail.lock().unwrap_or_else(std::sync::PoisonError::into_inner),
            &bytes,
            TAIL_BYTES,
        );
        if self.queue.send((stream, bytes, at)).await.is_err() {
            tracing::warn!("the log upload ended before the job's output did");
        }
    }

    #[must_use]
    pub fn last_lines(&self) -> String {
        let tail = self.tail.lock().unwrap_or_else(std::sync::PoisonError::into_inner).clone();
        let text = crate::secrets::strip_ansi(&String::from_utf8_lossy(&tail));
        let mut lines: Vec<&str> = text.lines().collect();
        if tail.len() == TAIL_BYTES.get() && lines.len() > 1 {
            lines.remove(0);
        }
        let last = &lines[lines.len().saturating_sub(TAIL_LINES)..];
        last.join("\n").replace(|c: char| c.is_control() && !matches!(c, '\n' | '\t'), "")
    }

    pub async fn system(&self, line: &str) {
        let line = self.masker().mask_str(line);
        let mut bytes = format!("[garimpo-worker] {line}").into_bytes();
        bytes.push(b'\n');
        self.send(Stream::System, bytes).await;
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum End {
    Uploaded,
    Capped,
    LeaseLost,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Uploaded {
    pub end: End,
    pub dropped_bytes: u64,
    pub duration: Option<std::time::Duration>,
}

pub type Receiver = tokio::sync::mpsc::Receiver<(Stream, Vec<u8>, std::time::SystemTime)>;

pub type Requests = Vec<crate::proto::StreamLogsRequest>;

pub type Answer = Result<crate::proto::StreamLogsResponse, tonic::Status>;

#[must_use]
pub fn channel() -> (Sender, Receiver) {
    let (sender, receiver) = tokio::sync::mpsc::channel(QUEUE_PIECES);
    let sender = Sender {
        queue: sender,
        masker: std::sync::Arc::default(),
        tail: std::sync::Arc::default(),
    };
    (sender, receiver)
}

pub fn start(
    mut client: crate::agent::Client,
    job_id: i64,
    lease_id: i64,
    delivery: Delivery,
) -> (Sender, tokio::task::JoinHandle<Uploaded>) {
    let (sender, receiver) = channel();
    let send = async move |requests: Requests, timeout| {
        let mut request = tonic::Request::new(tokio_stream::iter(requests));
        request.set_timeout(timeout);
        client.stream_logs(request).await.map(tonic::Response::into_inner)
    };
    let task = tokio::spawn(
        pump(send, job_id, lease_id, delivery, receiver).instrument(tracing::Span::current()),
    );
    (sender, task)
}

struct Intake {
    receiver: Receiver,
    pending: Pending,
    open: bool,
    dropped_bytes: u64,
}

impl Intake {
    async fn buffer_until<T>(&mut self, done: impl Future<Output = T>) -> T {
        let mut done = std::pin::pin!(done);
        loop {
            tokio::select! {
                biased;
                output = &mut done => return output,
                piece = self.receiver.recv(), if self.open => match piece {
                    Some((stream, bytes, received_at)) => {
                        let lost = self.pending.push_or_lose(stream, &bytes, received_at);
                        self.dropped_bytes = self.dropped_bytes.saturating_add(lost);
                    },
                    None => self.open = false,
                },
            }
        }
    }
}

const fn may_succeed_later(code: tonic::Code) -> bool {
    matches!(
        code,
        tonic::Code::Aborted
            | tonic::Code::Cancelled
            | tonic::Code::DeadlineExceeded
            | tonic::Code::Internal
            | tonic::Code::Unavailable
            | tonic::Code::Unknown
    )
}

struct Upload<S> {
    send: S,
    job_id: i64,
    lease_id: i64,
    delivery: Delivery,
    end: End,
    dropped_bytes: u64,
    duration: Option<std::time::Duration>,
}

impl<S: AsyncFnMut(Requests, std::time::Duration) -> Answer> Upload<S> {
    fn requests(&self, batch: &[Chunk]) -> Requests {
        let request =
            |stream: Stream, data, position, received_at| crate::proto::StreamLogsRequest {
                job_id: self.job_id,
                lease_id: self.lease_id,
                stream: Some(stream.input()),
                data,
                position,
                received_at,
            };
        let mut requests = Vec::with_capacity(batch.len());
        for chunk in batch {
            let position = match self.delivery {
                Delivery::Once(_) => Some(crate::proto::LogPosition {
                    offset: chunk.offset,
                    lost_before: chunk.lost_before,
                }),
                Delivery::Unpositioned => {
                    if chunk.lost_before > 0 {
                        let line = format!(
                            "[garimpo-worker] {} bytes of log were lost to a failed upload\n",
                            chunk.lost_before
                        );
                        requests.push(request(Stream::System, line.into_bytes(), None, None));
                    }
                    None
                },
            };
            requests.push(request(
                chunk.stream,
                chunk.data.clone(),
                position,
                Some(chunk.received_at.into()),
            ));
        }
        requests
    }

    async fn attempt(&mut self, batch: &[Chunk], timeout: std::time::Duration) -> Answer {
        let requests = self.requests(batch);
        let started = tokio::time::Instant::now();
        let answer = tokio::time::timeout(timeout, (self.send)(requests, timeout))
            .await
            .unwrap_or_else(|_| Err(tonic::Status::deadline_exceeded("the upload timed out")));
        let spent = self.duration.unwrap_or(std::time::Duration::ZERO);
        self.duration = Some(spent.saturating_add(started.elapsed()));
        answer
    }

    async fn deliver(&mut self, batch: &[Chunk], intake: &mut Intake, last_try: bool) -> Answer {
        let retries = match self.delivery {
            Delivery::Once(_) if last_try => Retries::AFTER_THE_END,
            Delivery::Once(retries) => retries,
            Delivery::Unpositioned => return self.attempt(batch, UPLOAD_TIMEOUT).await,
        };
        let deadline = tokio::time::Instant::now() + retries.window;
        let mut answer = self.attempt(batch, UPLOAD_TIMEOUT.min(retries.window)).await;
        let mut attempt = 1;
        loop {
            let Err(status) = &answer else { return answer };
            let Some(backoff) = retries.backoff_after(attempt) else { return answer };
            let retry_at = tokio::time::Instant::now() + backoff;
            if !may_succeed_later(status.code()) || retry_at >= deadline {
                return answer;
            }
            tracing::warn!(job_id = self.job_id, attempt, %status, "a log upload failed; retrying");
            intake.buffer_until(tokio::time::sleep_until(retry_at)).await;
            let timeout = UPLOAD_TIMEOUT.min(deadline.duration_since(retry_at));
            answer = intake.buffer_until(self.attempt(batch, timeout)).await;
            attempt += 1;
        }
    }

    async fn flush(&mut self, intake: &mut Intake) {
        let mut last_try = false;
        while let Some(batch) = intake.pending.take() {
            let bytes = data_bytes(&batch);
            if self.end != End::Uploaded {
                self.dropped_bytes = self.dropped_bytes.saturating_add(bytes);
                continue;
            }
            let job_id = self.job_id;
            match self.deliver(&batch, intake, last_try).await {
                Ok(response) => {
                    if response.truncated {
                        tracing::warn!(job_id, "the job's log reached garimpo's byte cap");
                        self.end = End::Capped;
                    }
                },
                Err(status) if status.code() == tonic::Code::FailedPrecondition => {
                    tracing::warn!(
                        job_id, %status, "garimpo refused the job's log: the lease is gone"
                    );
                    self.dropped_bytes = self.dropped_bytes.saturating_add(bytes);
                    self.end = End::LeaseLost;
                },
                Err(status) => {
                    tracing::warn!(
                        job_id, %status, bytes, "a log upload failed; its bytes are lost"
                    );
                    self.dropped_bytes = self.dropped_bytes.saturating_add(bytes);
                    intake.pending.give_up(&batch);
                    if !intake.open && matches!(self.delivery, Delivery::Once(_)) {
                        if last_try {
                            let unsent = length(intake.pending.bytes());
                            self.dropped_bytes = self.dropped_bytes.saturating_add(unsent);
                            return;
                        }
                        last_try = true;
                    }
                },
            }
        }
    }
}

pub async fn pump(
    send: impl AsyncFnMut(Requests, std::time::Duration) -> Answer,
    job_id: i64,
    lease_id: i64,
    delivery: Delivery,
    receiver: Receiver,
) -> Uploaded {
    let mut upload = Upload {
        send,
        job_id,
        lease_id,
        delivery,
        end: End::Uploaded,
        dropped_bytes: 0,
        duration: None,
    };
    let mut intake = Intake { receiver, pending: Pending::default(), open: true, dropped_bytes: 0 };
    let mut tick = tokio::time::interval(FLUSH_EVERY);
    tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    while intake.open {
        tokio::select! {
            piece = intake.receiver.recv() => {
                if let Some((stream, bytes, received_at)) = piece {
                    intake.pending.push(stream, &bytes, received_at);
                } else {
                    intake.open = false;
                }
                if !intake.open || intake.pending.is_full() {
                    upload.flush(&mut intake).await;
                }
            },
            _ = tick.tick() => upload.flush(&mut intake).await,
        }
    }
    Uploaded {
        end: upload.end,
        dropped_bytes: upload.dropped_bytes.saturating_add(intake.dropped_bytes),
        duration: upload.duration,
    }
}

#[cfg(test)]
mod tests {
    #[tokio::test]
    async fn keeps_the_last_whole_lines_of_the_log() {
        let (logs, mut receiver) = crate::upload::channel();
        let drain = tokio::spawn(async move { while receiver.recv().await.is_some() {} });
        assert_eq!(logs.last_lines(), "");
        logs.send(crate::upload::Stream::Stderr, b"\x1b[31mone\x1b[0m\0\n".to_vec()).await;
        logs.system("two").await;
        assert_eq!(logs.last_lines(), "one\n[garimpo-worker] two");
        let long = format!("{}\n", "x".repeat(1_000));
        for _ in 0..20 {
            logs.send(crate::upload::Stream::Stdout, long.clone().into_bytes()).await;
        }
        let kept = logs.last_lines();
        assert_eq!(kept.lines().count(), 8);
        assert!(kept.lines().all(|line| line.len() == 1_000));
        drop(logs);
        drain.await.unwrap();
    }

    const RETRIES: crate::upload::Retries = crate::upload::Retries::DEFAULT;

    fn chunks(batch: Option<Vec<crate::upload::Chunk>>) -> Vec<(crate::upload::Stream, Vec<u8>)> {
        batch.unwrap().into_iter().map(|chunk| (chunk.stream, chunk.data)).collect()
    }

    fn positions(requests: crate::upload::Requests) -> Vec<(u64, u64, usize)> {
        requests
            .into_iter()
            .map(|request| {
                let position = request.position.unwrap();
                (position.offset, position.lost_before, request.data.len())
            })
            .collect()
    }

    fn accepted() -> crate::proto::StreamLogsResponse {
        crate::proto::StreamLogsResponse::default()
    }

    #[test]
    fn receipt_window_is_half_open_and_anchored_to_the_first_read() {
        let mut pending = crate::upload::Pending::default();
        let stream = crate::upload::Stream::Stdout;
        let first = std::time::UNIX_EPOCH;
        let boundary = first + crate::upload::FLUSH_EVERY;
        pending.push(stream, b"a", first);
        pending.push(stream, b"b", boundary - std::time::Duration::from_nanos(1));
        pending.push(stream, b"c", boundary);
        pending.push(stream, b"d", first);
        let batch = pending.take().unwrap();
        assert_eq!(batch.len(), 3);
        assert_eq!(batch[0].data, b"ab");
        assert_eq!(batch[0].received_at, first);
        assert_eq!(batch[1].received_at, boundary);
        assert_eq!(batch[2].received_at, first);
    }

    #[test]
    fn merges_a_stream_into_its_last_chunk_and_splits_at_the_chunk_cap() {
        let mut pending = crate::upload::Pending::default();
        pending.push(crate::upload::Stream::Stdout, b"ab", std::time::UNIX_EPOCH);
        pending.push(crate::upload::Stream::Stdout, b"cd", std::time::UNIX_EPOCH);
        pending.push(crate::upload::Stream::Stderr, b"e", std::time::UNIX_EPOCH);
        pending.push(crate::upload::Stream::Stdout, b"f", std::time::UNIX_EPOCH);
        assert_eq!(pending.bytes(), 6);
        assert_eq!(
            chunks(pending.take()),
            [
                (crate::upload::Stream::Stdout, b"abcd".to_vec()),
                (crate::upload::Stream::Stderr, b"e".to_vec()),
                (crate::upload::Stream::Stdout, b"f".to_vec()),
            ]
        );
        assert_eq!(pending.bytes(), 0);

        let big = vec![7_u8; crate::upload::CHUNK_BYTES_MAX * 2 + 10];
        pending.push(crate::upload::Stream::Stdout, b"x", std::time::UNIX_EPOCH);
        pending.push(crate::upload::Stream::Stdout, &big, std::time::UNIX_EPOCH);
        let chunks = chunks(pending.take());
        let sizes: Vec<usize> = chunks.iter().map(|(_, data)| data.len()).collect();
        assert_eq!(sizes, [crate::upload::CHUNK_BYTES_MAX, crate::upload::CHUNK_BYTES_MAX, 11]);
        assert_eq!(sizes.iter().sum::<usize>(), big.len() + 1);
        assert_eq!(pending.take(), None);
    }

    #[test]
    fn is_full_at_the_flush_bytes() {
        let mut pending = crate::upload::Pending::default();
        pending.push(
            crate::upload::Stream::Stdout,
            &vec![0_u8; crate::upload::FLUSH_BYTES - 1],
            std::time::UNIX_EPOCH,
        );
        assert!(!pending.is_full());
        pending.push(crate::upload::Stream::Stderr, b"z", std::time::UNIX_EPOCH);
        assert!(pending.is_full());
    }

    #[test]
    fn a_batch_given_up_is_lost_before_the_next_chunk_with_all_it_had_lost() {
        let mut pending = crate::upload::Pending::default();
        pending.push(crate::upload::Stream::Stdout, b"first", std::time::UNIX_EPOCH);
        let first = pending.take().unwrap();
        pending.give_up(&first);
        pending.push(crate::upload::Stream::Stdout, b"second", std::time::UNIX_EPOCH);
        let second = pending.take().unwrap();
        assert_eq!((second[0].offset, second[0].lost_before), (5, 5));

        pending.push(crate::upload::Stream::Stdout, b"third", std::time::UNIX_EPOCH);
        pending.give_up(&second);
        let third = pending.take().unwrap();
        assert_eq!((third[0].offset, third[0].lost_before), (11, 11));
    }

    #[tokio::test(start_paused = true)]
    async fn output_past_the_buffer_is_dropped_while_retrying_and_declared_lost() {
        let (sender, receiver) = crate::upload::channel();
        let piece = crate::upload::CHUNK_BYTES_MAX;
        let pieces = 2 * crate::upload::BUFFER_BYTES_MAX / piece;
        let writer = tokio::spawn(async move {
            sender.send(crate::upload::Stream::Stdout, b"start".to_vec()).await;
            tokio::time::sleep(crate::upload::FLUSH_EVERY * 2).await;
            for _ in 0..pieces {
                sender.send(crate::upload::Stream::Stdout, vec![1; piece]).await;
            }
            tokio::time::sleep(RETRIES.window).await;
            sender.send(crate::upload::Stream::Stdout, b"end".to_vec()).await;
        });
        let mut calls = 0;
        let mut stored = Vec::new();
        let uploaded = crate::upload::pump(
            async |requests, _| {
                calls += 1;
                if calls < 4 {
                    return Err(tonic::Status::unknown("commit canceled"));
                }
                stored.extend(positions(requests));
                Ok(accepted())
            },
            1,
            1,
            crate::upload::Delivery::Once(RETRIES),
            receiver,
        )
        .await;
        writer.await.unwrap();

        let written = u64::try_from(b"start".len() + pieces * piece + b"end".len()).unwrap();
        let buffered = u64::try_from(b"start".len() + crate::upload::BUFFER_BYTES_MAX).unwrap();
        let lost = written - 3 - buffered;
        assert_eq!(uploaded.end, crate::upload::End::Uploaded);
        assert_eq!(uploaded.dropped_bytes, lost);
        assert_eq!(stored.last(), Some(&(written - 3, lost, 3)));
        let mut end = 0;
        for (offset, lost_before, bytes) in stored {
            assert_eq!(offset - lost_before, end);
            end = offset + u64::try_from(bytes).unwrap();
        }
        assert_eq!(end, written);
    }

    #[tokio::test(start_paused = true)]
    async fn a_failing_upload_stops_at_its_attempts_and_a_hanging_one_at_its_window() {
        for hangs in [false, true] {
            let (sender, receiver) = crate::upload::channel();
            sender.send(crate::upload::Stream::Stdout, b"lost".to_vec()).await;
            drop(sender);
            let started = tokio::time::Instant::now();
            let mut calls = 0;
            let uploaded = crate::upload::pump(
                async |_, _| {
                    calls += 1;
                    if hangs {
                        std::future::pending::<()>().await;
                    }
                    Err(tonic::Status::unavailable("down"))
                },
                1,
                1,
                crate::upload::Delivery::Once(RETRIES),
                receiver,
            )
            .await;
            assert_eq!(uploaded.dropped_bytes, 4);
            assert_eq!(uploaded.end, crate::upload::End::Uploaded);
            assert!(started.elapsed() <= RETRIES.window, "{:?}", started.elapsed());
            assert_eq!(calls, if hangs { 2 } else { RETRIES.attempts_max.get() });
        }
    }

    #[tokio::test(start_paused = true)]
    async fn the_rest_of_an_ended_log_gets_one_last_attempt_that_declares_the_loss() {
        for recovers in [false, true] {
            let (sender, receiver) = crate::upload::channel();
            let writer = tokio::spawn(async move {
                sender.send(crate::upload::Stream::Stdout, b"first".to_vec()).await;
                tokio::time::sleep(crate::upload::FLUSH_EVERY * 2).await;
                sender.send(crate::upload::Stream::Stdout, b"rest".to_vec()).await;
            });
            let mut calls = 0;
            let mut stored = Vec::new();
            let uploaded = crate::upload::pump(
                async |requests, _| {
                    calls += 1;
                    if !recovers || calls <= RETRIES.attempts_max.get() {
                        return Err(tonic::Status::unavailable("down"));
                    }
                    stored.extend(positions(requests));
                    Ok(accepted())
                },
                1,
                1,
                crate::upload::Delivery::Once(RETRIES),
                receiver,
            )
            .await;
            writer.await.unwrap();
            assert_eq!(calls, RETRIES.attempts_max.get() + 1);
            assert_eq!(uploaded.dropped_bytes, if recovers { 5 } else { 9 });
            assert_eq!(stored, if recovers { vec![(5, 5, 4)] } else { vec![] });
        }
    }

    #[tokio::test(start_paused = true)]
    async fn a_lost_lease_or_a_refused_chunk_is_not_retried() {
        for (status, end) in [
            (tonic::Status::failed_precondition("stale"), crate::upload::End::LeaseLost),
            (tonic::Status::out_of_range("gap"), crate::upload::End::Uploaded),
        ] {
            let (sender, receiver) = crate::upload::channel();
            sender.send(crate::upload::Stream::Stdout, b"lost".to_vec()).await;
            drop(sender);
            let mut calls = 0;
            let uploaded = crate::upload::pump(
                async |_, _| {
                    calls += 1;
                    Err(status.clone())
                },
                1,
                1,
                crate::upload::Delivery::Once(RETRIES),
                receiver,
            )
            .await;
            assert_eq!((uploaded.end, uploaded.dropped_bytes, calls), (end, 4, 1));
        }
    }

    #[tokio::test(start_paused = true)]
    async fn a_server_without_positions_gets_one_attempt_and_the_notice_from_the_worker() {
        let (sender, receiver) = crate::upload::channel();
        let writer = tokio::spawn(async move {
            sender.send(crate::upload::Stream::Stdout, b"first".to_vec()).await;
            tokio::time::sleep(crate::upload::FLUSH_EVERY * 2).await;
            sender.send(crate::upload::Stream::Stdout, b"second".to_vec()).await;
        });
        let mut calls = 0;
        let mut stored = Vec::new();
        let uploaded = crate::upload::pump(
            async |requests, _| {
                calls += 1;
                if calls == 1 {
                    return Err(tonic::Status::unknown("commit canceled"));
                }
                for request in requests {
                    assert_eq!(request.position, None);
                    stored.extend(request.data);
                }
                Ok(accepted())
            },
            1,
            1,
            crate::upload::Delivery::of_lease(false),
            receiver,
        )
        .await;
        writer.await.unwrap();
        assert_eq!((uploaded.dropped_bytes, calls), (5, 2));
        assert_eq!(
            String::from_utf8(stored).unwrap(),
            "[garimpo-worker] 5 bytes of log were lost to a failed upload\nsecond"
        );
    }
}
