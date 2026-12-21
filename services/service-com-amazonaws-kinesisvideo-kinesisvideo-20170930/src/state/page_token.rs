// SPDX-License-Identifier: CC0-1.0

//! The opaque `NextToken` codec this service's paginated listings share.
//!
//! Every listing here resumes from the key of the last item it returned, carried in an
//! opaque token: the token is the base64 of a listing-specific marker followed by that
//! key, and reading one back requires the marker and yields the key. Base64 because
//! `NextToken`'s modeled `@pattern` is `^[a-zA-Z0-9+/=]*$` — exactly the standard base64
//! alphabet — so an encoded key of any shape satisfies it; the codec is
//! `aws_smithy_types::base64`, already in this crate's dependency tree.
//!
//! The marker is what makes a token verifiable: a string that merely happens to be
//! base64 is not a resume point, and the marker is DISTINCT per listing, so a token one
//! listing minted is not a resume point for another. That distinction is the only thing
//! that differs between the listings, so it is this type's one parameter rather than a
//! reason for each listing to spell the codec out again.
//!
//! It lives beside the store whose index keys those tokens carry, because `src/ops/`
//! holds one file per operation and this is shared by four of them.
//!
//! The other half of the same pagination lives here too: [`page_bound`], how many items
//! one page of a listing carries. The listings differ in it only by the default
//! documented on each one's own `MaxResults` member, so that default is its one parameter
//! for the same reason the marker is the codec's.

/// How many items one page of a listing carries: the `MaxResults` the request named, or,
/// when it named none, the default documented on THAT listing's own `MaxResults` member.
///
/// Every paginated listing of this service takes its page under this one bound and differs
/// only in `documented_default`, so a listing states its page bound by calling this with
/// its own default rather than by spelling the bound out again.
///
/// The floor of one is what keeps the answer a page bound: every `MaxResults` member here
/// is modeled with a `@range` minimum of at least one, so a request naming less is refused
/// before a handler sees it, and a bound of zero is not something a listing can be asked
/// for.
#[must_use]
pub fn page_bound(max_results: Option<i32>, documented_default: i32) -> usize {
    usize::try_from(max_results.unwrap_or(documented_default))
        .unwrap_or(1)
        .max(1)
}

/// A `NextToken` that is not one the listing it was handed to ever issued, so it names
/// no resume point in that listing.
///
/// The ONE failure reading a token can end in, which each listing states as its own
/// modeled `InvalidArgumentException`: the exception is per operation, the decision is
/// not.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NotThisListingsToken;

/// The `NextToken` codec of ONE listing, identified by the marker its tokens carry.
///
/// Construct it once per listing as a `const` beside that listing's handler
/// (`PageTokenCodec::with_marker("…")`) and mint and read every token of that listing
/// through it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PageTokenCodec {
    /// The marker this listing's tokens carry, ahead of the resume key.
    marker: &'static str,
}

impl PageTokenCodec {
    /// The codec of a listing whose tokens carry `marker` ahead of the resume key.
    #[must_use]
    pub const fn with_marker(marker: &'static str) -> Self {
        Self { marker }
    }

    /// Mint the opaque `NextToken` that resumes this listing after `resume_key` — the
    /// key of the last item the page carried.
    #[must_use]
    pub fn encode(&self, resume_key: &str) -> String {
        ::aws_smithy_types::base64::encode(format!("{}{resume_key}", self.marker))
    }

    /// The resume key an opaque `NextToken` carries, or `None` when the token is not one
    /// this listing issued — it is not base64, it is not UTF-8, or it carries no marker
    /// of this listing's.
    #[must_use]
    pub fn decode(&self, token: &str) -> Option<String> {
        let decoded = String::from_utf8(::aws_smithy_types::base64::decode(token).ok()?).ok()?;
        decoded.strip_prefix(self.marker).map(str::to_string)
    }

    /// Where this listing resumes for the `NextToken` a request carried: nothing to
    /// resume after (start from the beginning) when the request named no token or the
    /// modeled empty one, the resume key a token of this listing's carries, or
    /// [`NotThisListingsToken`] for a token this listing never issued.
    ///
    /// This is the whole reading of a `NextToken`, so a listing states what a token is
    /// worth by calling this rather than by spelling the decision out again; all that is
    /// left to the handler is wording the one failure as its own modeled error.
    pub fn resume_after(
        &self,
        token: Option<&str>,
    ) -> Result<Option<String>, NotThisListingsToken> {
        match carried(token) {
            None => Ok(None),
            Some(token) => self.decode(token).map(Some).ok_or(NotThisListingsToken),
        }
    }
}

/// The same reading for a listing that is NEVER truncated: it mints no token at all, so
/// the modeled "start from the beginning" value is the only one that names a point in
/// it and every other token is one it never issued.
///
/// It takes no codec because such a listing has no marker to verify a token under —
/// there is no token of its own to tell from another's.
pub fn untruncated_listing_start(token: Option<&str>) -> Result<(), NotThisListingsToken> {
    match carried(token) {
        None => Ok(()),
        Some(_) => Err(NotThisListingsToken),
    }
}

/// The token a request actually carries, which is the ONE statement of what an empty
/// token means: `NextToken` has a minimum length of 0, so an absent token and an empty
/// one are the same "start from the beginning" value and neither is a resume point to
/// read.
fn carried(token: Option<&str>) -> Option<&str> {
    token.filter(|token| !token.is_empty())
}

#[cfg(test)]
mod tests {
    use super::{page_bound, untruncated_listing_start, NotThisListingsToken, PageTokenCodec};

    /// The default each of this service's listings documents on its own `MaxResults`
    /// member, from `smithy_query(query="doc", shape="<Input>", member="MaxResults")`:
    /// 10,000 streams, 500 signaling channels, 5 edge-agent configurations, and the one
    /// mapped-resource item `MappedResourceConfigurationListLimit`'s `@range(min: 1,
    /// max: 1)` allows.
    const DOCUMENTED_DEFAULTS: &[i32] = &[10_000, 500, 5, 1];

    /// RULE: one page of a listing carries as many items as the request's `MaxResults`
    /// names, or as that listing's own documented default when it names none, never fewer
    /// than one.
    ///
    /// The rows differ along the bound the request carries: absent, the smallest bound any
    /// of these members models, intermediate ones, the largest, and values no modeled
    /// `@range` admits (zero and negatives, which the boundary validator refuses before a
    /// handler sees them).
    #[test]
    fn a_page_is_bounded_by_max_results_or_the_listings_documented_default() {
        for documented_default in DOCUMENTED_DEFAULTS {
            let expected_default =
                usize::try_from(*documented_default).expect("a documented default is positive");
            assert_eq!(
                page_bound(None, *documented_default),
                expected_default,
                "case (default {documented_default}, no MaxResults): expected the documented \
                 default, got {}",
                page_bound(None, *documented_default)
            );

            for named in [1_i32, 2, 7, 10, 500, 10_000] {
                let bound = page_bound(Some(named), *documented_default);
                assert_eq!(
                    bound,
                    usize::try_from(named).expect("a named bound is positive"),
                    "case (default {documented_default}, MaxResults {named}): expected the \
                     named bound, got {bound}"
                );
            }

            for refused in [0_i32, -1, i32::MIN] {
                let bound = page_bound(Some(refused), *documented_default);
                assert_eq!(
                    bound, 1,
                    "case (default {documented_default}, MaxResults {refused}): expected a \
                     page bound of at least one, got {bound}"
                );
            }
        }
    }

    /// The markers this service's listings mint their tokens with, one per listing.
    const MARKERS: &[&str] = &[
        "kinesisvideo/streams/v1/",
        "kinesisvideo/signalingchannels/v1/",
        "kinesisvideo/mappedresources/v1/",
        "kinesisvideo/edge-agent-configurations/v1/",
    ];

    /// Resume keys of the shapes the listings carry: a name, an ARN, the empty key, and
    /// keys whose own bytes are not base64-safe.
    const KEYS: &[&str] = &[
        "",
        "a",
        "stream-0001",
        "arn:aws:kinesisvideo:us-east-1:000000000000:stream/s/1700000000000",
        "name with spaces/and+slashes=",
        "名前",
    ];

    #[test]
    fn a_minted_token_round_trips_to_its_resume_key() {
        for marker in MARKERS {
            let codec = PageTokenCodec::with_marker(marker);
            for key in KEYS {
                let token = codec.encode(key);
                assert!(
                    token
                        .chars()
                        .all(|c| c.is_ascii_alphanumeric() || c == '+' || c == '/' || c == '='),
                    "case ({marker:?}, {key:?}): a token must satisfy NextToken's pattern, got \
                     {token:?}"
                );
                assert_eq!(
                    codec.decode(&token).as_deref(),
                    Some(*key),
                    "case ({marker:?}, {key:?}): expected the resume key back, got {:?}",
                    codec.decode(&token)
                );
            }
        }
    }

    #[test]
    fn a_token_of_another_listing_is_not_a_resume_point() {
        for marker in MARKERS {
            let codec = PageTokenCodec::with_marker(marker);
            for other in MARKERS.iter().filter(|other| *other != marker) {
                let foreign = PageTokenCodec::with_marker(other).encode("stream-0001");
                assert_eq!(
                    codec.decode(&foreign),
                    None,
                    "case ({marker:?} reading {other:?}'s token): expected no resume key, got {:?}",
                    codec.decode(&foreign)
                );
            }
        }
    }

    #[test]
    fn a_token_this_listing_never_minted_is_refused() {
        let codec = PageTokenCodec::with_marker(MARKERS[0]);
        // Not base64 at all, base64 of a bare resume key with no marker, and base64 of
        // bytes that are not UTF-8.
        for token in [
            "a".to_string(),
            ::aws_smithy_types::base64::encode("stream-0001"),
            ::aws_smithy_types::base64::encode([0xff_u8, 0xfe].as_slice()),
        ] {
            assert_eq!(
                codec.decode(&token),
                None,
                "case {token:?}: expected no resume key, got {:?}",
                codec.decode(&token)
            );
        }
    }

    /// RULE: reading a `NextToken` has exactly three answers — start from the beginning,
    /// resume after the key the token carries, or "not a token of this listing" — and an
    /// absent token and the modeled empty one are the same start, whether the listing
    /// mints tokens at all or not.
    #[test]
    fn reading_a_next_token_answers_start_resume_or_not_this_listings() {
        for marker in MARKERS {
            let codec = PageTokenCodec::with_marker(marker);

            // Absent and empty are the one "start from the beginning" value, in every
            // listing — the truncating kind and the kind that mints no token at all.
            for carried in [None, Some("")] {
                assert_eq!(
                    codec.resume_after(carried),
                    Ok(None),
                    "case ({marker:?}, {carried:?}): expected the beginning, got {:?}",
                    codec.resume_after(carried)
                );
                assert_eq!(
                    untruncated_listing_start(carried),
                    Ok(()),
                    "case (an untruncated listing, {carried:?}): expected the beginning, \
                     got {:?}",
                    untruncated_listing_start(carried)
                );
            }

            // A token of this listing's resumes it after the key it carries; a listing
            // that mints none has no key to resume on, so the same token names nothing.
            for key in KEYS {
                let token = codec.encode(key);
                assert_eq!(
                    codec.resume_after(Some(&token)),
                    Ok(Some((*key).to_string())),
                    "case ({marker:?}, {key:?}): expected a resume after the key, got {:?}",
                    codec.resume_after(Some(&token))
                );
                assert_eq!(
                    untruncated_listing_start(Some(&token)),
                    Err(NotThisListingsToken),
                    "case (an untruncated listing, {key:?}): expected no token of its own, \
                     got {:?}",
                    untruncated_listing_start(Some(&token))
                );
            }

            // Anything else is a token this listing never issued: every OTHER listing's
            // token, base64 carrying no marker, and a string that is not base64.
            let strangers: Vec<String> = MARKERS
                .iter()
                .filter(|other| *other != marker)
                .map(|other| PageTokenCodec::with_marker(other).encode("a"))
                .chain([
                    ::aws_smithy_types::base64::encode("stream-0001"),
                    "a".to_string(),
                ])
                .collect();
            for token in &strangers {
                assert_eq!(
                    codec.resume_after(Some(token)),
                    Err(NotThisListingsToken),
                    "case ({marker:?}, {token:?}): expected no token of this listing's, \
                     got {:?}",
                    codec.resume_after(Some(token))
                );
                assert_eq!(
                    untruncated_listing_start(Some(token)),
                    Err(NotThisListingsToken),
                    "case (an untruncated listing, {token:?}): expected no token of its \
                     own, got {:?}",
                    untruncated_listing_start(Some(token))
                );
            }
        }
    }
}
