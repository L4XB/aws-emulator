// SPDX-License-Identifier: CC0-1.0

//! The COLLECTION a constraint clause of this service quotes, read off the request it refused.
//!
//! # The rule
//!
//! A constraint clause states the value that broke the constraint as the request carried it. A
//! list's and a map's `@length` is checked ON the member, before the framework's validating
//! walk descends into the elements, so the only rendering that walk has for the rejected value
//! is a SUMMARY of its size — `<n> items`, `<n> entries` — which is wire text no service emits
//! (`vendor/smithy-schema-server/src/constraints.rs`). The collection itself is still in the
//! request, so a clause stated at a collection member quotes it element for element: a list as
//! `[<element>, …]`, with a structure element printed over every member the printing layer prints
//! it with (an unset one as `null`) and a floating-point member written the way a service prints
//! one (`10.0`, never `10`).
//!
//! Nothing here renders any of that: the collecting walk, the renderings and every bound on
//! what one clause may quote are `service_common::validation`'s, which runs the protocol's own
//! deserializer and the framework's own `constraints::validate`, so this layer cannot find a
//! different collection from the walk that refused the request.
//!
//! # Why it is read here
//!
//! `Service::override_refusal` — where this service's words are composed
//! ([`super::refusal_wording`]) — is handed the violations ALONE, never the request they were
//! found in. The seam that has the request is the operation wrapper
//! (`service_common::restated_refusal`), which reads the collections before the framework's
//! walk begins and puts them in scope for the wording to read back.
//!
//! # Which operations are read
//!
//! Reading a request's collections reads its body a second time, so it is asked only where a
//! clause could quote one: an operation the QUOTING front door fronts
//! ([`super::refusal_envelope`] — the only door whose clause states a value at all) whose input
//! declares a BOUNDED collection member, which is the only member a collection clause can be
//! stated at. Every other operation is answered with nothing and pays nothing;
//! [`COLLECTION_MEMBERS`] names why each operation is on the list.

use std::collections::HashMap;

use aws_smithy_runtime_api::http::Request as RtRequest;
use smithy_server_runtime::{Operation, ServerHttpProtocol};

/// The longest value one clause of this service quotes a member's own text with, read off the
/// largest `@length` maximum this model declares for a member a clause can quote:
/// `FirmwareUpdateImage` and `QueryString` (`smithy_query(query="operation",
/// operation="CreateFuotaTask")`, `smithy_query(query="operation",
/// operation="StartBulkAssociateWirelessDeviceWithMulticastGroup")` — `@length` 1..4096 and
/// 0..4096).
const LARGEST_QUOTED_LENGTH: usize = 4096;

/// The largest single value one clause of this service quotes.
///
/// A clause states the value that broke the constraint as the request carried it, and a value
/// that BREAKS a declared maximum is longer than that maximum — so a ceiling able to quote the
/// refusal of this model's largest quoted member sits above [`LARGEST_QUOTED_LENGTH`]. Twice
/// it, so a value some way past that bound is still quoted whole while one clause can never
/// carry request-sized content, which keeps this a MODEL constant rather than a request-sized
/// one. Past it the framework's own bounded rendering stands, the fail-safe direction.
const MAX_QUOTED_VALUE: usize = 2 * LARGEST_QUOTED_LENGTH;

/// How many member POSITIONS the collection walk may visit and record for one refused request.
///
/// A collection renders into a clause only when every one of its elements was walked, and the
/// shared walk visits a bounded count of them — sized for the members most models declare,
/// which this model's cell-tower lists are past (`CellTowers.Lte` admits 16 elements of a
/// 10-member structure, each carrying a 32-element list of its own:
/// `smithy_query(query="shape", shape="CellTowers,LteObj")`). Stated from
/// [`MAX_QUOTED_VALUE`]: every position a collection renders from contributes at least one byte
/// to that rendering, so no collection a clause of this service can quote needs more positions
/// than the bytes that clause may carry. Past it the framework's own count summary stands.
const MAX_WALKED_POSITIONS: usize = MAX_QUOTED_VALUE;

/// Why each operation below is read — the bounded collection member its input declares, which
/// is the member a collection clause of that operation can be stated at.
///
/// Reference data, asserted against the reading below so neither can grow without the other:
/// `CreateMulticastGroup` and `UpdateMulticastGroup` carry the multicast group's participating
/// gateways (`smithy_query(query="shape", shape="ParticipatingGatewaysMulticast")` — `@length`
/// 0..20), the two bulk-association starts and the two creates carry the resource's tags
/// (`smithy_query(query="shape", shape="TagList")` — `@length` 0..200), and
/// `GetPositionEstimate` carries the radio measurements a position is solved from
/// (`smithy_query(query="shape", shape="CellTowers")`, `shape="Gnss"`,
/// `shape="GetPositionEstimateRequest"`).
pub const COLLECTION_MEMBERS: &[(&str, &str)] = &[
    ("CreateMulticastGroup", "loRaWAN.participatingGateways.gatewayList"),
    ("UpdateMulticastGroup", "loRaWAN.participatingGateways.gatewayList"),
    ("CreateFuotaTask", "tags"),
    ("StartBulkAssociateWirelessDeviceWithMulticastGroup", "tags"),
    ("StartBulkDisassociateWirelessDeviceFromMulticastGroup", "tags"),
    ("GetPositionEstimate", "cellTowers.lte"),
];

/// The members a shape is PRINTED with inside the value a clause quotes, for the shapes this
/// service's refusals print with a member the public model does not declare.
///
/// The validating layer in front of this service prints its OWN request type rather than the
/// published shape, and for the LTE cell that type carries one measurement-report member more
/// than the model declares (`smithy_query(query="shape", shape="LteObj")` declares `Mcc`, `Mnc`,
/// `EutranCid`, `Tac`, `LteLocalId`, `LteTimingAdvance`, `Rsrp`, `Rsrq`, `NrCapable` and
/// `LteNmr`, in that order): the new-radio report beside the LTE one, which no request can set
/// and which therefore always prints unset. The list and its order are fixed text of that
/// layer's printing, so they are stated here rather than derived from any request, and a shape
/// not named here prints over the members its own schema declares.
const PRINTED_MEMBERS: service_common::validation::PrintedMembers = &[(
    "LteObj",
    &[
        "mcc",
        "mnc",
        "eutranCid",
        "tac",
        "lteLocalId",
        "lteTimingAdvance",
        "rsrp",
        "rsrq",
        "nrCapable",
        "lteNmr",
        "nrNmr",
    ],
)];

/// The collections `req` carried, rendered as a clause quotes one and keyed by the member path
/// the validating walk reports each at — the reading
/// `service_common::restated_refusal::RestatedRefusalOperation::reading_collections` asks for.
///
/// Empty for every operation [`COLLECTION_MEMBERS`] does not name, so a request that could
/// carry no collection clause is read once and not twice.
#[must_use]
pub fn submitted_collections(
    operation: &str,
    protocol: &dyn ServerHttpProtocol,
    req: &RtRequest,
) -> HashMap<String, String> {
    match operation {
        "CreateMulticastGroup" => {
            collections::<crate::ops::create_multicast_group::CreateMulticastGroup<()>>(
                protocol, req,
            )
        }
        "UpdateMulticastGroup" => {
            collections::<crate::ops::update_multicast_group::UpdateMulticastGroup<()>>(
                protocol, req,
            )
        }
        "CreateFuotaTask" => {
            collections::<crate::ops::create_fuota_task::CreateFuotaTask<()>>(protocol, req)
        }
        "StartBulkAssociateWirelessDeviceWithMulticastGroup" => collections::<
            crate::ops::start_bulk_associate_wireless_device_with_multicast_group::StartBulkAssociateWirelessDeviceWithMulticastGroup<()>,
        >(protocol, req),
        "StartBulkDisassociateWirelessDeviceFromMulticastGroup" => collections::<
            crate::ops::start_bulk_disassociate_wireless_device_from_multicast_group::StartBulkDisassociateWirelessDeviceFromMulticastGroup<()>,
        >(protocol, req),
        "GetPositionEstimate" => {
            collections::<crate::ops::get_position_estimate::GetPositionEstimate<()>>(protocol, req)
        }
        _ => HashMap::new(),
    }
}

/// The one reading every arm above performs, for the operation whose input schema `Op` names.
///
/// The renderings this service states, and all it states: a STRUCTURE printed over every member
/// the printing layer prints it with — every member its shape declares, with an unset one as
/// `null`, and for a shape [`PRINTED_MEMBERS`] names that layer's own member list — an INSTANT in
/// the modelled wire form the framework's own walk states, and a FLOATING-POINT member written
/// the way a service prints one — the three choices the shared walk cannot make for a caller,
/// because a clause quoting a collection of structures quotes their members. Everything else is
/// that walk's.
fn collections<Op: Operation>(
    protocol: &dyn ServerHttpProtocol,
    req: &RtRequest,
) -> HashMap<String, String> {
    let (_, rendered, _) =
        service_common::validation::refusing_violations_with_rendered_collections_and_echoes_up_to::<
            Op,
        >(
            protocol,
            req,
            MAX_WALKED_POSITIONS,
            MAX_QUOTED_VALUE,
            service_common::validation::PrintedStructures::MembersPrinted(PRINTED_MEMBERS),
            service_common::validation::modelled_instant,
            service_common::validation_message::float_value_text,
        );
    rendered
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: a collection is read for exactly the operations [`COLLECTION_MEMBERS`] names, so
    /// the table that says WHY an operation is read cannot drift from the reading that does it.
    #[test]
    fn every_named_operation_is_read_and_no_other_is() {
        for (operation, member) in COLLECTION_MEMBERS {
            assert!(
                !member.is_empty(),
                "case {operation:?}: the table must name the bounded member that earns the read"
            );
        }
        // (case, an operation the quoting front door fronts that declares no bounded
        // collection member)
        let unread = [
            "GetMulticastGroup",
            "DeleteMulticastGroup",
            "StartMulticastGroupSession",
            "SendDataToMulticastGroup",
            "ListMulticastGroups",
            "GetFuotaTask",
            "StartFuotaTask",
            "UpdateFuotaTask",
        ];
        for operation in unread {
            assert!(
                !COLLECTION_MEMBERS
                    .iter()
                    .any(|(named, _)| *named == operation),
                "case {operation:?}: an operation declaring no bounded collection is not read"
            );
        }
    }

    /// RULE: a shape's printed member list is the members its own schema declares, in
    /// declaration order and in the spelling a clause states a member in, followed by whatever
    /// the printing layer's own request type carries beyond them — so the table cannot drift
    /// from the model as the model gains or renames a member.
    #[test]
    fn a_printed_member_list_extends_the_shapes_declared_members() {
        // (case, the shape's schema, how many members the printing layer carries beyond the
        // ones the model declares)
        let rows: &[(&str, &::aws_smithy_schema::Schema, usize)] = &[(
            "LteObj",
            &crate::ops::types::LteObj::SCHEMA,
            // The new-radio measurement report beside the LTE one, which no request can set.
            1,
        )];

        for (case, schema, beyond) in rows {
            let printed = PRINTED_MEMBERS
                .iter()
                .find(|(shape, _)| shape == case)
                .map(|(_, members)| *members)
                .unwrap_or_else(|| panic!("case {case:?}: the table must name this shape"));
            let declared: Vec<String> = schema
                .members()
                .iter()
                .filter_map(|member| member.member_name())
                .map(::aws_smithy_schema_server::constraints::path::member)
                .collect();
            assert_eq!(
                printed.len(),
                declared.len() + beyond,
                "case {case:?}: expected {} declared member(s) plus {beyond} more, got \
                 {printed:?}",
                declared.len()
            );
            assert_eq!(
                printed[..declared.len()],
                declared[..],
                "case {case:?}: expected the declared members first, in declaration order, \
                 got {printed:?}"
            );
        }
    }
}
