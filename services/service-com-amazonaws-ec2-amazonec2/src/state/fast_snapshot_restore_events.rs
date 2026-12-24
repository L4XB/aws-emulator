// SPDX-License-Identifier: CC0-1.0

//! Emit native EBS fast snapshot restore lifecycle events on the regional default bus.
//! Wire format from https://docs.aws.amazon.com/ebs/latest/userguide/ebs-cloud-watch-events.html
//! A timer belongs to one generation of a snapshot/zone pair. An intervening disable,
//! deletion or replacement can cancel a scheduled transition without another read.

use super::{
    fast_snapshot_restore_key, ComAmazonawsEc2Amazonec2State, FastSnapshotRestoreRecord,
    DEFAULT_EVENT_BUS, EC2_EVENT_SOURCE, FAST_SNAPSHOT_RESTORE_REASON_LIFECYCLE,
    FAST_SNAPSHOT_RESTORE_REASON_USER_INITIATED, FAST_SNAPSHOT_RESTORE_STATE_DISABLING,
    FAST_SNAPSHOT_RESTORE_STATE_ENABLING,
};
use smithy_server_runtime::EmbeddedEmulator;
use std::time::{Instant, SystemTime, UNIX_EPOCH};

const KIND: &str = "EBS Fast Snapshot Restore State-change Notification";
static SLOTS: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(128);

type State = engine::ServiceState<ComAmazonawsEc2Amazonec2State>;

impl FastSnapshotRestoreRecord {
    /// Queue the immediate state and the transitions owed by this particular operation.
    /// Always called after releasing the EC2 store lock.
    pub(crate) fn publish_restore_changes(
        self,
        region: &str,
        state: State,
        callback: EmbeddedEmulator,
    ) {
        let Ok(slot) = SLOTS.try_acquire() else {
            tracing::warn!("fast snapshot restore event publication limit reached");
            return;
        };
        let region = region.to_owned();
        tokio::spawn(async move {
            let _slot = slot;
            let (action, at, later) = match &self.disabling {
                Some(cancel) => (
                    FAST_SNAPSHOT_RESTORE_STATE_DISABLING,
                    cancel.disabling_time,
                    vec![&cancel.disabled],
                ),
                None => (
                    FAST_SNAPSHOT_RESTORE_STATE_ENABLING,
                    self.enabling_time,
                    vec![&self.optimizing, &self.enabled],
                ),
            };
            self.emit(
                &callback,
                &region,
                action,
                at,
                FAST_SNAPSHOT_RESTORE_REASON_USER_INITIATED,
            )
            .await;
            let key = fast_snapshot_restore_key(&self.snapshot_id, &self.availability_zone);
            for transition in later {
                tokio::time::sleep_until(transition.due_at.into()).await;
                if !self.still_due(&state, &key, transition.due_at) {
                    break;
                }
                self.emit(
                    &callback,
                    &region,
                    transition.to,
                    transition.at,
                    FAST_SNAPSHOT_RESTORE_REASON_LIFECYCLE,
                )
                .await;
            }
        });
    }

    fn still_due(&self, state: &State, key: &str, due: Instant) -> bool {
        let store = state.lock();
        let Some(current) = store.fast_snapshot_restores.get(key) else {
            return false;
        };
        if current.enabled.due_at != self.enabled.due_at {
            return false;
        }
        match (&self.disabling, &current.disabling) {
            (Some(expected), Some(actual)) => expected.began_at == actual.began_at,
            (Some(_), None) => false,
            (None, Some(stop)) => stop.began_at >= due,
            (None, None) => true,
        }
    }

    async fn emit(
        &self,
        callback: &EmbeddedEmulator,
        region: &str,
        status: &str,
        time: SystemTime,
        message: &str,
    ) {
        let arn = format!("arn:aws:ec2:{region}::snapshot/{}", self.snapshot_id);
        let millis = time
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_millis() as i64;
        let detail = serde_json::json!({
            "snapshot-id": self.snapshot_id,
            "state": status,
            "zone": self.availability_zone,
            "message": message,
        });
        let entry = aws_sdk_eventbridge::types::PutEventsRequestEntry::builder()
            .event_bus_name(DEFAULT_EVENT_BUS)
            .source(EC2_EVENT_SOURCE)
            .detail_type(KIND)
            .time(aws_sdk_eventbridge::primitives::DateTime::from_millis(
                millis,
            ))
            .resources(arn)
            .detail(detail.to_string())
            .build();
        let client = service_common::eventbridge_client::eventbridge_client(callback, region);
        if !matches!(client.put_events().entries(entry).send().await, Ok(answer) if answer.failed_entry_count() == 0)
        {
            tracing::warn!(
                region,
                status,
                "fast snapshot restore event delivery failed"
            );
        }
    }
}
