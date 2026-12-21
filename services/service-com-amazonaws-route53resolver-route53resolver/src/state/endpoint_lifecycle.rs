// SPDX-License-Identifier: CC0-1.0

//! What a Resolver endpoint's own configuration and lifecycle state is, apart
//! from the record that holds it: the IP address type it resolves, the protocol
//! sets its direction may answer on, and the sentence each lifecycle step states.
//!
//! These live beside the record rather than in the handlers because every
//! endpoint operation — the create, the read, the listing, the update, the
//! address add and remove and the delete — reports the SAME resolved
//! configuration, so a projection cannot describe one endpoint two ways.

use super::*;

/// The `ResolverEndpointType` values, the model's whole enum
/// (`smithy_query(query="shape",shape="ResolverEndpointType")`, re-exported as
/// [`crate::ops::types::RESOLVER_ENDPOINT_TYPE_VALUES`]).
pub const ENDPOINT_TYPE_IPV4: &str = "IPV4";
pub const ENDPOINT_TYPE_IPV6: &str = "IPV6";
pub const ENDPOINT_TYPE_DUALSTACK: &str = "DUALSTACK";

/// The IP address type an endpoint answers on when the request that created it
/// named none.
///
/// `ResolverEndpointType` is "the Resolver endpoint IP address type" and the
/// member is optional on the create, so the service RESOLVES one for every
/// endpoint: an endpoint that was not asked to resolve over IPv6 answers over
/// IPv4, which is the one type every subnet of a VPC can give an interface an
/// address of. The resolved type is stored on the record, so the create, every
/// later read and the update all report the one the service settled on rather
/// than reporting nothing.
pub const DEFAULT_ENDPOINT_TYPE: &str = ENDPOINT_TYPE_IPV4;

/// `ResolverEndpointDirection` value for an endpoint that "delegates queries to
/// Route 53 private hosted zones from your network", from the model's enum
/// (`smithy_query(query="shape",shape="ResolverEndpointDirection")`); it is one
/// of the INBOUND directions ([`direction_is_inbound`]).
pub const ENDPOINT_DIRECTION_INBOUND_DELEGATION: &str = "INBOUND_DELEGATION";

/// The `StatusMessage` a Resolver endpoint states for the lifecycle step its
/// `ResolverEndpointStatus` names, or `None` for a step Resolver states nothing
/// for.
///
/// `ResolverEndpoint$StatusMessage` is "a detailed description of the status of
/// the Resolver endpoint"
/// (`smithy_query(query="doc",shape="ResolverEndpoint",member="StatusMessage")`),
/// so it is DERIVED from the status the same projection reports — exactly as an
/// endpoint address's sentence is ([`endpoint_ip_address_status_message`]) — and
/// never held beside it, so a response cannot describe one step with another
/// step's sentence.
///
/// The step a PROVISIONING call leaves the endpoint in is stated under the trace
/// clause of that work, as a Resolver rule's step sentence is
/// ([`rule_status_message`]); `trace_root` is the trace id the record carries for
/// it, so every projection of an endpoint whose provisioning is still in flight
/// states the step the same way. The steps where the endpoint merely CHANGES
/// (`UPDATING`) and the settled step state fixed text alone, as the recorded
/// responses for those steps do. Every sentence fits `StatusMessage`
/// (length 0..255).
///
/// Each step's sentence is the one Resolver words for THAT step
/// ([`ENDPOINT_STATUS_MESSAGE_DELETING`] and the constants beside it), not one
/// pattern with the step's verb put into it: the wording is per step, so a step
/// cannot be described by a sentence built to look like its neighbours'.
pub fn endpoint_status_message(status: &str, trace_root: &str) -> Option<String> {
    match status {
        ENDPOINT_STATUS_CREATING => Some(rule_status_message(
            ENDPOINT_STATUS_MESSAGE_CREATING,
            trace_root,
        )),
        ENDPOINT_STATUS_DELETING => Some(rule_status_message(
            ENDPOINT_STATUS_MESSAGE_DELETING,
            trace_root,
        )),
        ENDPOINT_STATUS_OPERATIONAL => Some(ENDPOINT_STATUS_MESSAGE_OPERATIONAL.to_string()),
        ENDPOINT_STATUS_UPDATING => Some(ENDPOINT_STATUS_MESSAGE_UPDATING.to_string()),
        _ => None,
    }
}

/// The sentences a Resolver endpoint states for each step of its lifecycle; see
/// [`endpoint_status_message`].
///
/// The settled step states that the endpoint is in service, and each step with
/// work in flight states the work: Resolver is configuring the endpoint's
/// network interfaces (`CREATING`), associating or disassociating them
/// (`UPDATING`), or taking them down with the endpoint (`DELETING`). The model
/// words none of them, so each is the sentence Resolver itself states for its
/// step — including the delete step's, which names the resource the way the API
/// does rather than the way the steps around it are worded.
pub const ENDPOINT_STATUS_MESSAGE_OPERATIONAL: &str = "This Resolver Endpoint is operational.";
pub const ENDPOINT_STATUS_MESSAGE_CREATING: &str = "Creating the Resolver Endpoint";
pub const ENDPOINT_STATUS_MESSAGE_UPDATING: &str = "Updating the Resolver Endpoint";
pub const ENDPOINT_STATUS_MESSAGE_DELETING: &str = "Deleting ResolverEndpoint.";

/// The Route 53 Resolver service error code reported when a request asks for a
/// `ResolverEndpointType` migration the service does not make.
///
/// Carried for the same reason as [`RSLVR_CODE_ENDPOINT_IP_SUBNET_ID_EMPTY`].
pub const RSLVR_CODE_ENDPOINT_TYPE_MIGRATION: &str = "RSLVR-00511";

/// The Route 53 Resolver service error code reported when a request asks an
/// endpoint to answer on an IP address type a subnet it answers in does not
/// support.
///
/// Carried for the same reason as [`RSLVR_CODE_ENDPOINT_IP_SUBNET_ID_EMPTY`].
pub const RSLVR_CODE_ENDPOINT_TYPE_SUBNET_SUPPORT: &str = "RSLVR-00500";

/// Whether a subnet an endpoint answers in can give its network interface an
/// address of every family `endpoint_type` asks for.
///
/// `ResolverEndpointType` is "the Resolver endpoint IP address type ... applied
/// to all IP addresses", so an endpoint answering over IPv6 needs an IPv6
/// address on each of its interfaces, and an interface takes that out of its own
/// subnet's IPv6 block ([`subnet_ipv6_block`], which is `ipv6_block` here): a
/// subnet with no such block supports no type that asks for one. Every subnet
/// supports IPv4, which is the family a subnet of a VPC always spans.
pub fn subnet_supports_endpoint_type(endpoint_type: &str, ipv6_block: Option<&str>) -> bool {
    if endpoint_type.eq_ignore_ascii_case(ENDPOINT_TYPE_IPV4) {
        return true;
    }
    ipv6_block.is_some()
}

/// The refusal a migration to `endpoint_type` earns when a subnet the endpoint
/// answers in does not support that type, or `None` when every one of them does.
///
/// `supported` and `unsupported` are the endpoint's own subnets split by
/// [`subnet_supports_endpoint_type`], and the service states BOTH lists in the
/// message — what the fault is about is the endpoint's placement as a whole, so
/// a caller is told which of its subnets can take the type and which cannot.
/// Each list is written in the brackets the service writes a list of ids in,
/// and the type is quoted as the request asked for it.
pub fn endpoint_type_subnet_support_refusal(
    endpoint_type: &str,
    supported: &[String],
    unsupported: &[String],
) -> Option<InvalidRequestException> {
    if unsupported.is_empty() {
        return None;
    }
    Some(InvalidRequestException {
        message: Some(rslvr_message(
            RSLVR_CODE_ENDPOINT_TYPE_SUBNET_SUPPORT,
            &format!(
                r#"The subnet, "[{}], [{}]" does not support "{endpoint_type}" resolver endpoint type"#,
                supported.join(", "),
                unsupported.join(", ")
            ),
        )),
    })
}

/// The refusal an update earns for moving an endpoint from IP address type
/// `current` to `requested`, or `None` when that is a migration the service
/// makes.
///
/// Documented on the operation: "You can only update between IPV4 and DUALSTACK,
/// IPV6 endpoint type can't be updated to other type", and on the member:
/// "Updating to IPV6 type isn't currently supported." So the pair of types is
/// what decides it — an endpoint moves between IPv4 and dual-stack in either
/// direction, and stays on the type it already has — and the message states the
/// migrations there are rather than echoing the request.
pub fn endpoint_type_migration_refusal(
    current: &str,
    requested: &str,
) -> Option<InvalidRequestException> {
    let migrates = requested.eq_ignore_ascii_case(current)
        || (!requested.eq_ignore_ascii_case(ENDPOINT_TYPE_IPV6)
            && !current.eq_ignore_ascii_case(ENDPOINT_TYPE_IPV6));
    (!migrates).then(|| InvalidRequestException {
        message: Some(rslvr_message(
            RSLVR_CODE_ENDPOINT_TYPE_MIGRATION,
            &format!(
                "Only migration of endpoint type {ENDPOINT_TYPE_IPV4} to endpoint type \
                 {ENDPOINT_TYPE_DUALSTACK} or {ENDPOINT_TYPE_DUALSTACK} to {ENDPOINT_TYPE_IPV4} \
                 is supported"
            ),
        )),
    })
}

/// The Route 53 Resolver service error code reported when a request asks an
/// inbound endpoint to swap the one protocol it answers on for another.
///
/// Carried for the same reason as [`RSLVR_CODE_ENDPOINT_IP_SUBNET_ID_EMPTY`]:
/// the HTTP status (400 for every modelled Resolver error) and the exception
/// shape name together still do not say which Resolver fault occurred.
pub const RSLVR_CODE_ENDPOINT_PROTOCOL_SWAP: &str = "RSLVR-00518";

/// The refusal an update earns for swapping the ONE protocol an inbound
/// endpoint answers on for another, or `None` when the change is not that swap.
///
/// Documented on `Protocols`: "You can't change the protocol of an inbound
/// endpoint directly from only Do53 to only DoH, or DoH-FIPS. This is to prevent
/// a sudden disruption to incoming traffic that relies on Do53. To change the
/// protocol from Do53 to DoH, or DoH-FIPS, you must first enable both Do53 and
/// DoH, or Do53 and DoH-FIPS, to make sure that all incoming traffic has
/// transferred to using the DoH protocol, or DoH-FIPS, and then remove the
/// Do53." So the refusal is earned by the endpoint standing on one protocol and
/// the request naming a single different one, whichever pair that is — the
/// service states both of them in the message, in the lower case it writes a
/// protocol in there, and tells the caller to add the new one before removing
/// the old.
pub fn endpoint_protocol_swap_refusal(
    direction: &str,
    current: &[String],
    requested: &[String],
) -> Option<InvalidRequestException> {
    if !direction_is_inbound(direction) {
        return None;
    }
    let [from] = current else { return None };
    let [to] = requested else { return None };
    if from.eq_ignore_ascii_case(to) || !from.eq_ignore_ascii_case(DEFAULT_PROTOCOL) {
        return None;
    }
    let (from, to) = (from.to_lowercase(), to.to_lowercase());
    Some(InvalidRequestException {
        message: Some(rslvr_message_sentences(
            RSLVR_CODE_ENDPOINT_PROTOCOL_SWAP,
            &[
                &format!(
                    r#"Cannot swap from "{from}" to "{to}", as it might impact existing "{from}" traffic"#
                ),
                &format!(r#"Must add "{to}" protocol first and then remove "{from}""#),
            ],
        )),
    })
}

/// Whether `direction` is one of the INBOUND directions: an endpoint that
/// "allows DNS queries to your VPC from your network", whether it answers them
/// itself or delegates them
/// (`smithy_query(query="shape",shape="ResolverEndpointDirection")`).
///
/// It is what decides which of the endpoint's direction-specific members a
/// response carries: `Dns64Enabled` is "whether DNS64 is enabled for the inbound
/// Resolver endpoint", while `Ipv6InternetAccessEnabled` and
/// `TargetNameServerMetricsEnabled` describe an outbound one — the latter
/// explicitly "not supported for inbound Resolver endpoints".
pub fn direction_is_inbound(direction: &str) -> bool {
    direction.eq_ignore_ascii_case(DIRECTION_INBOUND)
        || direction.eq_ignore_ascii_case(ENDPOINT_DIRECTION_INBOUND_DELEGATION)
}

/// Whether `direction` is the OUTBOUND direction; see [`direction_is_inbound`].
pub fn direction_is_outbound(direction: &str) -> bool {
    direction.eq_ignore_ascii_case(ENDPOINT_DIRECTION_OUTBOUND)
}

/// The Route 53 Resolver service error code reported when a request asks one
/// endpoint to answer on both DoH and DoH-FIPS.
///
/// Carried for the same reason as [`RSLVR_CODE_ENDPOINT_IP_SUBNET_ID_EMPTY`].
pub const RSLVR_CODE_ENDPOINT_PROTOCOLS_DOH_AND_DOH_FIPS: &str = "RSLVR-00428";

/// The refusal an endpoint write earns for asking the endpoint to answer DNS
/// queries on both DoH and DoH-FIPS, or `None` when it names at most one of them.
///
/// `Protocols`' documented catalog pairs `Do53` with one of the two —
/// "Do53 and DoH in combination. Do53 and DoH-FIPS in combination. Do53 alone.
/// DoH alone. DoH-FIPS alone"
/// (`smithy_query(query="doc",shape="CreateResolverEndpointRequest",member="Protocols")`)
/// — and never one with the other, which is the combination the service states
/// this fault for. The sentence is ENTIRELY fixed text under the service error
/// code for the fault: the protocols it is about are the two it names, so
/// nothing of the request is echoed. The order the request wrote them in does
/// not decide the answer.
pub fn endpoint_protocol_pair_refusal(requested: &[String]) -> Option<InvalidParameterException> {
    let names = |protocol: &str| requested.iter().any(|named| named.eq_ignore_ascii_case(protocol));
    (names(PROTOCOL_DOH) && names(PROTOCOL_DOH_FIPS)).then(|| InvalidParameterException {
        message: rslvr_message(
            RSLVR_CODE_ENDPOINT_PROTOCOLS_DOH_AND_DOH_FIPS,
            "Resolver Endpoint cannot have both DoH and DoH FIPS protocols",
        ),
        field_name: None,
    })
}

/// The `Protocol` values an endpoint answers DNS queries over HTTPS on, out of
/// the model's enum (`smithy_query(query="shape",shape="Protocol")`, re-exported
/// as [`crate::ops::types::PROTOCOL_VALUES`]); the third is
/// [`DEFAULT_PROTOCOL`], DNS over port 53.
pub const PROTOCOL_DOH: &str = "DoH";
pub const PROTOCOL_DOH_FIPS: &str = "DoH-FIPS";

/// The Route 53 Resolver service error code reported when a create names an
/// Outpost without the instance type the Resolver endpoint on it runs on.
///
/// Carried for the same reason as
/// [`RSLVR_CODE_ENDPOINT_PROTOCOLS_DOH_AND_DOH_FIPS`].
pub const RSLVR_CODE_OUTPOST_INSTANCE_TYPE_REQUIRED: &str = "RSLVR-00421";

/// The `InvalidRequestException` `CreateResolverEndpoint` answers for a request
/// that names an `OutpostArn` and no `PreferredInstanceType`.
///
/// "If you specify this, you must also specify a value for the
/// PreferredInstanceType": the sentence states that requirement, behind the
/// service error code for the fault
/// ([`RSLVR_CODE_OUTPOST_INSTANCE_TYPE_REQUIRED`]), and echoes nothing of the
/// request — the Outpost it named is not reported back. Rendered here rather than
/// through [`rslvr_message`] because that formatter terminates its sentence with
/// a period and this body carries none, the same reason
/// [`invalid_resolver_rule_policy`] is written out.
pub fn outpost_instance_type_required() -> InvalidRequestException {
    InvalidRequestException {
        message: Some(format!(
            "[{RSLVR_CODE_OUTPOST_INSTANCE_TYPE_REQUIRED}] PreferredInstanceType must be \
             provided if Outpost Arn is provided"
        )),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `ResolverEndpoint$StatusMessage`'s modelled maximum length, from the
    /// member's `length` trait (0..255)
    /// (`smithy_query(query="shape",shape="ResolverEndpoint")`).
    const STATUS_MESSAGE_MAX: usize = 255;

    /// A trace id of X-Ray's own form, standing in for the one a create's
    /// request carried.
    const TRACE: &str = "1-67000000-0123456789abcdef01234567";

    /// What Route 53 Resolver states for each step of an endpoint's lifecycle:
    /// the step, the WHOLE sentence it states, and whether that sentence is
    /// opened by the trace clause of the request that reached the step.
    ///
    /// Written out here rather than read off the crate's own constants, because
    /// the wording per step is what this table pins: the model words none of it
    /// (`smithy_query(query="doc",shape="ResolverEndpoint",member="StatusMessage")`
    /// is only "a detailed description of the status of the Resolver endpoint"),
    /// and Resolver's sentence for a step is not the neighbouring steps' sentence
    /// with another verb in it — the delete step names the resource as the API
    /// names it and closes with a period, while the create and update steps name
    /// it in words and close with none.
    const STATED_PER_STEP: &[(&str, &str, bool)] = &[
        (ENDPOINT_STATUS_CREATING, "Creating the Resolver Endpoint", true),
        (ENDPOINT_STATUS_DELETING, "Deleting ResolverEndpoint.", true),
        (ENDPOINT_STATUS_UPDATING, "Updating the Resolver Endpoint", false),
        (
            ENDPOINT_STATUS_OPERATIONAL,
            "This Resolver Endpoint is operational.",
            false,
        ),
    ];

    /// What the step `status` states, out of [`STATED_PER_STEP`].
    fn stated_for(status: &str) -> Option<(&'static str, bool)> {
        STATED_PER_STEP
            .iter()
            .find(|(step, _, _)| *step == status)
            .map(|(_, sentence, traced)| (*sentence, *traced))
    }

    /// Across the model's WHOLE `ResolverEndpointStatus` enum
    /// (`smithy_query(query="shape",shape="ResolverEndpointStatus")`, re-exported
    /// as `crate::ops::types::RESOLVER_ENDPOINT_STATUS_VALUES`), every step
    /// states the sentence Resolver words for THAT step, and only the steps
    /// whose provisioning a call put in flight state it under the trace clause
    /// of that request.
    #[test]
    fn every_step_states_the_sentence_resolver_words_for_it() {
        for status in crate::ops::types::RESOLVER_ENDPOINT_STATUS_VALUES {
            let stated = endpoint_status_message(status, TRACE);
            let Some((sentence, traced)) = stated_for(status) else {
                assert!(
                    stated.is_none(),
                    "case {status:?}: a step this emulator never reaches states nothing, \
                     got {stated:?}"
                );
                continue;
            };
            let message = stated.unwrap_or_else(|| {
                panic!("case {status:?}: expected the sentence {sentence:?}, got nothing")
            });
            let expected = if traced {
                format!("[Trace id: {TRACE}] {sentence}")
            } else {
                sentence.to_string()
            };
            assert_eq!(
                message, expected,
                "case {status:?}: expected {expected:?}, got {message:?}"
            );
            assert!(
                message.len() <= STATUS_MESSAGE_MAX,
                "case {status:?}: StatusMessage must satisfy its modelled length \
                 0..{STATUS_MESSAGE_MAX}, got {message:?}"
            );
        }
    }

    /// The sentence a step states does not change with the trace a request
    /// carries, bar the clause a provisioning step opens with: the steps that
    /// merely change or have settled are the same text whatever trace is passed
    /// in.
    #[test]
    fn a_settled_or_changing_step_is_the_same_sentence_under_any_trace() {
        for status in crate::ops::types::RESOLVER_ENDPOINT_STATUS_VALUES {
            if stated_for(status).is_some_and(|(_, traced)| traced) {
                continue;
            }
            let under_a_trace = endpoint_status_message(status, TRACE);
            let under_another =
                endpoint_status_message(status, "1-67ffffff-fedcba9876543210fedcba98");
            let under_none = endpoint_status_message(status, "");
            assert_eq!(
                under_a_trace, under_another,
                "case {status:?}: the sentence must not vary with the request's trace, \
                 got {under_a_trace:?} and {under_another:?}"
            );
            assert_eq!(
                under_a_trace, under_none,
                "case {status:?}: the sentence must not vary with the request's trace, \
                 got {under_a_trace:?} and {under_none:?}"
            );
        }
    }
}
