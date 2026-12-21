// SPDX-License-Identifier: CC0-1.0

//! The ENCODING a published `APIKey` value is handed out in, end to end over the wire.
//!
//! `CreateAPIKey` answers "the generated, encrypted API key. You can copy this for use in
//! your JavaScript CAPTCHA integration"
//! (`smithy_query(query="doc",shape="APIKeySummary",member="APIKey")`), and the member
//! itself fixes only `length 1..2048` and `pattern \S`
//! (`smithy_query(query="shape",shape="APIKey")`). So the encoding is recorded behaviour,
//! and the RULE asserted here is the one the recording shows: the key is published as ONE
//! opaque token over base64's STANDARD alphabet (`A-Za-z0-9+/`), carrying no prefix of this
//! service's own and no character of the URL-safe alphabet (`-`, `_`) that WAF does not
//! publish a key in.
//!
//! Two halves of one rule, and the second is what makes it a rule rather than a spelling:
//!
//! * the published alphabet is what every operation that ACCEPTS a key READS, so a key
//!   travels back to `GetDecryptedAPIKey` and `DeleteAPIKey` exactly as it was published;
//! * a value RECODED out of that alphabet is therefore no key at all — recoding a key this
//!   service really minted into base64url leaves a value of the same bytes and the same
//!   width that the service refuses, which is what says the published alphabet is read and
//!   not merely written.
//!
//! The sibling suite `crate::api_key_token_form` asserts the value's own form and that it
//! decrypts back to its definition, and `crate::api_key_envelope_width` the arithmetic of
//! its width; this suite asserts the published ALPHABET over a TABLE spanning what the
//! encoding generalises over: the scope the key lives in, how many token domains the
//! definition names (one to the documented maximum of five) and how long they are (the
//! shortest `TokenDomain` allows and the longest one key's data carries), since the bytes a
//! key renders — and so the characters its rendering lands on — follow the definition it
//! encodes.

use serde_json::{json, Value};
use service_com_amazonaws_wafv2_awswaf_20190729::state::{
    api_key_data_bytes, MAX_API_KEY_DATA_BYTES, MAX_TOKEN_DOMAINS_PER_API_KEY, SCOPE_CLOUDFRONT,
    SCOPE_REGIONAL,
};

use crate::web_acl_lifecycle::Waf;

/// The longest value `TokenDomain` allows
/// (`smithy_query(query="shape",shape="TokenDomain")` → `length 1..253`, pattern
/// `^[\w\.\-/]+$`).
const MAX_TOKEN_DOMAIN_LENGTH: usize = 253;

/// The longest a SINGLE token domain can be and still be a whole key's definition: one
/// key's data bound (`MAX_API_KEY_DATA_BYTES`) less the record's own fixed fields, which is
/// narrower than [`MAX_TOKEN_DOMAIN_LENGTH`] — a key carries only as much data as its
/// sealing seals — so the narrower of the two is what a single domain is minted up to.
fn widest_single_domain() -> usize {
    (MAX_API_KEY_DATA_BYTES - api_key_data_bytes(&[])).min(MAX_TOKEN_DOMAIN_LENGTH)
}

/// The two characters base64's standard alphabet carries beyond the alphanumerics
/// (RFC 4648 section 4).
const STANDARD_ONLY_CHARACTERS: [char; 2] = ['+', '/'];

/// The two characters the URL-safe alphabet writes in their place, and the padding
/// character neither a published key nor its reader carries (RFC 4648 section 5).
const URL_SAFE_SUBSTITUTES: [char; 2] = ['-', '_'];

/// See [`URL_SAFE_SUBSTITUTES`].
const BASE64_PAD: char = '=';

/// The `ErrorReason` WAF carries for a parameter whose text is not in the form that
/// parameter has to take, as recorded. Spelled out here rather than imported, so the suite
/// pins the sentence and not merely its reuse.
const KEY_FORMAT_REASON: &str = "The parameter contains formatting that is not valid.";

/// One definition a key is minted over.
struct Definition {
    /// What the row is called in an assertion.
    case: String,
    /// The scope the key lives in.
    scope: &'static str,
    /// The token domains it is defined over.
    domains: Vec<String>,
}

/// A token domain of exactly `width` characters within `TokenDomain`'s own pattern,
/// distinct per `label` so two rows are two definitions.
fn domain_of_width(label: &str, width: usize) -> String {
    let mut domain = format!("e{label}{width}");
    domain.truncate(width);
    format!("{domain}{}", "x".repeat(width.saturating_sub(domain.len())))
}

/// The table: both scopes, and in each the ways a definition can differ — one domain, the
/// documented maximum of five, the shortest domain the model allows and the longest.
fn definitions() -> Vec<Definition> {
    let mut rows = Vec::new();
    for scope in [SCOPE_REGIONAL, SCOPE_CLOUDFRONT] {
        rows.push(Definition {
            case: format!("one domain, {scope}"),
            scope,
            domains: vec!["example.com".to_string()],
        });
        rows.push(Definition {
            case: format!("the shortest domain the model allows, {scope}"),
            scope,
            domains: vec!["a".to_string()],
        });
        rows.push(Definition {
            case: format!("the longest domain one key's data carries, {scope}"),
            scope,
            domains: vec![format!(
                "{}.example.com",
                "d".repeat(widest_single_domain() - ".example.com".len())
            )],
        });
        rows.push(Definition {
            case: format!("a domain of a middling width, {scope}"),
            scope,
            domains: vec![domain_of_width("mid", widest_single_domain() / 2)],
        });
        rows.push(Definition {
            case: format!("the documented maximum of domains, {scope}"),
            scope,
            domains: (0..MAX_TOKEN_DOMAINS_PER_API_KEY)
                .map(|index| format!("host{index}.{scope}.example.com").to_ascii_lowercase())
                .collect(),
        });
    }
    rows
}

/// One `CreateAPIKey`, as a 200, answering the key it published.
async fn mint(waf: &Waf, definition: &Definition) -> String {
    let answered = waf
        .ok(
            "CreateAPIKey",
            json!({ "Scope": definition.scope, "TokenDomains": definition.domains }),
        )
        .await;
    answered["APIKey"]
        .as_str()
        .unwrap_or_else(|| {
            panic!(
                "case {:?}: a mint must answer an APIKey, got {answered}",
                definition.case
            )
        })
        .to_string()
}

/// Every key value the scope's listing reports.
async fn listed_keys(waf: &Waf, scope: &str) -> Vec<String> {
    let page: Value = waf.ok("ListAPIKeys", json!({ "Scope": scope })).await;
    page["APIKeySummaries"]
        .as_array()
        .unwrap_or_else(|| panic!("scope {scope}: a listing must carry APIKeySummaries, got {page}"))
        .iter()
        .map(|summary| summary["APIKey"].as_str().unwrap_or_default().to_string())
        .collect()
}

/// `value` with every character of the standard alphabet that the URL-safe one writes
/// differently recoded into the URL-safe one: the same bytes, the same width, another
/// alphabet.
fn recoded_to_url_safe(value: &str) -> String {
    value
        .chars()
        .map(|character| match character {
            '+' => URL_SAFE_SUBSTITUTES[0],
            '/' => URL_SAFE_SUBSTITUTES[1],
            other => other,
        })
        .collect()
}

/// RULE: a published key carries only base64's standard alphabet — no character of the
/// URL-safe one, no padding and no prefix of this service's own — and the value a listing
/// echoes is that same value, character for character.
#[tokio::test]
async fn a_published_key_carries_only_the_standard_base64_alphabet() {
    for definition in definitions() {
        let case = definition.case.clone();
        // A fresh service per row, so the row's own key is the only one its scope holds.
        let waf = Waf::new();
        let api_key = mint(&waf, &definition).await;

        assert!(
            api_key
                .chars()
                .all(|character| character.is_ascii_alphanumeric()
                    || STANDARD_ONLY_CHARACTERS.contains(&character)),
            "case {case:?}: a key is published over A-Za-z0-9{}{}, got {api_key:?}",
            STANDARD_ONLY_CHARACTERS[0],
            STANDARD_ONLY_CHARACTERS[1]
        );
        for outside in [
            URL_SAFE_SUBSTITUTES[0],
            URL_SAFE_SUBSTITUTES[1],
            BASE64_PAD,
        ] {
            assert!(
                !api_key.contains(outside),
                "case {case:?}: WAF publishes no {outside:?} in a key, got {api_key:?}"
            );
        }
        // One opaque token: no separator and no prefix of this service's own ahead of the
        // encoding, which a client that splits or trims the value would read as structure.
        assert!(
            !api_key.contains(':') && !api_key.contains('.'),
            "case {case:?}: a key is one opaque token with no prefix, got {api_key:?}"
        );

        assert_eq!(
            listed_keys(&waf, definition.scope).await,
            vec![api_key.clone()],
            "case {case:?}: the listing must echo the published key character for character"
        );
    }
}

/// RULE, the other half: the published alphabet is the one every operation that takes a key
/// READS. A key goes back verbatim and is accepted; the same key recoded into the URL-safe
/// alphabet is a value the service cannot read as a key at all, so it is refused as the
/// parameter it is and the key it was recoded from is left exactly as it was.
#[tokio::test]
async fn a_key_recoded_out_of_the_published_alphabet_is_no_key() {
    let mut recoded_rows = 0_usize;
    for definition in definitions() {
        let case = definition.case.clone();
        let waf = Waf::new();
        let scope = definition.scope;
        let api_key = mint(&waf, &definition).await;

        // Verbatim, it is the key: the decrypted read reports the definition it was minted
        // over.
        let decrypted = waf
            .ok(
                "GetDecryptedAPIKey",
                json!({ "Scope": scope, "APIKey": &api_key }),
            )
            .await;
        let mut reported: Vec<String> = decrypted["TokenDomains"]
            .as_array()
            .unwrap_or_else(|| panic!("case {case:?}: expected TokenDomains, got {decrypted}"))
            .iter()
            .map(|domain| domain.as_str().unwrap_or_default().to_string())
            .collect();
        let mut defined = definition.domains.clone();
        reported.sort();
        defined.sort();
        assert_eq!(
            reported, defined,
            "case {case:?}: a key handed back verbatim must read as its own definition"
        );

        // Recoded, it is not. A rendering whose bytes never landed on `+` or `/` is
        // unchanged by the recoding and so is the key itself, which is why the rows that
        // did change are counted below.
        let recoded = recoded_to_url_safe(&api_key);
        if recoded == api_key {
            continue;
        }
        recoded_rows += 1;
        let refusal = waf
            .refused(
                "GetDecryptedAPIKey",
                json!({ "Scope": scope, "APIKey": &recoded }),
                "WAFInvalidParameterException",
                &case,
            )
            .await;
        assert_eq!(
            (
                refusal["Parameter"].as_str(),
                refusal["Reason"].as_str(),
                refusal["TokenDomains"].as_array()
            ),
            (Some(recoded.as_str()), Some(KEY_FORMAT_REASON), None),
            "case {case:?}: a value outside the published alphabet must be refused as the \
             parameter it is, got {refusal}"
        );
        waf.refused(
            "DeleteAPIKey",
            json!({ "Scope": scope, "APIKey": &recoded }),
            "WAFInvalidParameterException",
            &case,
        )
        .await;

        // The refusals touched nothing: the scope still holds the key that was published.
        assert_eq!(
            listed_keys(&waf, scope).await,
            vec![api_key.clone()],
            "case {case:?}: a refused value must leave the published key where it was"
        );
    }
    assert!(
        recoded_rows > 0,
        "the table must exercise the recoding on at least one row, got {recoded_rows}"
    );
}
