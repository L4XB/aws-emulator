// SPDX-License-Identifier: CC0-1.0

//! Which passkey a registration response may register, and how the relying-party
//! refusal is worded, over the wire through the router exactly as an SDK drives it
//! (`POST /` with `X-Amz-Target:
//! AWSCognitoIdentityProviderService.CompleteWebAuthnRegistration`).
//!
//! The rules under test:
//!
//! * **a registration completes the creation options it answers, so the credential
//!   it presents has to be minted under one of the COSE algorithms those options
//!   asked for** — `pubKeyCredParams` (W3C Web Authentication Level 2 §5.4) names
//!   ES256 (`-7`) and RS256 (`-257`), the two of the IANA "COSE Algorithms"
//!   registry a passkey provider is expected to implement — and a response
//!   attesting a key of any other algorithm registers nothing and is refused 400
//!   `InvalidParameterException`, the class a `Credential` document this service
//!   can register no passkey from earns;
//! * **a credential whose `rpIdHash` is another relying party's is refused**
//!   `WebAuthnRelyingPartyMismatchException` with the fixed text of that class,
//!   "Credential's relying party id does not match with the configured value".
//!
//! The rows span what the first rule generalises over: the key family the
//! authenticator attested (elliptic-curve and RSA), the algorithm it states for it
//! (each of the two the options ask for, one of each family they do not, and none
//! at all), and the curve the key is on. Every registration is read back through
//! `ListWebAuthnCredentials`, the reader this API has for a user's passkeys, so a
//! refusal that stored the credential anyway fails the row.
//!
//! The authenticator data, the attestation object and the COSE keys are written
//! out as bytes here (RFC 8949 for CBOR, RFC 8152 for the key) rather than with
//! the encoder the service decodes with, so a wrong decoding in the service cannot
//! be the reason a row passes.

use std::sync::Arc;

use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_cognitoidentityprovider_awscognitoidentityproviderservice as cognito_idp;
use service_com_amazonaws_cognitoidentityprovider_awscognitoidentityproviderservice::state;

/// A request's SigV4 credential scope is what routes an administrative call to
/// this service.
const AUTHORIZATION: &str = "AWS4-HMAC-SHA256 \
     Credential=AKIDEXAMPLE/20260101/us-east-1/cognito-idp/aws4_request, \
     SignedHeaders=host;x-amz-date, Signature=0000";

/// This service's regional endpoint host, which a signed call is addressed to.
const ENDPOINT_HOST: &str = "cognito-idp.us-east-1.amazonaws.com";

/// The emulator's own endpoint, which an unsigned self-service call is addressed
/// to.
const EMULATOR_HOST: &str = "127.0.0.1:9297";

/// A password satisfying a default pool's password policy.
const GOOD_PASSWORD: &str = "Passw0rd!2024";

/// The relying party this suite's pool registers passkeys under.
const RELYING_PARTY: &str = "passkeys.example.com";

/// The origin this suite's passkey provider collects its responses at.
const ORIGIN: &str = "https://passkeys.example.com";

/// The fixed text a credential of another relying party is refused with.
const RELYING_PARTY_MISMATCH_MESSAGE: &str =
    "Credential's relying party id does not match with the configured value";

/// The fixed text a `Credential` document this service can register no passkey
/// from is refused with.
const INVALID_CREDENTIAL_DATA_MESSAGE: &str = "Credential data is not valid";

/// One emulator with just this service mounted.
fn emulator() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.register_service(cognito_idp::EmulatedService::new(engine));
    router.set_request_authentication(false);
    router
}

/// Dispatch `operation` with `body` and return its status and JSON response body.
async fn dispatch(
    router: &MultiServiceRouter,
    operation: &str,
    body: &Value,
    signed: bool,
) -> (u16, Value) {
    let host = if signed { ENDPOINT_HOST } else { EMULATOR_HOST };
    let mut request = http::Request::builder()
        .method("POST")
        .uri("/")
        .header("host", host)
        .header("content-type", "application/x-amz-json-1.1")
        .header(
            "x-amz-target",
            format!("AWSCognitoIdentityProviderService.{operation}"),
        );
    if signed {
        request = request.header("authorization", AUTHORIZATION);
    }
    let response = router
        .dispatch(
            request
                .body(Bytes::from(body.to_string()))
                .expect("the request is well formed"),
        )
        .await;
    let status = response.status().as_u16();
    let payload = if response.body().is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(response.body()).unwrap_or_else(|error| {
            panic!(
                "{operation} answered a body that is not JSON ({error}): {:?}",
                String::from_utf8_lossy(response.body())
            )
        })
    };
    (status, payload)
}

/// Call the signed `operation`, requiring success, and return its response body.
async fn ok(router: &MultiServiceRouter, operation: &str, body: &Value) -> Value {
    let (status, payload) = dispatch(router, operation, body, true).await;
    assert_eq!(
        status, 200,
        "{operation} must succeed, got {status} with {payload}"
    );
    payload
}

/// The `__type` of an error body, which is the wire error code.
fn error_code(payload: &Value) -> &str {
    payload
        .get("__type")
        .and_then(Value::as_str)
        .unwrap_or("<no __type>")
}

/// The `message` of an error body.
fn error_message(payload: &Value) -> &str {
    payload
        .get("message")
        .and_then(Value::as_str)
        .unwrap_or("<no message>")
}

/// A pool offering passkeys under [`RELYING_PARTY`], with one signed-in user.
struct SignedIn {
    access_token: String,
}

/// Build the pool, the app client and the user named after `name`, and sign the
/// user in.
async fn signed_in(router: &MultiServiceRouter, name: &str) -> SignedIn {
    let created = ok(
        router,
        "CreateUserPool",
        &json!({
            "PoolName": format!("{name}-pool"),
            "Policies": {
                "SignInPolicy": { "AllowedFirstAuthFactors": ["PASSWORD", "WEB_AUTHN"] },
            },
        }),
    )
    .await;
    let user_pool_id = created["UserPool"]["Id"]
        .as_str()
        .unwrap_or_else(|| panic!("a minted pool id: {created}"))
        .to_string();
    ok(
        router,
        "SetUserPoolMfaConfig",
        &json!({
            "UserPoolId": &user_pool_id,
            "WebAuthnConfiguration": { "RelyingPartyId": RELYING_PARTY },
        }),
    )
    .await;
    let client = ok(
        router,
        "CreateUserPoolClient",
        &json!({
            "UserPoolId": &user_pool_id,
            "ClientName": format!("{name}-client"),
            "ExplicitAuthFlows": ["ALLOW_USER_PASSWORD_AUTH", "ALLOW_REFRESH_TOKEN_AUTH"],
        }),
    )
    .await;
    let client_id = client["UserPoolClient"]["ClientId"]
        .as_str()
        .unwrap_or_else(|| panic!("a minted client id: {client}"))
        .to_string();
    let username = format!("{name}-user");
    ok(
        router,
        "AdminCreateUser",
        &json!({ "UserPoolId": &user_pool_id, "Username": &username }),
    )
    .await;
    ok(
        router,
        "AdminSetUserPassword",
        &json!({
            "UserPoolId": &user_pool_id,
            "Username": &username,
            "Password": GOOD_PASSWORD,
            "Permanent": true,
        }),
    )
    .await;
    let (status, payload) = dispatch(
        router,
        "InitiateAuth",
        &json!({
            "ClientId": &client_id,
            "AuthFlow": "USER_PASSWORD_AUTH",
            "AuthParameters": { "USERNAME": &username, "PASSWORD": GOOD_PASSWORD },
        }),
        false,
    )
    .await;
    assert_eq!(
        status, 200,
        "signing the user in must succeed, got {status} with {payload}"
    );
    SignedIn {
        access_token: payload["AuthenticationResult"]["AccessToken"]
            .as_str()
            .unwrap_or_else(|| panic!("a completed sign-in issues an access token: {payload}"))
            .to_string(),
    }
}

/// Start a passkey registration for `token` and return the challenge its creation
/// options carry.
async fn start_challenge(router: &MultiServiceRouter, token: &str, case: &str) -> String {
    let (status, payload) = dispatch(
        router,
        "StartWebAuthnRegistration",
        &json!({ "AccessToken": token }),
        false,
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: starting the registration must succeed, got {status} with {payload}"
    );
    payload["CredentialCreationOptions"]["challenge"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: the options carry a challenge, got {payload}"))
        .to_string()
}

/// The credential ids `ListWebAuthnCredentials` reports for `token`.
async fn listed_credential_ids(router: &MultiServiceRouter, token: &str) -> Vec<String> {
    let (status, payload) = dispatch(
        router,
        "ListWebAuthnCredentials",
        &json!({ "AccessToken": token }),
        false,
    )
    .await;
    assert_eq!(
        status, 200,
        "listing the user's passkeys must succeed, got {status} with {payload}"
    );
    payload["Credentials"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .filter_map(|entry| entry["CredentialId"].as_str().map(str::to_string))
        .collect()
}

// ---------------------------------------------------------------------------
// The bytes an authenticator reports
// ---------------------------------------------------------------------------

/// The head of one CBOR data item: its major type and argument (RFC 8949 §3).
fn cbor_head(major: u8, argument: u64) -> Vec<u8> {
    let major = major << 5;
    match argument {
        0..=23 => vec![major | u8::try_from(argument).expect("below 24")],
        24..=0xff => vec![major | 24, u8::try_from(argument).expect("one byte")],
        0x100..=0xffff => {
            let mut head = vec![major | 25];
            head.extend_from_slice(&u16::try_from(argument).expect("two bytes").to_be_bytes());
            head
        }
        _ => {
            let mut head = vec![major | 26];
            head.extend_from_slice(&u32::try_from(argument).expect("four bytes").to_be_bytes());
            head
        }
    }
}

/// `value` as a CBOR integer: major type 0 for a non-negative one, 1 for a
/// negative one, whose argument is `-1 - value` (RFC 8949 §3.1).
fn cbor_int(value: i64) -> Vec<u8> {
    if value >= 0 {
        cbor_head(0, u64::try_from(value).expect("non-negative"))
    } else {
        cbor_head(1, u64::try_from(-1 - value).expect("non-negative"))
    }
}

/// `bytes` as a CBOR byte string (major type 2).
fn cbor_bytes(bytes: &[u8]) -> Vec<u8> {
    let mut item = cbor_head(2, bytes.len() as u64);
    item.extend_from_slice(bytes);
    item
}

/// `text` as a CBOR text string (major type 3).
fn cbor_text(text: &str) -> Vec<u8> {
    let mut item = cbor_head(3, text.len() as u64);
    item.extend_from_slice(text.as_bytes());
    item
}

/// `entries` as a CBOR map (major type 5), in the order given.
fn cbor_map(entries: Vec<(Vec<u8>, Vec<u8>)>) -> Vec<u8> {
    let mut item = cbor_head(5, entries.len() as u64);
    for (key, value) in entries {
        item.extend_from_slice(&key);
        item.extend_from_slice(&value);
    }
    item
}

/// The COSE_Key labels this suite writes (RFC 8152 §7.1 and §13, RFC 8230 §4).
const COSE_KTY: i64 = 1;
const COSE_ALG: i64 = 3;
const COSE_CRV_OR_MODULUS: i64 = -1;
const COSE_X_OR_EXPONENT: i64 = -2;
const COSE_Y: i64 = -3;

/// The key families a `kty` names: `EC2` (2) and `RSA` (3) are the two these
/// ceremonies' algorithms live in, `OKP` (1) is the one they do not.
const KTY_OKP: i64 = 1;
const KTY_EC2: i64 = 2;
const KTY_RSA: i64 = 3;

/// COSE curve identifiers: `P-256` (1), the curve ES256 is defined over, and
/// `P-384` (2), which it is not (RFC 8152 §13.1).
const CRV_P256: i64 = 1;
const CRV_P384: i64 = 2;

/// A COSE_Key of the `EC2` family on `curve`, stating `algorithm` when one is
/// given. The coordinates are 32 bytes each, the field element size of P-256
/// (SEC 1 §2.3.5).
fn ec2_key(curve: i64, algorithm: Option<i64>) -> Vec<u8> {
    let mut entries = vec![(cbor_int(COSE_KTY), cbor_int(KTY_EC2))];
    if let Some(algorithm) = algorithm {
        entries.push((cbor_int(COSE_ALG), cbor_int(algorithm)));
    }
    entries.push((cbor_int(COSE_CRV_OR_MODULUS), cbor_int(curve)));
    entries.push((cbor_int(COSE_X_OR_EXPONENT), cbor_bytes(&[0x11; 32])));
    entries.push((cbor_int(COSE_Y), cbor_bytes(&[0x22; 32])));
    cbor_map(entries)
}

/// A COSE_Key of the `RSA` family stating `algorithm`: the modulus and the public
/// exponent, as RFC 8230 §4 carries them.
fn rsa_key(algorithm: i64) -> Vec<u8> {
    cbor_map(vec![
        (cbor_int(COSE_KTY), cbor_int(KTY_RSA)),
        (cbor_int(COSE_ALG), cbor_int(algorithm)),
        (cbor_int(COSE_CRV_OR_MODULUS), cbor_bytes(&[0x33; 256])),
        (cbor_int(COSE_X_OR_EXPONENT), cbor_bytes(&[0x01, 0x00, 0x01])),
    ])
}

/// A COSE_Key of the `OKP` family stating `algorithm`: the family Edwards-curve
/// keys live in, which these ceremonies ask for none of.
fn okp_key(algorithm: i64) -> Vec<u8> {
    cbor_map(vec![
        (cbor_int(COSE_KTY), cbor_int(KTY_OKP)),
        (cbor_int(COSE_ALG), cbor_int(algorithm)),
        (cbor_int(COSE_CRV_OR_MODULUS), cbor_int(6)),
        (cbor_int(COSE_X_OR_EXPONENT), cbor_bytes(&[0x44; 32])),
    ])
}

/// The SHA-256 of `relying_party_id`, which is the `rpIdHash` an authenticator
/// reports for a credential it minted for that relying party (W3C Web
/// Authentication Level 2 §6.1).
fn relying_party_id_hash(relying_party_id: &str) -> [u8; 32] {
    use sha2::Digest as _;
    sha2::Sha256::digest(relying_party_id.as_bytes()).into()
}

/// Authenticator data reporting `relying_party_id` and ATTESTING the credential
/// `credential_id` with the public key `cose_key`: the relying party's hash, the
/// flags with the attested-credential-data bit set, the signature counter, the
/// AAGUID, and the credential id with its length (W3C Web Authentication Level 2
/// §6.1 and §6.5.1).
fn attested_authenticator_data(
    relying_party_id: &str,
    credential_id: &[u8],
    cose_key: &[u8],
) -> Vec<u8> {
    let mut data = relying_party_id_hash(relying_party_id).to_vec();
    // UP (bit 0, the user was present), UV (bit 2, verified) and AT (bit 6, the
    // data carries attested credential data).
    data.push(0b0100_0101);
    data.extend_from_slice(&0u32.to_be_bytes());
    data.extend_from_slice(&[0u8; 16]);
    data.extend_from_slice(
        &u16::try_from(credential_id.len())
            .expect("a short credential id")
            .to_be_bytes(),
    );
    data.extend_from_slice(credential_id);
    data.extend_from_slice(cose_key);
    data
}

/// An `attestationObject` of attestation format `none` carrying
/// `authenticator_data` (W3C Web Authentication Level 2 §6.5), base64url as the
/// JSON form carries it.
fn attestation_object(authenticator_data: &[u8]) -> String {
    state::base64_url(&cbor_map(vec![
        (cbor_text("fmt"), cbor_text("none")),
        (cbor_text("attStmt"), cbor_map(Vec::new())),
        (cbor_text("authData"), cbor_bytes(authenticator_data)),
    ]))
}

/// A `RegistrationResponseJSON` for `credential_id` answering `challenge`, whose
/// attestation object carries `authenticator_data`.
fn credential_document(
    credential_id: &str,
    challenge: &str,
    authenticator_data: &[u8],
) -> Value {
    json!({
        "type": "public-key",
        "id": credential_id,
        "rawId": credential_id,
        "authenticatorAttachment": "platform",
        "response": {
            "clientDataJSON": state::base64_url(
                json!({ "type": "webauthn.create", "challenge": challenge, "origin": ORIGIN })
                    .to_string()
                    .as_bytes(),
            ),
            "attestationObject": attestation_object(authenticator_data),
        },
    })
}

/// One row: the COSE_Key an authenticator attested, and whether the registration
/// it belongs to may be completed.
struct AlgorithmRow {
    case: &'static str,
    key: fn() -> Vec<u8>,
    registrable: bool,
}

/// The table. The two algorithms the creation options ask for are ES256 (`-7`)
/// and RS256 (`-257`); the ones they do not are ES384 (`-35`), PS256 (`-37`) and
/// EdDSA (`-8`), each a COSE algorithm identifier of the IANA "COSE Algorithms"
/// registry.
const ALGORITHM_ROWS: &[AlgorithmRow] = &[
    AlgorithmRow {
        case: "an ES256 key, the first algorithm the options ask for",
        key: || ec2_key(CRV_P256, Some(-7)),
        registrable: true,
    },
    AlgorithmRow {
        case: "an RS256 key, the second algorithm the options ask for",
        key: || rsa_key(-257),
        registrable: true,
    },
    AlgorithmRow {
        case: "an elliptic-curve key stating no algorithm at all",
        key: || ec2_key(CRV_P256, None),
        registrable: true,
    },
    AlgorithmRow {
        case: "an ES384 key, an algorithm the options never asked for",
        key: || ec2_key(CRV_P384, Some(-35)),
        registrable: false,
    },
    AlgorithmRow {
        case: "an EdDSA key on the P-256 curve",
        key: || ec2_key(CRV_P256, Some(-8)),
        registrable: false,
    },
    AlgorithmRow {
        case: "a PS256 key, an RSA algorithm the options never asked for",
        key: || rsa_key(-37),
        registrable: false,
    },
    AlgorithmRow {
        case: "an Edwards-curve key, a family the options never asked for",
        key: || okp_key(-8),
        registrable: false,
    },
];

/// RULE: a registration response may only register a credential minted under one
/// of the algorithms the pool's creation options asked for; any other algorithm is
/// refused as the credential data it is and registers no passkey.
#[tokio::test]
async fn a_passkey_minted_under_an_algorithm_the_options_did_not_ask_for_registers_nothing() {
    let router = emulator();
    let signed_in = signed_in(&router, "algorithms").await;

    for (index, row) in ALGORITHM_ROWS.iter().enumerate() {
        let case = row.case;
        let credential_id = state::base64_url(&[u8::try_from(index).expect("a small index"); 20]);
        let challenge = start_challenge(&router, &signed_in.access_token, case).await;
        let document = credential_document(
            &credential_id,
            &challenge,
            &attested_authenticator_data(RELYING_PARTY, &[index as u8; 20], &(row.key)()),
        );
        let (status, payload) = dispatch(
            &router,
            "CompleteWebAuthnRegistration",
            &json!({ "AccessToken": &signed_in.access_token, "Credential": document }),
            false,
        )
        .await;

        let registered = listed_credential_ids(&router, &signed_in.access_token).await;
        if row.registrable {
            assert_eq!(
                status, 200,
                "case {case:?}: the algorithm the options asked for must register, got {status} \
                 with {payload}"
            );
            assert!(
                registered.contains(&credential_id),
                "case {case:?}: the registered passkey must be listed, got {registered:?}"
            );
            continue;
        }
        assert_eq!(
            (status, error_code(&payload), error_message(&payload)),
            (
                400,
                "InvalidParameterException",
                INVALID_CREDENTIAL_DATA_MESSAGE
            ),
            "case {case:?}: expected the invalid-credential refusal, got {status} with {payload}"
        );
        assert!(
            !registered.contains(&credential_id),
            "case {case:?}: a refused registration stores no passkey, got {registered:?}"
        );
    }
}

/// RULE: a credential whose `rpIdHash` is another relying party's is refused with
/// the fixed text of `WebAuthnRelyingPartyMismatchException`, which names neither
/// the relying party the pool is configured with nor the one the credential
/// reports.
#[tokio::test]
async fn a_credential_of_another_relying_party_is_refused_with_the_classes_own_sentence() {
    let router = emulator();
    let signed_in = signed_in(&router, "rp-wording").await;

    // The rows differ along the relying party the credential reports: a sibling
    // of the pool's, its parent domain and an unrelated one — none of which
    // changes the sentence.
    for (index, foreign) in ["other.example.com", "example.com", "example.org"]
        .into_iter()
        .enumerate()
    {
        let case = format!("a credential minted for {foreign}");
        let credential_id = state::base64_url(&[0xA0 | u8::try_from(index).expect("small"); 20]);
        let challenge = start_challenge(&router, &signed_in.access_token, &case).await;
        let document = credential_document(
            &credential_id,
            &challenge,
            &attested_authenticator_data(foreign, &[0xA0; 20], &ec2_key(CRV_P256, Some(-7))),
        );
        let (status, payload) = dispatch(
            &router,
            "CompleteWebAuthnRegistration",
            &json!({ "AccessToken": &signed_in.access_token, "Credential": document }),
            false,
        )
        .await;
        assert_eq!(
            (
                status,
                error_code(&payload),
                error_message(&payload)
            ),
            (
                400,
                "WebAuthnRelyingPartyMismatchException",
                RELYING_PARTY_MISMATCH_MESSAGE
            ),
            "case {case:?}: expected the relying-party refusal, got {status} with {payload}"
        );
        let registered = listed_credential_ids(&router, &signed_in.access_token).await;
        assert!(
            !registered.contains(&credential_id),
            "case {case:?}: a refused registration stores no passkey, got {registered:?}"
        );
    }
}
