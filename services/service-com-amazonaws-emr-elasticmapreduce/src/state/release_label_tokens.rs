// SPDX-License-Identifier: CC0-1.0

//! The `NextToken` the Amazon EMR release catalog hands back, and how a value it cannot use
//! is refused.
//!
//! One concern of this service's state: the catalog itself is service data
//! ([`super::RELEASE_LABELS`]) and the listing that reports it keeps no page on the side, so
//! the position a caller resumes at travels INSIDE the token — with the FILTERS that position
//! was reached under, which is what makes a token usable for one walk and not another.
//!
//! ## What a token carries, and what refuses one
//!
//! "The `ListReleaseLabels` request fails if the identity (Amazon Web Services account ID) and
//! all filtering parameters are different from the original request, or if the `NextToken` is
//! expired or tampered with." (`ListReleaseLabelsInput$NextToken` doc.) Amazon EMR answers
//! those two faults with two different sentences, and a caller has to tell them apart: a
//! token whose bytes were altered has to be given up on and the walk restarted, while an
//! intact token replayed under different filters only has to be sent back with the filters it
//! was issued for. So the token is SEALED under the issuing store's own secret
//! ([`::service_common::page_tokens::PageTokenKey`], the one home this tree has for a
//! continuation token's authenticator) over the filters and the position together:
//!
//! * a value this store did not seal — a token whose bytes were altered, a token another
//!   store minted, a string that merely looks like one — does not open at all, which is the
//!   DECRYPTION fault ([`NextTokenFault::Undecodable`]);
//! * a value that opens and carries filters other than the request's is an intact token used
//!   with changed filters ([`NextTokenFault::FiltersChanged`]).
//!
//! Both are refused with the sentence Amazon EMR states for a pagination token
//! ([`pagination_token_exception_message`]), naming the operation from the request and the
//! reason that tells the two apart, and nothing is answered from the wrong list.

/// Why a `NextToken` this listing was handed back cannot be used.
///
/// Its own type rather than one opaque failure, because the two faults are two different
/// sentences and two different remedies for the caller (see this module's docs).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NextTokenFault {
    /// The value was not sealed by this store: its bytes do not open.
    Undecodable,
    /// The value opened, and carries filters other than the ones the request sent.
    FiltersChanged,
}

impl NextTokenFault {
    /// The reason this fault is stated by, inside the pagination-token sentence
    /// ([`pagination_token_exception_message`]).
    ///
    /// RECORDED behavior for both texts: the altered token is reported as a decryption
    /// failure — which is what a sealed token's own reading answers — and the replayed one as
    /// the filters having changed.
    pub fn reason(self) -> &'static str {
        match self {
            Self::Undecodable => "decryption error",
            Self::FiltersChanged => "filter parameters changed in the request",
        }
    }
}

/// How a paginated read refuses a `NextToken` it cannot use: the operation the token was sent
/// to, as the request names it, and the reason the value is unusable.
///
/// RECORDED behavior for the text, and ONE template for every pagination-token refusal of
/// this service, so two reads cannot come to word the same class differently. The ENVELOPE it
/// travels in is the request-validation one ([`crate::scaffolded::Scaffolded::validation`]):
/// the token is request INPUT, judged before anything of the catalog is read.
pub fn pagination_token_exception_message(operation: &str, fault: NextTokenFault) -> String {
    format!(
        "Pagination token exception in operation '{operation}': {}",
        fault.reason()
    )
}

/// The operation a release-label page token is sent to, as the sentence above names it: the
/// operation shape's own name, which is also how the request names it on this service's one
/// protocol (`smithy_query(query="service_info")`: awsJson1_1).
pub const LIST_RELEASE_LABELS: &str = "ListReleaseLabels";

/// The filters a page token is bound to, rendered with each half's length ahead
/// of it so no two different filter pairs render the same string.
pub fn release_label_filter_fingerprint(
    prefix: Option<&str>,
    application: Option<&str>,
) -> String {
    let prefix = prefix.unwrap_or_default();
    let application = application.unwrap_or_default();
    format!(
        "{}:{prefix}|{}:{application}",
        prefix.len(),
        application.len()
    )
}

/// The separator between the filters a token is bound to and the label it resumes after.
///
/// A filter value carries whatever the caller sent, this one included, so the sealed cursor is
/// read by STRIPPING the fingerprint the request was made under rather than by splitting at the
/// first separator: no two filter pairs render one fingerprint, and none renders a prefix of
/// another — each half is rendered behind its own length, which differs as soon as the value
/// does ([`release_label_filter_fingerprint`]).
const CURSOR_SEPARATOR: char = '/';

/// The alphabet a `NextToken` or a `Marker` of this service is rendered in: base64's URL-safe
/// one, WITH its padding.
///
/// A continuation token is handed back to the caller and sent on to the next call — in a
/// body, in a query string, in a saved page a client copies — so Amazon EMR renders it in
/// the alphabet that needs no escaping anywhere: `-` and `_` where the standard alphabet
/// writes `+` and `/`, and the padding that keeps the value a whole number of base64 quanta.
/// The CODEC is the maintained base64 implementation this workspace already locks, not a
/// translation written here.
///
/// `pub` so every listing of this service that renders a token renders it the one way — the
/// sealed release-label token below and the bootstrap-action marker
/// ([`super::encode_bootstrap_action_marker`]) — rather than each choosing an alphabet.
pub const PAGE_TOKEN_ALPHABET: ::base64::engine::general_purpose::GeneralPurpose =
    ::base64::engine::general_purpose::URL_SAFE;

/// The opaque token that resumes a `fingerprint`-filtered listing after the
/// release label `cursor`, sealed under this store's own secret and rendered in the
/// alphabet every token of this service travels in ([`PAGE_TOKEN_ALPHABET`]).
pub fn encode_release_label_token(
    key: &::service_common::page_tokens::PageTokenKey,
    fingerprint: &str,
    cursor: &str,
) -> String {
    ::base64::Engine::encode(
        &PAGE_TOKEN_ALPHABET,
        key.seal(&format!("{fingerprint}{CURSOR_SEPARATOR}{cursor}")),
    )
}

/// The release label a token resumes after, or why the token cannot be used: a value this
/// store did not seal, or one carrying filters other than `fingerprint`.
///
/// The seal is what tells the two apart: a cursor that opens under this store's key is one
/// this listing minted, so one that does not carry `fingerprint` was minted for another
/// filter pair.
pub fn decode_release_label_token(
    key: &::service_common::page_tokens::PageTokenKey,
    token: &str,
    fingerprint: &str,
) -> Result<String, NextTokenFault> {
    let bytes = ::base64::Engine::decode(&PAGE_TOKEN_ALPHABET, token)
        .map_err(|_not_this_services_token| NextTokenFault::Undecodable)?;
    let sealed = key.unseal(&bytes).ok_or(NextTokenFault::Undecodable)?;
    sealed
        .strip_prefix(fingerprint)
        .and_then(|rest| rest.strip_prefix(CURSOR_SEPARATOR))
        .map(str::to_string)
        .ok_or(NextTokenFault::FiltersChanged)
}

#[cfg(test)]
mod tests {
    use super::*;
    use ::service_common::page_tokens::PageTokenKey;

    /// RULE: a token opens to the position it was minted for only under the key that sealed it
    /// and the filters it was minted with; every other value is refused, and which of the two
    /// faults it is refused for is what tells an altered token from a replayed one.
    ///
    /// The rows span the filter pairs a listing is walked under (neither filter, each alone,
    /// both, and one carrying the separator the sealed cursor is read around), the token's own
    /// bytes (intact, one character changed in the middle, truncated, not base64 at all,
    /// empty), and the key it is read back under (the issuing store's and another store's).
    #[test]
    fn a_page_token_opens_only_under_its_own_key_and_filters() {
        let key = PageTokenKey::new();
        let another_store = PageTokenKey::new();
        /// One `(Prefix, Application)` filter pair, as one walk of the listing is made
        /// under.
        type Filters = (Option<&'static str>, Option<&'static str>);
        // (case, the filters the token was minted under, the filters it is read back under)
        let filter_pairs: Vec<(&str, Filters, Filters)> = vec![
            ("no filters either way", (None, None), (None, None)),
            (
                "the same prefix both times",
                (Some("emr-6"), None),
                (Some("emr-6"), None),
            ),
            (
                "the same application both times",
                (None, Some("spark@3.3.0")),
                (None, Some("spark@3.3.0")),
            ),
            (
                "both filters both times",
                (Some("emr-7"), Some("hive")),
                (Some("emr-7"), Some("hive")),
            ),
            (
                "a filter carrying the separator the cursor is read around",
                (Some("emr-6/7"), Some("spark/3")),
                (Some("emr-6/7"), Some("spark/3")),
            ),
        ];
        for (case, minted_under, read_under) in filter_pairs {
            let minted = release_label_filter_fingerprint(minted_under.0, minted_under.1);
            let read = release_label_filter_fingerprint(read_under.0, read_under.1);
            let token = encode_release_label_token(&key, &minted, "emr-6.15.0");
            let opened = decode_release_label_token(&key, &token, &read);
            assert_eq!(
                opened,
                Ok("emr-6.15.0".to_string()),
                "case {case:?}: expected the position the token was minted for, got {opened:?}"
            );
            // Nothing of the position is readable in the token itself.
            assert!(
                !token.contains("emr-6.15.0"),
                "case {case:?}: the position must not be readable in {token:?}"
            );
        }

        // A token minted under one filter pair, read back under another: the filters changed.
        // The second row is a pair carrying the separator, where splitting the opened cursor
        // at its first separator would have landed inside the filters.
        for (case, minted_under, read_under) in [
            (
                "a token replayed under another prefix",
                (Some("emr-6"), None),
                (Some("emr-7"), None),
            ),
            (
                "a token replayed under another prefix carrying the separator",
                (Some("emr-6/7"), None),
                (Some("emr-6/8"), None),
            ),
        ] {
            let issued_for = release_label_filter_fingerprint(minted_under.0, minted_under.1);
            let replayed_under = release_label_filter_fingerprint(read_under.0, read_under.1);
            let token = encode_release_label_token(&key, &issued_for, "emr-6.15.0");
            let opened = decode_release_label_token(&key, &token, &replayed_under);
            assert_eq!(
                opened,
                Err(NextTokenFault::FiltersChanged),
                "case {case:?}: expected the changed-filters fault, got {opened:?}"
            );
        }

        let issued_for = release_label_filter_fingerprint(Some("emr-6"), None);
        let token = encode_release_label_token(&key, &issued_for, "emr-6.15.0");

        // Every value this store did not seal: the token with its middle character changed,
        // a truncated one, a value that is not base64 at all, an empty one, and the intact
        // token read back under another store's key.
        let mut altered: Vec<char> = token.chars().collect();
        let middle = altered.len() / 2;
        altered[middle] = if altered[middle] == 'A' { 'B' } else { 'A' };
        let altered: String = altered.into_iter().collect();
        let truncated: String = token.chars().take(token.chars().count() / 2).collect();
        for (case, value, under) in [
            ("the token with its middle character changed", &altered, &key),
            ("a truncated token", &truncated, &key),
            ("a value that is not base64", &"not a token".to_string(), &key),
            ("an empty token", &String::new(), &key),
            ("the intact token under another store's key", &token, &another_store),
        ] {
            let opened = decode_release_label_token(under, value, &issued_for);
            assert_eq!(
                opened,
                Err(NextTokenFault::Undecodable),
                "case {case:?}: expected the decryption fault, got {opened:?}"
            );
        }
    }

    /// RULE: a continuation token this service hands back — a sealed `NextToken` or a
    /// listing's `Marker` — is rendered in base64's URL-safe alphabet, padded, so it carries
    /// nothing a query string, a body or a saved page would have to escape; and it still opens
    /// to the position it was minted for.
    ///
    /// The rows span what the rendering generalises over: WHICH listing minted the token (the
    /// sealed release-label one and the bootstrap-action marker), the length of the cursor in
    /// it (so the token falls on each of base64's three padding cases), the filters or the
    /// cluster it is bound to, and a cursor carrying the characters a release label is written
    /// with. Every token of a fresh store is asserted too, so the alphabet cannot come from
    /// one lucky key.
    #[test]
    fn a_next_token_is_rendered_in_the_url_safe_alphabet() {
        /// The characters base64's URL-safe alphabet draws a token from, and its padding.
        fn is_url_safe_base64(token: &str) -> bool {
            token
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_' || c == '=')
        }

        /// Both halves of the rendering, asserted of one token.
        fn assert_rendered(case: &str, token: &str) {
            assert!(
                is_url_safe_base64(token),
                "case {case:?}: expected a URL-safe base64 token, got {token:?}"
            );
            assert!(
                token.len().is_multiple_of(4),
                "case {case:?}: expected a padded token, got {token:?} of {} characters",
                token.len()
            );
        }

        /// One `(Prefix, Application)` filter pair a walk of the listing is made under, as
        /// the rows below carry one.
        type Filters = (Option<&'static str>, Option<&'static str>);
        // (case, the filters the token is minted under, the position it resumes after)
        let rows: Vec<(&str, Filters, &str)> = vec![
            ("no filters, a short label", (None, None), "emr-7.0.0"),
            (
                "a prefix filter, one character longer",
                (Some("emr-6"), None),
                "emr-6.15.0",
            ),
            (
                "an application filter, one character longer again",
                (None, Some("spark")),
                "emr-6.15.00",
            ),
            (
                "both filters, over a label with no body at all",
                (Some("emr-7"), Some("hive")),
                "",
            ),
        ];
        // Several stores, since the seal is keyed: the alphabet is the rendering's, not one
        // key's.
        for store in 0..4 {
            let key = PageTokenKey::new();
            for (case, filters, cursor) in &rows {
                let case = format!("{case} (store {store})");
                let fingerprint = release_label_filter_fingerprint(filters.0, filters.1);
                let token = encode_release_label_token(&key, &fingerprint, cursor);
                assert_rendered(&case, &token);
                let opened = decode_release_label_token(&key, &token, &fingerprint);
                assert_eq!(
                    opened,
                    Ok((*cursor).to_string()),
                    "case {case:?}: expected the position the token was minted for, got \
                     {opened:?}"
                );
            }
        }

        // The other listing that renders a token of its own: the bootstrap-action marker,
        // over cluster ids of two widths and positions of one, two and three digits, so its
        // tokens fall on each padding case too.
        for cluster_id in ["j-ABCDEFGHIJKLM", "j-1A2B3C4D5E6F7G8H9"] {
            for cursor in [0_usize, 7, 42, 100] {
                let case = format!("the bootstrap-action marker of {cluster_id} at {cursor}");
                let marker = crate::state::encode_bootstrap_action_marker(cluster_id, cursor);
                assert_rendered(&case, &marker);
                let resumed = crate::state::decode_bootstrap_action_marker(&marker, cluster_id);
                assert_eq!(
                    resumed,
                    Some(cursor),
                    "case {case:?}: expected the position the marker was minted for, got \
                     {resumed:?}"
                );
            }
        }
    }

    /// RULE: the sentence states the operation the token was sent to and the reason that
    /// tells the two faults apart.
    #[test]
    fn the_pagination_token_sentence_states_the_operation_and_the_reason() {
        for (case, fault, expected) in [
            (
                "an altered token",
                NextTokenFault::Undecodable,
                "Pagination token exception in operation 'ListReleaseLabels': decryption error",
            ),
            (
                "a token replayed with other filters",
                NextTokenFault::FiltersChanged,
                "Pagination token exception in operation 'ListReleaseLabels': filter \
                 parameters changed in the request",
            ),
        ] {
            let said = pagination_token_exception_message(LIST_RELEASE_LABELS, fault);
            assert_eq!(
                said, expected,
                "case {case:?}: expected {expected:?}, got {said:?}"
            );
        }
    }
}
