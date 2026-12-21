// SPDX-License-Identifier: CC0-1.0

//! The authorization id an `AssumeRole` refusal points at RESOLVES — in the service that owns the
//! authorization details of a refused request.
//!
//! RULE: a refusal this service closes with the pointer at the detail of its decision names an
//! authorization id minted for that one refused request, and that id names a record the service
//! owning such records serves under it: the evaluation of the `(action, resource)` pair the
//! decision was made on with the effect that decided it, and the condition context it was decided
//! in. The pointer is only worth having if what it names is really there, which is what this
//! suite pins — WHICH refusals carry it at all is the table beside it
//! (`assume_role_denial_authorization_details`).
//!
//! The record is not this service's to serve: it belongs to IAM Toolbox
//! (`service-com-amazonaws-iamtoolbox-authrequestservice`, restJson1,
//! `GET /authorization-details/{authorizationId}`), so that service is mounted here beside this
//! one and the identity service on the one shared engine, as the router mounts them, and the read
//! is made over its own wire rather than against a store this suite reached into.
//!
//! The rows are the two sides of the line: an assume the trust policy's clause withheld, which
//! hands out an id, and one whose trust policy names another principal entirely, which states its
//! sentence and hands out nothing to resolve.

use std::sync::Arc;

use serde_json::Value;
use smithy_server_runtime::MultiServiceRouter;

use super::sts_sessions::{
    asserted_authorization_id, call, element, emulator_account, iam_fixture, member,
};

/// The access key id every call of this suite is signed with: the account's own credential, which
/// no identity-based document bounds.
const ACCOUNT_KEY: &str = "AKIDEMULATORRESOLVE1";

/// IAM's own signing name, which the authorization-details read is addressed at: the record
/// belongs to the identity surface ("iam-toolbox" shares IAM's `sigv4` signing name).
const IAM_SIGNING_NAME: &str = "iam";

/// The `EvaluatedEffect` the record of a call nothing allowed carries: "IMPLICIT_DENY - The action
/// was denied because no policy allowed it".
const IMPLICIT_DENY: &str = "IMPLICIT_DENY";

/// The action an assume is decided on, and the session name every assume here carries.
const ASSUME_ROLE_ACTION: &str = "sts:AssumeRole";
const SESSION_NAME: &str = "resolve-probe";

/// The emulator these rows drive: this service, the identity service whose documents the decision
/// is read from, and the service that OWNS the authorization details of a refused request, on ONE
/// engine.
fn emulator_with_authorization_details() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(
        service_com_amazonaws_iam_awsidentitymanagementv20100508::EmulatedService::new(Arc::clone(
            &engine,
        )),
    );
    router.register_service(
        service_com_amazonaws_sts_awssecuritytokenservicev20110615::EmulatedService::new(
            Arc::clone(&engine),
        ),
    );
    router.register_service(
        service_com_amazonaws_iamtoolbox_authrequestservice::EmulatedService::new(engine),
    );
    router
}

/// `GET /authorization-details/{id}`: the read IAM Toolbox serves, signed as the account.
async fn authorization_details(router: &MultiServiceRouter, id: &str) -> (u16, Value) {
    let authorization = format!(
        "AWS4-HMAC-SHA256 Credential={ACCOUNT_KEY}/20260101/us-east-1/{IAM_SIGNING_NAME}/\
         aws4_request, SignedHeaders=host, Signature=0"
    );
    let request = http::Request::builder()
        .method("GET")
        .uri(format!("/authorization-details/{id}"))
        .header("host", format!("{IAM_SIGNING_NAME}.amazonaws.com"))
        .header("authorization", authorization)
        .body(bytes::Bytes::new())
        .expect("a well-formed GetRequestAuthorizationDetails request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let bytes = response.into_body();
    let parsed = if bytes.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&bytes).unwrap_or(Value::Null)
    };
    (status, parsed)
}

/// RULE: see the module docs.
#[tokio::test]
async fn the_authorization_id_a_refused_assume_hands_out_resolves_to_that_decision() {
    let router = emulator_with_authorization_details();
    let account = emulator_account();
    let root = format!("arn:aws:iam::{account}:root");

    // The caller every row's assume is signed as, read back from this emulator rather than
    // written down here: it is the principal the refusals name.
    let (status, identity) = call(&router, ACCOUNT_KEY, "GetCallerIdentity", &[]).await;
    assert_eq!(
        status, 200,
        "GetCallerIdentity must answer, got {status}: {identity}"
    );
    let caller_arn = member("the calling identity", &identity, "Arn");

    // (case, the role's trust policy, whether the refusal hands out an id to resolve)
    let rows: Vec<(&str, String, bool)> = vec![
        (
            "the assume gated on multi-factor authentication the request does not present",
            format!(
                "{{\"Version\":\"2012-10-17\",\"Statement\":[{{\"Effect\":\"Allow\",\
                 \"Principal\":{{\"AWS\":\"{root}\"}},\"Action\":\"{ASSUME_ROLE_ACTION}\",\
                 \"Condition\":{{\"Bool\":{{\"aws:MultiFactorAuthPresent\":\"true\"}}}}}}]}}"
            ),
            true,
        ),
        (
            "a trust policy admitting a service principal and not the caller",
            format!(
                "{{\"Version\":\"2012-10-17\",\"Statement\":[{{\"Effect\":\"Allow\",\
                 \"Principal\":{{\"Service\":\"lambda.amazonaws.com\"}},\
                 \"Action\":\"{ASSUME_ROLE_ACTION}\"}}]}}"
            ),
            false,
        ),
    ];

    for (index, (case, trust, hands_out_an_id)) in rows.into_iter().enumerate() {
        let role_name = format!("AssumeDetailResolve{index}");
        let created = iam_fixture(
            &router,
            ACCOUNT_KEY,
            case,
            "CreateRole",
            &[
                ("RoleName", role_name.clone()),
                ("AssumeRolePolicyDocument", trust),
            ],
        )
        .await;
        let role_arn = member(case, &created, "Arn");

        let (status, body) = call(
            &router,
            ACCOUNT_KEY,
            "AssumeRole",
            &[
                ("RoleArn", role_arn.clone()),
                ("RoleSessionName", SESSION_NAME.to_string()),
            ],
        )
        .await;
        assert_eq!(
            status, 403,
            "case {case:?}: the assume must be refused, got {status}: {body}"
        );
        assert_eq!(
            element(&body, "Code").as_deref(),
            Some("AccessDenied"),
            "case {case:?}: expected the AccessDenied code, got {body}"
        );
        let message = member(case, &body, "Message");
        let sentence = format!(
            "User: {caller_arn} is not authorized to perform: {ASSUME_ROLE_ACTION} on resource: \
             {role_arn}"
        );
        assert!(
            message.starts_with(&sentence),
            "case {case:?}: expected the refusal to open {sentence:?}, got {message:?}"
        );
        if !hands_out_an_id {
            assert_eq!(
                message, sentence,
                "case {case:?}: expected the refusal to state its sentence alone, got {message:?}"
            );
            continue;
        }

        // The id the pointer hands out, asserted to be one id named twice.
        let authorization_id = asserted_authorization_id(case, &message);

        // ... and it RESOLVES, in the service that owns the record, over that service's own wire.
        let (status, detail) = authorization_details(&router, &authorization_id).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected the authorization id {authorization_id:?} to resolve, got \
             {status}: {detail:?}"
        );

        // The record is about THIS request: the action and the resource the decision was made on,
        // and the effect that decided it.
        let evaluations = detail["evaluations"].as_array().cloned().unwrap_or_default();
        assert_eq!(
            evaluations.len(),
            1,
            "case {case:?}: expected one evaluation, got {detail:?}"
        );
        let evaluation = &evaluations[0];
        assert_eq!(
            (
                evaluation["action"].as_str(),
                evaluation["resource"].as_str(),
                evaluation["evaluatedEffect"].as_str(),
            ),
            (
                Some(ASSUME_ROLE_ACTION),
                Some(role_arn.as_str()),
                Some(IMPLICIT_DENY),
            ),
            "case {case:?}: expected the evaluation of {ASSUME_ROLE_ACTION} on {role_arn} to \
             report {IMPLICIT_DENY}, got {evaluation:?}"
        );

        // ... and it carries the context the clause that withheld the grant was decided from: the
        // session name the request named, under the key this service publishes it as.
        assert_eq!(
            detail["requestContext"]["sts:RoleSessionName"].as_str(),
            Some(SESSION_NAME),
            "case {case:?}: expected the condition context of the decision, got {detail:?}"
        );
    }

    // The positive control: the same account assuming a role whose trust admits it with no clause
    // at all is served — a record is filed for a refusal and for nothing else.
    let case = "a role trusting the account outright";
    let created = iam_fixture(
        &router,
        ACCOUNT_KEY,
        case,
        "CreateRole",
        &[
            ("RoleName", "AssumeDetailResolveServed".to_string()),
            (
                "AssumeRolePolicyDocument",
                format!(
                    "{{\"Version\":\"2012-10-17\",\"Statement\":[{{\"Effect\":\"Allow\",\
                     \"Principal\":{{\"AWS\":\"{root}\"}},\"Action\":\"{ASSUME_ROLE_ACTION}\"}}]}}"
                ),
            ),
        ],
    )
    .await;
    let role_arn = member(case, &created, "Arn");
    let (status, body) = call(
        &router,
        ACCOUNT_KEY,
        "AssumeRole",
        &[
            ("RoleArn", role_arn),
            ("RoleSessionName", SESSION_NAME.to_string()),
        ],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: the admitted assume must be served, got {status}: {body}"
    );
    assert!(
        element(&body, "AccessKeyId").is_some_and(|key| !key.is_empty()),
        "case {case:?}: expected the minted credential, got {body}"
    );
}
