// SPDX-License-Identifier: CC0-1.0

//! The finished scan of an image pushed into a repository the REGISTRY's own scanning
//! configuration asks to be scanned on push is announced on the default EventBridge bus and
//! routed by what it reports — through the WHOLE emulator.
//!
//! The RULE under test: **an image pushed into a repository that scanning is configured for
//! on push by EITHER standing instruction — the repository's own
//! `imageScanningConfiguration.scanOnPush` ("if set to `true`, images will be scanned after
//! being pushed"), or a `SCAN_ON_PUSH` rule of the registry's `BASIC` scanning configuration
//! whose repository filters cover it ("when the `BASIC` scan type is specified, the
//! `SCAN_ON_PUSH` scan frequency is supported", `RegistryScanningRule$scanFrequency`) — is
//! scanned, and the run that finishes is announced once on the account's default EventBridge
//! bus (`source` `aws.ecr`, `detail-type` `ECR Image Scan`) carrying the repository, the
//! image's digest, that image's tags and the terminal status the run ended in, every one read
//! off the stored run; EventBridge routes that announcement by its CONTENT, so a rule whose
//! `EventPattern` names the status the run ended in delivers it to its targets while a rule
//! naming the other terminal status of the vocabulary delivers nothing — and a repository
//! NEITHER instruction covers is not scanned at all, so there is no run to announce for
//! it.**
//!
//! Three services have to agree for that to hold (Amazon ECR scans and announces, EventBridge
//! routes and delivers, Amazon SQS holds what arrived), so this suite lives here. What only
//! this suite reaches, beside the siblings
//! [`super::ecr_scan_on_push_event_reaches_its_queue_target`] (the repository's own flag, the
//! announcement member for member) and
//! [`super::ecr_scan_on_push_event_reaches_a_rule_scoped_queue_target`] (the layer-upload
//! push and the scoping of the queue's grant), is the OTHER standing instruction — the
//! registry-wide scanning configuration, which no cross-service suite drives — and the
//! routing of an announcement by the terminal `scan-status` it carries, which is what a client
//! that reacts only to one outcome writes its pattern on.
//!
//! The rows differ along what the rule generalises over: which standing instruction asks for
//! the scan (a registry filter covering a namespace through its wildcard, a registry filter
//! naming one repository exactly, the repository's own flag), what the repository's own flag
//! says while the registry's instruction decides (false, unset), whether the push carries a
//! tag, and the boundary — a repository no filter matches, and a repository whose name is a
//! namespace filter's prefix without the separator that filter matches past.
//!
//! Nothing here sleeps for an announcement: it POLLS the queues, exactly as a client does, and
//! every "nothing was delivered" read is made at the instant an announcement that IS owed has
//! already arrived, rather than after a span of the clock.

use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::ecr_scan_on_push_event_reaches_its_queue_target::{
    authorization, ecr, events, member, push, queue, router, sqs, target, DEFAULT_BUS,
    DELIVERY_DEADLINE, ECR_TARGET_PREFIX, POLL_INTERVAL, REGION, SOURCE,
};

/// The `detail-type` Amazon ECR announces a finished image scan under, spelled out here
/// rather than imported from the service crate, so a wrong constant in the implementation
/// cannot make this suite pass.
const IMAGE_SCAN: &str = "ECR Image Scan";

/// The terminal `ScanStatus` a basic scan ends in when it could not examine the image. A basic
/// scan reports the vulnerabilities of the operating-system packages in an image's filesystem,
/// so a manifest that declares no filesystem layer at all is nothing it can examine.
const FAILED: &str = "FAILED";

/// The other terminal `ScanStatus` of the vocabulary — the status whose findings are a
/// statement about the image — which none of the images pushed here can reach, and which the
/// rule that filters on it therefore never receives.
const COMPLETE: &str = "COMPLETE";

/// The scan type Amazon ECR performs itself, and the scan frequency that asks for every push
/// into a covered repository to be scanned (`RegistryScanningRule$scanFrequency`).
const BASIC: &str = "BASIC";
const SCAN_ON_PUSH: &str = "SCAN_ON_PUSH";

/// The `filterType` a scanning repository filter takes.
const WILDCARD: &str = "WILDCARD";

/// The registry-wide rule's filter that covers a NAMESPACE of repositories through the
/// wildcard, and the one that names a single repository exactly.
const NAMESPACE_FILTER: &str = "sim-reg-scan-ns/*";
const EXACT_FILTER: &str = "sim-reg-scan-named";

/// The refusal an image nothing has scanned answers a read of its findings with.
const SCAN_NOT_FOUND: &str = "ScanNotFoundException";

/// One repository of the table: how scanning is configured for it, and whether a push into it
/// is therefore scanned and announced.
struct Row<'a> {
    /// What the row is about, named in every assertion it makes.
    case: &'a str,
    /// The repository the row pushes its image into — its own, so no row depends on another.
    repository: &'a str,
    /// What the create's `imageScanningConfiguration.scanOnPush` says, or `None` where the
    /// create names no scanning configuration at all.
    scan_on_push: Option<bool>,
    /// Whether either standing instruction asks for a push into this repository to be
    /// scanned, which is what decides whether there is a finished run to announce.
    scanned: bool,
    /// The rule matching this repository's scan announcements, and the queue it targets.
    rule: &'a str,
    queue_name: &'a str,
    /// The tag the push carries, where it carries one. An untagged image carries none, which
    /// the announcement states as an empty list.
    tag: Option<&'a str>,
}

/// Every repository the first test drives, differing along the instruction that asks for the
/// scan and along the boundary of the registry filters.
fn table() -> Vec<Row<'static>> {
    vec![
        Row {
            case: "a repository a registry namespace filter covers, configured for nothing \
                   itself",
            repository: "sim-reg-scan-ns/app",
            scan_on_push: None,
            scanned: true,
            rule: "ecr-reg-scan-ns-app",
            queue_name: "ecr-reg-scan-ns-app",
            tag: Some("v1"),
        },
        Row {
            case: "a repository a registry filter names exactly, with its own flag false",
            repository: EXACT_FILTER,
            scan_on_push: Some(false),
            scanned: true,
            rule: "ecr-reg-scan-named",
            queue_name: "ecr-reg-scan-named",
            tag: None,
        },
        Row {
            case: "a repository only its own scanning configuration asks for",
            repository: "sim-reg-scan-flagged",
            scan_on_push: Some(true),
            scanned: true,
            rule: "ecr-reg-scan-flagged",
            queue_name: "ecr-reg-scan-flagged",
            tag: Some("release"),
        },
        Row {
            case: "a repository neither instruction covers",
            repository: "sim-reg-scan-elsewhere",
            scan_on_push: Some(false),
            scanned: false,
            rule: "ecr-reg-scan-elsewhere",
            queue_name: "ecr-reg-scan-elsewhere",
            tag: Some("v1"),
        },
        Row {
            // The boundary of the namespace filter: it matches the names PAST the separator
            // it ends in, and the prefix on its own is not one of them.
            case: "a repository whose name is the namespace filter's prefix alone",
            repository: "sim-reg-scan-ns",
            scan_on_push: None,
            scanned: false,
            rule: "ecr-reg-scan-ns",
            queue_name: "ecr-reg-scan-ns",
            tag: None,
        },
    ]
}

/// An ENABLED rule on the default bus matching the finished scans of `repository`, filtered
/// to the terminal status `scan_status` where one is named, with no target yet.
async fn rule(
    router: &MultiServiceRouter,
    case: &str,
    name: &str,
    repository: &str,
    scan_status: Option<&str>,
) {
    let mut detail = json!({"repository-name": [repository]});
    if let Some(status) = scan_status {
        detail["scan-status"] = json!([status]);
    }
    events(
        router,
        case,
        "PutRule",
        &json!({
            "Name": name,
            "EventBusName": DEFAULT_BUS,
            "EventPattern": json!({
                "source": [SOURCE],
                "detail-type": [IMAGE_SCAN],
                "detail": detail,
            })
            .to_string(),
            "State": "ENABLED",
        }),
    )
    .await;
}

/// Every envelope now waiting on the queue at `url`.
async fn drain(router: &MultiServiceRouter, case: &str, url: &str) -> Vec<Value> {
    let received = sqs(
        router,
        case,
        "ReceiveMessage",
        &json!({"QueueUrl": url, "MaxNumberOfMessages": 10}),
    )
    .await;
    received["Messages"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .map(|message| {
            let raw = message["Body"].as_str().unwrap_or_default();
            serde_json::from_str::<Value>(raw).unwrap_or(Value::Null)
        })
        .collect()
}

/// Collect envelopes off the queue at `url` until one naming the image `digest` has arrived or
/// [`DELIVERY_DEADLINE`] passes, and answer the one that names it.
async fn announcement_of(
    router: &MultiServiceRouter,
    case: &str,
    url: &str,
    digest: &str,
) -> Value {
    let deadline = tokio::time::Instant::now() + DELIVERY_DEADLINE;
    let mut arrived: Vec<Value> = Vec::new();
    loop {
        arrived.extend(drain(router, case, url).await);
        let found = arrived
            .iter()
            .find(|envelope| envelope.pointer("/detail/image-digest") == Some(&json!(digest)));
        if let Some(found) = found {
            return found.clone();
        }
        assert!(
            tokio::time::Instant::now() < deadline,
            "case {case:?}: expected an {IMAGE_SCAN:?} announcement naming the pushed image \
             {digest}, got {arrived:?}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// One Amazon ECR call that may be REFUSED, answering the status and the parsed body — the
/// shared harness asserts a 200, and a read of a scan nothing started is a refusal.
async fn ecr_answer(router: &MultiServiceRouter, operation: &str, body: &Value) -> (u16, Value) {
    let request = http::Request::builder()
        .method("POST")
        .uri("/")
        .header("host", format!("ecr.{REGION}.amazonaws.com"))
        .header("authorization", authorization("ecr"))
        .header("content-type", "application/x-amz-json-1.1")
        .header("x-amz-target", format!("{ECR_TARGET_PREFIX}.{operation}"))
        .body(Bytes::from(body.to_string()))
        .expect("the test request is well formed");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let parsed = if response.body().is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(response.body()).unwrap_or(Value::Null)
    };
    (status, parsed)
}

/// The error code a refusal names, read off the `__type` an awsJson error document carries,
/// without the namespace it may be qualified by.
fn error_code(body: &Value) -> String {
    body.get("__type")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .rsplit(['#', '/'])
        .next()
        .unwrap_or_default()
        .to_string()
}

/// The findings read of the image `digest` in `repository`.
async fn findings(router: &MultiServiceRouter, repository: &str, digest: &str) -> (u16, Value) {
    ecr_answer(
        router,
        "DescribeImageScanFindings",
        &json!({"repositoryName": repository, "imageId": {"imageDigest": digest}}),
    )
    .await
}

/// RULE: a push into a repository the REGISTRY's scanning configuration asks to be scanned on
/// push is scanned and announced exactly like one the repository's own flag asks for, and a
/// push into a repository neither instruction covers is not scanned, so nothing is announced
/// for it.
///
/// Nothing here waits a fixed span for a delivery that must NOT happen: every row is pushed
/// first, so the arrival of the announcements that ARE owed is the instant at which the pushes
/// have been scanned, routed and delivered — and every "received nothing" read is made there.
#[tokio::test]
async fn a_push_the_registrys_scanning_configuration_asks_for_is_announced() {
    let router = router();
    let rows = table();

    // The registry-wide instruction: basic scanning, on push, over one namespace and one
    // repository named exactly. It is installed BEFORE the repositories exist, the way a
    // registry-wide setting applies to whatever the registry comes to hold.
    ecr(
        &router,
        "the registry's scanning configuration",
        "PutRegistryScanningConfiguration",
        &json!({
            "scanType": BASIC,
            "rules": [{
                "scanFrequency": SCAN_ON_PUSH,
                "repositoryFilters": [
                    {"filter": NAMESPACE_FILTER, "filterType": WILDCARD},
                    {"filter": EXACT_FILTER, "filterType": WILDCARD},
                ],
            }],
        }),
    )
    .await;

    let mut queues: Vec<String> = Vec::new();
    for row in &rows {
        let mut create = json!({"repositoryName": row.repository});
        if let Some(flag) = row.scan_on_push {
            create["imageScanningConfiguration"] = json!({"scanOnPush": flag});
        }
        ecr(&router, row.case, "CreateRepository", &create).await;

        // What the registry REPORTS is in force on this repository is the instruction the
        // push below follows, so the two can never disagree.
        let reported = ecr(
            &router,
            row.case,
            "BatchGetRepositoryScanningConfiguration",
            &json!({"repositoryNames": [row.repository]}),
        )
        .await;
        let on_push = reported
            .pointer("/scanningConfigurations/0/scanOnPush")
            .cloned()
            .unwrap_or(Value::Null);
        assert_eq!(
            on_push,
            json!(row.scanned),
            "case {:?}: expected the scanning configuration reported for {} to say scanOnPush \
             {}, got {reported}",
            row.case,
            row.repository,
            row.scanned
        );

        let (url, arn) = queue(&router, row.case, row.queue_name).await;
        rule(&router, row.case, row.rule, row.repository, None).await;
        target(&router, row.case, row.rule, &arn).await;
        queues.push(url);
    }

    // Every push first, so the reads below are all made at one instant of the delivery.
    let mut digests: Vec<String> = Vec::new();
    for row in &rows {
        digests.push(push(&router, row.case, row.repository, "only", row.tag).await);
    }

    for ((row, url), digest) in rows.iter().zip(&queues).zip(&digests) {
        if !row.scanned {
            continue;
        }
        let envelope = announcement_of(&router, row.case, url, digest).await;

        // The status the announcement reports is the one the stored run reads back as.
        let (status, read) = findings(&router, row.repository, digest).await;
        assert_eq!(
            status, 200,
            "case {:?}: expected the scan the push started to read back, got {status} with \
             {read}",
            row.case
        );
        let reported_status = member(row.case, &read, "/imageScanStatus/status");
        assert_eq!(
            reported_status, FAILED,
            "case {:?}: a manifest that declares no filesystem layer is nothing a basic scan \
             can examine, so its run must end {FAILED}, got {reported_status}",
            row.case
        );
        let expected_tags: Vec<&str> = row.tag.into_iter().collect();
        for (pointer, expected) in [
            ("/source", json!(SOURCE)),
            ("/detail-type", json!(IMAGE_SCAN)),
            ("/account", json!(engine::EMULATOR_ACCOUNT_ID)),
            ("/region", json!(REGION)),
            ("/detail/repository-name", json!(row.repository)),
            ("/detail/image-digest", json!(digest)),
            ("/detail/image-tags", json!(expected_tags)),
            ("/detail/scan-status", json!(reported_status)),
            ("/detail/finding-severity-counts", json!({})),
        ] {
            let actual = envelope.pointer(pointer).cloned().unwrap_or(Value::Null);
            assert_eq!(
                actual, expected,
                "case {:?}: expected {pointer} of the announcement to be {expected}, got \
                 {actual} in {envelope}",
                row.case
            );
        }
    }

    // The boundary, read at that same instant: no instruction covers these repositories, so
    // the push started no run — nothing was announced, and the image reports no scan.
    for ((row, url), digest) in rows.iter().zip(&queues).zip(&digests) {
        if row.scanned {
            continue;
        }
        let delivered = drain(&router, row.case, url).await;
        assert!(
            delivered.is_empty(),
            "case {:?}: no scanning instruction covers {}, so a push into it must announce \
             nothing, got {delivered:?}",
            row.case,
            row.repository
        );
        let (status, refused) = findings(&router, row.repository, digest).await;
        assert_eq!(
            status, 400,
            "case {:?}: expected the read of a scan nothing started to be refused, got \
             {status} with {refused}",
            row.case
        );
        assert_eq!(
            error_code(&refused),
            SCAN_NOT_FOUND,
            "case {:?}: expected the refusal to name {SCAN_NOT_FOUND}, got {refused}",
            row.case
        );
    }
}

/// RULE: the announcement carries the terminal status the run ended in, so EventBridge routes
/// it by that status — a rule whose pattern names the status the run reached receives it, and
/// a rule whose pattern names the other terminal status of the vocabulary receives nothing.
///
/// The "received nothing" read is made at the instant the rule that DOES match has already
/// received the same announcement, so it never stands in for a wait.
#[tokio::test]
async fn an_announcement_is_routed_by_the_status_its_run_ended_in() {
    let case = "two rules on one repository, filtered to the two terminal statuses";
    let router = router();
    let repository = "sim-reg-scan-status";

    let (reached_url, reached_arn) = queue(&router, case, "ecr-reg-scan-status-failed").await;
    let (other_url, other_arn) = queue(&router, case, "ecr-reg-scan-status-complete").await;

    ecr(
        &router,
        case,
        "CreateRepository",
        &json!({
            "repositoryName": repository,
            "imageScanningConfiguration": {"scanOnPush": true},
        }),
    )
    .await;

    // Both rules are targeted before the push, so neither can miss an announcement for want
    // of a target: the only thing that differs is the status each pattern names.
    rule(&router, case, "ecr-scan-status-failed", repository, Some(FAILED)).await;
    target(&router, case, "ecr-scan-status-failed", &reached_arn).await;
    rule(
        &router,
        case,
        "ecr-scan-status-complete",
        repository,
        Some(COMPLETE),
    )
    .await;
    target(&router, case, "ecr-scan-status-complete", &other_arn).await;

    let digest = push(&router, case, repository, "status", Some("v1")).await;
    let envelope = announcement_of(&router, case, &reached_url, &digest).await;
    let actual = envelope
        .pointer("/detail/scan-status")
        .cloned()
        .unwrap_or(Value::Null);
    assert_eq!(
        actual,
        json!(FAILED),
        "case {case:?}: the rule filtered to {FAILED} must receive the announcement of a run \
         that ended there, got {envelope}"
    );

    let withheld = drain(&router, case, &other_url).await;
    assert!(
        withheld.is_empty(),
        "case {case:?}: a rule filtered to {COMPLETE} must receive none of a run that ended \
         {FAILED}, got {withheld:?}"
    );
}
