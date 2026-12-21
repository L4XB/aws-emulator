// SPDX-License-Identifier: CC0-1.0

//! WHERE a flow log publishes: which service's ARN each `LogDestinationType` names, the
//! reading of a destination against the type the request asked for, and the refusal for a
//! destination that is not one of that type.
//!
//! "The meaning of this parameter depends on the destination type. If the destination type
//! is `cloud-watch-logs`, specify the ARN of a CloudWatch Logs log group … If the
//! destination type is `s3`, specify the ARN of an S3 bucket … If the destination type is
//! `kinesis-data-firehose`, specify the ARN of a Kinesis Data Firehose delivery stream"
//! (`CreateFlowLogsRequest$LogDestination`): the member takes ONE service's ARNs, and which
//! service that is comes from `LogDestinationType`. So a destination naming any other
//! service names nothing the destination type could deliver to, and the create is refused
//! rather than a flow log stored whose records nothing could receive.
//!
//! Split out of the [`crate::state`] module root so each file holds one concern, and
//! re-exported from it, so a handler reaches these as `crate::state::<item>` like every
//! other primitive there.

use super::*;

/// The service segment of `arn` — the third of an ARN's colon-separated parts — or `None`
/// when the value is not an ARN at all.
///
/// An ARN is `arn:<partition>:<service>:<region>:<account>:<resource>`, and the resource is
/// the only part that may itself carry a `:`, so the service is read by position from the
/// front and nothing after it is parsed. This answers WHICH service a value names, which is
/// all the destination rule below asks of it.
pub fn arn_service_segment(arn: &str) -> Option<&str> {
    let mut segments = arn.splitn(4, ':');
    (segments.next()? == "arn").then_some(())?;
    // The partition, which the destination rule does not read.
    segments.next()?;
    let service = segments.next()?;
    (!service.is_empty()).then_some(service)
}

/// The service whose ARNs the destination type `log_destination_type` names — as the ARN's
/// own service segment spells it — or `None` for a value that is no documented destination
/// type.
///
/// One entry per member of `LogDestinationType`
/// (`smithy_query(query="shape",shape="LogDestinationType")`: `cloud-watch-logs` | `s3` |
/// `kinesis-data-firehose`), each taking the ARN that member's documentation gives
/// (`CreateFlowLogsRequest$LogDestination`: `arn:aws:logs:region:account_id:log-group:my_group`,
/// `arn:aws:s3:::my_bucket/my_subfolder/`,
/// `arn:aws:firehose:region:account_id:deliverystream:my_stream`).
pub fn flow_log_destination_arn_service(log_destination_type: &str) -> Option<&'static str> {
    match log_destination_type {
        LOG_DESTINATION_TYPE_CLOUD_WATCH_LOGS => Some("logs"),
        LOG_DESTINATION_TYPE_S3 => Some("s3"),
        LOG_DESTINATION_TYPE_KINESIS_DATA_FIREHOSE => Some("firehose"),
        _ => None,
    }
}

/// Whether `log_destination` is an ARN of the destination the type `log_destination_type`
/// publishes to.
///
/// The ARN has to name that type's own service ([`flow_log_destination_arn_service`]) AND the
/// RESOURCE of it that the type publishes to: a log group is read out of a CloudWatch Logs
/// ARN ([`log_group_name_in_arn`], because the group's name is what the flow log reports), an
/// Amazon S3 ARN has to name a location Amazon S3 could hold ([`flow_log_s3_destination`],
/// the bucket and the optional subfolder the records are delivered under), and a Firehose ARN
/// has to name a delivery stream ([`FIREHOSE_DELIVERY_STREAM_RESOURCE`], the resource
/// `CreateFlowLogsRequest$LogDestination` gives for that type). A destination the delivery
/// could not be made to is not a destination. A value under a type this service does not
/// document is left to the member's own enum validation, which refuses the TYPE.
pub fn flow_log_destination_names_its_type(
    log_destination_type: &str,
    log_destination: &str,
) -> bool {
    let Some(service) = flow_log_destination_arn_service(log_destination_type) else {
        return true;
    };
    if arn_service_segment(log_destination) != Some(service) {
        return false;
    }
    match log_destination_type {
        LOG_DESTINATION_TYPE_S3 => flow_log_s3_destination(log_destination).is_some(),
        LOG_DESTINATION_TYPE_CLOUD_WATCH_LOGS => log_group_name_in_arn(log_destination).is_some(),
        LOG_DESTINATION_TYPE_KINESIS_DATA_FIREHOSE => {
            firehose_delivery_stream_in_arn(log_destination).is_some()
        }
        _ => true,
    }
}

/// The resource a Firehose destination's ARN names: "specify the ARN of a Kinesis Data
/// Firehose delivery stream. For example:
/// `arn:aws:firehose:region:account_id:deliverystream:my_stream`"
/// (`CreateFlowLogsRequest$LogDestination`).
const FIREHOSE_DELIVERY_STREAM_RESOURCE: &str = "deliverystream";

/// The NAME of the delivery stream the Firehose ARN `arn` names, or `None` when it names no
/// delivery stream at all — its resource part is [`FIREHOSE_DELIVERY_STREAM_RESOURCE`]
/// followed by one of the two separators an AWS ARN writes a resource's name after (`:` as
/// that member's example spells it, `/` as the service itself spells its stream ARNs), and
/// then a name.
///
/// The NAME rather than a yes/no, because that is what Firehose itself holds a stream under:
/// the same reading answers whether the destination is one of this type
/// ([`flow_log_destination_names_its_type`]) and what to ask Firehose about
/// ([`super::absent_flow_log_destination`]), the way [`log_group_name_in_arn`] serves both
/// for the other destination type named by an ARN.
pub fn firehose_delivery_stream_in_arn(arn: &str) -> Option<&str> {
    // Six parts: the `arn` literal, the partition, the service, the Region, the account and
    // the resource — the only part that may itself carry a separator.
    let resource = arn.splitn(6, ':').nth(5)?;
    let name = resource
        .strip_prefix(FIREHOSE_DELIVERY_STREAM_RESOURCE)
        .and_then(|rest| rest.strip_prefix(':').or_else(|| rest.strip_prefix('/')))?;
    (!name.is_empty()).then_some(name)
}

/// How the service NAMES the destination of the type `log_destination_type` when it refuses a
/// value that is not one, or `None` for a type whose refusal has not been recorded naming it.
///
/// Each destination type is validated by the delivery path of the service that OWNS that
/// destination, and each of those paths words its refusal its own way: the Kinesis Data
/// Firehose path names the SERVICE as its documentation spells it ("specify the ARN of a
/// Kinesis Data Firehose delivery stream", `CreateFlowLogsRequest$LogDestination`) and the
/// modelled member the value arrived in, while the CloudWatch Logs path names the
/// `LogDestinationType` token the request asked for. So the sentence is looked up per type
/// ([`invalid_flow_log_destination`]) rather than templated from the enum value for all of
/// them.
fn flow_log_destination_service_name(log_destination_type: &str) -> Option<&'static str> {
    match log_destination_type {
        LOG_DESTINATION_TYPE_KINESIS_DATA_FIREHOSE => Some("Kinesis Data Firehose"),
        // Every other type's refusal is recorded naming the destination-type token, which
        // [`invalid_flow_log_destination`] falls back to.
        _ => None,
    }
}

/// The member a `CreateFlowLogs` names its destination ARN with (`$LogDestination`), as the
/// refusals that name the member spell it — the model member's own name.
pub const LOG_DESTINATION_MEMBER: &str = "LogDestination";

/// Refuse a `LogDestination` that is not an ARN of the destination its `LogDestinationType`
/// publishes to: HTTP 400 [`INVALID_PARAMETER`], with the sentence recorded for THAT
/// destination type, carrying the destination the request sent.
///
/// Two forms, one per recorded destination type, because each type's destination is read by
/// the delivery path of the service that owns it and each of those paths words the fault its
/// own way ([`flow_log_destination_service_name`]):
///
/// * the type whose refusal names its service in prose — the fixed `Invalid `, that service's
///   name, a space, the modelled member [`LOG_DESTINATION_MEMBER`], the fixed `: `, and the
///   value;
/// * every other type — the fixed `Invalid `, the destination TYPE the request asked for, the
///   fixed ` destination: `, and the value.
///
/// Either way it is the destination TYPE that decides the sentence, because the type is what
/// decides which ARNs the member takes: the same ARN is a destination under one type and no
/// destination at all under another. The echo is bounded the way every refusal of this crate
/// bounds a value the caller chose the length of ([`echoed_resource_id`]).
pub fn invalid_flow_log_destination<E>(
    log_destination_type: &str,
    log_destination: &str,
) -> Scaffolded<E> {
    let destination = echoed_resource_id(log_destination);
    let message = match flow_log_destination_service_name(log_destination_type) {
        Some(service) => {
            format!("Invalid {service} {LOG_DESTINATION_MEMBER}: {destination}")
        }
        None => format!("Invalid {log_destination_type} destination: {destination}"),
    };
    Scaffolded::service_error(INVALID_PARAMETER, 400, message)
}

/// Whether the destination `log_destination` lies in a Region other than `region`.
///
/// A flow log, the resource it monitors and the destination its records are delivered to are
/// all in ONE Region, so a destination ARN naming another Region names nothing this flow log
/// could deliver to. The question is asked of the ARN's own Region field ([`arn_region`]) and
/// answered `false` for a destination whose form carries no Region at all — an Amazon S3
/// bucket ARN is `arn:aws:s3:::my_bucket/my_subfolder/`
/// (`CreateFlowLogsRequest$LogDestination`), which names its bucket without one — so only a
/// destination that really states a Region is held to this.
pub fn flow_log_destination_is_cross_region(log_destination: &str, region: &str) -> bool {
    arn_region(log_destination).is_some_and(|destination_region| destination_region != region)
}

/// Refuse a `LogDestination` in another Region than the flow log: HTTP 400
/// [`INVALID_PARAMETER`], with the destination the request sent and the fixed clause that says
/// the delivery would have to cross Regions.
///
/// The destination is NAMED the way every refusal of this member names it
/// ([`flow_log_destination_service_name`], the same per-type naming
/// [`invalid_flow_log_destination`] reads): the type whose refusal names its service in prose
/// carries that service's name and the modelled member [`LOG_DESTINATION_MEMBER`], and every
/// other type carries the destination TYPE the request asked for. What follows the value is
/// fixed text and names neither Region: the fault is that the two differ, not which Region
/// either of them is ([`flow_log_destination_is_cross_region`]).
pub fn cross_region_flow_log_destination<E>(
    log_destination_type: &str,
    log_destination: &str,
) -> Scaffolded<E> {
    let destination = echoed_resource_id(log_destination);
    let named = match flow_log_destination_service_name(log_destination_type) {
        Some(service) => format!("Invalid {service} {LOG_DESTINATION_MEMBER} {destination}"),
        None => format!("Invalid {log_destination_type} destination {destination}"),
    };
    Scaffolded::service_error(
        INVALID_PARAMETER,
        400,
        format!("{named}. Cross-region delivery not supported."),
    )
}

/// Refuse a `LogDestination` whose value is no ARN at all: HTTP 400
/// [`INVALID_PARAMETER_VALUE`], with the one clause EC2's request-parameter layer words for a
/// value outside the form its parameter takes ([`invalid_parameter_format`]) — the value the
/// request sent, in single quotes, the parameter's own path, and the fixed `has an invalid
/// format`.
///
/// "The meaning of this parameter depends on the destination type. If the destination type is
/// `cloud-watch-logs`, specify the ARN of a CloudWatch Logs log group … If the destination
/// type is `s3`, specify the ARN of an S3 bucket … If the destination type is
/// `kinesis-data-firehose`, specify the ARN of a Kinesis Data Firehose delivery stream"
/// (`CreateFlowLogsRequest$LogDestination`): EVERY destination type names its destination by
/// ARN, so a value that is no ARN is outside the form the member takes whichever type is in
/// force — a question about the SHAPE of the value, which that layer answers before the
/// destination type gets to read it. A value that IS an ARN and names the wrong service or the
/// wrong resource of the right one is in the form and wrong for the type, which is
/// [`invalid_flow_log_destination`]'s per-type sentence instead.
///
/// The clause paths the member the way that layer paths every parameter ([`parameter_path`] of
/// [`LOG_DESTINATION_MEMBER`], the wire name with a lower-case initial) and echoes the value as
/// the request wrote it, bounded the way every refusal of this crate bounds a value the caller
/// chose the length of ([`echoed_resource_id`]).
pub fn malformed_flow_log_destination<E>(log_destination: &str) -> Scaffolded<E> {
    invalid_parameter_format(
        &parameter_path(LOG_DESTINATION_MEMBER),
        &echoed_resource_id(log_destination),
    )
}

/// Refuse a member the `LogDestinationType` in force makes MANDATORY and the request left out:
/// HTTP 400 [`INVALID_PARAMETER`], with the sentence a recorded refusal of this class pins —
/// the member's own name, the fixed ` can't be empty if LogDestinationType is `, the
/// destination type that required it, and a full stop.
///
/// The mirror of [`flow_log_member_unsupported_for_destination`]: each destination type takes
/// its own members, and the ones it takes it REQUIRES — a delivery role ("This parameter is
/// required if the destination type is `cloud-watch-logs`",
/// `CreateFlowLogsRequest$DeliverLogsPermissionArn`) and the destination itself ("If the
/// destination type is `s3`, specify the ARN of an S3 bucket … If the destination type is
/// `kinesis-data-firehose`, specify the ARN of a Kinesis Data Firehose delivery stream",
/// `$LogDestination`). So the member is not absent from a request that needed nothing of it: it
/// is absent from one whose `LogDestinationType` makes it mandatory, which is why the sentence
/// names that type and why the code is [`INVALID_PARAMETER`] rather than [`MISSING_PARAMETER`].
///
/// ONE template for every member of this operation that a destination type requires, so two
/// members cannot word one class two ways.
pub fn flow_log_member_cannot_be_empty_for_destination<E>(
    member: &str,
    log_destination_type: &str,
) -> Scaffolded<E> {
    Scaffolded::service_error(
        INVALID_PARAMETER,
        400,
        format!("{member} can't be empty if LogDestinationType is {log_destination_type}."),
    )
}

/// Refuse a `CreateFlowLogs` that named its destination TWICE — a CloudWatch Logs log group by
/// name and a destination ARN — : HTTP 400 [`INVALID_PARAMETER`], with the sentence a recorded
/// refusal of this class pins: wholly fixed text naming both modelled members, with no part
/// taken from the request.
///
/// "specify the ARN of a CloudWatch Logs log group … Alternatively, use the LogGroupName
/// parameter" (`CreateFlowLogsRequest$LogDestination`): the two members are two ways of naming
/// the ONE destination a flow log publishes to, so a request carrying both has named two
/// destinations for one delivery and is refused rather than served under whichever of them the
/// service picked. Asked before the per-destination-type member rules
/// ([`flow_log_member_unsupported_for_destination`]), because a request that named the
/// destination twice has not told the service which member to read the type's rule against.
pub fn flow_log_destination_named_twice<E>() -> Scaffolded<E> {
    Scaffolded::service_error(
        INVALID_PARAMETER,
        400,
        "Please only provide LogGroupName or only provide LogDestination.",
    )
}

/// The member a request names a CloudWatch Logs log group with (`$LogGroupName`), as the
/// refusals that name the member spell it — the model member's own name.
pub const LOG_GROUP_NAME_MEMBER: &str = "LogGroupName";

/// Refuse a member only ONE destination type takes, carried while another type is in force:
/// HTTP 400 [`INVALID_PARAMETER`], with the sentence recorded for THAT member.
///
/// Each destination type takes its own members: a log group is named only for CloudWatch Logs
/// ("This parameter is valid only if the destination type is `cloud-watch-logs`" —
/// `CreateFlowLogsRequest$LogGroupName`), and the destination options describe the objects an
/// Amazon S3 delivery writes (`DestinationOptionsRequest`: a file format, Hive-compatible
/// prefixes for "flow logs stored in Amazon S3" and per-hour partitioning, all of them
/// properties of the delivered OBJECTS). So a request carrying a member its destination type
/// has no use for is refused rather than served a flow log that would ignore it.
///
/// Two forms, one per recorded member, because each member's rule is read by the delivery path
/// that owns that member and each of those paths words the fault its own way — the same reason
/// [`invalid_flow_log_destination`] is worded per destination type:
///
/// * the member whose refusal states the destination type it REQUIRES — the fixed
///   `LogDestination type must be `, that type, the fixed ` if `, the member and the fixed
///   ` is provided.`, which names nothing the request sent, so the sentence does not vary with
///   the destination type that was actually asked for;
/// * every other member — the member's own name, the fixed
///   ` is not supported when LogDestinationType is `, and the destination type in force, so a
///   request that named none is told the default it got.
pub fn flow_log_member_unsupported_for_destination<E>(
    member: &str,
    required_destination_type: &str,
    log_destination_type: &str,
) -> Scaffolded<E> {
    let message = if member == LOG_GROUP_NAME_MEMBER {
        format!("LogDestination type must be {required_destination_type} if {member} is provided.")
    } else {
        format!("{member} is not supported when LogDestinationType is {log_destination_type}")
    };
    Scaffolded::service_error(INVALID_PARAMETER, 400, message)
}

/// Whether the request's two delivery-role members name CROSS-ACCOUNT delivery without
/// giving it both halves, for the destination type `log_destination_type` in force.
///
/// "The ARN of the IAM role that allows Amazon EC2 to publish flow logs across accounts"
/// (`CreateFlowLogsRequest$DeliverCrossAccountRole`) and "the ARN of the IAM role that allows
/// Amazon EC2 to publish flow logs to the log destination. This parameter is required if the
/// destination type is `cloud-watch-logs`, or if the destination type is
/// `kinesis-data-firehose` and the delivery stream and the resources to monitor are in
/// different accounts" (`$DeliverLogsPermissionArn`): the roles a cross-account delivery needs
/// are a PAIR — one says which role may publish to the destination, the other which role the
/// monitored account is reached through — so a request that names one of them alone asks for a
/// delivery it has given only half the standing for.
///
/// The one destination type whose delivery takes `DeliverLogsPermissionArn` on its own is
/// `cloud-watch-logs`, where that member is mandatory whether or not the delivery crosses
/// accounts ([`super::flow_log_delivery_role_required`]); under every other type the member
/// stands for cross-account delivery alone, so naming it there without the cross-account role
/// is the same half-given request as naming the cross-account role without it.
pub fn flow_log_cross_account_role_is_incomplete(
    log_destination_type: &str,
    deliver_logs_permission_arn: Option<&str>,
    deliver_cross_account_role: Option<&str>,
) -> bool {
    let names_destination_role = deliver_logs_permission_arn.is_some();
    let names_cross_account_role = deliver_cross_account_role.is_some();
    // The destination type that takes the destination role on its own: a request naming only
    // that member under it asks for the same-account delivery that member is required for,
    // rather than half a cross-account one.
    let role_stands_alone = log_destination_type == LOG_DESTINATION_TYPE_CLOUD_WATCH_LOGS;
    match (names_destination_role, names_cross_account_role) {
        (true, false) => !role_stands_alone,
        (false, true) => true,
        _ => false,
    }
}

/// Refuse a `CreateFlowLogs` that named one of the two cross-account delivery roles without
/// the other ([`flow_log_cross_account_role_is_incomplete`]): HTTP 400 [`INVALID_PARAMETER`],
/// with the sentence a recorded refusal of this class pins — wholly fixed text that names both
/// modelled members, with no part taken from the request.
pub fn flow_log_cross_account_role_pair_required<E>() -> Scaffolded<E> {
    Scaffolded::service_error(
        INVALID_PARAMETER,
        400,
        "When providing a role for cross-account delivery, both the DeliverLogsPermissionArn \
         and DeliverCrossAccountRole fields must be set.",
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Each destination type takes its own service's ARNs and nothing else.
    #[test]
    fn a_destination_is_read_against_the_type_the_request_asked_for() {
        const GROUP_ARN: &str = "arn:aws:logs:us-west-2:000000000000:log-group:flow-logs";
        const BUCKET_ARN: &str = "arn:aws:s3:::flow-logs-bucket/vpc/";
        const STREAM_ARN: &str = "arn:aws:firehose:us-west-2:000000000000:deliverystream:flow";
        // (case, destination type, destination, whether it names that type's destination)
        let cases: [(&str, &str, &str, bool); 14] = [
            ("a log group for cloud-watch-logs", LOG_DESTINATION_TYPE_CLOUD_WATCH_LOGS, GROUP_ARN, true),
            ("a bucket for cloud-watch-logs", LOG_DESTINATION_TYPE_CLOUD_WATCH_LOGS, BUCKET_ARN, false),
            ("a stream for cloud-watch-logs", LOG_DESTINATION_TYPE_CLOUD_WATCH_LOGS, STREAM_ARN, false),
            ("a bucket for s3", LOG_DESTINATION_TYPE_S3, BUCKET_ARN, true),
            ("a bucket with no subfolder for s3", LOG_DESTINATION_TYPE_S3, "arn:aws:s3:::flow-logs-bucket", true),
            ("a log group for s3", LOG_DESTINATION_TYPE_S3, GROUP_ARN, false),
            ("a bucket name Amazon S3 could not hold, for s3", LOG_DESTINATION_TYPE_S3, "arn:aws:s3:::NotABucket", false),
            ("a stream for kinesis-data-firehose", LOG_DESTINATION_TYPE_KINESIS_DATA_FIREHOSE, STREAM_ARN, true),
            (
                "a stream whose ARN separates its name with a slash",
                LOG_DESTINATION_TYPE_KINESIS_DATA_FIREHOSE,
                "arn:aws:firehose:us-west-2:000000000000:deliverystream/flow",
                true,
            ),
            ("a bucket for kinesis-data-firehose", LOG_DESTINATION_TYPE_KINESIS_DATA_FIREHOSE, BUCKET_ARN, false),
            (
                "a Firehose ARN naming another resource",
                LOG_DESTINATION_TYPE_KINESIS_DATA_FIREHOSE,
                "arn:aws:firehose:us-west-2:000000000000:destination:flow",
                false,
            ),
            (
                "a delivery stream with no name",
                LOG_DESTINATION_TYPE_KINESIS_DATA_FIREHOSE,
                "arn:aws:firehose:us-west-2:000000000000:deliverystream:",
                false,
            ),
            ("no ARN at all", LOG_DESTINATION_TYPE_S3, "flow-logs-bucket", false),
            ("a group name for cloud-watch-logs", LOG_DESTINATION_TYPE_CLOUD_WATCH_LOGS, "flow-logs", false),
        ];
        for (case, log_destination_type, log_destination, expected) in cases {
            let actual =
                flow_log_destination_names_its_type(log_destination_type, log_destination);
            assert_eq!(
                actual, expected,
                "case {case:?}: expected {expected}, got {actual} for {log_destination:?}"
            );
        }
    }

    /// The refusal of a destination that is not of its type is worded per destination TYPE:
    /// the recorded Kinesis Data Firehose sentence names that service and the modelled member,
    /// every other type's names the type token — whatever the ARN's own shape. A value that is
    /// no ARN at all never reaches this sentence: it is outside the FORM the member takes and
    /// is refused by [`malformed_flow_log_destination`] instead.
    #[test]
    fn the_destination_refusal_is_worded_for_the_destination_type_in_force() {
        // (case, destination type, destination, the sentence that type is refused with)
        let cases: [(&str, &str, &str, &str); 6] = [
            (
                "a bucket under kinesis-data-firehose",
                LOG_DESTINATION_TYPE_KINESIS_DATA_FIREHOSE,
                "arn:aws:s3:::flow-logs-bucket",
                "Invalid Kinesis Data Firehose LogDestination: arn:aws:s3:::flow-logs-bucket",
            ),
            (
                "a log group under kinesis-data-firehose",
                LOG_DESTINATION_TYPE_KINESIS_DATA_FIREHOSE,
                "arn:aws:logs:us-west-2:000000000000:log-group:flow-logs",
                "Invalid Kinesis Data Firehose LogDestination: \
                 arn:aws:logs:us-west-2:000000000000:log-group:flow-logs",
            ),
            (
                "a Firehose ARN naming no delivery stream",
                LOG_DESTINATION_TYPE_KINESIS_DATA_FIREHOSE,
                "arn:aws:firehose:us-west-2:000000000000:destination:flow",
                "Invalid Kinesis Data Firehose LogDestination: \
                 arn:aws:firehose:us-west-2:000000000000:destination:flow",
            ),
            (
                "a bucket under cloud-watch-logs",
                LOG_DESTINATION_TYPE_CLOUD_WATCH_LOGS,
                "arn:aws:s3:::flow-logs-bucket",
                "Invalid cloud-watch-logs destination: arn:aws:s3:::flow-logs-bucket",
            ),
            (
                "a log group under s3",
                LOG_DESTINATION_TYPE_S3,
                "arn:aws:logs:us-west-2:000000000000:log-group:flow-logs",
                "Invalid s3 destination: arn:aws:logs:us-west-2:000000000000:log-group:flow-logs",
            ),
            (
                "a bucket name Amazon S3 could not hold, under s3",
                LOG_DESTINATION_TYPE_S3,
                "arn:aws:s3:::Not_A_Bucket",
                "Invalid s3 destination: arn:aws:s3:::Not_A_Bucket",
            ),
        ];
        for (case, log_destination_type, log_destination, expected) in cases {
            let refusal: Scaffolded<()> =
                invalid_flow_log_destination(log_destination_type, log_destination);
            let crate::scaffolded::Scaffolded::ServiceError(error) = refusal else {
                panic!("case {case:?}: expected a service error refusal");
            };
            assert_eq!(
                error.code, INVALID_PARAMETER,
                "case {case:?}: expected {INVALID_PARAMETER}, got {:?}",
                error.code
            );
            assert_eq!(
                error.status, 400,
                "case {case:?}: expected HTTP 400, got {}",
                error.status
            );
            assert_eq!(
                error.message, expected,
                "case {case:?}: expected the message {expected:?}, got {:?}",
                error.message
            );
        }
    }

    /// A value that is no ARN at all is refused for its FORM, by the request-parameter layer's
    /// clause on the member's own path — one wording whatever destination type is in force, and
    /// whatever the value looks like, with the value echoed as the request wrote it.
    #[test]
    fn a_destination_that_is_no_arn_is_refused_for_its_form() {
        // (case, the value the request sent)
        let cases: [(&str, &str); 5] = [
            ("a bare bucket name", "flow-logs-bucket"),
            ("a log group name", "/aws/vpc/flow-logs"),
            ("a bucket URL", "s3://flow-logs-bucket/vpc/"),
            ("an ARN with no service segment", "arn:aws::::"),
            ("an empty value", ""),
        ];
        for (case, value) in cases {
            let refusal: Scaffolded<()> = malformed_flow_log_destination(value);
            let crate::scaffolded::Scaffolded::ServiceError(error) = refusal else {
                panic!("case {case:?}: expected a service error refusal");
            };
            assert_eq!(
                error.code, INVALID_PARAMETER_VALUE,
                "case {case:?}: expected {INVALID_PARAMETER_VALUE}, got {:?}",
                error.code
            );
            assert_eq!(
                error.status, 400,
                "case {case:?}: expected HTTP 400, got {}",
                error.status
            );
            let expected = format!(
                "1 validation error detected: Value '{value}' at 'logDestination' has an \
                 invalid format"
            );
            assert_eq!(
                error.message, expected,
                "case {case:?}: expected the message {expected:?}, got {:?}",
                error.message
            );
        }
    }

    /// A member the destination type in force REQUIRES and the request left out is refused by
    /// one template, naming that member and that type — the same sentence whichever member it
    /// is, so the delivery role and the destination cannot be worded two ways.
    #[test]
    fn a_member_the_destination_type_requires_is_refused_by_one_template() {
        // (case, member, destination type, the sentence it is refused with)
        let cases: [(&str, &str, &str, &str); 3] = [
            (
                "the destination of an Amazon S3 flow log",
                LOG_DESTINATION_MEMBER,
                LOG_DESTINATION_TYPE_S3,
                "LogDestination can't be empty if LogDestinationType is s3.",
            ),
            (
                "the destination of a Firehose flow log",
                LOG_DESTINATION_MEMBER,
                LOG_DESTINATION_TYPE_KINESIS_DATA_FIREHOSE,
                "LogDestination can't be empty if LogDestinationType is kinesis-data-firehose.",
            ),
            (
                "the delivery role of a CloudWatch Logs flow log",
                DELIVER_LOGS_PERMISSION_ARN_MEMBER,
                LOG_DESTINATION_TYPE_CLOUD_WATCH_LOGS,
                "DeliverLogsPermissionArn can't be empty if LogDestinationType is \
                 cloud-watch-logs.",
            ),
        ];
        for (case, member, log_destination_type, expected) in cases {
            let refusal: Scaffolded<()> =
                flow_log_member_cannot_be_empty_for_destination(member, log_destination_type);
            let crate::scaffolded::Scaffolded::ServiceError(error) = refusal else {
                panic!("case {case:?}: expected a service error refusal");
            };
            assert_eq!(
                error.code, INVALID_PARAMETER,
                "case {case:?}: expected {INVALID_PARAMETER}, got {:?}",
                error.code
            );
            assert_eq!(
                error.message, expected,
                "case {case:?}: expected the message {expected:?}, got {:?}",
                error.message
            );
        }
        // The delivery role's own entry point words the same sentence.
        let role: Scaffolded<()> =
            super::super::flow_log_delivery_role_required(LOG_DESTINATION_TYPE_CLOUD_WATCH_LOGS);
        let crate::scaffolded::Scaffolded::ServiceError(error) = role else {
            panic!("the delivery role refusal: expected a service error");
        };
        assert_eq!(
            error.message,
            "DeliverLogsPermissionArn can't be empty if LogDestinationType is cloud-watch-logs.",
            "the delivery role refusal: got {:?}",
            error.message
        );
    }

    /// The service segment is read by position, and only out of a value that is an ARN.
    #[test]
    fn the_service_segment_is_the_third_part_of_an_arn() {
        // (case, value, the service segment it carries)
        let cases: [(&str, &str, Option<&str>); 5] = [
            ("a log group ARN", "arn:aws:logs:us-west-2:0:log-group:g", Some("logs")),
            ("an Amazon S3 ARN", "arn:aws:s3:::bucket", Some("s3")),
            ("another partition", "arn:aws-us-gov:s3:::bucket", Some("s3")),
            ("no service segment", "arn:aws::::", None),
            ("not an ARN", "logs:us-west-2", None),
        ];
        for (case, value, expected) in cases {
            let actual = arn_service_segment(value);
            assert_eq!(
                actual, expected,
                "case {case:?}: expected {expected:?}, got {actual:?}"
            );
        }
    }
}
