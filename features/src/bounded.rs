pub const VERIFY_CONCURRENCY_MAX: usize = 8;

pub struct Limiter {
    permits: tokio::sync::Semaphore,
    limit: usize,
}

impl Limiter {
    #[must_use]
    pub const fn new(limit: usize) -> Self {
        assert!(limit > 0);
        Self { permits: tokio::sync::Semaphore::const_new(limit), limit }
    }

    #[must_use]
    pub const fn limit(&self) -> usize {
        self.limit
    }

    pub async fn acquire(&self) -> tokio::sync::SemaphorePermit<'_> {
        self.permits
            .acquire()
            .await
            .unwrap_or_else(|_| unreachable!("a verify limiter is never closed"))
    }
}

pub async fn try_run_bounded<F, T, E>(
    limit: usize,
    futures: impl IntoIterator<Item = F>,
) -> Result<Vec<T>, E>
where
    F: std::future::Future<Output = Result<T, E>>,
{
    assert!(limit > 0);
    let mut pending = futures.into_iter().enumerate();
    let mut active: Vec<(usize, std::pin::Pin<Box<F>>)> = Vec::new();
    let mut results: Vec<Option<T>> = Vec::new();

    std::future::poll_fn(|context| {
        loop {
            while active.len() < limit {
                let Some((index, future)) = pending.next() else {
                    break;
                };
                if results.len() <= index {
                    results.resize_with(index + 1, || None);
                }
                active.push((index, Box::pin(future)));
            }

            if active.is_empty() {
                let ordered = results
                    .drain(..)
                    .map(|item| {
                        item.unwrap_or_else(|| {
                            unreachable!("every completed future wrote its slot")
                        })
                    })
                    .collect();
                return std::task::Poll::Ready(Ok(ordered));
            }

            let mut progressed = false;
            let mut slot = 0;
            while slot < active.len() {
                match active[slot].1.as_mut().poll(context) {
                    std::task::Poll::Pending => {
                        slot += 1;
                    },
                    std::task::Poll::Ready(Ok(value)) => {
                        let (index, _) = active.swap_remove(slot);
                        results[index] = Some(value);
                        progressed = true;
                    },
                    std::task::Poll::Ready(Err(error)) => {
                        active.clear();
                        return std::task::Poll::Ready(Err(error));
                    },
                }
            }

            if !progressed {
                return std::task::Poll::Pending;
            }
        }
    })
    .await
}

#[cfg(test)]
mod tests {
    #[tokio::test]
    async fn try_run_bounded_enforces_cap_preserves_order_and_speeds_up() {
        let in_flight = std::sync::atomic::AtomicUsize::new(0);
        let peak = std::sync::atomic::AtomicUsize::new(0);
        let delays_ms: [u64; 8] = [80, 70, 60, 50, 40, 30, 20, 10];
        let limit = 4;

        let started = tokio::time::Instant::now();
        let outputs: Vec<usize> = super::try_run_bounded(
            limit,
            delays_ms.iter().enumerate().map(|(index, &delay_ms)| {
                let in_flight = &in_flight;
                let peak = &peak;
                async move {
                    let current = in_flight.fetch_add(1, std::sync::atomic::Ordering::SeqCst) + 1;
                    peak.fetch_max(current, std::sync::atomic::Ordering::SeqCst);
                    tokio::time::sleep(std::time::Duration::from_millis(delay_ms)).await;
                    in_flight.fetch_sub(1, std::sync::atomic::Ordering::SeqCst);
                    Ok::<usize, ()>(index * 10)
                }
            }),
        )
        .await
        .unwrap();
        let elapsed = started.elapsed();

        assert_eq!(outputs, vec![0, 10, 20, 30, 40, 50, 60, 70]);
        assert_eq!(peak.load(std::sync::atomic::Ordering::SeqCst), limit);
        assert_eq!(in_flight.load(std::sync::atomic::Ordering::SeqCst), 0);
        let sequential_ms: u64 = delays_ms.iter().sum();
        assert!(
            elapsed < std::time::Duration::from_millis(sequential_ms / 2),
            "expected speedup over sequential {sequential_ms}ms, got {elapsed:?}"
        );
    }

    #[tokio::test]
    async fn try_run_bounded_cancels_in_flight_futures_on_error() {
        struct DropCounter<'a>(&'a std::sync::atomic::AtomicUsize);
        impl Drop for DropCounter<'_> {
            fn drop(&mut self) {
                self.0.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            }
        }

        let dropped = std::sync::atomic::AtomicUsize::new(0);
        let started = std::sync::atomic::AtomicUsize::new(0);
        let result: Result<Vec<usize>, &'static str> = super::try_run_bounded(
            3,
            (0..6).map(|index| {
                let dropped = &dropped;
                let started = &started;
                async move {
                    let _guard = DropCounter(dropped);
                    started.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                    if index == 1 {
                        tokio::time::sleep(std::time::Duration::from_millis(10)).await;
                        return Err("boom");
                    }
                    tokio::time::sleep(std::time::Duration::from_secs(10)).await;
                    Ok(index)
                }
            }),
        )
        .await;

        assert_eq!(result, Err("boom"));
        assert_eq!(started.load(std::sync::atomic::Ordering::SeqCst), 3);
        assert_eq!(dropped.load(std::sync::atomic::Ordering::SeqCst), 3);
    }

    #[tokio::test]
    async fn try_run_bounded_handles_empty_input() {
        let empty: Vec<std::future::Ready<Result<usize, ()>>> = Vec::new();
        let outputs = super::try_run_bounded(4, empty).await.unwrap();
        assert_eq!(outputs, Vec::<usize>::new());
    }
}
