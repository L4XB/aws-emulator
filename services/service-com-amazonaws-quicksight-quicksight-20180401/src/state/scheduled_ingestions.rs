// SPDX-License-Identifier: CC0-1.0

//! Materialize daily and weekly SPICE jobs on the ingestion clock. This models
//! the request lifecycle only. No rows are copied from the upstream SQL source.

use super::*;
use chrono::{Datelike, NaiveTime, TimeZone, Utc};
use chrono_tz::Tz;

impl ComAmazonawsQuicksightQuicksight20180401State {
    /// The default clock is real time. Only an in-process caller can inject time.
    pub fn ingestion_now(&self) -> SystemTime {
        self.ingestion_clock.unwrap_or_else(SystemTime::now)
    }

    /// Install a test clock before creating data sets, then advance monotonically.
    /// No public HTTP endpoint accepts a clock or a list of expected occurrences.
    pub fn advance_ingestion_clock(&mut self, to: SystemTime) -> Result<(), &'static str> {
        if self
            .ingestion_clock
            .map_or(!self.data_sets.is_empty(), |at| to < at)
            || to < SystemTime::UNIX_EPOCH
            || to.duration_since(SystemTime::UNIX_EPOCH).unwrap().as_secs() > 253402300799
        {
            return Err("invalid ingestion clock");
        }
        self.materialize_refreshes(to)?;
        self.ingestion_clock = Some(to);
        Ok(())
    }

    /// Evaluate each outstanding interval once. Stage the complete batch so that
    /// exhaustion of the ingestion limit never commits a partial interval.
    pub(crate) fn materialize_refreshes(&mut self, to: SystemTime) -> Result<(), &'static str> {
        let mut jobs = Vec::new();
        let limit = MAX_INGESTIONS.saturating_sub(self.ingestions.len());
        for ((account, dataset, _), schedule) in &self.refresh_schedules {
            let key = (account.clone(), dataset.clone());
            let Some(data) = self.data_sets.get(&key) else {
                continue;
            };
            if data.import_mode != "SPICE" || schedule.evaluated_through >= to {
                continue;
            }
            if schedule.refresh_type == INGESTION_TYPE_INCREMENTAL_REFRESH
                && self
                    .refresh_properties
                    .get(&key)
                    .and_then(|p| p.refresh_configuration.as_ref())
                    .is_none()
            {
                continue;
            }
            let freq = &schedule.schedule_frequency;
            let (Ok(zone), Ok(time)) = (
                freq.timezone.as_deref().unwrap_or("UTC").parse::<Tz>(),
                NaiveTime::parse_from_str(
                    freq.time_of_the_day.as_deref().unwrap_or("00:00"),
                    "%H:%M",
                ),
            ) else {
                continue;
            };
            let weekday = match freq.interval.as_str() {
                "DAILY" => None,
                "WEEKLY" => {
                    let Some(day) = freq
                        .refresh_on_day
                        .as_ref()
                        .and_then(|d| d.day_of_week.as_deref())
                        .and_then(|name| name.parse::<chrono::Weekday>().ok())
                    else {
                        continue;
                    };
                    Some(day)
                }
                _ => continue,
            };
            let local_day = |at| {
                chrono::DateTime::<Utc>::from(at)
                    .with_timezone(&zone)
                    .date_naive()
            };
            let first = local_day(schedule.evaluated_through);
            let last = local_day(to);
            if (last - first).num_days() > 3660 {
                return Err("clock step exceeds ten years");
            }
            for day in first.iter_days().take_while(|day| day <= &last) {
                if weekday.is_some_and(|wanted| day.weekday() != wanted) {
                    continue;
                }
                // Local emulation convention: skip a gap and use the earlier
                // occurrence of an ambiguous time. No claim of AWS parity there.
                let Some(at) = zone.from_local_datetime(&day.and_time(time)).earliest() else {
                    continue;
                };
                let instant: SystemTime = at.into();
                if instant <= schedule.evaluated_through
                    || instant > to
                    || schedule
                        .start_after_date_time
                        .is_some_and(|start| now_timestamp(instant) < start)
                {
                    continue;
                }
                if jobs.len() >= limit {
                    return Err("ingestion history limit reached");
                }
                let id = next_ingestion_id();
                jobs.push((
                    (account.clone(), dataset.clone(), id.clone()),
                    IngestionRecord {
                        arn: format!("{}/ingestion/{id}", data.arn),
                        ingestion_id: id,
                        ingestion_status: INGESTION_STATUS_INITIALIZED.into(),
                        created_time: now_timestamp(instant),
                        request_source: "SCHEDULED".into(),
                        request_type: schedule.refresh_type.clone(),
                        completes_at: instant + INGESTION_DURATION,
                        terminal_status: INGESTION_STATUS_COMPLETED.into(),
                    },
                ));
            }
        }
        self.ingestions.extend(jobs);
        for schedule in self.refresh_schedules.values_mut() {
            schedule.evaluated_through = schedule.evaluated_through.max(to);
        }
        Ok(())
    }
}
