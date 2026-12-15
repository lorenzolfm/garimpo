pub(crate) const DEFAULT_MAX_ENTRIES: usize = 16;
pub(crate) const DEFAULT_MAX_TOTAL_BYTES: usize = 32 * 1024 * 1024;

const _: () = assert!(DEFAULT_MAX_ENTRIES > 0);
const _: () = assert!(DEFAULT_MAX_TOTAL_BYTES >= crate::spec::LOG_READ_MAX_BYTES * 2);

struct TerminalLogCacheInner {
    entries: std::collections::HashMap<crate::spec::JobHandle, bytes::Bytes>,
    order: std::collections::VecDeque<crate::spec::JobHandle>,
    total_bytes: usize,
    max_entries: usize,
    max_total_bytes: usize,
}

impl TerminalLogCacheInner {
    fn new(max_entries: usize, max_total_bytes: usize) -> Self {
        assert!(max_entries > 0);
        assert!(max_total_bytes > 0);
        Self {
            entries: std::collections::HashMap::new(),
            order: std::collections::VecDeque::new(),
            total_bytes: 0,
            max_entries,
            max_total_bytes,
        }
    }

    fn get(&self, handle: &crate::spec::JobHandle) -> Option<bytes::Bytes> {
        self.entries.get(handle).cloned()
    }

    fn evict(&mut self, handle: &crate::spec::JobHandle) {
        if let Some(removed) = self.entries.remove(handle) {
            self.total_bytes = self.total_bytes.saturating_sub(removed.len());
            self.order.retain(|item| item != handle);
        }
        assert_eq!(self.entries.len(), self.order.len());
        assert!(self.total_bytes <= self.max_total_bytes);
    }

    fn insert(&mut self, handle: crate::spec::JobHandle, payload: bytes::Bytes) {
        let payload_len = payload.len();
        if payload_len > self.max_total_bytes {
            return;
        }

        if let Some(existing) = self.entries.remove(&handle) {
            self.total_bytes = self.total_bytes.saturating_sub(existing.len());
            self.order.retain(|item| item != &handle);
        }

        while !self.entries.is_empty()
            && (self.entries.len() >= self.max_entries
                || self.total_bytes.saturating_add(payload_len) > self.max_total_bytes)
        {
            let Some(oldest) = self.order.pop_front() else {
                break;
            };
            if let Some(evicted) = self.entries.remove(&oldest) {
                self.total_bytes = self.total_bytes.saturating_sub(evicted.len());
            }
        }

        let previous = self.entries.insert(handle.clone(), payload);
        assert!(previous.is_none());
        self.order.push_back(handle);
        self.total_bytes = self.total_bytes.saturating_add(payload_len);

        assert!(self.entries.len() <= self.max_entries);
        assert!(self.total_bytes <= self.max_total_bytes);
        assert_eq!(self.entries.len(), self.order.len());
    }
}

#[derive(Clone)]
pub(crate) struct TerminalLogCache {
    inner: std::sync::Arc<std::sync::Mutex<TerminalLogCacheInner>>,
}

impl TerminalLogCache {
    #[must_use]
    pub(crate) fn new() -> Self {
        Self::with_limits(DEFAULT_MAX_ENTRIES, DEFAULT_MAX_TOTAL_BYTES)
    }

    #[must_use]
    pub(crate) fn with_limits(max_entries: usize, max_total_bytes: usize) -> Self {
        Self {
            inner: std::sync::Arc::new(std::sync::Mutex::new(TerminalLogCacheInner::new(
                max_entries,
                max_total_bytes,
            ))),
        }
    }

    #[must_use]
    pub(crate) fn get(&self, handle: &crate::spec::JobHandle) -> Option<bytes::Bytes> {
        let guard = self.inner.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        guard.get(handle)
    }

    pub(crate) fn insert(&self, handle: crate::spec::JobHandle, payload: bytes::Bytes) {
        let mut guard = self.inner.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        guard.insert(handle, payload);
    }

    pub(crate) fn evict(&self, handle: &crate::spec::JobHandle) {
        let mut guard = self.inner.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        guard.evict(handle);
    }
}

impl std::fmt::Debug for TerminalLogCache {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let guard = self.inner.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        formatter
            .debug_struct("TerminalLogCache")
            .field("entry_count", &guard.entries.len())
            .field("total_bytes", &guard.total_bytes)
            .field("max_entries", &guard.max_entries)
            .field("max_total_bytes", &guard.max_total_bytes)
            .finish()
    }
}

#[must_use]
pub(crate) fn slice_log_chunk(
    data: &bytes::Bytes,
    offset: u64,
    max_bytes: usize,
    is_terminal: bool,
) -> crate::spec::LogChunk {
    let capped = max_bytes.min(crate::spec::LOG_READ_MAX_BYTES);
    let total_len = data.len();
    let start = usize::try_from(offset).unwrap_or(total_len).min(total_len);
    let end = start.saturating_add(capped).min(total_len);
    assert!(start <= end);
    assert!(end <= total_len);
    let chunk = data.slice(start..end).to_vec();
    assert!(chunk.len() <= capped);
    let delta = u64::try_from(chunk.len()).unwrap_or(u64::MAX);
    let next_offset = offset.saturating_add(delta);
    assert!(next_offset >= offset);
    let complete = is_terminal && end >= total_len;
    crate::spec::LogChunk { bytes: chunk, next_offset, complete }
}

#[cfg(test)]
mod tests {
    fn handle(id: u128) -> crate::spec::JobHandle {
        crate::spec::JobHandle::for_run(uuid::Uuid::from_u128(id))
    }

    #[test]
    fn cache_evicts_oldest_entries_when_entry_limit_exceeded() {
        let cache = super::TerminalLogCache::with_limits(2, 1024);
        let h1 = handle(1);
        let h2 = handle(2);
        let h3 = handle(3);

        cache.insert(h1.clone(), bytes::Bytes::from_static(b"one"));
        cache.insert(h2.clone(), bytes::Bytes::from_static(b"two"));
        assert_eq!(cache.get(&h1), Some(bytes::Bytes::from_static(b"one")));
        assert_eq!(cache.get(&h2), Some(bytes::Bytes::from_static(b"two")));

        cache.insert(h3.clone(), bytes::Bytes::from_static(b"three"));
        assert_eq!(cache.get(&h1), None);
        assert_eq!(cache.get(&h2), Some(bytes::Bytes::from_static(b"two")));
        assert_eq!(cache.get(&h3), Some(bytes::Bytes::from_static(b"three")));
    }

    #[test]
    fn cache_evicts_oldest_entries_when_byte_limit_exceeded() {
        let cache = super::TerminalLogCache::with_limits(16, 10);
        let h1 = handle(1);
        let h2 = handle(2);
        let h3 = handle(3);

        cache.insert(h1.clone(), bytes::Bytes::from_static(b"12345"));
        cache.insert(h2.clone(), bytes::Bytes::from_static(b"67890"));
        assert_eq!(cache.get(&h1), Some(bytes::Bytes::from_static(b"12345")));
        assert_eq!(cache.get(&h2), Some(bytes::Bytes::from_static(b"67890")));

        cache.insert(h3.clone(), bytes::Bytes::from_static(b"abcdef"));
        assert_eq!(cache.get(&h1), None);
        assert_eq!(cache.get(&h2), None);
        assert_eq!(cache.get(&h3), Some(bytes::Bytes::from_static(b"abcdef")));
    }

    #[test]
    fn cache_skips_single_snapshot_exceeding_total_byte_budget() {
        let cache = super::TerminalLogCache::with_limits(4, 8);
        let h1 = handle(1);
        let h2 = handle(2);

        cache.insert(h1.clone(), bytes::Bytes::from_static(b"small"));
        cache.insert(h2.clone(), bytes::Bytes::from_static(b"0123456789"));

        assert_eq!(cache.get(&h1), Some(bytes::Bytes::from_static(b"small")));
        assert_eq!(cache.get(&h2), None);
    }

    #[test]
    fn cache_shares_state_across_clones_evicts_on_remove_and_redacts_debug() {
        let cache = super::TerminalLogCache::with_limits(4, 1024);
        let cloned = cache.clone();
        let h1 = handle(1);

        cache.insert(h1.clone(), bytes::Bytes::from_static(b"super-secret-log-payload"));
        assert_eq!(cloned.get(&h1), Some(bytes::Bytes::from_static(b"super-secret-log-payload")));

        let debug = format!("{cache:?}");
        assert!(!debug.contains("super-secret-log-payload"));
        assert!(debug.contains("entry_count: 1"));
        assert!(debug.contains("total_bytes: 24"));

        cloned.evict(&h1);
        assert_eq!(cache.get(&h1), None);
    }

    #[test]
    fn cache_replaces_existing_handle_without_corrupting_byte_accounting() {
        let cache = super::TerminalLogCache::with_limits(2, 10);
        let h1 = handle(1);
        let h2 = handle(2);

        cache.insert(h1.clone(), bytes::Bytes::from_static(b"123456"));
        cache.insert(h1.clone(), bytes::Bytes::from_static(b"ab"));
        cache.insert(h2.clone(), bytes::Bytes::from_static(b"12345678"));

        assert_eq!(cache.get(&h1), Some(bytes::Bytes::from_static(b"ab")));
        assert_eq!(cache.get(&h2), Some(bytes::Bytes::from_static(b"12345678")));
    }

    #[test]
    fn slice_log_chunk_preserves_offset_limit_and_complete_semantics() {
        let data = bytes::Bytes::from_static(b"abcdef");

        let zero_read = super::slice_log_chunk(&data, 0, 0, true);
        assert_eq!(zero_read.bytes, b"");
        assert_eq!(zero_read.next_offset, 0);
        assert!(!zero_read.complete);

        let partial = super::slice_log_chunk(&data, 0, 3, true);
        assert_eq!(partial.bytes, b"abc");
        assert_eq!(partial.next_offset, 3);
        assert!(!partial.complete);

        let tail = super::slice_log_chunk(&data, 3, 10, true);
        assert_eq!(tail.bytes, b"def");
        assert_eq!(tail.next_offset, 6);
        assert!(tail.complete);

        let past_eof = super::slice_log_chunk(&data, 100, 10, true);
        assert_eq!(past_eof.bytes, b"");
        assert_eq!(past_eof.next_offset, 100);
        assert!(past_eof.complete);

        let past_eof_zero = super::slice_log_chunk(&data, 6, 0, true);
        assert_eq!(past_eof_zero.bytes, b"");
        assert_eq!(past_eof_zero.next_offset, 6);
        assert!(past_eof_zero.complete);

        let running_tail = super::slice_log_chunk(&data, 0, 10, false);
        assert_eq!(running_tail.bytes, b"abcdef");
        assert_eq!(running_tail.next_offset, 6);
        assert!(!running_tail.complete);

        let empty = bytes::Bytes::new();
        let empty_zero = super::slice_log_chunk(&empty, 0, 0, true);
        assert_eq!(empty_zero.bytes, b"");
        assert_eq!(empty_zero.next_offset, 0);
        assert!(empty_zero.complete);
    }
}
