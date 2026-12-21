// SPDX-License-Identifier: CC0-1.0

//! Whether a call on a GraphQL API's `AWS_IAM` data plane presents a WHOLE credential: a
//! temporary credential is its access key id AND the session token it was vended with, so a
//! call naming a session without that token holds half of one.
//!
//! The rule these rows assert, one level above the recorded case (a role assumed through the
//! token service, whose key and secret were then used to sign one query with no token field
//! on it):
//!
//! > A request signed with a credential this emulator vended as a temporary SESSION
//! > authenticates only while it also presents that session's token, in the field a signer
//! > writes it to. A request naming a session with nothing in that field names no credential
//! > at all, so no principal is resolved and the plane answers the credential-resolution
//! > failure of AWS's own SigV4 stage — HTTP 403 under the unknown-credential class, carrying
//! > that stage's fixed sentence — and resolves no field of the document. A credential of no
//! > session — an Identity and Access Management user's long-term access key, the credential
//! > this process publishes for itself — is vended with no token and is served without one,
//! > and material no provider the API set up could have issued is the OTHER stage's refusal:
//! > the API's own, which this leaves as it was.
//!
//! The rows span what the rule generalises over: the CLASS of the credential a call presents
//! (a role session, an IAM user's own long-term access key, the account's published
//! credential), what the call presents in the token field (the session's own token, nothing at
//! all, a field carrying nothing), and material that is no credential at all. Every principal
//! here is made with IAM's and STS's OWN operations over the same engine, so the session a
//! call signs with is one the token service really minted and the documents the plane reads
//! are the ones IAM wrote.

use std::sync::Arc;

use serde_json::{json, Value};
use service_com_amazonaws_appsync_awsdeepdishcontrolplaneservice::EmulatedService;
use smithy_server_runtime::MultiServiceRouter;

use crate::event_api::LOOPBACK_HOST;
use crate::event_api_data_plane::appsync;
use crate::graphql_api_endpoint_dns_records::published_authority;
use crate::graphql_api_mapping_template_resolvers::{
    install_schema, try_post_answer, GRAPHQL_PATH,
};
use crate::identity_authorization::{form_encode, xml_element};

/// The field the session token of a temporary credential travels in, as a signer writes it;
/// the service's own copy is `service::event_api::SESSION_TOKEN_FIELD`.
const SESSION_TOKEN_FIELD: &str = "x-amz-security-token";

/// What this plane answers a signed call whose CREDENTIAL it will not act on: the
/// credential-resolution failure of AWS's own SigV4 stage, which is the class an SDK's
/// credential-refresh path keys on. The service's own copies are
/// `service::presented_material::UNRESOLVED_CREDENTIAL_CLASS` and the tree's one statement of
/// that stage's sentence (`service_common::authentication_refusal`).
const UNRESOLVED_CREDENTIAL_STATUS: u16 = 403;
const UNRESOLVED_CREDENTIAL_CLASS: &str = "UnrecognizedClientException";
const UNRESOLVED_CREDENTIAL_MESSAGE: &str =
    "The security token included in the request is invalid.";

/// What it answers material no provider the API set up could have issued — the OTHER stage,
/// which this rule leaves exactly as it was. The service's own copies are
/// `service::event_api::UNAUTHORIZED_ERROR_TYPE` and `UNAUTHORIZED_MESSAGE`.
const UNAUTHORIZED_STATUS: u16 = 401;
const UNAUTHORIZED_ERROR_TYPE: &str = "UnauthorizedException";
const UNAUTHORIZED_MESSAGE: &str = "You are not authorized to make this call.";

/// The authorization mode every API of this suite is created with. Source:
/// `AuthenticationType`'s own values (`smithy_query(query="shape",shape="AuthenticationType")`).
const IAM_MODE: &str = "AWS_IAM";

/// The action an IAM policy grants to let a call reach a GraphQL API's data plane; the
/// service's own copy is `service::graphql_api::caller::GRAPHQL_ACTION`.
const GRAPHQL_ACTION: &str = "appsync:GraphQL";

/// The name of the local data source the one resolver of this suite resolves against: `NONE`
/// is "There is no data source", so the request half's own payload is the result.
const DATA_SOURCE: &str = "local";

/// The name the one inline policy a principal of this suite carries is stored under.
const INLINE_POLICY_NAME: &str = "inline";

/// The schema every API of this suite is created with: one field answering WHO the call was
/// resolved as, which is what proves a served call reached the resolver at all.
const SCHEMA: &str = "schema { query: Query }\n\
                      \n\
                      type Caller {\n  userArn: String\n  accountId: String\n}\n\
                      \n\
                      type Query {\n  caller: Caller\n}\n";

/// The access key id standing for the account's own published credential: neither STS nor IAM
/// holds a record of it, so it resolves to the account's ambient identity — the position AWS
/// account root credentials are in, and a credential of no session.
const ACCOUNT_KEY: &str = "EMULATORSESSIONPROBE";

/// A router with AppSync beside the two services its data plane resolves a caller and its
/// permissions through, over ONE engine: STS holds the sessions a key id resolves to and IAM
/// the documents in force on the principal.
fn emulator() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    // What a case pins is what the endpoint ANSWERS for the credential a call presents, never
    // signature verification, which the emulator's front door owns.
    router.set_request_authentication(false);
    router.register_service(
        service_com_amazonaws_iam_awsidentitymanagementv20100508::EmulatedService::new(
            Arc::clone(&engine),
        ),
    );
    router.register_service(
        service_com_amazonaws_sts_awssecuritytokenservicev20110615::EmulatedService::new(
            Arc::clone(&engine),
        ),
    );
    router.register_service(
        service_com_amazonaws_cloudwatch_graniteserviceversion20100801::EmulatedService::new(
            Arc::clone(&engine),
        ),
    );
    router.register_service(EmulatedService::new(engine));
    router
}

/// One awsQuery call to IAM or to the token service, signed with the account's own credential.
async fn query(
    router: &MultiServiceRouter,
    signing_name: &str,
    version: &str,
    action: &str,
    params: &[(&str, String)],
) -> String {
    let mut body = format!("Action={action}&Version={version}");
    for (name, value) in params {
        body.push('&');
        body.push_str(name);
        body.push('=');
        body.push_str(&form_encode(value));
    }
    let request = http::Request::builder()
        .method("POST")
        .uri(format!("https://{signing_name}.amazonaws.com/"))
        .header("content-type", "application/x-www-form-urlencoded")
        .header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 Credential={ACCOUNT_KEY}/20260101/us-west-2/\
                 {signing_name}/aws4_request, SignedHeaders=host, Signature=0"
            ),
        )
        .body(bytes::Bytes::from(body))
        .expect("a well-formed awsQuery request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let text = String::from_utf8_lossy(response.body()).to_string();
    assert_eq!(
        status, 200,
        "case {action:?}: the setup call must succeed, got {status} with {text}"
    );
    text
}

/// A policy document allowing the data-plane action on every resource.
fn graphql_policy() -> String {
    format!(
        "{{\"Version\":\"2012-10-17\",\"Statement\":[{{\"Effect\":\"Allow\",\
         \"Action\":\"{GRAPHQL_ACTION}\",\"Resource\":\"*\"}}]}}"
    )
}

/// One credential a call of this suite signs with: the access key id its credential scope
/// names, the session token it was vended with where it is a session's, and the principal the
/// plane must resolve it to.
struct Credential {
    access_key_id: String,
    session_token: Option<String>,
    principal: String,
}

/// Assume a role of the account through the token service, answering BOTH halves of the
/// temporary credential the mint vended and the session principal it speaks for.
async fn assumed_role_session(router: &MultiServiceRouter, role_name: &str) -> Credential {
    let account = engine::emulator_account_id();
    let trust = format!(
        "{{\"Version\":\"2012-10-17\",\"Statement\":[{{\"Effect\":\"Allow\",\
         \"Principal\":{{\"AWS\":\"arn:aws:iam::{account}:root\"}},\
         \"Action\":\"sts:AssumeRole\"}}]}}"
    );
    query(
        router,
        "iam",
        "2010-05-08",
        "CreateRole",
        &[
            ("RoleName", role_name.to_string()),
            ("AssumeRolePolicyDocument", trust),
        ],
    )
    .await;
    query(
        router,
        "iam",
        "2010-05-08",
        "PutRolePolicy",
        &[
            ("RoleName", role_name.to_string()),
            ("PolicyName", INLINE_POLICY_NAME.to_string()),
            ("PolicyDocument", graphql_policy()),
        ],
    )
    .await;
    let assumed = query(
        router,
        "sts",
        "2011-06-15",
        "AssumeRole",
        &[
            (
                "RoleArn",
                format!("arn:aws:iam::{account}:role/{role_name}"),
            ),
            ("RoleSessionName", "probe".to_string()),
        ],
    )
    .await;
    let session_token = xml_element(&assumed, "SessionToken")
        .unwrap_or_else(|| panic!("AssumeRole answers a SessionToken, got {assumed}"));
    assert!(
        !session_token.is_empty(),
        "setup: a mint must vend both halves of a temporary credential, got {assumed}"
    );
    Credential {
        access_key_id: xml_element(&assumed, "AccessKeyId")
            .unwrap_or_else(|| panic!("AssumeRole answers an AccessKeyId, got {assumed}")),
        session_token: Some(session_token),
        principal: xml_element(&assumed, "Arn")
            .unwrap_or_else(|| panic!("AssumeRole answers the session's Arn, got {assumed}")),
    }
}

/// Create an IAM user carrying the data-plane grant and mint its LONG-TERM access key, which
/// is a credential of no session at all.
async fn user_access_key(router: &MultiServiceRouter, user_name: &str) -> Credential {
    let created = query(
        router,
        "iam",
        "2010-05-08",
        "CreateUser",
        &[("UserName", user_name.to_string())],
    )
    .await;
    let principal = xml_element(&created, "Arn")
        .unwrap_or_else(|| panic!("CreateUser answers the user's Arn, got {created}"));
    query(
        router,
        "iam",
        "2010-05-08",
        "PutUserPolicy",
        &[
            ("UserName", user_name.to_string()),
            ("PolicyName", INLINE_POLICY_NAME.to_string()),
            ("PolicyDocument", graphql_policy()),
        ],
    )
    .await;
    let minted = query(
        router,
        "iam",
        "2010-05-08",
        "CreateAccessKey",
        &[("UserName", user_name.to_string())],
    )
    .await;
    Credential {
        access_key_id: xml_element(&minted, "AccessKeyId")
            .unwrap_or_else(|| panic!("CreateAccessKey answers an AccessKeyId, got {minted}")),
        session_token: None,
        principal,
    }
}

/// The account's own published credential, whose principal is what the token service itself
/// reports for it.
async fn published_credential(router: &MultiServiceRouter) -> Credential {
    let reported = query(router, "sts", "2011-06-15", "GetCallerIdentity", &[]).await;
    Credential {
        access_key_id: ACCOUNT_KEY.to_string(),
        session_token: None,
        principal: xml_element(&reported, "Arn")
            .unwrap_or_else(|| panic!("GetCallerIdentity answers an Arn, got {reported}")),
    }
}

/// Create one API in the `AWS_IAM` mode with [`SCHEMA`], a `NONE` data source and the one
/// resolver the rows select, and answer the address its GraphQL endpoint is served on.
async fn create_api(router: &MultiServiceRouter) -> String {
    let (status, created) = appsync(
        router,
        "POST",
        "/v1/apis",
        Some(json!({
            "name": "session_token_probe",
            "authenticationType": IAM_MODE,
        })),
    )
    .await;
    assert_eq!(status, 200, "CreateGraphqlApi must answer 200, got {created}");
    let api = &created["graphqlApi"];
    let api_id = api["apiId"].as_str().unwrap_or_default().to_string();
    let graphql = published_authority(api, "GRAPHQL");
    assert!(
        graphql.starts_with(&format!("{LOOPBACK_HOST}:")),
        "uris.GRAPHQL must be published on an address this emulator serves, got {graphql:?}"
    );
    install_schema(router, &api_id, SCHEMA).await;
    let (status, source) = appsync(
        router,
        "POST",
        &format!("/v1/apis/{api_id}/datasources"),
        Some(json!({"name": DATA_SOURCE, "type": "NONE"})),
    )
    .await;
    assert_eq!(status, 200, "CreateDataSource must answer 200, got {source}");
    let (status, resolver) = appsync(
        router,
        "POST",
        &format!("/v1/apis/{api_id}/types/Query/resolvers"),
        Some(json!({
            "fieldName": "caller",
            "kind": "UNIT",
            "dataSourceName": DATA_SOURCE,
            "requestMappingTemplate":
                "{\"version\": \"2018-05-29\", \"payload\": $util.toJson($context.identity)}",
            "responseMappingTemplate": "$util.toJson($context.result)",
        })),
    )
    .await;
    assert_eq!(
        status, 200,
        "CreateResolver must answer 200, got {resolver}"
    );
    graphql
}

/// POST the suite's one document to the published endpoint, presenting `fields`.
async fn post(case: &str, graphql: &str, fields: &[(&str, &str)]) -> (u16, Value) {
    let (status, _, document) = try_post_answer(
        case,
        graphql,
        GRAPHQL_PATH,
        "POST",
        &json!({"query": "query { caller { userArn accountId } }"}),
        fields,
    )
    .await
    .unwrap_or_else(|| {
        panic!("case {case:?}: the published GraphQL endpoint {graphql:?} must answer")
    });
    (status, document)
}

/// The SigV4 material a call signed with `access_key_id` presents in its authorization field:
/// the credential scope naming that key. The signature itself is not verified by a service —
/// the emulator verifies request signatures at its front door — so what a case pins is what
/// the endpoint answers the CREDENTIAL that scope names.
fn signature_of(access_key_id: &str) -> String {
    format!(
        "AWS4-HMAC-SHA256 Credential={access_key_id}/20260101/us-west-2/appsync/aws4_request, \
         SignedHeaders=host, Signature=0000"
    )
}

#[tokio::test]
async fn a_temporary_credential_reaches_a_field_only_with_its_session_token() {
    let router = emulator();
    let graphql = create_api(&router).await;
    let session = assumed_role_session(&router, "session-token-probe").await;
    let user = user_access_key(&router, "session-token-user").await;
    let account = published_credential(&router).await;

    /// What the endpoint must answer one call.
    enum Expected {
        /// The field resolves, as the principal the call's credential speaks for.
        ServedAs(String),
        /// The credential-resolution failure of AWS's SigV4 stage: the call named a
        /// credential this emulator will not act on, so no principal was resolved.
        CredentialRefused,
        /// The API's own authorization refusal: the material was read and no provider the
        /// API set up could have issued it. The other stage, which this rule leaves alone.
        MaterialRefused,
    }

    /// One row: the material the call presents in its own fields, and what it earns.
    struct Row {
        case: &'static str,
        presented: Vec<(String, String)>,
        expected: Expected,
    }
    let session_token = session
        .session_token
        .clone()
        .expect("the mint vended a session token");
    let signed_with = |credential: &Credential, token: Option<&str>| {
        let mut fields = vec![(
            "authorization".to_string(),
            signature_of(&credential.access_key_id),
        )];
        if let Some(token) = token {
            fields.push((SESSION_TOKEN_FIELD.to_string(), token.to_string()));
        }
        fields
    };
    let rows: Vec<Row> = vec![
        Row {
            case: "a role session presenting the token it was vended with",
            presented: signed_with(&session, Some(&session_token)),
            expected: Expected::ServedAs(session.principal.clone()),
        },
        Row {
            case: "the same role session presenting no token field at all",
            presented: signed_with(&session, None),
            expected: Expected::CredentialRefused,
        },
        Row {
            case: "the same role session presenting a token field carrying nothing",
            presented: signed_with(&session, Some("")),
            expected: Expected::CredentialRefused,
        },
        Row {
            case: "an IAM user's long-term access key, which is vended with no token",
            presented: signed_with(&user, None),
            expected: Expected::ServedAs(user.principal.clone()),
        },
        Row {
            case: "the account's own published credential, which is no session either",
            presented: signed_with(&account, None),
            expected: Expected::ServedAs(account.principal.clone()),
        },
        Row {
            case: "a token, which no provider this API set up could have issued",
            presented: vec![(
                "authorization".to_string(),
                "Bearer opaque-to-every-mode".to_string(),
            )],
            expected: Expected::MaterialRefused,
        },
    ];

    for row in &rows {
        let case = row.case;
        let fields: Vec<(&str, &str)> = row
            .presented
            .iter()
            .map(|(field, value)| (field.as_str(), value.as_str()))
            .collect();
        let (status, answered) = post(case, &graphql, &fields).await;
        let (expected_status, expected_error) = match &row.expected {
            Expected::ServedAs(principal) => {
                assert_eq!(
                    (status, answered.get("errors")),
                    (200, None),
                    "case {case:?}: a whole credential must be served cleanly, got {status} \
                     and {answered}"
                );
                assert_eq!(
                    answered["data"]["caller"]["userArn"].as_str(),
                    Some(principal.as_str()),
                    "case {case:?}: expected the field resolved as the credential's own \
                     principal, got {answered}"
                );
                continue;
            }
            Expected::CredentialRefused => (
                UNRESOLVED_CREDENTIAL_STATUS,
                (UNRESOLVED_CREDENTIAL_CLASS, UNRESOLVED_CREDENTIAL_MESSAGE),
            ),
            Expected::MaterialRefused => (
                UNAUTHORIZED_STATUS,
                (UNAUTHORIZED_ERROR_TYPE, UNAUTHORIZED_MESSAGE),
            ),
        };
        assert_eq!(
            (status, answered.get("data")),
            (expected_status, None),
            "case {case:?}: expected {expected_status} and no field resolved, got {status} \
             and {answered}"
        );
        assert_eq!(
            (
                answered["errors"][0]["errorType"].as_str(),
                answered["errors"][0]["message"].as_str(),
            ),
            (Some(expected_error.0), Some(expected_error.1)),
            "case {case:?}: expected the refusal {expected_error:?}, got {answered}"
        );
    }
}
