// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the SPELLING a function URL's CORS header names are stored and
//! served in.
//!
//! The rule, one level above the recorded case that filed the issue (an update whose
//! `Cors$ExposeHeaders` carried one hundred mixed-case names):
//!
//! > A function URL configuration keeps the collections of HTTP HEADER NAMES in its `Cors`
//! > — `AllowHeaders` and `ExposeHeaders`, the two members targeting
//! > `com.amazonaws.lambda#HeadersList` — in the one canonical spelling a header name has,
//! > in lower case, whatever case the create or the update stated them in: element for
//! > element and in the order stated. Every other member of a `Cors` is stored exactly as
//! > written, the case-SENSITIVE `AllowMethods` included, and every operation that reports a
//! > configuration — the create's and the update's own answers, `GetFunctionUrlConfig` and
//! > `ListFunctionUrlConfigs` — serves the stored spelling.
//!
//! The rows span what the rule generalises over: the case each name is stated in (every
//! letter upper, the header-cased spelling clients write, a spelling already canonical, one
//! mixed within a single name), the NUMBER of names (one, a few, and the hundred the member's
//! own `@length(max: 100)` admits), their ORDER, the same name stated twice in two spellings,
//! an empty collection, and a name carrying bytes no ASCII header name is made of. Each row
//! is driven through the create AND the update, and read back through
//! `GetFunctionUrlConfig` and `ListFunctionUrlConfigs`, so a normalization only one path
//! performs fails here.
//!
//! The last test pins what the normalization must NOT change: which preflight the endpoint
//! admits. `AllowHeaders` is matched against the names a browser's
//! `Access-Control-Request-Headers` asks about, and a field name is case-insensitive (RFC
//! 9110 §5.1), so a preflight asking in any spelling is granted by a configuration written in
//! any other — and a name the configuration does not list is granted nothing whatever case it
//! is asked in.

use std::sync::Arc;

use base64::Engine as _;
use serde_json::{json, Value};

use crate::function_url_data_plane::{
    control, given_configured_url, given_function as given_running_function, grant_public_access,
    router_on, send, Answer,
};

/// Where `CreateFunction` is bound.
const FUNCTIONS_URI: &str = "/2015-03-31/functions";

/// A well-formed execution role ARN, satisfying the model's `RoleArn` pattern.
const ROLE: &str = "arn:aws:iam::000000000000:role/service-role/lambda-exec";

/// The runtime and handler every function below is created with. Nothing here invokes one.
const RUNTIME: &str = "python3.12";
/// See [`RUNTIME`].
const HANDLER: &str = "index.handler";

/// The ceiling the model puts on either header-name collection
/// (`smithy_query(query="shape", shape="HeadersList")`: `@length(min: 0, max: 100)`).
const HEADERS_LIST_MAX: usize = 100;

/// The members of `Cors` that are NOT collections of header names, stated once so each row
/// asserts they travel unchanged: `AllowMethods` holds case-SENSITIVE HTTP methods,
/// `AllowOrigins` holds origins, and the other two are not strings
/// (`smithy_query(query="shape", shape="Cors")`).
fn other_cors_members() -> Value {
    json!({
        "AllowCredentials": true,
        "AllowMethods": ["GET", "POST", "DELETE"],
        "AllowOrigins": ["https://www.Example.com/Path", "http://localhost:60905"],
        "MaxAge": 86_400,
    })
}

/// One row: the case, the header names a request states, and the names the configuration
/// then holds.
struct Row {
    case: &'static str,
    stated: Vec<String>,
    expected: Vec<String>,
}

/// The rows, each differing from the others in the case, the count, the order or the content
/// of the collection it states.
fn rows() -> Vec<Row> {
    let row = |case: &'static str, stated: &[&str], expected: &[&str]| Row {
        case,
        stated: stated.iter().map(|name| (*name).to_string()).collect(),
        expected: expected.iter().map(|name| (*name).to_string()).collect(),
    };
    let mut rows = vec![
        // The recorded case's own spelling, at the count the recording carried.
        row(
            "the header-cased names a client writes",
            &["X-Expose-000", "X-Expose-001", "X-Expose-002"],
            &["x-expose-000", "x-expose-001", "x-expose-002"],
        ),
        // The three examples `Cors$AllowHeaders` and `Cors$ExposeHeaders` give:
        // "For example: Date, Keep-Alive, X-Custom-Header".
        row(
            "the names the members' own documentation gives as examples",
            &["Date", "Keep-Alive", "X-Custom-Header"],
            &["date", "keep-alive", "x-custom-header"],
        ),
        row(
            "every letter upper, one name only",
            &["CONTENT-DISPOSITION"],
            &["content-disposition"],
        ),
        row(
            "names already in their canonical spelling",
            &["content-type", "etag", "last-modified"],
            &["content-type", "etag", "last-modified"],
        ),
        row(
            "a spelling mixed within one name, out of alphabetical order",
            &["x-ZEBRA-Trace", "X-aLpHa-Id"],
            &["x-zebra-trace", "x-alpha-id"],
        ),
        row(
            "the same name stated twice in two spellings, kept element for element",
            &["X-Twice", "x-twice"],
            &["x-twice", "x-twice"],
        ),
        row("a collection stated empty", &[], &[]),
        row(
            "a name carrying bytes no ASCII header name is made of",
            &["X-Ünicode-Header"],
            &["x-Ünicode-header"],
        ),
    ];
    // The count the member's own ceiling admits, each name mixed-case and in its own
    // position, as the recorded case carried it.
    let many: Vec<String> = (0..HEADERS_LIST_MAX)
        .map(|index| format!("X-Expose-{index:03}"))
        .collect();
    rows.push(Row {
        case: "the hundred names the member's length ceiling admits",
        expected: many.iter().map(|name| name.to_ascii_lowercase()).collect(),
        stated: many,
    });
    rows
}

/// The `Cors` a request states for `names`: both header-name collections, beside the members
/// that are not header names.
fn stated_cors(names: &[String]) -> Value {
    let mut cors = other_cors_members();
    cors["AllowHeaders"] = json!(names);
    cors["ExposeHeaders"] = json!(names);
    cors
}

/// Create a function to attach a URL to. The package is never run here, so it is opaque
/// bytes.
async fn given_function(router: &smithy_server_runtime::MultiServiceRouter, name: &str) {
    let package: Vec<u8> = (0..64u16)
        .map(|byte| u8::try_from(byte % 251).unwrap_or(0))
        .collect();
    let created = control(
        router,
        "POST",
        FUNCTIONS_URI,
        &json!({
            "FunctionName": name,
            "Role": ROLE,
            "Runtime": RUNTIME,
            "Handler": HANDLER,
            "Code": { "ZipFile": base64::engine::general_purpose::STANDARD.encode(&package) },
        }),
    )
    .await;
    assert_eq!(
        created.status,
        201,
        "CreateFunction {name:?} must succeed, got {}",
        created.summary()
    );
}

/// `CreateFunctionUrlConfig` on `function`, with the CORS settings `cors` states.
async fn create_url_config(
    router: &smithy_server_runtime::MultiServiceRouter,
    function: &str,
    cors: &Value,
) -> Answer {
    control(
        router,
        "POST",
        &format!("/2021-10-31/functions/{function}/url"),
        &json!({ "AuthType": "NONE", "Cors": cors }),
    )
    .await
}

/// `UpdateFunctionUrlConfig` on `function`, with the CORS settings `cors` states.
async fn update_url_config(
    router: &smithy_server_runtime::MultiServiceRouter,
    function: &str,
    cors: &Value,
) -> Answer {
    control(
        router,
        "PUT",
        &format!("/2021-10-31/functions/{function}/url"),
        &json!({ "Cors": cors }),
    )
    .await
}

/// `GetFunctionUrlConfig` on `function`.
async fn get_url_config(
    router: &smithy_server_runtime::MultiServiceRouter,
    function: &str,
) -> Answer {
    control(
        router,
        "GET",
        &format!("/2021-10-31/functions/{function}/url"),
        &Value::Null,
    )
    .await
}

/// The ONE entry `ListFunctionUrlConfigs` reports for `function`.
async fn listed_url_config(
    router: &smithy_server_runtime::MultiServiceRouter,
    function: &str,
) -> Value {
    let listed = control(
        router,
        "GET",
        &format!("/2021-10-31/functions/{function}/urls"),
        &Value::Null,
    )
    .await;
    assert_eq!(
        listed.status,
        200,
        "ListFunctionUrlConfigs on {function:?} must succeed, got {}",
        listed.summary()
    );
    listed.json()["FunctionUrlConfigs"][0].clone()
}

/// Assert the `Cors` of `reported` holds `expected` in both header-name collections and
/// leaves every other member as the request stated it.
fn assert_header_names(case: &str, reporter: &str, reported: &Value, expected: &[String]) {
    let cors = reported.get("Cors").unwrap_or(&Value::Null).clone();
    for member in ["ExposeHeaders", "AllowHeaders"] {
        let served = cors.get(member).unwrap_or(&Value::Null).clone();
        assert_eq!(
            served,
            json!(expected),
            "case {case:?}: {reporter} must serve {member} as {expected:?}, got {served:?}"
        );
    }
    for (member, stated) in other_cors_members()
        .as_object()
        .expect("the stated members are a JSON object")
    {
        let served = cors.get(member).unwrap_or(&Value::Null).clone();
        assert_eq!(
            &served, stated,
            "case {case:?}: {reporter} must serve {member} exactly as stated ({stated:?}), got \
             {served:?}"
        );
    }
}

/// Every reporter of a configuration created with mixed-case header names serves them
/// lower-cased: the create's own answer, `GetFunctionUrlConfig` and
/// `ListFunctionUrlConfigs`.
#[tokio::test]
async fn a_created_cors_holds_its_header_names_in_lower_case() {
    let engine = Arc::new(engine::InMemoryEngine::new());
    let router = router_on(&engine);

    for (index, row) in rows().into_iter().enumerate() {
        let function = format!("cors-create-{index}");
        given_function(&router, &function).await;

        let created = create_url_config(&router, &function, &stated_cors(&row.stated)).await;
        assert_eq!(
            created.status,
            201,
            "case {:?}: expected 201 from CreateFunctionUrlConfig, got {}",
            row.case,
            created.summary()
        );
        assert_header_names(row.case, "the create", &created.json(), &row.expected);

        let fetched = get_url_config(&router, &function).await;
        assert_eq!(
            fetched.status,
            200,
            "case {:?}: expected 200 from GetFunctionUrlConfig, got {}",
            row.case,
            fetched.summary()
        );
        assert_header_names(
            row.case,
            "GetFunctionUrlConfig",
            &fetched.json(),
            &row.expected,
        );
        assert_header_names(
            row.case,
            "ListFunctionUrlConfigs",
            &listed_url_config(&router, &function).await,
            &row.expected,
        );
    }
}

/// The same for an UPDATE: the collection the update states replaces the stored one, in the
/// spelling the configuration keeps, and the read paths serve that.
#[tokio::test]
async fn an_updated_cors_holds_its_header_names_in_lower_case() {
    let engine = Arc::new(engine::InMemoryEngine::new());
    let router = router_on(&engine);

    for (index, row) in rows().into_iter().enumerate() {
        let function = format!("cors-update-{index}");
        given_function(&router, &function).await;
        // Created with a collection of its own, so what the update's answer reports is the
        // collection the update stated rather than the one the create did.
        let created = create_url_config(
            &router,
            &function,
            &stated_cors(&["X-Created-Only".to_string()]),
        )
        .await;
        assert_eq!(
            created.status,
            201,
            "case {:?}: the function URL must be created first, got {}",
            row.case,
            created.summary()
        );

        let updated = update_url_config(&router, &function, &stated_cors(&row.stated)).await;
        assert_eq!(
            updated.status,
            200,
            "case {:?}: expected 200 from UpdateFunctionUrlConfig, got {}",
            row.case,
            updated.summary()
        );
        assert_header_names(row.case, "the update", &updated.json(), &row.expected);

        let fetched = get_url_config(&router, &function).await;
        assert_eq!(
            fetched.status,
            200,
            "case {:?}: expected 200 from GetFunctionUrlConfig, got {}",
            row.case,
            fetched.summary()
        );
        assert_header_names(
            row.case,
            "GetFunctionUrlConfig after the update",
            &fetched.json(),
            &row.expected,
        );
        assert_header_names(
            row.case,
            "ListFunctionUrlConfigs after the update",
            &listed_url_config(&router, &function).await,
            &row.expected,
        );
    }
}

/// An update that states NO `Cors` leaves the stored settings — normalized spelling included
/// — exactly as they were, and one that states an empty `Cors` stores an empty one.
#[tokio::test]
async fn an_update_that_states_no_cors_leaves_the_stored_header_names_alone() {
    let engine = Arc::new(engine::InMemoryEngine::new());
    let router = router_on(&engine);

    let function = "cors-untouched";
    given_function(&router, function).await;
    let stated = vec!["X-Kept-One".to_string(), "X-Kept-Two".to_string()];
    let expected = vec!["x-kept-one".to_string(), "x-kept-two".to_string()];
    let created = create_url_config(&router, function, &stated_cors(&stated)).await;
    assert_eq!(
        created.status,
        201,
        "the function URL must be created first, got {}",
        created.summary()
    );

    let updated = control(
        &router,
        "PUT",
        &format!("/2021-10-31/functions/{function}/url"),
        &json!({ "AuthType": "AWS_IAM" }),
    )
    .await;
    assert_eq!(
        updated.status,
        200,
        "case \"an update that states no Cors\": expected 200, got {}",
        updated.summary()
    );
    assert_header_names(
        "an update that states no Cors",
        "the update",
        &updated.json(),
        &expected,
    );
    assert_header_names(
        "an update that states no Cors",
        "GetFunctionUrlConfig",
        &get_url_config(&router, function).await.json(),
        &expected,
    );
}

/// The origin the configured URL below admits by name.
const PREFLIGHT_ORIGIN: &str = "https://allowed.example";

/// The handler the preflight rows' function carries. A preflight invokes nothing, so this is
/// only what makes the function one a URL can be attached to and served from.
const PREFLIGHT_HANDLER: &str = r#"
def lambda_handler(event, context):
    return {"statusCode": 200, "body": "ran"}
"#;

/// The normalization must not change WHICH preflight the endpoint admits: `AllowHeaders` is
/// matched against the names `Access-Control-Request-Headers` asks about, and a field name is
/// case-insensitive, so a configuration stored in lower case still admits a browser asking in
/// any spelling — and still grants nothing for a name it does not list.
#[tokio::test]
async fn a_preflight_is_admitted_whatever_case_it_asks_a_stored_header_name_in() {
    let engine = Arc::new(engine::InMemoryEngine::new());
    let router = router_on(&engine);

    let function = "cors-case-preflight";
    given_running_function(&router, function, PREFLIGHT_HANDLER).await;
    // Written in the header-cased spelling a client writes, so what the endpoint matches
    // against is the normalized collection rather than the request's own case.
    let endpoint = given_configured_url(
        &router,
        function,
        None,
        "NONE",
        &json!({
            "AllowOrigins": [PREFLIGHT_ORIGIN],
            "AllowMethods": ["GET"],
            "AllowHeaders": ["X-Asked", "X-Also"],
        }),
    )
    .await;
    grant_public_access(&router, function, None).await;

    // (case, what Access-Control-Request-Headers asks about, whether the permission is granted)
    let rows: &[(&str, &str, bool)] = &[
        ("the spelling the configuration was written in", "X-Asked", true),
        ("the spelling the configuration is stored in", "x-asked", true),
        ("every letter upper", "X-ASKED", true),
        ("both stored names, each in another spelling", "X-Also, x-ASKED", true),
        ("a name the configuration does not list", "X-Missing", false),
        (
            "a listed name beside one the configuration does not list",
            "X-Asked, X-Missing",
            false,
        ),
    ];
    for (case, asked, granted) in rows {
        let answer = send(
            &router,
            "OPTIONS",
            &endpoint.host,
            "/",
            &[],
            &[
                ("origin", PREFLIGHT_ORIGIN),
                ("access-control-request-method", "GET"),
                ("access-control-request-headers", asked),
                ("sec-fetch-site", "same-origin"),
            ],
        )
        .await;
        assert_eq!(
            answer.status,
            200,
            "case {case:?}: expected the endpoint to answer the preflight 200, got {}",
            answer.summary()
        );
        let allowed_origin = answer.header("access-control-allow-origin");
        assert_eq!(
            allowed_origin.as_deref(),
            granted.then_some(PREFLIGHT_ORIGIN),
            "case {case:?}: expected the granted origin to be {:?}, got {allowed_origin:?}",
            granted.then_some(PREFLIGHT_ORIGIN)
        );
        // The permission states the collection as it is STORED, which is the canonical
        // spelling of the names the create asked for.
        let allowed_headers = answer.header("access-control-allow-headers");
        assert_eq!(
            allowed_headers.as_deref(),
            granted.then_some("x-asked,x-also"),
            "case {case:?}: expected the granted headers to be {:?}, got {allowed_headers:?}",
            granted.then_some("x-asked,x-also")
        );
    }
}
