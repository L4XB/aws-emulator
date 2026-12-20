// SPDX-License-Identifier: CC0-1.0

//! Cover for the input refusals CodeBuild words ITSELF rather than through the shared Smithy
//! constraint report, driven over the wire the router serves: `POST /` with
//! `X-Amz-Target: CodeBuild_20161006.<Operation>` on awsJson1_1.
//!
//! The rule under test, in one sentence: where a request breaks a bound the model states on a
//! member CodeBuild has a sentence of its OWN for, the refusal is that sentence — the status
//! (400) and the class (`InvalidInputException`) are the same either way, and only the words
//! differ, so a client keying on the documented text is what the words are for. Five such
//! members, each with the sentence it states and nothing of the generated constraint report:
//!
//! * a value where a BUILD's id belongs that is empty (`Build ID cannot be empty`);
//! * an input list of report or report-group ARNs a request leaves empty (`The input <kind>
//!   list cannot be empty.`);
//! * the ARN a resource policy is attached to, which an empty value is no more of a one than
//!   any other value that is no resource ARN (`Resource ARN is invalid`);
//! * a continuation token a listing cannot resume at, the empty one included (`Invalid
//!   continuation token specified.`);
//! * a page size outside the range the model pins on `maxResults`, quoted back as the request
//!   asked for it (`Invalid maxResults specified: <value>`) on the reads that list the
//!   resources SHARED with the account, while every other paginated read states the modelled
//!   constraint report.
//!
//! Each table spans its class — every member and every operation the rule reaches, both ends
//! of a bound and one past each, and both layers that can see the value — with the control
//! rows that show what the rule does NOT reword: a sibling kind of identifier with a sentence
//! of its own, a list whose sentence is not recorded, and the paginated reads whose page size
//! the modelled constraint report states.

use serde_json::{json, Value};
use service_com_amazonaws_codebuild_codebuild_20161006::state;
use smithy_server_runtime::MultiServiceRouter;

use super::project_build_lifecycle::{call, emulator, error_type, REGION};

/// Call `operation` with `body`, assert it was refused with 400 `InvalidInputException`, and
/// hand back the sentence it stated.
async fn refusal(
    router: &MultiServiceRouter,
    case: &str,
    operation: &str,
    body: Value,
) -> String {
    let (status, answer) = call(router, operation, body).await;
    assert_eq!(
        status, 400,
        "case {case:?}: expected 400 from {operation}, got {status} with {answer}"
    );
    assert_eq!(
        error_type(&answer),
        "InvalidInputException",
        "case {case:?}: expected InvalidInputException from {operation}, got {answer}"
    );
    answer["message"].as_str().unwrap_or_default().to_string()
}

/// RULE: an EMPTY value where a BUILD's id belongs addresses no build in any form, so it is
/// refused with CodeBuild's own sentence for that value — on every member of this service's
/// inputs that carries one, and wherever in a list of them the empty value sits.
///
/// The rows span every such member (`smithy_query(query="operation",
/// operation="BatchDeleteBuilds,BatchGetBuilds,StopBuild,RetryBuild")`: `ids` targets
/// `BuildIds` over `NonEmptyString`, `id` targets `NonEmptyString`) and each position an empty
/// entry can take in a list. The controls are the two neighbouring rules: the same member name
/// carrying a BATCH BUILD's id has its own sentence, and a list left empty altogether is a
/// request naming nothing to act on rather than a bad id.
#[tokio::test]
async fn an_empty_build_id_states_codebuilds_own_sentence() {
    let router = emulator();

    // A build id this service could really have minted, so a row that pairs the empty value
    // with a well-formed one is refused for the empty one.
    let held = "a-project:3f3ec2b3-57b1-4a16-9a6a-4a4d2b9c9a11";

    // (case, operation, the request carrying the empty value)
    let rows: [(&str, &str, Value); 7] = [
        ("the only entry of the delete", "BatchDeleteBuilds", json!({"ids": [""]})),
        (
            "the first of two entries of the delete",
            "BatchDeleteBuilds",
            json!({"ids": ["", held]}),
        ),
        (
            "the last of two entries of the delete",
            "BatchDeleteBuilds",
            json!({"ids": [held, ""]}),
        ),
        ("the only entry of the read", "BatchGetBuilds", json!({"ids": [""]})),
        (
            "the middle of three entries of the read",
            "BatchGetBuilds",
            json!({"ids": [held, "", held]}),
        ),
        ("the id a stop names", "StopBuild", json!({"id": ""})),
        ("the id a retry names", "RetryBuild", json!({"id": ""})),
    ];
    for (case, operation, body) in rows {
        let case = format!("{operation} with the empty id as {case}");
        let stated = refusal(&router, &case, operation, body).await;
        assert_eq!(
            stated,
            state::EMPTY_BUILD_ID_MESSAGE,
            "case {case:?}: expected CodeBuild's empty-build-id sentence, got {stated:?}"
        );
        for leaked in ["constraint", "ids", "length"] {
            assert!(
                !stated.contains(leaked),
                "case {case:?}: the sentence must not name {leaked:?}, got {stated:?}"
            );
        }
    }

    // The sibling kind of work a project runs, carried under the same member name: its own
    // sentence, so the two are told apart by the operation and not by the member.
    let stated = refusal(
        &router,
        "BatchGetBuildBatches with the empty id",
        "BatchGetBuildBatches",
        json!({"ids": [""]}),
    )
    .await;
    assert_eq!(
        stated,
        state::EMPTY_BUILD_BATCH_ID_MESSAGE,
        "a batch build's empty id keeps its own sentence, got {stated:?}"
    );

    // A list left empty names nothing to act on, which is another rule and another sentence.
    for operation in ["BatchDeleteBuilds", "BatchGetBuilds"] {
        let case = format!("{operation} with an empty list");
        let stated = refusal(&router, &case, operation, json!({"ids": []})).await;
        assert_eq!(
            stated, "The input build ID list cannot be empty.",
            "case {case:?}: an empty LIST names nothing to act on, got {stated:?}"
        );
    }
}

/// RULE: an input list of resource identifiers a request leaves EMPTY, or omits altogether,
/// names nothing to act on and is refused with CodeBuild's own sentence naming the KIND of
/// identifier the list holds — fixed text, with neither the member path, the size nor the
/// operation interpolated.
///
/// The rows span the report operations' two identifier lists
/// (`smithy_query(query="operation",operation="BatchGetReports,BatchGetReportGroups")`:
/// `reportArns` targets `ReportArns` and `reportGroupArns` targets `ReportGroupArns`, each
/// `@length(min: 1, max: 100)`) crossed with all three forms of "no list at all". The control
/// is a list whose sentence is not recorded, which keeps the shared constraint envelope.
#[tokio::test]
async fn an_empty_report_identifier_list_names_the_kind_it_holds() {
    let router = emulator();

    // (operation, the member that carries the list, the sentence CodeBuild states)
    let lists: [(&str, &str, &str); 2] = [
        (
            "BatchGetReports",
            "reportArns",
            "The input report arn list cannot be empty.",
        ),
        (
            "BatchGetReportGroups",
            "reportGroupArns",
            "The input report group arn list cannot be empty.",
        ),
    ];
    for (operation, member, expected) in lists {
        // (how the request names nothing, the body it sends)
        let forms: [(&str, Value); 3] = [
            ("the member omitted", json!({})),
            ("the member null", json!({ member: Value::Null })),
            ("an empty list", json!({ member: [] })),
        ];
        for (form, body) in forms {
            let case = format!("{operation} with {form}");
            let stated = refusal(&router, &case, operation, body).await;
            assert_eq!(
                stated, expected,
                "case {case:?}: expected CodeBuild's empty-list sentence, got {stated:?}"
            );
            for leaked in [member, "items", "constraint", operation] {
                assert!(
                    !stated.contains(leaked),
                    "case {case:?}: the sentence must not name {leaked:?}, got {stated:?}"
                );
            }
        }
    }

    // A list of COMMAND EXECUTION ids is bounded below the same way, and CodeBuild's sentence
    // for it is not recorded — so it keeps the shared constraint envelope naming the member
    // and the constraint it failed.
    let stated = refusal(
        &router,
        "BatchGetCommandExecutions with an empty list",
        "BatchGetCommandExecutions",
        json!({"sandboxId": "a-project:3f3ec2b3-57b1-4a16-9a6a-4a4d2b9c9a11", "commandExecutionIds": []}),
    )
    .await;
    assert!(
        stated.starts_with("1 validation error detected: "),
        "a list whose sentence is not recorded keeps the envelope, got {stated:?}"
    );
}

/// RULE: a value that is not the ARN of a resource this service attaches a resource-based
/// policy to is refused as an invalid ARN — the empty value included, which AWS reports as an
/// ARN that is not one rather than as a value too short to be one, so one value gets one
/// sentence whichever layer sees it.
///
/// The rows span every operation that addresses a resource by that member
/// (`smithy_query(query="operation",
/// operation="PutResourcePolicy,GetResourcePolicy,DeleteResourcePolicy")`: `resourceArn`
/// targets `NonEmptyString`, so the empty value is refused before a handler runs and every
/// other value by the handler) crossed with the ways a value misses the form: empty, a bare
/// name, another service's ARN, and this service's ARN of a resource kind no policy attaches
/// to. The accepted side is an ARN of each kind a policy DOES attach to, which is answered
/// from the store instead.
#[tokio::test]
async fn a_value_that_is_no_shared_resource_arn_is_refused_as_an_invalid_arn() {
    let router = emulator();

    // (case, the value sent at `resourceArn`)
    let rejected: [(&str, String); 4] = [
        ("the empty value", String::new()),
        ("a bare project name", "shared-proj".to_string()),
        (
            "another service's ARN",
            format!("arn:aws:codepipeline:{REGION}:000000000000:project/shared-proj"),
        ),
        (
            "an ARN of a resource kind no policy attaches to",
            state::build_batch_arn(REGION, "shared-proj:3f3ec2b3-57b1-4a16-9a6a-4a4d2b9c9a11"),
        ),
    ];
    for operation in ["PutResourcePolicy", "GetResourcePolicy", "DeleteResourcePolicy"] {
        for (case, value) in &rejected {
            let mut body = json!({"resourceArn": value});
            if operation == "PutResourcePolicy" {
                // The document the write carries: `@required`, so a request that omits it is
                // refused for its absence instead of for the member under test.
                body["policy"] = json!(
                    r#"{"Version":"2012-10-17","Statement":[{"Effect":"Allow","Principal":{"AWS":"000000000000"},"Action":["codebuild:BatchGetProjects"],"Resource":"*"}]}"#
                );
            }
            let case = format!("{operation} with {case}");
            let stated = refusal(&router, &case, operation, body).await;
            assert_eq!(
                stated,
                state::INVALID_RESOURCE_ARN_MESSAGE,
                "case {case:?}: expected CodeBuild's invalid-ARN sentence, got {stated:?}"
            );
        }
    }

    // An ARN of either kind a policy DOES attach to is no malformed value: this account holds
    // no such resource, which is the store's answer and a different class.
    for (case, arn) in [
        ("a project ARN", state::project_arn(REGION, "shared-proj")),
        (
            "a report group ARN",
            state::report_group_arn(REGION, "shared-group"),
        ),
    ] {
        let (status, answer) = call(&router, "GetResourcePolicy", json!({"resourceArn": arn})).await;
        assert_eq!(
            error_type(&answer),
            "ResourceNotFoundException",
            "case {case:?}: a well-formed ARN is answered from the store, got {status} with \
             {answer}"
        );
    }
}

/// RULE: a continuation token that opens no page of the listing a request asked for is refused
/// with CodeBuild's own continuation-token sentence — the EMPTY token included, on the inputs
/// whose token the model bounds below, since no token the service did not hand out opens a page
/// however long it is.
///
/// The rows span both layers that can see such a token: the inputs whose `nextToken` targets
/// `NonEmptyString`, where the empty value is refused before a handler runs
/// (`smithy_query(query="operation",operation="ListProjects,ListSharedProjects")`), and the
/// inputs whose `nextToken` is a plain `String`, where the listing itself judges it — each with
/// the empty token and a non-empty one naming no entry.
#[tokio::test]
async fn a_token_that_opens_no_page_states_codebuilds_own_sentence() {
    let router = emulator();

    // (operation, whether the model bounds that input's token below)
    let listings: [(&str, bool); 4] = [
        ("ListProjects", true),
        ("ListSharedProjects", true),
        ("ListReportGroups", false),
        ("ListSharedReportGroups", false),
    ];
    for (operation, bounded) in listings {
        for (form, token) in [("the empty token", ""), ("a token naming no entry", "no-such-entry")] {
            let case = format!("{operation} with {form} (bounded below: {bounded})");
            let stated = refusal(&router, &case, operation, json!({"nextToken": token})).await;
            assert_eq!(
                stated,
                state::INVALID_CONTINUATION_TOKEN_MESSAGE,
                "case {case:?}: expected CodeBuild's continuation-token sentence, got {stated:?}"
            );
        }
        // Without a token the first page is served: the refusal is about the token, not about
        // the listing.
        let (status, answer) = call(&router, operation, json!({})).await;
        assert_eq!(
            status, 200,
            "{operation} without a token: expected 200, got {status} with {answer}"
        );
    }
}

/// RULE: a page size outside the range the model pins on `maxResults` is refused with 400
/// `InvalidInputException` worded by the validator that judged it — CodeBuild's own page-size
/// sentence, which names the member and quotes the size asked for, on the reads that list the
/// resources SHARED with the account, and the modelled constraint report, which names the
/// member, quotes the size and states the bound the model declares, on every other paginated
/// read.
///
/// The rows span EVERY operation of this service whose input models a page size
/// (`smithy_query(query="shape",shape="PageSize")` for the range, and the inputs that declare
/// it), crossed with each way a value can leave that range (`@range(min: 1, max: 100)`): one
/// below the floor, zero, one past the ceiling and far past it. Both published bounds are
/// asserted served on the reads that ask nothing else of the request, so the refusal is about
/// leaving the range and not about asking for a page at all.
#[tokio::test]
async fn a_page_size_outside_the_modelled_range_is_worded_by_the_validator_that_judged_it() {
    let router = emulator();

    // Values that address a report and a report group of this account: the constraint walk
    // answers before any handler runs, so nothing need be held under either, but the member
    // still has to carry a value of its kind.
    let report_arn = state::report_arn(
        REGION,
        "coverage-group",
        "3f3ec2b3-57b1-4a16-9a6a-4a4d2b9c9a11",
    );
    let group_arn = state::report_group_arn(REGION, "report-runs");

    // (operation, the rest of the request, whether CodeBuild's own sentence words the refusal,
    // whether the published bounds are served as the request stands — a read that is still
    // scaffolded, or that addresses a resource this account does not hold, answers something
    // else once the page size is one the service serves)
    let reads: [(&str, Value, bool, bool); 13] = [
        ("ListSharedProjects", json!({}), true, true),
        ("ListSharedReportGroups", json!({}), true, true),
        ("ListBuildBatches", json!({}), false, true),
        ("ListBuildBatchesForProject", json!({}), false, false),
        ("ListReports", json!({}), false, false),
        ("ListReportGroups", json!({}), false, true),
        (
            "ListReportsForReportGroup",
            json!({"reportGroupArn": group_arn}),
            false,
            false,
        ),
        (
            "DescribeTestCases",
            json!({"reportArn": report_arn.clone()}),
            false,
            false,
        ),
        (
            "DescribeCodeCoverages",
            json!({"reportArn": report_arn}),
            false,
            false,
        ),
        ("ListFleets", json!({}), false, true),
        ("ListSandboxes", json!({}), false, true),
        ("ListSandboxesForProject", json!({"projectName": "paged"}), false, false),
        (
            "ListCommandExecutionsForSandbox",
            json!({"sandboxId": "paged-sandbox"}),
            false,
            false,
        ),
    ];
    // Each way a value leaves `PageSize`'s published range, including one past each bound.
    let outside: [i64; 4] = [-1, 0, 101, 1_000];

    for (operation, base, states_its_own, serves_the_bounds) in reads {
        for size in outside {
            let mut body = base.clone();
            if let Value::Object(members) = &mut body {
                members.insert("maxResults".to_string(), json!(size));
            }
            let case = format!("{operation} with maxResults {size}");
            let stated = refusal(&router, &case, operation, body).await;
            let expected = if states_its_own {
                format!("Invalid maxResults specified: {size}")
            } else {
                // The clause states the bound the value actually left, each spelled by the
                // model's own range.
                let requirement = if size > 100 {
                    "Member must have value less than or equal to 100"
                } else {
                    "Member must have value greater than or equal to 1"
                };
                format!(
                    "1 validation error detected: Value '{size}' at 'maxResults' failed to \
                     satisfy constraint: {requirement}"
                )
            };
            assert_eq!(
                stated, expected,
                "case {case:?}: expected {expected:?}, got {stated:?}"
            );
        }
        if !serves_the_bounds {
            continue;
        }
        // Each published bound is served, so the refusal is about leaving the range.
        for size in [1, 100] {
            let mut body = base.clone();
            if let Value::Object(members) = &mut body {
                members.insert("maxResults".to_string(), json!(size));
            }
            let (status, answer) = call(&router, operation, body).await;
            assert_eq!(
                status, 200,
                "{operation} with maxResults {size}: a published bound must be served, got \
                 {status} with {answer}"
            );
        }
    }
}
