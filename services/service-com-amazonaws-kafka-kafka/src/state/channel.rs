// SPDX-License-Identifier: CC0-1.0

//! What one channel record computes about itself: how it is minted from a
//! `CreateChannel`, the clock-owed transitions its status walks, the destination
//! change an `UpdateChannel` applies, and the projections its readers report.
//!
//! Split out of the parent state module, which keeps to the RECORDS and the
//! service's fixed values.

use super::*;

impl Channel {
    /// Mint a channel of `cluster`: derive its identity from `suffix` (the
    /// registry's monotonic counter) and the cluster that holds it, and keep the
    /// submitted configuration whole.
    ///
    /// `now` is the creation instant and `input` the submitted configuration as
    /// `CreateChannel` deserialized it. The destination type is DERIVED from
    /// which destination configuration the request carried; the handler has
    /// already refused a request that carried both or neither, so a record can
    /// never describe a destination it does not hold.
    pub fn streaming(
        cluster: &Cluster,
        suffix: u64,
        now: SystemTime,
        input: CreateChannelInput,
    ) -> Self {
        let name = input.channel_name.as_str();
        // The registry's counter, as a 1-based ordinal; the SAME value seeds both
        // digests below, so a channel's id and its create operation's id follow
        // from one number.
        let ordinal = suffix + 1;
        let channel_id = uuid_v4_shaped_from_digest(&stable_digest(&format!(
            "{}:{}:channel:{name}:{ordinal}",
            ::engine::emulator_account_id(),
            cluster.arn
        )));
        let operation_id = uuid_v4_shaped_from_digest(&stable_digest(&format!(
            "{}:{}:channel-operation:{name}:{ordinal}",
            ::engine::emulator_account_id(),
            cluster.arn
        )));
        // The cluster's own resource id, so a channel ARN names the cluster it
        // belongs to the way an MSK sub-resource ARN does.
        let cluster_id = cluster.arn.split('/').next_back().unwrap_or_default();
        let destination_type = if input.iceberg_destination_configuration.is_some() {
            DESTINATION_TYPE_ICEBERG
        } else {
            DESTINATION_TYPE_S3
        };

        Self {
            arn: ::engine::emulator_arn(
                "kafka",
                &cluster.region,
                &format!("channel/{}/{cluster_id}/{name}/{channel_id}", cluster.name),
            ),
            name: input.channel_name,
            cluster_arn: cluster.arn.clone(),
            region: cluster.region.clone(),
            creation_time: now,
            active_due: now + CHANNEL_ACTIVATION_DELAY,
            status: CHANNEL_STATUS_CREATING.to_string(),
            removal_due: None,
            destination_type: destination_type.to_string(),
            encryption_configuration: input.encryption_configuration,
            iceberg_destination_configuration: input.iceberg_destination_configuration,
            s3_destination_configuration: input.s3_destination_configuration,
            topic_configuration_list: input.topic_configuration_list,
            logging_info: input.logging_info,
            tags: input.tags.unwrap_or_default().into_iter().collect(),
            cluster_operation_arn: ::engine::emulator_arn(
                "kafka",
                &cluster.region,
                &format!(
                    "cluster-operation/{}/{cluster_id}/{operation_id}",
                    cluster.name
                ),
            ),
            deletion_operation_arn: None,
            update_operation_arn: None,
            updates_accepted: 0,
        }
    }

    /// Apply the transition to `ACTIVE` once `now` has reached
    /// [`Self::active_due`]: out of the `CREATING` of a channel whose delivery
    /// pipeline is still being stood up, and out of the `UPDATING` of a channel a
    /// destination change is being rolled out to — the two statuses a channel of
    /// this emulator leaves on a clock, each owed at the instant the call that
    /// accepted the work recorded. Idempotent, and a no-op for every other status:
    /// only a transition the clock already owed is materialised here, and a channel
    /// that is `DELETING` never goes back to `ACTIVE`.
    pub fn settle(&mut self, now: SystemTime) {
        let settling =
            self.status == CHANNEL_STATUS_CREATING || self.status == CHANNEL_STATUS_UPDATING;
        if settling && now >= self.active_due {
            self.status = CHANNEL_STATUS_ACTIVE.to_string();
        }
    }

    /// Accept a destination change at `now`: write `data_freshness_in_seconds`
    /// onto the destination this channel was created with, move the channel to
    /// `UPDATING` and mint the cluster operation carrying the change out — whose
    /// ARN is handed back, since that is what the caller polls.
    ///
    /// The change is ASYNCHRONOUS, as the model states it: `UpdateChannel` answers
    /// no status and hands back a `ClusterOperationArn`, and `ChannelStatus`
    /// carries `UPDATING` for exactly this window. So the channel dwells in
    /// `UPDATING` until the clock owes it `ACTIVE` again
    /// ([`CHANNEL_UPDATE_DELAY`], [`Self::settle`]), the operation this call files
    /// ends at that same instant, and an `UpdateChannel` submitted while the window
    /// holds is refused on the status the channel is in ([`channel_not_updatable`])
    /// rather than silently overwriting the change already rolling out.
    ///
    /// The submitted value is written by THIS call, so no reader is shown a value no
    /// accepted call asked for: what the window stands for is the roll-out of the
    /// change, not the service's acceptance of it.
    ///
    /// Only the member the request named is written: every other stored attribute
    /// of the channel — its name, its tags, its topic list, the rest of its
    /// destination configuration — is left exactly as it was, so an update of one
    /// member cannot rewrite another.
    pub fn begin_update(&mut self, now: SystemTime, data_freshness_in_seconds: i32) -> &str {
        // Each accepted update is its own operation, so the ordinal that seeds the
        // id advances with it: the seed is the channel's identity plus that ordinal,
        // which makes the ARN distinct from the create's, from the delete's and from
        // every earlier update's.
        self.updates_accepted += 1;
        self.update_operation_arn = Some(
            self.operation_arn_from(&format!(
                "channel-update-operation:{}",
                self.updates_accepted
            )),
        );
        // The update payload carries the member for ONE destination kind and the
        // record holds exactly one destination, so writing it wherever the record
        // carries it applies the change to the destination the channel actually
        // has; the handler has already refused an update naming the other kind.
        if let Some(destination) = self.s3_destination_configuration.as_mut() {
            destination.data_freshness_in_seconds = Some(data_freshness_in_seconds);
        }
        if let Some(destination) = self.iceberg_destination_configuration.as_mut() {
            destination.data_freshness_in_seconds = Some(data_freshness_in_seconds);
        }
        // The change is being rolled out, so the channel is not in service for
        // another one until the clock says so: the same field the create's
        // transition is owed at — one record, one settling path — which is also the
        // instant the operation filed for this change ends.
        self.status = CHANNEL_STATUS_UPDATING.to_string();
        self.active_due = now + CHANNEL_UPDATE_DELAY;
        self.update_operation_arn.as_deref().unwrap_or_default()
    }

    /// Whether this channel is still part of the registry a caller at `now` sees:
    /// a channel whose removal the clock already owes is gone, whether or not the
    /// record has been dropped yet.
    pub fn is_live(&self, now: SystemTime) -> bool {
        self.removal_due.is_none_or(|due| now < due)
    }

    /// The ARN of a cluster operation of THIS channel, derived from `seed`.
    ///
    /// A channel's lifecycle operations all live under the same cluster as the create
    /// that minted it, so the ARN keeps that prefix and replaces only the operation
    /// id; `seed` is what makes the id distinct, since the digest is this channel's
    /// own identity plus it. The one derivation, so no two lifecycle calls of one
    /// channel can mint operation ARNs in two different ways.
    fn operation_arn_from(&self, seed: &str) -> String {
        let operation_id = uuid_v4_shaped_from_digest(&stable_digest(&format!(
            "{}:{}:{seed}",
            ::engine::emulator_account_id(),
            self.arn
        )));
        let prefix = self
            .cluster_operation_arn
            .rsplit_once('/')
            .map_or(self.cluster_operation_arn.as_str(), |(head, _)| head);
        format!("{prefix}/{operation_id}")
    }

    /// Accept this channel's deletion at `now`: move it to `DELETING`, record the
    /// instant the clock owes its removal, and mint the cluster operation carrying
    /// the delete out.
    ///
    /// Idempotent — a channel already `DELETING` keeps the removal instant and the
    /// operation ARN it was given, so repeating the call cannot postpone the
    /// removal or re-identify the operation.
    pub fn begin_deletion(&mut self, now: SystemTime) {
        if self.removal_due.is_some() {
            return;
        }
        // Seeded so the delete's id is distinct from the create's and from every
        // update's, and stable across repeats of this call.
        self.deletion_operation_arn = Some(self.operation_arn_from("channel-delete-operation"));
        self.status = CHANNEL_STATUS_DELETING.to_string();
        self.removal_due = Some(now + CHANNEL_DELETION_DELAY);
    }

    /// The cluster operation a reader reports as this channel's in-flight one
    /// (`DescribeChannelResponse$ClusterOperationArn`, "the ARN of the in-flight
    /// cluster operation"): the delete once one has been accepted, otherwise the
    /// most recent accepted update, otherwise the create that minted the channel.
    pub fn in_flight_cluster_operation_arn(&self) -> &str {
        self.deletion_operation_arn
            .as_deref()
            .or(self.update_operation_arn.as_deref())
            .unwrap_or(&self.cluster_operation_arn)
    }

    /// The channel as `DescribeChannel` reports it. Kept next to the record for
    /// the same reason [`Cluster::to_cluster_info`] is: every reader of a channel
    /// renders the one stored record the same way.
    pub fn to_describe_output(&self) -> DescribeChannelOutput {
        DescribeChannelOutput {
            channel_arn: self.arn.clone(),
            channel_name: self.name.clone(),
            encryption_configuration: self.encryption_configuration.clone(),
            iceberg_destination_configuration: self.iceberg_destination_configuration.clone(),
            s3_destination_configuration: self.s3_destination_configuration.clone(),
            status: self.status.clone(),
            destination_type: self.destination_type.clone(),
            creation_time: ::aws_smithy_types::DateTime::from(self.creation_time),
            topic_configuration_list: self.topic_configuration_list.clone(),
            logging_info: self.logging_info.clone(),
            // `ChannelStateInfo` reports why a channel is in a state that needs
            // explaining; nothing has gone wrong with a channel this emulator
            // creates, so there is none to report.
            state_info: None,
            cluster_operation_arn: Some(self.in_flight_cluster_operation_arn().to_string()),
            tags: Some(self.tags.clone().into_iter().collect()),
        }
    }

    /// The channel as `ListChannels` summarises it, from the SAME stored record
    /// `DescribeChannel` reports: a listing and a read of one channel can only
    /// agree if they render the same fields of one record.
    ///
    /// `ClusterOperationArn` is "the ARN of the in-flight cluster operation.
    /// Returned only while the channel is in CREATING, UPDATING, or DELETING"
    /// (`ChannelInfo$ClusterOperationArn`), so a channel whose provisioning has
    /// settled reports none: there is no operation in flight on it.
    pub fn to_channel_info(&self) -> ChannelInfo {
        ChannelInfo {
            channel_arn: self.arn.clone(),
            channel_name: self.name.clone(),
            status: self.status.clone(),
            creation_time: ::aws_smithy_types::DateTime::from(self.creation_time),
            destination_type: self.destination_type.clone(),
            cluster_operation_arn: (self.status != CHANNEL_STATUS_ACTIVE)
                .then(|| self.in_flight_cluster_operation_arn().to_string()),
        }
    }

    /// Whether this channel streams the topic called `name`.
    ///
    /// A channel names its source topics by ARN, and a topic's NAME is the final
    /// segment of that ARN, so the comparison is made on that segment — which is
    /// what `ListChannelsRequest$TopicNameFilter` ("Filters results to channels
    /// whose topic name matches the specified value") is matched against.
    pub fn streams_topic_named(&self, name: &str) -> bool {
        self.topic_configuration_list.iter().any(|configuration| {
            configuration
                .topic_arn
                .split('/')
                .next_back()
                .is_some_and(|topic| topic == name)
        })
    }
}

/// The clock-owed window an accepted destination change opens, driven with
/// EXPLICIT instants rather than the wall clock: the record is asked what it
/// reports at the accepting instant, inside the span, exactly at the instant the
/// transition is owed and past it, so what these tests assert cannot depend on how
/// fast the host runs.
#[cfg(test)]
mod tests {
    use super::*;

    /// The instant each case's channel is created at. Any fixed instant does: the
    /// rule is about the SPANS measured from it.
    fn created_at() -> SystemTime {
        SystemTime::UNIX_EPOCH + Duration::from_secs(1_767_225_600)
    }

    /// Where a case's channel delivers — the two values `ChannelDestinationType`
    /// names, which is the dimension the rule has to hold across because the
    /// update payload carries its member under one of them.
    #[derive(Debug, Clone, Copy)]
    enum Destination {
        S3,
        Iceberg,
    }

    /// A settled channel of `destination` whose stored destination buffers for
    /// `created_freshness` seconds.
    fn settled_channel(destination: Destination, created_freshness: i32) -> Channel {
        let s3 = matches!(destination, Destination::S3);
        Channel {
            arn: "arn:aws:kafka:us-west-2:000000000000:channel/demo/\
                  11111111-2222-4333-8444-555555555555-1/orders/\
                  66666666-7777-4888-8999-aaaaaaaaaaaa"
                .to_string(),
            name: "orders".to_string(),
            cluster_arn: "arn:aws:kafka:us-west-2:000000000000:cluster/demo/\
                          11111111-2222-4333-8444-555555555555-1"
                .to_string(),
            region: "us-west-2".to_string(),
            creation_time: created_at(),
            active_due: created_at(),
            status: CHANNEL_STATUS_ACTIVE.to_string(),
            removal_due: None,
            destination_type: if s3 {
                DESTINATION_TYPE_S3.to_string()
            } else {
                DESTINATION_TYPE_ICEBERG.to_string()
            },
            encryption_configuration: None,
            iceberg_destination_configuration: (!s3).then(|| IcebergDestinationConfiguration {
                data_freshness_in_seconds: Some(created_freshness),
                ..IcebergDestinationConfiguration::default()
            }),
            s3_destination_configuration: s3.then(|| S3DestinationConfiguration {
                data_freshness_in_seconds: Some(created_freshness),
                ..S3DestinationConfiguration::default()
            }),
            topic_configuration_list: Vec::new(),
            logging_info: None,
            tags: BTreeMap::new(),
            cluster_operation_arn: "arn:aws:kafka:us-west-2:000000000000:cluster-operation/demo/\
                                    11111111-2222-4333-8444-555555555555-1/\
                                    bbbbbbbb-cccc-4ddd-8eee-ffffffffffff"
                .to_string(),
            update_operation_arn: None,
            updates_accepted: 0,
            deletion_operation_arn: None,
        }
    }

    /// The `DataFreshnessInSeconds` the record's own destination carries, whichever
    /// kind it is.
    fn stored_freshness(channel: &Channel) -> Option<i32> {
        channel
            .s3_destination_configuration
            .as_ref()
            .and_then(|destination| destination.data_freshness_in_seconds)
            .or_else(|| {
                channel
                    .iceberg_destination_configuration
                    .as_ref()
                    .and_then(|destination| destination.data_freshness_in_seconds)
            })
    }

    /// RULE: an accepted destination change writes the submitted value and parks
    /// the channel in `UPDATING` for the span the service owes the roll-out, so a
    /// reader inside that span sees the non-terminal status under the update's own
    /// operation and one at or past the instant it is owed sees the channel back in
    /// service, with the value standing either way.
    #[test]
    fn an_accepted_update_holds_the_channel_updating_until_the_transition_is_owed() {
        // The span is never zero: a caller that reads the channel straight after
        // its update has to be able to observe the window at all.
        assert!(
            CHANNEL_UPDATE_DELAY > Duration::ZERO,
            "an accepted update must leave a window to observe, got {CHANNEL_UPDATE_DELAY:?}"
        );

        // The rows differ along the destination kind the change applies to, the
        // value the create stored and the value the update submits — each published
        // bound of the documented range and one between them.
        let rows = [
            ("s3 to the documented floor", Destination::S3, 600, MIN_DATA_FRESHNESS_SECONDS),
            ("s3 to the documented ceiling", Destination::S3, 300, MAX_DATA_FRESHNESS_SECONDS),
            ("s3 between the bounds", Destination::S3, 900, 601),
            ("s3 to the value it already has", Destination::S3, 450, 450),
            (
                "iceberg to the documented ceiling",
                Destination::Iceberg,
                450,
                MAX_DATA_FRESHNESS_SECONDS,
            ),
            (
                "iceberg to the documented floor",
                Destination::Iceberg,
                900,
                MIN_DATA_FRESHNESS_SECONDS,
            ),
        ];

        for (case, destination, created_freshness, submitted) in rows {
            let accepted_at = created_at() + Duration::from_secs(60);
            let mut channel = settled_channel(destination, created_freshness);
            let create_operation = channel.cluster_operation_arn.clone();

            let operation = channel.begin_update(accepted_at, submitted).to_string();
            assert_ne!(
                operation, create_operation,
                "case {case:?}: an accepted update files an operation of its own, got the \
                 create's {operation:?}"
            );
            assert_eq!(
                (channel.status.as_str(), stored_freshness(&channel)),
                (CHANNEL_STATUS_UPDATING, Some(submitted)),
                "case {case:?}: expected the submitted value under the roll-out's status, got \
                 {:?} and {:?}",
                channel.status,
                stored_freshness(&channel)
            );
            assert_eq!(
                channel.active_due,
                accepted_at + CHANNEL_UPDATE_DELAY,
                "case {case:?}: expected the return to {CHANNEL_STATUS_ACTIVE} to be owed one \
                 span after the accepting call"
            );
            assert_eq!(
                channel.in_flight_cluster_operation_arn(),
                operation,
                "case {case:?}: expected the update's own operation to be the in-flight one, got \
                 {:?}",
                channel.in_flight_cluster_operation_arn()
            );

            // Inside the window — at the accepting instant, a moment in and a
            // moment before it is owed — the channel is still rolling the change
            // out, and a reader may neither see it settled nor lose the value.
            for inside in [
                Duration::ZERO,
                CHANNEL_UPDATE_DELAY / 2,
                CHANNEL_UPDATE_DELAY - Duration::from_millis(1),
            ] {
                channel.settle(accepted_at + inside);
                assert_eq!(
                    (channel.status.as_str(), stored_freshness(&channel)),
                    (CHANNEL_STATUS_UPDATING, Some(submitted)),
                    "case {case:?}: expected {CHANNEL_STATUS_UPDATING} {inside:?} into the \
                     window, got {:?}",
                    channel.status
                );
            }

            // At the instant the transition is owed, and at every instant after it,
            // the channel is back in service with the accepted value standing.
            for past in [
                Duration::ZERO,
                Duration::from_millis(1),
                CHANNEL_UPDATE_DELAY * 10,
            ] {
                channel.settle(accepted_at + CHANNEL_UPDATE_DELAY + past);
                assert_eq!(
                    (channel.status.as_str(), stored_freshness(&channel)),
                    (CHANNEL_STATUS_ACTIVE, Some(submitted)),
                    "case {case:?}: expected the channel back in service {past:?} past the owed \
                     instant, got {:?}",
                    channel.status
                );
            }

            // And a change accepted from there is its own roll-out: a new operation,
            // a new window, and the value that call carried.
            let again_at = accepted_at + CHANNEL_UPDATE_DELAY * 2;
            let later = channel.begin_update(again_at, created_freshness).to_string();
            assert_ne!(
                later, operation,
                "case {case:?}: each accepted update is its own operation, got {later:?} again"
            );
            assert_eq!(
                (
                    channel.status.as_str(),
                    stored_freshness(&channel),
                    channel.active_due,
                ),
                (
                    CHANNEL_STATUS_UPDATING,
                    Some(created_freshness),
                    again_at + CHANNEL_UPDATE_DELAY,
                ),
                "case {case:?}: expected a second accepted update to open a window of its own, \
                 got {:?}",
                channel.status
            );
        }
    }

    /// RULE: only a transition the clock already owed is materialised, so a channel
    /// on its way out never settles back into service however long a reader waits —
    /// the delete's own window is the one it is in.
    #[test]
    fn a_channel_on_its_way_out_never_settles_back_into_service() {
        let accepted_at = created_at() + Duration::from_secs(60);
        let mut channel = settled_channel(Destination::S3, 600);
        channel.begin_deletion(accepted_at);

        for waited in [
            Duration::ZERO,
            CHANNEL_UPDATE_DELAY,
            CHANNEL_UPDATE_DELAY * 100,
        ] {
            channel.settle(accepted_at + waited);
            assert_eq!(
                channel.status, CHANNEL_STATUS_DELETING,
                "case {waited:?} after the delete: expected the channel to stay \
                 {CHANNEL_STATUS_DELETING}, got {:?}",
                channel.status
            );
        }
    }
}
