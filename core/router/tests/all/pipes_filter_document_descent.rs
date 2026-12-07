// SPDX-License-Identifier: CC0-1.0

//! How far INTO a valid-JSON message body a pipe's `FilterCriteria` reaches, over the wire.
//!
//! EventBridge Pipes runs the pipe, Amazon SQS holds the source and the target and IAM holds the
//! role each stage acts as, so this suite lives here and drives the filtered path through the one
//! harness [`crate::pipes_filtered_sqs_delivery`] already exposes rather than a second copy of it.
//!
//! RULE: a polled record whose message body spells a JSON document is matched against the
//! DOCUMENT that body parses to, so a structured `body` clause admits exactly the records whose
//! document satisfies it — at whatever depth the clause descends to, through a member holding a
//! list of documents, and whatever JSON scalar the leaf it compares carries — while the record the
//! target receives keeps the body as the producer sent it and reports the SOURCE message's own
//! identity; a record the clause does not admit reaches no target under any shape OR by its id,
//! and is consumed from the source just the same.
//!
//! [`crate::pipes_filtered_sqs_delivery`] asks whether a filtered pipe delivers at all and what
//! the envelope carries; `pipe_filter_body_format.rs` of the pipes crate asks which FORMAT a body
//! is read in. What is new here is the REACH of a structured clause inside the document: the rows
//! differ in how many levels the clause descends (one, two, three), whether it descends through a
//! member holding a list of documents, whether it names members at SEVERAL depths at once, and
//! the JSON type of the leaf it compares (text, whole number, fractional number, boolean).

use std::collections::{BTreeMap, BTreeSet};

use serde_json::Value;

use super::pipes_filtered_sqs_delivery::{
    assert_envelope, collect_at_least, collect_during, emulator, envelope_body, envelope_of,
    given_pipe, given_queue, given_role, send, wait_for_held, Receipt, Sent, BUDGET, QUIET,
};

/// The visibility timeout each source queue is created with, so a record the pipe took and did
/// not finish with cannot come back inside a row and be read as a second delivery.
const SOURCE_VISIBILITY: &str = "60";

/// One row of the table: a structured `body` clause and the records it decides about.
struct Row {
    /// The case, which also names the row's pipe and its queues.
    case: &'static str,
    /// The one `FilterCriteria.Filters` pattern the row's pipe carries.
    pattern: &'static str,
    /// What the row sends to its source, in send order.
    messages: &'static [Sent],
}

/// RULE: a structured `body` clause is matched against the document the body spells, so it admits
/// exactly the records whose document satisfies it — at any depth, through a list of documents,
/// and over a leaf of any JSON scalar type — and each admitted record arrives as its own envelope
/// while the records it does not admit reach no target and are consumed all the same.
#[tokio::test]
async fn a_structured_body_clause_reaches_into_the_document_the_body_spells() {
    let rows = [
        Row {
            // The clause a client writes first: one member of the document, one level in.
            case: "one-level-into-the-document",
            pattern: r#"{"body": {"kind": ["wanted"]}}"#,
            messages: &[
                Sent {
                    body: r#"{"kind":"unwanted","marker":"suppressed"}"#,
                    probe: Some("attr-bad"),
                    admitted: false,
                },
                Sent {
                    body: r#"{"kind":"wanted","marker":"control"}"#,
                    probe: Some("attr-good"),
                    admitted: true,
                },
            ],
        },
        Row {
            case: "two-levels-into-the-document",
            pattern: r#"{"body": {"detail": {"kind": ["wanted"]}}}"#,
            messages: &[
                Sent {
                    body: r#"{"detail":{"kind":"wanted"},"marker":"nested"}"#,
                    probe: Some("attr-nested"),
                    admitted: true,
                },
                Sent {
                    body: r#"{"detail":{"kind":"unwanted"},"marker":"nested-other"}"#,
                    probe: None,
                    admitted: false,
                },
                // The value is there one level too HIGH: a clause names a path into the
                // document, not a value anywhere in it.
                Sent {
                    body: r#"{"kind":"wanted","marker":"flat"}"#,
                    probe: None,
                    admitted: false,
                },
            ],
        },
        Row {
            case: "three-levels-into-the-document",
            pattern: r#"{"body": {"order": {"item": {"sku": ["s-1"]}}}}"#,
            messages: &[
                Sent {
                    body: r#"{"order":{"item":{"sku":"s-1"}},"marker":"deep"}"#,
                    probe: None,
                    admitted: true,
                },
                Sent {
                    body: r#"{"order":{"item":{"sku":"s-2"}},"marker":"deep-other"}"#,
                    probe: Some("attr-deep-other"),
                    admitted: false,
                },
            ],
        },
        Row {
            // A member holding a LIST of documents is satisfied when ANY of them is: the clause
            // descends into each element rather than into the list.
            case: "through-a-member-holding-a-list-of-documents",
            pattern: r#"{"body": {"items": {"sku": ["s-1"]}}}"#,
            messages: &[
                Sent {
                    body: r#"{"items":[{"sku":"s-0"},{"sku":"s-1"}],"marker":"in-list"}"#,
                    probe: Some("attr-in-list"),
                    admitted: true,
                },
                Sent {
                    body: r#"{"items":[{"sku":"s-0"},{"sku":"s-2"}],"marker":"not-in-list"}"#,
                    probe: None,
                    admitted: false,
                },
                Sent {
                    body: r#"{"items":[],"marker":"empty-list"}"#,
                    probe: None,
                    admitted: false,
                },
            ],
        },
        Row {
            // Members at two depths at once, which a pattern ANDs: both have to hold.
            case: "members-at-two-depths-at-once",
            pattern: r#"{"body": {"kind": ["wanted"], "detail": {"tier": ["gold"]}}}"#,
            messages: &[
                Sent {
                    body: r#"{"kind":"wanted","detail":{"tier":"gold"},"marker":"both"}"#,
                    probe: Some("attr-both"),
                    admitted: true,
                },
                Sent {
                    body: r#"{"kind":"wanted","detail":{"tier":"silver"},"marker":"tier-off"}"#,
                    probe: None,
                    admitted: false,
                },
                Sent {
                    body: r#"{"kind":"other","detail":{"tier":"gold"},"marker":"kind-off"}"#,
                    probe: None,
                    admitted: false,
                },
            ],
        },
        Row {
            // The LEAF's type. A candidate an event pattern compares literally is a JSON scalar
            // — text, a number or a boolean — and a number compares by value, so a whole number
            // and a fractional one are read the same way.
            case: "leaves-of-every-scalar-type",
            pattern: r#"{"body": {"kind": ["wanted"], "count": [7], "ratio": [0.5], "ok": [true]}}"#,
            messages: &[
                Sent {
                    body: r#"{"kind":"wanted","count":7,"ratio":0.5,"ok":true,"marker":"all"}"#,
                    probe: Some("attr-all"),
                    admitted: true,
                },
                Sent {
                    body: r#"{"kind":"wanted","count":8,"ratio":0.5,"ok":true,"marker":"count"}"#,
                    probe: None,
                    admitted: false,
                },
                Sent {
                    body: r#"{"kind":"wanted","count":7,"ratio":0.25,"ok":true,"marker":"ratio"}"#,
                    probe: None,
                    admitted: false,
                },
                Sent {
                    body: r#"{"kind":"wanted","count":7,"ratio":0.5,"ok":false,"marker":"ok"}"#,
                    probe: None,
                    admitted: false,
                },
            ],
        },
    ];

    for row in &rows {
        run_row(row).await;
    }
}

/// Keep the table honest: every row is driven by this one body.
async fn run_row(row: &Row) {
    let case = row.case;
    let router = emulator();
    let (source_url, source_arn) =
        given_queue(&router, case, &format!("{case}-src"), Some(SOURCE_VISIBILITY)).await;
    let (target_url, target_arn) = given_queue(&router, case, &format!("{case}-tgt"), None).await;
    let role_arn =
        given_role(&router, case, &format!("{case}-role"), &source_arn, &target_arn).await;

    // No `DesiredState` and `BatchSize` 10, the way a client that wants a pipe to run writes the
    // call; the records are sent only once it reports RUNNING, so what the filter decides about
    // reached a live poller rather than a backlog waiting for one.
    given_pipe(
        &router,
        case,
        &source_arn,
        &target_arn,
        &role_arn,
        None,
        serde_json::json!({
            "SqsQueueParameters": { "BatchSize": 10 },
            "FilterCriteria": { "Filters": [{ "Pattern": row.pattern }] },
        }),
    )
    .await;

    // What each send reported, by the body it sent: the id and digests the envelope of that
    // record has to carry are the SOURCE message's, never values computed here.
    let mut receipts: BTreeMap<String, Receipt> = BTreeMap::new();
    for message in row.messages {
        receipts.insert(
            message.body.to_string(),
            send(&router, case, &source_url, message).await,
        );
    }

    let admitted: Vec<&Sent> = row.messages.iter().filter(|sent| sent.admitted).collect();
    // Wait for everything the clause admits, then keep watching: a record it must DROP would
    // arrive late, so the quiet window is what makes its absence an answer and not a race.
    let mut delivered = collect_at_least(&router, case, &target_url, admitted.len(), BUDGET).await;
    delivered.extend(collect_during(&router, case, &target_url, QUIET).await);

    let bodies: Vec<String> = delivered
        .iter()
        .map(|message| envelope_body(case, message))
        .collect();
    let seen: BTreeSet<String> = bodies.iter().cloned().collect();
    let wanted: BTreeSet<String> = admitted.iter().map(|sent| sent.body.to_string()).collect();
    assert_eq!(
        seen, wanted,
        "case {case:?}: expected the target to receive exactly the records the clause admits \
         {wanted:?}, got {bodies:?}"
    );
    assert_eq!(
        delivered.len(),
        admitted.len(),
        "case {case:?}: expected {} deliveries, got {bodies:?}",
        admitted.len()
    );

    // Each admitted record arrived as ITS OWN envelope — body as sent, the source record's id and
    // digests, the SOURCE queue named — and the delivery carries no message attribute of its own.
    let envelopes: Vec<Value> = delivered
        .iter()
        .map(|message| envelope_of(case, message))
        .collect();
    for message in &delivered {
        let body = envelope_body(case, message);
        let sent = row
            .messages
            .iter()
            .find(|sent| sent.body == body)
            .unwrap_or_else(|| panic!("case {case:?}: the delivered body {body:?} was never sent"));
        assert_envelope(
            case,
            &envelope_of(case, message),
            sent,
            &receipts[&body],
            &source_arn,
        );
        assert!(
            message["MessageAttributes"].is_null(),
            "case {case:?}: expected the delivery of {body:?} to carry no MessageAttributes of \
             its own, got {}",
            message["MessageAttributes"]
        );
    }

    // The records the clause did not admit are absent BY IDENTITY too, not only by payload: no
    // delivery names one of them.
    let delivered_ids: BTreeSet<&str> = envelopes
        .iter()
        .filter_map(|envelope| envelope["messageId"].as_str())
        .collect();
    for message in row.messages.iter().filter(|sent| !sent.admitted) {
        let suppressed = &receipts[message.body].message_id;
        assert!(
            !delivered_ids.contains(suppressed.as_str()),
            "case {case:?}: expected the record {:?} ({suppressed}) to reach no target by its \
             id, got {delivered_ids:?}",
            message.body
        );
    }

    // A record the clause dropped is still CONSUMED: it entered the pipe and the pipe decided
    // about it, so nothing the pipe polled is left on the source — neither waiting on it nor
    // checked out of it.
    let held = wait_for_held(&router, case, &source_url, 0, BUDGET).await;
    assert_eq!(
        held, 0,
        "case {case:?}: expected every polled record consumed, the source still holds {held}"
    );
}
