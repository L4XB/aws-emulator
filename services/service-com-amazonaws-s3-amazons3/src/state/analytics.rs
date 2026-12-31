// SPDX-License-Identifier: CC0-1.0

//! Engine-local daily boundaries for Storage Class Analysis, independent of lifecycle
//! and tiering. Only the embedding engine may move this clock.

use super::{ComAmazonawsS3Amazons3State as Store, Duration, SystemTime};
const DAY: Duration = Duration::from_secs(86_400);

impl Store {
    /// Advance by at most one day to avoid silently filling in unsampled historical days.
    /// Each newly installed filter starts its own full observation period.
    pub fn advance_analytics_clock(&mut self, step: Duration) -> Option<SystemTime> {
        if step > DAY {
            return None;
        }
        let now = self
            .analytics_clock
            .unwrap_or_else(SystemTime::now)
            .checked_add(step)?;
        self.analytics_clock = Some(now);
        let mut due = Vec::new();
        for (name, bucket) in &mut self.buckets {
            for (id, elapsed) in &mut bucket.analytics_elapsed {
                *elapsed += step;
                if *elapsed >= DAY {
                    *elapsed -= DAY;
                    due.push((name.clone(), id.clone()));
                }
            }
        }
        for (name, id) in due {
            self.sample_analytics(&name, &id, now);
        }
        Some(now)
    }

    fn sample_analytics(&mut self, _name: &str, _id: &str, _now: SystemTime) {
        // Baseline only advances the schedule. No report producer is installed.
    }
}
