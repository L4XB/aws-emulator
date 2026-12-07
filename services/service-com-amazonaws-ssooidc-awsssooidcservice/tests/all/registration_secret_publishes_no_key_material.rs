// SPDX-License-Identifier: CC0-1.0

//! What a registration response publishes BESIDE the credential, and what one whole
//! credential means when the caller presents it again.
//!
//! RULE: a registration is answered with ONE credential and with nothing of the key
//! material this service holds — the only structure a `clientSecret` carries is the single
//! trailing base64url protected header the service's own model records for a
//! `RegisterClient`-issued secret, whose members are exactly `kid` and `alg` with the `alg`
//! the keyed MAC that secret is authenticated with and never the algorithm an identity
//! token of this service is signed under; no other member of the response carries encoded
//! structure at all; and the whole reported string is the credential, so no part of it —
//! the material without the header, the header without the material, the value short of a
//! character at either end — authenticates on its own.
//!
//! The form itself is the one this service's own model carries: the `CreateToken` examples
//! of `com-amazonaws-ssooidc-awsssooidcservice.json`
//! (`smithy_query(query="operation",operation="CreateToken")`, `smithy.api#examples`) hold
//! a `RegisterClient`-issued pair whose `clientSecret` is secret material followed by the
//! base64url of a `{"kid":…,"alg":…}` header, and `ClientSecret` is a bare `@sensitive`
//! string with no `@length` and no `@pattern`
//! (`smithy_query(query="shape",shape="ClientSecret")`). So what the suites beside this one
//! pin is that FORM (`registration_credential_form.rs`), the recorded header template byte
//! for byte (`registration_secret_recorded_tail.rs`) and the binding of the pair to its
//! registration (`client_secret_binding.rs`). What is pinned HERE is the BOUND on what that
//! form publishes — two header members and no key material, nothing encoded anywhere else
//! in the response, and no key of the token signer named — together with the one thing a
//! holder of such a value has to be able to rely on: that the string it stores whole is the
//! credential and a shortened copy of it is not.
//!
//! Every case drives the service through the router the production emulator serves, using
//! the harness the device-flow suite beside this file builds.

use std::collections::BTreeSet;

use serde_json::{json, Value};

use service_com_amazonaws_ssooidc_awsssooidcservice as ssooidc;
use service_common::jwt::decode_base64url;
use ssooidc::state::{
    client_secret_protected_header, CLIENT_SECRET_ALGORITHM, GRANT_TYPE_DEVICE_CODE,
    GRANT_TYPE_REFRESH_TOKEN, ID_TOKEN_SIGNING_ALGORITHM,
};

use crate::device_authorization_flow::{assert_failure, start_url, text, Emulator};

/// The members the protected header of a client secret carries, and the only members it
/// may carry: the two the recorded header of such a secret names — the `kid` and the `alg`
/// of `{"kid":"key-1564028099","alg":"HS384"}`, read off the `clientSecret` of the model's
/// own `CreateToken` example. Anything else — a JWK's `kty`/`crv`/`x`/`y`/`n`/`e`, let alone
/// its private `k`/`d` — would be key material leaving this process.
const HEADER_MEMBERS: [&str; 2] = ["kid", "alg"];

/// The fixed `error_description` of an `invalid_client` refusal whose `clientSecret` is no
/// usable secret of the registration its `clientId` names.
const INVALID_CLIENT_SECRET_TEXT: &str = "Invalid client secret provided";

/// The Regions the table spans: a request's Region is the one its SigV4 credential scope
/// names, and nothing the response publishes may vary with it.
const REGIONS: [&str; 2] = ["us-east-1", "ap-southeast-2"];

/// The registration metadata the table spans beside the Region: the required members alone,
/// a registration naming grants and a scope, a name far longer than any other row's, and a
/// name outside ASCII — `ClientName` is a plain string the model puts no length or pattern
/// constraint on, so none of it may reach what the response publishes.
fn registrations() -> Vec<(&'static str, Value)> {
    vec![
        (
            "only the required members",
            json!({"clientName": "aws-cli", "clientType": "public"}),
        ),
        (
            "two grants and a scope",
            json!({
                "clientName": "device-and-refresh",
                "clientType": "public",
                "grantTypes": [GRANT_TYPE_DEVICE_CODE, GRANT_TYPE_REFRESH_TOKEN],
                "scopes": ["sso:account:access"],
            }),
        ),
        (
            "a name longer than any other row's",
            json!({"clientName": "n".repeat(400), "clientType": "public"}),
        ),
        (
            "a name outside ASCII",
            json!({"clientName": "клиент-アプリ-ø", "clientType": "public"}),
        ),
    ]
}

/// Every suffix of `value` that base64url-decodes to a JSON OBJECT CARRYING A MEMBER, with
/// the width of the suffix it was found at. That is the family the defect class lives in: an
/// encoded header appended to a value IS such a suffix, so a value publishing no structure
/// has none. An object carrying no member publishes nothing and is not one: three random
/// base64url characters of any value this service hands out decode to `{}` now and again,
/// which is a property of the alphabet rather than of what the response states.
fn encoded_objects_in_suffixes(value: &str) -> Vec<(usize, Value)> {
    (0..value.len())
        .filter_map(|at| {
            let suffix = value.get(at..)?;
            let decoded = decode_base64url(suffix)?;
            let object = ::serde_json::from_slice::<Value>(&decoded)
                .ok()
                .filter(|value| value.as_object().is_some_and(|object| !object.is_empty()))?;
            Some((suffix.len(), object))
        })
        .collect()
}

/// The trailing protected header of `client_secret` and the material ahead of it, located
/// by DECODING rather than by any width this suite writes out: the shortest suffix of the
/// value that decodes to a JSON object.
fn split_at_header(case: &str, client_secret: &str) -> (String, String, Value) {
    let (width, header) = encoded_objects_in_suffixes(client_secret)
        .into_iter()
        .min_by_key(|(width, _)| *width)
        .unwrap_or_else(|| {
            panic!("case {case:?}: no suffix of the clientSecret decodes to a protected header")
        });
    let split = client_secret.len() - width;
    (
        client_secret[..split].to_string(),
        client_secret[split..].to_string(),
        header,
    )
}

/// Register `body` in `region` and report the 200's body.
async fn register(emulator: &Emulator, case: &str, region: &str, body: &Value) -> Value {
    let (status, response) = emulator.post("/client/register", region, body).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200, got {status} with {response}"
    );
    response
}

/// Present `client_id`/`client_secret` to the one operation that does nothing but
/// authenticate the pair before it acts, and report the status and body.
async fn authenticate(
    emulator: &Emulator,
    region: &str,
    client_id: &str,
    client_secret: &str,
) -> (u16, Value) {
    emulator
        .post(
            "/device_authorization",
            region,
            &json!({
                "clientId": client_id,
                "clientSecret": client_secret,
                "startUrl": start_url(),
            }),
        )
        .await
}

/// RULE (above): the protected header a secret carries names the key the secret was
/// authenticated under and the MAC that authenticated it, and NOTHING else — exactly the
/// two recorded members, an `alg` that is the keyed MAC and not the algorithm this service
/// signs identity tokens under, and no key material of any kind; and no other member of the
/// response carries encoded structure at all.
#[tokio::test]
async fn a_registration_publishes_two_header_members_and_no_key_material() {
    let emulator = Emulator::new();

    for region in REGIONS {
        for (metadata, body) in registrations() {
            let case = format!("{region} with {metadata}");
            let response = register(&emulator, &case, region, &body).await;
            let client_secret = text(&response, "clientSecret");
            let (material, tail, header) = split_at_header(&case, &client_secret);

            // The service's own reader of the form reads the same header the suffix search
            // found, so this suite keeps no second idea of where that header starts.
            assert_eq!(
                client_secret_protected_header(&client_secret).as_ref(),
                Some(&header),
                "case {case:?}: the service's reader and the suffix search disagree about the \
                 protected header of {client_secret:?}"
            );
            assert!(
                !material.is_empty(),
                "case {case:?}: the clientSecret carries no material ahead of its header: \
                 {client_secret:?}"
            );

            let members: BTreeSet<&str> = header
                .as_object()
                .unwrap_or_else(|| panic!("case {case:?}: the header is no object: {header}"))
                .keys()
                .map(String::as_str)
                .collect();
            assert_eq!(
                members,
                HEADER_MEMBERS.into_iter().collect::<BTreeSet<&str>>(),
                "case {case:?}: expected a protected header of exactly {HEADER_MEMBERS:?}, got \
                 {header}"
            );
            assert_eq!(
                header["alg"].as_str(),
                Some(CLIENT_SECRET_ALGORITHM),
                "case {case:?}: expected the keyed MAC the secret is authenticated with, got \
                 {header}"
            );
            // The key a secret names is the one this service authenticates SECRETS under.
            // The key it SIGNS identity tokens with is another key of another algorithm, and
            // a registration publishes nothing of it.
            assert_ne!(
                header["alg"].as_str(),
                Some(ID_TOKEN_SIGNING_ALGORITHM),
                "case {case:?}: the registration names the algorithm identity tokens are signed \
                 under: {header}"
            );
            assert!(
                !client_secret.contains(ID_TOKEN_SIGNING_ALGORITHM),
                "case {case:?}: the clientSecret carries the identity-token signing algorithm: \
                 {client_secret:?}"
            );

            // Every string the response carries, the secret included: that one header is
            // the ONE encoded object a registration publishes, and the secret carries no
            // second one. A longer suffix of the secret decoding to the SAME object is the
            // same header read across a whitespace byte of material, not a second one.
            for (member, value) in response
                .as_object()
                .unwrap_or_else(|| panic!("case {case:?}: the response is no object: {response}"))
                .iter()
                .filter_map(|(member, value)| value.as_str().map(|value| (member, value)))
            {
                let encoded = encoded_objects_in_suffixes(value);
                if member == "clientSecret" {
                    assert_eq!(
                        encoded.iter().map(|(width, _)| *width).min(),
                        Some(tail.len()),
                        "case {case:?}: expected the header at the tail of the clientSecret, got \
                         {encoded:?}"
                    );
                    for (width, object) in &encoded {
                        assert_eq!(
                            object, &header,
                            "case {case:?}: the clientSecret publishes a second encoded object in \
                             its last {width} characters: {value:?}"
                        );
                    }
                } else {
                    assert!(
                        encoded.is_empty(),
                        "case {case:?}: `{member}` publishes encoded structure {encoded:?}: \
                         {value:?}"
                    );
                }
            }
        }
    }
}

/// RULE (above): the whole reported string is the credential — it authenticates, and no
/// part of it does: not the material without its header, not the header without its
/// material, not the value short of a character at either end. Refusing a part leaves the
/// registration's own credential untouched.
#[tokio::test]
async fn no_part_of_a_registration_secret_authenticates_on_its_own() {
    let emulator = Emulator::new();

    for region in REGIONS {
        for (metadata, body) in registrations() {
            let case = format!("{region} with {metadata}");
            let response = register(&emulator, &case, region, &body).await;
            let client_id = text(&response, "clientId");
            let client_secret = text(&response, "clientSecret");
            let (material, tail, _) = split_at_header(&case, &client_secret);

            // The value as reported is the credential.
            let (status, started) =
                authenticate(&emulator, region, &client_id, &client_secret).await;
            assert_eq!(
                status, 200,
                "case {case:?}: the reported clientSecret was refused: {started}"
            );

            // A part of it is not. The parts span the ways a holder could shorten the
            // value: at the seam the form has, and by one character at either end.
            let parts: Vec<(&str, String)> = vec![
                ("the material without its header", material.clone()),
                ("the header without its material", tail.clone()),
                (
                    "the value short of its last character",
                    client_secret[..client_secret.len() - 1].to_string(),
                ),
                (
                    "the value short of its first character",
                    client_secret[1..].to_string(),
                ),
            ];
            for (which, part) in parts {
                assert_ne!(
                    part, client_secret,
                    "case {case:?}: {which} is the whole value, so the case asserts nothing"
                );
                let (status, refused) = authenticate(&emulator, region, &client_id, &part).await;
                assert_failure(
                    &format!("{case}: {which}"),
                    status,
                    &refused,
                    401,
                    "InvalidClientException",
                    "invalid_client",
                );
                assert_eq!(
                    refused["error_description"].as_str(),
                    Some(INVALID_CLIENT_SECRET_TEXT),
                    "case {case:?}: {which}: expected the fixed text for a secret of no \
                     registration, got {refused}"
                );
            }

            // And the credential is still the registration's own afterwards.
            let (status, accepted) =
                authenticate(&emulator, region, &client_id, &client_secret).await;
            assert_eq!(
                status, 200,
                "case {case:?}: the reported clientSecret was refused after its parts were: \
                 {accepted}"
            );
            assert_eq!(
                emulator
                    .state()
                    .lock()
                    .clients
                    .get(&client_id)
                    .map(|client| client.client_secret.clone())
                    .as_deref(),
                Some(client_secret.as_str()),
                "case {case:?}: presenting a part of the secret changed the stored credential"
            );
        }
    }
}
