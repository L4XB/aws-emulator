// SPDX-License-Identifier: CC0-1.0

//! How a paginated list of this service ENDS a walk.
//!
//! RULE: a page filled to the size the request asked for carries a `NextToken`, whether or
//! not the store holds anything after it; the page that token names is the remainder, so a
//! filled page that had already exhausted the store leads to an EMPTY page, and that page
//! ends the walk. Only a page the store could not fill ends the walk itself, since a page
//! shorter than the size asked for cannot have another behind it.
//!
//! The rows span every paginated list this service serves — the executions of a task, the
//! tasks, the locations and a resource's tag set — walked at every page size from one to
//! one past what each holds, plus the largest page `MaxResults` models (`@range 0..100`).
//! So each row differs from the next in which store is paged and in how the page size
//! divides it: exactly, with a remainder, and not at all.
//!
//! Every case goes through the same front door a client uses: `POST /` with
//! `X-Amz-Target: FmrsService.<Operation>` and an `awsJson1_1` body, dispatched by the
//! multi-service router, so nothing reaches into the state struct.

use std::sync::Arc;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

/// The region every request in this suite signs for.
const SIGNED_REGION: &str = "us-west-2";

/// The largest page `MaxResults` admits on every list of this service (`@range 0..100`).
const MODELLED_MAX_RESULTS: usize = 100;

/// A router with just this service mounted on a fresh engine.
fn service() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(
        service_com_amazonaws_datasync_fmrsservice::EmulatedService::new(engine),
    );
    router
}

/// One `awsJson1_1` call, returning the HTTP status and the parsed response body.
async fn call(router: &MultiServiceRouter, operation: &str, body: Value) -> (u16, Value) {
    let request = http::Request::builder()
        .method("POST")
        .uri("/")
        .header("content-type", "application/x-amz-json-1.1")
        .header("x-amz-target", format!("FmrsService.{operation}"))
        .header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 Credential=AKIDDATASYNCTEST/20260101/{SIGNED_REGION}\
                 /datasync/aws4_request, SignedHeaders=host;x-amz-target, Signature=00"
            ),
        )
        .body(bytes::Bytes::from(
            serde_json::to_vec(&body).expect("the request body serializes"),
        ))
        .expect("a well-formed request");

    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let payload = response.into_body();
    let parsed = if payload.is_empty() {
        json!({})
    } else {
        serde_json::from_slice(&payload)
            .unwrap_or_else(|_| json!({ "__unparsed": String::from_utf8_lossy(&payload) }))
    };
    (status, parsed)
}

/// A call that must succeed, returning its body.
async fn ok(router: &MultiServiceRouter, operation: &str, body: Value, case: &str) -> Value {
    let (status, parsed) = call(router, operation, body).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected {operation} to answer 200, got {status} with {parsed}"
    );
    parsed
}

/// A required string member of a response body.
fn string(body: &Value, member: &str, case: &str) -> String {
    body[member]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: expected a string {member}, got {body}"))
        .to_string()
}

/// An Amazon S3 transfer location, created and returned by ARN.
async fn create_location(router: &MultiServiceRouter, bucket: &str, case: &str) -> String {
    let created = ok(
        router,
        "CreateLocationS3",
        json!({
            "S3BucketArn": format!("arn:aws:s3:::{bucket}"),
            "S3Config": { "BucketAccessRoleArn": "arn:aws:iam::000000000000:role/datasync" },
        }),
        case,
    )
    .await;
    string(&created, "LocationArn", case)
}

/// A task between two fresh locations, created and returned by ARN.
async fn create_task(router: &MultiServiceRouter, name: &str) -> String {
    let source = create_location(router, &format!("{name}-source"), name).await;
    let destination = create_location(router, &format!("{name}-destination"), name).await;
    let created = ok(
        router,
        "CreateTask",
        json!({
            "SourceLocationArn": source,
            "DestinationLocationArn": destination,
            "Name": name,
        }),
        name,
    )
    .await;
    string(&created, "TaskArn", name)
}

/// One list operation of this service, with a store of a known size behind it.
struct Paged {
    case: &'static str,
    operation: &'static str,
    /// The output member the page's items arrive in.
    items: &'static str,
    /// What every request of this walk carries beside `MaxResults` and `NextToken`.
    request: Value,
    /// How many records the store behind it holds.
    held: usize,
}

/// Three executions of one task, so the recorded shape of the rule — a history walked one
/// entry at a time — is one of the rows.
async fn executions(router: &MultiServiceRouter) -> Paged {
    let case = "the executions of one task";
    let task_arn = create_task(router, "paged-executions").await;
    for _ in 0..3 {
        let started = ok(router, "StartTaskExecution", json!({ "TaskArn": &task_arn }), case).await;
        // Reported, so the run really was started rather than assumed.
        assert!(
            started["TaskExecutionArn"].is_string(),
            "case {case:?}: expected a TaskExecutionArn, got {started}"
        );
    }
    Paged {
        case,
        operation: "ListTaskExecutions",
        items: "TaskExecutions",
        request: json!({ "TaskArn": task_arn }),
        held: 3,
    }
}

/// Four tasks, so a page size divides the store exactly, with a remainder and not at all.
async fn tasks(router: &MultiServiceRouter) -> Paged {
    for index in 0..4 {
        create_task(router, &format!("paged-task-{index}")).await;
    }
    Paged {
        case: "the account's tasks",
        operation: "ListTasks",
        items: "Tasks",
        request: json!({}),
        held: 4,
    }
}

/// Five locations, an odd count so the page sizes split it differently again.
async fn locations(router: &MultiServiceRouter) -> Paged {
    for index in 0..5 {
        create_location(router, &format!("paged-bucket-{index}"), "the account's locations").await;
    }
    Paged {
        case: "the account's locations",
        operation: "ListLocations",
        items: "Locations",
        request: json!({}),
        held: 5,
    }
}

/// A resource carrying two tags, the smallest store that still has a full page and a
/// remainder.
async fn tags(router: &MultiServiceRouter) -> Paged {
    let case = "a resource's tag set";
    let arn = create_location(router, "paged-tagged", case).await;
    ok(
        router,
        "TagResource",
        json!({
            "ResourceArn": &arn,
            "Tags": [
                { "Key": "tier", "Value": "gold" },
                { "Key": "owner", "Value": "platform" },
            ],
        }),
        case,
    )
    .await;
    Paged {
        case,
        operation: "ListTagsForResource",
        items: "Tags",
        request: json!({ "ResourceArn": arn }),
        held: 2,
    }
}

/// The page sizes a walk of `paged` at `page_size` must produce.
///
/// Full pages until the store runs out, and then — only where the last full page exhausted
/// it — the empty page its token leads to.
fn expected_pages(held: usize, page_size: usize) -> Vec<usize> {
    let mut pages = Vec::new();
    let mut left = held;
    loop {
        let page = left.min(page_size);
        pages.push(page);
        left -= page;
        if page < page_size {
            return pages;
        }
    }
}

/// Walk `paged` at `page_size` and report the size of each page, asserting on the way that
/// every page but the last carried a token and the last carried none.
async fn walk(router: &MultiServiceRouter, paged: &Paged, page_size: usize) -> Vec<usize> {
    let case = format!("{} at MaxResults={page_size}", paged.case);
    let mut sizes = Vec::new();
    let mut token: Option<String> = None;
    loop {
        let mut request = paged.request.clone();
        request["MaxResults"] = json!(page_size);
        if let Some(token) = &token {
            request["NextToken"] = json!(token);
        }
        let page = ok(router, paged.operation, request, &case).await;
        let items = page[paged.items].as_array().cloned().unwrap_or_else(|| {
            panic!("case {case:?}: expected a {} list, got {page}", paged.items)
        });
        assert!(
            items.len() <= page_size,
            "case {case:?}: a page carried {count} entries, more than MaxResults, in {page}",
            count = items.len()
        );
        sizes.push(items.len());
        token = page["NextToken"].as_str().map(ToString::to_string);
        if token.is_none() {
            return sizes;
        }
        assert!(
            sizes.len() <= paged.held + 2,
            "case {case:?}: the walk did not end after {count} pages",
            count = sizes.len()
        );
    }
}

/// RULE: a page filled to the size asked for carries a `NextToken` whether or not anything
/// is left after it, and the page that token names is the remainder — empty, and tokenless,
/// when the filled page had already exhausted the store.
#[tokio::test]
async fn a_full_page_carries_a_token_and_the_page_it_names_ends_the_walk() {
    for row in 0..4 {
        let router = service();
        let paged = match row {
            0 => executions(&router).await,
            1 => tasks(&router).await,
            2 => locations(&router).await,
            _ => tags(&router).await,
        };

        // Every page size that can split what is held, plus one past it.
        for page_size in 1..=paged.held + 1 {
            let case = format!("{} at MaxResults={page_size}", paged.case);
            let expected = expected_pages(paged.held, page_size);
            let actual = walk(&router, &paged, page_size).await;
            assert_eq!(
                actual, expected,
                "case {case:?}: expected pages of {expected:?}, walked pages of {actual:?}"
            );
        }

        // And the largest page the member models, which no store here fills: one page, no
        // token, so a page the store could not fill ends the walk itself.
        let case = format!("{} at MaxResults={MODELLED_MAX_RESULTS}", paged.case);
        let actual = walk(&router, &paged, MODELLED_MAX_RESULTS).await;
        assert_eq!(
            actual,
            vec![paged.held],
            "case {case:?}: expected one page holding everything, walked pages of {actual:?}"
        );
    }
}
