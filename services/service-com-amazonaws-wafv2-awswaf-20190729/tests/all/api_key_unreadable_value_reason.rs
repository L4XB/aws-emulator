// SPDX-License-Identifier: CC0-1.0

//! WHICH sentence a value that is no API key of this service draws, end to end over the
//! wire.
//!
//! An API key is a value a client COPIES — "the generated, encrypted API key. You can copy
//! this for use in your JavaScript CAPTCHA integration" — and hands back to the service, so
//! every operation that takes one (`GetDecryptedAPIKey`, `DeleteAPIKey`) has to say what is
//! wrong with a value it will not accept. The model gives the refusal three members
//! (`smithy_query(query="shape",shape="WAFInvalidParameterException")`: `Field`, `Parameter`
//! and `Reason`) and `ParameterExceptionField` declares no value naming an API key
//! (`smithy_query(query="shape",shape="ParameterExceptionField")`), so the value goes in
//! `Parameter`, the field is left out — which the message renders as `field: null` — and the
//! `Reason` says which STEP the value failed at.
//!
//! The RULE asserted here is that split, as WAF words each step:
//!
//! * a value whose WIDTH is not one a key is rendered at is a parameter whose text WAF
//!   cannot read in the form that parameter takes — "The parameter contains formatting that
//!   is not valid." A key's widths are the ones the service MINTS a key at, so a value the
//!   model's own `APIKey` bounds admit (up to 2048 characters) is still not a key's width
//!   when no definition seals that wide;
//! * a value of a width a key IS rendered at, which this service did not seal — a value
//!   nothing was ever minted for, and a minted key whose sealed bytes were altered — is a
//!   value WAF read and did not accept: "Your request in not valid.", WAF's own grammatical
//!   slip included.
//!
//! Both suites assert that over a TABLE spanning the class: each published bound of a key's
//! envelope (the narrowest and the widest) and one byte past each of them, a value at
//! `APIKey`'s own length ceiling, a minted key with one character altered, and values that
//! are no base64 rendering at all — driven through BOTH operations that take a key, because
//! the step a value fails at is a property of the value and not of the call.

use serde_json::{json, Value};
use service_com_amazonaws_wafv2_awswaf_20190729::state::{
    is_api_key_shaped, MAX_API_KEY_ENVELOPE_LEN, MIN_API_KEY_ENVELOPE_LEN, SCOPE_CLOUDFRONT,
    SCOPE_REGIONAL,
};

use crate::parameter_validation::error_message;
use crate::web_acl_lifecycle::Waf;

/// The operations that take an API key value.
const KEY_OPERATIONS: [&str; 2] = ["GetDecryptedAPIKey", "DeleteAPIKey"];

/// The bounds `APIKey` allows (`smithy_query(query="shape",shape="APIKey")` →
/// `length 1..2048`, `pattern \S`).
const MAX_API_KEY_LENGTH: usize = 2048;

/// The `ErrorReason` WAF carries for a parameter whose text is not in the form that
/// parameter has to take, spelled out here rather than imported so this suite pins the
/// sentence and not merely its reuse.
const FORMAT_NOT_VALID: &str = "The parameter contains formatting that is not valid.";

/// The `ErrorReason` WAF carries for a value it read and did not accept. See
/// [`FORMAT_NOT_VALID`]; the grammatical slip is WAF's own.
const NOT_VALID: &str = "Your request in not valid.";

/// An envelope of `bytes` zero bytes, rendered the way a key is published (RFC 4648
/// section 4, the standard base64 alphabet, unpadded): a value of a key's own rendering
/// that nothing sealed.
fn envelope_of(bytes: usize) -> String {
    use base64::Engine as _;

    base64::engine::general_purpose::STANDARD_NO_PAD.encode(vec![0_u8; bytes])
}

/// `api_key` with its middle character replaced by another of the same alphabet: the same
/// width and the same rendering, carrying sealed bytes this service did not write.
fn with_an_altered_byte(api_key: &str) -> String {
    let middle = api_key.len() / 2;
    api_key
        .chars()
        .enumerate()
        .map(|(index, character)| {
            if index != middle {
                return character;
            }
            if character == 'A' {
                'B'
            } else {
                'A'
            }
        })
        .collect()
}

/// One key this service minted, so the table's altered row alters a real key.
async fn minted_key(waf: &Waf) -> String {
    let minted: Value = waf
        .ok(
            "CreateAPIKey",
            json!({ "Scope": SCOPE_REGIONAL, "TokenDomains": ["altered.example.com"] }),
        )
        .await;
    minted["APIKey"]
        .as_str()
        .unwrap_or_else(|| panic!("the mint must answer an APIKey, got {minted}"))
        .to_string()
}

/// The table: one row per value, with the sentence its step draws.
async fn rows(waf: &Waf) -> Vec<(String, String, &'static str)> {
    let minted = minted_key(waf).await;
    vec![
        // The published bounds of a key's envelope: at each of them the value has a key's
        // own width, so it is read as an envelope and fails the authentication.
        (
            "an envelope at the narrowest width a key is rendered at".to_string(),
            envelope_of(MIN_API_KEY_ENVELOPE_LEN),
            NOT_VALID,
        ),
        (
            "an envelope at the widest width a key is rendered at".to_string(),
            envelope_of(MAX_API_KEY_ENVELOPE_LEN),
            NOT_VALID,
        ),
        (
            "an envelope between the two widths".to_string(),
            envelope_of((MIN_API_KEY_ENVELOPE_LEN + MAX_API_KEY_ENVELOPE_LEN) / 2),
            NOT_VALID,
        ),
        (
            "a minted key with one character altered".to_string(),
            with_an_altered_byte(&minted),
            NOT_VALID,
        ),
        // One byte past each bound: no key is rendered that wide or that narrow, so the
        // value is not an envelope WAF reads at all.
        (
            "one byte narrower than the narrowest envelope".to_string(),
            envelope_of(MIN_API_KEY_ENVELOPE_LEN - 1),
            FORMAT_NOT_VALID,
        ),
        (
            "one byte wider than the widest envelope".to_string(),
            envelope_of(MAX_API_KEY_ENVELOPE_LEN + 1),
            FORMAT_NOT_VALID,
        ),
        (
            "well past the widest envelope, inside APIKey's own ceiling".to_string(),
            envelope_of(MAX_API_KEY_ENVELOPE_LEN + 200),
            FORMAT_NOT_VALID,
        ),
        // A value the model's own `APIKey` bounds admit, at its very ceiling: inside what
        // the member allows, and still no width a key is rendered at.
        (
            "a value at APIKey's own length ceiling".to_string(),
            "k".repeat(MAX_API_KEY_LENGTH),
            FORMAT_NOT_VALID,
        ),
        (
            "a value one character inside APIKey's own length ceiling".to_string(),
            "k".repeat(MAX_API_KEY_LENGTH - 1),
            FORMAT_NOT_VALID,
        ),
        // And values that are no rendering of an envelope at all.
        (
            "a single character".to_string(),
            "k".to_string(),
            FORMAT_NOT_VALID,
        ),
        (
            "a value rendered over the URL-safe alphabet rather than the published one"
                .to_string(),
            crate::api_key_minting::url_safe_rendered_value(),
            FORMAT_NOT_VALID,
        ),
    ]
}

/// RULE: the sentence a refusal carries says which STEP the value failed at — its width is
/// not a key's, or it is a key's width and the service did not seal it — and the refusal
/// names the rejected value, no field and that sentence.
#[tokio::test]
async fn a_value_that_is_no_key_is_refused_by_the_step_it_fails_at() {
    let waf = Waf::new();
    for (case, value, reason) in rows(&waf).await {
        // The two sentences belong to the two steps: a value of a key's own width is read
        // as an envelope, and every other value is not.
        assert_eq!(
            is_api_key_shaped(&value),
            reason == NOT_VALID,
            "case {case:?}: the authentication sentence belongs to a value of a key's own \
             width and the format sentence to every other, got {value:.32?}"
        );
        for operation in KEY_OPERATIONS {
            for scope in [SCOPE_REGIONAL, SCOPE_CLOUDFRONT] {
                let case = format!("{case}, {operation} in {scope}");
                let body = waf
                    .refused(
                        operation,
                        json!({ "Scope": scope, "APIKey": value }),
                        "WAFInvalidParameterException",
                        &case,
                    )
                    .await;
                assert_eq!(
                    (
                        body["Parameter"].as_str(),
                        body["Field"].as_str(),
                        body["Reason"].as_str()
                    ),
                    (Some(value.as_str()), None, Some(reason)),
                    "case {case:?}: the refusal must name the rejected value, no field and \
                     the sentence of the step it failed at, got {body}"
                );
                assert_eq!(
                    error_message(&body),
                    format!("Error reason: {reason}, field: null, parameter: {value}"),
                    "case {case:?}: the refusal must read the way WAF words it, got {body}"
                );
                assert!(
                    body["TokenDomains"].is_null(),
                    "case {case:?}: a refusal must carry no decrypted key, got {body}"
                );
            }
        }
    }
}

/// RULE, on the other side of the same split: a key this service DID seal is read, and the
/// altered copy of it is refused while the key itself keeps decrypting — so the refusal is
/// about the value handed over and nothing about the key it was copied from.
#[tokio::test]
async fn altering_a_minted_key_refuses_the_copy_and_not_the_key() {
    let waf = Waf::new();
    let minted = minted_key(&waf).await;
    let altered = with_an_altered_byte(&minted);
    assert_ne!(
        altered, minted,
        "the altered copy must differ from the key it was copied from"
    );
    assert_eq!(
        altered.len(),
        minted.len(),
        "the altered copy must keep the key's own width, got {altered:?}"
    );

    let body = waf
        .refused(
            "GetDecryptedAPIKey",
            json!({ "Scope": SCOPE_REGIONAL, "APIKey": altered }),
            "WAFInvalidParameterException",
            "the altered copy",
        )
        .await;
    assert_eq!(
        body["Reason"].as_str(),
        Some(NOT_VALID),
        "an envelope WAF reads and cannot authenticate is the value it read and did not \
         accept, got {body}"
    );

    let decrypted = waf
        .ok(
            "GetDecryptedAPIKey",
            json!({ "Scope": SCOPE_REGIONAL, "APIKey": minted }),
        )
        .await;
    assert_eq!(
        decrypted["TokenDomains"],
        json!(["altered.example.com"]),
        "the key itself must keep decrypting to the domains it was defined with, got \
         {decrypted}"
    );
}
