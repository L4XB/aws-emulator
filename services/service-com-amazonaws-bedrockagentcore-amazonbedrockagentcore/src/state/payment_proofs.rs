// SPDX-License-Identifier: CC0-1.0

//! The PROOF `ProcessPayment` answers a payment with, computed per payment type from the
//! request that asked for it and the state the payments plane holds.
//!
//! One payment type is one rail, and each rail's output carries a different artefact
//! (`smithy_query(query="shape", shape="PaymentOutput")`): the AWS Billing rail answers "a
//! signed JSON Web Token (JWT)" the caller presents to the seller, the MPP rail a
//! "ready-to-send value for the `Authorization` header, in the form \"Payment
//! &lt;base64url-token&gt;\"" whose token base64url-decodes to the full credential, and the
//! crypto rail the "X402 payment response payload". So the three are produced here, side by
//! side, and the operation itself only decides WHICH payment the proof is of.
//!
//! # Every artefact is computed, and the signature on it is real
//!
//! What each rail's proof asserts is one payment: the manager it was made under, the session
//! it was made in, the instrument it drew on and the id this emulator minted for it. That
//! assertion is SIGNED, with the per-Region key this service already signs the tokens it mints
//! with ([`super::signed_identity_token`]), so a holder verifies it against the key set this
//! plane publishes ([`super::identity_token_key_set`]) exactly as RFC 7515 §5.2 defines — the
//! reason that module states for signing at all: a value with a third segment that is not a
//! signature is a token no issuer vended. A proof that could not be signed is not answered at
//! all ([`PaymentProofProblem::Unsignable`]).
//!
//! What it is NOT: an embedded crypto wallet's on-chain private key lives with the wallet's
//! provider and on the network the wallet is created against, neither of which is inside this
//! emulator (the position [`super::UNFUNDED_TOKEN_BALANCE`] states for the same wallet's
//! funds). So the crypto rail's response payload carries the authorization this plane
//! assembled from the seller's own requirement together with the proof this plane CAN compute
//! over it, and no member of it is a secp256k1 wallet signature — bytes shaped like one would
//! be a claim nothing made.
//!
//! # What each rail reads out of the request
//!
//! * the AWS Billing rail reads "the seller-signed quote token from `extra.quoteToken`" of the
//!   seller's requirement and "returns a `ValidationException` if it is missing or invalid"
//!   (`smithy_query(query="doc", shape="AwsBillingX402PaymentInput", member="payload")`), and
//!   BINDS the token it answers to the agent's public key when the request names one, which is
//!   what "the payment token is bound to it, and the seller can verify that the token is
//!   presented by the holder of the matching private key" means for a DPoP key (RFC 9449 §6.1
//!   binds a token to a key by the key's RFC 7638 thumbprint);
//! * the MPP rail reads the "raw `WWW-Authenticate: Payment` header value from the 402
//!   response" and echoes the challenge's own id back as `selectedPaymentId`, which the model
//!   documents as "echoed from the input challenge so you can correlate the result without
//!   decoding the credential";
//! * the crypto rail reads the seller's x402 requirement — its scheme, network, recipient,
//!   amount and timeout — and refuses a `permit2AllowanceLimit` the requirement's scheme does
//!   not admit: the member "is valid only for the `upto` (metered) scheme; supplying it for the
//!   `exact` scheme returns a validation error" (`smithy_query(query="doc",
//!   shape="CryptoX402PaymentInput", member="permit2AllowanceLimit")`).

use std::time::{Duration, SystemTime};

use ::serde_json::{json, Map, Value};

use crate::ops::types::{
    AwsBillingX402PaymentInput, AwsBillingX402PaymentOutput, CryptoX402PaymentInput,
    CryptoX402PaymentOutput, DpopJwk, MppPaymentInput, MppPaymentOutput, PaymentInput,
    PaymentOutput,
};

/// How long a payment proof this plane signs stays valid.
///
/// A CHOSEN window, not a documented one: AWS publishes no lifetime for a payment token, so it
/// is long enough for a caller to retry its request to the seller with the credential it was
/// just handed and short enough that a holder can observe one run out. It is the span the
/// sibling payment-token mint of this service already chose for the same reason
/// ([`super::PAYMENT_TOKEN_TTL`]).
pub const PAYMENT_PROOF_TTL: Duration = Duration::from_secs(600);

/// The `Authorization` scheme an MPP credential is presented under, and the one the challenge
/// it answers is stated in: "Ready-to-send value for the `Authorization` header, in the form
/// \"Payment &lt;base64url-token&gt;\"" (`smithy_query(query="doc", shape="MppPaymentOutput",
/// member="paymentCredential")`).
pub const MPP_CREDENTIAL_SCHEME: &str = "Payment";

/// The x402 scheme that pays a FIXED amount, which is the one a `permit2AllowanceLimit` may
/// not be supplied for (source: the `permit2AllowanceLimit` documentation in the module docs,
/// which names the `exact` and `upto` schemes).
pub const X402_SCHEME_EXACT: &str = "exact";

/// The x402 scheme that meters what is spent, the one an allowance limit belongs to.
pub const X402_SCHEME_UPTO: &str = "upto";

/// The x402 protocol version a response payload states when the seller's requirement names
/// none: version 1, the version the scheme's payloads carry.
const X402_DEFAULT_VERSION: i64 = 1;

/// The most auth-params an MPP challenge is read for.
///
/// An EMULATOR bound: the challenge is one header value of up to 16384 characters
/// (`WwwAuthenticateHeader`), so without a ceiling the number of pairs one request has this
/// plane build is the caller's to choose.
const MAX_CHALLENGE_PARAMETERS: usize = 64;
/// How this plane words the refusal of an AWS Billing payment whose requirement carries no
/// seller-signed quote token: the member the token is read from, which is what the caller has
/// to send.
pub const QUOTE_TOKEN_MISSING_MESSAGE: &str =
    "The payload must carry the seller-signed quote token at extra.quoteToken.";

/// How it words the refusal of one whose quote token is not a signed token at all: any change
/// to the token invalidates the seller's signature over it, so a value that is not a signed
/// token is not a quote.
pub const QUOTE_TOKEN_INVALID_MESSAGE: &str =
    "The quote token at extra.quoteToken is not a valid seller-signed token.";

/// How it words the refusal of a crypto payment supplying an allowance limit for the scheme
/// that admits none.
pub const PERMIT2_ALLOWANCE_SCHEME_MESSAGE: &str =
    "permit2AllowanceLimit is valid only for the upto scheme.";

/// How it words the refusal of an MPP payment whose challenge names no payment to pay: the
/// credential answers ONE challenge and reports which one it paid, so a challenge carrying no
/// id of its own is one nothing can be correlated against.
pub const MPP_CHALLENGE_WITHOUT_ID_MESSAGE: &str =
    "The Payment challenge in wwwAuthenticateHeaders must name the id of the payment to pay.";

/// How it words the refusal of an AWS Billing payment whose DPoP key is not a public key a
/// token can be bound to: binding a token to a key means naming that key's RFC 7638
/// thumbprint, which only a key of a registered family has, so a value that is not one cannot
/// be bound to.
pub const DPOP_JWK_UNUSABLE_MESSAGE: &str =
    "options.dpopJwk must be a public key a payment token can be bound to.";

/// Why a payment could not be answered with a proof.
#[derive(Debug, Clone)]
pub enum PaymentProofProblem {
    /// The request does not satisfy a rule of the rail it names, which is a statement about
    /// the request: the modelled 400, carrying this sentence.
    Refused(String),
    /// Nothing could be signed, so there is no proof to answer with — this emulator's own
    /// failure rather than the request's.
    Unsignable,
}

/// The payment a proof is of: everything the signed assertion states, each value from the
/// request this call was made with or from the record the plane holds for what it named.
#[derive(Debug, Clone)]
pub struct PaymentProofRequest<'a> {
    /// The Region the request was signed for, whose key signs the proof and whose endpoint
    /// identity issues it.
    pub region: &'a str,
    pub payment_manager_arn: &'a str,
    pub payment_session_id: &'a str,
    pub payment_instrument_id: &'a str,
    /// The id this emulator minted for the payment, which is the proof's own `jti`.
    pub process_payment_id: &'a str,
    /// The `PaymentType` the request named, as the model spells it.
    pub payment_type: &'a str,
    /// The user the payment is made for, when the request named one.
    pub user_id: Option<&'a str>,
    /// The wallet the instrument draws on, when the instrument the request named holds an
    /// address — the account an on-chain authorization is made FROM.
    pub wallet_address: Option<&'a str>,
    pub generated_at: SystemTime,
}

impl PaymentProofRequest<'_> {
    /// The claims every proof of this plane carries: who issued it, which payment it is of,
    /// and the window it is valid in.
    fn claims(&self) -> Map<String, Value> {
        let issued_at = self
            .generated_at
            .duration_since(SystemTime::UNIX_EPOCH)
            .map_or(0, |since_epoch| since_epoch.as_secs());
        let mut claims = Map::new();
        claims.insert(
            "iss".to_string(),
            json!(super::workload_access_token_issuer(self.region)),
        );
        // The instrument is what the payment is drawn on, so it is the subject of the
        // assertion; the id this emulator minted for the payment names the assertion itself.
        claims.insert("sub".to_string(), json!(self.payment_instrument_id));
        claims.insert("jti".to_string(), json!(self.process_payment_id));
        claims.insert("iat".to_string(), json!(issued_at));
        claims.insert(
            "exp".to_string(),
            json!(issued_at.saturating_add(PAYMENT_PROOF_TTL.as_secs())),
        );
        claims.insert(
            "paymentManagerArn".to_string(),
            json!(self.payment_manager_arn),
        );
        claims.insert(
            "paymentSessionId".to_string(),
            json!(self.payment_session_id),
        );
        claims.insert(
            "paymentInstrumentId".to_string(),
            json!(self.payment_instrument_id),
        );
        claims.insert("paymentType".to_string(), json!(self.payment_type));
        if let Some(user_id) = self.user_id {
            claims.insert("userId".to_string(), json!(user_id));
        }
        claims
    }

    /// `claims` signed with the key of this request's Region, as the compact JWS a verifier
    /// checks against this plane's published key set.
    fn signed(&self, claims: Map<String, Value>) -> Result<String, PaymentProofProblem> {
        super::signed_identity_token(
            self.region,
            &Value::Object(claims),
            ::service_common::jws_signing::TOKEN_HEADER_TYPE,
        )
        .ok_or(PaymentProofProblem::Unsignable)
    }
}

/// The proof the payment `input` asks for, as the modelled `PaymentOutput` the response
/// carries.
///
/// The union member the request carried decides the rail: the operation has already refused a
/// request whose `paymentType` and `paymentInput` name different ones, so the two cannot
/// disagree here.
pub fn payment_proof(
    input: &PaymentInput,
    request: &PaymentProofRequest<'_>,
) -> Result<PaymentOutput, PaymentProofProblem> {
    match input {
        PaymentInput::awsBillingX402(billing) => {
            aws_billing_proof(billing, request).map(PaymentOutput::awsBillingX402)
        }
        PaymentInput::Mpp(mpp) => mpp_proof(mpp, request).map(PaymentOutput::Mpp),
        PaymentInput::cryptoX402(crypto) => {
            crypto_proof(crypto, request).map(PaymentOutput::cryptoX402)
        }
    }
}

/// The AWS Billing rail's proof: the payment token the caller presents to the seller, which
/// carries the seller's own quote token and is bound to the agent's DPoP key when the request
/// names one.
fn aws_billing_proof(
    billing: &AwsBillingX402PaymentInput,
    request: &PaymentProofRequest<'_>,
) -> Result<AwsBillingX402PaymentOutput, PaymentProofProblem> {
    let requirement = requirement_of(&document_json(&billing.payload));
    let quote_token = member_text(&requirement, "extra", "quoteToken")
        .ok_or_else(|| PaymentProofProblem::Refused(QUOTE_TOKEN_MISSING_MESSAGE.to_string()))?;
    // "Any change to the quote token invalidates its signature": a value that is not a signed
    // token at all cannot be the seller's quote, so it is refused before anything is signed
    // over it. The reading is the tree's own, which refuses an unsecured token (RFC 7519 §6).
    if ::service_common::jwt::read(&quote_token).is_err() {
        return Err(PaymentProofProblem::Refused(
            QUOTE_TOKEN_INVALID_MESSAGE.to_string(),
        ));
    }

    let mut claims = request.claims();
    claims.insert("quoteToken".to_string(), json!(quote_token));
    for member in ["payTo", "network", "asset", "maxAmountRequired"] {
        if let Some(value) = text_of(&requirement, member) {
            claims.insert(member.to_string(), json!(value));
        }
    }
    if let Some(jwk) = billing
        .options
        .as_ref()
        .and_then(|options| options.dpop_jwk.as_ref())
    {
        // RFC 9449 §6.1: a token is bound to a key by the key's RFC 7638 thumbprint, under the
        // confirmation claim of RFC 7800. A key that has none is a statement about the
        // REQUEST, so it is refused rather than answered as this plane's own failure.
        let thumbprint = ::service_common::jwt::jwk_thumbprint(&published_jwk(jwk))
            .ok_or_else(|| PaymentProofProblem::Refused(DPOP_JWK_UNUSABLE_MESSAGE.to_string()))?;
        claims.insert("cnf".to_string(), json!({ "jkt": thumbprint }));
    }

    Ok(AwsBillingX402PaymentOutput {
        // The version the request stated for this rail, which is the version the credential
        // answers in.
        version: billing.version.clone(),
        payment_token: request.signed(claims)?,
    })
}

/// The MPP rail's proof: the challenge that was paid, and the credential that satisfies it.
fn mpp_proof(
    mpp: &MppPaymentInput,
    request: &PaymentProofRequest<'_>,
) -> Result<MppPaymentOutput, PaymentProofProblem> {
    // The model admits exactly one entry ("Provide exactly one challenge per request", length
    // 1..1), so the challenge is the first and only one.
    let challenge = mpp.www_authenticate_headers.first().map_or("", String::as_str);
    let selected_payment_id = challenge_payment_id(challenge).ok_or_else(|| {
        PaymentProofProblem::Refused(MPP_CHALLENGE_WITHOUT_ID_MESSAGE.to_string())
    })?;

    let mut claims = request.claims();
    claims.insert(
        "selectedPaymentId".to_string(),
        json!(selected_payment_id.clone()),
    );
    if let Some(buyer_pays_gas_fees) = mpp.buyer_pays_gas_fees {
        claims.insert(
            "buyerPaysGasFees".to_string(),
            json!(buyer_pays_gas_fees),
        );
    }
    let proof = request.signed(claims)?;

    // "To inspect the full credential, base64url-decode the token": the token is therefore the
    // credential itself as JSON, not a value only this emulator could read back.
    let credential = json!({
        "paymentId": selected_payment_id,
        "paymentManagerArn": request.payment_manager_arn,
        "paymentSessionId": request.payment_session_id,
        "paymentInstrumentId": request.payment_instrument_id,
        "proof": proof,
    });
    let token = ::service_common::jwt::encode_base64url(credential.to_string().as_bytes());

    Ok(MppPaymentOutput {
        version: mpp.version.clone(),
        selected_payment_id,
        payment_credential: format!("{MPP_CREDENTIAL_SCHEME} {token}"),
    })
}

/// The crypto rail's proof: the x402 payment response payload, assembled from the seller's own
/// requirement and the wallet the instrument draws on.
fn crypto_proof(
    crypto: &CryptoX402PaymentInput,
    request: &PaymentProofRequest<'_>,
) -> Result<CryptoX402PaymentOutput, PaymentProofProblem> {
    let submitted = document_json(&crypto.payload);
    let requirement = requirement_of(&submitted);
    let scheme = text_of(&requirement, "scheme");
    if crypto.permit2_allowance_limit.is_some()
        && scheme
            .as_deref()
            .is_some_and(|scheme| scheme == X402_SCHEME_EXACT)
    {
        return Err(PaymentProofProblem::Refused(
            PERMIT2_ALLOWANCE_SCHEME_MESSAGE.to_string(),
        ));
    }

    let valid_after = request
        .generated_at
        .duration_since(SystemTime::UNIX_EPOCH)
        .map_or(0, |since_epoch| since_epoch.as_secs());
    // "maxTimeoutSeconds" is how long the seller holds the requirement open, so the
    // authorization this plane assembles is valid no longer than that; a requirement naming
    // none is held for the window this plane signs its proofs for.
    let valid_for = requirement
        .get("maxTimeoutSeconds")
        .and_then(Value::as_u64)
        .unwrap_or(PAYMENT_PROOF_TTL.as_secs());

    let mut authorization = Map::new();
    if let Some(wallet_address) = request.wallet_address {
        authorization.insert("from".to_string(), json!(wallet_address));
    }
    if let Some(pay_to) = text_of(&requirement, "payTo") {
        authorization.insert("to".to_string(), json!(pay_to));
    }
    if let Some(amount) = text_of(&requirement, "maxAmountRequired") {
        authorization.insert("value".to_string(), json!(amount));
    }
    authorization.insert("validAfter".to_string(), json!(valid_after.to_string()));
    authorization.insert(
        "validBefore".to_string(),
        json!(valid_after.saturating_add(valid_for).to_string()),
    );
    authorization.insert("nonce".to_string(), json!(authorization_nonce(request)));

    let mut claims = request.claims();
    claims.insert(
        "authorization".to_string(),
        Value::Object(authorization.clone()),
    );
    if let Some(scheme) = &scheme {
        claims.insert("scheme".to_string(), json!(scheme));
    }
    if let Some(limit) = &crypto.permit2_allowance_limit {
        claims.insert("permit2AllowanceLimit".to_string(), json!(limit));
    }
    let proof = request.signed(claims)?;

    let mut payload = Map::new();
    payload.insert(
        "x402Version".to_string(),
        submitted
            .get("x402Version")
            .cloned()
            .unwrap_or_else(|| json!(X402_DEFAULT_VERSION)),
    );
    if let Some(scheme) = scheme {
        payload.insert("scheme".to_string(), json!(scheme));
    }
    if let Some(network) = text_of(&requirement, "network") {
        payload.insert("network".to_string(), json!(network));
    }
    payload.insert(
        "payload".to_string(),
        json!({ "authorization": Value::Object(authorization), "proof": proof }),
    );

    Ok(CryptoX402PaymentOutput {
        version: crypto.version.clone(),
        payload: json_document(&Value::Object(payload)),
    })
}

/// The nonce the assembled authorization carries: the SHA-256 digest of the id this emulator
/// minted for the payment, rendered as the 32-byte hex string an EVM authorization's nonce is
/// written in.
///
/// Derived from the payment's own id, so one payment has one nonce and two payments cannot
/// share one — and so the value is a function of what was recorded rather than of anything the
/// request chose.
fn authorization_nonce(request: &PaymentProofRequest<'_>) -> String {
    let digest = ::aws_lc_rs::digest::digest(
        &::aws_lc_rs::digest::SHA256,
        request.process_payment_id.as_bytes(),
    );
    format!("0x{}", ::hex::encode(digest.as_ref()))
}

/// The PUBLIC key a `DpopJwk` publishes, as the JWK a thumbprint is taken of: exactly the
/// members the modelled shape carries (`kty`, `crv`, `x`, `y`), which are the members RFC 7638
/// §3.2 requires of an elliptic-curve key.
fn published_jwk(jwk: &DpopJwk) -> Value {
    json!({ "kty": jwk.kty, "crv": jwk.crv, "x": jwk.x, "y": jwk.y })
}

/// The seller's requirement the submitted payload carries: the payload itself, or the first
/// entry of the `accepts` list when the payload is the whole 402 body the requirement arrived
/// in. An object is what a requirement is, so anything else carries none.
fn requirement_of(payload: &Value) -> Value {
    if let Some(first) = payload
        .get("accepts")
        .and_then(Value::as_array)
        .and_then(|accepts| accepts.first())
    {
        return first.clone();
    }
    payload.clone()
}

/// The text `member` of `value`, for a member a requirement states as a string.
fn text_of(value: &Value, member: &str) -> Option<String> {
    value
        .get(member)
        .and_then(Value::as_str)
        .map(str::to_string)
        .filter(|text| !text.is_empty())
}

/// The text `member` nested one level under `container`, which is where a requirement keeps
/// what is specific to the rail it is for.
fn member_text(value: &Value, container: &str, member: &str) -> Option<String> {
    text_of(value.get(container)?, member)
}

/// The id the `WWW-Authenticate: Payment` challenge names, read off its auth-params.
///
/// A challenge is a scheme token followed by comma-separated `name=value` auth-params (RFC
/// 9110 §11.3), so the id is the value of the parameter that NAMES the payment: the parameter
/// whose name is `id` once case and the separators a compound name may be written with are
/// normalised away, so `payment-id`, `paymentId` and `challenge_id` are the same parameter and
/// no spelling of one request's challenge is special-cased.
fn challenge_payment_id(challenge: &str) -> Option<String> {
    challenge_parameters(challenge)
        .into_iter()
        .find(|(name, _)| {
            matches!(
                normalized_parameter_name(name).as_str(),
                "id" | "paymentid" | "challengeid"
            )
        })
        .map(|(_, value)| value)
        .filter(|value| !value.is_empty())
}

/// A parameter name with its case folded and the separators a compound name may be written
/// with removed, so one parameter has one normalised name.
fn normalized_parameter_name(name: &str) -> String {
    name.chars()
        .filter(|character| *character != '-' && *character != '_')
        .flat_map(char::to_lowercase)
        .collect()
}

/// The auth-params of `challenge`: its `name=value` pairs, each value unescaped.
///
/// Read by the maintained reader of RFC 7235's challenge grammar
/// ([`::http_auth::parse_challenges`]) rather than by a splitter of this module's own: the
/// parameters are a quoted-string list a CALLER controls, where a value may itself carry a
/// comma or an escaped quote, and the same reader already reads the sibling `credentials`
/// grammar elsewhere in this tree. Anything that is not that grammar reads as no parameters at
/// all, and so names no payment. Bounded by [`MAX_CHALLENGE_PARAMETERS`].
fn challenge_parameters(challenge: &str) -> Vec<(String, String)> {
    ::http_auth::parse_challenges(challenge)
        .ok()
        .into_iter()
        .flatten()
        .flat_map(|presented| presented.params)
        .take(MAX_CHALLENGE_PARAMETERS)
        .map(|(name, value)| (name.to_string(), value.to_unescaped()))
        .collect()
}

/// A modelled `Document` as JSON, through this tree's one reading of one
/// ([`::service_com_amazonaws_bedrockruntime_amazonbedrockfrontendservice::state::document_to_json`]).
fn document_json(document: &::aws_smithy_types::Document) -> Value {
    ::service_com_amazonaws_bedrockruntime_amazonbedrockfrontendservice::state::document_to_json(
        document,
    )
}

/// JSON as the modelled `Document` a response member carries, through the same tree-wide
/// reading in the other direction.
fn json_document(value: &Value) -> ::aws_smithy_types::Document {
    ::service_com_amazonaws_bedrockruntime_amazonbedrockfrontendservice::state::json_to_document(
        value,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The payment every case here is of, so a row differs only in the rail it drives and what
    /// that rail's input carries.
    fn request<'a>(payment_type: &'a str) -> PaymentProofRequest<'a> {
        PaymentProofRequest {
            region: "us-east-1",
            payment_manager_arn:
                "arn:aws:bedrock-agentcore:us-east-1:000000000000:payment-manager/proofs-0123456789",
            payment_session_id: "payment-session-000000000000001",
            payment_instrument_id: "payment-instrument-0a1b2c3d4e5f6a7",
            process_payment_id: "0a1b2c3d-4e5f-6a7b-8c9d-0e1f2a3b4c5d",
            payment_type,
            user_id: Some("user-1"),
            wallet_address: Some("0x00000000000000000000000000000000000000aa"),
            generated_at: SystemTime::UNIX_EPOCH + Duration::from_secs(1_800_000_000),
        }
    }

    /// RULE: the id an MPP challenge names is read off the challenge's own auth-params,
    /// whichever spelling the parameter is written in and whichever other parameters the
    /// challenge carries; a challenge naming none has no id.
    #[test]
    fn the_challenge_id_is_read_off_the_challenges_own_parameters() {
        // (case, the raw challenge, the id it names)
        let rows = [
            (
                "a quoted id beside other parameters",
                r#"Payment id="pay_123", amount="1000", currency="USD""#,
                Some("pay_123"),
            ),
            (
                "an unquoted id",
                "Payment id=pay_456, network=base",
                Some("pay_456"),
            ),
            (
                "the hyphenated spelling",
                r#"Payment payment-id="pay_789""#,
                Some("pay_789"),
            ),
            (
                "the camel-case spelling",
                r#"Payment paymentId="pay_abc""#,
                Some("pay_abc"),
            ),
            (
                "the underscored challenge spelling",
                r#"Payment challenge_id="pay_def", extra="a,b""#,
                Some("pay_def"),
            ),
            (
                "a value carrying a comma inside quotes",
                r#"Payment description="one, two", id="pay_ghi""#,
                Some("pay_ghi"),
            ),
            (
                "a value carrying an escaped quote",
                r#"Payment description="he said \"two\"", id="pay_jkl""#,
                Some("pay_jkl"),
            ),
            (
                "a challenge naming no id at all",
                r#"Payment amount="1000", currency="USD""#,
                None,
            ),
            ("an empty challenge", "", None),
        ];

        for (case, challenge, expected) in rows {
            let read = challenge_payment_id(challenge);
            assert_eq!(
                read.as_deref(),
                expected,
                "case {case:?}: expected {expected:?}, got {read:?}"
            );
        }
    }

    /// RULE: the seller's requirement is read whether the payload IS the requirement or carries
    /// it as the first entry of the 402 body's `accepts` list.
    #[test]
    fn the_requirement_is_read_from_either_form_of_the_payload() {
        // (case, the submitted payload, the scheme the requirement names)
        let rows = [
            (
                "the requirement itself",
                json!({"scheme": "exact", "payTo": "0xabc"}),
                Some("exact"),
            ),
            (
                "the 402 body carrying it",
                json!({"x402Version": 1, "accepts": [{"scheme": "upto", "payTo": "0xabc"}]}),
                Some("upto"),
            ),
            ("a payload carrying neither", json!({"anything": true}), None),
        ];

        for (case, payload, expected) in rows {
            let scheme = text_of(&requirement_of(&payload), "scheme");
            assert_eq!(
                scheme.as_deref(),
                expected,
                "case {case:?}: expected {expected:?}, got {scheme:?}"
            );
        }
    }

    /// RULE: every rail's proof is a SIGNED assertion of the payment it is of, and the
    /// artefact each rail answers carries it in that rail's own form.
    #[test]
    fn each_rail_answers_a_signed_proof_of_the_payment() {
        let quote = ::service_common::jwt::encode_base64url(br#"{"alg":"RS256","typ":"JWT"}"#)
            + "."
            + &::service_common::jwt::encode_base64url(br#"{"iss":"seller"}"#)
            + "."
            + &::service_common::jwt::encode_base64url(b"seller-signature");

        let billing = PaymentInput::awsBillingX402(AwsBillingX402PaymentInput {
            version: "1".to_string(),
            payload: json_document(&json!({
                "scheme": "exact",
                "network": "aws-billing",
                "payTo": "seller",
                "maxAmountRequired": "1000",
                "extra": {"quoteToken": quote},
            })),
            options: None,
        });
        let mpp = PaymentInput::Mpp(MppPaymentInput {
            version: "1".to_string(),
            www_authenticate_headers: vec![r#"Payment id="pay_123", amount="1000""#.to_string()],
            buyer_pays_gas_fees: Some(true),
        });
        let crypto = PaymentInput::cryptoX402(CryptoX402PaymentInput {
            version: "1".to_string(),
            payload: json_document(&json!({
                "scheme": "upto",
                "network": "base-sepolia",
                "payTo": "0x00000000000000000000000000000000000000bb",
                "maxAmountRequired": "1000",
                "maxTimeoutSeconds": 60,
            })),
            permit2_allowance_limit: Some("5000".to_string()),
        });

        // (case, the payment type, the input, the proof the answered artefact carries)
        let rows: Vec<(&str, &str, PaymentInput)> = vec![
            ("the AWS Billing rail", "AWS_BILLING_X402", billing),
            ("the MPP rail", "MPP", mpp),
            ("the crypto rail", "CRYPTO_X402", crypto),
        ];

        for (case, payment_type, input) in rows {
            let request = request(payment_type);
            let output = payment_proof(&input, &request)
                .unwrap_or_else(|problem| panic!("case {case:?}: no proof: {problem:?}"));
            let carried = match &output {
                PaymentOutput::awsBillingX402(billing) => billing.payment_token.clone(),
                PaymentOutput::Mpp(mpp) => {
                    let token = mpp
                        .payment_credential
                        .strip_prefix(&format!("{MPP_CREDENTIAL_SCHEME} "))
                        .unwrap_or_else(|| {
                            panic!(
                                "case {case:?}: the credential opens with the scheme, got {:?}",
                                mpp.payment_credential
                            )
                        });
                    let decoded = ::service_common::jwt::decode_base64url(token)
                        .unwrap_or_else(|| panic!("case {case:?}: the token is base64url"));
                    let credential: Value = ::serde_json::from_slice(&decoded).unwrap_or_else(|_| {
                        panic!("case {case:?}: the decoded credential is JSON")
                    });
                    assert_eq!(
                        credential.get("paymentId").and_then(Value::as_str),
                        Some("pay_123"),
                        "case {case:?}: the credential names the challenge it paid, got \
                         {credential}"
                    );
                    credential
                        .get("proof")
                        .and_then(Value::as_str)
                        .unwrap_or_default()
                        .to_string()
                }
                PaymentOutput::cryptoX402(crypto) => {
                    let payload = document_json(&crypto.payload);
                    let authorization = payload
                        .get("payload")
                        .and_then(|inner| inner.get("authorization"))
                        .cloned()
                        .unwrap_or(Value::Null);
                    assert_eq!(
                        authorization.get("from").and_then(Value::as_str),
                        request.wallet_address,
                        "case {case:?}: the authorization is made from the instrument's wallet, \
                         got {authorization}"
                    );
                    assert_eq!(
                        authorization.get("to").and_then(Value::as_str),
                        Some("0x00000000000000000000000000000000000000bb"),
                        "case {case:?}: the authorization pays the seller, got {authorization}"
                    );
                    payload
                        .get("payload")
                        .and_then(|inner| inner.get("proof"))
                        .and_then(Value::as_str)
                        .unwrap_or_default()
                        .to_string()
                }
            };

            let verified =
                ::service_common::jwt::verify(&carried, &super::super::identity_token_key_set())
                    .unwrap_or_else(|defect| {
                        panic!("case {case:?}: the proof does not verify: {defect}")
                    });
            assert_eq!(
                verified.claims.get("jti").and_then(Value::as_str),
                Some(request.process_payment_id),
                "case {case:?}: the proof names the payment it is of, got {:?}",
                verified.claims
            );
            assert_eq!(
                verified.claims.get("paymentType").and_then(Value::as_str),
                Some(payment_type),
                "case {case:?}: the proof names the rail it was made on, got {:?}",
                verified.claims
            );
        }
    }

    /// RULE: a request a rail's own rules do not admit is refused with that rule's sentence,
    /// and nothing is signed for it.
    #[test]
    fn a_rail_refuses_what_its_own_rules_do_not_admit() {
        let unsigned_quote = ::service_common::jwt::encode_base64url(br#"{"alg":"none"}"#)
            + "."
            + &::service_common::jwt::encode_base64url(br#"{"iss":"seller"}"#)
            + ".";

        // (case, the input, the sentence the refusal carries)
        let rows: Vec<(&str, PaymentInput, &str)> = vec![
            (
                "a billing requirement carrying no quote token",
                PaymentInput::awsBillingX402(AwsBillingX402PaymentInput {
                    version: "1".to_string(),
                    payload: json_document(&json!({"scheme": "exact", "extra": {}})),
                    options: None,
                }),
                QUOTE_TOKEN_MISSING_MESSAGE,
            ),
            (
                "a billing requirement whose quote token nothing signed",
                PaymentInput::awsBillingX402(AwsBillingX402PaymentInput {
                    version: "1".to_string(),
                    payload: json_document(
                        &json!({"extra": {"quoteToken": unsigned_quote}}),
                    ),
                    options: None,
                }),
                QUOTE_TOKEN_INVALID_MESSAGE,
            ),
            (
                "an allowance limit on the exact scheme",
                PaymentInput::cryptoX402(CryptoX402PaymentInput {
                    version: "1".to_string(),
                    payload: json_document(&json!({"scheme": "exact", "payTo": "0xabc"})),
                    permit2_allowance_limit: Some("5000".to_string()),
                }),
                PERMIT2_ALLOWANCE_SCHEME_MESSAGE,
            ),
            (
                "a challenge naming no payment",
                PaymentInput::Mpp(MppPaymentInput {
                    version: "1".to_string(),
                    www_authenticate_headers: vec![r#"Payment amount="1000""#.to_string()],
                    buyer_pays_gas_fees: None,
                }),
                MPP_CHALLENGE_WITHOUT_ID_MESSAGE,
            ),
        ];

        for (case, input, expected) in rows {
            let answered = payment_proof(&input, &request("CRYPTO_X402"));
            match answered {
                Err(PaymentProofProblem::Refused(message)) => assert_eq!(
                    message, expected,
                    "case {case:?}: expected {expected:?}, got {message:?}"
                ),
                other => panic!("case {case:?}: expected a refusal, got {other:?}"),
            }
        }
    }
}
