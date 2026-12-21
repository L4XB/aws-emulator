// SPDX-License-Identifier: CC0-1.0

//! The OPAQUE `NextToken` the CIDR collection listings hand back, and the position this
//! service reads back out of one.
//!
//! `ListCidrBlocks`, `ListCidrCollections` and `ListCidrLocations` each document their token
//! as "An opaque pagination token to indicate where the service is to begin enumerating
//! results"
//! (`smithy_query(query="doc",shape="ListCidrLocationsRequest",member="NextToken")`), and
//! opaque is a promise about what the value IS: a caller hands it back verbatim and reads
//! nothing out of it. A token spelled as the cursor itself — the name, id or block the next
//! page resumes at — breaks that promise twice over: it publishes a record of the collection
//! on a member that is not part of the data, and it lets any caller assemble a token for a
//! position the service never offered, out of values it already holds.
//!
//! So the position travels SEALED under the issuing store's own secret
//! ([`::service_common::page_tokens::PageTokenKey`], the one home this tree has for a
//! continuation token's authenticator): the service reads its own position back with no page
//! kept on the side, nothing of the position is readable in the token, and a value this store
//! did not seal names no position at all — which is what the listings refuse a token they
//! never minted on.
//!
//! A cursor names a position in ONE sequence, so the sealed value carries the SEQUENCE it
//! belongs to as well (the collection a location or a block is of, the account a collection
//! is of): a token minted for one listing therefore names no page of another, instead of
//! seeking into an order the position means nothing in. The sequence travels as a digest of
//! its name rather than verbatim, so the LENGTH of an issued token is a property of this
//! service and not of the request that asked for it — these listings accept a token of at
//! most [`crate::service::pagination_token_bound::MAX_TOKEN_LENGTH`] characters, and a token
//! they hand out has to be one they accept back.
//!
//! The rendering is the canonical base64 one ([`::aws_smithy_types::base64`], the codec this
//! workspace renders every opaque value with), padding included — the form an AWS
//! continuation token takes on the wire.

use ::service_common::page_tokens::{scope_digest_bytes, PageTokenKey};

/// How many bytes of the sequence's digest the sealed cursor carries: the leading eight of
/// [`scope_digest_bytes`], rendered as the sixteen hexadecimal digits below.
///
/// Fewer than the whole digest, because the token is bounded (see the module docs) and eight
/// bytes identify the sequence as exactly as the digest does up to the chance two sequences
/// agree in that many bytes.
const SEQUENCE_DIGEST_BYTES: usize = 8;

/// The separator between the sequence a token belongs to and the position it resumes at.
///
/// The sequence renders as a FIXED-WIDTH digest, so the cursor is read by stripping that
/// width rather than by splitting at the separator: a position carrying the separator itself
/// is still read whole.
const CURSOR_SEPARATOR: char = '\u{1f}';

/// The sequence `scope` identifies, as the sealed cursor carries it.
fn sequence_of(scope: &str) -> String {
    let digest = scope_digest_bytes(scope);
    ::hex::encode(&digest[..SEQUENCE_DIGEST_BYTES])
}

/// The opaque `NextToken` a listing of `scope` hands back to resume at `cursor`.
///
/// `scope` names the sequence being paged — the collection whose locations or blocks are
/// listed, or the account whose collections are — and `cursor` the position in it the next
/// page starts at, in whatever spelling that listing resumes on.
#[must_use]
pub fn opaque_page_token(key: &PageTokenKey, scope: &str, cursor: &str) -> String {
    ::aws_smithy_types::base64::encode(
        key.seal(&format!("{}{CURSOR_SEPARATOR}{cursor}", sequence_of(scope))),
    )
}

/// The position a token of the listing of `scope` resumes at, or `None` for any value this
/// store did not seal for that sequence: a value that is not base64, one whose seal does
/// not open, one sealed under another store's key, and one minted for another sequence.
///
/// The listing refuses such a token rather than restarting its walk at some other position.
#[must_use]
pub fn opaque_page_cursor(key: &PageTokenKey, scope: &str, token: &str) -> Option<String> {
    // A token travels back on a QUERY parameter, and the reader that decodes a query value
    // maps `+` to a space (the form encoding a query string shares its grammar with), so a
    // caller that hands the token back without encoding it is read with that mapping undone
    // before the value is decoded.
    let presented = token.replace(' ', "+");
    let opened = key.unseal(&::aws_smithy_types::base64::decode(&presented).ok()?)?;
    opened
        .strip_prefix(&sequence_of(scope))
        .and_then(|rest| rest.strip_prefix(CURSOR_SEPARATOR))
        .map(str::to_string)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: a token resumes at the position it was minted for, under the key that sealed it
    /// and the sequence it was minted for, and at nothing else — and the position is not
    /// readable in it.
    ///
    /// The rows span what the rule generalises over: the spelling of the position (a location
    /// name, a collection id, the location-and-block pair the block listing resumes on, one
    /// carrying the separator the cursor is read around, and the empty position), the
    /// sequence it belongs to, and the key it is read back under.
    #[test]
    fn a_position_round_trips_only_under_its_own_key_and_sequence() {
        let key = PageTokenKey::new();
        let another_store = PageTokenKey::new();
        let scope = "cidrcollection/11111111-2222-3333-4444-555555555555/locations";
        let another_scope = "cidrcollection/99999999-8888-7777-6666-555555555555/locations";
        for cursor in [
            "",
            "site-b",
            "11111111-2222-3333-4444-555555555555",
            "edge_a|10.0.0.0/24",
            "a\u{1f}b",
        ] {
            let token = opaque_page_token(&key, scope, cursor);
            assert_eq!(
                opaque_page_cursor(&key, scope, &token).as_deref(),
                Some(cursor),
                "case {cursor:?}: expected the position the token was minted for"
            );
            assert!(
                cursor.is_empty() || !token.contains(cursor),
                "case {cursor:?}: the position must not be readable in {token:?}"
            );
            // The token the listings hand out is one they accept back: it stays inside the
            // length those APIs accept.
            assert!(
                token.chars().count()
                    <= crate::service::pagination_token_bound::MAX_TOKEN_LENGTH,
                "case {cursor:?}: an issued token must stay inside the accepted length, got \
                 {} characters",
                token.chars().count()
            );
            // A token travelling in a query parameter is read back as the value it was
            // handed out as, whichever of the two ways a client encodes it.
            assert_eq!(
                opaque_page_cursor(&key, scope, &token.replace('+', " ")).as_deref(),
                Some(cursor),
                "case {cursor:?}: a token handed back unencoded must still name its position"
            );
            assert_eq!(
                opaque_page_cursor(&key, another_scope, &token),
                None,
                "case {cursor:?}: a token of another sequence names no position here"
            );
            assert_eq!(
                opaque_page_cursor(&another_store, scope, &token),
                None,
                "case {cursor:?}: another store's key must open nothing"
            );
        }

        // Every value this store did not seal: the cursor in the clear, a value that is not
        // base64url at all, an empty one, and a minted token with one character changed.
        let token = opaque_page_token(&key, scope, "site-b");
        let mut altered: Vec<char> = token.chars().collect();
        let middle = altered.len() / 2;
        altered[middle] = if altered[middle] == 'A' { 'B' } else { 'A' };
        let altered: String = altered.into_iter().collect();
        for (case, value) in [
            ("the position in the clear", "site-b".to_string()),
            ("a value that is not base64", "not.a.token".to_string()),
            ("an empty value", String::new()),
            ("a minted token with a character changed", altered),
        ] {
            assert_eq!(
                opaque_page_cursor(&key, scope, &value),
                None,
                "case {case:?}: expected no position for {value:?}"
            );
        }
    }
}
