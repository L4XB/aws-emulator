// SPDX-License-Identifier: CC0-1.0

//! What every route that serves an ADDRESS this service published has in common: what
//! makes a request one of those opens, and how it reads that address's path.
//!
//! Two addresses are served this way — the media of a brand-profile attribute
//! ([`super::brand_profile_attribute_media`]) and the document of an agreement
//! ([`super::agreement_document`]) — and both are reached the same way: a client follows
//! a URL this service signed, so the request names no modelled operation and carries its
//! authentication in the query the signer wrote.
//!
//! ONE copy of those two readings, so a change to either of them — how a segment is
//! decoded, which query fields make a request a presigned one — reaches every address
//! this service publishes rather than one of them.

use smithy_server_runtime::http;

/// The method such an address is opened on, which is the method it is signed for.
pub const FETCH_METHOD: &str = "GET";

/// Whether `uri` carries the SigV4 query authentication of a presigned request: the
/// credential scope and the signature [`smithy_server_runtime::UrlSigner`] puts on a URL
/// it signs.
///
/// Presence is all this reads, and all it has to: the framework's own request
/// authentication is what VERIFIES such a request before any route runs — the signature
/// over the method, the path and the query, and the `X-Amz-Expires` window the signer
/// wrote, a URL past which is refused. What this test adds is that nothing which is not a
/// presigned request is served from these paths at all, so an address this service
/// published is reached only through the URL it signed for it.
pub fn is_presigned(uri: &str) -> bool {
    const PRESIGNED_FIELDS: [&str; 2] = ["X-Amz-Credential", "X-Amz-Signature"];
    let query = uri.split_once('?').map(|(_, query)| query).unwrap_or("");
    PRESIGNED_FIELDS.iter().all(|field| {
        query.split('&').any(|pair| {
            pair.split_once('=')
                .is_some_and(|(name, _)| name.eq_ignore_ascii_case(field))
        })
    })
}

/// The path segments of `uri`, percent-decoded — the same view of a path the signer built
/// the URL from, so a name that had to be encoded names the same thing here as it does in
/// the store.
pub fn decoded_segments(uri: &str) -> Vec<String> {
    uri.parse::<http::Uri>()
        .map(|parsed| {
            parsed
                .path()
                .strip_prefix('/')
                .unwrap_or_default()
                .split('/')
                .map(smithy_server_runtime::percent_decode)
                .collect()
        })
        .unwrap_or_default()
}
