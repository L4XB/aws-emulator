// SPDX-License-Identifier: CC0-1.0

//! What a minted `APIKey` is WIDE BY, end to end over the wire.
//!
//! `CreateAPIKey` answers "the generated, encrypted API key" and the key "contains a set
//! of token domains" a caller can "check" by decrypting it
//! (`smithy_query(query="operation",operation="CreateAPIKey")`,
//! `smithy_query(query="doc",shape="APIKeySummary",member="APIKey")`), so the value is
//! that definition sealed. `APIKey` itself fixes only `length 1..2048` and `pattern \S`
//! (`smithy_query(query="shape",shape="APIKey")`).
//!
//! The RULE asserted here is what that leaves: a key's WIDTH is a function of the
//! DEFINITION it encodes and of nothing else. Beyond the token domains' own bytes a key
//! carries exactly two FIXED parts — the sealing's nonce and tag
//! (`API_KEY_ENVELOPE_OVERHEAD_LEN`) and the record's own fixed fields
//! (`API_KEY_RECORD_OVERHEAD_LEN`: the generation, the scope, the version, the creation
//! instant and the key's identifier) — plus one separator byte between each pair of
//! domains. So two keys minted over one definition are one width, a definition that is
//! wider by some bytes mints a key wider by exactly those bytes, and none of the
//! service's own bookkeeping — a document syntax, a member name, an identifier written
//! as text rather than as the bytes it is — is published as part of the value a client
//! copies. That is what makes the published width the definition's and not this build's.
//!
//! The sibling suite `crate::api_key_token_form` asserts the value's alphabet and that it
//! decrypts back to its definition; this one asserts the one arithmetic both rest on, over
//! a TABLE spanning what the width generalises over: how many domains a definition names
//! (one to the documented maximum of five), how long each is (the shortest `TokenDomain`
//! allows and the longest one key's data carries, and widths between), and which scope the
//! key lives in.

use serde_json::json;
use service_com_amazonaws_wafv2_awswaf_20190729::state::{
    api_key_data_bytes, API_KEY_ENVELOPE_OVERHEAD_LEN, API_KEY_RECORD_OVERHEAD_LEN,
    MAX_API_KEYS_PER_SCOPE, MAX_API_KEY_DATA_BYTES, MAX_TOKEN_DOMAINS_PER_API_KEY,
    SCOPE_CLOUDFRONT, SCOPE_REGIONAL,
};

use crate::web_acl_lifecycle::Waf;

/// The longest value `TokenDomain` allows
/// (`smithy_query(query="shape",shape="TokenDomain")` → `length 1..253`, pattern
/// `^[\w\.\-/]+$`).
const MAX_TOKEN_DOMAIN_LENGTH: usize = 253;

/// The shortest it allows; see [`MAX_TOKEN_DOMAIN_LENGTH`].
const MIN_TOKEN_DOMAIN_LENGTH: usize = 1;

/// The longest a SINGLE token domain can be and still be a whole key's definition: one
/// key's data bound (`MAX_API_KEY_DATA_BYTES`) less the record's own fixed fields, which
/// is narrower than [`MAX_TOKEN_DOMAIN_LENGTH`] — a key carries only as much data as its
/// sealing seals — so the narrower of the two is what a single domain is minted up to.
fn widest_single_domain() -> usize {
    (MAX_API_KEY_DATA_BYTES - api_key_data_bytes(&[])).min(MAX_TOKEN_DOMAIN_LENGTH)
}

/// One definition a key is minted over: what the row is called, the scope it lives in
/// and the token domains it names.
struct Definition {
    case: String,
    scope: &'static str,
    domains: Vec<String>,
}

/// A domain of exactly `width` characters within `TokenDomain`'s own pattern, distinct
/// per `label` so two rows are two definitions.
fn domain_of_width(label: &str, width: usize) -> String {
    let mut domain = format!("{label}{width}");
    domain.truncate(width);
    format!("{domain}{}", "d".repeat(width.saturating_sub(domain.len())))
}

/// The bytes a key minted over `domains` must carry: the domains' own bytes, one
/// separator between each pair of them, and the scheme's two fixed parts.
fn expected_carried_bytes(domains: &[String]) -> usize {
    let defined: usize = domains.iter().map(String::len).sum();
    let separators = domains.len().saturating_sub(1);
    API_KEY_ENVELOPE_OVERHEAD_LEN + API_KEY_RECORD_OVERHEAD_LEN + defined + separators
}

/// The bytes the key `api_key` carries, read back through the rendering a key is handed
/// out in (RFC 4648 section 4, the standard base64 alphabet, unpadded).
fn carried_bytes(api_key: &str, case: &str) -> usize {
    use base64::Engine as _;

    base64::engine::general_purpose::STANDARD_NO_PAD
        .decode(api_key)
        .unwrap_or_else(|error| {
            panic!(
                "case {case:?}: a key must be an unpadded standard-base64 value, got \
                 {api_key:?} ({error})"
            )
        })
        .len()
}

/// One `CreateAPIKey`, as a 200, answering the key it minted.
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
                "case {:?}: the mint must answer an APIKey, got {answered}",
                definition.case
            )
        })
        .to_string()
}

/// One row per domain WIDTH: a definition of one domain, spanning the bounds it is minted
/// between and widths in between them.
fn width_rows() -> Vec<Definition> {
    [
        MIN_TOKEN_DOMAIN_LENGTH,
        2,
        23,
        97,
        widest_single_domain(),
    ]
    .into_iter()
    .map(|width| Definition {
        case: format!("a single domain of {width} characters"),
        scope: SCOPE_REGIONAL,
        domains: vec![domain_of_width("w", width)],
    })
    .collect()
}

/// One row per domain COUNT, from one domain to the documented maximum of five, plus the
/// other scope — so a row differs from its neighbour in how many domains it names and in
/// which namespace the key lives.
fn count_rows() -> Vec<Definition> {
    let mut rows: Vec<Definition> = (1..=MAX_TOKEN_DOMAINS_PER_API_KEY)
        .map(|count| Definition {
            case: format!("{count} domain(s)"),
            scope: SCOPE_CLOUDFRONT,
            domains: (0..count)
                .map(|index| format!("c{count}-host{index}.example.com"))
                .collect(),
        })
        .collect();
    rows.push(Definition {
        case: "the longest domain one key's data carries, in the other scope".to_string(),
        scope: SCOPE_CLOUDFRONT,
        domains: vec![domain_of_width("x", widest_single_domain())],
    });
    rows
}

/// RULE: a minted key carries its definition's own bytes plus the scheme's two fixed
/// parts and one separator per further domain — nothing of the service's own encoding.
#[tokio::test]
async fn a_minted_key_carries_its_definition_and_the_schemes_fixed_envelope() {
    let rows: Vec<Definition> = width_rows().into_iter().chain(count_rows()).collect();
    // A scope holds at most this many keys, so the table stays inside the bound a mint
    // is refused past.
    for scope in [SCOPE_REGIONAL, SCOPE_CLOUDFRONT] {
        let minted = rows.iter().filter(|row| row.scope == scope).count();
        assert!(
            minted <= MAX_API_KEYS_PER_SCOPE,
            "the table must stay within {MAX_API_KEYS_PER_SCOPE} keys per scope, got \
             {minted} in {scope}"
        );
    }

    let waf = Waf::new();
    for definition in &rows {
        let case = definition.case.clone();
        let api_key = mint(&waf, definition).await;
        let carried = carried_bytes(&api_key, &case);
        let expected = expected_carried_bytes(&definition.domains);
        assert_eq!(
            carried, expected,
            "case {case:?}: a key must carry {expected} bytes — its definition plus the \
             {API_KEY_ENVELOPE_OVERHEAD_LEN}-byte sealing and the \
             {API_KEY_RECORD_OVERHEAD_LEN}-byte record fields — got {carried} in \
             {api_key:?}"
        );
    }
}

/// RULE, stated as the invariant behind it: two mints over definitions that carry the
/// same bytes answer keys of the SAME width, and a definition wider by some bytes answers
/// a key wider by exactly those bytes — so the width published tracks the definition and
/// nothing else, whichever scope the key lives in.
#[tokio::test]
async fn one_definition_is_one_width_and_a_wider_definition_is_wider_by_its_own_bytes() {
    let waf = Waf::new();
    // Two definitions of equal total width in the two scopes: same bytes defined, so the
    // same key width, which is what says the width is read off the definition.
    let same_width = [
        (
            "one domain of 23 characters, REGIONAL",
            SCOPE_REGIONAL,
            vec![domain_of_width("a", 23)],
        ),
        (
            "another domain of 23 characters, CLOUDFRONT",
            SCOPE_CLOUDFRONT,
            vec![domain_of_width("b", 23)],
        ),
    ];
    let mut widths: Vec<(String, usize)> = Vec::new();
    for (case, scope, domains) in same_width {
        let definition = Definition {
            case: case.to_string(),
            scope,
            domains,
        };
        let api_key = mint(&waf, &definition).await;
        widths.push((case.to_string(), api_key.len()));
    }
    let [(first_case, first_width), (second_case, second_width)] = widths.as_slice() else {
        panic!("the table must mint one key per row, got {widths:?}");
    };
    assert_eq!(
        first_width, second_width,
        "case {second_case:?}: a definition of the same width as {first_case:?} must mint \
         a key of the same width, got {second_width} against {first_width}"
    );

    // And a definition wider by a known number of bytes mints a key wider by exactly
    // those bytes, measured in the bytes the value carries.
    let narrower = Definition {
        case: "one domain of 17 characters".to_string(),
        scope: SCOPE_REGIONAL,
        domains: vec![domain_of_width("n", 17)],
    };
    let wider = Definition {
        case: "one domain of 117 characters".to_string(),
        scope: SCOPE_REGIONAL,
        domains: vec![domain_of_width("m", 117)],
    };
    let narrower_key = mint(&waf, &narrower).await;
    let wider_key = mint(&waf, &wider).await;
    let grew = carried_bytes(&wider_key, &wider.case) - carried_bytes(&narrower_key, &narrower.case);
    assert_eq!(
        grew,
        117 - 17,
        "case {:?}: a definition {} bytes wider than {:?} must mint a key that many bytes \
         wider, got {grew} more",
        wider.case,
        117 - 17,
        narrower.case
    );
}
