// SPDX-License-Identifier: CC0-1.0

//! `ProcessPayment`: the payment a proof is generated for, driven end to end over the wire.
//!
//! THE RULE, one level above any one rail: a payment is made under the payment manager the
//! request names, in a session that manager owns, drawn on an instrument of the kind the
//! `paymentType` admits — "For the `CRYPTO_X402` and `MPP` payment types, specify the ID of a
//! payment instrument that you created. For the `AWS_BILLING_X402` payment type, specify the
//! service-managed instrument ID `aws.agentcorepayments.awsbilling.v1`"
//! (`smithy_query(query="doc", shape="ProcessPaymentRequest", member="paymentInstrumentId")`)
//! — and the answer is computed from that request and those records: the `processPaymentId`
//! this emulator minted, the members the request named echoed back, the one `PaymentStatus`
//! the model declares, and the rail's own artefact carrying a SIGNED proof of that payment.
//! The call is `@idempotent`, so a replayed `clientToken` answers with the payment it already
//! made rather than generating a second proof, and a request whose members do not together
//! name one payment — the type against the input union, the type against the instrument id, or
//! a rail's own payload rule — is refused rather than paid.
//!
//! The rows span what the rule generalises over: which rail the payment is made on (all three
//! the model declares), which kind of instrument it is drawn on, whether the session, the
//! instrument and the manager the request names exist, whether a `clientToken` is replayed,
//! and which of the rails' own payload rules a request breaks.
//!
//! Sources: `smithy_query(query="operation", operation="ProcessPayment")` for the HTTP
//! binding, the members and the modelled errors with their statuses;
//! `smithy_query(query="shape", shape="PaymentStatus,PaymentType,PaymentInput,PaymentOutput")`
//! for the enums and the union members; and the `payload` /
//! `permit2AllowanceLimit` / `wwwAuthenticateHeaders` documentation for each rail's own rules.

use std::sync::Arc;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_bedrockagentcore_amazonbedrockagentcore as agentcore;
use service_com_amazonaws_bedrockagentcorecontrol_amazonbedrockagentcorecontrol as agentcorecontrol;

use super::workload_access_token_authorization::{
    error_code, message_of, refusal_with_reason, Harness, DENIED_CODE, DENIED_STATUS, REGION,
};

/// The role a payment manager runs under, in the form `RoleArn` publishes as its pattern.
const ROLE_ARN: &str = "arn:aws:iam::123456789012:role/AgentCorePayments";

/// The optional `@httpHeader` members every call of the payments surface binds.
const USER_ID_HEADER: &str = "X-Amzn-Bedrock-AgentCore-Payments-User-Id";

/// The user every payment below is made for, inside `UserId` (length ..120).
const USER: &str = "payer-1";

/// A connector id of the modelled `PaymentConnectorId` form (length 12..211, pattern
/// `^([0-9a-z_][-]?){1,100}-[0-9a-z]{10}$`), which the instrument is created against.
const CONNECTOR: &str = "connector-0123456789";

/// The only `PaymentInstrumentType` the model publishes.
const INSTRUMENT_TYPE: &str = "EMBEDDED_CRYPTO_WALLET";

/// The service-managed instrument id the AWS Billing rail is paid with: the fixed alternative
/// of `PaymentInstrumentId`'s pattern.
const BILLING_INSTRUMENT: &str = "aws.agentcorepayments.awsbilling.v1";

/// An instrument id of the minted form (34 characters) that no create here ever made.
const GHOST_INSTRUMENT: &str = "payment-instrument-0a1b2c3d4e5f6a7";

/// A `paymentSessionId` of the modelled form (length exactly 31) that addresses no session.
const GHOST_SESSION: &str = "payment-session-0000000000ghost";

/// A manager of the modelled form that no create ever made.
const GHOST_MANAGER: &str =
    "arn:aws-us-gov:bedrock-agentcore:us-gov-west-1:000000000000:payment-manager/ghost-9z8y7x6w5v";

/// The wallet the instrument draws on, which is the account an on-chain authorization is made
/// from.
const WALLET_ADDRESS: &str = "0x00000000000000000000000000000000000000aa";

/// The seller the x402 requirements below pay.
const SELLER_ADDRESS: &str = "0x00000000000000000000000000000000000000bb";

/// The one `PaymentStatus` the model declares.
const PROOF_GENERATED: &str = "PROOF_GENERATED";

/// `clientToken`s of the modelled length (33..256) and pattern.
const CLIENT_TOKEN: &str = "processpaymenttoken00000000000001";
const OTHER_CLIENT_TOKEN: &str = "processpaymenttoken00000000000002";

/// The public elliptic-curve key an AWS Billing payment binds its token to, in the members
/// `DpopJwk` declares (`kty`, `crv`, `x`, `y`; the coordinates are 43..128 characters). The
/// coordinates are RFC 7517 §A.1's example P-256 key.
const DPOP_X: &str = "f83OJ3D2xF1Bg8vub9tLe1gHMzV76e8Tus9uPHvRVEU";
const DPOP_Y: &str = "x_FEzRu9m36HLN_tue659LNpXW6pCyStikYjKIWI5a0";

/// The emulator a behaviour row drives, with the manager, session and instrument its payments
/// are made under.
struct Payments {
    router: MultiServiceRouter,
    manager: String,
    session: String,
    instrument: String,
}

/// The emulator with request authentication off, the AgentCore CONTROL plane mounted beside
/// this service because it OWNS payment managers, and one manager, session and instrument
/// created through the APIs that create them.
async fn payments() -> Payments {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(agentcore::EmulatedService::new(Arc::clone(&engine)));
    router.register_service(agentcorecontrol::EmulatedService::new(Arc::clone(&engine)));

    let (status, created) = send(
        &router,
        "/payments/managers",
        json!({"name": "payments", "authorizerType": "AWS_IAM", "roleArn": ROLE_ARN}),
        None,
    )
    .await;
    assert_eq!(
        status, 202,
        "setup: the payment manager must be created, got {status} with {created}"
    );
    let manager = created["paymentManagerArn"]
        .as_str()
        .unwrap_or_else(|| panic!("setup: CreatePaymentManager reported no ARN: {created}"))
        .to_string();

    let (status, opened) = send(
        &router,
        "/payments/createPaymentSession",
        json!({"paymentManagerArn": manager, "expiryTimeInMinutes": 60}),
        Some(USER),
    )
    .await;
    assert_eq!(
        status, 201,
        "setup: the payment session must be opened, got {status} with {opened}"
    );
    let session = opened["paymentSession"]["paymentSessionId"]
        .as_str()
        .unwrap_or_else(|| panic!("setup: CreatePaymentSession reported no id: {opened}"))
        .to_string();

    let (status, instrument) = send(
        &router,
        "/payments/createPaymentInstrument",
        json!({
            "paymentManagerArn": manager,
            "paymentConnectorId": CONNECTOR,
            "paymentInstrumentType": INSTRUMENT_TYPE,
            "paymentInstrumentDetails": {"embeddedCryptoWallet": {
                "network": "ETHEREUM",
                "linkedAccounts": [{"email": {"emailAddress": "payer@example.com"}}],
                "walletAddress": WALLET_ADDRESS,
            }},
        }),
        Some(USER),
    )
    .await;
    assert_eq!(
        status, 201,
        "setup: the payment instrument must be created, got {status} with {instrument}"
    );
    let instrument = instrument["paymentInstrument"]["paymentInstrumentId"]
        .as_str()
        .unwrap_or_else(|| panic!("setup: CreatePaymentInstrument reported no id: {instrument}"))
        .to_string();

    Payments {
        router,
        manager,
        session,
        instrument,
    }
}

/// Send one request of the payments surface, carrying the user header when a row names one.
async fn send(
    router: &MultiServiceRouter,
    path: &str,
    body: Value,
    user_id: Option<&str>,
) -> (u16, Value) {
    let mut request = http::Request::builder()
        .method("POST")
        .uri(format!("https://bedrock-agentcore.{REGION}.amazonaws.com{path}"))
        .header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/{REGION}/bedrock-agentcore/\
                 aws4_request, SignedHeaders=host, Signature=0"
            ),
        )
        .header("content-type", "application/json");
    if let Some(user_id) = user_id {
        request = request.header(USER_ID_HEADER, user_id);
    }
    let request = request
        .body(bytes::Bytes::from(body.to_string()))
        .expect("the test request builds");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let parsed = serde_json::from_slice(response.body()).unwrap_or(Value::Null);
    (status, parsed)
}

/// `ProcessPayment`: `POST /payments/processPayment`.
async fn process_payment(router: &MultiServiceRouter, body: Value) -> (u16, Value) {
    send(router, "/payments/processPayment", body, Some(USER)).await
}

/// One seller-signed quote token of the form the AWS Billing rail reads from
/// `extra.quoteToken`: a compact JWS whose header names a signing algorithm and whose
/// signature segment is populated, so it is a token something signed.
fn quote_token() -> String {
    format!(
        "{}.{}.{}",
        service_common::jwt::encode_base64url(br#"{"alg":"RS256","typ":"JWT"}"#),
        service_common::jwt::encode_base64url(br#"{"iss":"seller","amount":"1000"}"#),
        service_common::jwt::encode_base64url(b"seller-signature")
    )
}

/// The seller's x402 requirement a crypto payment is made against, in `scheme`.
fn x402_requirement(scheme: &str) -> Value {
    json!({
        "x402Version": 1,
        "scheme": scheme,
        "network": "base-sepolia",
        "payTo": SELLER_ADDRESS,
        "maxAmountRequired": "1000",
        "asset": "0x00000000000000000000000000000000000000cc",
        "maxTimeoutSeconds": 60,
    })
}

/// Whether `id` is a `processPaymentId` of the modelled form: five groups of hex digits,
/// 8-4-4-4-12, 36 characters in all.
fn is_modelled_payment_id(id: &str) -> bool {
    let groups: Vec<usize> = id.split('-').map(str::len).collect();
    groups == vec![8, 4, 4, 4, 12]
        && id
            .chars()
            .all(|character| character == '-' || character.is_ascii_hexdigit())
}

/// The claim set a proof this plane signed carries, verified against the key set this plane
/// publishes — which is what makes the signature on it worth anything.
fn verified_claims(case: &str, proof: &str) -> Value {
    let verified = service_common::jwt::verify(proof, &agentcore::state::identity_token_key_set())
        .unwrap_or_else(|defect| panic!("case {case:?}: the proof does not verify: {defect}"));
    Value::Object(verified.claims)
}

/// RULE: a payment is answered with a proof computed from the request and the records this
/// plane holds — the minted id, the members the request named, the one modelled status and the
/// rail's own artefact, whose signed proof names the payment it is of.
#[tokio::test]
async fn each_rail_answers_a_generated_proof_of_the_payment() {
    let fixture = payments().await;

    // (case, the payment type, the instrument it is drawn on, the payment input)
    let rows: Vec<(&str, &str, String, Value)> = vec![
        (
            "the crypto rail on a created instrument",
            "CRYPTO_X402",
            fixture.instrument.clone(),
            json!({"cryptoX402": {
                "version": "1",
                "payload": x402_requirement("upto"),
                "permit2AllowanceLimit": "5000",
            }}),
        ),
        (
            "the MPP rail on a created instrument",
            "MPP",
            fixture.instrument.clone(),
            json!({"mpp": {
                "version": "1",
                "wwwAuthenticateHeaders": [r#"Payment id="pay_42", amount="0.01", currency="USD""#],
                "buyerPaysGasFees": false,
            }}),
        ),
        (
            "the AWS Billing rail on the service-managed instrument",
            "AWS_BILLING_X402",
            BILLING_INSTRUMENT.to_string(),
            json!({"awsBillingX402": {
                "version": "1",
                "payload": {"scheme": "exact", "network": "aws-billing", "payTo": "seller",
                            "maxAmountRequired": "1000",
                            "extra": {"quoteToken": quote_token()}},
                "options": {"dpopJwk": {"kty": "EC", "crv": "P-256", "x": DPOP_X, "y": DPOP_Y}},
            }}),
        ),
    ];

    let mut minted: Vec<String> = Vec::new();
    for (case, payment_type, instrument, payment_input) in rows {
        let (status, paid) = process_payment(
            &fixture.router,
            json!({
                "paymentManagerArn": fixture.manager,
                "paymentSessionId": fixture.session,
                "paymentInstrumentId": instrument,
                "paymentType": payment_type,
                "paymentInput": payment_input,
            }),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected HTTP 200, got {status} with {paid}"
        );

        let id = paid["processPaymentId"].as_str().unwrap_or_default();
        assert!(
            is_modelled_payment_id(id),
            "case {case:?}: expected a processPaymentId of the modelled form, got {paid}"
        );
        assert!(
            !minted.contains(&id.to_string()),
            "case {case:?}: expected an id of its own, got {id:?} again"
        );
        minted.push(id.to_string());
        for (member, expected) in [
            ("paymentManagerArn", fixture.manager.as_str()),
            ("paymentSessionId", fixture.session.as_str()),
            ("paymentInstrumentId", instrument.as_str()),
            ("paymentType", payment_type),
            ("status", PROOF_GENERATED),
        ] {
            assert_eq!(
                paid[member].as_str(),
                Some(expected),
                "case {case:?}: expected {member} to be {expected:?}, got {paid}"
            );
        }
        for member in ["createdAt", "updatedAt"] {
            assert!(
                paid[member].is_number(),
                "case {case:?}: expected {member} to be reported, got {paid}"
            );
        }

        // The rail's own artefact, and the proof it carries.
        let output = &paid["paymentOutput"];
        let proof = match payment_type {
            "AWS_BILLING_X402" => {
                let token = output["awsBillingX402"]["paymentToken"]
                    .as_str()
                    .unwrap_or_default()
                    .to_string();
                let claims = verified_claims(case, &token);
                // RFC 9449 §6.1 binds a token to a key by that key's RFC 7638 thumbprint.
                let thumbprint = service_common::jwt::jwk_thumbprint(
                    &json!({"kty": "EC", "crv": "P-256", "x": DPOP_X, "y": DPOP_Y}),
                )
                .expect("the example key has a thumbprint");
                assert_eq!(
                    claims["cnf"]["jkt"].as_str(),
                    Some(thumbprint.as_str()),
                    "case {case:?}: expected the token bound to the agent's key, got {claims}"
                );
                assert_eq!(
                    claims["quoteToken"].as_str(),
                    Some(quote_token().as_str()),
                    "case {case:?}: expected the seller's quote token to be carried, got {claims}"
                );
                token
            }
            "MPP" => {
                let credential = output["mpp"]["paymentCredential"]
                    .as_str()
                    .unwrap_or_default();
                assert_eq!(
                    output["mpp"]["selectedPaymentId"].as_str(),
                    Some("pay_42"),
                    "case {case:?}: expected the challenge's own id to be echoed, got {output}"
                );
                let token = credential
                    .strip_prefix("Payment ")
                    .unwrap_or_else(|| panic!("case {case:?}: expected a Payment credential, got {credential:?}"));
                let decoded = service_common::jwt::decode_base64url(token)
                    .unwrap_or_else(|| panic!("case {case:?}: the token is base64url"));
                let inspected: Value = serde_json::from_slice(&decoded)
                    .unwrap_or_else(|_| panic!("case {case:?}: the decoded credential is JSON"));
                assert_eq!(
                    inspected["paymentId"].as_str(),
                    Some("pay_42"),
                    "case {case:?}: expected the credential to name the challenge it paid, got \
                     {inspected}"
                );
                inspected["proof"].as_str().unwrap_or_default().to_string()
            }
            _ => {
                let payload = &output["cryptoX402"]["payload"];
                assert_eq!(
                    payload["scheme"].as_str(),
                    Some("upto"),
                    "case {case:?}: expected the seller's scheme, got {payload}"
                );
                let authorization = &payload["payload"]["authorization"];
                assert_eq!(
                    authorization["from"].as_str(),
                    Some(WALLET_ADDRESS),
                    "case {case:?}: expected the instrument's wallet as the payer, got \
                     {authorization}"
                );
                assert_eq!(
                    authorization["to"].as_str(),
                    Some(SELLER_ADDRESS),
                    "case {case:?}: expected the seller as the payee, got {authorization}"
                );
                assert_eq!(
                    authorization["value"].as_str(),
                    Some("1000"),
                    "case {case:?}: expected the amount the seller asked, got {authorization}"
                );
                payload["payload"]["proof"]
                    .as_str()
                    .unwrap_or_default()
                    .to_string()
            }
        };

        let claims = verified_claims(case, &proof);
        assert_eq!(
            claims["jti"].as_str(),
            Some(id),
            "case {case:?}: expected the proof to name the payment it is of, got {claims}"
        );
        assert_eq!(
            claims["paymentSessionId"].as_str(),
            Some(fixture.session.as_str()),
            "case {case:?}: expected the proof to name the session, got {claims}"
        );
        assert_eq!(
            claims["paymentType"].as_str(),
            Some(payment_type),
            "case {case:?}: expected the proof to name the rail, got {claims}"
        );
    }
}

/// RULE: the call is `@idempotent` — a replayed `clientToken` answers with the payment that
/// token already made, credential and all, while another token makes a payment of its own.
#[tokio::test]
async fn a_replayed_client_token_answers_the_payment_it_already_made() {
    let fixture = payments().await;
    let payment = |token: Option<&str>| {
        let mut body = json!({
            "paymentManagerArn": fixture.manager,
            "paymentSessionId": fixture.session,
            "paymentInstrumentId": fixture.instrument,
            "paymentType": "CRYPTO_X402",
            "paymentInput": {"cryptoX402": {"version": "1", "payload": x402_requirement("exact")}},
        });
        if let Some(token) = token {
            body["clientToken"] = json!(token);
        }
        body
    };

    let (status, first) = process_payment(&fixture.router, payment(Some(CLIENT_TOKEN))).await;
    assert_eq!(
        status, 200,
        "case \"the first payment\": expected HTTP 200, got {status} with {first}"
    );
    let (status, replayed) = process_payment(&fixture.router, payment(Some(CLIENT_TOKEN))).await;
    assert_eq!(
        status, 200,
        "case \"the replayed token\": expected HTTP 200, got {status} with {replayed}"
    );
    assert_eq!(
        replayed, first,
        "case \"the replayed token\": expected the payment it already made, got {replayed}"
    );

    for (case, token) in [
        ("another token", Some(OTHER_CLIENT_TOKEN)),
        ("no token at all", None),
    ] {
        let (status, other) = process_payment(&fixture.router, payment(token)).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected HTTP 200, got {status} with {other}"
        );
        assert_ne!(
            other["processPaymentId"], first["processPaymentId"],
            "case {case:?}: expected a payment of its own, got {other}"
        );
    }
}

/// One refused request: what it names, and the modelled refusal it is owed.
struct Refusal {
    case: &'static str,
    manager: String,
    session: String,
    instrument: String,
    payment_type: &'static str,
    payment_input: Value,
    status: u16,
    code: &'static str,
    message: String,
}

/// RULE: a request whose members do not together name one payment the plane can make is
/// refused — with the modelled code of the thing that did not resolve, and nothing is paid.
#[tokio::test]
async fn a_request_the_rules_do_not_admit_is_refused() {
    let fixture = payments().await;
    let crypto = json!({"cryptoX402": {"version": "1", "payload": x402_requirement("exact")}});
    let row = |case, instrument: &str, payment_type, payment_input, status, code, message: String| {
        Refusal {
            case,
            manager: fixture.manager.clone(),
            session: fixture.session.clone(),
            instrument: instrument.to_string(),
            payment_type,
            payment_input,
            status,
            code,
            message,
        }
    };

    let rows: Vec<Refusal> = vec![
        Refusal {
            manager: GHOST_MANAGER.to_string(),
            ..row(
                "a manager the account does not hold",
                &fixture.instrument,
                "CRYPTO_X402",
                crypto.clone(),
                403,
                DENIED_CODE,
                "Payment manager not found".to_string(),
            )
        },
        Refusal {
            session: GHOST_SESSION.to_string(),
            ..row(
                "a session the manager does not own",
                &fixture.instrument,
                "CRYPTO_X402",
                crypto.clone(),
                404,
                "ResourceNotFoundException",
                format!("Payment session not found: {GHOST_SESSION}"),
            )
        },
        row(
            "an instrument the manager holds none of",
            GHOST_INSTRUMENT,
            "CRYPTO_X402",
            crypto.clone(),
            404,
            "ResourceNotFoundException",
            format!(
                "Payment instrument not found: {GHOST_INSTRUMENT} for the given user and manager."
            ),
        ),
        row(
            "a payment input naming another rail than the payment type",
            &fixture.instrument,
            "MPP",
            crypto.clone(),
            400,
            "ValidationException",
            "paymentInput must carry the mpp member for the MPP payment type.".to_string(),
        ),
        row(
            "the AWS Billing rail on an instrument a create made",
            &fixture.instrument,
            "AWS_BILLING_X402",
            json!({"awsBillingX402": {
                "version": "1",
                "payload": {"extra": {"quoteToken": quote_token()}},
            }}),
            400,
            "ValidationException",
            format!(
                "paymentInstrumentId must be {BILLING_INSTRUMENT} for the AWS_BILLING_X402 \
                 payment type."
            ),
        ),
        row(
            "the crypto rail on the service-managed instrument",
            BILLING_INSTRUMENT,
            "CRYPTO_X402",
            crypto.clone(),
            400,
            "ValidationException",
            "paymentInstrumentId must be the ID of a payment instrument you created for the \
             CRYPTO_X402 payment type."
                .to_string(),
        ),
        row(
            "an allowance limit supplied for the exact scheme",
            &fixture.instrument,
            "CRYPTO_X402",
            json!({"cryptoX402": {
                "version": "1",
                "payload": x402_requirement("exact"),
                "permit2AllowanceLimit": "5000",
            }}),
            400,
            "ValidationException",
            "permit2AllowanceLimit is valid only for the upto scheme.".to_string(),
        ),
        row(
            "an AWS Billing requirement carrying no seller-signed quote token",
            BILLING_INSTRUMENT,
            "AWS_BILLING_X402",
            json!({"awsBillingX402": {"version": "1", "payload": {"scheme": "exact"}}}),
            400,
            "ValidationException",
            "The payload must carry the seller-signed quote token at extra.quoteToken."
                .to_string(),
        ),
        row(
            "an MPP challenge naming no payment to pay",
            &fixture.instrument,
            "MPP",
            json!({"mpp": {
                "version": "1",
                "wwwAuthenticateHeaders": [r#"Payment amount="0.01", currency="USD""#],
            }}),
            400,
            "ValidationException",
            "The Payment challenge in wwwAuthenticateHeaders must name the id of the payment to \
             pay."
                .to_string(),
        ),
    ];

    for expectation in rows {
        let case = expectation.case;
        let (answered, refused) = process_payment(
            &fixture.router,
            json!({
                "paymentManagerArn": expectation.manager,
                "paymentSessionId": expectation.session,
                "paymentInstrumentId": expectation.instrument,
                "paymentType": expectation.payment_type,
                "paymentInput": expectation.payment_input,
            }),
        )
        .await;
        assert_eq!(
            answered, expectation.status,
            "case {case:?}: expected HTTP {}, got {answered} with {refused}",
            expectation.status
        );
        assert_eq!(
            error_code(&refused),
            expectation.code,
            "case {case:?}: expected {}, got {refused}",
            expectation.code
        );
        assert_eq!(
            message_of(&refused),
            expectation.message,
            "case {case:?}: expected {:?}, got {refused}",
            expectation.message
        );
    }

    // Nothing was paid: no refused request left a payment behind.
    let (status, paid) = process_payment(
        &fixture.router,
        json!({
            "paymentManagerArn": fixture.manager,
            "paymentSessionId": fixture.session,
            "paymentInstrumentId": fixture.instrument,
            "paymentType": "CRYPTO_X402",
            "paymentInput": crypto,
        }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case \"a payment after the refusals\": expected HTTP 200, got {status} with {paid}"
    );
}

/// RULE: IAM decides BEFORE the plane resolves anything the request named — the decision is
/// taken on the action `bedrock-agentcore:ProcessPayment` and the payment manager the request
/// addresses, so an explicit `Deny` refuses the call with IAM's own sentence however wide the
/// allow beside it is, while a caller the account grants the action reaches the plane's own
/// answer about what it named.
#[tokio::test]
async fn iam_decides_before_the_payment_is_made() {
    let harness = Harness::new();
    let manager = GHOST_MANAGER;
    let body = json!({
        "paymentManagerArn": manager,
        "paymentSessionId": GHOST_SESSION,
        "paymentInstrumentId": GHOST_INSTRUMENT,
        "paymentType": "CRYPTO_X402",
        "paymentInput": {"cryptoX402": {"version": "1", "payload": {"scheme": "exact"}}},
    });

    // (case, the inline policy, the reason IAM's refusal names, or None when it is permitted)
    let rows: Vec<(&str, &str, Option<String>)> = vec![
        (
            "an explicit deny beside a wildcard allow",
            "deny-beside-allow",
            Some("with an explicit deny in an identity-based policy".to_string()),
        ),
        (
            "no policy at all",
            "no-policy",
            Some(format!(
                "because no identity-based policy allows the {} action",
                super::workload_access_token_authorization::action("ProcessPayment")
            )),
        ),
        ("an allow of this service's actions", "allowed", None),
    ];

    for (case, role, reason) in rows {
        let policy = match role {
            "deny-beside-allow" => Some(
                json!({"Version": "2012-10-17", "Statement": [
                    {"Effect": "Allow", "Action": "*", "Resource": "*"},
                    {"Effect": "Deny",
                     "Action": super::workload_access_token_authorization::action("ProcessPayment"),
                     "Resource": "*"},
                ]})
                .to_string(),
            ),
            "allowed" => Some(
                json!({"Version": "2012-10-17", "Statement": [
                    {"Effect": "Allow", "Action": "bedrock-agentcore:*", "Resource": "*"},
                ]})
                .to_string(),
            ),
            _ => None,
        };
        let (key, principal) = harness.assumed_role(role, policy.as_deref()).await;
        let (status, answered) = harness
            .call(&key, "POST", "/payments/processPayment", Some(body.clone()))
            .await;

        assert_eq!(
            status, DENIED_STATUS,
            "case {case:?}: expected HTTP {DENIED_STATUS}, got {status} with {answered}"
        );
        assert_eq!(
            error_code(&answered),
            DENIED_CODE,
            "case {case:?}: expected {DENIED_CODE}, got {answered}"
        );
        // A refused call is refused by IAM's own sentence; a permitted one reaches the plane,
        // which denies it on the manager it names — the account holds none — so the two are
        // told apart by WHICH refusal came back, and nothing of the payment ran either way.
        let expected = match reason {
            Some(reason) => refusal_with_reason(&principal, "ProcessPayment", manager, &reason),
            None => "Payment manager not found".to_string(),
        };
        assert_eq!(
            message_of(&answered),
            expected,
            "case {case:?}: expected {expected:?}, got {answered}"
        );
    }
}
