// SPDX-License-Identifier: CC0-1.0

//! The `Status` a CloudFront function reports is the FUNCTION's, not the stage's — end to end
//! over HTTP.
//!
//! Every assertion goes through the router, so each case exercises routing, restXml
//! (de)serialization, the handler, the persisted state and serialization — the same path a
//! client takes.
//!
//! The rule under test: `FunctionSummary$Status` reports how far the FUNCTION has got, so the
//! stage a read addresses does not change it — that stage decides the code, the configuration,
//! the timestamps and the version token the answer carries, and nothing else. A function
//! nothing has published reports itself unpublished; from the first `PublishFunction` on, every
//! read of either of its stages reports the published status derived from the stored
//! distributions at that instant (unassociated while none attaches it), and a later write to
//! the stage a function is created in does not take it back to the unpublished one, because an
//! update is not a publish and the `LIVE` stage keeps what the publish copied.
//!
//! Recorded behaviour: a describe taken after a publish, of the stage the function was created
//! in, reports the published status — which is what makes the status the function's rather than
//! the stage's, since the model targets `Status` at a plain string and states no value list.
//!
//! Every reader of the surface is asserted for every addressable stage — `DescribeFunction`
//! naming no stage, naming each one, `ListFunctions` filtering on none and on each one, and
//! `TestFunction` of each stage at that stage's own version — plus the answers the mutations
//! themselves carry (`CreateFunction`, `PublishFunction`, `UpdateFunction`), so no reader can
//! disagree with another about where one function stands.
//!
//! The sibling [`crate::function_association_status`] covers the other half of the derivation:
//! what the status becomes while a stored distribution's cache behaviour attaches the function.
//!
//! The rows differ along what the rule generalises over: the name (both published bounds of
//! `FunctionName` and each character class its pattern admits), the comment (absent and a
//! sentence), the runtime (both values the modelled `FunctionRuntime` enum admits) and the code
//! the stage holds.
//!
//! The wire harness and the function callers are the sibling suites':
//! [`crate::distribution_lifecycle`], [`crate::function_lifecycle`],
//! [`crate::function_publish`], [`crate::function_test_run`] and [`crate::function_update`].

use smithy_server_runtime::MultiServiceRouter;

use crate::distribution_lifecycle::{call, emulator, is_version_token, Answer, API_VERSION};
use crate::function_lifecycle::{
    create_function, describe_function, member, Create, VIEWER_REQUEST_CODE,
};
use crate::function_publish::publish_function;
use crate::function_test_run::{test_function, VIEWER_REQUEST_EVENT};
use crate::function_update::{update_function, UPDATE_ETAG_HEADER};

/// The two values the modelled `FunctionStage` enum admits (`smithy_query(query="shape",
/// shape="FunctionStage")`), spelled out here so a wrong constant in the crate cannot make
/// these assertions pass.
const STAGE_DEVELOPMENT: &str = "DEVELOPMENT";
const STAGE_LIVE: &str = "LIVE";

/// The status a function nothing has published reports, and the one a published function
/// nothing attaches reports. `FunctionSummary$Status` is a plain string with no enum, so both
/// are recorded behaviour and are spelled out here rather than read from the crate.
const STATUS_UNPUBLISHED: &str = "UNPUBLISHED";
const STATUS_UNASSOCIATED: &str = "UNASSOCIATED";

/// A second runnable handler, so the code a row holds is not one script everywhere: it is the
/// shape of a viewer-request function that passes the request through unchanged.
const PASS_THROUGH_CODE: &str = "function handler(event) {\n\
     \x20   return event.request;\n\
     }\n";

/// The version token of each stage a reader addresses — a publish copies the token rather than
/// minting one, and a later update of the stage a function is created in mints one for THAT
/// stage, so the two can differ.
struct Versions {
    development: String,
    live: Option<String>,
}

// ---------------------------------------------------------------------------
// Calling the readers
// ---------------------------------------------------------------------------

/// `GET /2020-05-31/function` with the query string `query`.
async fn list_functions(router: &MultiServiceRouter, query: &str) -> Answer {
    call(
        router,
        "GET",
        &format!("/{API_VERSION}/function{query}"),
        None,
        None,
    )
    .await
}

/// Every `Status` the listing `query` reports for the function `name`, one per stage record of
/// it the page carries — asserting the page carries at least one, so a listing that reports
/// nothing cannot pass.
async fn listed_statuses(
    router: &MultiServiceRouter,
    case: &str,
    name: &str,
    query: &str,
) -> Vec<String> {
    let answer = list_functions(router, query).await;
    assert_eq!(
        answer.status, 200,
        "case {case}: expected HTTP 200 from the listing {query:?}, got {} with {}",
        answer.status, answer.raw
    );
    let statuses: Vec<String> = answer
        .root()
        .at("Items")
        .map(|items| items.children_named("FunctionSummary"))
        .unwrap_or_default()
        .into_iter()
        .filter(|summary| summary.text_at("Name").unwrap_or_default() == name)
        .map(|summary| summary.text_at("Status").unwrap_or_default().to_string())
        .collect();
    assert!(
        !statuses.is_empty(),
        "case {case}: the listing {query:?} does not carry {name}: {}",
        answer.raw
    );
    statuses
}

/// The `Status` the describe of `stage` reports for `name`.
async fn described_status(
    router: &MultiServiceRouter,
    case: &str,
    name: &str,
    stage: Option<&str>,
) -> String {
    let answer = describe_function(router, name, stage).await;
    assert_eq!(
        answer.status, 200,
        "case {case}: expected HTTP 200 describing {stage:?}, got {} with {}",
        answer.status, answer.raw
    );
    member(answer.root(), "Status", case, &answer.raw)
}

/// The `Status` the summary of a TEST of `stage` at `version` reports for `name`.
async fn tested_status(
    router: &MultiServiceRouter,
    case: &str,
    name: &str,
    stage: &str,
    version: &str,
) -> String {
    let answer = test_function(
        router,
        name,
        Some(stage),
        VIEWER_REQUEST_EVENT.as_bytes(),
        version,
    )
    .await;
    assert_eq!(
        answer.status, 200,
        "case {case}: expected HTTP 200 testing {stage} at {version:?}, got {} with {}",
        answer.status, answer.raw
    );
    answer
        .root()
        .descendant("FunctionSummary")
        .and_then(|summary| summary.text_at("Status"))
        .unwrap_or_else(|| {
            panic!(
                "case {case}: the test of {stage} carries no FunctionSummary/Status: {}",
                answer.raw
            )
        })
        .to_string()
}

// ---------------------------------------------------------------------------
// The one assertion every phase goes through
// ---------------------------------------------------------------------------

/// Assert EVERY reader of the function `name`, for every stage it holds, reports `expected`.
async fn assert_every_reader_reports(
    router: &MultiServiceRouter,
    case: &str,
    context: &str,
    name: &str,
    expected: &str,
    versions: &Versions,
) {
    let mut reported: Vec<(String, String)> = vec![
        (
            "DescribeFunction naming no stage".to_string(),
            described_status(router, case, name, None).await,
        ),
        (
            format!("DescribeFunction of {STAGE_DEVELOPMENT}"),
            described_status(router, case, name, Some(STAGE_DEVELOPMENT)).await,
        ),
        (
            format!("TestFunction of {STAGE_DEVELOPMENT}"),
            tested_status(
                router,
                case,
                name,
                STAGE_DEVELOPMENT,
                &versions.development,
            )
            .await,
        ),
    ];
    for (query, reader) in [
        (String::new(), "ListFunctions filtering on no stage"),
        (
            format!("?Stage={STAGE_DEVELOPMENT}"),
            "ListFunctions filtering on the stage a function is created in",
        ),
    ] {
        for status in listed_statuses(router, case, name, &query).await {
            reported.push((reader.to_string(), status));
        }
    }
    if let Some(live) = versions.live.as_deref() {
        reported.push((
            format!("DescribeFunction of {STAGE_LIVE}"),
            described_status(router, case, name, Some(STAGE_LIVE)).await,
        ));
        reported.push((
            format!("TestFunction of {STAGE_LIVE}"),
            tested_status(router, case, name, STAGE_LIVE, live).await,
        ));
        for status in listed_statuses(router, case, name, &format!("?Stage={STAGE_LIVE}")).await {
            reported.push((format!("ListFunctions of {STAGE_LIVE}"), status));
        }
    }

    for (reader, status) in reported {
        assert_eq!(
            status, expected,
            "case {case} ({context}): expected {reader} to report Status {expected}, got \
             {status:?}"
        );
    }
}

// ---------------------------------------------------------------------------
// The table
// ---------------------------------------------------------------------------

/// The functions the rule is asserted over. `FunctionName` is `length 1..64, pattern
/// ^[a-zA-Z0-9-_]{1,64}$` and `FunctionRuntime` admits exactly `cloudfront-js-1.0` and
/// `cloudfront-js-2.0` (`smithy_query(query="operation", operation="CreateFunction")` and
/// `smithy_query(query="shape", shape="FunctionRuntime")`), so the rows sit at both name
/// bounds, draw from each character class the pattern admits, and use each runtime — with
/// runnable code throughout, because a test run is one of the readers.
fn rows() -> Vec<Create> {
    vec![
        Create {
            case: "the shortest admissible name, no comment",
            name: "s".to_string(),
            comment: String::new(),
            runtime: "cloudfront-js-2.0",
            code: PASS_THROUGH_CODE.as_bytes().to_vec(),
            associations: Vec::new(),
            tags: Vec::new(),
        },
        Create {
            case: "the longest admissible name (64), a viewer-request script",
            name: "f".repeat(64),
            comment: "rewrites the request URI".to_string(),
            runtime: "cloudfront-js-2.0",
            code: VIEWER_REQUEST_CODE.as_bytes().to_vec(),
            associations: Vec::new(),
            tags: Vec::new(),
        },
        Create {
            case: "every character class the name pattern admits, the other runtime",
            name: "Fn_status-0_9".to_string(),
            comment: "passes the request through".to_string(),
            runtime: "cloudfront-js-1.0",
            code: PASS_THROUGH_CODE.as_bytes().to_vec(),
            associations: Vec::new(),
            tags: Vec::new(),
        },
    ]
}

// ---------------------------------------------------------------------------
// The rule
// ---------------------------------------------------------------------------

/// The status is the FUNCTION's: it is the unpublished one while nothing has published the
/// function, every reader of either stage reports the published one from the publish on, and an
/// update of the stage the function is created in does not take it back.
#[tokio::test]
async fn the_status_is_the_functions_own_whichever_stage_a_read_addresses() {
    let router = emulator();

    for create in rows() {
        let case = create.case;

        // Created: the create's own answer, and every reader, report the status of a function
        // nothing has published — the only stage it has is the one it was created in.
        let created = create_function(&router, &create.xml()).await;
        assert_eq!(
            created.status, 201,
            "case {case}: expected HTTP 201 creating the function, got {} with {}",
            created.status, created.raw
        );
        let created_status = member(created.root(), "Status", case, &created.raw);
        assert_eq!(
            created_status, STATUS_UNPUBLISHED,
            "case {case}: expected the create to report Status {STATUS_UNPUBLISHED}, got \
             {created_status:?}"
        );
        let created_etag = created.header("etag").to_string();
        assert!(
            is_version_token(&created_etag),
            "case {case}: expected the create to hand back a version token, got {created_etag:?}"
        );
        let mut versions = Versions {
            development: created_etag.clone(),
            live: None,
        };
        assert_every_reader_reports(
            &router,
            case,
            "before any publish",
            &create.name,
            STATUS_UNPUBLISHED,
            &versions,
        )
        .await;

        // The stage a never-published function does not have: there is nothing to report a
        // status for, which is what makes the stage the thing a read addresses.
        let live = describe_function(&router, &create.name, Some(STAGE_LIVE)).await;
        assert_eq!(
            live.status, 404,
            "case {case}: expected HTTP 404 describing the stage nothing published, got {} with \
             {}",
            live.status, live.raw
        );

        // Published: the publish's own answer, and every reader of EITHER stage, report the
        // published-but-unattached status.
        let published = publish_function(&router, &create.name, &created_etag).await;
        assert_eq!(
            published.status, 200,
            "case {case}: expected HTTP 200 from the publish, got {} with {}",
            published.status, published.raw
        );
        let published_status = member(published.root(), "Status", case, &published.raw);
        assert_eq!(
            published_status, STATUS_UNASSOCIATED,
            "case {case}: expected the publish to report Status {STATUS_UNASSOCIATED}, got \
             {published_status:?}"
        );
        versions.live = Some(created_etag.clone());
        assert_every_reader_reports(
            &router,
            case,
            "after the publish",
            &create.name,
            STATUS_UNASSOCIATED,
            &versions,
        )
        .await;

        // Written again: an update is not a publish, so the function is still a published one
        // and nothing takes its status back to the unpublished value — while the stage the
        // update wrote stands at a fresh version and the published stage keeps the copied one.
        let revision = Create {
            case,
            name: create.name.clone(),
            comment: format!("{} (revised)", create.comment),
            runtime: create.runtime,
            code: format!("// revised\n{PASS_THROUGH_CODE}").into_bytes(),
            associations: Vec::new(),
            tags: Vec::new(),
        };
        let updated = update_function(
            &router,
            &create.name,
            &revision,
            Some(created_etag.as_str()),
        )
        .await;
        assert_eq!(
            updated.status, 200,
            "case {case}: expected HTTP 200 from the update, got {} with {}",
            updated.status, updated.raw
        );
        let updated_status = member(updated.root(), "Status", case, &updated.raw);
        assert_eq!(
            updated_status, STATUS_UNASSOCIATED,
            "case {case}: expected the update of a published function to report Status \
             {STATUS_UNASSOCIATED}, got {updated_status:?}"
        );
        // `UpdateFunction` is the one operation of this surface that binds its version token
        // to the `ETtag` header ([`crate::function_update::UPDATE_ETAG_HEADER`]).
        let updated_etag = updated.header(UPDATE_ETAG_HEADER).to_string();
        assert!(
            is_version_token(&updated_etag),
            "case {case}: expected the update to mint a version token, got {updated_etag:?}"
        );
        assert_ne!(
            updated_etag, created_etag,
            "case {case}: expected the update to mint a version for the stage it wrote"
        );
        versions.development = updated_etag;
        assert_every_reader_reports(
            &router,
            case,
            "after an update of the stage the function was created in",
            &create.name,
            STATUS_UNASSOCIATED,
            &versions,
        )
        .await;
    }
}
