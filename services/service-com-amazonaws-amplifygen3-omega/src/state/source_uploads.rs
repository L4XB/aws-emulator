// SPDX-License-Identifier: CC0-1.0

//! Source uploads: the .zip artifact an app's source is deployed from, the presigned
//! destination its bytes are written to, and how a write to that destination is held to
//! the digest the source upload was created with.
//!
//! `CreateSourceUpload` "creates a source upload and returns a presigned URL for
//! uploading application source artifacts from .zip files"
//! (`smithy_query query="doc" shape="CreateSourceUpload"`), so a source upload is a
//! RESERVATION with two halves:
//!
//! * the record this module holds — the id the control plane addresses it by, the digest
//!   of the artifact it reserves, when it was created and when it expires;
//! * the destination the artifact's bytes are PUT to, which is an address of THIS
//!   emulator: its path ([`source_upload_zip_path`]) is query-presigned through the
//!   framework's URL signer ([`source_upload_zip_url`]), so following it reaches this
//!   service rather than a host only AWS serves.
//!
//! The destination's path binds no modelled operation, so a request that follows the URL
//! is claimed and served by `crate::service` — that is where the bytes of an upload are
//! written. What a write is held to lives here: a source upload reserves ONE artifact,
//! the one its `ZipUpload$Digest` names ("The digest of the uploaded .zip file.",
//! `smithy_query shape="ZipUploadRequest"`), so bytes that hash to anything else are not
//! the artifact that was reserved and are refused ([`digest_names_bytes`]).
//!
//! `GetSourceUpload` reports the SIZE of the artifact — "The size of the source upload,
//! in bytes." — which is read off the bytes this store holds
//! ([`SourceUpload::size_in_bytes`]) rather than off a counter, so the size a read
//! reports and the content the store kept cannot disagree.

use std::collections::BTreeMap;
use std::time::{Duration, SystemTime};

use crate::ops::types::ZipUpload;

use super::ComAmazonawsAmplifygen3OmegaState;

/// How long the presigned destination a source upload publishes stays usable.
///
/// A CHOSEN span, not a documented one: neither the model nor AWS states how long
/// `ZipUpload$UploadUrl` verifies for, only that the output reports the instant
/// ("The time at which the URL expires.", `smithy_query shape="ZipUpload"`). One hour is
/// long enough for a caller to upload the artifact it has just reserved, and short enough
/// that the URL is plainly a temporary grant rather than a standing one.
pub const SOURCE_UPLOAD_URL_VALIDITY: Duration = Duration::from_secs(60 * 60);

/// How long a source upload itself stays usable — the `UploadExpiresAt` every read of one
/// reports ("The time at which the upload expires.").
///
/// Also CHOSEN, and longer than [`SOURCE_UPLOAD_URL_VALIDITY`], because the two instants
/// are different members of the same output: the URL stops verifying first, and the
/// reservation the artifact belongs to outlives it.
pub const SOURCE_UPLOAD_WINDOW: Duration = Duration::from_secs(24 * 60 * 60);

/// The most source uploads this emulator holds at once.
///
/// A MEMORY BOUND, not an AWS quota: `CreateSourceUpload` is reachable by any caller and
/// each call reserves a record and a destination, so without a ceiling a request loop
/// grows this process without limit. Past it the create answers its own modelled
/// `ValidationException`, the only client-side channel that operation declares
/// (`smithy_query query="operation" operation="CreateSourceUpload"`).
pub const MAX_SOURCE_UPLOADS: usize = 200;

/// The most bytes ONE source upload's artifact may hold.
///
/// A memory bound of this emulator, for the same reason as [`MAX_SOURCE_UPLOADS`]: the
/// artifact is caller content kept in this process. It is applied BEFORE the body is kept.
pub const MAX_ZIP_BYTES: usize = 32 * 1024 * 1024;

/// The most bytes every source upload's artifact holds TOGETHER, so no number of
/// reservations grows this process past a fixed ceiling.
pub const MAX_STORED_ZIP_BYTES: usize = 64 * 1024 * 1024;

/// One source upload: the reservation `CreateSourceUpload` minted, and the artifact
/// written to the destination it published.
#[derive(Debug, Clone)]
pub struct SourceUpload {
    /// The id this upload is addressed by, and the key it is stored under.
    pub source_upload_id: String,
    /// The digest of the .zip file this upload reserves, exactly as the create request
    /// stated it. Every write to the destination is held to it.
    pub digest: String,
    /// The unguessable receipt in the destination's path, minted per upload, so no two
    /// source uploads share a destination.
    pub upload_token: String,
    /// The destination the artifact is written to, as the create published it. Reported
    /// by every read, so a read neither mints a second address nor changes the one a
    /// caller was handed.
    pub upload_url: String,
    /// When the upload was created.
    pub created_at: SystemTime,
    /// When the upload expires, [`SOURCE_UPLOAD_WINDOW`] after it was created.
    pub upload_expires_at: SystemTime,
    /// When the published destination stops verifying, [`SOURCE_UPLOAD_URL_VALIDITY`]
    /// after it was created.
    pub url_expires_at: SystemTime,
    /// The bytes written to the destination, empty until an upload lands there. The
    /// artifact itself, so the size a read reports is the size of what the store holds.
    pub zip: Vec<u8>,
}

impl SourceUpload {
    /// This upload's `ZipUpload` as a read reports it: the digest it reserves and the
    /// destination it published, with the instant that destination expires.
    pub fn reported_zip_upload(&self) -> ZipUpload {
        ZipUpload {
            digest: self.digest.clone(),
            upload_url: self.upload_url.clone(),
            url_expires_at: super::wire_timestamp(self.url_expires_at),
        }
    }

    /// The `SizeInBytes` a read reports: the length of the artifact this store holds,
    /// which is 0 until one is written (`SizeInBytes` is `@range(min: 0)`).
    pub fn size_in_bytes(&self) -> i64 {
        i64::try_from(self.zip.len()).unwrap_or(i64::MAX)
    }

    /// Whether the published destination has stopped verifying at `now`.
    pub fn url_has_expired(&self, now: SystemTime) -> bool {
        now >= self.url_expires_at
    }

    /// Whether `request_query` — the raw query string of a request to this upload's
    /// destination — presents the authorization this emulator SIGNED for that destination.
    ///
    /// The destination is a presigned URL, so the authorization a caller presents for it is
    /// the SigV4 query presentation the create published: the algorithm, the credential
    /// scope, the instant it was signed at, the window it stays valid for, the headers it
    /// covers, and the SIGNATURE computed over all of those under the emulator's own secret
    /// key. Every one of those fields must be the one this service published, which is what
    /// makes a caller presenting them a caller holding a URL this emulator signed: the
    /// signature cannot be produced without the key, and a presentation that changed any
    /// other field would need a different signature to go with it.
    ///
    /// The comparison is against the destination as published ([`Self::upload_url`]) rather
    /// than against a signature recomputed here, because the key that signed it belongs to
    /// the emulator and not to this store.
    pub fn authorizes_write(&self, request_query: &str) -> bool {
        let published = self
            .upload_url
            .split_once('?')
            .map(|(_, query)| query)
            .unwrap_or_default();
        PRESIGNED_AUTHORIZATION_FIELDS.iter().all(|field| {
            let presented = ::service_common::query_parameter(request_query, field);
            presented.is_some() && presented == ::service_common::query_parameter(published, field)
        })
    }
}

/// The query fields a SigV4 presigned request states its authorization in — the algorithm,
/// the credential scope, the signing instant, the validity window, the headers covered and
/// the signature itself (AWS General Reference, *Authenticating requests: using query
/// parameters*), which is also the set the framework's own URL signer writes.
const PRESIGNED_AUTHORIZATION_FIELDS: &[&str] = &[
    "X-Amz-Algorithm",
    "X-Amz-Credential",
    "X-Amz-Date",
    "X-Amz-Expires",
    "X-Amz-SignedHeaders",
    "X-Amz-Signature",
];

/// The destination a request path names: which source upload, and the receipt the path
/// carries for it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SourceUploadTarget {
    /// The source upload the destination belongs to.
    pub source_upload_id: String,
    /// The receipt minted for that upload's destination.
    pub token: String,
}

/// The path marker the destination of a source upload is published under, which the
/// model binds no operation to: every modelled path of a source upload is
/// `/source-uploads` or `/source-uploads/{SourceUploadId}`
/// (`smithy_query query="operation" operation="CreateSourceUpload,GetSourceUpload"`).
const ZIP_PATH_MARKER: &str = "zip";

/// The prefix every source-upload path of this service carries, modelled and published
/// alike.
const SOURCE_UPLOADS_PREFIX: &str = "/source-uploads/";

/// The path the artifact of the source upload `source_upload_id` is written to.
///
/// The receipt is part of the path rather than of the query so that it is covered by the
/// signature the destination carries, and so that a destination this emulator never
/// published resolves to nothing at all.
pub fn source_upload_zip_path(source_upload_id: &str, token: &str) -> String {
    format!("{SOURCE_UPLOADS_PREFIX}{source_upload_id}/{ZIP_PATH_MARKER}/{token}")
}

/// The destination `path` names, or `None` when it is not one this service publishes.
pub fn parse_source_upload_zip_path(path: &str) -> Option<SourceUploadTarget> {
    let rest = path.strip_prefix(SOURCE_UPLOADS_PREFIX)?;
    let mut segments = rest.split('/');
    let (Some(source_upload_id), Some(marker), Some(token), None) = (
        segments.next(),
        segments.next(),
        segments.next(),
        segments.next(),
    ) else {
        return None;
    };
    if marker != ZIP_PATH_MARKER || source_upload_id.is_empty() || token.is_empty() {
        return None;
    }
    Some(SourceUploadTarget {
        source_upload_id: source_upload_id.to_string(),
        token: token.to_string(),
    })
}

/// The URL the artifact of one source upload is written to: that upload's own path,
/// SigV4 query-presigned against the base URL this emulator is reached on.
///
/// `ZipUpload$UploadUrl` is "the presigned URL to upload the .zip file to", so the
/// address is signed through the framework's URL signer: that is what makes it both
/// presigned and an address of THIS emulator, and what lets the framework VERIFY the
/// signature of a request that follows it before anything is written.
///
/// `None` when the address cannot be signed. Nothing unsigned is published in its place: a
/// destination whose authorization could never be checked is not a destination, so the
/// create answers its modelled `InternalServerException` instead
/// ([`UPLOAD_URL_UNAVAILABLE_MESSAGE`]).
pub fn source_upload_zip_url(
    ctx: &::smithy_server_runtime::OperationContext<'_>,
    source_upload_id: &str,
    token: &str,
) -> Option<String> {
    let path = source_upload_zip_path(source_upload_id, token);
    let request = ::smithy_server_runtime::SignedUrlRequest::new(
        ::smithy_server_runtime::http::Method::PUT,
        ctx.identity().signing_name(),
        &path,
    );
    let signed = ctx
        .url_signer()
        .sign(request, SOURCE_UPLOAD_URL_VALIDITY)
        .ok()?;
    Some(signed.as_str().to_string())
}

/// The `InternalServerException` message for a create whose destination could not be
/// signed, which is the wording the model gives that error: "An internal error occurred.
/// Retry the request." (`smithy_query query="operation" operation="CreateSourceUpload"`).
pub const UPLOAD_URL_UNAVAILABLE_MESSAGE: &str =
    "An internal error occurred. Retry the request.";

/// A `SourceUploadId` for a new source upload: a version-4 UUID, which is inside the
/// shape's own `@length(1, 128)` and `@pattern(^[a-zA-Z0-9-]+$)`
/// (`smithy_query shape="SourceUploadId"`) and which no caller can predict.
pub fn mint_source_upload_id() -> String {
    ::uuid::Uuid::new_v4().hyphenated().to_string()
}

/// The receipt one destination carries: drawn the same way as the id, so a destination
/// cannot be guessed from the id of the upload it belongs to.
pub fn mint_upload_token() -> String {
    ::uuid::Uuid::new_v4().simple().to_string()
}

impl ComAmazonawsAmplifygen3OmegaState {
    /// The source upload `source_upload_id` addresses, or `None` when this store holds
    /// none under it.
    pub fn source_upload(&self, source_upload_id: &str) -> Option<&SourceUpload> {
        self.source_uploads.get(source_upload_id)
    }

    /// The source upload one published destination belongs to, for a caller about to
    /// write the artifact — `None` unless the receipt in the path is the one this store
    /// minted for that upload.
    pub fn source_upload_of_target(
        &mut self,
        target: &SourceUploadTarget,
    ) -> Option<&mut SourceUpload> {
        let upload = self.source_uploads.get_mut(&target.source_upload_id)?;
        (upload.upload_token == target.token).then_some(upload)
    }

    /// Whether THIS store published the destination `target` names.
    pub fn holds_source_upload_zip(&self, target: &SourceUploadTarget) -> bool {
        self.source_upload(&target.source_upload_id)
            .is_some_and(|upload| upload.upload_token == target.token)
    }

    /// How many artifact bytes this store holds apart from the one source upload
    /// `source_upload_id` names: what a write to that upload's destination is added to
    /// when [`MAX_STORED_ZIP_BYTES`] is applied.
    pub fn retained_zip_bytes_apart_from(&self, source_upload_id: &str) -> usize {
        self.source_uploads
            .iter()
            .filter(|(id, _)| id.as_str() != source_upload_id)
            .map(|(_, upload)| upload.zip.len())
            .sum()
    }
}

/// Every source upload this store holds, keyed by the id it is addressed by.
pub type SourceUploads = BTreeMap<String, SourceUpload>;

// =============================================================================
// Holding an artifact to the digest its source upload reserves
// =============================================================================

/// One digest function a stated digest can be taken under.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum DigestFunction {
    Md5,
    Sha1,
    Sha256,
}

/// The digest functions an artifact's stated digest is read under, and the labels a value
/// may name each of them by.
///
/// `Digest` is modelled as a string of 1 to 256 characters and nothing more
/// (`smithy_query shape="Digest"`), so WHICH function a value was taken under is not
/// modelled. This is therefore the emulator's own catalog, and it is the set AWS states
/// the content of an uploaded object under: the MD5 of a `Content-MD5` and the SHA-1 and
/// SHA-256 of the checksum headers an upload carries. A stated value that names its
/// function is read only under that one; a value that names none is read under each,
/// which is unambiguous because two functions do not produce one encoding of one
/// artifact.
const DIGEST_FUNCTIONS: &[(DigestFunction, &[&str])] = &[
    (DigestFunction::Md5, &["md5"]),
    (DigestFunction::Sha1, &["sha1", "sha-1"]),
    (DigestFunction::Sha256, &["sha256", "sha-256"]),
];

/// The characters a stated digest may separate a function label from the value with.
const LABEL_SEPARATORS: &[char] = &[':', '-', '='];

impl DigestFunction {
    /// The raw digest of `bytes` under this function.
    fn of(self, bytes: &[u8]) -> Vec<u8> {
        use ::sha2::Digest as _;
        match self {
            Self::Md5 => ::md5::Md5::digest(bytes).to_vec(),
            Self::Sha1 => ::sha1::Sha1::digest(bytes).to_vec(),
            Self::Sha256 => ::sha2::Sha256::digest(bytes).to_vec(),
        }
    }

    /// How many bytes a digest under this function is.
    fn digest_bytes(self) -> usize {
        match self {
            Self::Md5 => 16,
            Self::Sha1 => 20,
            Self::Sha256 => 32,
        }
    }

    /// The wording a store of objects refuses a write with when the bytes it carried are
    /// not the ones this function's stated digest was taken over.
    fn mismatch_message(self) -> &'static str {
        match self {
            // The `Content-MD5` class, which AWS words about what was RECEIVED.
            Self::Md5 => "The Content-MD5 you specified did not match what we received.",
            Self::Sha1 => "The SHA1 you specified did not match the calculated checksum.",
            Self::Sha256 => "The SHA256 you specified did not match the calculated checksum.",
        }
    }
}

/// Whether `digest` is a digest of `bytes` — that is, whether `bytes` are the artifact a
/// source upload stating that digest reserved.
///
/// The comparison is of the DIGEST, never of the text: the bytes are hashed under each
/// function the stated value can have been taken under ([`DIGEST_FUNCTIONS`]) and the
/// result is compared against the value in each encoding a digest travels in —
/// hexadecimal, in either case, and Base64, padded or not and in either alphabet — so the
/// same artifact verifies whichever form its digest was stated in.
pub fn digest_names_bytes(digest: &str, bytes: &[u8]) -> bool {
    // An entity tag is quoted and a stated digest often carries surrounding space;
    // neither is part of the value.
    let stated = digest.trim().trim_matches('"');
    let (named, value) = stated_function(stated);
    DIGEST_FUNCTIONS
        .iter()
        .filter(|(function, _)| named.is_none_or(|stated| stated == *function))
        .any(|(function, _)| encodes(&function.of(bytes), value))
}

/// The function a stated digest NAMES and the value after that label, or `None` and the
/// whole value for one that names no function.
fn stated_function(stated: &str) -> (Option<DigestFunction>, &str) {
    let lowercase = stated.to_ascii_lowercase();
    for (function, labels) in DIGEST_FUNCTIONS {
        for label in *labels {
            for separator in LABEL_SEPARATORS {
                let prefix = format!("{label}{separator}");
                if lowercase.starts_with(&prefix) {
                    return (Some(*function), &stated[prefix.len()..]);
                }
            }
        }
    }
    (None, stated)
}

/// The wording a refusal of bytes that are not the reserved artifact carries, for a
/// reservation whose digest is `digest`.
///
/// Which sentence AWS words such a refusal with depends on WHICH digest the caller stated,
/// so it is chosen from the same reading of the stated value the check itself uses: the
/// function its label names, or — for a value that names none — the function whose digest
/// is the width the value encodes, since hexadecimal is two characters per byte and Base64
/// four per three. A value that is no encoding of any of them gets the sentence of the
/// function most artifacts are stated under.
pub fn digest_mismatch_message(digest: &str) -> &'static str {
    let stated = digest.trim().trim_matches('"');
    let (named, value) = stated_function(stated);
    named
        .or_else(|| function_of_width(value))
        .unwrap_or(DigestFunction::Sha256)
        .mismatch_message()
}

/// The function a digest of `value`'s width was taken under, or `None` for a width none of
/// them produces.
fn function_of_width(value: &str) -> Option<DigestFunction> {
    let width = value.trim_end_matches('=').len();
    DIGEST_FUNCTIONS
        .iter()
        .map(|(function, _)| *function)
        .find(|function| {
            let bytes = function.digest_bytes();
            width == bytes * 2 || width == (bytes * 4).div_ceil(3)
        })
}

/// Whether `value` is `raw` written as a digest travels: lowercase or uppercase
/// hexadecimal, or Base64 in either alphabet, padded or unpadded.
fn encodes(raw: &[u8], value: &str) -> bool {
    value.eq_ignore_ascii_case(&::hex::encode(raw)) || is_base64_of(raw, value)
}

/// Whether `value` is the Base64 of `raw`, read in either alphabet (the URL-safe one
/// writes `-` and `_` where the standard one writes `+` and `/`) and with or without the
/// padding the standard encoding ends in.
fn is_base64_of(raw: &[u8], value: &str) -> bool {
    let standard: String = value
        .chars()
        .map(|character| match character {
            '-' => '+',
            '_' => '/',
            other => other,
        })
        .collect();
    let padding = match standard.trim_end_matches('=').len() % 4 {
        0 => 0,
        remainder => 4 - remainder,
    };
    let mut padded = standard.trim_end_matches('=').to_string();
    padded.push_str(&"=".repeat(padding));
    padded == ::aws_smithy_types::base64::encode(raw)
}

// =============================================================================
// What a refusal of a source upload says
// =============================================================================

/// The `ResourceNotFoundException` message for a source upload id this service holds
/// nothing under — never created, or deleted since.
///
/// The sentence names the resource class and nothing else: unlike the app and environment
/// readers of this service, a refused read of a source upload does not quote the id the
/// request carried, so the message has no variable part at all.
pub fn source_upload_not_found_message() -> String {
    "SourceUpload not found.".to_string()
}

/// The `ValidationException` message for a create the store's own ceiling stops.
pub fn too_many_source_uploads_message() -> String {
    format!(
        "This account holds the maximum of {MAX_SOURCE_UPLOADS} source uploads. \
         Delete one before creating another."
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: a stated digest names the artifact whose bytes hash to it, under the
    /// function its label names or, with no label, under any this service reads a digest
    /// under — so the same artifact verifies whichever form its digest was stated in, and
    /// other bytes verify in none.
    ///
    /// The table spans the forms one value can take: each function of
    /// [`DIGEST_FUNCTIONS`], hexadecimal in both cases, Base64 padded, unpadded and
    /// URL-safe, a label in each separator form, and an entity tag's quotes.
    #[test]
    fn a_digest_names_the_artifact_it_was_taken_over() {
        let artifact = b"PK\x03\x04 the artifact these digests were taken over";
        let other = b"PK\x03\x04 some other archive entirely";
        let base64 = |raw: &[u8]| ::aws_smithy_types::base64::encode(raw);
        let cases: Vec<(&str, String)> = vec![
            ("sha-256, lowercase hex", ::hex::encode(DigestFunction::Sha256.of(artifact))),
            (
                "sha-256, uppercase hex",
                ::hex::encode(DigestFunction::Sha256.of(artifact)).to_ascii_uppercase(),
            ),
            ("sha-256, padded base64", base64(&DigestFunction::Sha256.of(artifact))),
            (
                "sha-256, unpadded base64",
                base64(&DigestFunction::Sha256.of(artifact))
                    .trim_end_matches('=')
                    .to_string(),
            ),
            (
                "sha-256, url-safe base64",
                base64(&DigestFunction::Sha256.of(artifact))
                    .replace('+', "-")
                    .replace('/', "_"),
            ),
            (
                "sha-256, labelled with a colon",
                format!("sha256:{}", ::hex::encode(DigestFunction::Sha256.of(artifact))),
            ),
            (
                "sha-256, labelled with a hyphen",
                format!("SHA-256-{}", ::hex::encode(DigestFunction::Sha256.of(artifact))),
            ),
            (
                "sha-256, labelled with an equals sign",
                format!("sha256={}", base64(&DigestFunction::Sha256.of(artifact))),
            ),
            ("sha-1, hex", ::hex::encode(DigestFunction::Sha1.of(artifact))),
            ("sha-1, base64", base64(&DigestFunction::Sha1.of(artifact))),
            ("md5, hex", ::hex::encode(DigestFunction::Md5.of(artifact))),
            ("md5, base64", base64(&DigestFunction::Md5.of(artifact))),
            (
                "md5, quoted as an entity tag",
                format!("\"{}\"", ::hex::encode(DigestFunction::Md5.of(artifact))),
            ),
            (
                "a digest with surrounding space",
                format!("  {}  ", ::hex::encode(DigestFunction::Sha256.of(artifact))),
            ),
        ];
        for (case, stated) in cases {
            assert!(
                digest_names_bytes(&stated, artifact),
                "case {case:?}: expected {stated:?} to name the artifact it was taken over"
            );
            assert!(
                !digest_names_bytes(&stated, other),
                "case {case:?}: expected {stated:?} not to name other bytes, but it did"
            );
        }
    }

    /// RULE, the other way round: a value that is no digest of the artifact — a digest of
    /// other bytes, one character changed, a function label that disagrees with the
    /// value, or text that is no encoding at all — names nothing.
    #[test]
    fn a_value_that_is_no_digest_of_the_artifact_names_nothing() {
        let artifact = b"PK\x03\x04 the artifact these digests were taken over";
        let truth = ::hex::encode(DigestFunction::Sha256.of(artifact));
        let mut one_character_changed = truth.clone();
        one_character_changed.replace_range(
            0..1,
            if truth.starts_with('a') { "b" } else { "a" },
        );
        let cases = vec![
            (
                "the digest of other bytes",
                ::hex::encode(DigestFunction::Sha256.of(b"something else")),
            ),
            ("one character changed", one_character_changed),
            (
                "a label naming another function",
                format!("md5:{truth}"),
            ),
            ("text that is no encoding", "not-a-digest".to_string()),
            ("nothing at all", String::new()),
        ];
        for (case, stated) in cases {
            assert!(
                !digest_names_bytes(&stated, artifact),
                "case {case:?}: expected {stated:?} to name nothing, but it named the artifact"
            );
        }
    }

    /// RULE: the refusal of bytes that are not the reserved artifact is worded for the
    /// digest the reservation STATED — the function its label names, or the one whose
    /// digest is the width the value encodes.
    ///
    /// The table spans every function of [`DIGEST_FUNCTIONS`] in both encodings, labelled
    /// and unlabelled, plus a value that is no digest at all.
    #[test]
    fn a_digest_mismatch_is_worded_for_the_digest_that_was_stated() {
        let artifact = b"PK\x03\x04 the artifact these digests were taken over";
        let base64 = |raw: &[u8]| ::aws_smithy_types::base64::encode(raw);
        let cases: Vec<(&str, String, &str)> = vec![
            (
                "an unlabelled hexadecimal md5",
                ::hex::encode(DigestFunction::Md5.of(artifact)),
                DigestFunction::Md5.mismatch_message(),
            ),
            (
                "an unlabelled base64 md5",
                base64(&DigestFunction::Md5.of(artifact)),
                DigestFunction::Md5.mismatch_message(),
            ),
            (
                "a labelled md5",
                format!("md5:{}", ::hex::encode(DigestFunction::Md5.of(artifact))),
                DigestFunction::Md5.mismatch_message(),
            ),
            (
                "an unlabelled hexadecimal sha-1",
                ::hex::encode(DigestFunction::Sha1.of(artifact)),
                DigestFunction::Sha1.mismatch_message(),
            ),
            (
                "an unlabelled base64 sha-1",
                base64(&DigestFunction::Sha1.of(artifact)),
                DigestFunction::Sha1.mismatch_message(),
            ),
            (
                "an unlabelled hexadecimal sha-256",
                ::hex::encode(DigestFunction::Sha256.of(artifact)),
                DigestFunction::Sha256.mismatch_message(),
            ),
            (
                "an unlabelled base64 sha-256",
                base64(&DigestFunction::Sha256.of(artifact)),
                DigestFunction::Sha256.mismatch_message(),
            ),
            (
                "a labelled sha-256",
                format!("SHA-256-{}", ::hex::encode(DigestFunction::Sha256.of(artifact))),
                DigestFunction::Sha256.mismatch_message(),
            ),
            (
                "a value that is no digest at all",
                "not-a-digest".to_string(),
                DigestFunction::Sha256.mismatch_message(),
            ),
        ];
        for (case, stated, expected) in cases {
            let worded = digest_mismatch_message(&stated);
            assert_eq!(
                worded, expected,
                "case {case:?}: expected the refusal of {stated:?} to be worded {expected:?}, \
                 got {worded:?}"
            );
        }
    }

    /// RULE: a destination published for one source upload is parsed back to exactly that
    /// upload and receipt, and a path this service does not publish parses to nothing.
    #[test]
    fn a_published_destination_parses_back_to_its_upload() {
        let target = SourceUploadTarget {
            source_upload_id: mint_source_upload_id(),
            token: mint_upload_token(),
        };
        let path = source_upload_zip_path(&target.source_upload_id, &target.token);
        assert_eq!(
            parse_source_upload_zip_path(&path),
            Some(target.clone()),
            "case \"a published destination\": expected {path:?} to name {target:?}"
        );
        let cases = [
            ("a modelled read of the upload", "/source-uploads/an-id"),
            ("the modelled collection", "/source-uploads"),
            ("no receipt", "/source-uploads/an-id/zip"),
            ("an empty receipt", "/source-uploads/an-id/zip/"),
            ("another marker", "/source-uploads/an-id/tar/a-token"),
            ("a deeper path", "/source-uploads/an-id/zip/a-token/more"),
            ("another resource", "/apps/an-app/zip/a-token"),
        ];
        for (case, path) in cases {
            assert_eq!(
                parse_source_upload_zip_path(path),
                None,
                "case {case:?}: expected {path:?} to name no destination"
            );
        }
    }
}
