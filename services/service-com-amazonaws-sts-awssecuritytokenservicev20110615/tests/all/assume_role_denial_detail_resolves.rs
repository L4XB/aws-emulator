// SPDX-License-Identifier: CC0-1.0

//! An `AssumeRole` this service refuses publishes NO authorization detail for the refused caller
//! to read.
//!
//! RULE: a refused assume is answered with the one sentence naming the principal that signed, the
//! action it asked to perform and the ARN the request addressed, and nothing after it — no
//! authorization id, no console address and no API to read a record of the decision from. The
//! service that owns the authorization details of a refused request therefore holds nothing a
//! refused assume handed out, and an id read against it resolves to nothing.
//!
//! That service is not this one: the records belong to IAM Toolbox
//! (`service-com-amazonaws-iamtoolbox-authrequestservice`, restJson1,
//! `GET /authorization-details/{authorizationId}`), so it is mounted here beside this service and
//! the identity service on the one shared engine, as the router mounts them, and the read is made
//! over its own wire rather than against a store this suite reached into.
//!
//! The rows span the two classes a refusal could have been told apart by: an assume whose grant a
//! `Condition` of the trust policy withheld, and one whose trust policy names another principal
//! entirely. Both state the same sentence.

use std::sync::Arc;

use serde_json::Value;
use smithy_server_runtime::MultiServiceRouter;

use super::sts_sessions::{call, element, emulator_account, iam_fixture, member};

/// The access key id every call of this suite is signed with: the account's own credential, which
/// no identity-based document bounds.
const ACCOUNT_KEY: &str = "AKIDEMULATORRESOLVE1";

/// IAM's own signing name, which the authorization-details read is addressed at: the record
/// belongs to the identity surface ("iam-toolbox" shares IAM's `sigv4` signing name).
const IAM_SIGNING_NAME: &str = "iam";

/// The error the record service answers an authorization id it holds no live record for, and the
/// status it answers it with.
const NOT_FOUND_CODE: &str = "ResourceNotFoundException";
const NOT_FOUND_STATUS: u16 = 404;

/// An authorization id of the shape the record service admits
/// (`^[0123456789abcdefghijklmnopqrstuvwxyz]+$`, from the IAM Toolbox model's
/// `GetRequestAuthorizationDetailsInput$authorizationId`), naming no record: what a refused caller
/// would have to guess, since this service hands none out.
const UNHANDED_ID: &str = "noassumedetailwashandedout";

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
async fn a_refused_assume_hands_out_no_authorization_id_and_files_no_record() {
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

    // (case, the role's trust policy)
    let rows: Vec<(&str, String)> = vec![
        (
            "the assume gated on multi-factor authentication the request does not present",
            format!(
                "{{\"Version\":\"2012-10-17\",\"Statement\":[{{\"Effect\":\"Allow\",\
                 \"Principal\":{{\"AWS\":\"{root}\"}},\"Action\":\"{ASSUME_ROLE_ACTION}\",\
                 \"Condition\":{{\"Bool\":{{\"aws:MultiFactorAuthPresent\":\"true\"}}}}}}]}}"
            ),
        ),
        (
            "a trust policy admitting a service principal and not the caller",
            format!(
                "{{\"Version\":\"2012-10-17\",\"Statement\":[{{\"Effect\":\"Allow\",\
                 \"Principal\":{{\"Service\":\"lambda.amazonaws.com\"}},\
                 \"Action\":\"{ASSUME_ROLE_ACTION}\"}}]}}"
            ),
        ),
    ];

    for (index, (case, trust)) in rows.into_iter().enumerate() {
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
        assert_eq!(
            message, sentence,
            "case {case:?}: expected the refusal to state its sentence alone, got {message:?}"
        );
    }

    // ... and the surface that would serve such a record holds none: an id of the shape it admits
    // resolves to nothing, because no refusal of this service filed one.
    let case = "an authorization id no refusal handed out";
    let (status, detail) = authorization_details(&router, UNHANDED_ID).await;
    assert_eq!(
        status, NOT_FOUND_STATUS,
        "case {case:?}: expected HTTP {NOT_FOUND_STATUS}, got {status}: {detail:?}"
    );
    let code = detail
        .get("__type")
        .or_else(|| detail.get("code"))
        .and_then(Value::as_str)
        .unwrap_or_default();
    assert!(
        code.ends_with(NOT_FOUND_CODE),
        "case {case:?}: expected {NOT_FOUND_CODE}, got {detail:?}"
    );

    // The positive control: the same account assuming a role whose trust admits it with no clause
    // at all is served, so the refusals above are the documents' doing and not this suite's.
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
