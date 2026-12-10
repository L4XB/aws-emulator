// SPDX-License-Identifier: CC0-1.0

//! A Lambda function is a REGIONAL resource: it is resolvable only through the Region it
//! was created in.
//!
//! The rule under test: an operation resolves a `FunctionName` — in any of its documented
//! forms — only against the functions of the Region the request was SENT to, so a function
//! of another Region is reported absent and an identifier that NAMES another Region is
//! refused for that. Both refusals are the modelled `ResourceNotFoundException` (client,
//! HTTP 404, members `Type` and `Message`), whose `Type` is the caller's own fault class,
//! and they differ in what they state:
//!
//! * an identifier carrying a Region this endpoint does not serve — the full-ARN form is
//!   the only documented `FunctionName` that carries one — states the two Regions that
//!   disagree, because the function it names may well exist where it was created;
//! * an identifier naming no Region (a bare name, the `function:` prefix form, a partial
//!   ARN) addresses this endpoint's own Region, so it is reported as a function this
//!   Region does not hold, named by the ARN it resolves to HERE.
//!
//! The listing reports the same thing by not listing it, and the tag operations — which
//! address a resource by its ARN — apply the same scope, so a tag write addressed to
//! another Region's function changes nothing.
//!
//! The rows differ along what the rule generalises over: the FORM of the identifier (bare
//! name, `function:` prefix form, partial ARN, the creating Region's ARN, the calling
//! Region's ARN), the Region the call is made in (the function's own, a second Region that
//! holds a function of its own, and two Regions that hold none), the operation making the
//! call (`GetFunction`, `GetFunctionConfiguration`, `ListFunctions`, `ListTags`,
//! `TagResource`, `UntagResource`) and whether the function exists in any Region at all.
//! Each Region is checked in both directions: every row of the table is run for a function
//! created in `us-east-1` and for one created in `us-west-2`, so no answer can come from a
//! Region's own spelling.

use std::collections::BTreeMap;
use std::sync::Arc;

use base64::Engine as _;
use serde_json::{json, Map, Value};
use service_com_amazonaws_lambda_awsgirapiservice::EmulatedService;
use smithy_server_runtime::MultiServiceRouter;

/// Where `CreateFunction`, `GetFunction`, `GetFunctionConfiguration` and `ListFunctions`
/// are bound.
const FUNCTIONS_URI: &str = "/2015-03-31/functions";

/// Where the tag operations are bound (`smithy_query(query="operation",
/// operation="ListTags")`: `GET /2017-03-31/tags/{Resource}`).
const TAGS_URI: &str = "/2017-03-31/tags";

/// The Region one of the two functions is created in.
const EAST: &str = "us-east-1";

/// The Region the other function is created in.
const WEST: &str = "us-west-2";

/// A Region that holds no function at all.
const EU: &str = "eu-west-1";

/// A second Region that holds none either, so the refusal is not read off one Region's
/// spelling.
const APAC: &str = "ap-south-1";

/// Every Region this suite calls, in a fixed order.
const REGIONS: [&str; 4] = [EAST, WEST, EU, APAC];

/// The account id every emulator ARN carries (`engine::EMULATOR_ACCOUNT_ID`).
const ACCOUNT: &str = "000000000000";

/// A well-formed execution role ARN, satisfying the model's `RoleArn` pattern.
const ROLE: &str = "arn:aws:iam::000000000000:role/service-role/lambda-exec";

/// The error shape every refusal under test is answered as.
const NOT_FOUND_CODE: &str = "ResourceNotFoundException";

/// The fault class a refusal of the CALLER's request names in its `Type` member
/// (`crate::service::fault_class`).
const USER_FAULT: &str = "User";

/// What a dispatched request answered.
struct Answer {
    status: u16,
    headers: http::HeaderMap,
    body: bytes::Bytes,
}

impl Answer {
    /// The body as JSON, or `Value::Null` for an empty body.
    fn json(&self) -> Value {
        if self.body.is_empty() {
            return Value::Null;
        }
        serde_json::from_slice(&self.body).unwrap_or(Value::Null)
    }

    /// The body text, for a failure message.
    fn text(&self) -> String {
        String::from_utf8_lossy(&self.body).to_string()
    }

    /// The wire error code (`__type`, or the `x-amzn-errortype` header), as a client
    /// matches it: the bare shape name.
    fn error_code(&self) -> String {
        self.json()
            .get("__type")
            .and_then(Value::as_str)
            .map(str::to_string)
            .or_else(|| {
                self.headers
                    .get("x-amzn-errortype")
                    .and_then(|value| value.to_str().ok())
                    .map(str::to_string)
            })
            .unwrap_or_else(|| self.text())
            .rsplit(['#', '/'])
            .next()
            .unwrap_or_default()
            .to_string()
    }

    /// The `Message` of an error body.
    fn error_message(&self) -> String {
        let body = self.json();
        body.get("Message")
            .or_else(|| body.get("message"))
            .and_then(Value::as_str)
            .map_or_else(|| self.text(), str::to_string)
    }

    /// The `Type` of an error body: the class of fault it names.
    fn fault_class(&self) -> String {
        self.json()
            .get("Type")
            .and_then(Value::as_str)
            .map_or_else(|| self.text(), str::to_string)
    }
}

/// One service mounted on its own engine, reached the way the production router reaches it.
fn router_on(engine: &Arc<engine::InMemoryEngine>) -> MultiServiceRouter {
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(EmulatedService::new(Arc::clone(engine)));
    router
}

/// Dispatch one request to `region`'s endpoint, signed for that Region's credential scope.
/// Nothing in the signature is verified — the harness turns request authentication off —
/// and the scope is read only for the Region the caller addressed.
async fn call_in(
    router: &MultiServiceRouter,
    region: &str,
    method: &str,
    uri: &str,
    body: &Value,
) -> Answer {
    let payload = if body.is_null() {
        Vec::new()
    } else {
        serde_json::to_vec(body).expect("the test request body must serialize")
    };
    let host = format!("lambda.{region}.amazonaws.com");
    let authorization = format!(
        "AWS4-HMAC-SHA256 Credential=emulator-test-key/20260101/{region}/lambda/aws4_request, \
         SignedHeaders=host, Signature=not-verified"
    );
    let request = http::Request::builder()
        .method(method)
        .uri(format!("http://{host}{uri}"))
        .header("host", host)
        .header("authorization", authorization)
        .header("content-type", "application/json")
        .body(bytes::Bytes::from(payload))
        .expect("the test request must build");
    let response = router.dispatch(request).await;
    let (parts, body) = response.into_parts();
    Answer {
        status: parts.status.as_u16(),
        headers: parts.headers,
        body,
    }
}

/// The unqualified ARN a function of `name` in `region` carries.
fn function_arn(region: &str, name: &str) -> String {
    format!("arn:aws:lambda:{region}:{ACCOUNT}:function:{name}")
}

/// `CreateFunction` in `region`, carrying the tag set the caller names.
async fn create_function_in(
    router: &MultiServiceRouter,
    region: &str,
    name: &str,
    tags: &[(&str, &str)],
) {
    let package: Vec<u8> = (0..64u16)
        .map(|byte| u8::try_from(byte % 251).unwrap_or(0))
        .collect();
    let mut body = json!({
        "FunctionName": name,
        "Role": ROLE,
        "Runtime": "python3.12",
        "Handler": "index.handler",
        "Code": { "ZipFile": base64::engine::general_purpose::STANDARD.encode(&package) },
    });
    if !tags.is_empty() {
        body["Tags"] = Value::Object(
            tags.iter()
                .map(|(key, value)| ((*key).to_string(), Value::String((*value).to_string())))
                .collect::<Map<String, Value>>(),
        );
    }
    let answer = call_in(router, region, "POST", FUNCTIONS_URI, &body).await;
    assert_eq!(
        answer.status,
        201,
        "case {name:?} in {region}: CreateFunction must succeed, got {} {}",
        answer.status,
        answer.text()
    );
}

/// The identifier forms the model documents for `FunctionName` — "Function name –
/// my-function[:qualifier]", "Function ARN –
/// arn:aws:lambda:us-west-2:123456789012:function:my-function[:qualifier]", "Partial ARN –
/// 123456789012:function:my-function[:qualifier]" — plus the bare `function:` prefix its
/// pattern also admits (`smithy_query(query="operation", operation="GetFunction")`).
#[derive(Debug, Clone, Copy)]
enum Form {
    /// The bare function name, which names no Region.
    BareName,
    /// `function:<name>`, which names no Region either.
    TypePrefixed,
    /// `<account>:function:<name>`: an ARN without the Region field.
    PartialArn,
    /// The full ARN of the Region the function was CREATED in.
    CreatedArn,
    /// The full ARN of the Region the CALL is made in.
    CallingArn,
}

impl Form {
    /// How this form spells the function `name` created in `created_in`, for a call made in
    /// `calling_in`.
    fn spell(self, name: &str, created_in: &str, calling_in: &str) -> String {
        match self {
            Self::BareName => name.to_string(),
            Self::TypePrefixed => format!("function:{name}"),
            Self::PartialArn => format!("{ACCOUNT}:function:{name}"),
            Self::CreatedArn => function_arn(created_in, name),
            Self::CallingArn => function_arn(calling_in, name),
        }
    }

    /// Whether this form NAMES a Region, which is what makes a cross-Region call refusable
    /// as such: only the full-ARN forms carry one.
    fn names_a_region(self) -> bool {
        matches!(self, Self::CreatedArn | Self::CallingArn)
    }
}

/// Every form, in a fixed order.
const FORMS: [Form; 5] = [
    Form::BareName,
    Form::TypePrefixed,
    Form::PartialArn,
    Form::CreatedArn,
    Form::CallingArn,
];

/// The refusal an identifier naming a Region this endpoint does not serve gets: the two
/// Regions that disagree, and nothing of the resource
/// (`crate::state::foreign_region_function_message`).
fn unreachable_region_message(named: &str, endpoint: &str) -> String {
    format!("Functions from '{named}' are not reachable in this region ('{endpoint}')")
}

/// The refusal an identifier that names no function of THIS Region gets: the ARN the
/// identifier resolves to here.
fn not_found_message(region: &str, name: &str) -> String {
    format!("Function not found: {}", function_arn(region, name))
}

/// What a read of one identifier must answer.
#[derive(Debug)]
enum Expected {
    /// The function is reachable here, and reports the ARN of the Region it was created in.
    Reachable(String),
    /// The read is refused 404 with this `Message`.
    Refused(String),
}

/// The answer `operation` gave for `identifier` in `region`, asserted against `expected`.
fn assert_read(case: &str, answer: &Answer, expected: &Expected) {
    match expected {
        Expected::Reachable(arn) => {
            assert_eq!(
                answer.status,
                200,
                "case {case:?}: expected 200, got {} {}",
                answer.status,
                answer.text()
            );
            let body = answer.json();
            // `GetFunction` nests the configuration; `GetFunctionConfiguration` is it.
            let reported = body
                .get("Configuration")
                .unwrap_or(&body)
                .get("FunctionArn")
                .and_then(Value::as_str)
                .map(str::to_string);
            assert_eq!(
                reported.as_deref(),
                Some(arn.as_str()),
                "case {case:?}: expected FunctionArn {arn:?}, got {reported:?}"
            );
        }
        Expected::Refused(message) => {
            assert_eq!(
                answer.status,
                404,
                "case {case:?}: expected 404, got {} {}",
                answer.status,
                answer.text()
            );
            assert_eq!(
                answer.error_code(),
                NOT_FOUND_CODE,
                "case {case:?}: expected {NOT_FOUND_CODE}, got {:?}",
                answer.error_code()
            );
            assert_eq!(
                answer.fault_class(),
                USER_FAULT,
                "case {case:?}: expected Type {USER_FAULT:?}, got {:?}",
                answer.fault_class()
            );
            assert_eq!(
                &answer.error_message(),
                message,
                "case {case:?}: expected Message {message:?}, got {:?}",
                answer.error_message()
            );
        }
    }
}

/// What a read of `name` — created in `created_in`, or in no Region at all when
/// `created_in` is `None` — must answer when it is addressed in `calling_in` by `form`.
fn expectation(form: Form, name: &str, created_in: Option<&str>, calling_in: &str) -> Expected {
    // An identifier naming another Region is refused for THAT, whether or not this account
    // holds the function anywhere: it is a fact about the request, settled before anything
    // is looked up.
    let named_region = match form {
        Form::CreatedArn => created_in.unwrap_or(calling_in),
        Form::CallingArn => calling_in,
        _ => calling_in,
    };
    if form.names_a_region() && named_region != calling_in {
        return Expected::Refused(unreachable_region_message(named_region, calling_in));
    }
    match created_in {
        Some(home) if home == calling_in => Expected::Reachable(function_arn(home, name)),
        _ => Expected::Refused(not_found_message(calling_in, name)),
    }
}

/// `GetFunction` on one identifier, in `region`.
async fn get_function_in(router: &MultiServiceRouter, region: &str, identifier: &str) -> Answer {
    call_in(
        router,
        region,
        "GET",
        &format!("{FUNCTIONS_URI}/{identifier}"),
        &Value::Null,
    )
    .await
}

/// `GetFunctionConfiguration` on one identifier, in `region`.
async fn get_function_configuration_in(
    router: &MultiServiceRouter,
    region: &str,
    identifier: &str,
) -> Answer {
    call_in(
        router,
        region,
        "GET",
        &format!("{FUNCTIONS_URI}/{identifier}/configuration"),
        &Value::Null,
    )
    .await
}

/// `ListTags` on one resource ARN, in `region`.
async fn list_tags_in(router: &MultiServiceRouter, region: &str, resource: &str) -> Answer {
    call_in(
        router,
        region,
        "GET",
        &format!("{TAGS_URI}/{resource}"),
        &Value::Null,
    )
    .await
}

/// `TagResource` on one resource ARN, in `region`.
async fn tag_resource_in(
    router: &MultiServiceRouter,
    region: &str,
    resource: &str,
    tags: &[(&str, &str)],
) -> Answer {
    let body = json!({
        "Tags": Value::Object(
            tags.iter()
                .map(|(key, value)| ((*key).to_string(), Value::String((*value).to_string())))
                .collect::<Map<String, Value>>(),
        ),
    });
    call_in(router, region, "POST", &format!("{TAGS_URI}/{resource}"), &body).await
}

/// `UntagResource` on one resource ARN, in `region`. `TagKeys` is bound to the `tagKeys`
/// query parameter, so each key is one repetition of it.
async fn untag_resource_in(
    router: &MultiServiceRouter,
    region: &str,
    resource: &str,
    keys: &[&str],
) -> Answer {
    let query = keys
        .iter()
        .map(|key| format!("tagKeys={key}"))
        .collect::<Vec<String>>()
        .join("&");
    call_in(
        router,
        region,
        "DELETE",
        &format!("{TAGS_URI}/{resource}?{query}"),
        &Value::Null,
    )
    .await
}

/// The tag set a successful `ListTags` reports.
fn tags_of(case: &str, answer: &Answer) -> BTreeMap<String, String> {
    let body = answer.json();
    let tags = body
        .get("Tags")
        .unwrap_or_else(|| panic!("case {case:?}: no Tags member in {}", answer.text()));
    tags.as_object()
        .unwrap_or_else(|| panic!("case {case:?}: Tags is not a map: {tags}"))
        .iter()
        .map(|(key, value)| {
            let text = value
                .as_str()
                .unwrap_or_else(|| panic!("case {case:?}: tag {key:?} is not a string: {value}"));
            (key.clone(), text.to_string())
        })
        .collect()
}

/// The function names `ListFunctions` reports in `region`.
async fn listed_names(router: &MultiServiceRouter, region: &str) -> Vec<String> {
    let answer = call_in(router, region, "GET", FUNCTIONS_URI, &Value::Null).await;
    assert_eq!(
        answer.status,
        200,
        "case {region}: expected 200 from ListFunctions, got {} {}",
        answer.status,
        answer.text()
    );
    answer
        .json()
        .get("Functions")
        .and_then(Value::as_array)
        .map(|entries| {
            entries
                .iter()
                .filter_map(|entry| entry.get("FunctionName").and_then(Value::as_str))
                .map(str::to_string)
                .collect()
        })
        .unwrap_or_default()
}

/// RULE: an operation resolves a `FunctionName` only against the functions of the Region
/// the request was sent to.
#[tokio::test]
async fn a_function_resolves_only_in_the_region_it_was_created_in() {
    let engine = Arc::new(engine::InMemoryEngine::new());
    let router = router_on(&engine);

    create_function_in(&router, EAST, "probe-east", &[("team", "platform")]).await;
    create_function_in(&router, WEST, "probe-west", &[("team", "edge")]).await;

    // One row per (function, Region called, identifier form), for a function of EAST, a
    // function of WEST and a name no Region holds a function under.
    let functions: [(&str, Option<&str>); 3] = [
        ("probe-east", Some(EAST)),
        ("probe-west", Some(WEST)),
        ("probe-absent", None),
    ];
    for (name, created_in) in functions {
        for calling_in in REGIONS {
            for form in FORMS {
                let identifier = form.spell(name, created_in.unwrap_or(calling_in), calling_in);
                let expected = expectation(form, name, created_in, calling_in);

                let read = get_function_in(&router, calling_in, &identifier).await;
                let case = format!("GetFunction {identifier:?} in {calling_in} ({form:?})");
                assert_read(&case, &read, &expected);

                let configuration =
                    get_function_configuration_in(&router, calling_in, &identifier).await;
                let case =
                    format!("GetFunctionConfiguration {identifier:?} in {calling_in} ({form:?})");
                assert_read(&case, &configuration, &expected);
            }
        }
    }
}

/// RULE: the listing reports the functions of the Region it was made in and no others.
#[tokio::test]
async fn a_listing_reports_only_the_functions_of_the_region_it_was_made_in() {
    let engine = Arc::new(engine::InMemoryEngine::new());
    let router = router_on(&engine);

    create_function_in(&router, EAST, "probe-east", &[]).await;
    create_function_in(&router, WEST, "probe-west", &[]).await;
    create_function_in(&router, EAST, "probe-east-second", &[]).await;

    let expected: [(&str, &[&str]); 4] = [
        (EAST, &["probe-east", "probe-east-second"]),
        (WEST, &["probe-west"]),
        (EU, &[]),
        (APAC, &[]),
    ];
    for (region, names) in expected {
        let listed = listed_names(&router, region).await;
        assert_eq!(
            listed,
            names.iter().map(|name| (*name).to_string()).collect::<Vec<String>>(),
            "case ListFunctions in {region}: expected {names:?}, got {listed:?}"
        );
    }
}

/// RULE: the tag operations address a resource by its ARN, so they resolve a function in
/// the same Region scope — and a write addressed to another Region stores nothing.
#[tokio::test]
async fn the_tag_operations_resolve_a_function_in_the_region_the_request_was_sent_to() {
    let engine = Arc::new(engine::InMemoryEngine::new());
    let router = router_on(&engine);

    create_function_in(&router, EAST, "probe-east", &[("team", "platform")]).await;
    create_function_in(&router, WEST, "probe-west", &[("team", "edge")]).await;

    let held: [(&str, &str, &str); 2] = [
        ("probe-east", EAST, "platform"),
        ("probe-west", WEST, "edge"),
    ];
    for (name, created_in, team) in held {
        // In its own Region the tag set the create persisted is what is reported.
        let case = format!("ListTags {name:?} in {created_in}");
        let read = list_tags_in(&router, created_in, &function_arn(created_in, name)).await;
        assert_eq!(
            read.status,
            200,
            "case {case:?}: expected 200, got {} {}",
            read.status,
            read.text()
        );
        assert_eq!(
            tags_of(&case, &read),
            BTreeMap::from([("team".to_string(), team.to_string())]),
            "case {case:?}: the tag set the create persisted must be what is reported"
        );

        for calling_in in REGIONS.into_iter().filter(|region| *region != created_in) {
            // The ARN of the Region the function IS in, read from elsewhere: the two
            // Regions disagree.
            let case = format!("ListTags {name:?} of {created_in} in {calling_in}");
            let read = list_tags_in(&router, calling_in, &function_arn(created_in, name)).await;
            assert_read(
                &case,
                &read,
                &Expected::Refused(unreachable_region_message(created_in, calling_in)),
            );

            // The ARN of the CALLING Region: the Regions agree, and this Region holds no
            // such function.
            let case = format!("ListTags {name:?} of {calling_in} in {calling_in}");
            let read = list_tags_in(&router, calling_in, &function_arn(calling_in, name)).await;
            assert_read(
                &case,
                &read,
                &Expected::Refused(not_found_message(calling_in, name)),
            );

            // A tag WRITE addressed to the function's own ARN from another Region is
            // refused the same way…
            let case = format!("TagResource {name:?} of {created_in} in {calling_in}");
            let written = tag_resource_in(
                &router,
                calling_in,
                &function_arn(created_in, name),
                &[("team", "overwritten"), ("owner", "nobody")],
            )
            .await;
            assert_read(
                &case,
                &written,
                &Expected::Refused(unreachable_region_message(created_in, calling_in)),
            );

            let case = format!("UntagResource {name:?} of {created_in} in {calling_in}");
            let removed = untag_resource_in(
                &router,
                calling_in,
                &function_arn(created_in, name),
                &["team"],
            )
            .await;
            assert_read(
                &case,
                &removed,
                &Expected::Refused(unreachable_region_message(created_in, calling_in)),
            );
        }

        // …and it stored nothing: the tag set in the function's own Region is the one the
        // create persisted, read back after every refusal above.
        let case = format!("ListTags {name:?} in {created_in} after the refused writes");
        let read = list_tags_in(&router, created_in, &function_arn(created_in, name)).await;
        assert_eq!(
            tags_of(&case, &read),
            BTreeMap::from([("team".to_string(), team.to_string())]),
            "case {case:?}: a refused write must leave the tag set exactly as it was"
        );
    }
}
