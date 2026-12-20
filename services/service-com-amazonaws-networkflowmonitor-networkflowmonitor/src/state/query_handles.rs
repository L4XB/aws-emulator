// SPDX-License-Identifier: CC0-1.0

//! The handle the PERFORMANCE-MONITOR query interface answers a start with, and that
//! its status, results and stop reads address a started query by.
//!
//! The two query planes of this service hand out two different KINDS of value for
//! their `queryId`, and each plane's own operations say which. The three
//! top-contributors planes address a query by an internally-generated IDENTIFIER:
//! their stops examine the value they are given and refuse anything that is not a
//! UUID ([`super::is_query_id`], [`super::invalid_query_id`]), so what those planes
//! mint is an identifier of that form ([`super::query_id`]). The performance-monitor
//! plane examines nothing about the value's form — it resolves whatever it is handed
//! and reports an absence for a value naming no query — and what it hands out is an
//! opaque, long, encoded HANDLE: the query's own state, rendered in the unpadded
//! URL-safe base64 alphabet so the handle travels verbatim in the `{queryId}` path
//! label of the three reads that take it back.
//!
//! So a handle here is minted from the record the start is minting and nothing else:
//! [`performance_query_handle`] seals that record's own state under the secret the
//! store drew ([`PageTokenKey`], the one sealing this crate already renders its
//! opaque values with) and writes the sealed bytes in that alphabet. Sealed rather
//! than written in the clear for the reason this store's page cursors are sealed: the
//! state carries the NAME of a stored record, and a handle in a client log or a
//! request trace then spells out nothing of it. The store still resolves a handle as
//! the key it holds the query under, so a value this store never minted names no
//! query, however well formed it looks.

use super::*;

/// The alphabet an encoded handle is written in: unpadded URL-safe base64, so every
/// character of a handle is one a URI path label carries as itself.
const HANDLE_ALPHABET: ::base64::engine::general_purpose::GeneralPurpose =
    ::base64::engine::general_purpose::URL_SAFE_NO_PAD;

/// The version marker the sealed state of a handle opens with, so handles minted
/// under one spelling of that state are never confused with another's.
const HANDLE_VERSION: u32 = 1;

/// Which query plane a sealed state belongs to: a handle encodes the performance
/// monitor plane's query and no other's.
const HANDLE_PLANE: &str = "performance-monitor";

/// The `queryId` a `StartQueryPerformanceMonitor` answers with for `query`, the
/// record it is minting, taken with the store sequence number `sequence` that makes
/// this start's handle its own.
///
/// The handle is the query's state sealed under `key` and written in
/// [`HANDLE_ALPHABET`]: an opaque encoded handle of several hundred characters,
/// which is the form this plane's handles take, rather than a bare identifier.
pub fn performance_query_handle(key: &PageTokenKey, query: &Query, sequence: u64) -> String {
    use ::base64::Engine;

    HANDLE_ALPHABET.encode(key.seal(&handle_state(query, sequence)))
}

/// The state a handle encodes: everything the start was asked for, as the record
/// holds it, plus the sequence number that makes two starts of one window under one
/// monitor two handles.
///
/// The filters are carried as a fixed-width digest of them ([`filters_digest`]) for
/// the reason this store's other digests are fixed width: `FilterParameter` bounds
/// neither its `field` nor its `values`
/// (`smithy_query(query="shape",shape="FilterParameter")`), so a handle built over
/// the filter text itself would grow with the request, while a handle is a value of
/// one length class whatever it was started with.
fn handle_state(query: &Query, sequence: u64) -> String {
    let filters: &[FilterParameter] = match &query.terms {
        QueryTerms::Paths { filters, .. } => filters,
        QueryTerms::TopContributors { .. } => &[],
    };
    ::serde_json::json!({
        "version": HANDLE_VERSION,
        "plane": HANDLE_PLANE,
        "owner": query.owner,
        "queryType": query.terms.query_type().unwrap_or_default(),
        "filters": filters_digest(filters),
        "startTime": instant_state(query.start_time),
        "endTime": instant_state(query.end_time),
        "limit": query.limit,
        "sequence": sequence,
    })
    .to_string()
}

/// One instant of a query's window, as the sealed state carries it: the seconds and
/// the sub-second nanoseconds the record holds, so two windows that differ inside a
/// second are two handles.
fn instant_state(instant: ::aws_smithy_types::DateTime) -> String {
    format!("{}.{:09}", instant.secs(), instant.subsec_nanos())
}

/// The `filterParameters` a query was started with as ONE fixed-size value: the
/// SHA-256 digest, hex encoded, of the filters in request order, each piece
/// length-prefixed through the one framing every digest of this store is built from
/// ([`super::hash_field`]), so no filter's own punctuation makes two different filter
/// sets digest alike.
fn filters_digest(filters: &[FilterParameter]) -> String {
    use ::sha2::Digest;

    let mut hasher = ::sha2::Sha256::new();
    hasher.update(filters.len().to_le_bytes());
    for filter in filters {
        hash_field(&mut hasher, &filter.field);
        hash_field(&mut hasher, &filter.operator);
        hasher.update(filter.values.len().to_le_bytes());
        for value in &filter.values {
            hash_field(&mut hasher, value);
        }
    }
    ::hex::encode(hasher.finalize())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The character class a handle is written in, and the length class this plane's
    /// handles belong to: an encoded handle of several hundred characters, never a
    /// bare identifier.
    fn assert_handle_form(case: &str, handle: &str) {
        assert!(
            handle
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_'),
            "case {case}: a handle is written in the unpadded URL-safe base64 \
             alphabet, got {handle:?}"
        );
        assert!(
            (200..=2048).contains(&handle.len()),
            "case {case}: expected a handle of 200..=2048 characters, got {} in \
             {handle:?}",
            handle.len()
        );
    }

    /// A started performance-monitor query record over `owner`, `limit` and
    /// `filters`.
    fn query(owner: &str, limit: Option<i32>, filters: Vec<FilterParameter>) -> Query {
        let started_at = SystemTime::UNIX_EPOCH + Duration::from_secs(1_766_000_000);
        Query {
            query_id: String::new(),
            kind: QueryKind::PerformanceMonitor,
            owner: owner.to_string(),
            terms: QueryTerms::Paths {
                query_type: "TOP_PATHS".to_string(),
                filters,
            },
            start_time: ::aws_smithy_types::DateTime::from_secs(1_765_996_400),
            end_time: ::aws_smithy_types::DateTime::from_secs(1_766_000_000),
            limit,
            status: QueryStatus::Queued,
            running_at: started_at,
            succeeded_at: started_at,
        }
    }

    /// A filter of `count` values, for the rows that vary what the start carried.
    fn filter(field: &str, count: usize) -> FilterParameter {
        FilterParameter {
            field: field.to_string(),
            operator: "IN".to_string(),
            values: (0..count).map(|index| format!("usw2-az{index}")).collect(),
        }
    }

    /// THE RULE, over the inputs a start varies: whatever a performance-monitor
    /// query was started with, its handle is an opaque encoded token of this plane's
    /// alphabet and length class.
    ///
    /// The rows span what the rule generalizes over: the length of the monitor name
    /// (the shortest and the longest `ResourceName`,
    /// `smithy_query(query="shape",shape="ResourceName")`: `@length(1..255)`), the
    /// presence and the value of `limit` (`QueryLimit`'s `@range(1..500)` bounds),
    /// and the number of filters a query carries (none, one, and the ten
    /// `FilterParameters` allows at most) with ten values in one of them.
    #[test]
    fn every_performance_monitor_handle_is_an_opaque_encoded_token() {
        let key = PageTokenKey::new();
        let rows: Vec<(&str, Query)> = vec![
            ("a one-character monitor name and no limit", query("m", None, Vec::new())),
            (
                "the longest monitor name the model admits",
                query(&"n".repeat(255), Some(10), Vec::new()),
            ),
            ("the smallest limit", query("limit-floor", Some(1), Vec::new())),
            ("the largest limit", query("limit-ceiling", Some(500), Vec::new())),
            (
                "one filter",
                query("one-filter", Some(10), vec![filter("local_az_id", 1)]),
            ),
            (
                "the ten filters the model allows at most, one of them with ten values",
                query(
                    "ten-filters",
                    Some(500),
                    (0..10)
                        .map(|index| filter(&format!("field_{index}"), if index == 0 { 10 } else { 1 }))
                        .collect(),
                ),
            ),
        ];

        let mut minted: BTreeSet<String> = BTreeSet::new();
        for (sequence, (case, record)) in rows.iter().enumerate() {
            let handle = performance_query_handle(&key, record, sequence as u64);
            assert_handle_form(case, &handle);
            assert!(
                minted.insert(handle.clone()),
                "case {case}: every start mints its own handle, got {handle:?} twice"
            );
        }
    }

    /// The state a handle encodes is not READABLE in it: the monitor name a query
    /// was started under is a stored record's name, and a handle spells out nothing
    /// of it.
    #[test]
    fn a_handle_spells_out_nothing_of_the_query_it_encodes() {
        use ::base64::Engine;

        let key = PageTokenKey::new();
        let owner = "secret-performance-monitor";
        let handle = performance_query_handle(&key, &query(owner, Some(10), Vec::new()), 1);
        let raw = HANDLE_ALPHABET
            .decode(&handle)
            .expect("a minted handle is unpadded URL-safe base64");
        assert!(
            !raw
                .windows(owner.len())
                .any(|window| window == owner.as_bytes()),
            "the monitor name must not be readable in the handle, got {handle:?}"
        );
    }

    /// A handle is the state of the query it names: two starts that differ in any one
    /// member of that state are two handles, and the same state under another store's
    /// secret is another handle again.
    #[test]
    fn a_handle_differs_wherever_the_query_it_encodes_differs() {
        let key = PageTokenKey::new();
        let base = query("handle-base", Some(10), Vec::new());
        let baseline = performance_query_handle(&key, &base, 1);

        let mut other_owner = base.clone();
        other_owner.owner = "handle-other".to_string();
        let mut other_window = base.clone();
        other_window.end_time = ::aws_smithy_types::DateTime::from_secs(1_766_000_001);
        let mut other_limit = base.clone();
        other_limit.limit = Some(11);
        let mut other_filters = base.clone();
        other_filters.terms = QueryTerms::Paths {
            query_type: "TOP_PATHS".to_string(),
            filters: vec![filter("local_az_id", 1)],
        };

        let rows: Vec<(&str, String)> = vec![
            (
                "another monitor",
                performance_query_handle(&key, &other_owner, 1),
            ),
            (
                "another window",
                performance_query_handle(&key, &other_window, 1),
            ),
            (
                "another limit",
                performance_query_handle(&key, &other_limit, 1),
            ),
            (
                "another filter set",
                performance_query_handle(&key, &other_filters, 1),
            ),
            (
                "another start of the very same query",
                performance_query_handle(&key, &base, 2),
            ),
            (
                "the same query under another store's secret",
                performance_query_handle(&PageTokenKey::new(), &base, 1),
            ),
        ];

        for (case, handle) in rows {
            assert_handle_form(case, &handle);
            assert_ne!(
                handle, baseline,
                "case {case}: expected a handle of its own, got the baseline handle \
                 {baseline:?}"
            );
        }
    }
}
