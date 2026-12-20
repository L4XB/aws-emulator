// SPDX-License-Identifier: CC0-1.0

//! `ListQueueQuickConnects` over the quick connects one queue is associated with, driven over
//! HTTP through the same `MultiServiceRouter` the emulator serves with.
//!
//! The rule under test: a listing of a queue's quick connects reports one summary per quick
//! connect of the instance the queue is associated with — projected off the INSTANCE's own
//! quick-connect record, so an identifier no record answers to is reported by nothing — in
//! ascending identifier order, cut into pages the request asks for, with the response's
//! `LastModified*` members describing the addressed resource (the queue) and the instance and
//! the queue resolved before anything is reported.
//!
//! Each rule is asserted over a TABLE rather than one recorded call:
//!
//! * the associations a queue carries, from none through one and a subset to every quick
//!   connect the instance holds, each queue in one store so a listing cannot report another
//!   queue's associations;
//! * every `QuickConnectType` the model declares, so the summary's own type member is read off
//!   the stored configuration rather than assumed;
//! * the page the listing cuts, walked a page at a time to the end at four page sizes, with a
//!   cursor this service never issued;
//! * an association whose quick connect a delete dropped, and one the instance never held;
//! * the instance and queue labels: held, of the minted form but naming nothing, and of no form
//!   this service mints.

use std::collections::BTreeMap;

use serde_json::{json, Value};
use service_com_amazonaws_connect_amazonconnectservice::state::INVALID_NEXT_TOKEN_MESSAGE;

use super::harness::{connect_managed, query, Answer, Connect, ABSENT_ID, RESOURCE_NOT_FOUND};

/// `CreateQuickConnect`: `PUT /quick-connects/{InstanceId}`.
async fn create_quick_connect(connect: &Connect, instance_id: &str, body: Value) -> Answer {
    connect
        .send_answer("PUT", &format!("/quick-connects/{instance_id}"), Some(body))
        .await
}

/// `DeleteQuickConnect`: `DELETE /quick-connects/{InstanceId}/{QuickConnectId}`.
async fn delete_quick_connect(
    connect: &Connect,
    instance_id: &str,
    quick_connect_id: &str,
) -> Answer {
    connect
        .send_answer(
            "DELETE",
            &format!("/quick-connects/{instance_id}/{quick_connect_id}"),
            None,
        )
        .await
}

/// `DescribeQuickConnect`: `GET /quick-connects/{InstanceId}/{QuickConnectId}`.
async fn describe_quick_connect(
    connect: &Connect,
    instance_id: &str,
    quick_connect_id: &str,
) -> Answer {
    connect
        .send_answer(
            "GET",
            &format!("/quick-connects/{instance_id}/{quick_connect_id}"),
            None,
        )
        .await
}

/// `DescribeQueue`: `GET /queues/{InstanceId}/{QueueId}`.
async fn describe_queue(connect: &Connect, instance_id: &str, queue_id: &str) -> Answer {
    connect
        .send_answer("GET", &format!("/queues/{instance_id}/{queue_id}"), None)
        .await
}

/// `ListQueueQuickConnects`: `GET /queues/{InstanceId}/{QueueId}/quick-connects`, with the page
/// members where the model binds them (`maxResults`, `nextToken`).
async fn list(
    connect: &Connect,
    instance_id: &str,
    queue_id: &str,
    max_results: Option<i32>,
    token: Option<&str>,
) -> Answer {
    let suffix = query(max_results, token, "", &[]);
    connect
        .send_answer(
            "GET",
            &format!("/queues/{instance_id}/{queue_id}/quick-connects{suffix}"),
            None,
        )
        .await
}

/// `CreateQueue` associated with `quick_connect_ids`, handing back the queue's identifier.
/// `QuickConnectIds` travels only where the association set is non-empty: the modelled
/// `QuickConnectsList` admits no empty list
/// (`smithy_query(query="shape",shape="QuickConnectsList")` -> length min 1).
async fn queue_with_quick_connects(
    connect: &Connect,
    instance_id: &str,
    name: &str,
    quick_connect_ids: &[String],
) -> String {
    let mut body = json!({ "Name": name, "HoursOfOperationId": ABSENT_ID });
    if !quick_connect_ids.is_empty() {
        body["QuickConnectIds"] = json!(quick_connect_ids);
    }
    let created = connect
        .send_answer("PUT", &format!("/queues/{instance_id}"), Some(body.clone()))
        .await;
    assert_eq!(
        created.status, 200,
        "CreateQueue {body}: got {} {}",
        created.status, created.body
    );
    created.body["QueueId"]
        .as_str()
        .unwrap_or_else(|| panic!("CreateQueue answers a QueueId, got {}", created.body))
        .to_string()
}

/// The `Message` of a refusal, or the whole body when it carries none.
fn message_of(answer: &Answer) -> String {
    answer.body["message"]
        .as_str()
        .or_else(|| answer.body["Message"].as_str())
        .map_or_else(|| answer.body.to_string(), str::to_string)
}

/// The destination member the model documents as required for each `QuickConnectType` it
/// declares (`smithy_query(query="shape",shape="QuickConnectConfig")`), with a destination of
/// that member's own form — the catalog the fixture below is built from, so every row is a type
/// the model names rather than the one the issue cited.
fn destinations() -> Vec<(&'static str, &'static str, Value)> {
    vec![
        (
            "USER",
            "UserConfig",
            json!({ "UserId": ABSENT_ID, "ContactFlowId": ABSENT_ID }),
        ),
        (
            "QUEUE",
            "QueueConfig",
            json!({ "QueueId": ABSENT_ID, "ContactFlowId": ABSENT_ID }),
        ),
        (
            "PHONE_NUMBER",
            "PhoneConfig",
            json!({ "PhoneNumber": "+12065550133" }),
        ),
        ("FLOW", "FlowConfig", json!({ "ContactFlowId": ABSENT_ID })),
    ]
}

/// One instance holding one quick connect per `QuickConnectType` the model declares, by name.
async fn instance_with_quick_connects(alias: &str) -> (Connect, String, BTreeMap<String, String>) {
    let connect = Connect::new();
    let (instance_id, _) = connect.create_instance(connect_managed(alias)).await;
    let mut ids = BTreeMap::new();
    for (quick_connect_type, member, destination) in destinations() {
        let config = json!({ "QuickConnectType": quick_connect_type, member: destination });
        let name = format!("destination-{quick_connect_type}");
        let created = create_quick_connect(
            &connect,
            &instance_id,
            json!({
                "Name": name,
                "Description": format!("a {quick_connect_type} destination"),
                "QuickConnectConfig": config,
            }),
        )
        .await;
        assert_eq!(
            created.status,
            200,
            "CreateQuickConnect {name:?}: got {} {}",
            created.status,
            message_of(&created)
        );
        let id = created.body["QuickConnectId"]
            .as_str()
            .unwrap_or_else(|| panic!("a QuickConnectId for {name:?}, got {}", created.body))
            .to_string();
        ids.insert(quick_connect_type.to_string(), id);
    }
    (connect, instance_id, ids)
}

/// The identifiers a listing reported, in the order it reported them.
fn listed_ids(answer: &Answer) -> Vec<String> {
    answer.body["QuickConnectSummaryList"]
        .as_array()
        .unwrap_or_else(|| panic!("a QuickConnectSummaryList, got {}", answer.body))
        .iter()
        .map(|entry| {
            entry["Id"]
                .as_str()
                .unwrap_or_else(|| panic!("an Id on every summary, got {entry}"))
                .to_string()
        })
        .collect()
}

/// A listing that has to be served.
async fn listed(connect: &Connect, case: &str, instance_id: &str, queue_id: &str) -> Answer {
    let answer = list(connect, instance_id, queue_id, None, None).await;
    assert_eq!(
        answer.status,
        200,
        "case {case:?}: expected HTTP 200, got {} {}",
        answer.status,
        message_of(&answer)
    );
    answer
}

/// RULE: the listing reports one summary per quick connect the queue is associated with, and
/// nothing else the store holds, in ascending identifier order.
///
/// The rows walk the association sets a queue carries — none, one, a subset and every quick
/// connect the instance holds — in ONE store holding all four queues, so a listing that
/// reported the instance's quick connects rather than the queue's own associations fails here.
#[tokio::test]
async fn the_listing_reports_the_quick_connects_the_queue_is_associated_with() {
    let (connect, instance_id, ids) = instance_with_quick_connects("qcassoc").await;
    let of = |types: &[&str]| -> Vec<String> {
        types.iter().map(|kind| ids[*kind].clone()).collect()
    };
    let cases: [(&str, Vec<String>); 5] = [
        ("no associations at all", of(&[])),
        ("one association", of(&["PHONE_NUMBER"])),
        ("two associations", of(&["USER", "FLOW"])),
        (
            "every quick connect the instance holds",
            of(&["USER", "QUEUE", "PHONE_NUMBER", "FLOW"]),
        ),
        ("the same quick connect named twice", of(&["QUEUE", "QUEUE"])),
    ];

    let mut queues: Vec<(&str, String, Vec<String>)> = Vec::new();
    for (case, associated) in cases {
        let queue_id = queue_with_quick_connects(
            &connect,
            &instance_id,
            &format!("queue-for-{case}"),
            &associated,
        )
        .await;
        queues.push((case, queue_id, associated));
    }

    for (case, queue_id, associated) in &queues {
        let answer = listed(&connect, case, &instance_id, queue_id).await;
        // What the queue is associated with, de-duplicated and in the ascending identifier
        // order the listing reports.
        let mut expected: Vec<String> = associated.clone();
        expected.sort();
        expected.dedup();
        let actual = listed_ids(&answer);
        assert_eq!(
            actual, expected,
            "case {case:?}: expected {expected:?} in ascending identifier order, got {actual:?}"
        );
        assert!(
            answer.body["NextToken"].as_str().is_none(),
            "case {case:?}: a listing that reported everything carries no NextToken, got {}",
            answer.body
        );
    }
}

/// RULE: each summary is the INSTANCE's own record of that quick connect — its identifier, its
/// ARN, its name and the type its stored configuration names — so the listing and the read
/// behind it cannot disagree; and the response's `LastModified*` members describe the addressed
/// resource, the queue.
#[tokio::test]
async fn every_summary_is_the_record_the_read_behind_it_reports() {
    let (connect, instance_id, ids) = instance_with_quick_connects("qcsummary").await;
    let associated: Vec<String> = ids.values().cloned().collect();
    let queue_id =
        queue_with_quick_connects(&connect, &instance_id, "every-destination", &associated).await;

    let answer = listed(&connect, "every destination", &instance_id, &queue_id).await;
    let summaries = answer.body["QuickConnectSummaryList"]
        .as_array()
        .unwrap_or_else(|| panic!("a QuickConnectSummaryList, got {}", answer.body))
        .clone();
    assert_eq!(
        summaries.len(),
        destinations().len(),
        "expected one summary per quick connect the queue is associated with, got {}",
        answer.body
    );

    // One row per `QuickConnectType` the model declares: the summary against the read of the
    // same record, member by member.
    for (quick_connect_type, _, _) in destinations() {
        let id = ids[quick_connect_type].clone();
        let summary = summaries
            .iter()
            .find(|entry| entry["Id"].as_str() == Some(id.as_str()))
            .unwrap_or_else(|| panic!("case {quick_connect_type:?}: a summary for {id}"));
        let read = describe_quick_connect(&connect, &instance_id, &id).await;
        assert_eq!(
            read.status,
            200,
            "case {quick_connect_type:?}: DescribeQuickConnect got {} {}",
            read.status,
            message_of(&read)
        );
        let record = &read.body["QuickConnect"];
        for (member, expected) in [
            ("Arn", record["QuickConnectARN"].clone()),
            ("Name", record["Name"].clone()),
            (
                "QuickConnectType",
                record["QuickConnectConfig"]["QuickConnectType"].clone(),
            ),
            ("LastModifiedTime", record["LastModifiedTime"].clone()),
            ("LastModifiedRegion", record["LastModifiedRegion"].clone()),
        ] {
            assert_eq!(
                summary[member], expected,
                "case {quick_connect_type:?}: expected {member} {expected}, got {}",
                summary[member]
            );
        }
        assert_eq!(
            summary["QuickConnectType"].as_str(),
            Some(quick_connect_type),
            "case {quick_connect_type:?}: the summary names the stored type, got {summary}"
        );
    }

    // The two members that report when and where "this resource" was last modified are the
    // QUEUE's, as the read of the queue reports them.
    let queue = describe_queue(&connect, &instance_id, &queue_id).await;
    assert_eq!(
        queue.status,
        200,
        "DescribeQueue got {} {}",
        queue.status,
        message_of(&queue)
    );
    for member in ["LastModifiedTime", "LastModifiedRegion"] {
        assert_eq!(
            answer.body[member], queue.body["Queue"][member],
            "case {member:?}: expected the queue's own {member} {}, got {}",
            queue.body["Queue"][member], answer.body[member]
        );
    }
}

/// RULE: the page the listing answers with carries at most the results the request asked for
/// and a token for what remains; the last page carries none, and a token this service never
/// issued is refused rather than read as the start of the scan.
#[tokio::test]
async fn the_listing_pages_over_the_associations() {
    let (connect, instance_id, ids) = instance_with_quick_connects("qcpages").await;
    let associated: Vec<String> = ids.values().cloned().collect();
    let queue_id = queue_with_quick_connects(&connect, &instance_id, "paged", &associated).await;
    let held: Vec<String> = {
        let mut sorted = associated.clone();
        sorted.sort();
        sorted
    };

    for page_size in [1_i32, 2, 4, 100] {
        let mut walked: Vec<String> = Vec::new();
        let mut token: Option<String> = None;
        let mut pages = 0usize;
        loop {
            let answer = list(
                &connect,
                &instance_id,
                &queue_id,
                Some(page_size),
                token.as_deref(),
            )
            .await;
            assert_eq!(
                answer.status,
                200,
                "case page size {page_size}: expected HTTP 200, got {} {}",
                answer.status,
                message_of(&answer)
            );
            let page = listed_ids(&answer);
            assert!(
                i32::try_from(page.len()).expect("a small page") <= page_size,
                "case page size {page_size}: a page carries at most {page_size} results, got {}",
                page.len()
            );
            walked.extend(page);
            pages += 1;
            assert!(
                pages <= held.len() + 1,
                "case page size {page_size}: the walk must end, got {pages} pages"
            );
            match answer.body["NextToken"].as_str() {
                Some(next) => token = Some(next.to_string()),
                None => break,
            }
        }
        assert_eq!(
            walked, held,
            "case page size {page_size}: expected every association once in identifier order, \
             got {walked:?}"
        );
    }

    // A cursor this service never issued names no position in the scan, in the one sentence
    // every paginated operation of this service states for one.
    let refused = list(
        &connect,
        &instance_id,
        &queue_id,
        None,
        Some("not-a-cursor"),
    )
    .await;
    assert_eq!(
        refused.status,
        400,
        "an unissued cursor is refused, got {} {}",
        refused.status,
        message_of(&refused)
    );
    assert_eq!(
        refused.error_code, "InvalidParameterException",
        "an unissued cursor is the modelled InvalidParameterException, got {}",
        refused.error_code
    );
    let actual = message_of(&refused);
    assert_eq!(
        actual, INVALID_NEXT_TOKEN_MESSAGE,
        "an unissued cursor states this service's one sentence for a page token, got {actual:?}"
    );
}

/// RULE: a summary is projected off the instance's own record, so an identifier the instance
/// holds no quick connect under — one a delete dropped, or one it never held — is reported by
/// nothing, while the associations beside it stay.
#[tokio::test]
async fn an_identifier_no_record_answers_to_is_reported_by_nothing() {
    let (connect, instance_id, ids) = instance_with_quick_connects("qcdropped").await;
    let mut associated: Vec<String> = ids.values().cloned().collect();
    // An identifier of the minted form the instance holds no quick connect under, beside the
    // four it does.
    associated.push(ABSENT_ID.to_string());
    let queue_id =
        queue_with_quick_connects(&connect, &instance_id, "with-a-stranger", &associated).await;

    let before = listed(&connect, "before the delete", &instance_id, &queue_id).await;
    let mut held: Vec<String> = ids.values().cloned().collect();
    held.sort();
    assert_eq!(
        listed_ids(&before),
        held,
        "case an identifier the instance never held: expected only the records it holds, got {}",
        before.body
    );

    let dropped = ids["PHONE_NUMBER"].clone();
    let deleted = delete_quick_connect(&connect, &instance_id, &dropped).await;
    assert_eq!(
        deleted.status,
        200,
        "DeleteQuickConnect: got {} {}",
        deleted.status,
        message_of(&deleted)
    );

    let after = listed(&connect, "after the delete", &instance_id, &queue_id).await;
    let remaining: Vec<String> = held
        .iter()
        .filter(|id| **id != dropped)
        .cloned()
        .collect();
    assert_eq!(
        listed_ids(&after),
        remaining,
        "case a record a delete dropped: expected the three that remain, got {}",
        after.body
    );
}

/// RULE: the instance and the queue a listing names are resolved before anything is reported —
/// a label the service could never have minted is the bad parameter it is (HTTP 400, naming the
/// member), and one of the minted form that names nothing is this service's one not-found
/// sentence (HTTP 404), never an empty page.
#[tokio::test]
async fn the_queue_a_listing_names_is_resolved_first() {
    let (connect, instance_id, ids) = instance_with_quick_connects("qcscope").await;
    let associated: Vec<String> = ids.values().cloned().collect();
    let queue_id =
        queue_with_quick_connects(&connect, &instance_id, "addressed", &associated).await;
    let other_instance = {
        let (id, _) = connect.create_instance(connect_managed("qcscope-other")).await;
        id
    };

    let cases: [(&str, String, String, u16, &str, &str); 7] = [
        (
            "the instance and queue this account holds",
            instance_id.clone(),
            queue_id.clone(),
            200,
            "",
            "",
        ),
        (
            "an instance of the minted form that names nothing",
            ABSENT_ID.to_string(),
            queue_id.clone(),
            404,
            "ResourceNotFoundException",
            RESOURCE_NOT_FOUND,
        ),
        (
            "a queue of the minted form that names nothing",
            instance_id.clone(),
            ABSENT_ID.to_string(),
            404,
            "ResourceNotFoundException",
            RESOURCE_NOT_FOUND,
        ),
        (
            "a queue of another instance of this account",
            other_instance,
            queue_id.clone(),
            404,
            "ResourceNotFoundException",
            RESOURCE_NOT_FOUND,
        ),
        (
            "an instance label of no form this service mints",
            "not-an-instance".to_string(),
            queue_id.clone(),
            400,
            "InvalidParameterException",
            "Invalid parameter: InstanceId",
        ),
        (
            "an instance label past the modelled length bound",
            "z".repeat(101),
            queue_id.clone(),
            400,
            "InvalidParameterException",
            "Invalid parameter: InstanceId",
        ),
        (
            "a queue label one group short of the minted form",
            instance_id.clone(),
            "11111111-2222-3333-4444".to_string(),
            400,
            "InvalidParameterException",
            "Invalid parameter: QueueId",
        ),
    ];

    for (case, instance_label, queue_label, status, error_code, message) in cases {
        let answer = list(&connect, &instance_label, &queue_label, None, None).await;
        assert_eq!(
            answer.status,
            status,
            "case {case:?}: expected HTTP {status}, got {} {}",
            answer.status,
            message_of(&answer)
        );
        if status == 200 {
            let mut held: Vec<String> = associated.clone();
            held.sort();
            assert_eq!(
                listed_ids(&answer),
                held,
                "case {case:?}: expected the queue's associations, got {}",
                answer.body
            );
            continue;
        }
        assert_eq!(
            answer.error_code, error_code,
            "case {case:?}: expected the modelled {error_code}, got {}",
            answer.error_code
        );
        let actual = message_of(&answer);
        assert_eq!(
            actual, message,
            "case {case:?}: expected message {message:?}, got {actual:?}"
        );
    }
}
