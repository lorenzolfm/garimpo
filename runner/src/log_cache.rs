pub(crate) const DEFAULT_MAX_ENTRIES: usize = 16;
pub(crate) const DEFAULT_MAX_TOTAL_BYTES: usize = 32 * 1024 * 1024;

const _: () = assert!(DEFAULT_MAX_ENTRIES > 0);
const _: () = assert!(DEFAULT_MAX_TOTAL_BYTES >= crate::spec::LOG_READ_MAX_BYTES * 2);

#[derive(Clone)]
pub(crate) struct LogWindow {
    start: u64,
    bytes: bytes::Bytes,
    reaches_end: bool,
}

impl LogWindow {
    #[must_use]
    pub(crate) fn new(start: u64, bytes: bytes::Bytes, reaches_end: bool) -> Self {
        if !reaches_end {
            assert!(!bytes.is_empty());
        }
        Self { start, bytes, reaches_end }
    }

    #[must_use]
    pub(crate) fn len(&self) -> usize {
        self.bytes.len()
    }

    #[must_use]
    pub(crate) fn read(&self, offset: u64, max_bytes: usize) -> Option<crate::spec::LogChunk> {
        let relative = offset.checked_sub(self.start)?;
        let holds_offset =
            usize::try_from(relative).is_ok_and(|relative| relative < self.bytes.len());
        if !holds_offset && !self.reaches_end {
            return None;
        }
        let mut chunk =
            crate::spec::slice_log_buffer(&self.bytes, relative, max_bytes, self.reaches_end);
        chunk.next_offset = chunk.next_offset.checked_add(self.start)?;
        assert!(chunk.next_offset >= offset);
        Some(chunk)
    }
}

struct TerminalLogCacheInner {
    entries: std::collections::HashMap<crate::spec::JobHandle, LogWindow>,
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

    fn get(&self, handle: &crate::spec::JobHandle) -> Option<LogWindow> {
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

    fn insert(&mut self, handle: crate::spec::JobHandle, window: LogWindow) {
        let window_len = window.len();
        if window_len > self.max_total_bytes {
            return;
        }

        if let Some(existing) = self.entries.remove(&handle) {
            self.total_bytes = self.total_bytes.saturating_sub(existing.len());
            self.order.retain(|item| item != &handle);
        }

        while !self.entries.is_empty()
            && (self.entries.len() >= self.max_entries
                || self.total_bytes.saturating_add(window_len) > self.max_total_bytes)
        {
            let Some(oldest) = self.order.pop_front() else {
                break;
            };
            if let Some(evicted) = self.entries.remove(&oldest) {
                self.total_bytes = self.total_bytes.saturating_sub(evicted.len());
            }
        }

        let previous = self.entries.insert(handle.clone(), window);
        assert!(previous.is_none());
        self.order.push_back(handle);
        self.total_bytes = self.total_bytes.saturating_add(window_len);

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
    pub(crate) fn get(&self, handle: &crate::spec::JobHandle) -> Option<LogWindow> {
        let guard = self.inner.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        guard.get(handle)
    }

    pub(crate) fn insert(&self, handle: crate::spec::JobHandle, window: LogWindow) {
        let mut guard = self.inner.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        guard.insert(handle, window);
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

#[cfg(test)]
mod tests {
    fn handle(id: u128) -> crate::spec::JobHandle {
        crate::spec::JobHandle::for_run(uuid::Uuid::from_u128(id))
    }

    fn whole(bytes: &'static [u8]) -> super::LogWindow {
        super::LogWindow::new(0, bytes::Bytes::from_static(bytes), true)
    }

    fn cached_bytes(
        cache: &super::TerminalLogCache,
        handle: &crate::spec::JobHandle,
    ) -> Option<bytes::Bytes> {
        cache.get(handle).map(|window| window.bytes)
    }

    #[test]
    fn window_reads_only_offsets_that_it_holds() {
        let chunk = |bytes: &[u8], next_offset, complete| {
            Some(crate::spec::LogChunk { bytes: bytes.to_vec(), next_offset, complete })
        };

        let middle = super::LogWindow::new(10, bytes::Bytes::from_static(b"abcdef"), false);
        assert_eq!(middle.read(9, 4), None);
        assert_eq!(middle.read(10, 4), chunk(b"abcd", 14, false));
        assert_eq!(middle.read(14, 4), chunk(b"ef", 16, false));
        assert_eq!(middle.read(15, 0), chunk(b"", 15, false));
        assert_eq!(middle.read(16, 4), None);
        assert_eq!(middle.read(u64::MAX, 4), None);

        let last = super::LogWindow::new(16, bytes::Bytes::from_static(b"gh"), true);
        assert_eq!(last.read(15, 4), None);
        assert_eq!(last.read(16, 1), chunk(b"g", 17, false));
        assert_eq!(last.read(17, 4), chunk(b"h", 18, true));
        assert_eq!(last.read(18, 0), chunk(b"", 18, true));
        assert_eq!(last.read(u64::MAX, 4), chunk(b"", u64::MAX, true));
    }

    #[test]
    fn cache_evicts_oldest_entries_when_entry_limit_exceeded() {
        let cache = super::TerminalLogCache::with_limits(2, 1024);
        let h1 = handle(1);
        let h2 = handle(2);
        let h3 = handle(3);

        cache.insert(h1.clone(), whole(b"one"));
        cache.insert(h2.clone(), whole(b"two"));
        assert_eq!(cached_bytes(&cache, &h1), Some(bytes::Bytes::from_static(b"one")));
        assert_eq!(cached_bytes(&cache, &h2), Some(bytes::Bytes::from_static(b"two")));

        cache.insert(h3.clone(), whole(b"three"));
        assert_eq!(cached_bytes(&cache, &h1), None);
        assert_eq!(cached_bytes(&cache, &h2), Some(bytes::Bytes::from_static(b"two")));
        assert_eq!(cached_bytes(&cache, &h3), Some(bytes::Bytes::from_static(b"three")));
    }

    #[test]
    fn cache_evicts_oldest_entries_when_byte_limit_exceeded() {
        let cache = super::TerminalLogCache::with_limits(16, 10);
        let h1 = handle(1);
        let h2 = handle(2);
        let h3 = handle(3);

        cache.insert(h1.clone(), whole(b"12345"));
        cache.insert(h2.clone(), whole(b"67890"));
        assert_eq!(cached_bytes(&cache, &h1), Some(bytes::Bytes::from_static(b"12345")));
        assert_eq!(cached_bytes(&cache, &h2), Some(bytes::Bytes::from_static(b"67890")));

        cache.insert(h3.clone(), whole(b"abcdef"));
        assert_eq!(cached_bytes(&cache, &h1), None);
        assert_eq!(cached_bytes(&cache, &h2), None);
        assert_eq!(cached_bytes(&cache, &h3), Some(bytes::Bytes::from_static(b"abcdef")));
    }

    #[test]
    fn cache_skips_single_snapshot_exceeding_total_byte_budget() {
        let cache = super::TerminalLogCache::with_limits(4, 8);
        let h1 = handle(1);
        let h2 = handle(2);

        cache.insert(h1.clone(), whole(b"small"));
        cache.insert(h2.clone(), whole(b"0123456789"));

        assert_eq!(cached_bytes(&cache, &h1), Some(bytes::Bytes::from_static(b"small")));
        assert_eq!(cached_bytes(&cache, &h2), None);
    }

    #[test]
    fn cache_shares_state_across_clones_evicts_on_remove_and_redacts_debug() {
        let cache = super::TerminalLogCache::with_limits(4, 1024);
        let cloned = cache.clone();
        let h1 = handle(1);

        cache.insert(h1.clone(), whole(b"super-secret-log-payload"));
        assert_eq!(
            cached_bytes(&cloned, &h1),
            Some(bytes::Bytes::from_static(b"super-secret-log-payload"))
        );

        let debug = format!("{cache:?}");
        assert!(!debug.contains("super-secret-log-payload"));
        assert!(debug.contains("entry_count: 1"));
        assert!(debug.contains("total_bytes: 24"));

        cloned.evict(&h1);
        assert_eq!(cached_bytes(&cache, &h1), None);
    }

    #[test]
    fn cache_replaces_existing_handle_without_corrupting_byte_accounting() {
        let cache = super::TerminalLogCache::with_limits(2, 10);
        let h1 = handle(1);
        let h2 = handle(2);

        cache.insert(h1.clone(), whole(b"123456"));
        cache.insert(h1.clone(), whole(b"ab"));
        cache.insert(h2.clone(), whole(b"12345678"));

        assert_eq!(cached_bytes(&cache, &h1), Some(bytes::Bytes::from_static(b"ab")));
        assert_eq!(cached_bytes(&cache, &h2), Some(bytes::Bytes::from_static(b"12345678")));
    }
}
