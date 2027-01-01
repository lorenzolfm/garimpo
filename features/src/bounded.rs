pub const VERIFY_CONCURRENCY_MAX: usize = 8;
pub const QUEUE_MAX: usize = 16;
const _: () = assert!(VERIFY_CONCURRENCY_MAX > 0);
const _: () = assert!(VERIFY_CONCURRENCY_MAX <= QUEUE_MAX);

pub struct Limiter(tokio::sync::Semaphore);

impl Default for Limiter {
    fn default() -> Self {
        Self::new()
    }
}

impl Limiter {
    #[must_use]
    pub const fn new() -> Self {
        Self(tokio::sync::Semaphore::const_new(VERIFY_CONCURRENCY_MAX))
    }

    pub async fn acquire(&self) -> tokio::sync::SemaphorePermit<'_> {
        self.0.acquire().await.unwrap_or_else(|_| unreachable!("a verify limiter is never closed"))
    }
}

enum Slot<F: Future> {
    Running(std::pin::Pin<Box<F>>),
    Ready(F::Output),
}

pub struct Ordered<F: Future> {
    slots: std::collections::VecDeque<Slot<F>>,
}

impl<F: Future> Ordered<F> {
    pub fn new(futures: impl ExactSizeIterator<Item = F>) -> Self {
        assert!(futures.len() <= QUEUE_MAX);
        let slots = futures.map(|future| Slot::Running(Box::pin(future))).collect();
        Self { slots }
    }

    pub async fn next(&mut self) -> Option<F::Output> {
        self.next_until(|_| false).await
    }

    pub async fn next_until(&mut self, stop: impl Fn(&F::Output) -> bool) -> Option<F::Output> {
        let mut first = match self.slots.pop_front()? {
            Slot::Ready(value) => return Some(value),
            Slot::Running(future) => future,
        };
        let value = std::future::poll_fn(|context| {
            if let std::task::Poll::Ready(value) = first.as_mut().poll(context) {
                return std::task::Poll::Ready(value);
            }
            let remaining = VERIFY_CONCURRENCY_MAX - 1;
            for (index, slot) in self.slots.iter_mut().take(remaining).enumerate() {
                let Slot::Running(future) = slot else { continue };
                let std::task::Poll::Ready(output) = future.as_mut().poll(context) else {
                    continue;
                };
                let last = stop(&output);
                *slot = Slot::Ready(output);
                if last {
                    self.slots.truncate(index + 1);
                    break;
                }
            }
            std::task::Poll::Pending
        })
        .await;
        Some(value)
    }

    pub async fn try_collect<T, E>(mut self) -> Result<Vec<T>, E>
    where
        F: Future<Output = Result<T, E>>,
    {
        let count = self.slots.len();
        let mut values = Vec::with_capacity(count);
        while let Some(result) = self.next_until(Result::is_err).await {
            values.push(result?);
        }
        assert_eq!(values.len(), count);
        Ok(values)
    }
}

#[cfg(test)]
mod tests {
    #[tokio::test(start_paused = true)]
    async fn bounded_work_overlaps_and_returns_in_order() {
        let in_flight = &std::cell::Cell::new(0);
        let peak = &std::cell::Cell::new(0);
        let count = 2 * super::VERIFY_CONCURRENCY_MAX;
        let started = tokio::time::Instant::now();
        let read = |index| async move {
            in_flight.set(in_flight.get() + 1);
            peak.set(peak.get().max(in_flight.get()));
            let delay = u64::try_from(count - index).unwrap();
            tokio::time::sleep(std::time::Duration::from_millis(delay)).await;
            in_flight.set(in_flight.get() - 1);
            Ok::<_, ()>(index)
        };
        let outputs = super::Ordered::new((0..count).map(read)).try_collect().await.unwrap();

        assert_eq!(outputs, (0..count).collect::<Vec<_>>());
        assert_eq!(peak.get(), super::VERIFY_CONCURRENCY_MAX);
        assert_eq!(in_flight.get(), 0);
        let sequential_ms = u64::try_from((1..=count).sum::<usize>()).unwrap();
        assert!(started.elapsed() < std::time::Duration::from_millis(sequential_ms / 2));
    }

    #[tokio::test(start_paused = true)]
    async fn try_collect_cancels_in_flight_futures_on_error() {
        let limiter = &super::Limiter::new();
        let started = &std::cell::Cell::new(0);
        let read = |index| async move {
            let _permit = limiter.acquire().await;
            started.set(started.get() + 1);
            if index == 0 {
                tokio::task::yield_now().await;
                return Err("boom");
            }
            std::future::pending::<Result<(), &str>>().await
        };
        let result = super::Ordered::new((0..2 * super::VERIFY_CONCURRENCY_MAX).map(read))
            .try_collect()
            .await;

        assert_eq!(result, Err("boom"));
        assert_eq!(started.get(), super::VERIFY_CONCURRENCY_MAX);
        assert_eq!(limiter.0.available_permits(), super::VERIFY_CONCURRENCY_MAX);
    }

    #[tokio::test]
    async fn a_later_error_stops_new_work_without_overriding_the_first_error() {
        let started = &std::cell::Cell::new(0);
        let read = |index| async move {
            started.set(started.get() + 1);
            if index == 0 {
                tokio::task::yield_now().await;
            }
            Err::<(), _>(index)
        };
        let result =
            super::Ordered::new((0..super::VERIFY_CONCURRENCY_MAX).map(read)).try_collect().await;
        assert_eq!(result, Err(0));
        assert_eq!(started.get(), 2);
    }

    #[tokio::test(start_paused = true)]
    async fn next_preserves_failure_order_and_timeout_releases_permits() {
        let limiter = &super::Limiter::new();
        let read = |index| async move {
            let _permit = limiter.acquire().await;
            match index {
                0 => tokio::task::yield_now().await,
                1 => {},
                _ => std::future::pending().await,
            }
            Err::<(), _>(index)
        };
        let work = async {
            let mut ordered = super::Ordered::new((0..2 * super::VERIFY_CONCURRENCY_MAX).map(read));
            assert_eq!(ordered.next().await, Some(Err(0)));
            assert_eq!(ordered.next().await, Some(Err(1)));
            ordered.next().await
        };
        assert!(tokio::time::timeout(std::time::Duration::from_secs(1), work).await.is_err());
        assert_eq!(limiter.0.available_permits(), super::VERIFY_CONCURRENCY_MAX);
    }

    #[tokio::test]
    async fn empty_input_completes() {
        let empty = std::iter::empty::<std::future::Ready<Result<usize, ()>>>();
        let output = super::Ordered::new(empty).try_collect().await.unwrap();
        assert_eq!(output, Vec::<usize>::new());
    }
}
