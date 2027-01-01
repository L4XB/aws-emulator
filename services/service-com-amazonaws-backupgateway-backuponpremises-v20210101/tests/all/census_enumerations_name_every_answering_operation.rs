// SPDX-License-Identifier: CC0-1.0

//! Tests for ONE rule about the per-operation contracts that ENUMERATE, by name, the other
//! operations of this service giving a refusal this service composes in one shared place.
//!
//! The rule under test: where an operation's own contract spells out which other operations
//! answer such a refusal, that enumeration is exactly the set of operations whose handlers
//! can answer it — every one of them, and none that answers something else — because the
//! enumeration is what a maintainer is pointed at to learn the census of the condition, and
//! a contract that names three of nine tells the next handler the wrong thing about the
//! service. A contract may instead make no enumeration and defer to the shared source that
//! states the scope, which several of this crate's contracts do; what it may not do is
//! enumerate a subset, or name an operation that answers a different refusal for the same
//! ARN.
//!
//! The span is the whole class, derived from the crate's own source rather than from a list
//! kept by hand: every operation file of this service, crossed with every sentence of its
//! contract, crossed with every refusal of the family whose code names WHICH resource this
//! service looked for and missed. Both sides of each assertion are read off the crate — the
//! enumeration off the contract, the census off the handlers — so an operation that starts
//! or stops answering one of these refusals fails here until the contracts that enumerate it
//! are brought along.
//!
//! The sibling `census_scope_claims_match_the_shared_refusal` suite holds what a contract
//! claims about the SCOPE of such a refusal; this one holds the operations it NAMES. The
//! sibling `a_resolved_hypervisor_is_not_always_the_subject` suite drives every operation
//! that resolves a hypervisor ARN; the wire test here drives one operation of each side of
//! two censuses, so what the contracts enumerate and what the service answers are pinned to
//! each other.
//!
//! Every wire case drives a real `POST /` awsJson1_0 request through the `MultiServiceRouter`
//! — the harness of `gateway_lifecycle` — so what is asserted is the wire behaviour.

use std::collections::BTreeSet;

use serde_json::{json, Value};

use service_com_amazonaws_backupgateway_backuponpremises_v20210101 as backup_gateway;

use backup_gateway::state::{MissingResource, GATEWAY_NOT_FOUND, HYPERVISOR_NOT_FOUND};

use crate::census_names_the_code_each_answer_carries::{
    error_codes, handler_code, kinds_the_handler_can_miss,
};
use crate::census_scope_claims_match_the_shared_refusal::{contract_of, sentences};
use crate::error_census_states_what_the_handler_answers::operation_sources;
use crate::gateway_lifecycle::{build_engine, build_router, call, create, never_created_arn, Reply};
use crate::gateway_server_association::{arn_of, import};
use crate::hypervisor_property_mappings::{expected_mappings, mapping};
use crate::metadata_sync_over_the_wire::role_arn;

/// The refusals this rule is about: the family whose `ErrorCode` names WHICH resource this
/// service looked for and missed, composed in one place ([`MissingResource`]), each paired
/// with the constant `src/state.rs` declares it as — a contract restating the census of one
/// of them may name either spelling.
fn missing_resource_codes() -> Vec<(&'static str, &'static str)> {
    let catalog = error_codes();
    [
        MissingResource::Gateway,
        MissingResource::Hypervisor,
        MissingResource::VirtualMachine,
        MissingResource::PropertyMappings,
    ]
    .into_iter()
    .map(|kind| {
        let code = kind.error_code();
        let constant = catalog
            .iter()
            .find(|(_, value)| *value == code)
            .unwrap_or_else(|| panic!("case {code:?}: it must be a code of the catalog"))
            .0;
        (constant, code)
    })
    .collect()
}

/// The refusals of that family one sentence names, by the constant the crate reads the code
/// off or by the value the wire carries.
fn codes_named_in(sentence: &str) -> BTreeSet<&'static str> {
    missing_resource_codes()
        .into_iter()
        .filter(|(constant, value)| sentence.contains(constant) || sentence.contains(value))
        .map(|(_, value)| value)
        .collect()
}

/// The operations one sentence ENUMERATES by name: the backticked module names it spells out
/// (`` `get_hypervisor` ``), kept only where this service really has an operation file of
/// that name — so a backticked identifier that is not an operation of this crate (a member,
/// a shape, a generated item) is no enumeration.
fn operations_enumerated_in(sentence: &str, sources: &BTreeSet<String>) -> BTreeSet<String> {
    sentence
        .split('`')
        .skip(1)
        .step_by(2)
        .map(|quoted| format!("{quoted}.rs"))
        .filter(|name| sources.contains(name))
        .collect()
}

/// Which operations of this service can answer the refusal `code`, read off the handlers
/// themselves: the kind a handler names outright, and — for the operations whose one member
/// takes ANY resource this service holds — every kind that member accepts.
fn operations_answering(code: &str) -> BTreeSet<String> {
    operation_sources()
        .into_iter()
        .filter(|source| kinds_the_handler_can_miss(&handler_code(source)).contains(code))
        .collect()
}

/// The census one contract enumerates for `code`: the operations the sentence of its own
/// contract that is about that refusal names. Empty where it enumerates none and defers to
/// the shared source instead.
fn enumeration_in(source: &str, code: &str) -> BTreeSet<String> {
    let sources: BTreeSet<String> = operation_sources().into_iter().collect();
    let contract = contract_of(source);
    let mut named = BTreeSet::new();
    for sentence in sentences(&contract) {
        if codes_named_in(sentence).contains(code) {
            named.extend(operations_enumerated_in(sentence, &sources));
        }
    }
    named
}

/// RULE: every enumeration a contract of this service makes of the operations answering a
/// missing-resource refusal is the census the handlers really have, minus the operation whose
/// contract it is — the enumeration says "every OTHER operation".
///
/// The span is every operation file crossed with every sentence of its contract crossed with
/// every refusal of the family, so an enumeration anywhere in any contract is held to the
/// census and not only the entry this rule was filed against.
#[test]
fn every_enumeration_of_a_shared_refusal_is_the_census_the_handlers_have() {
    let sources: BTreeSet<String> = operation_sources().into_iter().collect();
    assert!(
        sources.len() > 1,
        "case the operations directory: every operation file must be read, got {sources:?}"
    );

    let mut checked: BTreeSet<(String, &'static str)> = BTreeSet::new();
    for source in &sources {
        let contract = contract_of(source);
        for sentence in sentences(&contract) {
            let enumerated = operations_enumerated_in(sentence, &sources);
            if enumerated.is_empty() {
                continue;
            }
            let codes = codes_named_in(sentence);
            if codes.is_empty() {
                // The sentence names operations about something other than this family of
                // refusals, which this rule says nothing about.
                continue;
            }
            assert_eq!(
                codes.len(),
                1,
                "case {source:?}: a sentence enumerating the operations that answer a \
                 missing-resource refusal must be about ONE of them, got {codes:?} in \
                 {sentence:?}"
            );
            let code = *codes
                .iter()
                .next()
                .expect("a set of one holds an element");
            let mut census = operations_answering(code);
            assert!(
                census.contains(source.as_str()),
                "case {source:?} / {code}: a contract enumerating the OTHER operations that \
                 answer this refusal must answer it itself, got {census:?}"
            );
            census.remove(source.as_str());
            assert_eq!(
                enumerated, census,
                "case {source:?} / {code}: its contract enumerates the other operations that \
                 answer this refusal, so the enumeration must be the census the handlers have \
                 ({census:?}), got {enumerated:?}"
            );
            checked.insert((source.clone(), code));
        }
    }

    // The detection is live: these two contracts enumerate the census of a shared refusal, so
    // a change that stopped finding an enumeration at all cannot pass this test by checking
    // nothing.
    for expected in [
        ("test_hypervisor_configuration.rs", HYPERVISOR_NOT_FOUND),
        ("put_maintenance_start_time.rs", GATEWAY_NOT_FOUND),
    ] {
        assert!(
            checked.contains(&(expected.0.to_string(), expected.1)),
            "case the operations directory: the contract of {} must have been read as \
             enumerating the census of {}, got {checked:?}",
            expected.0,
            expected.1
        );
    }
}

/// One request that carries an ARN of this endpoint naming no record, and the census whose
/// enumeration predicts what it is answered with.
struct Row {
    /// What the ARN the request carries names nothing of.
    case: String,
    /// The operation, as `X-Amz-Target` names it.
    operation: &'static str,
    /// The ONE file that operation is implemented in — the name an enumeration spells.
    source: &'static str,
    /// The contract whose enumeration this row is held against, and the refusal it
    /// enumerates.
    census_of: &'static str,
    code: &'static str,
    body: Value,
}

/// Whether one answer is the shared missing-resource refusal carrying `code`.
fn answered(reply: &Reply, code: &str) -> bool {
    reply.code.as_deref() == Some("ResourceNotFoundException")
        && reply.str_at("/ErrorCode") == Some(code)
}

/// RULE (text against wire): an operation an enumeration NAMES answers that refusal for an
/// ARN of this endpoint naming no record, and an operation it leaves out answers something
/// else — so the corrected enumerations are the service's behaviour and not merely consistent
/// prose.
///
/// The rows span both censuses this crate enumerates and both sides of each: the operations
/// the stale enumerations omitted, the one they named that answers the request refusal
/// instead, and one operation that resolves the ARN for something else entirely.
#[tokio::test]
async fn each_side_of_an_enumeration_answers_what_it_predicts() {
    let engine = build_engine();
    let router = build_router(&engine);

    // A gateway and a hypervisor this store really holds, so a request carrying a second ARN
    // beside the one naming nothing is never refused for that other end; and the record the
    // tagging rows do not name, so no answer below is an accident of an empty store.
    let live_gateway = create(&router, "gw-enumeration-census").await;
    let live_server = import(&router, "hv-enumeration-census", "198.51.100.91").await;

    // ARNs of this endpoint, well inside the modelled patterns, that name no record at all.
    let no_hypervisor = arn_of("hypervisor", "hype-7a7a7a7a");
    let no_gateway = never_created_arn();

    const HYPERVISOR_CENSUS: &str = "test_hypervisor_configuration.rs";
    const GATEWAY_CENSUS: &str = "put_maintenance_start_time.rs";

    let hypervisor_row = |operation: &'static str, source: &'static str, body: Value| Row {
        case: format!("a hypervisor ARN naming no record, carried by {operation}"),
        operation,
        source,
        census_of: HYPERVISOR_CENSUS,
        code: HYPERVISOR_NOT_FOUND,
        body,
    };
    let gateway_row = |operation: &'static str, source: &'static str, body: Value| Row {
        case: format!("a gateway ARN naming no record, carried by {operation}"),
        operation,
        source,
        census_of: GATEWAY_CENSUS,
        code: GATEWAY_NOT_FOUND,
        body,
    };

    let rows = vec![
        // The hypervisor census: the record is the subject of each of these, so each answers
        // the missing hypervisor …
        hypervisor_row(
            "GetHypervisor",
            "get_hypervisor.rs",
            json!({ "HypervisorArn": no_hypervisor }),
        ),
        hypervisor_row(
            "GetHypervisorPropertyMappings",
            "get_hypervisor_property_mappings.rs",
            json!({ "HypervisorArn": no_hypervisor }),
        ),
        hypervisor_row(
            "PutHypervisorPropertyMappings",
            "put_hypervisor_property_mappings.rs",
            json!({
                "HypervisorArn": no_hypervisor,
                "IamRoleArn": role_arn("aws", "backup-gateway-enumeration"),
                "VmwareToAwsTagMappings": expected_mappings(&[mapping(
                    "department",
                    "finance",
                    "Department",
                    "Finance",
                )]),
            }),
        ),
        hypervisor_row(
            "AssociateGatewayToServer",
            "associate_gateway_to_server.rs",
            json!({ "GatewayArn": live_gateway, "ServerArn": no_hypervisor }),
        ),
        hypervisor_row(
            "TagResource",
            "tag_resource.rs",
            json!({ "ResourceARN": no_hypervisor, "Tags": [{ "Key": "env", "Value": "test" }] }),
        ),
        hypervisor_row(
            "ListTagsForResource",
            "list_tags_for_resource.rs",
            json!({ "ResourceArn": no_hypervisor }),
        ),
        hypervisor_row(
            "UntagResource",
            "untag_resource.rs",
            json!({ "ResourceARN": no_hypervisor, "TagKeys": ["env"] }),
        ),
        // … and one that resolves the very same ARN for something else, which the enumeration
        // therefore leaves out.
        hypervisor_row(
            "StartVirtualMachinesMetadataSync",
            "start_virtual_machines_metadata_sync.rs",
            json!({ "HypervisorArn": no_hypervisor }),
        ),
        // The gateway census: the operations that report the gateway missing …
        gateway_row(
            "DeleteGateway",
            "delete_gateway.rs",
            json!({ "GatewayArn": no_gateway }),
        ),
        gateway_row(
            "UpdateGatewayInformation",
            "update_gateway_information.rs",
            json!({ "GatewayArn": no_gateway, "GatewayDisplayName": "renamed" }),
        ),
        gateway_row(
            "GetBandwidthRateLimitSchedule",
            "get_bandwidth_rate_limit_schedule.rs",
            json!({ "GatewayArn": no_gateway }),
        ),
        gateway_row(
            "PutBandwidthRateLimitSchedule",
            "put_bandwidth_rate_limit_schedule.rs",
            json!({ "GatewayArn": no_gateway, "BandwidthRateLimitIntervals": [] }),
        ),
        gateway_row(
            "DisassociateGatewayFromServer",
            "disassociate_gateway_from_server.rs",
            json!({ "GatewayArn": no_gateway }),
        ),
        gateway_row(
            "TagResource",
            "tag_resource.rs",
            json!({ "ResourceARN": no_gateway, "Tags": [{ "Key": "env", "Value": "test" }] }),
        ),
        // … and the two whose recordings show the whole REQUEST refused for such an ARN, which
        // the enumeration therefore leaves out.
        gateway_row(
            "GetGateway",
            "get_gateway.rs",
            json!({ "GatewayArn": no_gateway }),
        ),
        gateway_row(
            "UpdateGatewaySoftwareNow",
            "update_gateway_software_now.rs",
            json!({ "GatewayArn": no_gateway }),
        ),
    ];

    let mut named = BTreeSet::new();
    let mut left_out = BTreeSet::new();
    for row in rows {
        let enumerated = enumeration_in(row.census_of, row.code).contains(row.source);
        let reply = call(&router, row.operation, &row.body).await;
        assert_eq!(
            answered(&reply, row.code),
            enumerated,
            "case {:?}: the enumeration of {} states this operation is {}among the ones \
             answering {}, got {} {:?}",
            row.case,
            row.census_of,
            if enumerated { "" } else { "not " },
            row.code,
            reply.status,
            reply.body
        );
        if enumerated {
            named.insert(row.operation);
        } else {
            left_out.insert(row.operation);
        }
    }

    // Both sides were really driven, so the equivalence above is not satisfied by one of them
    // being empty.
    assert!(
        named.len() > 1 && left_out.len() > 1,
        "case the enumerations: both sides of each census must be driven, got named {named:?} \
         and left out {left_out:?}"
    );

    // The records this store really holds are still there: every request above named an ARN
    // nothing was stored under, and a refusal writes nothing.
    let read_back = call(
        &router,
        "GetHypervisor",
        &json!({ "HypervisorArn": live_server }),
    )
    .await;
    assert_eq!(
        (
            read_back.status,
            read_back.str_at("/Hypervisor/HypervisorArn")
        ),
        (200, Some(live_server.as_str())),
        "case the held record: it must still read back after the refusals above, got {} {:?}",
        read_back.status,
        read_back.body
    );
}
