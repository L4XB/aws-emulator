// SPDX-License-Identifier: CC0-1.0

//! How much KEY DATA one API key carries, end to end over the wire.
//!
//! `CreateAPIKey` answers "the generated, encrypted API key" and the key "contains a set
//! of token domains" a caller can check by decrypting it
//! (`smithy_query(query="operation",operation="CreateAPIKey")`), so a key value IS its
//! definition encrypted — and how much one key can be defined over is bounded by how much
//! data that encryption carries.
//!
//! The RULE asserted here: WAF holds that bound as a QUOTA of the account's, so a
//! definition whose key data is wider than one key carries is not a key WAF issues. The
//! mint answers HTTP 400 `WAFLimitsExceededException` whose message is the resource-limit
//! sentence ending in the name of the quota that was hit, carries no `Field`, `Parameter`
//! or `Reason` naming a member — nothing about one domain is wrong, and what corrects the
//! request is splitting the definition over more keys or naming shorter domains — and
//! stores nothing. A definition INSIDE the bound is minted and reads back carrying every
//! domain it was defined with, the widest one included.
//!
//! Both suites assert that over a TABLE spanning what the bound generalises over: how
//! many token domains a definition names (one to the documented maximum of five), how wide
//! each of them is, and which scope the key lives in — each row stated by the DATA its
//! definition seals (`api_key_data_bytes`), at the bound, one byte past it, and far past
//! it. The count quota keeps its own token, which the last row pins: a request past BOTH
//! quotas is refused on the one it hit first.
//!
//! Every call goes through the same front door a real client uses (the `Waf` harness in
//! [`crate::web_acl_lifecycle`]), so what these tests observe is what an SDK observes.

use serde_json::{json, Value};
use service_com_amazonaws_wafv2_awswaf_20190729::state::{
    api_key_data_bytes, API_KEY_DATA_BYTES_QUOTA, MAX_API_KEY_DATA_BYTES,
    MAX_TOKEN_DOMAINS_PER_API_KEY, NUM_TOKEN_DOMAINS_IN_API_KEY_QUOTA, SCOPE_CLOUDFRONT,
    SCOPE_REGIONAL,
};

use crate::parameter_validation::error_message;
use crate::web_acl_lifecycle::Waf;

/// The operation under test.
const CREATE: &str = "CreateAPIKey";

/// The reader the minted key is checked back through.
const DECRYPT: &str = "GetDecryptedAPIKey";

/// The longest value `TokenDomain` allows
/// (`smithy_query(query="shape",shape="TokenDomain")` → `length 1..253`, pattern
/// `^[\w\.\-/]+$`).
const MAX_TOKEN_DOMAIN_LENGTH: usize = 253;

/// The resource-limit sentence WAF answers for a quota it names, spelled out here rather
/// than imported so this suite pins the wording and not merely its reuse — the curly
/// apostrophe included.
fn limit_message(quota: &str) -> String {
    format!("AWS WAF couldn’t perform the operation because you exceeded your resource limit {quota}")
}

/// A token domain of exactly `width` characters within `TokenDomain`'s own pattern,
/// distinct per `label` so a definition names as many domains as it has labels.
fn domain_of_width(label: usize, width: usize) -> String {
    let tail = label.to_string();
    let fill = width.saturating_sub(tail.len());
    format!("{}{tail}", "d".repeat(fill))
}

/// `count` distinct token domains whose definition seals exactly `data_bytes` bytes of key
/// data, or `None` when no definition of that many domains does — the domains would have
/// to be wider than `TokenDomain` allows or narrower than one character.
///
/// The width is spread as evenly as the target allows, so a row says how WIDE a definition
/// is without naming this build's own fixed fields: `api_key_data_bytes` of the answer is
/// the target, which every caller below asserts.
fn definition_of(count: usize, data_bytes: usize) -> Option<Vec<String>> {
    // The part of a definition's data that is not the domains themselves: the record's own
    // fixed fields (the data of a definition naming no domain) and one separator between
    // each pair of domains.
    let fixed = api_key_data_bytes(&[]) + count.saturating_sub(1);
    let defined = data_bytes.checked_sub(fixed)?;
    let base = defined / count;
    let wider = defined % count;
    (base >= 1 && base + usize::from(wider > 0) <= MAX_TOKEN_DOMAIN_LENGTH).then(|| {
        (0..count)
            .map(|index| domain_of_width(index, base + usize::from(index < wider)))
            .collect()
    })
}

/// Every domain count, up to the documented maximum, whose definition can seal exactly
/// `data_bytes` of key data: the counts a row stated at that width exists for.
fn counts_sealing(data_bytes: usize) -> Vec<usize> {
    (1..=MAX_TOKEN_DOMAINS_PER_API_KEY)
        .filter(|count| definition_of(*count, data_bytes).is_some())
        .collect()
}

/// A definition of `count` domains, each as long as `TokenDomain` allows.
fn widest_the_model_allows(count: usize) -> Vec<String> {
    (0..count)
        .map(|index| domain_of_width(index, MAX_TOKEN_DOMAIN_LENGTH))
        .collect()
}

/// A definition the table states, and what it is called in an assertion.
struct Row {
    case: String,
    scope: &'static str,
    domains: Vec<String>,
}

impl Row {
    fn new(case: &str, scope: &'static str, domains: Vec<String>) -> Self {
        Self {
            case: case.to_string(),
            scope,
            domains,
        }
    }
}

/// The definition `count` domains must have to seal exactly `data_bytes`, as a row.
fn row_at(case: &str, scope: &'static str, count: usize, data_bytes: usize) -> Row {
    let domains = definition_of(count, data_bytes).unwrap_or_else(|| {
        panic!("case {case:?}: {count} domains must be able to seal {data_bytes} bytes")
    });
    assert_eq!(
        api_key_data_bytes(&domains),
        data_bytes,
        "case {case:?}: the row must seal exactly {data_bytes} bytes of key data"
    );
    Row::new(case, scope, domains)
}

/// The keys a scope holds, by their stored value.
async fn listed_keys(waf: &Waf, scope: &str) -> Vec<String> {
    let page = waf.ok("ListAPIKeys", json!({ "Scope": scope })).await;
    page["APIKeySummaries"]
        .as_array()
        .map(|summaries| {
            summaries
                .iter()
                .filter_map(|summary| summary["APIKey"].as_str().map(str::to_string))
                .collect()
        })
        .unwrap_or_default()
}

/// The token domains `GetDecryptedAPIKey` reports for `api_key`, as the set they are.
async fn decrypted_domains(waf: &Waf, scope: &str, api_key: &str) -> Vec<String> {
    let decrypted: Value = waf
        .ok(DECRYPT, json!({ "Scope": scope, "APIKey": api_key }))
        .await;
    let mut domains: Vec<String> = decrypted["TokenDomains"]
        .as_array()
        .map(|values| {
            values
                .iter()
                .filter_map(|value| value.as_str().map(str::to_string))
                .collect()
        })
        .unwrap_or_default();
    domains.sort();
    domains
}

/// RULE: a definition INSIDE the key-data bound is minted, and the key reads back carrying
/// every domain it was defined with — at the bound itself as much as well under it.
#[tokio::test]
async fn a_definition_the_key_data_quota_admits_is_minted_and_reads_back() {
    let mut rows = vec![
        row_at(
            "one domain of a single character, the narrowest definition there is",
            SCOPE_CLOUDFRONT,
            1,
            api_key_data_bytes(&[]) + 1,
        ),
        Row::new(
            "one domain as long as one key's data carries",
            SCOPE_CLOUDFRONT,
            vec![domain_of_width(
                0,
                MAX_API_KEY_DATA_BYTES - api_key_data_bytes(&[]),
            )],
        ),
        Row::new(
            "five short domains, data far inside the bound",
            SCOPE_CLOUDFRONT,
            (0..MAX_TOKEN_DOMAINS_PER_API_KEY)
                .map(|index| format!("app{index}.example.com"))
                .collect(),
        ),
    ];
    // The bound ITSELF, and one byte inside it, for every domain count a definition of
    // that width exists for: the width is spread over however many domains the row names,
    // so what the bound is about is the DATA and not the count.
    for count in counts_sealing(MAX_API_KEY_DATA_BYTES) {
        rows.push(row_at(
            &format!("{count} domains, data at the bound"),
            SCOPE_REGIONAL,
            count,
            MAX_API_KEY_DATA_BYTES,
        ));
    }
    rows.push(row_at(
        "the most domains one key may carry, data one byte inside the bound",
        SCOPE_REGIONAL,
        MAX_TOKEN_DOMAINS_PER_API_KEY,
        MAX_API_KEY_DATA_BYTES - 1,
    ));

    let waf = Waf::new();
    for row in &rows {
        let case = &row.case;
        let data = api_key_data_bytes(&row.domains);
        assert!(
            data <= MAX_API_KEY_DATA_BYTES,
            "case {case:?}: the row must be inside the bound of {MAX_API_KEY_DATA_BYTES} \
             bytes, got {data}"
        );
        let minted = waf
            .ok(
                CREATE,
                json!({ "Scope": row.scope, "TokenDomains": row.domains }),
            )
            .await;
        let api_key = minted["APIKey"]
            .as_str()
            .unwrap_or_else(|| {
                panic!("case {case:?}: a definition inside the bound must mint a key, got {minted}")
            })
            .to_string();
        let mut wanted = row.domains.clone();
        wanted.sort();
        wanted.dedup();
        assert_eq!(
            decrypted_domains(&waf, row.scope, &api_key).await,
            wanted,
            "case {case:?}: the key must read back carrying the domains it was defined \
             with"
        );
    }
}

/// RULE: a definition whose key data is wider than one key carries is the QUOTA refusal —
/// the resource-limit sentence naming the key-data quota, no parameter detail, and nothing
/// stored. A request past the domain-COUNT quota as well is refused on that one, which is
/// the quota it hit first.
#[tokio::test]
async fn a_definition_past_the_key_data_quota_is_the_quota_refusal() {
    let mut rows: Vec<(Row, &str)> = Vec::new();
    // One byte PAST the bound, for every domain count a definition of that width exists
    // for, in both namespaces — the bound is a property of a key, not of a namespace.
    for count in counts_sealing(MAX_API_KEY_DATA_BYTES + 1) {
        for scope in [SCOPE_REGIONAL, SCOPE_CLOUDFRONT] {
            rows.push((
                row_at(
                    &format!("{scope}, {count} domains, data one byte past the bound"),
                    scope,
                    count,
                    MAX_API_KEY_DATA_BYTES + 1,
                ),
                API_KEY_DATA_BYTES_QUOTA,
            ));
        }
    }
    // And far past it: every count whose domains, each as long as the model allows, seal
    // more than one key's data.
    for count in 1..=MAX_TOKEN_DOMAINS_PER_API_KEY {
        let domains = widest_the_model_allows(count);
        if api_key_data_bytes(&domains) > MAX_API_KEY_DATA_BYTES {
            rows.push((
                Row::new(
                    &format!("{count} domains, each as long as the model allows"),
                    SCOPE_REGIONAL,
                    domains,
                ),
                API_KEY_DATA_BYTES_QUOTA,
            ));
        }
    }
    // A request past BOTH quotas is refused on the domain count, the quota it hit first.
    rows.push((
        Row::new(
            "more domains than one key may carry, each as long as the model allows",
            SCOPE_REGIONAL,
            widest_the_model_allows(MAX_TOKEN_DOMAINS_PER_API_KEY + 1),
        ),
        NUM_TOKEN_DOMAINS_IN_API_KEY_QUOTA,
    ));

    let waf = Waf::new();
    let mut before: Vec<(&str, Vec<String>)> = Vec::new();
    for scope in [SCOPE_REGIONAL, SCOPE_CLOUDFRONT] {
        before.push((scope, listed_keys(&waf, scope).await));
    }

    for (row, quota) in &rows {
        let case = &row.case;
        let body = waf
            .refused(
                CREATE,
                json!({ "Scope": row.scope, "TokenDomains": row.domains }),
                "WAFLimitsExceededException",
                case,
            )
            .await;
        assert_eq!(
            error_message(&body),
            limit_message(quota),
            "case {case:?}: the refusal must name the quota that was hit, got {body}"
        );
        // A quota refusal describes the account's limits, not one member of the request:
        // it names no field, no parameter and no reason.
        assert_eq!(
            (
                body["Field"].as_str(),
                body["Parameter"].as_str(),
                body["Reason"].as_str()
            ),
            (None, None, None),
            "case {case:?}: a quota refusal must carry no parameter detail, got {body}"
        );
        assert!(
            body["APIKey"].is_null(),
            "case {case:?}: a refused mint must answer no key, got {body}"
        );
    }

    for (scope, keys) in &before {
        assert_eq!(
            &listed_keys(&waf, scope).await,
            keys,
            "case {scope:?}: a refused mint must store nothing"
        );
    }
}
