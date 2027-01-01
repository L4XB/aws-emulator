// SPDX-License-Identifier: CC0-1.0

//! This front door's AUDIT leg: every call it serves — served and REFUSED alike — is a
//! management event of `kafka.amazonaws.com`, recorded in the account's event history where
//! CloudTrail's `LookupEvents` reads it.
//!
//! Every control-plane API call of an account is a management event — event history holds the
//! management calls of every service whether or not a trail exists, read-only calls included —
//! which makes the recording a property of SERVING a call and not of any one operation. So it
//! is not written per handler: an operation that records its own call records the same facts as
//! its neighbour, and an operation nobody remembered to edit records nothing at all. The shared
//! wrapper ([`service_common::audited_operation`]) is handed the deserialized input before the
//! handler runs, the handler's own `Result` after, and the rendered response last, and this
//! module is only what THIS service contributes to each record:
//!
//! * its `eventSource` ([`EVENT_SOURCE`]);
//! * the Region the call was signed for and the account it was served for;
//! * the request members whose values its records WITHHOLD ([`SENSITIVE_MEMBERS`]); and
//! * which operations REPORT state and which CHANGE it — the one fact a record cannot read off
//!   a request, so it is stated per operation in [`audited_table`].
//!
//! The table below is the one this service's definition ROUTES from
//! ([`AuditedDefinition`]), so every request that resolves a modelled operation of this service
//! is served by a path that records it — the four operations served through the endpoint that
//! reads a body member ahead of the modelled walk included, since that endpoint dispatches
//! through the definition's own routing table.
//!
//! Two classes of call are deliberately NOT event history here:
//!
//! * a call this emulator has not implemented, which answers 501 and is dropped by the wrapper,
//!   because event history is the record of the calls an account's APIs actually served; and
//! * a request refused before any handler ran — a body the modelled request walk could not
//!   read, or a member the body-member endpoint refuses ahead of the walk — which reached no
//!   operation to be dispatched with its parameters.
//!
//! A call on the CONTENTS of a cluster (the Apache Kafka broker endpoint this service also
//! serves) names no modelled operation of this API at all: it is not served through this table
//! and nothing is recorded in event history for one.
//!
//! # What bounds the recording
//!
//! Every served call appends ONE record to the account's log, so the log is a store a caller
//! can grow per request. It is not this module's to bound and it is bounded where it lives:
//! `service_common::management_events` caps it twice over on its WRITE path — by count and by
//! the age window `LookupEvents` serves — so a caller looping on any call of this service
//! cannot grow it without end.

use std::sync::Arc;

use service_common::audited_operation::{AuditedService, AuditedTable};
use service_common::management_events::{ManagementEventLog, RecordedSession, ServedApiCall};
use smithy_server_runtime::{OperationContext, OperationRoutingTable, PreDispatchProtocol};

/// This service's model-derived half, routing through the AUDITED operations — the shared
/// wrapper every recording service uses, re-exported under the name this crate holds it by.
pub use service_common::audited_operation::AuditedDefinition;

/// The `eventSource` every record of this service carries.
///
/// Model-derived: this service's shape states it itself
/// (`smithy_query(query="service_info")` -> `awsService.cloudTrailEventSource:
/// kafka.amazonaws.com`), which is also its endpoint prefix in the `<prefix>.amazonaws.com`
/// form CloudTrail stamps on every event.
pub const EVENT_SOURCE: &str = "kafka.amazonaws.com";

/// The request members this service's records carry the redaction literal for instead of the
/// value the caller sent: NONE. This model declares no `@sensitive` member at all — no shape or
/// member of it carries the trait — so nothing a request carries is withheld from its record.
pub const SENSITIVE_MEMBERS: &[&str] = &[];

/// What this service contributes to the record of each call it serves.
///
/// Holds the shared engine — the record goes into the log that engine carries, the one
/// CloudTrail's `LookupEvents` reads — so it is generic over the engine type exactly as the
/// service is.
pub struct KafkaAudit<Eng> {
    engine: Arc<Eng>,
}

impl<Eng: Send + Sync + 'static> KafkaAudit<Eng> {
    /// Build the recorder from the shared engine.
    pub fn new(engine: Arc<Eng>) -> Self {
        Self { engine }
    }

    /// The account's log in that engine, or `None` for an engine that carries none.
    ///
    /// The SHARED reading ([`service_common::on_behalf_of_calls::management_event_log`]), so a
    /// call recorded here lands in the very log CloudTrail's own reader holds.
    fn log(&self) -> Option<::engine::ServiceState<ManagementEventLog>> {
        ::service_common::on_behalf_of_calls::management_event_log(&*self.engine)
    }
}

impl<Eng: Send + Sync + 'static> AuditedService for KafkaAudit<Eng> {
    fn record(
        &self,
        call: ServedApiCall,
        answered_as: &str,
    ) -> Option<::service_common::api_call_events::DeliveredApiCall> {
        let Some(log) = self.log() else {
            // Not silent: an unrecorded call leaves no trace in event history by
            // definition, so it leaves one here instead.
            ::tracing::warn!(
                operation = call.event_name,
                "the engine carries no management-event log: the call was served unrecorded"
            );
            return None;
        };
        // The record, and the event the account's CloudTrail fans out for it while a trail of
        // the Region is logging calls of its kind; publishing it is the wrapper's. The guard is
        // BOUND rather than used as a temporary: a local is released before the handle it
        // borrows, which a temporary at the end of this block would not be.
        let mut recording = log.lock();
        recording.record_delivered(call, ::std::time::SystemTime::now(), answered_as.to_string())
    }

    fn event_source(&self) -> &'static str {
        EVENT_SOURCE
    }

    fn region(&self, ctx: &OperationContext<'_>) -> String {
        // The Region the call was served in, read off the request the way every handler of this
        // service reads it: a cluster, a configuration and a replicator are one account's in
        // one Region, so a record belongs to the Region its call was signed for.
        crate::state::request_region(ctx.parts())
    }

    fn account_id(&self) -> String {
        ::engine::emulator_account_id().to_string()
    }

    // `resources` is the shared recorder's default: none. The pairs CloudTrail reports in an
    // event's `Resources` name a resource by ARN, and a record naming a resource nothing
    // resolved would be reported to a lookup by `ResourceName` as fact — so a record of a call
    // to this service carries the call, its parameters and its outcome, and no resource list.

    fn sensitive_members(&self) -> &'static [&'static str] {
        SENSITIVE_MEMBERS
    }

    fn recorded_parameters(
        &self,
        operation: &str,
        mut rendered: serde_json::Value,
        _ctx: &OperationContext<'_>,
    ) -> serde_json::Value {
        // A record reports a call's parameters in the form the REQUEST carried them, and this
        // service's wire carries the members below in the URI PATH rather than in the body: a
        // non-greedy `@httpLabel` segment keeps only RFC 3986's unreserved characters, so an
        // ARN's every `:` and `/` arrives percent-encoded. The value a handler acts on is the
        // decoded one; the value the call was MADE with is this.
        let Some(members) = rendered.as_object_mut() else {
            return rendered;
        };
        for name in uri_path_members(operation) {
            // Only a string travels as a path segment's text; a numbered label (a revision
            // ordinal) is recorded as the number it is.
            if let Some(carried) = members.get(*name).and_then(serde_json::Value::as_str) {
                let encoded = crate::state::authorization::http_label(carried);
                members.insert((*name).to_string(), serde_json::Value::String(encoded));
            }
        }
        rendered
    }

    fn recorded_session(&self, access_key_id: &str) -> Option<RecordedSession> {
        // The account's own session directory, so a call made with a role session is recorded
        // as that session — and as the role that issued it: the shared store the minting
        // service wrote it to.
        ::service_common::on_behalf_of_calls::session_audit_directory(&*self.engine)
            .and_then(|directory| directory.lock().session(access_key_id).cloned())
    }
}

/// The members of `operation`'s input the request carries in its URI PATH, named as a record
/// names them ([`service_common::management_events::recorded_member_name`]: the modelled name
/// with a lower-case first letter).
///
/// MODEL-DERIVED, one arm per distinct set of labels: each name is a `{Label}` of that
/// operation's own `@http` URI (`smithy_query(query="digest")` -> `http.uri`), in the order the
/// URI binds them. An operation whose URI carries no label — every create of a top-level
/// resource and every listing of one — has none, and its parameters are recorded as the body
/// and the query string carried them.
fn uri_path_members(operation: &str) -> &'static [&'static str] {
    /// One cluster, addressed by the ARN in its URI.
    const CLUSTER: &[&str] = &["clusterArn"];
    match operation {
        "BatchAssociateScramSecret"
        | "BatchDisassociateScramSecret"
        | "CreateAssessment"
        | "CreateChannel"
        | "CreateTopic"
        | "DeleteCluster"
        | "DeleteClusterPolicy"
        | "DescribeCluster"
        | "DescribeClusterV2"
        | "GetBootstrapBrokers"
        | "GetClusterPolicy"
        | "ListAssessments"
        | "ListChannels"
        | "ListClientVpcConnections"
        | "ListClusterOperations"
        | "ListClusterOperationsV2"
        | "ListNodes"
        | "ListScramSecrets"
        | "ListTopicReassignments"
        | "ListTopics"
        | "PutClusterPolicy"
        | "RebootBroker"
        | "RejectClientVpcConnection"
        | "StartTopicReassignment"
        | "UpdateBrokerCount"
        | "UpdateBrokerStorage"
        | "UpdateBrokerType"
        | "UpdateClusterConfiguration"
        | "UpdateClusterKafkaVersion"
        | "UpdateConnectivity"
        | "UpdateMonitoring"
        | "UpdateRebalancing"
        | "UpdateSecurity"
        | "UpdateStorage" => CLUSTER,
        "DeleteAssessment" | "DescribeAssessment" | "ListAssessmentFindings" => {
            &["clusterArn", "assessmentArn"]
        }
        "DeleteChannel" | "DescribeChannel" | "UpdateChannel" => &["clusterArn", "channelArn"],
        "DeleteTopic" | "DescribeTopic" | "DescribeTopicPartitions" | "UpdateTopic" => {
            &["clusterArn", "topicName"]
        }
        "DescribeTopicReassignment" | "StopTopicReassignment" => {
            &["clusterArn", "topicReassignmentOperationArn"]
        }
        "DeleteConfiguration"
        | "DeleteVpcConnection"
        | "DescribeConfiguration"
        | "DescribeVpcConnection"
        | "ListConfigurationRevisions"
        | "UpdateConfiguration" => &["arn"],
        "DescribeConfigurationRevision" => &["arn", "revision"],
        "DeleteReplicator" | "DescribeReplicator" | "UpdateReplicationInfo" => &["replicatorArn"],
        "DescribeClusterOperation" | "DescribeClusterOperationV2" => &["clusterOperationArn"],
        "ListTagsForResource" | "TagResource" | "UntagResource" => &["resourceArn"],
        _ => &[],
    }
}

/// The envelope a pre-dispatch failure of one of this service's operations renders in: this
/// service speaks `restJson1` (`smithy_query(query="service_info")` -> the one protocol
/// `restJson1`), which is the same value the generated per-operation shim passes.
const RESTJSON_ENVELOPE: PreDispatchProtocol<'static> = PreDispatchProtocol::Json {
    content_type: "application/json",
    // restJson1 is the one protocol family that resolves an error shape from
    // `x-amzn-errortype`.
    errortype_header: true,
};

/// Serve one operation of this service audited, as a call of the stated kind: `reports` for an
/// operation that only REPORTS state, `mutates` for one that CHANGES what the account holds —
/// which is the event's `readOnly`, and what a lookup can filter on.
///
/// The kind per row names the shared table's own method for it ([`AuditedTable::reports`] /
/// [`AuditedTable::mutates`]), so nothing about what a kind means is restated here.
macro_rules! audited {
    (
        $table:expr, $engine:expr,
        $( $module:ident :: $operation:ident => $kind:ident ),* $(,)?
    ) => {{
        $(
            $table.$kind(
                crate::ops::$module::$operation::new(::std::sync::Arc::clone($engine)),
            );
        )*
    }};
}

/// Every modelled operation of this service, each constructed from the shared engine and served
/// behind the audit recorder.
///
/// EVERY one is here — the operations `smithy_query(query="list_operations")` lists, one file
/// per operation in `src/ops/` — because the recording is the SERVICE's and not one
/// operation's; the table is what the service's definition routes from, so a key missing from
/// it would be a request this service could no longer serve at all.
///
/// This model declares no `@readonly` operation (`smithy_query(query="operation",
/// operation=…)` reports the trait for none of them), so the kind per row is the operation's
/// own documented semantics: `reports` for the `Describe*` / `Get*` / `List*` readers, which
/// answer what the account holds and change none of it; `mutates` for every operation that
/// creates, deletes, associates, tags, reboots, rejects, starts, stops or otherwise
/// reconfigures something the account then holds — the two topic-reassignment calls included,
/// since each STARTS or STOPS work the cluster then carries.
pub fn audited_table<Eng: Send + Sync + 'static>(engine: &Arc<Eng>) -> OperationRoutingTable {
    let recorder = Arc::new(KafkaAudit::new(Arc::clone(engine)));
    let mut table = AuditedTable::new(recorder, RESTJSON_ENVELOPE);
    audited!(
        table, engine,
        batch_associate_scram_secret::BatchAssociateScramSecret => mutates,
        batch_disassociate_scram_secret::BatchDisassociateScramSecret => mutates,
        create_assessment::CreateAssessment => mutates,
        create_channel::CreateChannel => mutates,
        create_cluster::CreateCluster => mutates,
        create_cluster_v2::CreateClusterV2 => mutates,
        create_configuration::CreateConfiguration => mutates,
        create_replicator::CreateReplicator => mutates,
        create_topic::CreateTopic => mutates,
        create_vpc_connection::CreateVpcConnection => mutates,
        delete_assessment::DeleteAssessment => mutates,
        delete_channel::DeleteChannel => mutates,
        delete_cluster::DeleteCluster => mutates,
        delete_cluster_policy::DeleteClusterPolicy => mutates,
        delete_configuration::DeleteConfiguration => mutates,
        delete_replicator::DeleteReplicator => mutates,
        delete_topic::DeleteTopic => mutates,
        delete_vpc_connection::DeleteVpcConnection => mutates,
        describe_assessment::DescribeAssessment => reports,
        describe_channel::DescribeChannel => reports,
        describe_cluster::DescribeCluster => reports,
        describe_cluster_operation::DescribeClusterOperation => reports,
        describe_cluster_operation_v2::DescribeClusterOperationV2 => reports,
        describe_cluster_v2::DescribeClusterV2 => reports,
        describe_configuration::DescribeConfiguration => reports,
        describe_configuration_revision::DescribeConfigurationRevision => reports,
        describe_replicator::DescribeReplicator => reports,
        describe_topic::DescribeTopic => reports,
        describe_topic_partitions::DescribeTopicPartitions => reports,
        describe_topic_reassignment::DescribeTopicReassignment => reports,
        describe_vpc_connection::DescribeVpcConnection => reports,
        get_bootstrap_brokers::GetBootstrapBrokers => reports,
        get_cluster_policy::GetClusterPolicy => reports,
        get_compatible_kafka_versions::GetCompatibleKafkaVersions => reports,
        list_assessment_findings::ListAssessmentFindings => reports,
        list_assessments::ListAssessments => reports,
        list_channels::ListChannels => reports,
        list_client_vpc_connections::ListClientVpcConnections => reports,
        list_cluster_operations::ListClusterOperations => reports,
        list_cluster_operations_v2::ListClusterOperationsV2 => reports,
        list_clusters::ListClusters => reports,
        list_clusters_v2::ListClustersV2 => reports,
        list_configuration_revisions::ListConfigurationRevisions => reports,
        list_configurations::ListConfigurations => reports,
        list_kafka_versions::ListKafkaVersions => reports,
        list_nodes::ListNodes => reports,
        list_replicators::ListReplicators => reports,
        list_scram_secrets::ListScramSecrets => reports,
        list_tags_for_resource::ListTagsForResource => reports,
        list_topic_reassignments::ListTopicReassignments => reports,
        list_topics::ListTopics => reports,
        list_vpc_connections::ListVpcConnections => reports,
        put_cluster_policy::PutClusterPolicy => mutates,
        reboot_broker::RebootBroker => mutates,
        reject_client_vpc_connection::RejectClientVpcConnection => mutates,
        start_topic_reassignment::StartTopicReassignment => mutates,
        stop_topic_reassignment::StopTopicReassignment => mutates,
        tag_resource::TagResource => mutates,
        untag_resource::UntagResource => mutates,
        update_broker_count::UpdateBrokerCount => mutates,
        update_broker_storage::UpdateBrokerStorage => mutates,
        update_broker_type::UpdateBrokerType => mutates,
        update_channel::UpdateChannel => mutates,
        update_cluster_configuration::UpdateClusterConfiguration => mutates,
        update_cluster_kafka_version::UpdateClusterKafkaVersion => mutates,
        update_configuration::UpdateConfiguration => mutates,
        update_connectivity::UpdateConnectivity => mutates,
        update_monitoring::UpdateMonitoring => mutates,
        update_rebalancing::UpdateRebalancing => mutates,
        update_replication_info::UpdateReplicationInfo => mutates,
        update_security::UpdateSecurity => mutates,
        update_storage::UpdateStorage => mutates,
        update_topic::UpdateTopic => mutates,
    );
    table.finish()
}
