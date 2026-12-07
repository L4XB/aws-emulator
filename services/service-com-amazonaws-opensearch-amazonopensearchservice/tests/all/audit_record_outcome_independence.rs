// SPDX-License-Identifier: CC0-1.0

//! What a security-plugin audit record says about the ANSWER a request got, read back out of
//! the CloudWatch Logs group the domain publishes `AUDIT_LOGS` to through that service's own
//! `FilterLogEvents` — so what is asserted is what a reader of the log group sees.
//!
//! The RULE the rows assert, one level above any single operation:
//!
//! > An audit record is of the DECISION the cluster took about a request — who the caller was
//! > authenticated as, and which action on which resources it was authorised for — never of
//! > the answer that request was then served. So two requests of one operation on one index
//! > that the cluster decided alike leave the SAME record whatever status each was answered
//! > with, no member of a record is named for the answer, and no value a record carries is
//! > that answer's status.
//!
//! The rows span what the rule generalises over on the ANSWER's axis: WHICH operation was
//! decided on (a document read, a document write, the write that must not replace one, a
//! partial update, a delete) and which pair of statuses the two halves of it were answered
//! with (a found read against a missed one, a creation against a replacement, a creation
//! against a conflict, an update against a missing document, a removal against nothing to
//! remove) — five operations and the statuses 200, 201, 404 and 409. The single read pair at
//! 200 against 404 is ONE row of that table.
//!
//! The harness — the audited domain, the request taken as its master user and the reader of
//! the delivered records — is the sibling suite's
//! ([`crate::audit_record_transport_requests`]), which states what an audited estate is; this
//! suite adds no second copy of it. WHICH request type and WHICH document a record names is
//! that suite's and [`crate::audit_record_addressed_document`]'s subject, and the lifecycle a
//! client walks to get the records at all is [`crate::audited_domain_delivery_lifecycle`]'s;
//! neither is restated here.

use serde_json::{json, Value};

use crate::audit_record_transport_requests::{
    as_master, audit_records, given_audited_domain, DOCUMENT, INDEX,
};
use crate::domain_lifecycle::Emulator;

/// The two layers a request admitted by the cluster is decided at, each leaving exactly one
/// record of its own decision.
const LAYER_REST: &str = "REST";
const LAYER_TRANSPORT: &str = "TRANSPORT";

/// The members a record of one RUN carries its own value of, which two records of one decision
/// therefore differ in: the instant the decision was taken, the document the request addressed
/// and — at the REST layer — the path that document was addressed by.
const PER_REQUEST_MEMBERS: [&str; 3] = [
    "@timestamp",
    "audit_trace_doc_id",
    "audit_rest_request_path",
];

/// The words a member reporting the ANSWER would be named by: the answer's status, the
/// response itself, its code, whether what was addressed was found, and the result of the
/// operation.
///
/// The security plugin's own audit record is made of the `audit_format_version`,
/// `audit_category`, `audit_request_*`, `audit_rest_request_*`, `audit_transport_*`,
/// `audit_cluster_name`, `audit_node_*` and `audit_trace_*` members, which name the decision
/// and the request it was taken about; none of them reports how the request was then answered,
/// which is the property a reader of the group relies on.
const WORDS_OF_AN_ANSWER: [&str; 5] = ["status", "response", "code", "found", "result"];

/// One half of a pair: the request sent and the status it must be answered with.
struct Half {
    label: &'static str,
    path: String,
    body: Option<Value>,
    status: u16,
}

/// One pair: two requests of the SAME operation on the same index, which the cluster decides
/// alike and which are answered differently.
struct Pair {
    case: &'static str,
    method: &'static str,
    halves: [Half; 2],
}

/// A document the index holds for the pairs that need one to address, written before the
/// pairs run.
const WRITTEN: &str = "written-by-the-write-pair";

/// Ids the index holds none of, one per half that addresses nothing.
const ABSENT_READ: &str = "absent-for-the-read";
const ABSENT_UPDATE: &str = "absent-for-the-update";
const ABSENT_DELETE: &str = "absent-for-the-delete";

/// The pairs, in the order they are driven: a later pair may address what an earlier one left
/// behind, and the read pair runs before anything rewrites the seeded document.
fn pairs() -> Vec<Pair> {
    let partial = json!({ "doc": { "title": "an updated audited document" } });
    let document = json!({ "title": "another audited document" });
    vec![
        Pair {
            case: "a document read",
            method: "GET",
            halves: [
                Half {
                    label: "the id the index holds",
                    path: format!("/{INDEX}/_doc/{DOCUMENT}"),
                    body: None,
                    status: 200,
                },
                Half {
                    label: "an id the index does not hold",
                    path: format!("/{INDEX}/_doc/{ABSENT_READ}"),
                    body: None,
                    status: 404,
                },
            ],
        },
        Pair {
            case: "a document written under its own id",
            method: "PUT",
            halves: [
                Half {
                    label: "an id the index does not hold yet",
                    path: format!("/{INDEX}/_doc/{WRITTEN}"),
                    body: Some(document.clone()),
                    status: 201,
                },
                Half {
                    label: "an id the index already holds",
                    path: format!("/{INDEX}/_doc/{DOCUMENT}"),
                    body: Some(document.clone()),
                    status: 200,
                },
            ],
        },
        Pair {
            case: "a document created through the route that must not replace one",
            method: "PUT",
            halves: [
                Half {
                    label: "an id the index does not hold yet",
                    path: format!("/{INDEX}/_create/created-by-the-create-pair"),
                    body: Some(document.clone()),
                    status: 201,
                },
                Half {
                    label: "an id the index already holds",
                    path: format!("/{INDEX}/_create/{DOCUMENT}"),
                    body: Some(document),
                    status: 409,
                },
            ],
        },
        Pair {
            case: "a document partially updated",
            method: "POST",
            halves: [
                Half {
                    label: "the id the index holds",
                    path: format!("/{INDEX}/_update/{DOCUMENT}"),
                    body: Some(partial.clone()),
                    status: 200,
                },
                Half {
                    label: "an id the index does not hold",
                    path: format!("/{INDEX}/_update/{ABSENT_UPDATE}"),
                    body: Some(partial),
                    status: 404,
                },
            ],
        },
        Pair {
            case: "a document deleted",
            method: "DELETE",
            halves: [
                Half {
                    label: "the id the index holds",
                    path: format!("/{INDEX}/_doc/{WRITTEN}"),
                    body: None,
                    status: 200,
                },
                Half {
                    label: "an id the index does not hold",
                    path: format!("/{INDEX}/_doc/{ABSENT_DELETE}"),
                    body: None,
                    status: 404,
                },
            ],
        },
    ]
}

/// The one record among `records` taken at `layer`.
///
/// Either layer, where the sibling suite's helper selects the transport one alone
/// ([`crate::audit_record_transport_requests::transport_record`]): both halves of every pair
/// here are compared at both layers.
fn only_at(records: &[Value], layer: &str, case: &str) -> Value {
    let of_layer: Vec<&Value> = records
        .iter()
        .filter(|record| record["audit_request_layer"] == json!(layer))
        .collect();
    assert_eq!(
        of_layer.len(),
        1,
        "case {case:?}: expected exactly one record at the {layer} layer, got {records:#?}"
    );
    of_layer[0].clone()
}

/// `record` without the members a record of one run carries its own value of.
fn without_per_request_members(record: &Value) -> Value {
    let mut copy = record.clone();
    let members = copy
        .as_object_mut()
        .expect("an audit record is one JSON object");
    for member in PER_REQUEST_MEMBERS {
        members.remove(member);
    }
    copy
}

/// The members of `record` named for the answer the caller got rather than the decision the
/// cluster took.
fn members_named_for_the_answer(record: &Value) -> Vec<String> {
    record
        .as_object()
        .map(|members| {
            members
                .keys()
                .filter(|member| {
                    WORDS_OF_AN_ANSWER
                        .iter()
                        .any(|word| member.contains(word))
                })
                .cloned()
                .collect()
        })
        .unwrap_or_default()
}

/// Whether any value `record` carries, however deeply nested, IS the status `status` — as the
/// number it is or as the text of it.
fn carries_the_status(record: &Value, status: u16) -> bool {
    match record {
        Value::Number(number) => number.as_u64() == Some(u64::from(status)),
        Value::String(text) => text == &status.to_string(),
        Value::Array(values) => values
            .iter()
            .any(|value| carries_the_status(value, status)),
        Value::Object(members) => members
            .values()
            .any(|value| carries_the_status(value, status)),
        _ => false,
    }
}

/// The records the group took in while one half's request was served, with that half's status
/// asserted.
async fn records_of(emulator: &Emulator, host: &str, method: &str, half: &Half) -> Vec<Value> {
    let before = audit_records(emulator).await.len();
    let answered = as_master(emulator, host, method, &half.path, half.body.clone()).await;
    assert_eq!(
        answered.status, half.status,
        "case {:?}: expected HTTP {}, got {} with {:?}",
        half.label, half.status, answered.status, answered.body
    );
    audit_records(emulator).await[before..].to_vec()
}

/// RULE: a record is of the decision, so the two halves of one operation that the cluster
/// decided alike leave the same record however differently each was answered, and no record
/// names or carries the answer's status.
#[tokio::test]
async fn an_audit_record_is_the_same_whatever_status_the_request_was_answered_with() {
    let (emulator, host) = given_audited_domain("audit-outcome-pairs").await;

    for pair in pairs() {
        let [served, other] = &pair.halves;
        assert_ne!(
            served.status, other.status,
            "case {:?}: the pair must differ in the answer, got {} for both halves",
            pair.case, served.status
        );

        let mut taken: Vec<(&'static str, u16, Value, Value)> = Vec::new();
        for half in &pair.halves {
            let produced = records_of(&emulator, &host, pair.method, half).await;
            let case = format!("{} / {}", pair.case, half.label);
            assert_eq!(
                produced.len(),
                2,
                "case {case:?}: expected one REST and one transport record, got {produced:#?}"
            );
            taken.push((
                half.label,
                half.status,
                only_at(&produced, LAYER_REST, &case),
                only_at(&produced, LAYER_TRANSPORT, &case),
            ));
        }

        // Neither record of either half is named for the answer, nor carries the status that
        // answer was served with.
        for (label, status, rest_record, transport_record) in &taken {
            for (layer, record) in [
                (LAYER_REST, rest_record),
                (LAYER_TRANSPORT, transport_record),
            ] {
                let named = members_named_for_the_answer(record);
                assert!(
                    named.is_empty(),
                    "case {:?}: expected no member of the {layer} record to be named for the \
                     answer, got {named:?} in {record:#?}",
                    format!("{} / {label}", pair.case)
                );
                assert!(
                    !carries_the_status(record, *status),
                    "case {:?}: expected the {layer} record to carry nothing of the HTTP \
                     {status} it was answered with, got {record:#?}",
                    format!("{} / {label}", pair.case)
                );
            }
        }

        // ... and the two halves left the SAME record of the same decision.
        let [(served_label, served_status, served_rest, served_transport), (other_label, other_status, other_rest, other_transport)] =
            taken.as_slice()
        else {
            panic!("case {:?}: expected one record pair per half", pair.case);
        };
        for (layer, served_record, other_record) in [
            (LAYER_REST, served_rest, other_rest),
            (LAYER_TRANSPORT, served_transport, other_transport),
        ] {
            assert_eq!(
                without_per_request_members(served_record),
                without_per_request_members(other_record),
                "case {:?}: expected the {layer} records of the HTTP {served_status} half \
                 {served_label:?} and the HTTP {other_status} half {other_label:?} to differ \
                 only in the time and the document addressed, got {served_record:#?} and \
                 {other_record:#?}",
                pair.case
            );
        }
    }
}
