// SPDX-License-Identifier: CC0-1.0

//! WHERE in the chain a `COGNITO_USER_POOLS`-gated method's refusal is decided: ahead of
//! everything the method's INTEGRATION would need, so the refusal does not depend on the
//! backend existing at all.
//!
//! THE RULE THE ROWS ASSERT, one level above the recorded case:
//!
//! > A deployed method whose `authorizationType` is `COGNITO_USER_POOLS` decides a request from
//! > the deployed api's own records alone — the `Authorizer` the method names, its
//! > `providerARNs` and its `identitySource` — and a request that authorized nobody is answered
//! > `401` `{"message":"Unauthorized"}`, `x-amzn-errortype: UnauthorizedException`, BEFORE the
//! > method's integration is resolved. So the refusal is the SAME answer whatever that
//! > integration is and whether it could be performed at all, while an ADMITTED request is
//! > answered by that integration: a method whose `AWS_PROXY` `uri` names a function nothing
//! > holds, an `HTTP`/`HTTP_PROXY` one naming an endpoint nothing serves and an `AWS` one naming
//! > an action no service of this emulator answers each answer an ADMITTED request through the
//! > api's `API_CONFIGURATION_ERROR` gateway response (`500` `{"message":"Internal server
//! > error"}`), and each answers an unadmitted one with the identical `401` a servable method
//! > answers it with.
//!
//! Why this is its own level, beside the suites that read what the backend's log group holds
//! ([`crate::stage_cognito_gate_spares_its_backend`],
//! [`crate::stage_cognito_gate_watched_by_a_filtered_log_read`]) or whether that group exists at
//! all ([`crate::stage_cognito_gate_absence_is_an_unmade_log_group`]): those all read a method
//! whose integration COULD be performed, so what they show is "the backend was not called". The
//! question a client fronting an api with a Cognito authorizer actually asks is the stronger
//! one — is the refusal taken at the gateway, from the api's own records, or only after the
//! request has been carried as far as the backend? A gate evaluated after the integration was
//! resolved would answer a tokenless request to a method whose backend is missing with the
//! `500` of a configuration error instead of the `401`, telling the anonymous caller that the
//! api exists and is broken rather than that it is closed; one evaluated after the integration
//! was PERFORMED would reach a backend that must not see the request. Neither is visible to a
//! suite whose every method is wired to a backend that works: the discriminating half here is
//! that the SAME wirings answer the admitted leg differently — `200` where the integration can
//! be performed, `500` where it cannot — so the single `401` the refusals share is not a
//! vacuous "everything is 401".
//!
//! The rows span what the rule generalises over on both axes: the WIRING of the gated method (a
//! `MOCK` that serves, an `AWS_PROXY` naming a function nothing holds, an `HTTP_PROXY` and a
//! non-proxy `HTTP` naming an endpoint nothing serves, and an `AWS` one naming an action no
//! mounted service answers) and WHAT the request presents at the authorizer's identity source
//! (no such header, the header carrying nothing, a value that is no token, that value under the
//! RFC 6750 bearer scheme, and the identity token the pool itself minted). A method carrying NO
//! integration is not among them: `CreateDeployment` refuses such an api outright (`400`
//! `BadRequestException`, "No integration defined for method"), so no stage can serve it and the
//! rule has nothing to say about it.
//!
//! Where the rule comes from: `Method$authorizationType` gives `COGNITO_USER_POOLS` "for using a
//! Cognito user pool", `Method$authorizerId` "the identifier of an Authorizer to use on this
//! Method, if the type is CUSTOM or COGNITO_USER_POOLS", `Authorizer$providerARNs` is "a list of
//! the Amazon Cognito user pool ARNs for the COGNITO_USER_POOLS authorizer",
//! `Authorizer$identitySource` "specifies the request header mapping expression for the custom
//! header holding the authorization token submitted by the client", and `Integration$type` gives
//! `AWS_PROXY` "for integrating the API method request with the Lambda function-invoking action
//! with the client request passed through as-is", `HTTP`/`HTTP_PROXY` "for integrating the API
//! method request with an HTTP backend" and `MOCK` "for testing without actually invoking the
//! backend" — the member set a gate's decision is a function of, and the member set an
//! integration's performability is a function of, share nothing
//! (`smithy_query(query="doc", shape="Method", member="authorizationType")`,
//! `smithy_query(query="shape", shape="com.amazonaws.apigateway#IntegrationType")`).
//!
//! The pool that mints and signs the token is Amazon Cognito's and the api, the authorizer and
//! the stage are API Gateway's, so this suite mounts both services on ONE engine as
//! `core/router/src/lib.rs` does. No Lambda service is mounted at all, which is exactly what
//! makes the `AWS_PROXY` row's function one nothing holds.

use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

// The pool, app client, confirmed user and admin sign-in this gate's token comes from, the wire
// helpers every suite of this crate sends a control-plane call with, and the values this gate is
// stated in — the stage, the refusal's own status and sentence, and the response template a
// gated `MOCK` publishes the admitted token's claims through: scripted once in the suite that
// owns them rather than written out a second time here.
use crate::stage_cognito_token_refusal_class::{
    apigw, as_str, dispatch, emulator, parts_of, pool_with_signed_in_user, Answer, CLAIMS_TEMPLATE,
    REGION, STAGE, TOKEN_HEADER, UNAUTHORIZED, UNAUTHORIZED_MESSAGE,
};

/// The refusal a request this authorizer does not admit earns, as API Gateway frames it: the
/// rendered document its [`UNAUTHORIZED_MESSAGE`] goes into, and the exception class it names.
const UNAUTHORIZED_DOCUMENT: &str = "{\"message\":\"Unauthorized\"}";
const UNAUTHORIZED_EXCEPTION: &str = "UnauthorizedException";
const ERROR_TYPE_HEADER: &str = "x-amzn-errortype";

/// The answer an ADMITTED request earns where the method's integration cannot be performed: the
/// api's own `API_CONFIGURATION_ERROR` gateway response, whose default body API Gateway words
/// with this sentence.
const CONFIGURATION_ERROR_STATUS: u16 = 500;
const CONFIGURATION_ERROR_MESSAGE: &str = "Internal server error";

/// The status a method response of `200` answers an admitted request at, which is what the
/// servable row's own integration response declares.
const SERVED_STATUS: u16 = 200;

/// The media type the integration response of the servable row renders its body under.
const JSON: &str = "application/json";

/// A host no service of this emulator answers on, which is what makes the two HTTP rows'
/// integrations ones that cannot be performed.
const UNSERVED_ENDPOINT: &str = "backend.unserved.example.com";

/// A function name nothing in this emulator holds — no Lambda service is mounted here at all —
/// which is what makes the `AWS_PROXY` row's integration one that cannot be performed.
const ABSENT_FUNCTION: &str = "cognito-gate-has-no-such-backend";

/// The account the row ARNs are written under, which is the one `engine::mock_account_id()`
/// gives every resource of this emulator.
const ACCOUNT: &str = "000000000000";

/// How one gated method's integration is wired, and whether that wiring can serve a request the
/// gate admits.
struct Wiring {
    /// The resource this method is created under, which is also the row's case name.
    path_part: &'static str,
    /// What `PutIntegration` declares for it.
    integration: Value,
    /// Whether an ADMITTED request can be answered through this integration. `false` is the
    /// discriminating half of every row: that leg earns the api's configuration error.
    servable: bool,
}

/// What the request carries at the authorizer's identity source, and whether the gate admits it.
struct Presentation {
    case: &'static str,
    /// The value the identity-source header carries, or `None` to send no such header at all.
    presented: Option<String>,
    admitted: bool,
}

/// The wirings under test: one gated `GET` each, differing only in the integration behind it.
fn wirings() -> Vec<Wiring> {
    vec![
        Wiring {
            path_part: "served-by-a-mock",
            integration: json!({ "type": "MOCK" }),
            servable: true,
        },
        Wiring {
            path_part: "proxy-to-an-absent-function",
            integration: json!({
                "type": "AWS_PROXY",
                "httpMethod": "POST",
                "uri": format!(
                    "arn:aws:apigateway:{REGION}:lambda:path/2015-03-31/functions/\
                     arn:aws:lambda:{REGION}:{ACCOUNT}:function:{ABSENT_FUNCTION}/invocations"
                ),
            }),
            servable: false,
        },
        Wiring {
            path_part: "proxy-to-an-unserved-endpoint",
            integration: json!({
                "type": "HTTP_PROXY",
                "httpMethod": "GET",
                "uri": format!("https://{UNSERVED_ENDPOINT}/anything"),
            }),
            servable: false,
        },
        Wiring {
            path_part: "http-to-an-unserved-endpoint",
            integration: json!({
                "type": "HTTP",
                "httpMethod": "GET",
                "uri": format!("https://{UNSERVED_ENDPOINT}/anything"),
            }),
            servable: false,
        },
        Wiring {
            path_part: "aws-action-nothing-answers",
            integration: json!({
                "type": "AWS",
                "httpMethod": "POST",
                "uri": format!("arn:aws:apigateway:{REGION}:kinesis:action/PutRecord"),
                // "Role ARN must be specified for AWS integrations" (`PutIntegration`), so the
                // row names one; no IAM service is mounted here either.
                "credentials": format!("arn:aws:iam::{ACCOUNT}:role/apigw-unserved"),
            }),
            servable: false,
        },
    ]
}

/// Create one `COGNITO_USER_POOLS`-gated `GET` under `root`, wired as `wiring` says.
async fn gated_method(
    router: &MultiServiceRouter,
    api: &str,
    root: &str,
    authorizer: &str,
    wiring: &Wiring,
) {
    let case = wiring.path_part;
    let resource = apigw(
        router,
        &format!("CreateResource({case})"),
        "POST",
        &format!("/restapis/{api}/resources/{root}"),
        Some(json!({ "pathPart": case })),
        201,
    )
    .await;
    let resource_id = as_str("CreateResource", &resource, "id");
    apigw(
        router,
        &format!("PutMethod({case})"),
        "PUT",
        &format!("/restapis/{api}/resources/{resource_id}/methods/GET"),
        Some(json!({
            "authorizationType": "COGNITO_USER_POOLS",
            "authorizerId": authorizer,
        })),
        201,
    )
    .await;
    apigw(
        router,
        &format!("PutIntegration({case})"),
        "PUT",
        &format!("/restapis/{api}/resources/{resource_id}/methods/GET/integration"),
        Some(wiring.integration.clone()),
        201,
    )
    .await;
    apigw(
        router,
        &format!("PutMethodResponse({case})"),
        "PUT",
        &format!("/restapis/{api}/resources/{resource_id}/methods/GET/responses/200"),
        Some(json!({})),
        201,
    )
    .await;
    apigw(
        router,
        &format!("PutIntegrationResponse({case})"),
        "PUT",
        &format!("/restapis/{api}/resources/{resource_id}/methods/GET/integration/responses/200"),
        Some(json!({ "responseTemplates": { JSON: CLAIMS_TEMPLATE } })),
        201,
    )
    .await;
}

/// Assert `answer` is the refusal API Gateway answers an unadmitted request with, framed as it
/// frames it: the status, the document byte for byte and the exception class it names.
fn assert_refused(case: &str, answer: &Answer) {
    assert_eq!(
        answer.status, UNAUTHORIZED,
        "case {case:?}: expected HTTP {UNAUTHORIZED} from the gate, got {}",
        answer.summary()
    );
    assert_eq!(
        answer.member("message"),
        UNAUTHORIZED_MESSAGE,
        "case {case:?}: expected the sentence {UNAUTHORIZED_MESSAGE:?}, got {}",
        answer.summary()
    );
    assert_eq!(
        answer.text.as_bytes(),
        UNAUTHORIZED_DOCUMENT.as_bytes(),
        "case {case:?}: expected the body {UNAUTHORIZED_DOCUMENT:?} byte for byte, got {:?}",
        answer.text
    );
    assert_eq!(
        answer.header(ERROR_TYPE_HEADER),
        Some(UNAUTHORIZED_EXCEPTION),
        "case {case:?}: expected the refusal to name {UNAUTHORIZED_EXCEPTION}, got {:?}",
        answer.headers
    );
}

/// RULE: the gate's refusal is decided ahead of the method's integration, so every wiring —
/// servable or not — answers an unadmitted request the identical `401`, while the admitted leg
/// is answered by that wiring's own integration.
#[tokio::test]
async fn a_cognito_gate_refuses_identically_whatever_the_methods_integration_is() {
    let (router, _engine) = emulator();

    // 1. The pool whose tokens this api accepts, and the subject its identity token names.
    let home = pool_with_signed_in_user(&router, "gate-before-integration-pool", "gate-user").await;
    let (_header, claims) = parts_of(&home.id_token);
    let subject = as_str("the pool's identity token", &claims, "sub");

    // 2. The api: ONE authorizer over that pool, and one gated GET per wiring behind it.
    let api = apigw(
        &router,
        "CreateRestApi",
        "POST",
        "/restapis",
        Some(json!({ "name": "cognito-gate-before-integration-api" })),
        201,
    )
    .await;
    let api_id = as_str("CreateRestApi", &api, "id");
    let root = as_str("CreateRestApi", &api, "rootResourceId");
    let created = apigw(
        &router,
        "CreateAuthorizer",
        "POST",
        &format!("/restapis/{api_id}/authorizers"),
        Some(json!({
            "name": "one-pool",
            "type": "COGNITO_USER_POOLS",
            "providerARNs": [home.arn],
            "identitySource": format!("method.request.header.{TOKEN_HEADER}"),
        })),
        201,
    )
    .await;
    let authorizer_id = as_str("CreateAuthorizer", &created, "id");

    let wirings = wirings();
    for wiring in &wirings {
        gated_method(&router, &api_id, &root, &authorizer_id, wiring).await;
    }
    apigw(
        &router,
        "CreateDeployment",
        "POST",
        &format!("/restapis/{api_id}/deployments"),
        Some(json!({ "stageName": STAGE })),
        201,
    )
    .await;

    // 3. What each request presents at the authorizer's identity source. The last one is the
    //    token the pool itself minted, which the gate admits — the leg that shows each wiring's
    //    own integration, and so that the `401`s above are not what this api answers everything.
    let presentations = vec![
        Presentation {
            case: "no identity-source header at all",
            presented: None,
            admitted: false,
        },
        Presentation {
            case: "the identity-source header carrying nothing",
            presented: Some(String::new()),
            admitted: false,
        },
        Presentation {
            case: "a value that is not a token",
            presented: Some("not-a-token".to_string()),
            admitted: false,
        },
        Presentation {
            case: "that value under the RFC 6750 bearer scheme",
            presented: Some("Bearer not-a-token".to_string()),
            admitted: false,
        },
        Presentation {
            case: "the identity token the pool minted",
            presented: Some(home.id_token.clone()),
            admitted: true,
        },
    ];

    let invoke_host = format!("{api_id}.execute-api.{REGION}.amazonaws.com");
    for wiring in &wirings {
        for presentation in &presentations {
            let case = format!("{} presenting {}", wiring.path_part, presentation.case);
            let mut headers: Vec<(&str, &str)> = Vec::new();
            if let Some(presented) = &presentation.presented {
                headers.push((TOKEN_HEADER, presented.as_str()));
            }
            let answer = dispatch(
                &router,
                "GET",
                &invoke_host,
                &format!("/{STAGE}/{}", wiring.path_part),
                &headers,
                Bytes::new(),
            )
            .await;
            if !presentation.admitted {
                assert_refused(&case, &answer);
                continue;
            }
            // The admitted leg: this wiring's OWN integration answers it, which is what makes
            // the shared refusal above a decision taken ahead of the integration rather than a
            // status this api answers everything with.
            if wiring.servable {
                assert_eq!(
                    (answer.status, answer.member("sub")),
                    (SERVED_STATUS, subject.clone()),
                    "case {case:?}: expected the integration's {SERVED_STATUS} carrying the \
                     admitted token's sub {subject:?}, got {}",
                    answer.summary()
                );
            } else {
                assert_eq!(
                    (answer.status, answer.member("message")),
                    (
                        CONFIGURATION_ERROR_STATUS,
                        CONFIGURATION_ERROR_MESSAGE.to_string()
                    ),
                    "case {case:?}: expected the api's configuration error \
                     {CONFIGURATION_ERROR_STATUS} {CONFIGURATION_ERROR_MESSAGE:?} for an \
                     admitted request this integration cannot serve, got {}",
                    answer.summary()
                );
            }
        }
    }
}
