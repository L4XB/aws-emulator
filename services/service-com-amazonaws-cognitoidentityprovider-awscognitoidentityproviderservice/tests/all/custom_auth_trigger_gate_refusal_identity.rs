// SPDX-License-Identifier: CC0-1.0

//! WHICH refusal a `CUSTOM_AUTH` sign-in earns on a pool whose Lambda configuration
//! cannot serve the custom authentication sequence, and WHICH answer an in-range
//! provisioned-limit write earns — both over the wire (`POST /` with
//! `X-Amz-Target: AWSCognitoIdentityProviderService.<Op>`), which is where a client
//! reads an error class from.
//!
//! The rules under test:
//!
//! 1. A sign-in asking for the flow whose challenges a pool's own functions decide
//!    ("`CUSTOM_AUTH` — Custom authentication with Lambda triggers",
//!    `InitiateAuth.AuthFlow` and `AdminInitiateAuth.AuthFlow` in this service's model)
//!    against a pool that configures no function for the stage the flow reaches is a
//!    refusal of the `AuthFlow` PARAMETER the request carried: HTTP 400 naming
//!    `InvalidParameterException` — one of the two 400 classes both operations model
//!    (`smithy_query(query="operation",operation="InitiateAuth,AdminInitiateAuth")`) — in
//!    the body's `__type` AND in the `x-amzn-errortype` header an AWS SDK resolves the
//!    concrete exception type from, carrying ONE fixed sentence that names neither the
//!    pool, nor the app client, nor the trigger that is missing. Both sign-in entry
//!    points answer it the same way, so a client that catches the type AWS raises here
//!    takes its fallback path on either surface instead of seeing an unhandled
//!    exception.
//! 2. A `RequestedLimitValue` inside the account's range for the limit a definition
//!    identifies that MOVES that limit is ACCEPTED and committed: HTTP 200, no error
//!    type at all, and a
//!    complete `LimitType` — `LimitDefinition`, `ProvisionedLimitValue` and
//!    `FreeLimitValue` are all `@required`
//!    (`smithy_query(query="operation",operation="UpdateProvisionedLimit")`) — whose
//!    provisioned value is the rate the request asked for and which an independent
//!    `GetProvisionedLimit` then publishes.
//!
//! The rows span what rule 1 generalises over, so no row is the rule: the ENTRY POINT
//! (the public `InitiateAuth`, which names an app client and no pool, and the
//! IAM-authorized `AdminInitiateAuth`), the pool's LAMBDA CONFIGURATION that leaves the
//! sequence unserviceable (no `LambdaConfig` at all, one that configures the other two
//! challenge functions but not the one that decides, and one that configures unrelated
//! triggers only), and the app client's `ExplicitAuthFlows` form that ENABLES the flow
//! (the current value, the legacy value documented beside it, and an app client that
//! sets none, which supports `ALLOW_CUSTOM_AUTH` by default). Rule 2's rows are every
//! API category this account holds, whose included rates differ, each written with a
//! rate derived from its own read rather than from any literal.
//!
//! The controls, which is what makes each answer computed from state rather than
//! answered to every call: on the SAME trigger-less pool the flows that need no Lambda
//! function at all are served and name no error type; and a pool misconfiguration AWS
//! does report as one — a device call on a pool that stores no `DeviceConfiguration` —
//! still answers `InvalidUserPoolConfigurationException`, so rule 1 moves one gate
//! rather than retiring a class. That the sequence is really DRIVEN where the functions
//! are configured is `custom_auth_challenge_chain.rs`, which serves it on both surfaces;
//! the bounds of the range rule 2 accepts within are
//! `provisioned_limit_accept_refuse_gate.rs`.
//!
//! Every assertion names its case and reports the value it saw.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_cognitoidentityprovider_awscognitoidentityproviderservice as cognito_idp;

use super::error_wire::{call, error_code, ok, router, Answered, ERRORTYPE, REFUSED};

/// The error class AWS raises for a `CUSTOM_AUTH` sign-in a pool's Lambda configuration
/// cannot serve, which is what a client branches on.
const INVALID_PARAMETER: &str = "InvalidParameterException";

/// The class reserved for a pool whose CONFIGURATION is not valid, which the control
/// below asserts is still raised where AWS raises it.
const INVALID_POOL_CONFIGURATION: &str = "InvalidUserPoolConfigurationException";

/// The one sentence that refusal carries. Entirely fixed text: it names no pool, no app
/// client, no trigger and no value, so it is the same sentence for every row below.
const NOT_CONFIGURED: &str = "Custom auth lambda trigger is not configured for the user pool.";

/// What a device call on a pool that stores no `DeviceConfiguration` reports.
const DEVICE_TRACKING_OFF: &str = "Device tracking not currently enabled for this pool.";

/// The flow every row below asks for.
const CUSTOM_AUTH: &str = "CUSTOM_AUTH";

/// The user every sign-in below is for, and a password satisfying a default pool's policy
/// so that user is `CONFIRMED` and could sign in by the password flows too.
const USERNAME: &str = "ada";
const GOOD_PASSWORD: &str = "Passw0rd!2024";

/// A Lambda function ARN in the Region this suite's requests are scoped to, inside
/// `ArnType`'s pattern and length.
fn function_arn(trigger: &str) -> String {
    format!("arn:aws:lambda:us-east-1:000000000000:function:{trigger}")
}

/// A `LambdaConfig` configuring exactly `triggers`.
fn lambda_config(triggers: &[&str]) -> Value {
    let mut config = serde_json::Map::new();
    for trigger in triggers {
        config.insert((*trigger).to_string(), json!(function_arn(trigger)));
    }
    Value::Object(config)
}

/// The `message` member of a response body.
fn message(payload: &Value) -> &str {
    payload
        .get("message")
        .and_then(Value::as_str)
        .unwrap_or("<no message>")
}

/// The error type the `x-amzn-errortype` header NAMES, which is what an AWS SDK resolves
/// the concrete exception type from: the header's value up to the separator this endpoint
/// writes after the shape's simple name.
fn errortype_name(answered: &Answered) -> String {
    answered
        .errortype
        .as_deref()
        .unwrap_or("<no header>")
        .split(':')
        .next()
        .unwrap_or_default()
        .to_string()
}

/// A pool whose `LambdaConfig` configures exactly `triggers`, an app client of it whose
/// `ExplicitAuthFlows` are `flows` (none assigned when `flows` is `None`), and the
/// confirmed user every sign-in below names.
async fn given_pool(
    router: &MultiServiceRouter,
    name: &str,
    triggers: &[&str],
    flows: Option<&[&str]>,
) -> (String, String) {
    let mut request = json!({ "PoolName": name });
    if !triggers.is_empty() {
        request["LambdaConfig"] = lambda_config(triggers);
    }
    let created = ok(router, "CreateUserPool", &request).await;
    let user_pool_id = created["UserPool"]["Id"]
        .as_str()
        .unwrap_or_else(|| panic!("CreateUserPool must mint a pool id, got {created}"))
        .to_string();

    let mut client_request = json!({ "UserPoolId": &user_pool_id, "ClientName": "app" });
    if let Some(flows) = flows {
        client_request["ExplicitAuthFlows"] = json!(flows);
    }
    let client = ok(router, "CreateUserPoolClient", &client_request).await;
    let client_id = client["UserPoolClient"]["ClientId"]
        .as_str()
        .unwrap_or_else(|| panic!("CreateUserPoolClient must mint a client id, got {client}"))
        .to_string();

    ok(
        router,
        "AdminCreateUser",
        &json!({
            "UserPoolId": &user_pool_id,
            "Username": USERNAME,
            "UserAttributes": [{ "Name": "email", "Value": "ada@example.test" }],
        }),
    )
    .await;
    ok(
        router,
        "AdminSetUserPassword",
        &json!({
            "UserPoolId": &user_pool_id,
            "Username": USERNAME,
            "Password": GOOD_PASSWORD,
            "Permanent": true,
        }),
    )
    .await;
    (user_pool_id, client_id)
}

/// The sign-in body each entry point starts the custom flow with: the administrative one
/// names its own `UserPoolId`, the public one names the app client alone.
fn sign_in_body(operation: &str, user_pool_id: &str, client_id: &str) -> Value {
    let mut body = json!({
        "ClientId": client_id,
        "AuthFlow": CUSTOM_AUTH,
        "AuthParameters": { "USERNAME": USERNAME },
    });
    if operation == "AdminInitiateAuth" {
        body["UserPoolId"] = json!(user_pool_id);
    }
    body
}

/// Assert that `operation` with `body` is refused HTTP 400 naming `class` in the body's
/// `__type` and in the error-type header, carrying exactly `expected`, and answer what it
/// answered.
async fn assert_refused(
    router: &MultiServiceRouter,
    case: &str,
    operation: &str,
    body: &Value,
    class: &str,
    expected: &str,
) -> Answered {
    let answered = call(router, operation, body).await;
    assert_eq!(
        (
            answered.status,
            error_code(&answered.payload),
            message(&answered.payload)
        ),
        (REFUSED, class, expected),
        "case {case:?}: expected HTTP {REFUSED} {class} {expected:?}, got {} with {}",
        answered.status,
        answered.payload
    );
    assert_eq!(
        errortype_name(&answered),
        class,
        "case {case:?}: expected {ERRORTYPE} to name {class}, got {:?}",
        answered.errortype
    );
    answered
}

#[tokio::test]
async fn both_sign_in_entry_points_refuse_custom_auth_as_a_bad_parameter_when_the_pool_configures_no_challenge_function()
{
    let router = router();

    // (case, the triggers the pool configures) — every pool here leaves the function that
    // DECIDES the sequence unconfigured, and none of the triggers it does configure is
    // invoked by a sign-in, so what the rows differ along is the configuration the gate
    // reads and not what any function answered.
    let configurations: [(&str, &[&str]); 3] = [
        ("a pool with no LambdaConfig at all", &[]),
        (
            "a pool configuring the other two challenge functions",
            &["CreateAuthChallenge", "VerifyAuthChallengeResponse"],
        ),
        (
            "a pool configuring unrelated triggers only",
            &["UserMigration", "PostAuthentication"],
        ),
    ];

    // (case, the app client's `ExplicitAuthFlows`) — three forms that all ENABLE the flow,
    // so no row is refused for the app client: the current value beside the administrative
    // password flow the recorded client also held, the legacy value documented beside it,
    // and an app client that assigns none, which supports `ALLOW_CUSTOM_AUTH` by default.
    let flow_forms: [(&str, Option<&[&str]>); 3] = [
        (
            "the current value",
            Some(&[
                "ALLOW_CUSTOM_AUTH",
                "ALLOW_ADMIN_USER_PASSWORD_AUTH",
                "ALLOW_REFRESH_TOKEN_AUTH",
            ]),
        ),
        ("the legacy value", Some(&["CUSTOM_AUTH_FLOW_ONLY"])),
        ("an app client that assigns none", None),
    ];

    for (pool_index, (configuration, triggers)) in configurations.iter().enumerate() {
        for (flow_index, (flow_form, flows)) in flow_forms.iter().enumerate() {
            let (user_pool_id, client_id) = given_pool(
                &router,
                &format!("custom-auth-gate-{pool_index}-{flow_index}"),
                triggers,
                *flows,
            )
            .await;

            // The app client really does permit the flow, which is what makes the refusal
            // below the POOL's configuration rather than the client's.
            let described = ok(
                &router,
                "DescribeUserPoolClient",
                &json!({ "UserPoolId": &user_pool_id, "ClientId": &client_id }),
            )
            .await;
            let permitted = described["UserPoolClient"]["ExplicitAuthFlows"]
                .as_array()
                .cloned()
                .unwrap_or_default();
            assert!(
                permitted.iter().any(|flow| matches!(
                    flow.as_str(),
                    Some("ALLOW_CUSTOM_AUTH" | "CUSTOM_AUTH_FLOW_ONLY")
                )),
                "case {configuration:?} with {flow_form:?}: the app client must permit the \
                 flow, got {described}"
            );

            for operation in ["InitiateAuth", "AdminInitiateAuth"] {
                let case = format!("{operation} against {configuration} with {flow_form}");
                let body = sign_in_body(operation, &user_pool_id, &client_id);
                let answered = assert_refused(
                    &router,
                    &case,
                    operation,
                    &body,
                    INVALID_PARAMETER,
                    NOT_CONFIGURED,
                )
                .await;

                // The sentence is FIXED text: nothing of the request or of the pool is
                // interpolated into it, so it cannot name the trigger, the pool or the app
                // client.
                let reported = message(&answered.payload).to_string();
                for named in [
                    user_pool_id.as_str(),
                    client_id.as_str(),
                    "DefineAuthChallenge",
                ] {
                    assert!(
                        !reported.contains(named),
                        "case {case:?}: the sentence names no {named:?}, got {reported:?}"
                    );
                }
            }
        }
    }
}

#[tokio::test]
async fn the_same_trigger_less_pool_serves_the_flows_that_need_no_lambda_function() {
    // The control for the table above: one pool with no `LambdaConfig` and one app client
    // enabling the custom flow AND both password flows. The custom flow is refused on both
    // entry points, and the password flow of each entry point is served over the same pool,
    // app client and user — so the 400 is decided by the flow the request asked for against
    // the pool's configuration, and not answered to every sign-in.
    let router = router();
    let (user_pool_id, client_id) = given_pool(
        &router,
        "custom-auth-gate-control",
        &[],
        Some(&[
            "ALLOW_CUSTOM_AUTH",
            "ALLOW_USER_PASSWORD_AUTH",
            "ALLOW_ADMIN_USER_PASSWORD_AUTH",
            "ALLOW_REFRESH_TOKEN_AUTH",
        ]),
    )
    .await;

    // (case, operation, the flow that needs no function of the pool)
    let rows = [
        (
            "the public entry point",
            "InitiateAuth",
            "USER_PASSWORD_AUTH",
        ),
        (
            "the administrative entry point",
            "AdminInitiateAuth",
            "ADMIN_USER_PASSWORD_AUTH",
        ),
    ];

    for (case, operation, served_flow) in rows {
        assert_refused(
            &router,
            &format!("{case} asking for {CUSTOM_AUTH}"),
            operation,
            &sign_in_body(operation, &user_pool_id, &client_id),
            INVALID_PARAMETER,
            NOT_CONFIGURED,
        )
        .await;

        let mut body = json!({
            "ClientId": &client_id,
            "AuthFlow": served_flow,
            "AuthParameters": { "USERNAME": USERNAME, "PASSWORD": GOOD_PASSWORD },
        });
        if operation == "AdminInitiateAuth" {
            body["UserPoolId"] = json!(&user_pool_id);
        }
        let answered = call(&router, operation, &body).await;
        assert_eq!(
            answered.status, 200,
            "case {case:?}: {served_flow} needs no function of the pool and is served, got {} \
             with {}",
            answered.status, answered.payload
        );
        assert_eq!(
            answered.errortype, None,
            "case {case:?}: a served sign-in names no error type, got {:?}",
            answered.errortype
        );
        assert!(
            answered.payload["AuthenticationResult"]["AccessToken"]
                .as_str()
                .is_some_and(|token| !token.is_empty()),
            "case {case:?}: a served sign-in issues an access token, got {}",
            answered.payload
        );
    }
}

#[tokio::test]
async fn a_pool_misconfiguration_is_still_reported_as_an_invalid_pool_configuration() {
    // The second control: moving the custom-auth gate onto the parameter class does not
    // retire the class AWS keeps for a pool whose configuration is not valid. A device call
    // on a pool that stores no `DeviceConfiguration` is such a pool — "when you provide a
    // value for any property of `DeviceConfiguration`, you activate the device remembering
    // for the user pool" (this service's model) — and still answers that class, in the body
    // and in the header.
    let router = router();
    let (user_pool_id, _client_id) =
        given_pool(&router, "custom-auth-gate-pool-configuration", &[], None).await;

    assert_refused(
        &router,
        "AdminListDevices on a pool that remembers no device",
        "AdminListDevices",
        &json!({ "UserPoolId": &user_pool_id, "Username": USERNAME }),
        INVALID_POOL_CONFIGURATION,
        DEVICE_TRACKING_OFF,
    )
    .await;
}

#[tokio::test]
async fn an_in_range_provisioned_limit_write_is_accepted_and_answers_a_complete_limit() {
    // One row per API category this account holds, whose included rates differ, each
    // written with a rate taken from ITS OWN read rather than from any literal: the
    // step above the rate the read reported, which a granted Service Quotas increase
    // has left inside the account's range whatever the category's rate is, and which
    // MOVES the limit — the rate the read reported is the one already in force, and
    // asking for that adjusts nothing.
    let (router, engine) = super::provisioned_limit_reapply::router_and_engine();

    for category in cognito_idp::state::API_CATEGORIES {
        let case = format!("the {} limit", category.name);
        let definition = json!({
            "LimitClass": "API_CATEGORY",
            "Attributes": { "Category": category.name },
        });
        // The account's ceiling is the only bound this API does not move, so the room
        // the write needs is a granted increase on the account's own quota state.
        super::provisioned_limit_reapply::granted_increase(
            &engine,
            category,
            category.free_rate + 1,
        );

        let read = ok(
            &router,
            "GetProvisionedLimit",
            &json!({ "LimitDefinition": &definition }),
        )
        .await;
        let in_force = read["Limit"]["ProvisionedLimitValue"]
            .as_i64()
            .unwrap_or_else(|| panic!("case {case:?}: a read must report a rate, got {read}"));
        let requested = in_force + 1;

        let answered = call(
            &router,
            "UpdateProvisionedLimit",
            &json!({
                "LimitDefinition": &definition,
                "RequestedLimitValue": requested,
            }),
        )
        .await;
        assert_eq!(
            answered.status, 200,
            "case {case:?}: a rate inside the account's range is accepted, got {} with {}",
            answered.status, answered.payload
        );
        assert_eq!(
            answered.errortype, None,
            "case {case:?}: an accepted write names no error type, got {:?}",
            answered.errortype
        );

        // Every member of a limit is one every limit carries, so the answer is the whole
        // limit: the definition as it was sent, the rate the request asked for, and the
        // rate the category includes at no additional cost.
        let expected = json!({
            "LimitDefinition": &definition,
            "ProvisionedLimitValue": requested,
            "FreeLimitValue": category.free_rate,
        });
        assert_eq!(
            answered.payload.get("Limit"),
            Some(&expected),
            "case {case:?}: expected the complete limit {expected}, got {}",
            answered.payload
        );

        // And the write took effect: an independent read publishes what it committed.
        let published = ok(
            &router,
            "GetProvisionedLimit",
            &json!({ "LimitDefinition": &definition }),
        )
        .await;
        assert_eq!(
            published.get("Limit"),
            Some(&expected),
            "case {case:?}: the read must publish the committed limit, got {published}"
        );
    }
}
