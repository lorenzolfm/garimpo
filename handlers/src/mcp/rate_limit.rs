pub const CALLS_PER_MINUTE_MAX: u32 = 60;
pub const WINDOW: std::time::Duration = std::time::Duration::from_mins(1);
const TRACKED_TOKENS_MAX: usize = 4_096;

const _: () = assert!(CALLS_PER_MINUTE_MAX >= 1);
const _: () = assert!(TRACKED_TOKENS_MAX >= 1);

pub(crate) struct RateLimiter {
    limit: usize,
    entries: std::sync::Mutex<
        std::collections::BTreeMap<
            database::types::McpTokenId,
            std::collections::VecDeque<tokio::time::Instant>,
        >,
    >,
}

impl RateLimiter {
    pub(crate) fn new(calls_per_minute: std::num::NonZeroU32) -> Self {
        let limit = usize::try_from(calls_per_minute.get())
            .unwrap_or_else(|_| unreachable!("NonZeroU32 fits in usize on supported targets"));
        Self { limit, entries: std::sync::Mutex::new(std::collections::BTreeMap::new()) }
    }

    pub(crate) fn check(
        &self,
        token_id: database::types::McpTokenId,
    ) -> Result<(), std::time::Duration> {
        let now = tokio::time::Instant::now();
        let mut map = self.entries.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        if !map.contains_key(&token_id) && map.len() >= TRACKED_TOKENS_MAX {
            prune_stale(&mut map, now);
            if map.len() >= TRACKED_TOKENS_MAX
                && let Some(evict_id) = oldest_token_id(&map)
            {
                drop(map.remove(&evict_id));
            }
        }
        let queue = map
            .entry(token_id)
            .or_insert_with(|| std::collections::VecDeque::with_capacity(self.limit));
        while let Some(&front) = queue.front() {
            if now.saturating_duration_since(front) >= WINDOW {
                let popped = queue.pop_front();
                assert!(popped.is_some());
            } else {
                break;
            }
        }
        if queue.len() >= self.limit {
            let retry_after = queue.front().map_or(WINDOW, |&oldest| {
                WINDOW.saturating_sub(now.saturating_duration_since(oldest))
            });
            return Err(retry_after.max(std::time::Duration::from_secs(1)));
        }
        queue.push_back(now);
        assert!(queue.len() <= self.limit);
        assert!(map.len() <= TRACKED_TOKENS_MAX);
        Ok(())
    }
}

fn prune_stale(
    map: &mut std::collections::BTreeMap<
        database::types::McpTokenId,
        std::collections::VecDeque<tokio::time::Instant>,
    >,
    now: tokio::time::Instant,
) {
    map.retain(|_, queue| {
        while let Some(&front) = queue.front() {
            if now.saturating_duration_since(front) >= WINDOW {
                let popped = queue.pop_front();
                assert!(popped.is_some());
            } else {
                break;
            }
        }
        !queue.is_empty()
    });
}

fn oldest_token_id(
    map: &std::collections::BTreeMap<
        database::types::McpTokenId,
        std::collections::VecDeque<tokio::time::Instant>,
    >,
) -> Option<database::types::McpTokenId> {
    map.iter().min_by_key(|(_, queue)| queue.back().copied()).map(|(&id, _)| id)
}

#[cfg(test)]
mod tests {
    #[tokio::test(start_paused = true)]
    async fn enforces_per_token_calls_per_minute_and_recovers_after_window() {
        let limiter =
            crate::mcp::rate_limit::RateLimiter::new(std::num::NonZeroU32::new(3).unwrap());
        let token_a = database::types::McpTokenId::try_from(1).unwrap();
        let token_b = database::types::McpTokenId::try_from(2).unwrap();

        assert_eq!(limiter.check(token_a), Ok(()));
        assert_eq!(limiter.check(token_a), Ok(()));
        assert_eq!(limiter.check(token_a), Ok(()));
        let retry = limiter.check(token_a).unwrap_err();
        assert!(retry >= std::time::Duration::from_secs(1));
        assert!(retry <= crate::mcp::rate_limit::WINDOW);

        assert_eq!(limiter.check(token_b), Ok(()));

        tokio::time::advance(crate::mcp::rate_limit::WINDOW).await;
        assert_eq!(limiter.check(token_a), Ok(()));
    }
}
