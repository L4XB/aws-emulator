// SPDX-License-Identifier: CC0-1.0

//! What deleting an IAM USER does to the temporary credentials already issued for it, on an
//! emulator that VERIFIES request signatures.
//!
//! RULE: **a temporary credential speaks for the IAM identity its mint read, so once the
//! account no longer holds that identity the credential speaks for nobody — every service it
//! is presented to refuses it as an unknown credential, in its own vocabulary, before any
//! policy is read.** An IAM identity is identified by its unique id and not by its name — "the
//! stable and unique string identifying the user" (`User$UserId`), "the stable and unique
//! string identifying the role" (`Role$RoleId`) — so a user created again under the same name
//! is another principal behind the same ARN and does not revive the first one's sessions.
//!
//! The class of the refusal is load-bearing: the unknown-credential class is what makes an
//! SDK's credential provider re-resolve its chain, where an authorization denial tells it the
//! credential stands and only the grant is missing. A caller whose user was deleted would
//! otherwise retry forever against a refusal it reads as a policy problem — which is exactly
//! what a session of a deleted user used to earn, because the services that resolve a
//! credential only asked whether a ROLE was gone.
//!
//! The rows differ along what the rule generalises over: HOW the user-backed session was
//! minted (`sts:GetSessionToken`, which mints the user's own session, and
//! `sts:GetFederationToken`, which mints a federated user that stands on the IAM user whose
//! long-term credentials called it), and the SERVICE the credential is presented to — its
//! protocol family and its own unknown-credential vocabulary. Beside the table, two
//! boundaries: the same session is shown NOT to earn that refusal immediately before the user
//! is deleted, so what the rows observe is the deletion; and a user created again under the
//! same name leaves the session withdrawn, because the new user carries a new unique id.
//!
//! Only a cross-service suite can pin it: the user and the session are made by IAM's and STS's
//! own operations, and what the other services answer a request presenting the session is
//! decided in front of their handlers.

use std::sync::Arc;
use std::time::SystemTime;

use aws_credential_types::Credentials;
use aws_sigv4::http_request::{sign, SignableBody, SignableRequest, SigningSettings};
use aws_sigv4::sign::v4::SigningParams;
use smithy_server_runtime::MultiServiceRouter;

use crate::query_wire::{form_encode, opt_element};

/// The Region every call below is signed for.
const REGION: &str = "us-east-1";

/// How a service of this emulator words a credential that resolves to nothing: AWS's own fixed
/// sentence for that condition, with no variable part, so a caller presenting a dead session
/// learns nothing about the account.
const UNRESOLVED_CREDENTIAL: &str = "The security token included in the request is invalid.";

/// The sentence S3 publishes for the same condition in its own error list ("InvalidAccessKeyId
/// — The AWS access key ID that you provided does not exist in our records"), likewise fixed
/// text: the rejected key id is not echoed back.
const S3_UNKNOWN_KEY: &str = "The AWS Access Key Id you provided does not exist in our records.";

/// The authorization denial none of these refusals may carry: it is what a principal the
/// service DID resolve earns for an action its policies do not permit, which is the answer a
/// client must not confuse a dead credential with.
const AUTHORIZATION_DENIAL: &str = "AccessDenied";

/// The credential one request presents: the key pair, and the session token a temporary
/// credential carries beside it.
///
/// Deliberately not `Debug`: the secret half of a minted pair must not be formattable into a
/// test's output by an assertion that happens to name the whole credential.
#[derive(Clone)]
struct Presented {
    access_key_id: String,
    secret_access_key: String,
    session_token: Option<String>,
}

/// How one service's call is put on the wire — the protocol families these endpoints speak.
#[derive(Clone, Copy, Debug)]
enum Call {
    /// `restXml`: the operation IS the method and path, answered in an XML error document.
    Rest { method: &'static str, path: &'static str },
    /// `awsJson1_1`: the operation named in `X-Amz-Target`, answered in a JSON error document.
    Json { target: &'static str },
}

/// One service as a row names it: where the call is addressed and signed, how it travels, and
/// the code and sentence that service answers an unknown credential with.
#[derive(Clone, Copy, Debug)]
struct Endpoint {
    case: &'static str,
    signing_name: &'static str,
    host: &'static str,
    call: Call,
    unknown_credential: (&'static str, &'static str),
}

/// The endpoints the one session credential is presented to: the three services that refuse a
/// credential whose principal is gone in front of their handlers, each with its own
/// vocabulary for one.
const ENDPOINTS: [Endpoint; 3] = [
    Endpoint {
        case: "kms ListKeys",
        signing_name: "kms",
        host: "kms.us-east-1.amazonaws.com",
        call: Call::Json {
            target: "TrentService.ListKeys",
        },
        unknown_credential: ("UnrecognizedClientException", UNRESOLVED_CREDENTIAL),
    },
    Endpoint {
        case: "secretsmanager ListSecrets",
        signing_name: "secretsmanager",
        host: "secretsmanager.us-east-1.amazonaws.com",
        call: Call::Json {
            target: "secretsmanager.ListSecrets",
        },
        unknown_credential: ("UnrecognizedClientException", UNRESOLVED_CREDENTIAL),
    },
    Endpoint {
        case: "s3 ListBuckets",
        signing_name: "s3",
        host: "s3.us-east-1.amazonaws.com",
        call: Call::Rest {
            method: "GET",
            path: "/",
        },
        unknown_credential: ("InvalidAccessKeyId", S3_UNKNOWN_KEY),
    },
];

/// The emulator with the services this rule spans mounted on ONE engine and request
/// authentication ON — the configuration the emulator serves traffic in, and the only one in
/// which a credential is resolved at all — together with the key pair this process publishes.
fn authenticating_emulator() -> (MultiServiceRouter, Presented) {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(true);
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
    router.register_service(service_com_amazonaws_s3_amazons3::EmulatedService::new(
        Arc::clone(&engine),
    ));
    router.register_service(
        service_com_amazonaws_kms_trentservice::EmulatedService::new(Arc::clone(&engine)),
    );
    router.register_service(
        service_com_amazonaws_secretsmanager_secretsmanager::EmulatedService::new(engine),
    );
    let published = ::emulator_server::SigV4Authenticator::minted_credentials()
        .expect("turning request authentication on publishes this process's keys");
    let account = Presented {
        access_key_id: published.access_key_id.clone(),
        secret_access_key: published.secret_access_key.clone(),
        session_token: None,
    };
    (router, account)
}

/// Sign `request` for `signing_name` in [`REGION`] with `credential`, through the library's own
/// signer — so what the emulator verifies is a real SigV4 signature, and a session credential's
/// `x-amz-security-token` is written by the signer rather than by hand.
fn signed(
    mut request: http::Request<Vec<u8>>,
    signing_name: &str,
    credential: &Presented,
) -> http::Request<Vec<u8>> {
    let identity = Credentials::new(
        &credential.access_key_id,
        &credential.secret_access_key,
        credential.session_token.clone(),
        None,
        "test",
    )
    .into();
    let params = SigningParams::builder()
        .identity(&identity)
        .region(REGION)
        .name(signing_name)
        .time(SystemTime::now())
        .settings(SigningSettings::default())
        .build()
        .expect("the signing parameters are complete")
        .into();
    let (method, uri) = (request.method().to_string(), request.uri().to_string());
    let headers: Vec<(String, String)> = request
        .headers()
        .iter()
        .map(|(name, value)| {
            (
                name.as_str().to_string(),
                value.to_str().expect("a text header").to_string(),
            )
        })
        .collect();
    let signable = SignableRequest::new(
        &method,
        &uri,
        headers
            .iter()
            .map(|(name, value)| (name.as_str(), value.as_str())),
        SignableBody::Bytes(request.body()),
    )
    .expect("the request is signable");
    let (instructions, _) = sign(signable, &params)
        .expect("the request signs")
        .into_parts();
    instructions.apply_to_request_http1x(&mut request);
    request
}

/// Dispatch one request built and signed as `endpoint` and `credential` say.
async fn presented_to(
    router: &MultiServiceRouter,
    endpoint: Endpoint,
    credential: &Presented,
) -> (u16, String) {
    let Endpoint {
        signing_name,
        host,
        call,
        ..
    } = endpoint;
    let (method, path, body) = match call {
        Call::Rest { method, path } => (method, path.to_string(), String::new()),
        Call::Json { .. } => ("POST", "/".to_string(), "{}".to_string()),
    };
    let mut builder = http::Request::builder()
        .method(method)
        .uri(format!("https://{host}{path}"))
        .header("host", host);
    builder = match call {
        Call::Rest { .. } => builder,
        Call::Json { target } => builder
            .header("content-type", "application/x-amz-json-1.1")
            .header("x-amz-target", target),
    };
    let built = builder
        .body(body.into_bytes())
        .expect("a well-formed request");
    let (parts, payload) = signed(built, signing_name, credential).into_parts();
    let response = router
        .dispatch(http::Request::from_parts(
            parts,
            bytes::Bytes::from(payload),
        ))
        .await;
    (
        response.status().as_u16(),
        String::from_utf8_lossy(response.body()).into_owned(),
    )
}

/// The error class and sentence `body` carries, read in the envelope `call`'s protocol family
/// answers in, or `None` for a body that is no error document at all.
///
/// An awsJson class may be qualified by the namespace the shape is declared in, which is not
/// part of what a client branches on, so the qualification is dropped the way an SDK drops it.
fn refusal(call: Call, body: &str) -> Option<(String, String)> {
    match call {
        Call::Json { .. } => {
            let document: serde_json::Value = serde_json::from_str(body).ok()?;
            let class = document.get("__type")?.as_str()?;
            let class = class.split('#').next_back()?;
            let message = document
                .get("message")
                .and_then(serde_json::Value::as_str)
                .unwrap_or_default();
            Some((class.to_string(), message.to_string()))
        }
        Call::Rest { .. } => Some((opt_element(body, "Code")?, opt_element(body, "Message")?)),
    }
}

/// One awsQuery call to `signing_name`, signed with `credential`.
async fn query(
    router: &MultiServiceRouter,
    credential: &Presented,
    signing_name: &str,
    version: &str,
    action: &str,
    parameters: &[(&str, String)],
) -> (u16, String) {
    let mut body = format!("Action={action}&Version={version}");
    for (name, value) in parameters {
        body.push('&');
        body.push_str(name);
        body.push('=');
        body.push_str(&form_encode(value));
    }
    let host = format!("{signing_name}.amazonaws.com");
    let built = http::Request::builder()
        .method("POST")
        .uri(format!("https://{host}/"))
        .header("host", host)
        .header("content-type", "application/x-www-form-urlencoded")
        .body(body.into_bytes())
        .expect("a well-formed awsQuery request");
    let (parts, payload) = signed(built, signing_name, credential).into_parts();
    let response = router
        .dispatch(http::Request::from_parts(
            parts,
            bytes::Bytes::from(payload),
        ))
        .await;
    (
        response.status().as_u16(),
        String::from_utf8_lossy(response.body()).into_owned(),
    )
}

/// One IAM action, signed with `credential`, asserted served.
async fn iam(
    router: &MultiServiceRouter,
    credential: &Presented,
    case: &str,
    action: &str,
    parameters: &[(&str, String)],
) -> String {
    let (status, body) = query(
        router,
        credential,
        "iam",
        "2010-05-08",
        action,
        parameters,
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from {action}, got {status} {body}"
    );
    body
}

/// Create one IAM user, grant it every action — what the rows are about is the CREDENTIAL, so
/// nothing may turn on a missing permission — and mint it a long-term access key.
async fn given_a_user_with_a_key(
    router: &MultiServiceRouter,
    account: &Presented,
    case: &str,
    user_name: &str,
) -> Presented {
    iam(
        router,
        account,
        case,
        "CreateUser",
        &[("UserName", user_name.to_string())],
    )
    .await;
    iam(
        router,
        account,
        case,
        "PutUserPolicy",
        &[
            ("UserName", user_name.to_string()),
            ("PolicyName", POLICY_NAME.to_string()),
            (
                "PolicyDocument",
                r#"{"Version":"2012-10-17","Statement":[{"Effect":"Allow","Action":"*","Resource":"*"}]}"#
                    .to_string(),
            ),
        ],
    )
    .await;
    let body = iam(
        router,
        account,
        case,
        "CreateAccessKey",
        &[("UserName", user_name.to_string())],
    )
    .await;
    // The answer carries CREDENTIAL MATERIAL, so no failure here quotes the body: a missing
    // member is reported by name.
    let minted = |name: &str| {
        opt_element(&body, name)
            .unwrap_or_else(|| panic!("case {case:?}: the answer carries no <{name}> element"))
    };
    Presented {
        access_key_id: minted("AccessKeyId"),
        secret_access_key: minted("SecretAccessKey"),
        session_token: None,
    }
}

/// The inline policy name every fixture user carries, so the teardown names the one to remove.
const POLICY_NAME: &str = "allow-every-action";

/// Take the user away: its access key, its inline policy and then the user itself — the
/// dependents IAM requires a caller to remove before a user can be deleted ("Attached managed
/// policies", "Inline policies", "Access keys", `DeleteUser`).
async fn delete_the_user(
    router: &MultiServiceRouter,
    account: &Presented,
    case: &str,
    user_name: &str,
    long_term: &Presented,
) {
    iam(
        router,
        account,
        case,
        "DeleteAccessKey",
        &[
            ("UserName", user_name.to_string()),
            ("AccessKeyId", long_term.access_key_id.clone()),
        ],
    )
    .await;
    iam(
        router,
        account,
        case,
        "DeleteUserPolicy",
        &[
            ("UserName", user_name.to_string()),
            ("PolicyName", POLICY_NAME.to_string()),
        ],
    )
    .await;
    iam(
        router,
        account,
        case,
        "DeleteUser",
        &[("UserName", user_name.to_string())],
    )
    .await;
}

/// How a row's user-backed session is minted: the two STS operations that vend a credential
/// standing on an IAM user.
#[derive(Clone, Copy, Debug)]
enum Mint {
    /// "Returns a set of temporary credentials for an Amazon Web Services account or IAM
    /// user": the user's own session.
    SessionToken,
    /// Mints a FEDERATED user, whose permissions are the intersection with the policies of the
    /// IAM user whose long-term credentials called it.
    FederationToken,
}

impl Mint {
    fn action(self) -> &'static str {
        match self {
            Self::SessionToken => "GetSessionToken",
            Self::FederationToken => "GetFederationToken",
        }
    }

    fn parameters(self, name: &str) -> Vec<(&'static str, String)> {
        match self {
            Self::SessionToken => Vec::new(),
            Self::FederationToken => vec![("Name", name.to_string())],
        }
    }
}

/// Mint one session with the user's own long-term key, and answer a credential holding it.
async fn minted_session(
    router: &MultiServiceRouter,
    long_term: &Presented,
    case: &str,
    mint: Mint,
    name: &str,
) -> Presented {
    let (status, body) = query(
        router,
        long_term,
        "sts",
        "2011-06-15",
        mint.action(),
        &mint.parameters(name),
    )
    .await;
    assert_eq!(
        status,
        200,
        "case {case:?}: expected HTTP 200 from {}, got {status}",
        mint.action()
    );
    let minted = |member: &str| {
        opt_element(&body, member)
            .unwrap_or_else(|| panic!("case {case:?}: the mint carries no <{member}> element"))
    };
    Presented {
        access_key_id: minted("AccessKeyId"),
        secret_access_key: minted("SecretAccessKey"),
        session_token: Some(minted("SessionToken")),
    }
}

/// Assert every endpoint answers `credential` with its OWN unknown-credential refusal.
async fn each_endpoint_refuses(
    router: &MultiServiceRouter,
    credential: &Presented,
    presenting: &str,
) {
    for endpoint in ENDPOINTS {
        let case = format!("{presenting}, {}", endpoint.case);
        let (status, body) = presented_to(router, endpoint, credential).await;
        assert_eq!(
            status, 403,
            "case {case:?}: a credential whose principal is gone is refused HTTP 403, got \
             {status} with body {body:?}"
        );
        let answered = refusal(endpoint.call, &body).unwrap_or_else(|| {
            panic!("case {case:?}: the refusal carries no error class and sentence: {body:?}")
        });
        let (expected_code, expected_message) = endpoint.unknown_credential;
        assert_eq!(
            (answered.0.as_str(), answered.1.as_str()),
            (expected_code, expected_message),
            "case {case:?}: expected {expected_code:?} with that code's own sentence, got \
             {answered:?}"
        );
        assert_ne!(
            answered.0.as_str(),
            AUTHORIZATION_DENIAL,
            "case {case:?}: an authentication failure must not be answered as an authorization \
             denial, got {answered:?}"
        );
    }
}

/// Assert no endpoint answers `credential` with the unknown-credential refusal: whatever each
/// operation then says about the grant, the credential itself RESOLVES.
async fn no_endpoint_refuses_the_credential(
    router: &MultiServiceRouter,
    credential: &Presented,
    presenting: &str,
) {
    for endpoint in ENDPOINTS {
        let case = format!("{presenting}, {}", endpoint.case);
        let (status, body) = presented_to(router, endpoint, credential).await;
        let answered = refusal(endpoint.call, &body);
        let code = answered.map(|(code, _)| code).unwrap_or_default();
        assert_ne!(
            code,
            endpoint.unknown_credential.0,
            "case {case:?}: a credential whose user the account still holds must not be refused \
             as an unknown credential, got {status} {body:?}"
        );
    }
}

/// RULE: deleting the IAM user a temporary credential stands on withdraws the principal that
/// credential speaks for, so every service refuses it as an unknown credential — and the same
/// credential earns no such refusal immediately before the delete.
#[tokio::test]
async fn deleting_a_user_withdraws_every_session_minted_for_it() {
    for mint in [Mint::SessionToken, Mint::FederationToken] {
        let (router, account) = authenticating_emulator();
        let case = format!("a {} session of a user that is then deleted", mint.action());
        let user_name = "withdrawn-user";
        let long_term = given_a_user_with_a_key(&router, &account, &case, user_name).await;
        let session = minted_session(&router, &long_term, &case, mint, "federated-one").await;

        // The boundary: while the user stands, the session's credential resolves.
        no_endpoint_refuses_the_credential(&router, &session, &case).await;

        delete_the_user(&router, &account, &case, user_name, &long_term).await;

        each_endpoint_refuses(&router, &session, &case).await;
    }
}

/// RULE (the name-reuse boundary): an IAM user is identified by its unique id, so a user
/// created again under the same name is another principal behind the same ARN and the first
/// one's sessions stay withdrawn — while a session of the NEW user is served.
#[tokio::test]
async fn a_user_created_again_under_the_same_name_does_not_revive_its_sessions() {
    let (router, account) = authenticating_emulator();
    let case = "a user deleted and created again under the same name";
    let user_name = "reused-user-name";
    let long_term = given_a_user_with_a_key(&router, &account, case, user_name).await;
    let first = minted_session(&router, &long_term, case, Mint::SessionToken, "one").await;
    delete_the_user(&router, &account, case, user_name, &long_term).await;
    each_endpoint_refuses(&router, &first, case).await;

    // The same name again: a NEW user, with a new unique id, whose own session is served while
    // the first one's stays withdrawn.
    let revived = given_a_user_with_a_key(&router, &account, case, user_name).await;
    let second = minted_session(&router, &revived, case, Mint::SessionToken, "two").await;
    each_endpoint_refuses(&router, &first, "the session of the deleted user").await;
    no_endpoint_refuses_the_credential(&router, &second, "the session of the new user").await;
}
