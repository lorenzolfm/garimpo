const READ_BYTES: usize = 16_384;
const HOLD: std::time::Duration = std::time::Duration::from_millis(250);

const _: () = assert!(READ_BYTES > 0);
const _: () = assert!(!HOLD.is_zero());

enum LiveLog {
    Open(Vec<u8>),
    Ended,
}

struct LiveStream {
    handle: crate::spec::JobHandle,
    log: std::sync::Arc<std::sync::Mutex<LiveLog>>,
    task: tokio::task::AbortHandle,
}

impl Drop for LiveStream {
    fn drop(&mut self) {
        self.task.abort();
    }
}

#[derive(Debug, Eq, PartialEq)]
pub(crate) enum LiveRead {
    Chunk(crate::spec::LogChunk),
    Ended,
    NotFollowed,
}

#[derive(Clone)]
pub(crate) struct LiveLogs {
    streams: std::sync::Arc<std::sync::Mutex<std::collections::VecDeque<LiveStream>>>,
    streams_max: usize,
    log_bytes_max: usize,
}

impl LiveLogs {
    #[must_use]
    pub(crate) fn new(streams_max: usize, log_bytes_max: usize) -> Self {
        assert!(streams_max > 0);
        assert!(log_bytes_max > 0);
        Self {
            streams: std::sync::Arc::new(std::sync::Mutex::new(std::collections::VecDeque::new())),
            streams_max,
            log_bytes_max,
        }
    }

    #[must_use]
    pub(crate) fn read(
        &self,
        handle: &crate::spec::JobHandle,
        offset: u64,
        max_bytes: usize,
    ) -> LiveRead {
        let mut streams = lock(&self.streams);
        let Some(stream) = streams.iter().find(|stream| stream.handle == *handle) else {
            return LiveRead::NotFollowed;
        };
        let read = match &*lock(&stream.log) {
            LiveLog::Open(bytes) => {
                LiveRead::Chunk(crate::spec::slice_log_buffer(bytes, offset, max_bytes, false))
            },
            LiveLog::Ended => LiveRead::Ended,
        };
        if read == LiveRead::Ended {
            streams.retain(|stream| stream.handle != *handle);
        }
        read
    }

    pub(crate) fn follow(
        &self,
        handle: &crate::spec::JobHandle,
        spawn: impl FnOnce()
            -> std::io::Result<(tokio::process::Child, tokio::net::unix::pipe::Receiver)>,
    ) -> std::io::Result<()> {
        let mut streams = lock(&self.streams);
        if streams.iter().any(|stream| stream.handle == *handle) {
            return Ok(());
        }
        let (child, reader) = spawn()?;
        let log = std::sync::Arc::new(std::sync::Mutex::new(LiveLog::Open(Vec::new())));
        let copy = copy_live_log(child, reader, std::sync::Arc::clone(&log), self.log_bytes_max);
        let task = tokio::spawn(copy).abort_handle();
        if streams.len() == self.streams_max {
            drop(streams.pop_front());
        }
        streams.push_back(LiveStream { handle: handle.clone(), log, task });
        assert!(streams.len() <= self.streams_max);
        Ok(())
    }

    pub(crate) fn stop(&self, handle: &crate::spec::JobHandle) {
        lock(&self.streams).retain(|stream| stream.handle != *handle);
    }
}

impl std::fmt::Debug for LiveLogs {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("LiveLogs")
            .field("stream_count", &lock(&self.streams).len())
            .field("streams_max", &self.streams_max)
            .field("log_bytes_max", &self.log_bytes_max)
            .finish()
    }
}

fn lock<T>(mutex: &std::sync::Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

async fn copy_live_log(
    child: tokio::process::Child,
    mut reader: tokio::net::unix::pipe::Receiver,
    log: std::sync::Arc<std::sync::Mutex<LiveLog>>,
    log_bytes_max: usize,
) {
    use tokio::io::AsyncReadExt as _;

    let mut chunk = [0_u8; READ_BYTES];
    let mut held = Vec::with_capacity(READ_BYTES);
    let mut room = log_bytes_max;
    while room > 0 {
        let wait = if held.is_empty() { std::time::Duration::MAX } else { HOLD };
        let fresh = match tokio::time::timeout(wait, reader.read(&mut chunk)).await {
            Ok(Ok(0)) => {
                *lock(&log) = LiveLog::Ended;
                break;
            },
            Ok(Ok(read)) => &chunk[..read],
            Ok(Err(error)) => {
                tracing::debug!(%error, "live podman log stream failed");
                *lock(&log) = LiveLog::Ended;
                break;
            },
            Err(_elapsed) => &[],
        };
        let settled = held.len().min(room);
        if let LiveLog::Open(bytes) = &mut *lock(&log) {
            bytes.extend_from_slice(&held[..settled]);
            assert!(bytes.len() <= log_bytes_max);
        }
        room -= settled;
        held.clear();
        held.extend_from_slice(fresh);
    }
    drop(child);
}
