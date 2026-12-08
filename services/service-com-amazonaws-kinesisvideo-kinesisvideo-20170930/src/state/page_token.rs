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
}

#[cfg(test)]
mod tests {
    use super::PageTokenCodec;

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
}
