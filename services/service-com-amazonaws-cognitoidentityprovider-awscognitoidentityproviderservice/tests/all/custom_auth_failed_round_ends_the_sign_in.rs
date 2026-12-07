// SPDX-License-Identifier: CC0-1.0

//! What a custom-auth challenge response leaves its `Session` as when the round the pool's
//! own functions run reaches NO verdict, over the wire, driven exactly as an SDK drives it
//! (`POST /` with `X-Amz-Target: AWSCognitoIdentityProviderService.RespondToAuthChallenge` /
//! `.AdminRespondToAuthChallenge`).
//!
//! The rule under test: **a challenge response that reached the pool's trigger functions and
//! came back without a judged leg ENDS the sign-in the presented `Session` maintained the
//! state of — the response is refused with the error class that invocation amounts to
//! (`InvalidLambdaResponseException` for output the stage's verdict cannot be read out of,
//! `UnexpectedLambdaException` for an invocation that produced no answer from the function;
//! `smithy_query(query="operation",operation="AdminRespondToAuthChallenge")` declares both at
//! `@httpError` 400) and mints no `AuthenticationResult`, and a FURTHER response presenting
//! the same session answers nothing: it is refused `NotAuthorizedException` with "Invalid
//! session for the user."** A verdict is read out of the half a function amends in the event
//! it was handed, in the type the trigger contract states it in, so a
//! `VerifyAuthChallengeResponse` reply stating `answerCorrect` as anything but a JSON boolean
//! judges nothing and is not coerced into a judgement.
//!
//! The rows span what the rule generalises over: WHAT the round came back with (the member
//! answered as text, as a number, an answer that is not the event at all, and an invocation
//! the function never answered) and WHICH response surface the sign-in is driven through —
//! the client one and the administrative one, which drive the same sequence.
//!
//! Every row ends on the two controls that say the refusal is about THIS round and not about
//! the pool: a sign-in started afresh is challenged again, and the same answer the burnt
//! session was refused for signs the user in on it.
//!
//! The functions are a stand-in for AWS Lambda that serves the invocations this service
//! issues, so what the assertions read is what this service really did with the reply it got.
//! Its SUCCESS twin — the sequence carried to its end by three well-behaved functions — is
//! `custom_auth_challenge_chain.rs`.
//!
//! Each table row names the case it asserts and every assertion reports the actual value.

use std::sync::Arc;

use aws_smithy_runtime_api::http::{Request as RtRequest, Response as RtResponse};
use aws_smithy_types::body::SdkBody;
use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::{
    BoxFuture, ErasedOperation, ErasedServiceDefinition, MultiServiceRouter, OperationContext,
    Service,
};

use service_com_amazonaws_cognitoidentityprovider_awscognitoidentityproviderservice as cognito_idp;

/// This service's SigV4 signing name, the 4th field of a credential scope.
const SIGNING_NAME: &str = "cognito-idp";

/// The local name of this service's Smithy shape, which is the `X-Amz-Target` prefix a
/// client writes.
const TARGET_PREFIX: &str = "AWSCognitoIdentityProviderService";

/// The emulator's own endpoint, which is what an unsigned client is pointed at.
const EMULATOR_HOST: &str = "127.0.0.1:9297";

/// The credential scope of a request addressed to AWS Lambda, which is what the trigger
/// invocation this service issues carries.
const LAMBDA_SCOPE: &str = "/lambda/aws4_request";

/// The Region every pool below is created in.
const REGION: &str = "us-east-1";

/// A password satisfying a default pool's password policy.
const GOOD_PASSWORD: &str = "Passw0rd!2024";

/// The user every sign-in below is for.
const USERNAME: &str = "ada";

/// The `ChallengeNameType` member a custom challenge is served under (`ChallengeName` in
/// this service's model).
const CUSTOM_CHALLENGE: &str = "CUSTOM_CHALLENGE";

/// The `ChallengeResponses` entry a custom challenge's answer travels in.
const ANSWER: &str = "ANSWER";

/// The `ChallengeParameters` entry every challenge of this service reports the user in.
const CHALLENGE_USERNAME: &str = "USERNAME";

/// The answer the stand-in create function keeps as the challenge's private parameter, and
/// the one answer its verify function judges correct.
const SECRET_ANSWER: &str = "lantern";

/// The answer the stand-in verify function answers BADLY for: the reply it sends for this
/// answer is the row's own, and every other answer is judged with a real boolean.
const BAD_ANSWER: &str = "garbled";

/// The `ExplicitAuthFlows` value that enables the custom flow.
const ALLOW_CUSTOM_AUTH: &str = "ALLOW_CUSTOM_AUTH";

/// The trigger whose reply each row breaks, which is the only variable part of the sentence
/// an invocation that produced no answer is refused with.
const VERIFY_TRIGGER: &str = "VerifyAuthChallengeResponse";

/// Every refusal of this endpoint is answered 400, whatever `@httpError` the error shape
/// declares (`crate::error_wire` is the table for that rule).
const REFUSED: u16 = 400;

/// The sentence a trigger answer this service cannot read the stage's verdict out of is
/// refused with: entirely fixed text, quoting none of the output.
const UNRECOGNIZABLE_OUTPUT: &str = "Unrecognizable lambda output";

/// The fixed text an invocation that produced NO answer from the function is refused with,
/// around the error the invocation failed with, after the trigger the pool configured.
const INVOCATION_FAILED: &str = "invocation failed due to error ";

/// The sentence a response presenting a session whose challenge the sign-in no longer owes
/// is refused with.
const INVALID_SESSION: &str = "Invalid session for the user.";

/// What the stand-in verify function replies with for [`BAD_ANSWER`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Reply {
    /// `answerCorrect` stated as TEXT where the trigger contract requires a JSON boolean.
    Text,
    /// `answerCorrect` stated as a NUMBER.
    Number,
    /// An answer that is not the event at all: it carries no response half, so there is no
    /// verdict in it to read.
    NoResponseHalf,
    /// The invocation produces no answer from the function: Lambda answers the invocation
    /// with a fault instead of the function's output.
    NotInvokable,
}

/// Which surface a row drives the sign-in and the responses through.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Surface {
    /// `InitiateAuth` / `RespondToAuthChallenge`, authorized by the app client.
    Client,
    /// `AdminInitiateAuth` / `AdminRespondToAuthChallenge`, authorized by IAM credentials.
    Administrative,
}

impl Surface {
    /// Whether this surface's requests are signed for a Region.
    fn signed(self) -> bool {
        self == Self::Administrative
    }

    /// The operation that starts the sign-in.
    fn initiate(self) -> &'static str {
        match self {
            Self::Client => "InitiateAuth",
            Self::Administrative => "AdminInitiateAuth",
        }
    }

    /// The operation that answers a challenge.
    fn respond(self) -> &'static str {
        match self {
            Self::Client => "RespondToAuthChallenge",
            Self::Administrative => "AdminRespondToAuthChallenge",
        }
    }

    /// The body that starts the custom sign-in.
    fn initiate_body(self, user_pool_id: &str, client_id: &str) -> Value {
        let mut body = json!({
            "ClientId": client_id,
            "AuthFlow": "CUSTOM_AUTH",
            "AuthParameters": { "USERNAME": USERNAME },
        });
        if self.signed() {
            body["UserPoolId"] = json!(user_pool_id);
        }
        body
    }

    /// The body that answers the outstanding custom challenge on `session` with `answer`.
    fn respond_body(
        self,
        user_pool_id: &str,
        client_id: &str,
        session: &str,
        answer: &str,
    ) -> Value {
        let mut body = json!({
            "ClientId": client_id,
            "ChallengeName": CUSTOM_CHALLENGE,
            "Session": session,
            "ChallengeResponses": { CHALLENGE_USERNAME: USERNAME, ANSWER: answer },
        });
        if self.signed() {
            body["UserPoolId"] = json!(user_pool_id);
        }
        body
    }
}

/// The shared engine every router in one test mounts.
fn engine() -> Arc<engine::InMemoryEngine> {
    Arc::new(engine::InMemoryEngine::new())
}

/// One emulator with this service and the stand-in Lambda mounted over `engine`, whose
/// verify function answers `reply` for [`BAD_ANSWER`].
fn router(engine: &Arc<engine::InMemoryEngine>, reply: Reply) -> MultiServiceRouter {
    let mut router = MultiServiceRouter::new();
    router.register_service(cognito_idp::EmulatedService::new(Arc::clone(engine)));
    router.set_request_authentication(false);
    router.register_service(TriggerLambda {
        inner: cognito_idp::EmulatedService::new(Arc::clone(engine)),
        invocation: ChallengeFunctions { reply },
    });
    router
}

/// Dispatch `operation` with `body`, signed for this Region when `signed` and unsigned
/// otherwise, and return the status and JSON response body.
async fn dispatch(
    router: &MultiServiceRouter,
    signed: bool,
    operation: &str,
    body: &Value,
) -> (u16, Value) {
    let host = if signed {
        format!("{SIGNING_NAME}.{REGION}.amazonaws.com")
    } else {
        EMULATOR_HOST.to_string()
    };
    let mut request = http::Request::builder()
        .method("POST")
        .uri("/")
        .header("host", host)
        .header("content-type", "application/x-amz-json-1.1")
        .header("x-amz-target", format!("{TARGET_PREFIX}.{operation}"));
    if signed {
        request = request.header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 \
                 Credential=AKIDEXAMPLE/20260101/{REGION}/{SIGNING_NAME}/aws4_request, \
                 SignedHeaders=host;x-amz-date, Signature=0000"
            ),
        );
    }
    let response = router
        .dispatch(
            request
                .body(Bytes::from(body.to_string()))
                .expect("the request is well formed"),
        )
        .await;
    let status = response.status().as_u16();
    let bytes = response.into_body();
    let payload = if bytes.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&bytes).unwrap_or_else(|error| {
            panic!(
                "{operation} answered a body that is not JSON ({error}): {}",
                String::from_utf8_lossy(&bytes)
            )
        })
    };
    (status, payload)
}

/// Call `operation` signed, requiring success, and return its response body.
async fn ok(router: &MultiServiceRouter, operation: &str, body: &Value) -> Value {
    let (status, payload) = dispatch(router, true, operation, body).await;
    assert_eq!(
        status, 200,
        "{operation} must succeed, got {status} with {payload}"
    );
    payload
}

/// The wire error code of an error body (`__type`), without its namespace.
fn error_code(body: &Value) -> String {
    body.get("__type")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .rsplit('#')
        .next()
        .unwrap_or_default()
        .to_string()
}

/// The `message` member of a body.
fn message(body: &Value) -> String {
    body.get("message")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string()
}

/// A Lambda function ARN in this Region, inside `ArnType`'s pattern and length.
fn function_arn(name: &str) -> String {
    format!("arn:aws:lambda:{REGION}:000000000000:function:{name}")
}

/// A pool configuring all three challenge triggers, an app client the custom flow is
/// enabled for, and the confirmed user every sign-in below is for.
async fn given_pool(router: &MultiServiceRouter, name: &str) -> (String, String) {
    let created = ok(
        router,
        "CreateUserPool",
        &json!({
            "PoolName": name,
            "LambdaConfig": {
                "DefineAuthChallenge": function_arn(&format!("{name}-define")),
                "CreateAuthChallenge": function_arn(&format!("{name}-create")),
                "VerifyAuthChallengeResponse": function_arn(&format!("{name}-verify")),
            },
        }),
    )
    .await;
    let user_pool_id = created["UserPool"]["Id"]
        .as_str()
        .unwrap_or_else(|| panic!("CreateUserPool must mint an id, got {created}"))
        .to_string();
    let client = ok(
        router,
        "CreateUserPoolClient",
        &json!({
            "UserPoolId": user_pool_id,
            "ClientName": "app",
            "ExplicitAuthFlows": [ALLOW_CUSTOM_AUTH, "ALLOW_REFRESH_TOKEN_AUTH"],
        }),
    )
    .await;
    let client_id = client["UserPoolClient"]["ClientId"]
        .as_str()
        .unwrap_or_else(|| panic!("CreateUserPoolClient must mint a client id, got {client}"))
        .to_string();
    ok(
        router,
        "AdminCreateUser",
        &json!({
            "UserPoolId": user_pool_id,
            "Username": USERNAME,
            "MessageAction": "SUPPRESS",
        }),
    )
    .await;
    ok(
        router,
        "AdminSetUserPassword",
        &json!({
            "UserPoolId": user_pool_id,
            "Username": USERNAME,
            "Password": GOOD_PASSWORD,
            "Permanent": true,
        }),
    )
    .await;
    (user_pool_id, client_id)
}

/// A stand-in for AWS Lambda that serves the trigger invocations this service issues.
struct TriggerLambda {
    /// The model-derived half of a `Service` is not an author seam, so this stand-in borrows
    /// this service's own. It is never used for dispatch: every request this stand-in claims
    /// is served by the invocation below.
    inner: cognito_idp::EmulatedService<engine::InMemoryEngine>,
    invocation: ChallengeFunctions,
}

impl Service for TriggerLambda {
    fn definition(&self) -> &dyn ErasedServiceDefinition {
        self.inner.definition()
    }

    fn can_handle(&self, parts: &http::request::Parts) -> bool {
        parts
            .headers
            .get("authorization")
            .and_then(|value| value.to_str().ok())
            .is_some_and(|value| value.contains(LAMBDA_SCOPE))
    }

    /// Only the INVOCATION route is served by the stand-in: Amazon Cognito also READS the
    /// function before it invokes it, and a read is not an invocation.
    fn override_operation(&self, req: &RtRequest) -> Option<&dyn ErasedOperation> {
        req.uri()
            .split('?')
            .next()
            .unwrap_or_default()
            .ends_with("/invocations")
            .then_some(&self.invocation as &dyn ErasedOperation)
    }
}

/// The three challenge functions the stand-in runs, told apart by the `triggerSource` of the
/// event each invocation delivers.
struct ChallengeFunctions {
    /// What the verify function replies for [`BAD_ANSWER`].
    reply: Reply,
}

impl ChallengeFunctions {
    /// Whether this invocation is the verify stage judging [`BAD_ANSWER`], which is the one
    /// invocation the row's reply applies to.
    fn is_the_broken_round(&self, event: &Value) -> bool {
        event["triggerSource"] == json!("VerifyAuthChallengeResponse_Authentication")
            && event["request"]["challengeAnswer"] == json!(BAD_ANSWER)
    }

    /// The event this invocation answers with: the one it was handed, with the half this
    /// trigger fills in amended the way the function decided.
    fn answer(&self, event: &Value) -> Value {
        let mut answered = event.clone();
        let source = event["triggerSource"].as_str().unwrap_or_default();
        let request = &event["request"];
        let response = match source {
            "DefineAuthChallenge_Authentication" => {
                let session = request["session"].as_array().cloned().unwrap_or_default();
                let last_passed = session
                    .last()
                    .and_then(|leg| leg["challengeResult"].as_bool())
                    .unwrap_or(false);
                if session.is_empty() {
                    // Nothing has been asked yet, so the first custom challenge is owed.
                    json!({ "challengeName": CUSTOM_CHALLENGE })
                } else if last_passed {
                    json!({ "issueTokens": true })
                } else {
                    json!({ "failAuthentication": true })
                }
            }
            "CreateAuthChallenge_Authentication" => json!({
                "publicChallengeParameters": { "prompt": "the word" },
                "privateChallengeParameters": { "word": SECRET_ANSWER },
                "challengeMetadata": "WORD",
            }),
            "VerifyAuthChallengeResponse_Authentication" => {
                let expected = request["privateChallengeParameters"]["word"]
                    .as_str()
                    .unwrap_or_default();
                let given = request["challengeAnswer"].as_str().unwrap_or_default();
                if self.is_the_broken_round(event) {
                    match self.reply {
                        Reply::Text => json!({ "answerCorrect": "perhaps" }),
                        Reply::Number => json!({ "answerCorrect": 1 }),
                        Reply::NoResponseHalf | Reply::NotInvokable => Value::Null,
                    }
                } else {
                    json!({ "answerCorrect": !expected.is_empty() && given == expected })
                }
            }
            other => panic!("the stand-in was handed an unexpected trigger source {other:?}"),
        };
        if response.is_null() {
            // The answer is not the event the trigger is answered with: the half a function
            // amends is absent from it altogether.
            if let Some(members) = answered.as_object_mut() {
                members.remove("response");
            }
        } else {
            answered["response"] = response;
        }
        answered
    }
}

impl ErasedOperation for ChallengeFunctions {
    fn run<'r>(
        &'r self,
        _svc: &'r dyn Service,
        req: &'r RtRequest,
        _ctx: &'r OperationContext<'r>,
    ) -> BoxFuture<'r, RtResponse> {
        let event: Value = req
            .body()
            .bytes()
            .and_then(|bytes| serde_json::from_slice(bytes).ok())
            .unwrap_or(Value::Null);
        Box::pin(async move {
            let fails = self.reply == Reply::NotInvokable && self.is_the_broken_round(&event);
            let response = if fails {
                // Lambda could not carry the invocation out, so there is no function output
                // in this answer at all.
                http::Response::builder()
                    .status(500)
                    .header("content-type", "application/json")
                    .body(SdkBody::from(
                        json!({
                            "__type": "ServiceException",
                            "message": "the function could not be invoked",
                        })
                        .to_string(),
                    ))
                    .expect("the stand-in answer is well formed")
            } else {
                http::Response::builder()
                    .status(200)
                    .body(SdkBody::from(self.answer(&event).to_string()))
                    .expect("the stand-in answer is well formed")
            };
            RtResponse::try_from(response).expect("the stand-in answer is a runtime response")
        })
    }

    /// Served unsigned: the stand-in answers whatever reached it, so no auth scheme of the
    /// borrowed definition is resolved for it.
    fn auth_schemes(&self) -> Option<&'static [&'static str]> {
        Some(&[])
    }
}

/// Start the custom sign-in on `surface` and return the session its outstanding challenge is
/// answered on.
async fn challenge(
    router: &MultiServiceRouter,
    case: &str,
    surface: Surface,
    user_pool_id: &str,
    client_id: &str,
) -> String {
    let started = ok(
        router,
        surface.initiate(),
        &surface.initiate_body(user_pool_id, client_id),
    )
    .await;
    assert_eq!(
        started["ChallengeName"].as_str(),
        Some(CUSTOM_CHALLENGE),
        "case {case:?}: expected the challenge the define function named, got {started}"
    );
    started["Session"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: expected a session, got {started}"))
        .to_string()
}

/// One row: what the round came back with, on which surface, and the refusal that round
/// earns.
struct Row {
    case: &'static str,
    reply: Reply,
    surface: Surface,
    /// The error class the refused response names.
    code: &'static str,
    /// The whole message the refusal carries, for a refusal whose sentence is fixed text.
    message: Option<&'static str>,
}

#[tokio::test]
async fn a_round_that_reached_no_verdict_refuses_the_response_and_ends_the_sign_in() {
    let rows = [
        Row {
            case: "answerCorrect answered as text, administratively",
            reply: Reply::Text,
            surface: Surface::Administrative,
            code: "InvalidLambdaResponseException",
            message: Some(UNRECOGNIZABLE_OUTPUT),
        },
        Row {
            case: "answerCorrect answered as a number, on the client surface",
            reply: Reply::Number,
            surface: Surface::Client,
            code: "InvalidLambdaResponseException",
            message: Some(UNRECOGNIZABLE_OUTPUT),
        },
        Row {
            case: "an answer carrying no response half at all, administratively",
            reply: Reply::NoResponseHalf,
            surface: Surface::Administrative,
            code: "InvalidLambdaResponseException",
            message: Some(UNRECOGNIZABLE_OUTPUT),
        },
        Row {
            case: "an invocation the function never answered, on the client surface",
            reply: Reply::NotInvokable,
            surface: Surface::Client,
            code: "UnexpectedLambdaException",
            // The error the invocation failed with is the one variable part beside the
            // trigger, so the sentence is asserted on its fixed text below.
            message: None,
        },
        Row {
            case: "an invocation the function never answered, administratively",
            reply: Reply::NotInvokable,
            surface: Surface::Administrative,
            code: "UnexpectedLambdaException",
            message: None,
        },
    ];

    for (index, row) in rows.into_iter().enumerate() {
        let Row {
            case,
            reply,
            surface,
            code,
            message: wanted,
        } = row;
        let engine = engine();
        let router = router(&engine, reply);
        let (user_pool_id, client_id) =
            given_pool(&router, &format!("broken-round-{index}")).await;

        let session = challenge(&router, case, surface, &user_pool_id, &client_id).await;
        // The round the row breaks: the response is refused with the class that invocation
        // amounts to, and mints nothing.
        let (status, refused) = dispatch(
            &router,
            surface.signed(),
            surface.respond(),
            &surface.respond_body(&user_pool_id, &client_id, &session, BAD_ANSWER),
        )
        .await;
        assert_eq!(
            (status, error_code(&refused)),
            (REFUSED, code.to_string()),
            "case {case:?}: expected a {REFUSED} {code}, got {status} with {refused}"
        );
        let reported = message(&refused);
        match wanted {
            Some(wanted) => assert_eq!(
                reported, wanted,
                "case {case:?}: expected {wanted:?}, got {reported:?}"
            ),
            None => {
                let fixed = format!("{VERIFY_TRIGGER} {INVOCATION_FAILED}");
                assert!(
                    reported.starts_with(&fixed) && reported.ends_with('.'),
                    "case {case:?}: expected the sentence {fixed:?} naming the error the \
                     invocation failed with, got {reported:?}"
                );
            }
        }
        assert!(
            refused["AuthenticationResult"].is_null() && refused["Session"].is_null(),
            "case {case:?}: a refused round mints no tokens and hands out no session, got \
             {refused}"
        );

        // The sign-in that session maintained the state of is over, so the SAME session
        // carrying the answer the verify function judges correct answers nothing.
        let (status, spent) = dispatch(
            &router,
            surface.signed(),
            surface.respond(),
            &surface.respond_body(&user_pool_id, &client_id, &session, SECRET_ANSWER),
        )
        .await;
        assert_eq!(
            (status, error_code(&spent), message(&spent)),
            (
                REFUSED,
                "NotAuthorizedException".to_string(),
                INVALID_SESSION.to_string()
            ),
            "case {case:?}: expected the burnt session to answer nothing, got {status} with \
             {spent}"
        );
        assert!(
            spent["AuthenticationResult"].is_null(),
            "case {case:?}: a session whose sign-in is over mints no tokens, got {spent}"
        );

        // The controls: the pool still serves the flow, and the answer the burnt session was
        // refused for signs the user in on a challenge started afresh.
        let fresh = challenge(&router, case, surface, &user_pool_id, &client_id).await;
        let (status, signed_in) = dispatch(
            &router,
            surface.signed(),
            surface.respond(),
            &surface.respond_body(&user_pool_id, &client_id, &fresh, SECRET_ANSWER),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: a fresh challenge answered correctly signs the user in, got \
             {status} with {signed_in}"
        );
        assert!(
            signed_in["AuthenticationResult"]["AccessToken"]
                .as_str()
                .is_some_and(|token| !token.is_empty()),
            "case {case:?}: expected the minted tokens, got {signed_in}"
        );
    }
}

#[tokio::test]
async fn a_round_that_judged_the_answer_wrong_is_the_pools_own_refusal() {
    // The control that tells a round the functions CARRIED to a verdict apart from one they
    // did not: the verify function judges this answer false, the define function fails the
    // authentication over that leg, and the sign-in is refused on the credential it
    // presented rather than on anything about the trigger.
    for (case, surface) in [
        ("the client surface", Surface::Client),
        ("the administrative surface", Surface::Administrative),
    ] {
        let engine = engine();
        // The verify function answers a real boolean for every answer but `BAD_ANSWER`, so
        // this row's wrong answer is JUDGED rather than left unjudged.
        let router = router(&engine, Reply::Text);
        let (user_pool_id, client_id) = given_pool(&router, "judged-round").await;
        let session = challenge(&router, case, surface, &user_pool_id, &client_id).await;
        let (status, refused) = dispatch(
            &router,
            surface.signed(),
            surface.respond(),
            &surface.respond_body(&user_pool_id, &client_id, &session, "nightjar"),
        )
        .await;
        assert_eq!(
            (status, error_code(&refused)),
            (REFUSED, "NotAuthorizedException".to_string()),
            "case {case:?}: expected the define function's refusal of the credential, got \
             {status} with {refused}"
        );
        let reported = message(&refused);
        assert_ne!(
            reported, UNRECOGNIZABLE_OUTPUT,
            "case {case:?}: a judged round is no trigger failure, got {reported:?}"
        );
    }
}
