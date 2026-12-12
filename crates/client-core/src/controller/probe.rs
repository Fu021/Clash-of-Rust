//! Process-wide bound and in-flight de-duplication for controller delay probes.
//!
//! Manual node, group, all-node and scheduled checks may overlap. Every probe of
//! one controller shares the same permits, so overlapping batches cannot multiply
//! the request fan-out, and an identical probe that is still running is joined
//! instead of being sent again. Finished results are never cached.

use super::MeasurementFailure;
use futures_util::future::{BoxFuture, FutureExt, Shared, WeakShared};
use std::{
    collections::HashMap,
    sync::{Arc, Mutex},
};

/// Concurrent controller delay requests across all overlapping checks.
pub(super) const PROBE_CONCURRENCY: usize = 6;

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub(super) struct ProbeKey {
    pub(super) name: String,
    pub(super) url: String,
    pub(super) expected: String,
    pub(super) provider: Option<String>,
    /// Kernel samples combined into this probe's value.
    pub(super) samples: u8,
}

type ProbeOutput = Result<u32, MeasurementFailure>;
type ProbeFuture = BoxFuture<'static, ProbeOutput>;

#[derive(Clone)]
pub(super) struct ProbeGate {
    permits: Arc<tokio::sync::Semaphore>,
    inflight: Arc<Mutex<HashMap<ProbeKey, WeakShared<ProbeFuture>>>>,
}

impl Default for ProbeGate {
    fn default() -> Self {
        Self {
            permits: Arc::new(tokio::sync::Semaphore::new(PROBE_CONCURRENCY)),
            inflight: Default::default(),
        }
    }
}

impl ProbeGate {
    /// Joins a running identical probe or starts `probe` once a permit is free.
    /// Dropping every waiter cancels the request and releases its permit.
    pub(super) fn join(
        &self,
        key: ProbeKey,
        probe: impl FnOnce() -> BoxFuture<'static, anyhow::Result<u32>>,
    ) -> Shared<ProbeFuture> {
        let mut inflight = self
            .inflight
            .lock()
            .unwrap_or_else(|error| error.into_inner());
        inflight.retain(|_, waiter| waiter.upgrade().is_some());
        if let Some(running) = inflight.get(&key).and_then(WeakShared::upgrade) {
            return running;
        }
        let permits = self.permits.clone();
        let request = probe();
        let shared = async move {
            let _permit = permits
                .acquire_owned()
                .await
                .map_err(|_| MeasurementFailure::new(super::MeasurementCode::QueryFailed, None))?;
            request
                .await
                .map_err(|error| MeasurementFailure::classify(&error))
        }
        .boxed()
        .shared();
        if let Some(waiter) = shared.downgrade() {
            inflight.insert(key, waiter);
        }
        shared
    }

    #[cfg(test)]
    pub(super) fn running(&self) -> usize {
        self.inflight
            .lock()
            .unwrap()
            .values()
            .filter(|waiter| waiter.upgrade().is_some())
            .count()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};

    fn key(name: &str) -> ProbeKey {
        ProbeKey {
            name: name.into(),
            url: "https://example.test/204".into(),
            expected: String::new(),
            provider: None,
            samples: 1,
        }
    }

    #[tokio::test]
    async fn identical_running_probes_share_one_request_and_finished_ones_rerun() {
        let gate = ProbeGate::default();
        let started = Arc::new(AtomicUsize::new(0));
        let (release, wait) = tokio::sync::oneshot::channel::<()>();
        let wait = wait.shared();
        let start = |delay: u32| {
            let started = started.clone();
            let wait = wait.clone();
            move || {
                async move {
                    started.fetch_add(1, Ordering::SeqCst);
                    let _ = wait.await;
                    Ok(delay)
                }
                .boxed()
            }
        };
        let first = gate.join(key("a"), start(42));
        let second = gate.join(key("a"), start(99));
        let other = gate.join(key("b"), start(7));
        assert_eq!(gate.running(), 2);
        release.send(()).unwrap();
        let (first, second, other) = tokio::join!(first, second, other);
        assert_eq!(
            (first.unwrap(), second.unwrap(), other.unwrap()),
            (42, 42, 7)
        );
        assert_eq!(started.load(Ordering::SeqCst), 2);
        assert_eq!(gate.running(), 0);
        // A completed probe is not a cache: the next request measures again.
        assert_eq!(gate.join(key("a"), start(5)).await.unwrap(), 5);
        assert_eq!(started.load(Ordering::SeqCst), 3);
    }

    #[tokio::test]
    async fn dropped_waiters_cancel_and_overlapping_batches_share_permits() {
        let gate = ProbeGate::default();
        let active = Arc::new(AtomicUsize::new(0));
        let peak = Arc::new(AtomicUsize::new(0));
        let pending = gate.join(key("cancelled"), || {
            futures_util::future::pending::<anyhow::Result<u32>>().boxed()
        });
        tokio::time::timeout(std::time::Duration::from_millis(20), pending.clone())
            .await
            .unwrap_err();
        drop(pending);
        assert_eq!(gate.running(), 0);
        let probes = (0..PROBE_CONCURRENCY * 3).map(|index| {
            let active = active.clone();
            let peak = peak.clone();
            gate.join(key(&index.to_string()), move || {
                async move {
                    let now = active.fetch_add(1, Ordering::SeqCst) + 1;
                    peak.fetch_max(now, Ordering::SeqCst);
                    tokio::time::sleep(std::time::Duration::from_millis(5)).await;
                    active.fetch_sub(1, Ordering::SeqCst);
                    Ok(1)
                }
                .boxed()
            })
        });
        let results = futures_util::future::join_all(probes).await;
        assert!(results.iter().all(|result| *result.as_ref().unwrap() == 1));
        assert_eq!(peak.load(Ordering::SeqCst), PROBE_CONCURRENCY);
    }

    #[tokio::test]
    async fn controller_errors_keep_their_measurement_class() {
        let gate = ProbeGate::default();
        let failure = gate
            .join(key("missing"), || {
                async {
                    Err(MeasurementFailure::new(
                        super::super::MeasurementCode::MissingNode,
                        Some(404),
                    )
                    .into())
                }
                .boxed()
            })
            .await
            .unwrap_err();
        assert!(matches!(
            failure.code,
            super::super::MeasurementCode::MissingNode
        ));
    }
}
