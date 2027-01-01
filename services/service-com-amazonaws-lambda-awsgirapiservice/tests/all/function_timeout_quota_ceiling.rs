// SPDX-License-Identifier: CC0-1.0

//! What a configuration write refused for its `Timeout` LEAVES BEHIND.
//!
//! RULE: the service judges a `Timeout` against the ceiling of the compute the configuration
//! names BEFORE anything is written, so a refused write changes nothing a later caller can
//! see — a refused `CreateFunction` leaves the function name it asked for free, and the create
//! of the SAME name inside the ceiling that follows it is answered 201 with the configuration
//! IT asked for, which is then what every later read reports: not the configuration the
//! refused request carried, and not the members' defaults.
//!
//! The ceiling itself — 1,800 seconds for a function Lambda places on its own compute and the
//! 5,400 the member documents for Lambda Managed Instances — is pinned across placements,
//! value classes and both operations that accept the member by
//! `tests/all/function_timeout_ceiling_by_placement.rs`, which shares this suite's refusal
//! sentence through `function_lifecycle::timeout_over_ceiling_sentence`. What this suite adds
//! is the STATE a refusal leaves: that no name is consumed and no configuration is half
//! written.
//!
//! The rows differ along the over-ceiling value driven at the name first (one second past the
//! ceiling, and the maximum the member's own `@range(min: 1, max: 5400)` admits) and along the
//! members the accepted create states beyond `Timeout` (`MemorySize`, `Description`), each
//! read back through the real `GetFunctionConfiguration`.

use std::sync::Arc;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::function_lifecycle::{
    create_function, json_call, package_bytes, router_on, timeout_over_ceiling_sentence, zip_file,
    Answer, ROLE,
};

/// Where `CreateFunction` and the configuration reads are bound.
const FUNCTIONS_URI: &str = "/2015-03-31/functions";

/// The ceiling a function Lambda places on its own compute is held to, in seconds, which the
/// member's own documentation states (`smithy_query(query="doc",
/// shape="CreateFunctionRequest", member="Timeout")`: "The default is 3 seconds, and the
/// maximum allowed value is 1,800 seconds").
const STANDARD_CEILING: i64 = 1800;

/// The maximum the member's own range admits (`smithy_query(query="shape", shape="Timeout")`:
/// `@range(min: 1, max: 5400)`), which a function on Lambda's own compute does not reach.
const MODELLED_MAXIMUM: i64 = 5400;

/// The `MemorySize` the accepted create states: inside AWS's published allocation quota
/// ("Function memory allocation: 128 MB to 10,240 MB") and different from the 128 MB default,
/// so a read-back reports what that create asked for rather than what any create would.
const PROBE_MEMORY_SIZE: i64 = 3008;

/// The `Description` the accepted create states, likewise absent by default.
const PROBE_DESCRIPTION: &str = "the timeout-ceiling probe";

/// The error a value outside the bound its member admits is refused with.
const VALIDATION_EXCEPTION: &str = "ValidationException";

/// The response body as text, for an assertion that has to show what came back.
fn text(answer: &Answer) -> String {
    String::from_utf8_lossy(&answer.body).to_string()
}

/// A Zip `CreateFunction` body for `name` at `timeout`, stating the two members the read-back
/// below distinguishes from their defaults.
fn create_body(name: &str, timeout: i64) -> Value {
    json!({
        "FunctionName": name,
        "Role": ROLE,
        "Runtime": "python3.13",
        "Handler": "index.handler",
        "Timeout": timeout,
        "MemorySize": PROBE_MEMORY_SIZE,
        "Description": PROBE_DESCRIPTION,
        "Code": { "ZipFile": zip_file(&package_bytes(64)) },
    })
}

/// `GetFunctionConfiguration` on a function's unpublished configuration.
async fn get_configuration(router: &MultiServiceRouter, reference: &str) -> Answer {
    json_call(
        router,
        "GET",
        &format!("{FUNCTIONS_URI}/{reference}/configuration"),
        &Value::Null,
    )
    .await
}

/// RULE: a create refused for its `Timeout` stores nothing, so the name stays free and the
/// create inside the ceiling that follows it is the one every later read reports.
#[tokio::test]
async fn a_create_refused_for_its_timeout_leaves_the_function_name_free() {
    let engine = Arc::new(engine::InMemoryEngine::new());
    let router = router_on(&engine);
    let function = "timeout-ceiling-probe";

    // Each over-ceiling value is driven at the SAME name, so a refusal that consumed the name
    // would be caught by the next row as much as by the accepted create below.
    for over in [STANDARD_CEILING + 1, MODELLED_MAXIMUM] {
        let case = format!("a create at Timeout {over}");
        let refused = create_function(&router, &create_body(function, over)).await;
        assert_eq!(
            refused.status,
            400,
            "case {case:?}: expected 400, got {} {}",
            refused.status,
            text(&refused)
        );
        assert!(
            refused.error_code().contains(VALIDATION_EXCEPTION),
            "case {case:?}: expected {VALIDATION_EXCEPTION}, got {:?} in {}",
            refused.error_code(),
            text(&refused)
        );
        assert_eq!(
            refused.string("message"),
            Some(timeout_over_ceiling_sentence(over, STANDARD_CEILING)),
            "case {case:?}: expected the sentence of the {STANDARD_CEILING}s ceiling, got {}",
            text(&refused)
        );
        let read = get_configuration(&router, function).await;
        assert_eq!(
            read.status,
            404,
            "case {case:?}: a refused create must store nothing, got {} {}",
            read.status,
            text(&read)
        );
    }

    // The name those refusals asked for is still free: this create takes it.
    let case = format!("the create at the {STANDARD_CEILING}s ceiling");
    let created = create_function(&router, &create_body(function, STANDARD_CEILING)).await;
    assert_eq!(
        created.status,
        201,
        "case {case:?}: expected 201, got {} {}",
        created.status,
        text(&created)
    );
    assert_eq!(
        created.string("State").as_deref(),
        Some("Pending"),
        "case {case:?}: expected a freshly created function to be Pending, got {}",
        text(&created)
    );

    // And the configuration every later read reports is the one THAT create asked for, not the
    // one the refused requests carried and not the members' defaults.
    let read = get_configuration(&router, function).await;
    assert_eq!(
        read.status,
        200,
        "case {case:?}: expected 200 from GetFunctionConfiguration, got {} {}",
        read.status,
        text(&read)
    );
    let stored = read.json();
    assert_eq!(
        (
            stored["Timeout"].as_i64(),
            stored["MemorySize"].as_i64(),
            stored["Description"].as_str(),
        ),
        (
            Some(STANDARD_CEILING),
            Some(PROBE_MEMORY_SIZE),
            Some(PROBE_DESCRIPTION),
        ),
        "case {case:?}: expected the configuration the accepted create asked for, got {}",
        text(&read)
    );
}
