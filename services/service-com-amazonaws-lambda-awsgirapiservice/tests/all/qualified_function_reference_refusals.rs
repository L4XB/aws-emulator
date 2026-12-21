// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for what a Lambda operation does with a `FunctionName` (or `Qualifier`)
//! that names a version or an alias of a function rather than the resource the operation
//! addresses.
//!
//! RULE: an operation judges the qualifier a request names against the resource it addresses
//! BEFORE it touches the store, and refuses one it cannot address with
//! `InvalidParameterValueException` (HTTP 400), carrying the sentence AWS words for that
//! refusal and changing nothing. Three readings of the same rule, one per kind of subject:
//!
//! * an operation whose subject is the FUNCTION AS A WHOLE — a function's code signing
//!   configuration ("Changes to the code signing configuration take effect the next time a
//!   user tries to deploy a code package to the function", and a package is deployed to the
//!   function), and the listing of its asynchronous-invocation configurations, which takes no
//!   `Qualifier` to select one with — refuses a name carrying ANY qualifier, the unpublished
//!   version included, because what such a refusal asks for is "either a function name or an
//!   unqualified function ARN";
//! * an operation that selects a function's DURABLE EXECUTIONS, or the jobs over them, by
//!   version refuses a qualifier naming an ALIAS ("Specify a version number or `$LATEST`
//!   [...] You can't specify an alias"), because an alias is a pointer to a version rather
//!   than a version itself — and refuses it as an illegal FILTER, not as a function it could
//!   not find;
//! * an operation that names a qualifier TWICE — `DeleteAlias` takes the alias in `Name` and
//!   a `FunctionName` that may carry a qualifier of its own — refuses a request whose name
//!   derives a second qualifier the call never asked to act on, the unpublished version
//!   excepted, since that addresses exactly what the bare name does.
//!
//! Why it matters beyond the wording: a caller that attaches or detaches code signing through
//! an alias believes the alias is covered, while AWS refused the call outright, so the two
//! environments disagree about which functions are signed; and an SDK branching on
//! `InvalidParameterValueException` against `ResourceNotFoundException` takes the wrong branch
//! when an illegal filter is reported as a function that does not exist.
//!
//! Every row drives real HTTP requests through the router and reads the resource back through
//! an implemented read, so a refusal that nevertheless mutated state fails here. The rows
//! differ along what the rule generalises over: the KIND of qualifier (the unpublished
//! version, its published reading, a published version number, an alias that exists and one
//! that does not), WHERE the request carries it (the name's own qualifier or the `Qualifier`
//! parameter), the documented `FunctionName` form it is carried in, and the operation that
//! binds the member.

use std::sync::Arc;

use serde_json::{json, Value};

use crate::function_lifecycle::{
    create_active_function, function_arn, json_call, package_bytes, router_on, Answer, ACCOUNT,
    REGION,
};

/// The sentence an operation whose subject is the function as a whole refuses a qualified
/// `FunctionName` with (`crate::state::FUNCTION_ONLY_OPERATION_MESSAGE`).
const FUNCTION_ONLY_MESSAGE: &str = "This operation is permitted on Lambda functions only. \
                                     Aliases and versions do not support this operation. \
                                     Please specify either a function name or an unqualified \
                                     function ARN.";

/// The sentence `ListFunctionEventInvokeConfigs` words for the same condition.
const EVENT_INVOKE_LIST_MESSAGE: &str = "The function name must not include a version number or \
                                         alias.";

/// The sentence the durable-execution selections word for an alias qualifier.
const CANNOT_FILTER_BY_ALIAS: &str = "Cannot filter by alias";

/// The sentence a request that names a qualifier twice, disagreeing, is refused with.
const DERIVED_QUALIFIER_MISMATCH: &str =
    "The derived qualifier from the function name does not match the specified qualifier.";

/// The modelled error every refusal here is answered as.
const INVALID_PARAMETER: &str = "InvalidParameterValueException";

/// The body text of an answer, for a failing assertion.
fn text(answer: &Answer) -> String {
    String::from_utf8_lossy(&answer.body).to_string()
}

/// Assert one refusal: the status, the modelled error and the exact sentence.
fn assert_refused(case: &str, operation: &str, answer: &Answer, expected: &str) {
    assert_eq!(
        answer.status,
        400,
        "case {case:?}: expected 400 from {operation}, got {} {}",
        answer.status,
        text(answer)
    );
    assert!(
        answer.error_code().contains(INVALID_PARAMETER),
        "case {case:?}: expected {INVALID_PARAMETER} from {operation}, got {:?}",
        answer.error_code()
    );
    assert_eq!(
        answer.string("message").as_deref(),
        Some(expected),
        "case {case:?}: expected the sentence {expected:?} from {operation}, got {}",
        text(answer)
    );
}

/// `CreateCodeSigningConfig`, answering the ARN of the configuration it persisted.
async fn create_code_signing_config(router: &smithy_server_runtime::MultiServiceRouter) -> String {
    let answer = json_call(
        router,
        "POST",
        "/2020-04-22/code-signing-configs",
        &json!({
            "AllowedPublishers": {
                "SigningProfileVersionArns": [
                    format!("arn:aws:signer:{REGION}:{ACCOUNT}:/signing-profiles/Probe/0000000a")
                ],
            },
            "CodeSigningPolicies": { "UntrustedArtifactOnDeployment": "Warn" },
        }),
    )
    .await;
    assert_eq!(
        answer.status,
        201,
        "CreateCodeSigningConfig must succeed, got {} {}",
        answer.status,
        text(&answer)
    );
    answer.json()["CodeSigningConfig"]["CodeSigningConfigArn"]
        .as_str()
        .unwrap_or_else(|| {
            panic!(
                "CreateCodeSigningConfig must answer an ARN, got {}",
                text(&answer)
            )
        })
        .to_string()
}

/// `PutVersion`-free alias creation: `CreateAlias` on the unpublished version.
async fn create_alias(
    router: &smithy_server_runtime::MultiServiceRouter,
    function: &str,
    alias: &str,
    version: &str,
) {
    let answer = json_call(
        router,
        "POST",
        &format!("/2015-03-31/functions/{function}/aliases"),
        &json!({ "Name": alias, "FunctionVersion": version }),
    )
    .await;
    assert_eq!(
        answer.status,
        201,
        "CreateAlias {alias:?} must succeed, got {} {}",
        answer.status,
        text(&answer)
    );
}

/// `GetAlias`, as the read that proves a refused `DeleteAlias` removed nothing.
async fn get_alias(
    router: &smithy_server_runtime::MultiServiceRouter,
    function: &str,
    alias: &str,
) -> Answer {
    json_call(
        router,
        "GET",
        &format!("/2015-03-31/functions/{function}/aliases/{alias}"),
        &Value::Null,
    )
    .await
}

/// Every kind of qualifier a `FunctionName` may carry, and the alias (if any) the function
/// under test holds for it: the rule covers all of them, so each is a row.
///
/// `$LATEST` and `$LATEST.PUBLISHED` are the two spellings the member's own pattern gives the
/// unpublished version (`smithy_query(query="shape", shape="NamespacedFunctionName")`), `1` is
/// the first published version number and the rest are alias names.
const QUALIFIERS: &[&str] = &["$LATEST", "$LATEST.PUBLISHED", "1", "live", "no-such-alias"];

/// Every documented form of `FunctionName`, as a function of the name and the qualifier.
fn qualified_forms(function: &str, qualifier: &str) -> Vec<(String, String)> {
    vec![
        ("a bare name".to_string(), format!("{function}:{qualifier}")),
        (
            "the function: prefix form".to_string(),
            format!("function:{function}:{qualifier}"),
        ),
        (
            "a partial ARN".to_string(),
            format!("{ACCOUNT}:function:{function}:{qualifier}"),
        ),
        (
            "a function ARN".to_string(),
            format!("{}:{qualifier}", function_arn(function)),
        ),
    ]
}

/// What a code-signing read reports for the function: the ARN it holds, or `None`.
async fn reported_association(
    router: &smithy_server_runtime::MultiServiceRouter,
    function: &str,
) -> Option<String> {
    let answer = json_call(
        router,
        "GET",
        &format!("/2020-06-30/functions/{function}/code-signing-config"),
        &Value::Null,
    )
    .await;
    assert_eq!(
        answer.status,
        200,
        "the unqualified read must be served, got {} {}",
        answer.status,
        text(&answer)
    );
    answer.string("CodeSigningConfigArn")
}

#[tokio::test]
async fn an_operation_on_the_whole_function_refuses_every_qualified_name() {
    let engine = Arc::new(engine::InMemoryEngine::new());
    let router = router_on(&engine);
    let function = "qualified-function-scope";
    create_active_function(&router, &engine, function, &package_bytes(64)).await;
    let config_arn = create_code_signing_config(&router).await;
    // An alias the function really holds, so a refusal below cannot be read as one of an
    // alias that does not exist.
    create_alias(&router, function, "live", "$LATEST").await;

    // The attach the refusals must leave alone: the function holds this configuration for the
    // whole suite, and every refused call is checked against it afterwards.
    let attached = json_call(
        &router,
        "PUT",
        &format!("/2020-06-30/functions/{function}/code-signing-config"),
        &json!({ "CodeSigningConfigArn": config_arn }),
    )
    .await;
    assert_eq!(
        attached.status,
        200,
        "the unqualified attach must be served, got {} {}",
        attached.status,
        text(&attached)
    );

    for qualifier in QUALIFIERS {
        for (form, reference) in qualified_forms(function, qualifier) {
            let case = format!("{form} qualified with {qualifier:?} ({reference})");
            let association = format!("/2020-06-30/functions/{reference}/code-signing-config");
            for (operation, method, uri, body, expected) in [
                (
                    "PutFunctionCodeSigningConfig",
                    "PUT",
                    association.clone(),
                    json!({ "CodeSigningConfigArn": config_arn }),
                    FUNCTION_ONLY_MESSAGE,
                ),
                (
                    "GetFunctionCodeSigningConfig",
                    "GET",
                    association.clone(),
                    Value::Null,
                    FUNCTION_ONLY_MESSAGE,
                ),
                (
                    "DeleteFunctionCodeSigningConfig",
                    "DELETE",
                    association.clone(),
                    Value::Null,
                    FUNCTION_ONLY_MESSAGE,
                ),
                (
                    "ListFunctionEventInvokeConfigs",
                    "GET",
                    format!("/2019-09-25/functions/{reference}/event-invoke-config/list"),
                    Value::Null,
                    EVENT_INVOKE_LIST_MESSAGE,
                ),
            ] {
                let answer = json_call(&router, method, &uri, &body).await;
                assert_refused(&case, operation, &answer, expected);
            }

            // Neither the attach nor the detach the refusals answered touched the function:
            // the association the one served call made is still exactly what is stored.
            let held = reported_association(&router, function).await;
            assert_eq!(
                held.as_deref(),
                Some(config_arn.as_str()),
                "case {case:?}: the refusals must leave the stored association alone, got \
                 {held:?}"
            );
        }
    }
}

#[tokio::test]
async fn a_durable_execution_selection_refuses_an_alias_qualifier() {
    let engine = Arc::new(engine::InMemoryEngine::new());
    let router = router_on(&engine);
    let function = "qualified-durable-scope";
    create_active_function(&router, &engine, function, &package_bytes(64)).await;
    create_alias(&router, function, "live", "$LATEST").await;

    // (case, the FunctionName, the query the request carries)
    let rows: Vec<(String, String, String)> = vec![
        (
            "an alias the function holds, in the Qualifier parameter".to_string(),
            function.to_string(),
            "?Qualifier=live".to_string(),
        ),
        (
            "an alias nobody created, in the Qualifier parameter".to_string(),
            function.to_string(),
            "?Qualifier=no-such-alias".to_string(),
        ),
        (
            "an alias in a bare name".to_string(),
            format!("{function}:live"),
            String::new(),
        ),
        (
            "an alias in a partial ARN".to_string(),
            format!("{ACCOUNT}:function:{function}:live"),
            String::new(),
        ),
        (
            "an alias in a function ARN".to_string(),
            format!("{}:live", function_arn(function)),
            String::new(),
        ),
        (
            "an alias named with the other characters the member admits".to_string(),
            function.to_string(),
            "?Qualifier=Edge-2_release".to_string(),
        ),
    ];

    for (case, reference, query) in &rows {
        for (operation, method, uri, body) in [
            (
                "ListDurableExecutionsByFunction",
                "GET",
                format!("/2025-12-01/functions/{reference}/durable-executions{query}"),
                Value::Null,
            ),
            (
                "ListDurableExecutionJobs",
                "GET",
                format!("/2025-12-01/functions/{reference}/durable-execution-jobs{query}"),
                Value::Null,
            ),
            (
                "StopDurableExecutionsByFunction",
                "POST",
                format!("/2025-12-01/functions/{reference}/durable-executions/stop{query}"),
                json!({ "ExecutionStatuses": ["RUNNING"] }),
            ),
        ] {
            let answer = json_call(&router, method, &uri, &body).await;
            assert_refused(case, operation, &answer, CANNOT_FILTER_BY_ALIAS);
        }
    }

    // A qualifier naming a VERSION is not a filter by alias, so it is answered as the
    // selection it is rather than refused: what the refusal turns on is the alias.
    for query in ["", "?Qualifier=$LATEST"] {
        let listed = json_call(
            &router,
            "GET",
            &format!("/2025-12-01/functions/{function}/durable-executions{query}"),
            &Value::Null,
        )
        .await;
        assert_eq!(
            listed.status,
            200,
            "case {query:?}: a version qualifier must be served, got {} {}",
            listed.status,
            text(&listed)
        );
    }
}

/// One `DeleteAlias` row: the case name, how the `FunctionName` is built from the function's
/// name, and whether the delete is served.
type DeleteRow = (&'static str, fn(&str) -> String, bool);

#[tokio::test]
async fn delete_alias_refuses_a_function_name_that_derives_a_second_qualifier() {
    let rows: Vec<DeleteRow> = vec![
        ("a bare name", |function| function.to_string(), true),
        (
            "a name qualified with the unpublished version",
            |function| format!("{function}:$LATEST"),
            true,
        ),
        (
            "a name qualified with the alias being deleted",
            |function| format!("{function}:held"),
            false,
        ),
        (
            "a function ARN qualified with the alias being deleted",
            |function| format!("arn:aws:lambda:us-east-1:000000000000:function:{function}:held"),
            false,
        ),
        (
            "a name qualified with another alias of the same function",
            |function| format!("{function}:other"),
            false,
        ),
        (
            "a name qualified with a published version number",
            |function| format!("{function}:1"),
            false,
        ),
        (
            "a partial ARN qualified with an alias nobody created",
            |function| format!("000000000000:function:{function}:no-such-alias"),
            false,
        ),
    ];

    for (case, build, served) in rows {
        // One function per row, so each row's aliases are the only ones there are.
        let engine = Arc::new(engine::InMemoryEngine::new());
        let router = router_on(&engine);
        let function = "qualified-alias-delete";
        create_active_function(&router, &engine, function, &package_bytes(64)).await;
        create_alias(&router, function, "held", "$LATEST").await;
        create_alias(&router, function, "other", "$LATEST").await;

        let reference = build(function);
        let answer = json_call(
            &router,
            "DELETE",
            &format!("/2015-03-31/functions/{reference}/aliases/held"),
            &Value::Null,
        )
        .await;

        if served {
            assert_eq!(
                answer.status,
                204,
                "case {case:?} ({reference}): expected 204 from DeleteAlias, got {} {}",
                answer.status,
                text(&answer)
            );
        } else {
            assert_refused(case, "DeleteAlias", &answer, DERIVED_QUALIFIER_MISMATCH);
        }

        // The alias is gone exactly when the delete was served, and the other alias is
        // untouched either way: a refusal removes nothing.
        let held = get_alias(&router, function, "held").await;
        let expected_status = if served { 404 } else { 200 };
        assert_eq!(
            held.status,
            expected_status,
            "case {case:?} ({reference}): expected {expected_status} from GetAlias on the \
             addressed alias, got {} {}",
            held.status,
            text(&held)
        );
        let other = get_alias(&router, function, "other").await;
        assert_eq!(
            other.status,
            200,
            "case {case:?} ({reference}): the alias the request did not name must survive, got \
             {} {}",
            other.status,
            text(&other)
        );
    }
}
