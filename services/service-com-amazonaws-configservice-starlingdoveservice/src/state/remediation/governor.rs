// SPDX-License-Identifier: CC0-1.0

//! Per-rule admission for automatic remediation. Callers hold the Config store lock.
//! Each batch snapshots its initial population. Rounding down with a one-slot
//! minimum and putting retries in a later batch are local scheduling choices.

use std::collections::{BTreeMap, BTreeSet};
use std::time::{Duration, SystemTime};

use super::{RemediationConfigurationEntry, RemediationExecutionKey as Key};

#[derive(Debug, Clone, Copy)]
pub(super) struct Limits {
    concurrency: usize,
    errors: usize,
    attempts: usize,
    window: Duration,
}

impl From<&RemediationConfigurationEntry> for Limits {
    fn from(entry: &RemediationConfigurationEntry) -> Self {
        let parameters = entry
            .execution_controls
            .as_ref()
            .and_then(|v| v.ssm_controls.as_ref());
        Self {
            concurrency: parameters
                .and_then(|v| v.concurrent_execution_rate_percentage)
                .unwrap_or(10)
                .clamp(1, 100) as usize,
            errors: parameters
                .and_then(|v| v.error_percentage)
                .unwrap_or(50)
                .clamp(1, 100) as usize,
            attempts: entry.maximum_automatic_attempts.unwrap_or(5).clamp(1, 25) as usize,
            window: Duration::from_secs(
                entry.retry_attempt_seconds.unwrap_or(60).clamp(1, 2678000) as u64,
            ),
        }
    }
}

#[derive(Debug, Default)]
pub(crate) struct Schedule {
    population: usize,
    errors: usize,
    waiting: BTreeSet<Key>,
    active: BTreeMap<Key, SystemTime>,
    next: BTreeSet<Key>,
    failures: BTreeMap<Key, Vec<SystemTime>>,
    stopped: BTreeSet<Key>,
}

#[derive(Debug, Default)]
pub(super) struct Dispatch {
    pub starts: Vec<Key>,
    pub exceptions: Vec<Key>,
}

impl Schedule {
    /// A completed call can contribute at most one error. A new invocation
    /// timestamp from a different caller cannot complete the old automatic run.
    pub(super) fn poll(
        &mut self,
        limits: Limits,
        eligible: &BTreeSet<Key>,
        fresh: &BTreeSet<Key>,
        now: SystemTime,
        outcome: impl Fn(&Key, SystemTime) -> Option<(bool, SystemTime)>,
    ) -> Dispatch {
        let mut dispatch = Dispatch::default();
        self.waiting.retain(|key| eligible.contains(key));
        self.next.retain(|key| eligible.contains(key));
        self.stopped.retain(|key| eligible.contains(key));
        self.failures.retain(|key, _| eligible.contains(key));
        for key in fresh.intersection(eligible) {
            if !self.active.contains_key(key)
                && !self.stopped.contains(key)
                && !self.waiting.contains(key)
            {
                self.next.insert(key.clone());
            }
        }
        let mut finished = Vec::new();
        for (key, started) in &self.active {
            if let Some((failed, end)) = outcome(key, *started) {
                finished.push((key.clone(), failed, end));
            }
        }
        for (key, failed, end) in finished {
            self.active.remove(&key);
            if !failed || !eligible.contains(&key) {
                self.failures.remove(&key);
                continue;
            }
            self.errors += 1;
            let times = self.failures.entry(key.clone()).or_default();
            times.retain(|t| end.duration_since(*t).unwrap_or_default() <= limits.window);
            times.push(end);
            if times.len() >= limits.attempts {
                self.failures.remove(&key);
                dispatch.exceptions.push(key);
            } else {
                self.next.insert(key);
            }
        }
        // Equality is still allowed, e.g. four errors among ten at 40%.
        if self.errors * 100 > limits.errors * self.population {
            self.stopped.append(&mut self.waiting);
        }
        if self.active.is_empty() && self.waiting.is_empty() {
            self.waiting = std::mem::take(&mut self.next);
            self.population = self.waiting.len();
            self.errors = 0;
        }
        let cap = (limits.concurrency * self.population / 100).max(1);
        while self.active.len() < cap {
            let Some(key) = self.waiting.pop_first() else {
                break;
            };
            self.active.insert(key.clone(), now);
            dispatch.starts.push(key);
        }
        dispatch
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::UNIX_EPOCH;

    fn keys(n: usize) -> BTreeSet<Key> {
        (0..n)
            .map(|id| ("rule".into(), "resource".into(), format!("{id:03}")))
            .collect()
    }

    fn limits() -> Limits {
        Limits {
            concurrency: 10,
            errors: 5,
            attempts: 3,
            window: Duration::from_secs(300),
        }
    }

    #[test]
    fn in_flight_is_charged_once_and_the_initial_denominator_is_frozen() {
        let mut batch = Schedule::default();
        let mut all = keys(20);
        let mut poll = |all: &BTreeSet<Key>, end: Option<(bool, SystemTime)>| {
            batch.poll(limits(), all, all, UNIX_EPOCH, |_, _| end)
        };
        let started = poll(&all, None);
        assert_eq!(started.starts.len(), 2);
        assert!(poll(&all, None).starts.is_empty());
        for key in started.starts {
            all.remove(&key);
        }
        assert_eq!(poll(&all, Some((false, UNIX_EPOCH))).starts.len(), 2);
        assert!(poll(&all, None).starts.is_empty());
    }

    #[test]
    fn the_first_excess_failure_stops_new_targets_and_does_not_cancel_in_flight_work() {
        let all = keys(20);
        let mut batch = Schedule::default();
        let poll = |batch: &mut Schedule, ending: &str| {
            batch.poll(limits(), &all, &all, UNIX_EPOCH, |k, _| {
                (k.2 == ending).then_some((true, UNIX_EPOCH))
            })
        };
        assert_eq!(poll(&mut batch, "").starts.len(), 2);
        assert_eq!(poll(&mut batch, "000").starts[0].2, "002");
        assert!(poll(&mut batch, "001").starts.is_empty());
        assert_eq!(batch.active.len(), 1);
        assert_eq!(batch.stopped.len(), 17);
        let retry = poll(&mut batch, "002");
        assert_eq!(retry.starts.len(), 1);
        assert_eq!(retry.starts[0].2, "000");
        assert_eq!(batch.stopped.len(), 17);
    }

    #[test]
    fn failures_are_counted_once_per_execution_in_a_rolling_window() {
        let all = keys(1);
        let empty = BTreeSet::new();
        for (elapsed, limited) in [(299, true), (300, true), (301, false)] {
            let mut batch = Schedule::default();
            let start = UNIX_EPOCH;
            assert_eq!(
                batch
                    .poll(limits(), &all, &all, start, |_, _| None)
                    .starts
                    .len(),
                1
            );
            for offset in [1, 101, elapsed + 1] {
                let t = start + Duration::from_secs(offset);
                assert!(batch
                    .poll(limits(), &all, &empty, t, |_, _| None)
                    .starts
                    .is_empty());
                let step = batch.poll(limits(), &all, &empty, t, |_, _| Some((true, t)));
                if offset == elapsed + 1 && limited {
                    assert_eq!(step.exceptions.len(), 1);
                    assert!(step.starts.is_empty());
                    assert!(batch
                        .poll(limits(), &all, &empty, t, |_, _| Some((true, t)))
                        .exceptions
                        .is_empty());
                } else {
                    assert_eq!(step.starts.len(), 1);
                    assert!(step.exceptions.is_empty());
                }
            }
        }
    }

    #[test]
    fn withdrawn_targets_and_successes_do_not_retry() {
        let all = keys(2);
        let empty = BTreeSet::new();
        for failed in [false, true] {
            let mut batch = Schedule::default();
            let start = UNIX_EPOCH;
            assert_eq!(
                batch
                    .poll(limits(), &all, &all, start, |_, _| None)
                    .starts
                    .len(),
                1
            );
            let remaining = if failed { &empty } else { &keys(1) };
            assert!(batch
                .poll(limits(), remaining, &empty, start, |_, _| Some((
                    failed, start
                )))
                .starts
                .is_empty());
            assert!(batch.active.is_empty());
        }
    }

    #[test]
    fn non_default_concurrency_and_retry_budget_are_effective() {
        let all = keys(20);
        for (rate, expected) in [(1, 1), (10, 2), (20, 4), (100, 20)] {
            let controls = Limits {
                concurrency: rate,
                attempts: 1,
                ..limits()
            };
            let mut batch = Schedule::default();
            let first = batch.poll(controls, &all, &all, UNIX_EPOCH, |_, _| None);
            assert_eq!(first.starts.len(), expected);
            let second = batch.poll(controls, &all, &BTreeSet::new(), UNIX_EPOCH, |_, _| {
                Some((true, UNIX_EPOCH))
            });
            assert_eq!(second.exceptions, first.starts);
        }
    }

    #[test]
    fn no_new_targets_are_admitted_beyond_the_configured_error_count() {
        for (percentage, allowed) in [(5, 1), (15, 3), (40, 8)] {
            let mut batch = Schedule::default();
            let controls = Limits {
                concurrency: 1,
                errors: percentage,
                attempts: 1,
                ..limits()
            };
            let all = keys(20);
            let mut starts = batch
                .poll(controls, &all, &all, UNIX_EPOCH, |_, _| None)
                .starts;
            for _ in 0..20 {
                let step = batch.poll(controls, &all, &BTreeSet::new(), UNIX_EPOCH, |_, _| {
                    Some((true, UNIX_EPOCH))
                });
                starts.extend(step.starts);
            }
            assert_eq!(starts.len(), allowed + 1);
        }
    }
}
