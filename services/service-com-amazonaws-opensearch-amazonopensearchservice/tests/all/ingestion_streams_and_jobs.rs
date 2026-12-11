// SPDX-License-Identifier: CC0-1.0

//! The INGESTION CONTROL PLANE of a domain, driven over the real wire path: the records
//! `CreateIngestionStream` and `CreateIngestionJob` mint, the reads and listings that report
//! them, and the calls that stop one.
//!
//! The rules, each asserted over a SET of inputs rather than one call:
//!
//! * a create answers with the record it STORED — the id it minted, the ARN built over the
//!   domain and that id, the source it was handed, and the transient status and state an
//!   ingestion starts in, having accounted for nothing yet — and the read and the listing
//!   report that same record;
//! * an ingestion's name identifies it within its domain while it lasts, so a second create
//!   under that name is refused and the record keeps what it has, while the name a released
//!   stream carried is the domain's again;
//! * every one of the eight operations resolves the domain the request URI addresses before
//!   anything else, and then the id it addresses in that domain;
//! * each listing reports the domain's set in creation order, pages it by the token it
//!   handed out, and refuses a token it never issued;
//! * releasing a stream is idempotent and the CLOCK alone carries it to the status a deleted
//!   stream rests in; a job that has come to rest offers nothing to cancel;
//! * an ingestion indexes into the domain's own cluster, so a create addressed to a domain
//!   whose cluster is not up yet is the dependency refusal.
//!
//! What the sibling suite pins and this one does not repeat: the INGESTION itself — the
//! objects of an Amazon S3 source an ingestion lists and reads, the documents it writes into
//! the domain's index, the counts it reports for them and the notifications a stream takes
//! in. That needs Amazon S3 and Amazon SQS beside this service, so it lives in the
//! cross-service target (`core/router/tests/all/opensearch_ingestion_from_amazon_s3.rs`).
//!
//! The harness, the settle poll and the baseline domain come from the sibling suites
//! ([`super::domain_lifecycle`], [`super::data_source_registry`]), so this suite holds no
//! second copy of one.

use serde_json::{json, Value};

use super::data_source_registry::created_domain;
use super::domain_lifecycle::{
    error_code, poll_until, settled_domain, Answer, Emulator, PREFIX, RECORDED_NOT_FOUND_STATUS,
    REGION,
};

/// The role an ingestion stream assumes to read its source, in the form
/// `IngestionRoleArn`'s own pattern declares.
const ROLE_ARN: &str = "arn:aws:iam::000000000000:role/opensearch-ingestion";

/// The queue a stream's source receives Amazon S3 event notifications on, in the form
/// `IngestionSqsArn`'s own pattern declares.
const SQS_ARN: &str = "arn:aws:sqs:us-east-1:000000000000:object-events";

/// The account every ARN this emulator mints carries.
const ACCOUNT: &str = "000000000000";

/// One domain of this suite, created and polled until its cluster is up — the condition an
/// ingestion needs, since it indexes into that cluster.
async fn ingesting_domain(emulator: &Emulator, name: &str) {
    created_domain(emulator, name).await;
    settled_domain(emulator, name).await;
}

async fn create_job(emulator: &Emulator, domain: &str, body: Value) -> Answer {
    emulator
        .call(
            "POST",
            &format!("{PREFIX}/opensearch/domain/{domain}/ingestionJob"),
            Some(body),
        )
        .await
}

async fn get_job(emulator: &Emulator, domain: &str, id: &str) -> Answer {
    emulator
        .call(
            "GET",
            &format!("{PREFIX}/opensearch/domain/{domain}/ingestionJob/{id}"),
            None,
        )
        .await
}

async fn list_jobs(emulator: &Emulator, domain: &str, query: &str) -> Answer {
    emulator
        .call(
            "GET",
            &format!("{PREFIX}/opensearch/domain/{domain}/ingestionJobs{query}"),
            None,
        )
        .await
}

async fn cancel_job(emulator: &Emulator, domain: &str, id: &str) -> Answer {
    emulator
        .call(
            "POST",
            &format!("{PREFIX}/opensearch/domain/{domain}/ingestionJob/{id}/cancel"),
            None,
        )
        .await
}

async fn create_stream(emulator: &Emulator, domain: &str, body: Value) -> Answer {
    emulator
        .call(
            "POST",
            &format!("{PREFIX}/opensearch/domain/{domain}/ingestionStream"),
            Some(body),
        )
        .await
}

async fn get_stream(emulator: &Emulator, domain: &str, id: &str) -> Answer {
    emulator
        .call(
            "GET",
            &format!("{PREFIX}/opensearch/domain/{domain}/ingestionStream/{id}"),
            None,
        )
        .await
}

async fn list_streams(emulator: &Emulator, domain: &str, query: &str) -> Answer {
    emulator
        .call(
            "GET",
            &format!("{PREFIX}/opensearch/domain/{domain}/ingestionStreams{query}"),
            None,
        )
        .await
}

async fn delete_stream(emulator: &Emulator, domain: &str, id: &str) -> Answer {
    emulator
        .call(
            "DELETE",
            &format!("{PREFIX}/opensearch/domain/{domain}/ingestionStream/{id}"),
            None,
        )
        .await
}

/// Whether `id` is a value `IngestionStreamId`/`IngestionJobId` admits: 20 to 64 lowercase
/// alphanumeric characters (`@length(min: 20, max: 64)`, `^[a-z0-9]+$`).
fn is_ingestion_id(id: &str) -> bool {
    (20..=64).contains(&id.len()) && id.chars().all(|at| at.is_ascii_lowercase() || at.is_ascii_digit())
}

/// The `S3` statistics an ingestion reports: discovered, ingested, failed.
fn counted(detail: &Value) -> (i64, i64, i64) {
    let s3 = &detail["Statistics"]["S3"];
    (
        s3["ObjectsDiscovered"].as_i64().unwrap_or(-1),
        s3["ObjectsIngested"].as_i64().unwrap_or(-1),
        s3["ObjectsFailed"].as_i64().unwrap_or(-1),
    )
}

/// The ids the summaries of a listing answer carry, in the order it reported them.
fn listed_ids(answer: &Answer, member: &str, id_member: &str) -> Vec<String> {
    answer.body[member]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .map(|summary| {
            summary[id_member]
                .as_str()
                .unwrap_or_default()
                .to_string()
        })
        .collect()
}

/// One row of the create rule: the body a create carries, and what the record it stores must
/// then report.
struct Row {
    case: &'static str,
    /// Whether the row creates a STREAM; a job otherwise.
    stream: bool,
    /// The request body, without the name the row is given.
    body: Value,
    /// The name the row's ingestion is created under.
    name: &'static str,
    /// The `FailureIndexName` the record must report, where the body names one.
    failure_index: Option<&'static str>,
}

/// The rows, spanning both kinds and the forms a source takes: a bucket alone, a bucket with
/// an owner and a key prefix, a bucket named by ARN, one bucket asking for an initial scan,
/// two buckets, and a create carrying tags.
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "a job naming a bucket and nothing else",
            stream: false,
            name: "job-minimal",
            body: json!({
                "IndexName": "orders",
                "Source": { "S3": { "Bucket": "ingestion-source" } },
            }),
            failure_index: None,
        },
        Row {
            case: "a job naming a key prefix, an owner and a failure index",
            stream: false,
            name: "job-prefixed",
            body: json!({
                "IndexName": "orders",
                "FailureIndexName": "order-failures",
                "Source": { "S3": {
                    "Bucket": "ingestion-source",
                    "BucketOwnerAccountId": ACCOUNT,
                    "KeyPrefix": "exports/2026/",
                } },
            }),
            failure_index: Some("order-failures"),
        },
        Row {
            case: "a job naming its bucket by ARN, carrying tags",
            stream: false,
            name: "job-by-arn",
            body: json!({
                "IndexName": "orders",
                "Source": { "S3": { "Bucket": "arn:aws:s3:::ingestion-source" } },
                "TagList": [{ "Key": "team", "Value": "search" }],
            }),
            failure_index: None,
        },
        Row {
            case: "a stream whose one bucket asks for an initial scan",
            stream: true,
            name: "stream-scanned",
            body: json!({
                "IndexName": "events",
                "RoleArn": ROLE_ARN,
                "Source": { "S3": {
                    "SqsArn": SQS_ARN,
                    "Buckets": [{ "Bucket": "ingestion-source", "InitialScan": "ENABLED" }],
                } },
            }),
            failure_index: None,
        },
        Row {
            case: "a stream over two buckets, one of them declining the scan",
            stream: true,
            name: "stream-two-buckets",
            body: json!({
                "IndexName": "events",
                "FailureIndexName": "event-failures",
                "RoleArn": ROLE_ARN,
                "Source": { "S3": {
                    "SqsArn": SQS_ARN,
                    "Buckets": [
                        { "Bucket": "ingestion-source", "InitialScan": "ENABLED" },
                        { "Bucket": "other-source", "InitialScan": "DISABLED" },
                    ],
                } },
            }),
            failure_index: Some("event-failures"),
        },
        Row {
            case: "a stream naming no scan at all, carrying tags",
            stream: true,
            name: "stream-unscanned",
            body: json!({
                "IndexName": "events",
                "RoleArn": ROLE_ARN,
                "Source": { "S3": {
                    "SqsArn": SQS_ARN,
                    "Buckets": [{ "Bucket": "ingestion-source" }],
                } },
                "TagList": [{ "Key": "team", "Value": "search" }],
            }),
            failure_index: None,
        },
    ]
}

/// RULE: a create answers with the record it stored — a minted id the model admits, the ARN
/// built over the domain and that id, the source it was handed, the transient status and
/// state an ingestion starts in, and no object accounted for yet — and the read and the
/// listing report that same record.
#[tokio::test]
async fn every_created_ingestion_reads_back_as_the_record_the_create_stored() {
    let emulator = Emulator::new();
    ingesting_domain(&emulator, "ingestion-records").await;

    for row in rows() {
        let mut body = row.body.clone();
        let (detail_member, id_member, name_member) = if row.stream {
            body["IngestionStreamName"] = json!(row.name);
            (
                "IngestionStreamDetail",
                "IngestionStreamId",
                "IngestionStreamName",
            )
        } else {
            body["IngestionJobName"] = json!(row.name);
            ("IngestionJobDetail", "IngestionJobId", "IngestionJobName")
        };
        let answer = if row.stream {
            create_stream(&emulator, "ingestion-records", body.clone()).await
        } else {
            create_job(&emulator, "ingestion-records", body.clone()).await
        };
        assert_eq!(
            answer.status, 200,
            "case {}: expected the create to answer 200, got {} with {:?}",
            row.case, answer.status, answer.body
        );
        let detail = answer.body[detail_member].clone();

        let id = detail[id_member].as_str().unwrap_or_default().to_string();
        assert!(
            is_ingestion_id(&id),
            "case {}: expected a minted id the model admits, got {id:?}",
            row.case
        );
        let resource = if row.stream {
            "ingestion-stream"
        } else {
            "ingestion-job"
        };
        assert_eq!(
            detail["Arn"].as_str(),
            Some(
                format!(
                    "arn:aws:es:{REGION}:{ACCOUNT}:domain/ingestion-records/{resource}/{id}"
                )
                .as_str()
            ),
            "case {}: expected the ARN to be built over the domain and the id, got {detail:?}",
            row.case
        );
        assert_eq!(
            detail["DomainName"].as_str(),
            Some("ingestion-records"),
            "case {}: expected the record to name the domain it belongs to, got {detail:?}",
            row.case
        );
        assert_eq!(
            detail["DomainArn"].as_str(),
            Some(format!("arn:aws:es:{REGION}:{ACCOUNT}:domain/ingestion-records").as_str()),
            "case {}: expected the record to name the domain's ARN, got {detail:?}",
            row.case
        );
        assert_eq!(
            detail["Source"], body["Source"],
            "case {}: expected the source to round-trip unchanged, got {detail:?}",
            row.case
        );
        assert_eq!(
            detail["FailureIndexName"].as_str(),
            row.failure_index,
            "case {}: expected the failure index to be reported exactly when the request \
             named it, got {detail:?}",
            row.case
        );
        assert_eq!(
            (detail["Status"].as_str(), detail["State"].as_str()),
            (Some("CREATING"), Some("STARTING")),
            "case {}: expected the transient status and state a create answers with, got \
             {detail:?}",
            row.case
        );
        assert_eq!(
            counted(&detail),
            (0, 0, 0),
            "case {}: expected a create to have accounted for no object yet, got {detail:?}",
            row.case
        );
        assert_eq!(
            detail["CreatedAt"], detail["UpdatedAt"],
            "case {}: expected nothing to have moved the record yet, got {detail:?}",
            row.case
        );
        if row.stream {
            assert_eq!(
                detail["RoleArn"].as_str(),
                Some(ROLE_ARN),
                "case {}: expected the stream to report the role it assumes, got {detail:?}",
                row.case
            );
        }

        // The round trip: the read reports the record the create stored, member for member,
        // for every member no later write moves.
        let read = if row.stream {
            get_stream(&emulator, "ingestion-records", &id).await
        } else {
            get_job(&emulator, "ingestion-records", &id).await
        };
        assert_eq!(
            read.status, 200,
            "case {} read back: expected 200, got {} with {:?}",
            row.case, read.status, read.body
        );
        let stored = read.body[detail_member].clone();
        for member in [
            id_member,
            name_member,
            "Arn",
            "DomainArn",
            "DomainName",
            "IndexName",
            "FailureIndexName",
            "Source",
            "CreatedAt",
        ] {
            assert_eq!(
                stored[member], detail[member],
                "case {} read back: expected {member} to be what the create reported, got \
                 {stored:?}",
                row.case
            );
        }

        // ... and so does the listing, which is answered from the same record.
        let listed = if row.stream {
            list_streams(&emulator, "ingestion-records", "").await
        } else {
            list_jobs(&emulator, "ingestion-records", "").await
        };
        let summaries = if row.stream {
            "IngestionStreamSummaries"
        } else {
            "IngestionJobSummaries"
        };
        let row_of = listed.body[summaries]
            .as_array()
            .cloned()
            .unwrap_or_default()
            .into_iter()
            .find(|summary| summary[id_member].as_str() == Some(id.as_str()))
            .unwrap_or(Value::Null);
        for member in [id_member, name_member, "Arn", "IndexName", "CreatedAt"] {
            assert_eq!(
                row_of[member], detail[member],
                "case {} listed: expected {member} to be what the create reported, got \
                 {row_of:?}",
                row.case
            );
        }
    }
}

/// RULE: each ingestion listing reports the domain's set in creation order, pages it by the
/// token it handed out, and refuses a token it never issued.
#[tokio::test]
async fn an_ingestion_listing_pages_its_set_in_creation_order_and_refuses_a_stray_token() {
    let emulator = Emulator::new();
    ingesting_domain(&emulator, "ingestion-listing").await;

    // A domain nobody has created an ingestion on reports the EMPTY list, not an absent
    // member and not somebody else's records.
    assert_eq!(
        list_streams(&emulator, "ingestion-listing", "").await.body["IngestionStreamSummaries"],
        json!([]),
        "case ListIngestionStreams(empty): expected no streams"
    );
    assert_eq!(
        list_jobs(&emulator, "ingestion-listing", "").await.body["IngestionJobSummaries"],
        json!([]),
        "case ListIngestionJobs(empty): expected no jobs"
    );

    let mut created = Vec::new();
    for index in 0..3 {
        let answer = create_stream(
            &emulator,
            "ingestion-listing",
            json!({
                "IngestionStreamName": format!("listed-{index}"),
                "IndexName": "listed",
                "RoleArn": ROLE_ARN,
                "Source": { "S3": { "SqsArn": SQS_ARN } },
            }),
        )
        .await;
        assert_eq!(
            answer.status, 200,
            "case the create of listed-{index}: expected 200, got {} with {:?}",
            answer.status, answer.body
        );
        created.push(
            answer.body["IngestionStreamDetail"]["IngestionStreamId"]
                .as_str()
                .expect("the create answers the stream's id")
                .to_string(),
        );
    }

    // The whole set, in the order the streams were created.
    let all = list_streams(&emulator, "ingestion-listing", "").await;
    let reported = listed_ids(&all, "IngestionStreamSummaries", "IngestionStreamId");
    assert_eq!(
        reported, created,
        "case ListIngestionStreams(all): expected the creation order, got {reported:?}"
    );
    assert!(
        all.body["NextToken"].is_null(),
        "case ListIngestionStreams(all): expected no token once the page ended the listing, \
         got {:?}",
        all.body["NextToken"]
    );

    // A page the request bounded, and the token that resumes it where it stopped.
    let page = list_streams(&emulator, "ingestion-listing", "?maxResults=2").await;
    let first = listed_ids(&page, "IngestionStreamSummaries", "IngestionStreamId");
    assert_eq!(
        first,
        created[..2].to_vec(),
        "case ListIngestionStreams(maxResults=2): expected the first two in creation order, \
         got {first:?}"
    );
    assert_eq!(
        page.body["NextToken"].as_str(),
        Some(created[2].as_str()),
        "case ListIngestionStreams(maxResults=2): expected the token to name the stream the \
         next page starts at, got {:?}",
        page.body["NextToken"]
    );
    let next = list_streams(
        &emulator,
        "ingestion-listing",
        &format!("?maxResults=2&nextToken={}", created[2]),
    )
    .await;
    let rest = listed_ids(&next, "IngestionStreamSummaries", "IngestionStreamId");
    assert_eq!(
        rest,
        vec![created[2].clone()],
        "case ListIngestionStreams(nextToken): expected the page to resume where the previous \
         one stopped, got {rest:?}"
    );
    assert!(
        next.body["NextToken"].is_null(),
        "case ListIngestionStreams(nextToken): expected no token once the page ended the \
         listing, got {:?}",
        next.body["NextToken"]
    );

    // A token this operation never handed out names no place in the set.
    for (case, answer) in [
        (
            "ListIngestionStreams(stray token)",
            list_streams(&emulator, "ingestion-listing", "?nextToken=notatoken").await,
        ),
        (
            "ListIngestionJobs(stray token)",
            list_jobs(&emulator, "ingestion-listing", "?nextToken=notatoken").await,
        ),
    ] {
        assert_eq!(
            answer.status, 400,
            "case {case}: expected the malformed-request refusal, got {} with {:?}",
            answer.status, answer.body
        );
        assert_eq!(
            error_code(&answer),
            "ValidationException",
            "case {case}: expected the modelled refusal, got {:?}",
            answer.body
        );
    }
}

/// RULE: every ingestion operation resolves the domain the request URI addresses before
/// anything else, and then the id it addresses in that domain — so a name no domain of the
/// account answers for, and an id that domain holds no ingestion under, are both the
/// missing-resource refusal.
#[tokio::test]
async fn an_ingestion_call_resolves_the_domain_and_then_the_id_it_addresses() {
    let emulator = Emulator::new();
    ingesting_domain(&emulator, "ingestion-refusals").await;
    let drawn = "aaaaaaaaaaaaaaaaaaaa";

    let absent_domain = vec![
        (
            "CreateIngestionJob",
            create_job(
                &emulator,
                "no-such-domain",
                json!({
                    "IngestionJobName": "orphan",
                    "IndexName": "orphan",
                    "Source": { "S3": { "Bucket": "ingestion-source" } },
                }),
            )
            .await,
        ),
        (
            "CreateIngestionStream",
            create_stream(
                &emulator,
                "no-such-domain",
                json!({
                    "IngestionStreamName": "orphan",
                    "IndexName": "orphan",
                    "RoleArn": ROLE_ARN,
                    "Source": { "S3": { "SqsArn": SQS_ARN } },
                }),
            )
            .await,
        ),
        (
            "GetIngestionJob",
            get_job(&emulator, "no-such-domain", drawn).await,
        ),
        (
            "GetIngestionStream",
            get_stream(&emulator, "no-such-domain", drawn).await,
        ),
        (
            "ListIngestionJobs",
            list_jobs(&emulator, "no-such-domain", "").await,
        ),
        (
            "ListIngestionStreams",
            list_streams(&emulator, "no-such-domain", "").await,
        ),
        (
            "CancelIngestionJob",
            cancel_job(&emulator, "no-such-domain", drawn).await,
        ),
        (
            "DeleteIngestionStream",
            delete_stream(&emulator, "no-such-domain", drawn).await,
        ),
    ];
    for (case, answer) in absent_domain {
        assert_eq!(
            answer.status, RECORDED_NOT_FOUND_STATUS,
            "case {case} on a domain the account does not hold: expected HTTP \
             {RECORDED_NOT_FOUND_STATUS}, got {} with {:?}",
            answer.status, answer.body
        );
        assert_eq!(
            error_code(&answer),
            "ResourceNotFoundException",
            "case {case} on a domain the account does not hold: expected the missing-resource \
             refusal, got {:?}",
            answer.body
        );
        assert_eq!(
            answer.body["message"].as_str(),
            Some("Domain not found: no-such-domain"),
            "case {case} on a domain the account does not hold: expected the service's \
             missing-domain sentence, got {:?}",
            answer.body
        );
    }

    let absent_id = vec![
        (
            "GetIngestionJob",
            get_job(&emulator, "ingestion-refusals", drawn).await,
        ),
        (
            "GetIngestionStream",
            get_stream(&emulator, "ingestion-refusals", drawn).await,
        ),
        (
            "CancelIngestionJob",
            cancel_job(&emulator, "ingestion-refusals", drawn).await,
        ),
        (
            "DeleteIngestionStream",
            delete_stream(&emulator, "ingestion-refusals", drawn).await,
        ),
    ];
    for (case, answer) in absent_id {
        assert_eq!(
            answer.status, RECORDED_NOT_FOUND_STATUS,
            "case {case} on an id the domain holds nothing under: expected HTTP \
             {RECORDED_NOT_FOUND_STATUS}, got {} with {:?}",
            answer.status, answer.body
        );
        assert_eq!(
            error_code(&answer),
            "ResourceNotFoundException",
            "case {case} on an id the domain holds nothing under: expected the \
             missing-resource refusal, got {:?}",
            answer.body
        );
        assert!(
            answer.body["message"]
                .as_str()
                .is_some_and(|message| message.contains(drawn)),
            "case {case} on an id the domain holds nothing under: expected the refusal to name \
             the id, got {:?}",
            answer.body
        );
    }
}

/// `CreateIngestionStream` for `name` on the suite's domain — the one call the name rule is
/// asserted with, so each case differs only in the name it asks for.
async fn named_stream(emulator: &Emulator, domain: &str, name: &str) -> Answer {
    create_stream(
        emulator,
        domain,
        json!({
            "IngestionStreamName": name,
            "IndexName": "named",
            "RoleArn": ROLE_ARN,
            "Source": { "S3": { "SqsArn": SQS_ARN } },
        }),
    )
    .await
}

/// RULE: an ingestion's name identifies it within its domain while it is there, so a second
/// create under that name is refused and the record keeps what it has; releasing a stream is
/// idempotent, the clock alone carries it to the status a deleted stream rests in, and the
/// name it carried is then the domain's again; a job that has come to rest offers nothing to
/// cancel.
#[tokio::test]
async fn an_ingestion_name_is_the_domains_while_it_lasts_and_a_release_is_idempotent() {
    let emulator = Emulator::new();
    ingesting_domain(&emulator, "ingestion-names").await;

    let first = named_stream(&emulator, "ingestion-names", "taken").await;
    assert_eq!(
        first.status, 200,
        "case the first create: expected 200, got {} with {:?}",
        first.status, first.body
    );
    let id = first.body["IngestionStreamDetail"]["IngestionStreamId"]
        .as_str()
        .expect("the create answers the stream's id")
        .to_string();

    let again = named_stream(&emulator, "ingestion-names", "taken").await;
    assert_eq!(
        again.status, 409,
        "case a second create under one name: expected the conflict refusal, got {} with {:?}",
        again.status, again.body
    );
    assert_eq!(
        error_code(&again),
        "ConflictException",
        "case a second create under one name: expected the modelled refusal, got {:?}",
        again.body
    );
    assert_eq!(
        list_streams(&emulator, "ingestion-names", "").await.body["IngestionStreamSummaries"]
            .as_array()
            .map(Vec::len),
        Some(1),
        "case a second create under one name: expected the refused create to mint nothing"
    );

    // Releasing the stream: it stops, and a repeat of the call is answered with the same
    // status rather than restarting a release.
    let released = delete_stream(&emulator, "ingestion-names", &id).await;
    assert_eq!(
        (released.status, released.body["Status"].as_str()),
        (200, Some("DELETING")),
        "case DeleteIngestionStream: expected the releasing status, got {} with {:?}",
        released.status,
        released.body
    );
    assert_eq!(
        released.body["IngestionStreamId"].as_str(),
        Some(id.as_str()),
        "case DeleteIngestionStream: expected it to name the stream it released, got {:?}",
        released.body
    );
    let repeated = delete_stream(&emulator, "ingestion-names", &id).await;
    assert_eq!(
        (repeated.status, repeated.body["Status"].as_str()),
        (200, Some("DELETING")),
        "case DeleteIngestionStream repeated: expected the same answer, got {} with {:?}",
        repeated.status,
        repeated.body
    );

    // The CONDITION the clock owes, looked for again until it holds rather than waited out.
    poll_until("the release landing", || async {
        get_stream(&emulator, "ingestion-names", &id).await.body["IngestionStreamDetail"]
            ["Status"]
            .as_str()
            == Some("DELETED")
    })
    .await;

    // The name a released stream carried is the domain's again.
    let reused = named_stream(&emulator, "ingestion-names", "taken").await;
    assert_eq!(
        reused.status, 200,
        "case a create under the name a released stream carried: expected 200, got {} with {:?}",
        reused.status, reused.body
    );
    assert_ne!(
        reused.body["IngestionStreamDetail"]["IngestionStreamId"].as_str(),
        Some(id.as_str()),
        "case a create under the name a released stream carried: expected a stream of its own"
    );

    // A job that has come to rest offers nothing to cancel.
    let job = create_job(
        &emulator,
        "ingestion-names",
        json!({
            "IngestionJobName": "cancelled-late",
            "IndexName": "named",
            "Source": { "S3": { "Bucket": "ingestion-source" } },
        }),
    )
    .await;
    let job_id = job.body["IngestionJobDetail"]["IngestionJobId"]
        .as_str()
        .expect("the create answers the job's id")
        .to_string();
    let cancelled = cancel_job(&emulator, "ingestion-names", &job_id).await;
    assert_eq!(
        (cancelled.status, cancelled.body["Status"].as_str()),
        (200, Some("CANCELLING")),
        "case CancelIngestionJob while it runs: expected the cancelling status, got {} with \
         {:?}",
        cancelled.status,
        cancelled.body
    );
    poll_until("the cancellation landing", || async {
        get_job(&emulator, "ingestion-names", &job_id).await.body["IngestionJobDetail"]["Status"]
            .as_str()
            == Some("CANCELLED")
    })
    .await;
    let late = cancel_job(&emulator, "ingestion-names", &job_id).await;
    assert_eq!(
        late.status, 409,
        "case CancelIngestionJob on a job at rest: expected the conflict refusal, got {} with \
         {:?}",
        late.status, late.body
    );
    assert_eq!(
        error_code(&late),
        "ConflictException",
        "case CancelIngestionJob on a job at rest: expected the modelled refusal, got {:?}",
        late.body
    );
    assert!(
        late.body["message"]
            .as_str()
            .is_some_and(|message| message.contains("CANCELLED")),
        "case CancelIngestionJob on a job at rest: expected the refusal to name the status the \
         job is in, got {:?}",
        late.body
    );
}

/// RULE: an ingestion indexes documents into the domain's own cluster, so a create addressed
/// to a domain whose cluster is not up yet is answered with the service's dependency refusal
/// — a condition that passes, which is why a caller may retry it — and mints nothing.
#[tokio::test]
async fn an_ingestion_create_is_refused_while_the_domains_cluster_is_not_up() {
    let emulator = Emulator::new();
    // NOT settled on purpose: the domain is still being provisioned, which is the condition
    // under test. Nothing here waits for a span — the create below is made at once.
    created_domain(&emulator, "ingestion-provisioning").await;

    for (case, answer) in [
        (
            "CreateIngestionJob",
            create_job(
                &emulator,
                "ingestion-provisioning",
                json!({
                    "IngestionJobName": "too-early",
                    "IndexName": "orders",
                    "Source": { "S3": { "Bucket": "ingestion-source" } },
                }),
            )
            .await,
        ),
        (
            "CreateIngestionStream",
            create_stream(
                &emulator,
                "ingestion-provisioning",
                json!({
                    "IngestionStreamName": "too-early",
                    "IndexName": "events",
                    "RoleArn": ROLE_ARN,
                    "Source": { "S3": { "SqsArn": SQS_ARN } },
                }),
            )
            .await,
        ),
    ] {
        assert_eq!(
            answer.status, 424,
            "case {case} on a domain still being provisioned: expected the dependency \
             refusal, got {} with {:?}",
            answer.status, answer.body
        );
        assert_eq!(
            error_code(&answer),
            "DependencyFailureException",
            "case {case} on a domain still being provisioned: expected the modelled refusal, \
             got {:?}",
            answer.body
        );
        assert_eq!(
            answer.body["message"].as_str(),
            Some("The domain is not available now, please try again later."),
            "case {case} on a domain still being provisioned: expected the service's \
             dependency sentence, got {:?}",
            answer.body
        );
    }

    // Nothing was minted for either refused create: the listings are still empty.
    assert_eq!(
        list_jobs(&emulator, "ingestion-provisioning", "").await.body["IngestionJobSummaries"],
        json!([]),
        "case the refused creates: expected no job to have been minted"
    );
    assert_eq!(
        list_streams(&emulator, "ingestion-provisioning", "")
            .await
            .body["IngestionStreamSummaries"],
        json!([]),
        "case the refused creates: expected no stream to have been minted"
    );
}
