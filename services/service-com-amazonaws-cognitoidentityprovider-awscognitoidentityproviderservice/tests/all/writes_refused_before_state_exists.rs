// SPDX-License-Identifier: CC0-1.0

//! Configurations this service does not hold are refused BEFORE anything is
//! written, over the wire, driven exactly as an SDK drives it (`POST /` with
//! `X-Amz-Target: AWSCognitoIdentityProviderService.<Op>`).
//!
//! Each rule below is a cross-member precondition: it holds over the state a
//! request would LEAVE behind, so it is decided before the resource is stored
//! and a refused request leaves the store exactly as it was — which every row
//! asserts by reading the store back afterwards.
//!
//! * A user pool resolves the name a sign-in presents in ONE of the two ways its
//!   configuration can describe, so a create that sets both `AliasAttributes`
//!   and `UsernameAttributes` is refused with `InvalidParameterException`.
//! * A CUSTOM attribute of a pool carries no required-value precondition, so
//!   either writer of a pool's schema — the create that configures it and the
//!   add that grows it — refuses an entry declaring one as `Required`.
//! * A declared length bound bounds the length of a value the pool would store,
//!   so either schema writer refuses a bound longer than the longest value any
//!   attribute may hold, naming the attribute as the schema holds it.
//! * An IdP identifier routes a sign-in to ONE provider, so a provider write
//!   that would bind an identifier another provider of the same pool already
//!   holds is refused, naming the identifier and that provider.
//! * Every `SupportedIdentityProviders` entry of an app client names a provider
//!   of its pool, beside the built-in name standing for the pool's own local
//!   users, so an entry that resolves to neither is refused — and the refused
//!   create leaves the pool's app-client list empty.
//! * A machine-to-machine token authorizes only scopes the pool still defines
//!   when it is issued, whether the request named them or they come from the app
//!   client's stored configuration, so a scope whose resource server is gone
//!   refuses the grant with `NotAuthorizedException`.
//! * These same settings are a user's MFA setting, which only a pool asking for
//!   a second factor has for a user of it to change, whatever the submitted
//!   `MFAOptions` list carries.
//!
//! Each table row names the case it asserts and every assertion reports the
//! actual value.

use std::sync::Arc;

use bytes::Bytes;
use serde_json::{json, Map, Value};
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_cognitoidentityprovider_awscognitoidentityproviderservice as cognito_idp;

/// A request's SigV4 credential scope is what routes it to this service. The
/// signature is never checked here: the suite turns request authentication off.
const AUTHORIZATION: &str = "AWS4-HMAC-SHA256 \
     Credential=AKIDEXAMPLE/20260101/us-east-1/cognito-idp/aws4_request, \
     SignedHeaders=host;x-amz-date, Signature=0000";

/// This service's regional endpoint host, which a signed call is addressed to.
const ENDPOINT_HOST: &str = "cognito-idp.us-east-1.amazonaws.com";

/// The error class a refused configuration carries.
const INVALID_PARAMETER: &str = "InvalidParameterException";

/// The HTTP status of every refusal below.
const REFUSED: u16 = 400;

/// One emulator with just this service mounted.
fn router() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.register_service(cognito_idp::EmulatedService::new(engine));
    router.set_request_authentication(false);
    router
}

/// Dispatch `operation` with `body` and return its status and JSON response
/// body.
async fn call(router: &MultiServiceRouter, operation: &str, body: &Value) -> (u16, Value) {
    let request = http::Request::builder()
        .method("POST")
        .uri("/")
        .header("host", ENDPOINT_HOST)
        .header("content-type", "application/x-amz-json-1.1")
        .header(
            "x-amz-target",
            format!("AWSCognitoIdentityProviderService.{operation}"),
        )
        .header("authorization", AUTHORIZATION)
        .body(Bytes::from(body.to_string()))
        .expect("the request is well formed");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let payload = if response.body().is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(response.body()).unwrap_or_else(|error| {
            panic!(
                "{operation} answered a body that is not JSON ({error}): {:?}",
                String::from_utf8_lossy(response.body())
            )
        })
    };
    (status, payload)
}

/// Call `operation`, requiring success, and return its response body.
async fn ok(router: &MultiServiceRouter, operation: &str, body: &Value) -> Value {
    let (status, payload) = call(router, operation, body).await;
    assert_eq!(
        status, 200,
        "{operation} must succeed, got {status} with {payload}"
    );
    payload
}

/// The `__type` of an error body, which is the wire error code.
fn error_code(payload: &Value) -> &str {
    payload
        .get("__type")
        .and_then(Value::as_str)
        .unwrap_or("<no __type>")
}

/// The `message` of an error body.
fn error_message(payload: &Value) -> &str {
    payload
        .get("message")
        .and_then(Value::as_str)
        .unwrap_or("<no message>")
}

/// Create a pool named `pool_name` with `members` beside its name, and return
/// its minted id.
async fn pool_with(router: &MultiServiceRouter, pool_name: &str, members: &Value) -> String {
    let created = ok(router, "CreateUserPool", &create_pool_body(pool_name, members)).await;
    created["UserPool"]["Id"]
        .as_str()
        .unwrap_or_else(|| panic!("a minted pool id: {created}"))
        .to_string()
}

/// Create a plain pool named `pool_name` and return its minted id.
async fn pool(router: &MultiServiceRouter, pool_name: &str) -> String {
    pool_with(router, pool_name, &json!({})).await
}

/// `members` as a `CreateUserPool` body for `pool_name`.
fn create_pool_body(pool_name: &str, members: &Value) -> Value {
    let mut body = members
        .as_object()
        .cloned()
        .unwrap_or_else(|| panic!("the row's members are a JSON object: {members}"));
    body.insert("PoolName".to_string(), json!(pool_name));
    Value::Object(body)
}

/// How many pools this emulator holds, as `ListUserPools` reports them.
async fn pool_count(router: &MultiServiceRouter) -> usize {
    ok(router, "ListUserPools", &json!({ "MaxResults": 60 })).await["UserPools"]
        .as_array()
        .map(Vec::len)
        .unwrap_or_default()
}

/// The schema of `user_pool_id`, as `DescribeUserPool` renders it.
async fn pool_schema(router: &MultiServiceRouter, user_pool_id: &str) -> Vec<Value> {
    ok(
        router,
        "DescribeUserPool",
        &json!({ "UserPoolId": user_pool_id }),
    )
    .await["UserPool"]["SchemaAttributes"]
        .as_array()
        .cloned()
        .unwrap_or_default()
}

/// One row of the sign-in-name table: the two members a create configures, and
/// whether the pool is one this service holds.
struct SignInNameCase {
    case: &'static str,
    /// The `AliasAttributes` the create carries, and `None` for a create that
    /// carries the member not at all.
    alias: Option<&'static [&'static str]>,
    /// The `UsernameAttributes` the create carries, likewise.
    username: Option<&'static [&'static str]>,
    refused: bool,
}

/// The rows differ along which of the two members the create configures, along
/// the COUNT of attributes in each, along whether a member is absent or an empty
/// list, and along WHICH attributes they name. The names are the whole of each
/// member's catalogue:
/// `smithy_query(query="shape",shape="AliasAttributeType,UsernameAttributeType")`
/// — `phone_number`, `email` and `preferred_username` for an alias, and
/// `phone_number` and `email` for a username.
const SIGN_IN_NAME_CASES: &[SignInNameCase] = &[
    SignInNameCase {
        case: "no sign-in-name members at all",
        alias: None,
        username: None,
        refused: false,
    },
    SignInNameCase {
        case: "alias attributes alone",
        alias: Some(&["email"]),
        username: None,
        refused: false,
    },
    SignInNameCase {
        case: "every alias attribute of the catalogue, alone",
        alias: Some(&["phone_number", "email", "preferred_username"]),
        username: None,
        refused: false,
    },
    SignInNameCase {
        case: "username attributes alone",
        alias: None,
        username: Some(&["phone_number"]),
        refused: false,
    },
    SignInNameCase {
        case: "every username attribute of the catalogue, alone",
        alias: None,
        username: Some(&["phone_number", "email"]),
        refused: false,
    },
    SignInNameCase {
        case: "one attribute in each member",
        alias: Some(&["preferred_username"]),
        username: Some(&["email"]),
        refused: true,
    },
    SignInNameCase {
        case: "several attributes in each member",
        alias: Some(&["phone_number", "email", "preferred_username"]),
        username: Some(&["phone_number", "email"]),
        refused: true,
    },
    SignInNameCase {
        case: "the same attribute in both members",
        alias: Some(&["email"]),
        username: Some(&["email"]),
        refused: true,
    },
    SignInNameCase {
        case: "alias attributes beside an empty username list, which configures no username",
        alias: Some(&["email"]),
        username: Some(&[]),
        refused: false,
    },
    SignInNameCase {
        case: "username attributes beside an empty alias list, which configures no alias",
        alias: Some(&[]),
        username: Some(&["email"]),
        refused: false,
    },
    SignInNameCase {
        case: "both members empty, which configures neither",
        alias: Some(&[]),
        username: Some(&[]),
        refused: false,
    },
];

/// The sentence a create configuring both sign-in-name members is refused with:
/// entirely fixed text, naming neither member's attributes nor the pool.
const ALIAS_AND_USERNAME_MESSAGE: &str =
    "Only one of the aliasAttributes or usernameAttributes can be set in a User pool.";

#[tokio::test]
async fn a_pool_resolves_a_sign_in_name_one_way_only() {
    let router = router();

    for (index, row) in SIGN_IN_NAME_CASES.iter().enumerate() {
        let case = row.case;
        let mut members = Map::new();
        if let Some(alias) = row.alias {
            members.insert("AliasAttributes".to_string(), json!(alias));
        }
        if let Some(username) = row.username {
            members.insert("UsernameAttributes".to_string(), json!(username));
        }
        let before = pool_count(&router).await;
        let (status, payload) = call(
            &router,
            "CreateUserPool",
            &create_pool_body(&format!("sign-in-name-{index}"), &Value::Object(members)),
        )
        .await;
        let after = pool_count(&router).await;

        if row.refused {
            assert_eq!(
                (status, error_code(&payload), error_message(&payload)),
                (REFUSED, INVALID_PARAMETER, ALIAS_AND_USERNAME_MESSAGE),
                "case {case:?}: expected the sign-in-name refusal, got {status} with {payload}"
            );
            assert_eq!(
                after, before,
                "case {case:?}: a refused create stores no pool, got {after} pools"
            );
        } else {
            assert_eq!(
                status, 200,
                "case {case:?}: the configuration is one a pool can hold, got {status} with \
                 {payload}"
            );
            assert_eq!(
                after,
                before + 1,
                "case {case:?}: an accepted create stores one pool, got {after} pools"
            );
            // The configuration is stored as submitted, so the read renders the
            // member the create configured and leaves the other one out.
            let stored = &payload["UserPool"];
            for (member, configured) in [
                ("AliasAttributes", row.alias),
                ("UsernameAttributes", row.username),
            ] {
                let expected = match configured {
                    Some(values) if !values.is_empty() => json!(values),
                    _ => Value::Null,
                };
                assert_eq!(
                    stored.get(member).cloned().unwrap_or(Value::Null),
                    expected,
                    "case {case:?}: expected {member} to be {expected}, got {stored}"
                );
            }
        }
    }
}

/// One row of the required-attribute table: one schema entry, and whether a
/// write declaring it is refused.
struct RequiredAttributeCase {
    case: &'static str,
    /// The schema entry, as an SDK sends it.
    entry: fn() -> Value,
    /// Whether the entry names a STANDARD attribute, which only the create may
    /// configure: the add writes custom attributes alone
    /// (`smithy_query(query="operation",operation="AddCustomAttributes")`).
    standard: bool,
    refused: bool,
}

/// The rows differ along whether the entry is required at all, along the data
/// type and the namespace of the attribute it declares (a plain custom one, a
/// developer-only one, a name already carrying the custom prefix), and along
/// whether it names a standard attribute of the pool instead.
const REQUIRED_ATTRIBUTE_CASES: &[RequiredAttributeCase] = &[
    RequiredAttributeCase {
        case: "a custom attribute that asks for no required value",
        entry: || json!({ "Name": "team", "AttributeDataType": "String", "Required": false }),
        standard: false,
        refused: false,
    },
    RequiredAttributeCase {
        case: "a custom attribute that leaves Required out altogether",
        entry: || json!({ "Name": "squad", "AttributeDataType": "String" }),
        standard: false,
        refused: false,
    },
    RequiredAttributeCase {
        case: "a required custom string attribute",
        entry: || json!({ "Name": "badge", "AttributeDataType": "String", "Required": true }),
        standard: false,
        refused: true,
    },
    RequiredAttributeCase {
        case: "a required custom number attribute",
        entry: || json!({ "Name": "level", "AttributeDataType": "Number", "Required": true }),
        standard: false,
        refused: true,
    },
    RequiredAttributeCase {
        case: "a required developer-only custom attribute",
        entry: || json!({
            "Name": "ledger",
            "AttributeDataType": "String",
            "DeveloperOnlyAttribute": true,
            "Required": true,
        }),
        standard: false,
        refused: true,
    },
    RequiredAttributeCase {
        case: "a required attribute whose name already carries the custom prefix",
        entry: || json!({ "Name": "custom:tier", "AttributeDataType": "String", "Required": true }),
        standard: false,
        refused: true,
    },
    RequiredAttributeCase {
        case: "a required STANDARD attribute, which is a precondition a pool does hold",
        entry: || json!({ "Name": "email", "AttributeDataType": "String", "Required": true }),
        standard: true,
        refused: false,
    },
    RequiredAttributeCase {
        case: "another required standard attribute",
        entry: || json!({ "Name": "family_name", "AttributeDataType": "String", "Required": true }),
        standard: true,
        refused: false,
    },
];

/// The sentence a schema write declaring a required custom attribute is refused
/// with: entirely fixed text, naming neither the attribute nor the pool.
const REQUIRED_CUSTOM_ATTRIBUTE_MESSAGE: &str =
    "Required custom attributes are not supported currently.";

#[tokio::test]
async fn a_required_custom_attribute_is_refused_by_both_schema_writers() {
    let router = router();

    // The CREATE path: the schema a new pool is configured with.
    for (index, row) in REQUIRED_ATTRIBUTE_CASES.iter().enumerate() {
        let case = row.case;
        let before = pool_count(&router).await;
        let (status, payload) = call(
            &router,
            "CreateUserPool",
            &create_pool_body(
                &format!("required-attribute-{index}"),
                &json!({ "Schema": [(row.entry)()] }),
            ),
        )
        .await;
        let after = pool_count(&router).await;
        if row.refused {
            assert_eq!(
                (status, error_code(&payload), error_message(&payload)),
                (REFUSED, INVALID_PARAMETER, REQUIRED_CUSTOM_ATTRIBUTE_MESSAGE),
                "case {case:?} on CreateUserPool: expected the required-attribute refusal, got \
                 {status} with {payload}"
            );
            assert_eq!(
                after, before,
                "case {case:?} on CreateUserPool: a refused create stores no pool, got {after} \
                 pools"
            );
        } else {
            assert_eq!(
                status, 200,
                "case {case:?} on CreateUserPool: the schema is one a pool can hold, got {status} \
                 with {payload}"
            );
        }
    }

    // The ADD path: the schema of a pool that already exists, which grows with
    // custom attributes alone — so a row naming a standard attribute is not one
    // this writer takes at all and is left to the create above.
    let user_pool_id = pool(&router, "required-attribute-add-pool").await;
    for row in REQUIRED_ATTRIBUTE_CASES.iter().filter(|row| !row.standard) {
        let case = row.case;
        let standing = pool_schema(&router, &user_pool_id).await;
        let (status, payload) = call(
            &router,
            "AddCustomAttributes",
            &json!({ "UserPoolId": &user_pool_id, "CustomAttributes": [(row.entry)()] }),
        )
        .await;
        let schema = pool_schema(&router, &user_pool_id).await;
        if row.refused {
            assert_eq!(
                (status, error_code(&payload), error_message(&payload)),
                (REFUSED, INVALID_PARAMETER, REQUIRED_CUSTOM_ATTRIBUTE_MESSAGE),
                "case {case:?} on AddCustomAttributes: expected the required-attribute refusal, \
                 got {status} with {payload}"
            );
            assert_eq!(
                schema, standing,
                "case {case:?} on AddCustomAttributes: a refused add grows the schema by nothing, \
                 got {schema:?}"
            );
        } else {
            assert_eq!(
                status, 200,
                "case {case:?} on AddCustomAttributes: the attribute is one a pool can hold, got \
                 {status} with {payload}"
            );
            assert!(
                schema.len() > standing.len(),
                "case {case:?} on AddCustomAttributes: an accepted add grows the schema, got \
                 {schema:?}"
            );
        }
    }

    // A whole request is judged before any of it is stored, so one required
    // entry refuses every attribute beside it, wherever it sits in the list.
    let standing = pool_schema(&router, &user_pool_id).await;
    let (status, payload) = call(
        &router,
        "AddCustomAttributes",
        &json!({
            "UserPoolId": &user_pool_id,
            "CustomAttributes": [
                { "Name": "first", "AttributeDataType": "String" },
                { "Name": "second", "AttributeDataType": "String", "Required": true },
                { "Name": "third", "AttributeDataType": "String" },
            ],
        }),
    )
    .await;
    assert_eq!(
        (status, error_code(&payload), error_message(&payload)),
        (REFUSED, INVALID_PARAMETER, REQUIRED_CUSTOM_ATTRIBUTE_MESSAGE),
        "case {:?}: expected the required-attribute refusal, got {status} with {payload}",
        "a required entry among attributes a pool could hold"
    );
    let schema = pool_schema(&router, &user_pool_id).await;
    assert_eq!(
        schema, standing,
        "case {:?}: a refused add stores none of its attributes, got {schema:?}",
        "a required entry among attributes a pool could hold"
    );
}

/// One row of the length-bound table: the `StringAttributeConstraints` one
/// custom attribute declares, and whether a write declaring it is refused.
struct LengthBoundCase {
    case: &'static str,
    /// The bounds the entry declares, as an SDK sends them.
    constraints: fn() -> Value,
    refused: bool,
}

/// The most characters one attribute's value may carry, which is the ceiling a
/// declared length bound sits inside: `AttributeType.Value` targets
/// `AttributeValueType`, which is `@length(max: 2048)`
/// (`smithy_query(query="shape",shape="AttributeType,AttributeValueType")`).
const MAX_ATTRIBUTE_VALUE_LENGTH: usize = 2048;

/// The rows differ along WHICH bound carries the value (the minimum, the
/// maximum, both), and along where that value sits relative to the published
/// ceiling: below it, exactly at it, one past it, far past it, and spelled with
/// leading zeros or a fraction so that two spellings of one bound answer alike.
const LENGTH_BOUND_CASES: &[LengthBoundCase] = &[
    LengthBoundCase {
        case: "bounds well inside the ceiling",
        constraints: || json!({ "MinLength": "2", "MaxLength": "32" }),
        refused: false,
    },
    LengthBoundCase {
        case: "a maximum exactly at the ceiling",
        constraints: || json!({ "MaxLength": "2048" }),
        refused: false,
    },
    LengthBoundCase {
        case: "a minimum exactly at the ceiling",
        constraints: || json!({ "MinLength": "2048", "MaxLength": "2048" }),
        refused: false,
    },
    LengthBoundCase {
        case: "a maximum at the ceiling, written with leading zeros",
        constraints: || json!({ "MaxLength": "0002048" }),
        refused: false,
    },
    LengthBoundCase {
        case: "a maximum one past the ceiling",
        constraints: || json!({ "MaxLength": "2049" }),
        refused: true,
    },
    LengthBoundCase {
        case: "a maximum far past the ceiling",
        constraints: || json!({ "MinLength": "0", "MaxLength": "4096" }),
        refused: true,
    },
    LengthBoundCase {
        case: "a maximum past the ceiling, written with leading zeros",
        constraints: || json!({ "MaxLength": "00004096" }),
        refused: true,
    },
    LengthBoundCase {
        case: "a maximum a fraction past the ceiling",
        constraints: || json!({ "MaxLength": "2048.5" }),
        refused: true,
    },
    LengthBoundCase {
        case: "a maximum larger than any integer this emulator holds",
        constraints: || json!({ "MaxLength": "99999999999999999999999999999999999999999" }),
        refused: true,
    },
    LengthBoundCase {
        case: "a minimum past the ceiling",
        constraints: || json!({ "MinLength": "4096" }),
        refused: true,
    },
];

#[tokio::test]
async fn a_declared_length_bound_sits_inside_the_longest_value_an_attribute_may_hold() {
    let router = router();

    // The CREATE path: the schema a new pool is configured with. The attribute is
    // a custom one, so the refusal names it under the prefix the schema holds it
    // by.
    for (index, row) in LENGTH_BOUND_CASES.iter().enumerate() {
        let case = row.case;
        let before = pool_count(&router).await;
        let (status, payload) = call(
            &router,
            "CreateUserPool",
            &create_pool_body(
                &format!("length-bound-{index}"),
                &json!({
                    "Schema": [{
                        "Name": "bio",
                        "AttributeDataType": "String",
                        "StringAttributeConstraints": (row.constraints)(),
                    }],
                }),
            ),
        )
        .await;
        let after = pool_count(&router).await;
        if row.refused {
            assert_eq!(
                (status, error_code(&payload), error_message(&payload)),
                (
                    REFUSED,
                    INVALID_PARAMETER,
                    &format!(
                        "Attribute custom:bio cannot have a length longer than \
                         {MAX_ATTRIBUTE_VALUE_LENGTH}"
                    )[..]
                ),
                "case {case:?} on CreateUserPool: expected the length-bound refusal, got {status} \
                 with {payload}"
            );
            assert_eq!(
                after, before,
                "case {case:?} on CreateUserPool: a refused create stores no pool, got {after} \
                 pools"
            );
        } else {
            assert_eq!(
                status, 200,
                "case {case:?} on CreateUserPool: the bounds are ones a pool can hold, got \
                 {status} with {payload}"
            );
        }
    }

    // The ADD path asks the same question of the attributes it appends, and names
    // the STANDARD attribute by its own name where the create configures one.
    let user_pool_id = pool(&router, "length-bound-add-pool").await;
    for (index, row) in LENGTH_BOUND_CASES.iter().enumerate() {
        let case = row.case;
        let standing = pool_schema(&router, &user_pool_id).await;
        let (status, payload) = call(
            &router,
            "AddCustomAttributes",
            &json!({
                "UserPoolId": &user_pool_id,
                "CustomAttributes": [{
                    "Name": format!("bio{index}"),
                    "AttributeDataType": "String",
                    "StringAttributeConstraints": (row.constraints)(),
                }],
            }),
        )
        .await;
        let schema = pool_schema(&router, &user_pool_id).await;
        if row.refused {
            assert_eq!(
                (status, error_code(&payload), error_message(&payload)),
                (
                    REFUSED,
                    INVALID_PARAMETER,
                    &format!(
                        "Attribute custom:bio{index} cannot have a length longer than \
                         {MAX_ATTRIBUTE_VALUE_LENGTH}"
                    )[..]
                ),
                "case {case:?} on AddCustomAttributes: expected the length-bound refusal, got \
                 {status} with {payload}"
            );
            assert_eq!(
                schema, standing,
                "case {case:?} on AddCustomAttributes: a refused add grows the schema by nothing, \
                 got {schema:?}"
            );
        } else {
            assert_eq!(
                status, 200,
                "case {case:?} on AddCustomAttributes: the bounds are ones a pool can hold, got \
                 {status} with {payload}"
            );
        }
    }

    // A standard attribute the create reconfigures is named by its own name, and
    // a NUMBER attribute's bounds are values rather than lengths, so the same
    // figure is no length to bound at all.
    let (status, payload) = call(
        &router,
        "CreateUserPool",
        &create_pool_body(
            "length-bound-standard",
            &json!({
                "Schema": [{
                    "Name": "address",
                    "AttributeDataType": "String",
                    "StringAttributeConstraints": { "MaxLength": "4096" },
                }],
            }),
        ),
    )
    .await;
    assert_eq!(
        (status, error_code(&payload), error_message(&payload)),
        (
            REFUSED,
            INVALID_PARAMETER,
            &format!(
                "Attribute address cannot have a length longer than {MAX_ATTRIBUTE_VALUE_LENGTH}"
            )[..]
        ),
        "case {:?}: expected the length-bound refusal, got {status} with {payload}",
        "a standard attribute's maximum past the ceiling"
    );
    let user_pool_id = pool_with(
        &router,
        "number-bound-pool",
        &json!({
            "Schema": [{
                "Name": "score",
                "AttributeDataType": "Number",
                "NumberAttributeConstraints": { "MinValue": "0", "MaxValue": "4096" },
            }],
        }),
    )
    .await;
    let schema = pool_schema(&router, &user_pool_id).await;
    let stored = schema
        .iter()
        .find(|entry| entry["Name"] == json!("custom:score"))
        .cloned()
        .unwrap_or(Value::Null);
    assert_eq!(
        stored["NumberAttributeConstraints"],
        json!({ "MinValue": "0", "MaxValue": "4096" }),
        "case {:?}: a number attribute's bounds are values, not lengths, got {stored}",
        "a number attribute bounded past the length ceiling"
    );
}

/// The identity providers of `user_pool_id`, as `ListIdentityProviders` renders
/// them.
async fn providers(router: &MultiServiceRouter, user_pool_id: &str) -> Vec<Value> {
    ok(
        router,
        "ListIdentityProviders",
        &json!({ "UserPoolId": user_pool_id, "MaxResults": 60 }),
    )
    .await["Providers"]
        .as_array()
        .cloned()
        .unwrap_or_default()
}

/// A `CreateIdentityProvider` body for a SAML provider named `provider_name`
/// carrying `identifiers`.
fn saml_provider(user_pool_id: &str, provider_name: &str, identifiers: &[&str]) -> Value {
    json!({
        "UserPoolId": user_pool_id,
        "ProviderName": provider_name,
        "ProviderType": "SAML",
        "ProviderDetails": {
            "MetadataFile": "<EntityDescriptor entityID=\"https://saml.example.com\"/>",
        },
        "IdpIdentifiers": identifiers,
    })
}

#[tokio::test]
async fn an_idp_identifier_belongs_to_one_provider_of_a_pool() {
    let router = router();
    let user_pool_id = pool(&router, "idp-identifier-pool").await;

    // The provider that takes the identifiers first. Its list spans the member's
    // forms: a bare label, a domain name and an address.
    let held: [&str; 3] = ["corp", "corp.example.com", "corp+eu@example.com"];
    ok(
        &router,
        "CreateIdentityProvider",
        &saml_provider(&user_pool_id, "CorpSAML", &held),
    )
    .await;

    // The rows differ along WHICH of the held identifiers is reused, along the
    // POSITION of the taken one in the requested list, and along how many free
    // identifiers accompany it.
    let rows: Vec<(&str, Vec<&str>, Option<&str>)> = vec![
        ("free identifiers alone", vec!["eu", "eu.example.com"], None),
        ("no identifiers at all", vec![], None),
        ("the first held identifier", vec![held[0]], Some(held[0])),
        ("a held identifier that is a domain name", vec![held[1]], Some(held[1])),
        ("the last held identifier", vec![held[2]], Some(held[2])),
        (
            "a held identifier after a free one",
            vec!["free", held[1]],
            Some(held[1]),
        ),
        (
            "a held identifier before a free one",
            vec![held[1], "free"],
            Some(held[1]),
        ),
    ];

    for (index, (case, requested, taken)) in rows.iter().enumerate() {
        let before = providers(&router, &user_pool_id).await;
        let provider_name = format!("CandidateSAML{index}");
        let (status, payload) = call(
            &router,
            "CreateIdentityProvider",
            &saml_provider(&user_pool_id, &provider_name, requested),
        )
        .await;
        let after = providers(&router, &user_pool_id).await;

        if let Some(taken) = taken {
            assert_eq!(
                (status, error_code(&payload), error_message(&payload)),
                (
                    REFUSED,
                    INVALID_PARAMETER,
                    &format!(
                        "IdP Identifier {taken} is already associated with a different identity \
                         provider CorpSAML"
                    )[..]
                ),
                "case {case:?}: expected the identifier refusal, got {status} with {payload}"
            );
            assert_eq!(
                after, before,
                "case {case:?}: a refused create stores no provider, got {after:?}"
            );
        } else {
            assert_eq!(
                status, 200,
                "case {case:?}: free identifiers are ones a provider can hold, got {status} with \
                 {payload}"
            );
            assert_eq!(
                after.len(),
                before.len() + 1,
                "case {case:?}: an accepted create stores one provider, got {after:?}"
            );
        }
    }

    // The UPDATE path asks the same question of the identifiers it replaces: a
    // provider may keep (and re-state) its own, and may not take another's.
    let kept = ok(
        &router,
        "UpdateIdentityProvider",
        &json!({
            "UserPoolId": &user_pool_id,
            "ProviderName": "CorpSAML",
            "IdpIdentifiers": [held[1], held[0]],
        }),
    )
    .await;
    assert_eq!(
        kept["IdentityProvider"]["IdpIdentifiers"],
        json!([held[1], held[0]]),
        "case {:?}: a provider keeps identifiers it already holds, got {kept}",
        "an update re-stating the provider's own identifiers"
    );

    let other = "EuSAML";
    ok(
        &router,
        "CreateIdentityProvider",
        &saml_provider(&user_pool_id, other, &["eu.example.test"]),
    )
    .await;
    let before = ok(
        &router,
        "DescribeIdentityProvider",
        &json!({ "UserPoolId": &user_pool_id, "ProviderName": other }),
    )
    .await;
    let (status, payload) = call(
        &router,
        "UpdateIdentityProvider",
        &json!({
            "UserPoolId": &user_pool_id,
            "ProviderName": other,
            "IdpIdentifiers": [held[1]],
        }),
    )
    .await;
    assert_eq!(
        (status, error_code(&payload), error_message(&payload)),
        (
            REFUSED,
            INVALID_PARAMETER,
            &format!(
                "IdP Identifier {} is already associated with a different identity provider \
                 CorpSAML",
                held[1]
            )[..]
        ),
        "case {:?}: the update owes the same refusal, got {status} with {payload}",
        "an update taking another provider's identifier"
    );
    let after = ok(
        &router,
        "DescribeIdentityProvider",
        &json!({ "UserPoolId": &user_pool_id, "ProviderName": other }),
    )
    .await;
    assert_eq!(
        after, before,
        "case {:?}: a refused update leaves the provider alone, got {after}",
        "an update taking another provider's identifier"
    );
}

/// The app clients of `user_pool_id`, as `ListUserPoolClients` renders them.
async fn clients(router: &MultiServiceRouter, user_pool_id: &str) -> Vec<Value> {
    ok(
        router,
        "ListUserPoolClients",
        &json!({ "UserPoolId": user_pool_id, "MaxResults": 60 }),
    )
    .await["UserPoolClients"]
        .as_array()
        .cloned()
        .unwrap_or_default()
}

#[tokio::test]
async fn a_supported_identity_provider_names_one_the_pool_holds() {
    let router = router();
    let user_pool_id = pool(&router, "supported-provider-pool").await;
    // The ONE provider this pool is configured with, so every row below is
    // judged against a pool that holds some provider and not others.
    ok(
        &router,
        "CreateIdentityProvider",
        &saml_provider(&user_pool_id, "CorpSAML", &["corp.example.com"]),
    )
    .await;

    // The rows differ along WHETHER each named provider is configured, along the
    // POSITION of the unknown one in the list, along the COUNT of entries, and
    // along the KIND of name: the built-in one that needs no provider, a
    // configured SAML provider, a social provider nothing configured, a name
    // that differs only in case, and the empty list.
    let rows: Vec<(&str, Vec<&str>, Option<&str>)> = vec![
        ("the built-in provider alone", vec!["COGNITO"], None),
        ("the configured provider alone", vec!["CorpSAML"], None),
        (
            "the built-in provider beside the configured one",
            vec!["COGNITO", "CorpSAML"],
            None,
        ),
        ("no providers at all", vec![], None),
        (
            "a provider the pool does not hold",
            vec!["NoSuchProvider"],
            Some("NoSuchProvider"),
        ),
        (
            "a social provider nothing configured for this pool",
            vec!["Facebook"],
            Some("Facebook"),
        ),
        (
            "the configured provider's name in another case",
            vec!["corpsaml"],
            Some("corpsaml"),
        ),
        (
            "an unknown provider after names the pool resolves",
            vec!["COGNITO", "CorpSAML", "Google"],
            Some("Google"),
        ),
        (
            "an unknown provider before a name the pool resolves",
            vec!["Google", "COGNITO"],
            Some("Google"),
        ),
    ];

    // The app client every update row is applied to, which no refusal may touch.
    let standing = ok(
        &router,
        "CreateUserPoolClient",
        &json!({
            "UserPoolId": &user_pool_id,
            "ClientName": "standing",
            "SupportedIdentityProviders": ["COGNITO"],
        }),
    )
    .await;
    let standing_id = standing["UserPoolClient"]["ClientId"]
        .as_str()
        .unwrap_or_else(|| panic!("a minted client id: {standing}"))
        .to_string();

    for (index, (case, requested, unknown)) in rows.iter().enumerate() {
        let before = clients(&router, &user_pool_id).await;
        let (status, payload) = call(
            &router,
            "CreateUserPoolClient",
            &json!({
                "UserPoolId": &user_pool_id,
                "ClientName": format!("candidate-{index}"),
                "SupportedIdentityProviders": requested,
            }),
        )
        .await;
        let after = clients(&router, &user_pool_id).await;

        let expected = unknown.map(|provider_name| {
            format!("The provider {provider_name} does not exist for User Pool {user_pool_id}.")
        });
        if let Some(expected) = expected.as_deref() {
            assert_eq!(
                (status, error_code(&payload), error_message(&payload)),
                (REFUSED, INVALID_PARAMETER, expected),
                "case {case:?}: expected the unknown-provider refusal, got {status} with {payload}"
            );
            // The read path follows from the write: a client AWS never creates
            // is in no listing of the pool's app clients either.
            assert_eq!(
                after, before,
                "case {case:?}: a refused create stores no app client, got {after:?}"
            );

            let (status, payload) = call(
                &router,
                "UpdateUserPoolClient",
                &json!({
                    "UserPoolId": &user_pool_id,
                    "ClientId": &standing_id,
                    "SupportedIdentityProviders": requested,
                }),
            )
            .await;
            assert_eq!(
                (status, error_code(&payload), error_message(&payload)),
                (REFUSED, INVALID_PARAMETER, expected),
                "case {case:?}: the update owes the same refusal, got {status} with {payload}"
            );
        } else {
            assert_eq!(
                status, 200,
                "case {case:?}: every named provider resolves, got {status} with {payload}"
            );
            assert_eq!(
                after.len(),
                before.len() + 1,
                "case {case:?}: an accepted create stores one app client, got {after:?}"
            );
            let created = &payload["UserPoolClient"];
            let expected = if requested.is_empty() {
                Value::Null
            } else {
                json!(requested)
            };
            assert_eq!(
                created
                    .get("SupportedIdentityProviders")
                    .cloned()
                    .unwrap_or(Value::Null),
                expected,
                "case {case:?}: the created client carries the providers it was given, got \
                 {created}"
            );
        }
    }

    // The standing client is exactly as its create left it.
    let described = ok(
        &router,
        "DescribeUserPoolClient",
        &json!({ "UserPoolId": &user_pool_id, "ClientId": &standing_id }),
    )
    .await;
    assert_eq!(
        described["UserPoolClient"]["SupportedIdentityProviders"],
        json!(["COGNITO"]),
        "case {:?}: no refused update may touch the stored client, got {described}",
        "the standing client after every refused update"
    );
}

/// A `ClientSecretType`-shaped secret (pattern `^[\w+]+$`, length 24..64) the
/// machine-to-machine app client below is created with, so the grant can present
/// the right one.
const CLIENT_SECRET: &str = "m2msecret00000000000000001";

/// The sentence a grant naming a scope the pool defines nowhere is refused with:
/// entirely fixed text, naming neither the scope nor the app client.
const INVALID_SCOPES_REQUESTED: &str = "Invalid scopes requested";

#[tokio::test]
async fn a_client_token_authorizes_only_scopes_the_pool_still_defines() {
    let router = router();
    let user_pool_id = pool(&router, "live-scope-pool").await;

    // Two resource servers, so a row can ask for the scopes of the one that
    // survives a delete.
    let servers: [(&str, &str); 2] = [
        ("https://api.example.test", "read"),
        ("https://other.example.test", "write"),
    ];
    for (identifier, scope_name) in servers {
        ok(
            &router,
            "CreateResourceServer",
            &json!({
                "UserPoolId": &user_pool_id,
                "Identifier": identifier,
                "Name": format!("server for {scope_name}"),
                "Scopes": [{ "ScopeName": scope_name, "ScopeDescription": "a scope" }],
            }),
        )
        .await;
    }
    let scopes: Vec<String> = servers
        .iter()
        .map(|(identifier, scope_name)| format!("{identifier}/{scope_name}"))
        .collect();

    let created = ok(
        &router,
        "CreateUserPoolClient",
        &json!({
            "UserPoolId": &user_pool_id,
            "ClientName": "m2m",
            "ClientSecret": CLIENT_SECRET,
            "ExplicitAuthFlows": ["ALLOW_CLIENT_TOKEN_AUTH"],
            "AllowedOAuthFlows": ["client_credentials"],
            "AllowedOAuthFlowsUserPoolClient": true,
            "AllowedOAuthScopes": &scopes,
        }),
    )
    .await;
    let client_id = created["UserPoolClient"]["ClientId"]
        .as_str()
        .unwrap_or_else(|| panic!("a minted client id: {created}"))
        .to_string();

    /// One grant: what the request names in `Scopes`, and `None` for a request
    /// that names the member not at all.
    fn grant(client_id: &str, requested: Option<&[String]>) -> Value {
        let mut body = Map::new();
        body.insert("ClientId".to_string(), json!(client_id));
        body.insert("Secret".to_string(), json!(CLIENT_SECRET));
        if let Some(requested) = requested {
            body.insert("Scopes".to_string(), json!(requested));
        }
        Value::Object(body)
    }

    // While both resource servers stand, both ways of settling the scopes are
    // served: the request's own list and the fallback to the client's grant.
    for (case, requested) in [
        ("no Scopes member, which falls back to the client's grant", None),
        ("every scope named outright", Some(&scopes[..])),
        ("one scope named outright", Some(&scopes[..1])),
    ] {
        let (status, payload) = call(&router, "GetClientToken", &grant(&client_id, requested)).await;
        assert_eq!(
            status, 200,
            "case {case:?}: every scope is one the pool defines, got {status} with {payload}"
        );
        assert!(
            payload["ClientAuthenticationResult"]["AccessToken"]
                .as_str()
                .is_some_and(|token| !token.is_empty()),
            "case {case:?}: a served grant carries an access token, got {payload}"
        );
    }

    // The resource server that declared the FIRST scope is deleted, so that
    // scope is one the pool defines nowhere any more.
    ok(
        &router,
        "DeleteResourceServer",
        &json!({ "UserPoolId": &user_pool_id, "Identifier": servers[0].0 }),
    )
    .await;

    // The rows differ along HOW the request settles its scopes (named outright,
    // left to the app client's stored grant) and along whether the scopes it
    // settles on include the one whose resource server is gone.
    let rows: Vec<(&str, Option<&[String]>, bool)> = vec![
        (
            "no Scopes member, so the client's stored grant still names the deleted server's \
             scope",
            None,
            false,
        ),
        (
            "the deleted server's scope named outright",
            Some(&scopes[..1]),
            false,
        ),
        (
            "the deleted server's scope beside one the pool still defines",
            Some(&scopes[..]),
            false,
        ),
        (
            "the surviving server's scope alone",
            Some(&scopes[1..]),
            true,
        ),
    ];

    for (case, requested, served) in rows {
        let (status, payload) = call(&router, "GetClientToken", &grant(&client_id, requested)).await;
        if served {
            assert_eq!(
                status, 200,
                "case {case:?}: the pool still defines every scope asked for, got {status} with \
                 {payload}"
            );
        } else {
            assert_eq!(
                (status, error_code(&payload), error_message(&payload)),
                (REFUSED, "NotAuthorizedException", INVALID_SCOPES_REQUESTED),
                "case {case:?}: expected the grant to be refused, got {status} with {payload}"
            );
        }
    }
}

/// The `MFAOptions` an administrative read reports for `username`.
async fn reported_options(
    router: &MultiServiceRouter,
    user_pool_id: &str,
    username: &str,
) -> Vec<Value> {
    ok(
        router,
        "AdminGetUser",
        &json!({ "UserPoolId": user_pool_id, "Username": username }),
    )
    .await["MFAOptions"]
        .as_array()
        .cloned()
        .unwrap_or_default()
}

/// The sentence a per-user MFA setting earns on a pool whose MFA is off:
/// entirely fixed text, naming neither the pool nor the user.
const MFA_OFF_MESSAGE: &str = "Cannot change the MFA setting when the user pool MFA is off.";

/// The Amazon SNS caller a pool delivers its SMS messages through
/// (`SmsConfigurationType.SnsCallerArn`).
const SNS_CALLER_ARN: &str = "arn:aws:iam::000000000000:role/sms-caller";

#[tokio::test]
async fn an_mfa_setting_needs_a_pool_that_asks_for_a_second_factor() {
    let router = router();
    let user_pool_id = pool(&router, "mfa-setting-pool").await;
    let username = "ada";
    ok(
        &router,
        "AdminCreateUser",
        &json!({
            "UserPoolId": &user_pool_id,
            "Username": username,
            "UserAttributes": [{ "Name": "phone_number", "Value": "+15550100001" }],
        }),
    )
    .await;

    // The rows differ along the COUNT of options submitted — none, one, the same
    // one twice — which the rule does not read: the pool's mode decides every
    // row. The one option an `MFAOptionType` may carry is SMS delivery of
    // `phone_number`
    // (`smithy_query(query="doc",shape="MFAOptionType",member="DeliveryMedium")`).
    let option = json!({ "DeliveryMedium": "SMS", "AttributeName": "phone_number" });
    let rows: Vec<(&str, Value)> = vec![
        ("an empty list, which takes the factor away", json!([])),
        ("one SMS option", json!([option])),
        ("the same option twice", json!([option, option])),
    ];

    // While the pool's MFA is off it has no MFA setting for a user of it to
    // change, whatever the submitted list carries.
    for (case, options) in &rows {
        let (status, payload) = call(
            &router,
            "AdminSetUserSettings",
            &json!({
                "UserPoolId": &user_pool_id,
                "Username": username,
                "MFAOptions": options,
            }),
        )
        .await;
        assert_eq!(
            (status, error_code(&payload), error_message(&payload)),
            (REFUSED, INVALID_PARAMETER, MFA_OFF_MESSAGE),
            "case {case:?}: expected the refusal for a pool whose MFA is off, got {status} with \
             {payload}"
        );
        let reported = reported_options(&router, &user_pool_id, username).await;
        assert!(
            reported.is_empty(),
            "case {case:?}: a refused request writes nothing, got {reported:?}"
        );
    }

    // The pool now asks for a second factor, so the same calls are served.
    ok(
        &router,
        "SetUserPoolMfaConfig",
        &json!({
            "UserPoolId": &user_pool_id,
            "MfaConfiguration": "OPTIONAL",
            "SmsMfaConfiguration": { "SmsConfiguration": { "SnsCallerArn": SNS_CALLER_ARN } },
        }),
    )
    .await;
    for (case, options) in &rows {
        let (status, payload) = call(
            &router,
            "AdminSetUserSettings",
            &json!({
                "UserPoolId": &user_pool_id,
                "Username": username,
                "MFAOptions": options,
            }),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: a pool that asks for a second factor holds the setting, got {status} \
             with {payload}"
        );
        let reported = reported_options(&router, &user_pool_id, username).await;
        let expected = options.as_array().map(Vec::len).unwrap_or_default().min(1);
        assert_eq!(
            reported.len(),
            expected,
            "case {case:?}: expected {expected} stored option(s), got {reported:?}"
        );
    }
}
