// SPDX-License-Identifier: CC0-1.0

//! The wire harness every suite in this crate shares: one emulator over one shared
//! engine, and a signed restJson1 call into it.
//!
//! Extracted here so a new suite does not copy it: the suites differ in the rules they
//! assert, not in how they reach the service. Every call goes through the production
//! `MultiServiceRouter` — restJson1 serialization, the modelled-constraint walk, then the
//! handler — so what is asserted is what a signed AWS SDK request observes.

use std::sync::Arc;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_cloudextensions_controlplane::EmulatedService;

/// The region most cases sign for; every ARN they create carries it.
pub const REGION: &str = "us-west-2";

/// The canonical emulator account (`engine::EMULATOR_ACCOUNT_ID`) every ARN carries.
pub const ACCOUNT: &str = "000000000000";

/// An extension the seeded catalog publishes, and the one most cases bind.
pub const SECRETS_EXTENSION: &str = "aws:secretsmanager";

/// A second extension the seeded catalog publishes, whose configuration declares a group
/// setting with a capability inside it.
pub const PARAMETERS_EXTENSION: &str = "aws:parameterstore";

/// A third extension the seeded catalog publishes, released in one version only.
pub const CACHE_EXTENSION: &str = "community:localcache";

/// The extension the seeded catalog publishes for the AppConfig cloud extension, whose
/// HTTP interface this emulator serves.
pub const APPCONFIG_EXTENSION: &str = "aws:appconfig";

/// One emulator with an empty profile store, mounted exactly as the router mounts it.
///
/// The extension catalog is NOT empty: it is seeded with the store, because a released
/// extension is service data rather than something a caller creates.
pub fn emulator() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    // These tests exercise the modelled behaviour, not signature verification.
    router.set_request_authentication(false);
    router.register_service(EmulatedService::new(engine));
    router
}

/// Status and parsed body of one call, signed for `region`. An empty body reads as
/// `Value::Null`.
pub async fn call_in(
    router: &MultiServiceRouter,
    region: &str,
    method: &str,
    uri: &str,
    body: Option<&Value>,
) -> (u16, Value) {
    call_reaching(
        router,
        region,
        &format!("cloudextensions.{region}.amazonaws.com"),
        method,
        uri,
        body,
    )
    .await
}

/// [`call_in`] for a call that reached the emulator at `host` — the `Host` header a client
/// configured with that endpoint sends.
///
/// A suite that asserts an answer does NOT depend on the endpoint a request reached — a
/// release's published documentation link, say — drives the host rather than assuming the
/// default one.
pub async fn call_reaching(
    router: &MultiServiceRouter,
    region: &str,
    host: &str,
    method: &str,
    uri: &str,
    body: Option<&Value>,
) -> (u16, Value) {
    let mut builder = ::http::Request::builder()
        .method(method)
        .uri(uri)
        .header("host", host)
        .header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 \
                 Credential=AKIDEXAMPLE/20260101/{region}/cloudextensions/aws4_request, \
                 SignedHeaders=host, Signature=0000"
            ),
        );
    let payload = match body {
        Some(value) => {
            builder = builder.header("content-type", "application/json");
            ::bytes::Bytes::from(serde_json::to_vec(value).expect("serialize the request body"))
        }
        None => ::bytes::Bytes::new(),
    };
    let request = builder
        .body(payload)
        .expect("a well-formed test request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let error_type = response
        .headers()
        .get("x-amzn-errortype")
        .and_then(|value| value.to_str().ok())
        .map(str::to_string);
    let raw = response.into_body();
    let mut parsed: Value = if raw.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&raw)
            .unwrap_or_else(|_| Value::String(String::from_utf8_lossy(&raw).to_string()))
    };
    // restJson1 carries the error shape in `__type`, and the framework also sets the
    // `x-amzn-errortype` header; fold the header in so one accessor reads either.
    if let (Some(error_type), Value::Object(members)) = (error_type, &mut parsed) {
        members
            .entry("__type")
            .or_insert_with(|| Value::String(error_type));
    }
    (status, parsed)
}

/// [`call_in`] in [`REGION`].
pub async fn call(
    router: &MultiServiceRouter,
    method: &str,
    uri: &str,
    body: Option<&Value>,
) -> (u16, Value) {
    call_in(router, REGION, method, uri, body).await
}

/// The ids the extension catalog publishes, in the order `ListExtensions` walks them.
///
/// Here rather than in a suite because the catalog is service data every suite that is about
/// the published extensions has to ask for, and a suite driven from the catalog covers every
/// extension the service publishes rather than a list repeated per suite.
pub async fn published_extension_ids(router: &MultiServiceRouter) -> Vec<String> {
    let (status, listed) = call(router, "GET", "/extensions", None).await;
    assert_eq!(status, 200, "list the catalog, got {status} {listed}");
    listed["items"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .map(|item| item["id"].as_str().unwrap_or_default().to_string())
        .collect()
}

/// The NAME part of an `ExtensionId` — "its namespace and name joined by a colon" — which is
/// what the extension itself is called.
///
/// Here rather than in a suite because more than one suite holds a published value against the
/// extension it belongs to, and the id is where the extension's own name is written.
pub fn extension_name(extension: &str) -> &str {
    extension
        .split_once(':')
        .map_or(extension, |(_, name)| name)
}

/// The releases `ListExtensionVersions` reports for `extension`, as the items it answered,
/// in the order it reported them.
pub async fn released_versions(router: &MultiServiceRouter, extension: &str) -> Vec<Value> {
    let (status, listed) = call(
        router,
        "GET",
        &format!("/extensions/{}/versions", uri_label(extension)),
        None,
    )
    .await;
    assert_eq!(
        status, 200,
        "case {extension:?}: the version history of a published extension, got {status} {listed}"
    );
    listed["items"].as_array().cloned().unwrap_or_default()
}

/// What the service applies to an entry that states no version policy of its own, and the
/// release the entry then runs — both derived from the extension's published release history
/// (`ListExtensionVersions`) rather than listed in a suite: the service's own policy, which
/// tracks new releases automatically inside the extension's EARLIEST published major line,
/// and the newest release of that line as the one the entry runs.
///
/// That release is also the `latestVersion` such an entry reports, since the line it tracks
/// is the only one its selector leaves eligible.
///
/// Here rather than in a suite because more than one suite creates an entry that states no
/// version policy and has to say what the service then applies.
pub async fn default_version_binding(
    router: &MultiServiceRouter,
    extension: &str,
) -> (Value, String) {
    let released: Vec<::semver::Version> = released_versions(router, extension)
        .await
        .iter()
        .filter_map(|item| item["version"].as_str().map(str::to_string))
        .filter_map(|version| ::semver::Version::parse(&version).ok())
        .collect();
    let earliest_line = released
        .iter()
        .map(|version| version.major)
        .min()
        .unwrap_or_else(|| panic!("case {extension:?}: the catalog publishes no release"));
    let running = released
        .iter()
        .filter(|version| version.major == earliest_line)
        .max()
        .unwrap_or_else(|| panic!("case {extension:?}: the catalog publishes no release"))
        .clone();
    (
        ::serde_json::json!({
            "updateStrategy": "AUTOMATIC",
            "versionSelector": format!("{earliest_line}.x.x"),
        }),
        running.to_string(),
    )
}

/// One value percent-escaped the way an AWS SDK escapes a single URI path segment or one
/// query-parameter value: a resource ARN carries both `:` and `/`, and a non-greedy
/// `@httpLabel` admits neither raw.
///
/// Every byte outside the unreserved set is escaped (`NON_ALPHANUMERIC` keeps `-`, `_`, `.`
/// and `~` as the set's own members), which is what an SDK does for a value that may hold
/// any character.
pub fn uri_label(value: &str) -> String {
    ::percent_encoding::utf8_percent_encode(value, ::percent_encoding::NON_ALPHANUMERIC)
        .to_string()
}

/// A tag map as a request body carries it, built from entries whose keys are not literals.
pub fn tag_map(entries: &[(&str, &str)]) -> Value {
    Value::Object(
        entries
            .iter()
            .map(|(key, value)| ((*key).to_string(), json!(value)))
            .collect(),
    )
}

/// The modelled error shape a failed call reported, without its namespace.
pub fn error_code(body: &Value) -> String {
    body.get("__type")
        .and_then(Value::as_str)
        .unwrap_or("<no __type>")
        .rsplit('#')
        .next()
        .unwrap_or_default()
        .to_string()
}

/// The `message` of an error body.
pub fn error_message(body: &Value) -> String {
    body.get("message")
        .or_else(|| body.get("Message"))
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string()
}

/// The `(field, constraint)` of the first `fieldConstraint` a `ValidationException`
/// reports, or `None` when it reports none.
pub fn field_constraint(body: &Value) -> Option<(String, String)> {
    let constraint = body
        .get("errors")?
        .as_array()?
        .iter()
        .find_map(|error| error.get("fieldConstraint"))?;
    Some((
        constraint
            .get("field")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string(),
        constraint
            .get("constraint")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string(),
    ))
}

/// The `(problem, item)` of the first `semanticError` a `ValidationException` reports, or
/// `None` when it reports none.
pub fn semantic_error(body: &Value) -> Option<(String, String)> {
    let error = body
        .get("errors")?
        .as_array()?
        .iter()
        .find_map(|error| error.get("semanticError"))?;
    Some((
        error
            .get("problem")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string(),
        error
            .get("item")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string(),
    ))
}

/// The `duplicateValue` conflict a `ConflictException` reports as `(field, value,
/// conflictsWith)`, or `None` when it reports another kind of conflict.
pub fn duplicate_value(body: &Value) -> Option<(String, String, String)> {
    let conflict = body.get("conflict")?.get("duplicateValue")?;
    Some((
        conflict
            .get("field")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string(),
        conflict
            .get("value")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string(),
        conflict
            .get("conflictsWith")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string(),
    ))
}

/// The `dependencyState` conflict a `ConflictException` reports as `(dependency,
/// identifier, problem)`, or `None` when it reports another kind of conflict.
pub fn dependency_state(body: &Value) -> Option<(String, String, String)> {
    let conflict = body.get("conflict")?.get("dependencyState")?;
    let member = |name: &str| {
        conflict
            .get(name)
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string()
    };
    Some((
        member("dependency"),
        member("identifier"),
        member("problem"),
    ))
}

/// Create the profile `name` in `region` and answer its body. Panics with the answer when
/// the create did not succeed, so a suite's own assertions are about what it is testing.
pub async fn create_profile_in(router: &MultiServiceRouter, region: &str, name: &str) -> Value {
    let (status, body) = call_in(
        router,
        region,
        "POST",
        "/profiles",
        Some(&json!({ "name": name })),
    )
    .await;
    assert_eq!(
        status, 201,
        "create profile {name} in {region}: unexpected answer {body}"
    );
    body
}

/// [`create_profile_in`] in [`REGION`].
pub async fn create_profile(router: &MultiServiceRouter, name: &str) -> Value {
    create_profile_in(router, REGION, name).await
}

/// The `id` member of a created resource's body.
pub fn id_of(body: &Value) -> String {
    body.get("id")
        .and_then(Value::as_str)
        .unwrap_or_else(|| panic!("no id in {body}"))
        .to_string()
}

/// The dotted paths of every capability the release of `extension` declares as MANDATORY
/// ("Whether this capability is mandatory for the extension to function"), read from the
/// published `GetExtension` configuration rather than listed here, so no suite restates the
/// catalog.
///
/// A capability declared inside a group setting is named by its dotted path, the same path
/// `approve` names it by.
pub async fn required_capability_paths(
    router: &MultiServiceRouter,
    extension: &str,
) -> Vec<String> {
    let (status, read) = call(
        router,
        "GET",
        &format!("/extensions/{}", uri_label(extension)),
        None,
    )
    .await;
    assert_eq!(
        status, 200,
        "case {extension:?}: read the published extension, got {status} {read}"
    );
    fn mandatory(configuration: &Value, prefix: &str, paths: &mut Vec<String>) {
        let path = |id: &str| match prefix.is_empty() {
            true => id.to_string(),
            false => format!("{prefix}.{id}"),
        };
        for capability in configuration["capabilities"]
            .as_array()
            .cloned()
            .unwrap_or_default()
        {
            if capability["required"].as_bool().unwrap_or(false) {
                if let Some(id) = capability["id"].as_str() {
                    paths.push(path(id));
                }
            }
        }
        for setting in configuration["settings"]
            .as_array()
            .cloned()
            .unwrap_or_default()
        {
            if let (Some(group), Some(id)) =
                (setting["definition"].get("group"), setting["id"].as_str())
            {
                mandatory(group, &path(id), paths);
            }
        }
    }
    let mut paths = Vec::new();
    mandatory(&read["configuration"], "", &mut paths);
    paths
}

/// Create an entry for `extension` in the profile `profile` with the request members
/// `request` carries beside `extensionIdentifier`, and answer its status and body.
///
/// A request that states NO `approve` member approves the extension's mandatory capabilities
/// ([`required_capability_paths`]), because a binding that leaves one of them unapproved is
/// refused: a suite that is not about the approval gate still has to pass it. A request that
/// states `approve` — including an empty list — is sent exactly as the case wrote it.
pub async fn create_entry(
    router: &MultiServiceRouter,
    profile: &str,
    extension: &str,
    request: Value,
) -> (u16, Value) {
    let mut body = request;
    body["extensionIdentifier"] = json!(extension);
    if body.get("approve").is_none() {
        body["approve"] = json!(required_capability_paths(router, extension).await);
    }
    call(
        router,
        "POST",
        &format!("/profiles/{profile}/entries"),
        Some(&body),
    )
    .await
}
