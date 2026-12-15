use tracing::Instrument as _;

pub const CHUNK_BYTES_MAX: usize = 65_536;
pub const FLUSH_BYTES: usize = 256 * 1024;
pub const FLUSH_EVERY: std::time::Duration = std::time::Duration::from_millis(300);
pub const CHUNKS_PER_UPLOAD_MAX: usize = 512;
const QUEUE_PIECES: usize = 64;
const UPLOAD_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(30);

const _: () = assert!(FLUSH_BYTES.div_ceil(CHUNK_BYTES_MAX) + 2 <= CHUNKS_PER_UPLOAD_MAX);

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

#[derive(Debug, Default, PartialEq, Eq)]
pub struct Pending {
    chunks: Vec<(Stream, Vec<u8>)>,
    bytes: usize,
}

impl Pending {
    pub fn push(&mut self, stream: Stream, mut bytes: &[u8]) {
        while !bytes.is_empty() {
            let room = match self.chunks.last() {
                Some((last, data)) if *last == stream => CHUNK_BYTES_MAX - data.len(),
                _ => 0,
            };
            if room == 0 {
                let take = bytes.len().min(CHUNK_BYTES_MAX);
                let (head, tail) = bytes.split_at(take);
                self.chunks.push((stream, head.to_vec()));
                self.bytes += take;
                bytes = tail;
                continue;
            }
            let take = bytes.len().min(room);
            let (head, tail) = bytes.split_at(take);
            if let Some((_, data)) = self.chunks.last_mut() {
                data.extend_from_slice(head);
            }
            self.bytes += take;
            bytes = tail;
        }
        assert!(self.chunks.iter().all(|(_, data)| !data.is_empty()));
        assert!(self.chunks.iter().all(|(_, data)| data.len() <= CHUNK_BYTES_MAX));
    }

    #[must_use]
    pub const fn bytes(&self) -> usize {
        self.bytes
    }

    #[must_use]
    pub fn is_full(&self) -> bool {
        self.bytes >= FLUSH_BYTES || self.chunks.len() + 2 >= CHUNKS_PER_UPLOAD_MAX
    }

    fn take(&mut self) -> Vec<(Stream, Vec<u8>)> {
        self.bytes = 0;
        std::mem::take(&mut self.chunks)
    }
}

#[derive(Clone)]
pub struct Sender(tokio::sync::mpsc::Sender<(Stream, Vec<u8>)>);

impl Sender {
    pub async fn send(&self, stream: Stream, bytes: Vec<u8>) {
        if bytes.is_empty() {
            return;
        }
        if self.0.send((stream, bytes)).await.is_err() {
            tracing::warn!("the log upload ended before the job's output did");
        }
    }

    pub async fn system(&self, line: &str) {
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

pub type Receiver = tokio::sync::mpsc::Receiver<(Stream, Vec<u8>)>;

#[must_use]
pub fn channel() -> (Sender, Receiver) {
    let (sender, receiver) = tokio::sync::mpsc::channel(QUEUE_PIECES);
    (Sender(sender), receiver)
}

pub fn start(
    client: crate::agent::Client,
    job_id: i64,
    lease_id: i64,
) -> (Sender, tokio::task::JoinHandle<Uploaded>) {
    let (sender, receiver) = channel();
    let task =
        tokio::spawn(pump(client, job_id, lease_id, receiver).instrument(tracing::Span::current()));
    (sender, task)
}

struct Upload {
    client: crate::agent::Client,
    job_id: i64,
    lease_id: i64,
    end: End,
    dropped_bytes: u64,
    unreported_drop: u64,
    duration: Option<std::time::Duration>,
}

impl Upload {
    async fn flush(&mut self, pending: &mut Pending) {
        let bytes = u64::try_from(pending.bytes()).unwrap_or(u64::MAX);
        let mut chunks = pending.take();
        if chunks.is_empty() {
            return;
        }
        if self.end != End::Uploaded {
            self.dropped_bytes = self.dropped_bytes.saturating_add(bytes);
            return;
        }
        if self.unreported_drop > 0 {
            let line = format!(
                "[garimpo-worker] {} bytes of log were lost to a failed upload\n",
                self.unreported_drop
            );
            chunks.insert(0, (Stream::System, line.into_bytes()));
        }
        let (job_id, lease_id) = (self.job_id, self.lease_id);
        let requests: Vec<crate::proto::StreamLogsRequest> = chunks
            .into_iter()
            .map(|(stream, data)| crate::proto::StreamLogsRequest {
                job_id,
                lease_id,
                stream: Some(stream.input()),
                data,
            })
            .collect();
        let mut request = tonic::Request::new(tokio_stream::iter(requests));
        request.set_timeout(UPLOAD_TIMEOUT);
        let started = tokio::time::Instant::now();
        let response = self.client.stream_logs(request).await;
        let elapsed = started.elapsed();
        self.duration =
            Some(self.duration.unwrap_or(std::time::Duration::ZERO).saturating_add(elapsed));
        match response {
            Ok(response) => {
                self.unreported_drop = 0;
                if response.into_inner().truncated {
                    tracing::warn!(job_id, "the job's log reached garimpo's byte cap");
                    self.end = End::Capped;
                }
            },
            Err(status) if status.code() == tonic::Code::FailedPrecondition => {
                tracing::warn!(job_id, %status, "garimpo refused the job's log: the lease is gone");
                self.dropped_bytes = self.dropped_bytes.saturating_add(bytes);
                self.end = End::LeaseLost;
            },
            Err(status) => {
                tracing::warn!(job_id, %status, bytes, "a log upload failed; its bytes are lost");
                self.dropped_bytes = self.dropped_bytes.saturating_add(bytes);
                self.unreported_drop = self.unreported_drop.saturating_add(bytes);
            },
        }
    }
}

async fn pump(
    client: crate::agent::Client,
    job_id: i64,
    lease_id: i64,
    mut receiver: Receiver,
) -> Uploaded {
    let mut upload = Upload {
        client,
        job_id,
        lease_id,
        end: End::Uploaded,
        dropped_bytes: 0,
        unreported_drop: 0,
        duration: None,
    };
    let mut pending = Pending::default();
    let mut tick = tokio::time::interval(FLUSH_EVERY);
    tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    loop {
        tokio::select! {
            piece = receiver.recv() => {
                let Some((stream, bytes)) = piece else {
                    upload.flush(&mut pending).await;
                    break;
                };
                pending.push(stream, &bytes);
                if pending.is_full() {
                    upload.flush(&mut pending).await;
                }
            },
            _ = tick.tick() => upload.flush(&mut pending).await,
        }
    }
    Uploaded { end: upload.end, dropped_bytes: upload.dropped_bytes, duration: upload.duration }
}

#[cfg(test)]
mod tests {
    #[test]
    fn merges_a_stream_into_its_last_chunk_and_splits_at_the_chunk_cap() {
        let mut pending = crate::upload::Pending::default();
        pending.push(crate::upload::Stream::Stdout, b"ab");
        pending.push(crate::upload::Stream::Stdout, b"cd");
        pending.push(crate::upload::Stream::Stderr, b"e");
        pending.push(crate::upload::Stream::Stdout, b"f");
        assert_eq!(pending.bytes(), 6);
        assert_eq!(
            pending.take(),
            [
                (crate::upload::Stream::Stdout, b"abcd".to_vec()),
                (crate::upload::Stream::Stderr, b"e".to_vec()),
                (crate::upload::Stream::Stdout, b"f".to_vec()),
            ]
        );
        assert_eq!(pending.bytes(), 0);

        let big = vec![7_u8; crate::upload::CHUNK_BYTES_MAX * 2 + 10];
        pending.push(crate::upload::Stream::Stdout, b"x");
        pending.push(crate::upload::Stream::Stdout, &big);
        let chunks = pending.take();
        let sizes: Vec<usize> = chunks.iter().map(|(_, data)| data.len()).collect();
        assert_eq!(sizes, [crate::upload::CHUNK_BYTES_MAX, crate::upload::CHUNK_BYTES_MAX, 11]);
        assert_eq!(sizes.iter().sum::<usize>(), big.len() + 1);
    }

    #[test]
    fn is_full_at_the_flush_bytes() {
        let mut pending = crate::upload::Pending::default();
        pending.push(crate::upload::Stream::Stdout, &vec![0_u8; crate::upload::FLUSH_BYTES - 1]);
        assert!(!pending.is_full());
        pending.push(crate::upload::Stream::Stderr, b"z");
        assert!(pending.is_full());
    }
}
