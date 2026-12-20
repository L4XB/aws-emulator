// SPDX-License-Identifier: CC0-1.0

//! The six Amazon Cognito user-pool records a CloudFormation stack declares ON a pool rather
//! than as a pool of its own: the pool's log delivery configuration, the threat-protection and
//! classic hosted-UI configurations of one of its app clients, the membership of one of its
//! users in one of its groups, and the managed-login branding style and terms documents of an
//! app client.
//!
//! The rules under test:
//!
//! * **a resource of a type this emulator provisions is created in the service that OWNS it,
//!   through that service's own public API** — each of these six through the one cognito-idp
//!   call that writes it — so a stack that reports `CREATE_COMPLETE` leaves that service's own
//!   read of the record resolving what the template declared, and the stack's own deletion puts
//!   the level back where a pool no stack ever configured stands;
//! * **the identifier such a stack publishes for one is the type's PRIMARY IDENTIFIER** — the
//!   declared values that name the record in the owning service, joined with `|`, and for the
//!   two managed-login types the pool beside the id that service MINTED — so a client can split
//!   a `Ref` back into the arguments the owning service's own read takes;
//! * **a resource whose own create the owning service refuses is the resource that FAILS** —
//!   a membership naming a user the pool does not hold rolls the stack back with one
//!   `CREATE_FAILED` event for that resource, whose reason quotes Amazon Cognito's own refusal
//!   inside CloudFormation's `Resource handler returned message: "…" (RequestToken: …,
//!   HandlerErrorCode: …)` wrapper.
//!
//! Two crates have to agree for any of that to hold (CloudFormation makes the calls, Amazon
//! Cognito user pools serves them), so the suite lives here rather than in either crate.
//!
//! The rows differ along what the first two rules generalise over: how many parts the type's
//! identity has (one, two, three), whether its last part is a declared value or one the owning
//! service minted, and which call of that service holds the record.

use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::Duration;

use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;
use tokio::time::Instant;

// The awsQuery form encoder and the XML readers this crate writes ONCE
// (`tests/all/query_wire.rs`): "Nothing new should write another one — call this module."
use super::query_wire::{elements, form_encode, is_minted_uuid, members_of, opt_element, outputs_of};

/// How long a stack operation is given to leave `*_IN_PROGRESS`, and how long between two
/// looks at one that has not settled yet.
///
/// The wait is on the CONDITION — it looks again until the stack has settled — so the deadline
/// is only the point at which nothing settled it at all. Generous, so a loaded host cannot
/// decide the outcome; nothing here is asserted about elapsed time.
const SETTLE_DEADLINE: Duration = Duration::from_secs(60);
/// See [`SETTLE_DEADLINE`].
const SETTLE_INTERVAL: Duration = Duration::from_millis(50);

/// The Region every call of this suite is signed for.
const REGION: &str = "us-west-2";

/// The group the stack declares and the user it seeds the pool with, which are the two declared
/// halves of the membership's identity.
const GROUP_NAME: &str = "binding-group";
const USERNAME: &str = "binding-user";

/// A `Username` no pool of this suite holds, which is what the negative case declares: the
/// membership is the resource Amazon Cognito refuses, so it is the resource that fails.
const ABSENT_USERNAME: &str = "nobody-here";

/// The stylesheet the hosted-UI customization declares, and the CIDR range the
/// threat-protection configuration always blocks.
const DECLARED_CSS: &str = ".label-customizable { color: #1166ff; }";
const BLOCKED_RANGE: &str = "192.0.2.0/24";

/// The log group the pool's user-notification logs are delivered to, in the form
/// `CloudWatchLogsConfigurationType.LogGroupArn` admits.
const LOG_GROUP_ARN: &str = "arn:aws:logs:us-west-2:000000000000:log-group:/aws/cognito/bindings";

/// The terms documents the stack declares: one of the two names
/// `CreateTerms.TermsName` admits (`^(terms-of-use|privacy-policy)$`), with the one language
/// every unlisted language falls back to.
const TERMS_NAME: &str = "terms-of-use";
const TERMS_DEFAULT_LINK: &str = "https://terms.example.com";

/// The `ClientId` that names a pool's POOL-LEVEL threat-protection configuration, which a
/// declaration of that attachment type states because the type requires the property.
const ALL_CLIENTS: &str = "ALL";

/// The emulator with the two services this suite exercises, mounted on ONE engine exactly as
/// `core/router/src/lib.rs` mounts them. Request authentication is off, as in every other suite
/// here; the in-process callback CloudFormation makes signs its request either way.
fn build_router() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(
        service_com_amazonaws_cloudformation_cloudformation::EmulatedService::new(Arc::clone(
            &engine,
        )),
    );
    router.register_service(
        service_com_amazonaws_cognitoidentityprovider_awscognitoidentityproviderservice::
            EmulatedService::new(engine),
    );
    router
}

/// A SigV4 `Authorization` header whose credential scope names `service`, which is what routes
/// the request and what each handler reads its Region from.
fn authorization(service: &str) -> String {
    format!(
        "AWS4-HMAC-SHA256 Credential=AKIAIOSFODNN7EXAMPLE/20260101/{REGION}/{service}/aws4_request, \
         SignedHeaders=host, Signature=0000000000000000000000000000000000000000000000000000000000000000"
    )
}

/// Call one CloudFormation operation over its awsQuery wire.
async fn cloudformation(
    router: &MultiServiceRouter,
    action: &str,
    members: &[(&str, &str)],
) -> (u16, String) {
    let mut body = format!("Action={action}&Version=2010-05-15");
    for (key, value) in members {
        body.push('&');
        body.push_str(&form_encode(key));
        body.push('=');
        body.push_str(&form_encode(value));
    }
    let request = http::Request::builder()
        .method("POST")
        .uri("/")
        .header("host", format!("cloudformation.{REGION}.amazonaws.com"))
        .header("content-type", "application/x-www-form-urlencoded")
        .header("authorization", authorization("cloudformation"))
        .body(Bytes::from(body))
        .expect("a well-formed request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    (status, String::from_utf8_lossy(response.body()).to_string())
}

/// Call one Amazon Cognito user-pools operation over its awsJson1_1 wire.
async fn cognito(router: &MultiServiceRouter, operation: &str, body: &Value) -> (u16, Value) {
    let request = http::Request::builder()
        .method("POST")
        .uri("/")
        .header("host", format!("cognito-idp.{REGION}.amazonaws.com"))
        .header("content-type", "application/x-amz-json-1.1")
        .header(
            "x-amz-target",
            format!("AWSCognitoIdentityProviderService.{operation}"),
        )
        .header("authorization", authorization("cognito-idp"))
        .body(Bytes::from(
            serde_json::to_vec(body).expect("the request body serializes"),
        ))
        .expect("a well-formed request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let payload: Value = serde_json::from_slice(response.body()).unwrap_or(Value::Null);
    (status, payload)
}

/// Call one cognito-idp operation, requiring success, and answer its body.
async fn cognito_ok(
    router: &MultiServiceRouter,
    case: &str,
    operation: &str,
    body: &Value,
) -> Value {
    let (status, payload) = cognito(router, operation, body).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from {operation}, got {status} with {payload}"
    );
    payload
}

/// Poll `DescribeStacks` the way a client's waiter does and answer the body that reported the
/// status the stack SETTLED on — the first status that is not an operation in flight.
async fn settled_stack(router: &MultiServiceRouter, case: &str, stack: &str) -> String {
    let deadline = Instant::now() + SETTLE_DEADLINE;
    loop {
        let (status, body) = cloudformation(router, "DescribeStacks", &[("StackName", stack)]).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected HTTP 200 from DescribeStacks, got {status} with {body}"
        );
        if !opt_element(&body, "StackStatus")
            .unwrap_or_default()
            .ends_with("_IN_PROGRESS")
        {
            return body;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: the stack's operation never settled: {body}"
        );
        tokio::time::sleep(SETTLE_INTERVAL).await;
    }
}

/// Poll `DescribeStacks` until the stack is GONE, which is how CloudFormation reports a deleted
/// stack asked for by name.
async fn stack_is_gone(router: &MultiServiceRouter, case: &str, stack: &str) {
    let deadline = Instant::now() + SETTLE_DEADLINE;
    loop {
        let (status, body) = cloudformation(router, "DescribeStacks", &[("StackName", stack)]).await;
        if status != 200 {
            return;
        }
        let reported = opt_element(&body, "StackStatus").unwrap_or_default();
        if reported == "DELETE_COMPLETE" {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: the stack's deletion never settled: {body}"
        );
        tokio::time::sleep(SETTLE_INTERVAL).await;
    }
}

/// Create the stack `stack` from `template` and answer `CreateStack`'s own answer.
async fn create_stack(
    router: &MultiServiceRouter,
    case: &str,
    stack: &str,
    template: &str,
) -> String {
    let (status, body) = cloudformation(
        router,
        "CreateStack",
        &[("StackName", stack), ("TemplateBody", template)],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from CreateStack, got {status} with body {body}"
    );
    body
}

/// The template this suite deploys: a pool, an app client, a domain and a user and group of the
/// pool, with each of the six records declared on them and every published identifier exported.
///
/// `username` is the user the membership names, which is the one thing the negative case varies.
fn template(username: &str) -> String {
    json!({
        "AWSTemplateFormatVersion": "2010-09-09",
        "Description": "the records a stack declares on an Amazon Cognito user pool",
        "Resources": {
            "Pool": {
                "Type": "AWS::Cognito::UserPool",
                "Properties": { "UserPoolName": "cfn-bindings-pool" }
            },
            "Client": {
                "Type": "AWS::Cognito::UserPoolClient",
                "Properties": {
                    "UserPoolId": { "Ref": "Pool" },
                    "ClientName": "cfn-bindings-client"
                }
            },
            "Domain": {
                "Type": "AWS::Cognito::UserPoolDomain",
                "Properties": {
                    "UserPoolId": { "Ref": "Pool" },
                    "Domain": "cfn-bindings-login"
                }
            },
            "Group": {
                "Type": "AWS::Cognito::UserPoolGroup",
                "Properties": {
                    "UserPoolId": { "Ref": "Pool" },
                    "GroupName": GROUP_NAME
                }
            },
            "User": {
                "Type": "AWS::Cognito::UserPoolUser",
                "Properties": {
                    "UserPoolId": { "Ref": "Pool" },
                    "Username": USERNAME
                }
            },
            "LogDelivery": {
                "Type": "AWS::Cognito::LogDeliveryConfiguration",
                "Properties": {
                    "UserPoolId": { "Ref": "Pool" },
                    "LogConfigurations": [{
                        "EventSource": "userNotification",
                        "LogLevel": "ERROR",
                        "CloudWatchLogsConfiguration": { "LogGroupArn": LOG_GROUP_ARN }
                    }]
                }
            },
            "Risk": {
                "Type": "AWS::Cognito::UserPoolRiskConfigurationAttachment",
                "Properties": {
                    "UserPoolId": { "Ref": "Pool" },
                    "ClientId": ALL_CLIENTS,
                    "RiskExceptionConfiguration": { "BlockedIPRangeList": [BLOCKED_RANGE] }
                }
            },
            "UIC": {
                "Type": "AWS::Cognito::UserPoolUICustomizationAttachment",
                "DependsOn": "Domain",
                "Properties": {
                    "UserPoolId": { "Ref": "Pool" },
                    "ClientId": { "Ref": "Client" },
                    "CSS": DECLARED_CSS
                }
            },
            "Attach": {
                "Type": "AWS::Cognito::UserPoolUserToGroupAttachment",
                "DependsOn": ["Group", "User"],
                "Properties": {
                    "UserPoolId": { "Ref": "Pool" },
                    "GroupName": GROUP_NAME,
                    "Username": username
                }
            },
            "Branding": {
                "Type": "AWS::Cognito::ManagedLoginBranding",
                "Properties": {
                    "UserPoolId": { "Ref": "Pool" },
                    "ClientId": { "Ref": "Client" },
                    "UseCognitoProvidedValues": true
                }
            },
            "Terms": {
                "Type": "AWS::Cognito::Terms",
                "Properties": {
                    "UserPoolId": { "Ref": "Pool" },
                    "ClientId": { "Ref": "Client" },
                    "TermsName": TERMS_NAME,
                    "TermsSource": "LINK",
                    "Enforcement": "NONE",
                    "Links": { "cognito:default": TERMS_DEFAULT_LINK }
                }
            }
        },
        "Outputs": {
            "PoolRef": { "Value": { "Ref": "Pool" } },
            "ClientRef": { "Value": { "Ref": "Client" } },
            "LogDeliveryRef": { "Value": { "Ref": "LogDelivery" } },
            "LogDeliveryId": { "Value": { "Fn::GetAtt": ["LogDelivery", "Id"] } },
            "RiskRef": { "Value": { "Ref": "Risk" } },
            "UICRef": { "Value": { "Ref": "UIC" } },
            "AttachRef": { "Value": { "Ref": "Attach" } },
            "BrandingRef": { "Value": { "Ref": "Branding" } },
            "BrandingId": {
                "Value": { "Fn::GetAtt": ["Branding", "ManagedLoginBrandingId"] }
            },
            "TermsRef": { "Value": { "Ref": "Terms" } },
            "TermsId": { "Value": { "Fn::GetAtt": ["Terms", "TermsId"] } }
        }
    })
    .to_string()
}

/// The text of one element of an answer.
fn text(xml: &str, tag: &str) -> String {
    elements(xml, tag).into_iter().next().unwrap_or_default()
}

#[tokio::test]
async fn a_stack_creates_every_record_it_declares_on_a_user_pool() {
    let case = "a pool, an app client and the six records a stack declares on them";
    let router = build_router();
    let stack = "cfn-cognito-bindings";

    create_stack(&router, case, stack, &template(USERNAME)).await;
    let settled = settled_stack(&router, case, stack).await;
    assert_eq!(
        text(&settled, "StackStatus"),
        "CREATE_COMPLETE",
        "case {case:?}: expected the stack to reach CREATE_COMPLETE, got {settled}"
    );
    let outputs: BTreeMap<String, String> = outputs_of(&settled);
    let pool_id = outputs
        .get("PoolRef")
        .unwrap_or_else(|| panic!("case {case:?}: the stack exports the pool it created: {settled}"))
        .clone();
    let client_id = outputs
        .get("ClientRef")
        .unwrap_or_else(|| panic!("case {case:?}: the stack exports its app client: {settled}"))
        .clone();
    let branding_id = outputs
        .get("BrandingId")
        .unwrap_or_else(|| panic!("case {case:?}: the stack exports the branding id: {settled}"))
        .clone();
    let terms_id = outputs
        .get("TermsId")
        .unwrap_or_else(|| panic!("case {case:?}: the stack exports the terms id: {settled}"))
        .clone();

    // RULE: the identifier the stack publishes is the type's primary identifier — the values
    // that name the record in the owning service, joined. The rows span how many parts that
    // identity has and whether its last part is declared or minted.
    let identities: &[(&str, &str, String)] = &[
        ("a log delivery configuration, the pool alone", "LogDeliveryRef", pool_id.clone()),
        ("its published Id, the same value", "LogDeliveryId", pool_id.clone()),
        (
            "a threat-protection configuration, the pool and the level",
            "RiskRef",
            format!("{pool_id}|{ALL_CLIENTS}"),
        ),
        (
            "a hosted-UI customization, the pool and its app client",
            "UICRef",
            format!("{pool_id}|{client_id}"),
        ),
        (
            "a membership, the pool, the group and the user",
            "AttachRef",
            format!("{pool_id}|{GROUP_NAME}|{USERNAME}"),
        ),
        (
            "a branding style, the pool and the id Amazon Cognito minted",
            "BrandingRef",
            format!("{pool_id}|{branding_id}"),
        ),
        (
            "terms documents, the pool and the id Amazon Cognito minted",
            "TermsRef",
            format!("{pool_id}|{terms_id}"),
        ),
    ];
    for (row, key, expected) in identities {
        assert_eq!(
            outputs.get(*key).map(String::as_str),
            Some(expected.as_str()),
            "case {row:?}: expected {key} to be {expected:?}, got {:?}",
            outputs.get(*key)
        );
    }
    for (row, minted) in [("the branding style", &branding_id), ("the terms", &terms_id)] {
        assert!(
            is_minted_uuid(minted),
            "case {row:?}: expected the owning service's own uuid, got {minted:?}"
        );
    }

    // RULE: each record really exists in Amazon Cognito, read back through that service's own
    // read of it.
    let logging = cognito_ok(
        &router,
        case,
        "GetLogDeliveryConfiguration",
        &json!({ "UserPoolId": pool_id }),
    )
    .await;
    assert_eq!(
        logging["LogDeliveryConfiguration"]["LogConfigurations"][0]["CloudWatchLogsConfiguration"]
            ["LogGroupArn"],
        json!(LOG_GROUP_ARN),
        "case {case:?}: expected the declared destination, got {logging}"
    );

    let risk = cognito_ok(
        &router,
        case,
        "DescribeRiskConfiguration",
        &json!({ "UserPoolId": pool_id, "ClientId": ALL_CLIENTS }),
    )
    .await;
    assert_eq!(
        risk["RiskConfiguration"]["RiskExceptionConfiguration"]["BlockedIPRangeList"],
        json!([BLOCKED_RANGE]),
        "case {case:?}: expected the declared always-block list, got {risk}"
    );

    let branding = cognito_ok(
        &router,
        case,
        "GetUICustomization",
        &json!({ "UserPoolId": pool_id, "ClientId": client_id }),
    )
    .await;
    assert_eq!(
        branding["UICustomization"]["CSS"],
        json!(DECLARED_CSS),
        "case {case:?}: expected the declared stylesheet, got {branding}"
    );

    let groups = cognito_ok(
        &router,
        case,
        "AdminListGroupsForUser",
        &json!({ "UserPoolId": pool_id, "Username": USERNAME }),
    )
    .await;
    assert!(
        joined(&groups, GROUP_NAME),
        "case {case:?}: expected the user to be in {GROUP_NAME:?}, got {groups}"
    );

    let style = cognito_ok(
        &router,
        case,
        "DescribeManagedLoginBranding",
        &json!({ "UserPoolId": pool_id, "ManagedLoginBrandingId": branding_id }),
    )
    .await;
    assert_eq!(
        style["ManagedLoginBranding"]["ManagedLoginBrandingId"],
        json!(branding_id),
        "case {case:?}: expected the style the stack created, got {style}"
    );

    let terms = cognito_ok(
        &router,
        case,
        "DescribeTerms",
        &json!({ "UserPoolId": pool_id, "TermsId": terms_id }),
    )
    .await;
    assert_eq!(
        terms["Terms"]["Links"]["cognito:default"],
        json!(TERMS_DEFAULT_LINK),
        "case {case:?}: expected the declared link, got {terms}"
    );

    // RULE: the stack's own deletion takes every record it created away — the pool it created
    // with them, so a read addressed at any of them no longer resolves.
    let (status, body) = cloudformation(&router, "DeleteStack", &[("StackName", stack)]).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from DeleteStack, got {status} with {body}"
    );
    stack_is_gone(&router, case, stack).await;

    for (row, operation, request) in [
        (
            "the branding style",
            "DescribeManagedLoginBranding",
            json!({ "UserPoolId": pool_id, "ManagedLoginBrandingId": branding_id }),
        ),
        (
            "the terms documents",
            "DescribeTerms",
            json!({ "UserPoolId": pool_id, "TermsId": terms_id }),
        ),
        (
            "the threat-protection configuration",
            "DescribeRiskConfiguration",
            json!({ "UserPoolId": pool_id, "ClientId": ALL_CLIENTS }),
        ),
        (
            "the membership",
            "AdminListGroupsForUser",
            json!({ "UserPoolId": pool_id, "Username": USERNAME }),
        ),
    ] {
        let (status, payload) = cognito(&router, operation, &request).await;
        assert_ne!(
            status, 200,
            "case {row:?}: expected the read to stop resolving the deleted resource, got \
             {status} with {payload}"
        );
        assert_eq!(
            payload["__type"], json!("ResourceNotFoundException"),
            "case {row:?}: expected the owning service's not-found refusal, got {payload}"
        );
    }
}

/// Whether `AdminListGroupsForUser`'s answer reports `group`.
fn joined(answer: &Value, group: &str) -> bool {
    answer["Groups"]
        .as_array()
        .is_some_and(|groups| {
            groups
                .iter()
                .any(|reported| reported["GroupName"] == json!(group))
        })
}

#[tokio::test]
async fn a_membership_naming_an_absent_user_is_the_resource_that_fails() {
    let case = "a membership naming a user the pool does not hold";
    let router = build_router();
    let stack = "cfn-cognito-bindings-absent-user";

    create_stack(&router, case, stack, &template(ABSENT_USERNAME)).await;
    let settled = settled_stack(&router, case, stack).await;
    assert_eq!(
        text(&settled, "StackStatus"),
        "ROLLBACK_COMPLETE",
        "case {case:?}: expected the stack to roll back, got {settled}"
    );

    let (status, events) =
        cloudformation(&router, "DescribeStackEvents", &[("StackName", stack)]).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from DescribeStackEvents, got {status} with {events}"
    );
    let failed: Vec<(String, String)> = members_of(&events)
        .into_iter()
        .filter(|event| text(event, "ResourceStatus") == "CREATE_FAILED")
        .map(|event| {
            (
                text(event, "LogicalResourceId"),
                text(event, "ResourceStatusReason"),
            )
        })
        .collect();
    let attached: Vec<&(String, String)> = failed
        .iter()
        .filter(|(logical_id, _)| logical_id == "Attach")
        .collect();
    assert_eq!(
        attached.len(),
        1,
        "case {case:?}: expected exactly one CREATE_FAILED row for the membership, got {failed:?}"
    );
    let reason = &attached[0].1;
    for fragment in [
        "Resource handler returned message:",
        "HandlerErrorCode:",
        // Amazon Cognito's own sentence for a user it does not hold, inside the wrapper.
        "User does not exist.",
    ] {
        assert!(
            reason.contains(fragment),
            "case {case:?}: expected the reason to carry {fragment:?}, got {reason:?}"
        );
    }
}
