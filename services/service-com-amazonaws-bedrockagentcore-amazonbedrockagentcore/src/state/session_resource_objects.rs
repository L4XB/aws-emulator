// SPDX-License-Identifier: CC0-1.0

//! The Amazon S3 OBJECTS a session's `extensions` and `enterprisePolicies` stand on: the read
//! that establishes each one exists, may be read, and is no larger than the service loads.
//!
//! `BrowserExtension$location` and `BrowserEnterprisePolicy$location` are a `ResourceLocation`,
//! whose only member is an `S3Location` of a `bucket`, a `prefix`/key and an optional
//! `versionId` (source: smithy_query query="shape"
//! shape="BrowserExtension,BrowserEnterprisePolicy,ResourceLocation,S3Location"). A session
//! configured with one is configured FROM that object, so the object is resolved where it
//! lives — this emulator's own Amazon S3, reached the way every emulated service reaches
//! another ([`::service_common::s3_client`], the AWS SDK over the in-process callback
//! transport, which opens no socket and resolves no name) — BEFORE any session state is
//! allocated:
//!
//! * the object store authorizes the read like any other signed request, against the policies
//!   in force and against the BUCKET's own policy, so a bucket that denies the read refuses
//!   the start instead of handing back a running session configured from data that could not
//!   be fetched;
//! * the address has to name an object the store HOLDS, so a key nothing stands at refuses the
//!   start rather than producing an unpoliced session;
//! * the object has to be no larger than the ceiling published for that kind of configuration
//!   ([`MAX_BROWSER_EXTENSION_BYTES`], [`MAX_BROWSER_ENTERPRISE_POLICY_BYTES`]), because a
//!   session cannot carry data the service would not load — and a refusal past one states THAT
//!   ceiling and the size the store reported ([`ConfiguredObject::too_large_message`]), so a
//!   caller reads which limit was crossed and by how much rather than only that something was
//!   too large;
//! * an EXTENSION is loaded from a zip ARCHIVE, so the content type the store serves its object
//!   as has to be one an archive is served as ([`served_as_a_zip`]): an object the store states
//!   another type for — the byte stream it stores for a write that stated none included — is one
//!   no extension could ever be loaded from;
//! * and a location that names a `versionId` is resolved AT that version, so a caller pinning
//!   one gets that version's properties and not whatever the current object holds.
//!
//! The read is a `HeadObject` — "you must have the `s3:GetObject` permission" for it, and it
//! reports the object's own `Content-Length` and `Content-Type` — because the questions above
//! are all questions about the object's existence, its readability, its size and what the store
//! serves it as, and none of them is about its bytes. It changes nothing a later caller of this
//! service or of the object store sees.
//!
//! What the store ANSWERED decides the outcome, through the tree's one reading of such an
//! answer ([`::service_common::s3_object_read::answered_refusal`]), so this service and every
//! other one take an S3 answer to mean the same thing. An answer that establishes NOTHING — no
//! object store mounted to ask, an answer no object can be read through — refuses nothing: a
//! refusal is grounded in what the owning service said, which is the rule every cross-service
//! pre-condition in this tree follows.
//!
//! Which modelled error each outcome travels in is the operation's own choice
//! ([`crate::ops::start_browser_session`]), and the sentence it carries is the one the service
//! words for that member: an Amazon S3 object a configuration member names and the service's
//! read did not serve is refused in the sentence the sibling create of the very same member
//! carries ([`s3_object_not_found_message`]), so this plane and the control plane cannot word
//! one location's refusal two ways.
//!
//! Nothing here holds a store guard: every question is awaited.

use ::aws_smithy_schema_server::constraints::path;

use crate::ops::types::{BrowserEnterprisePolicy, BrowserExtension, ResourceLocation, S3Location};

/// The member path `StartBrowserSession` carries the browser extensions in, up to the list
/// itself; the element's position and the step into it are appended per entry.
const EXTENSIONS_MEMBER: &str = "extensions";

/// The member path the same operation carries the enterprise policy files in.
const ENTERPRISE_POLICIES_MEMBER: &str = "enterprisePolicies";

/// The member path the location of ONE of either stands at under its list element: the `s3`
/// variant of the `ResourceLocation` union the member targets.
const LOCATION_MEMBER: &str = "location.s3";

/// The most bytes a browser EXTENSION archive may hold — 10 MiB.
///
/// `BrowserExtension$location` publishes no `@length` of its own (the member names a location,
/// not the archive), so the ceiling is the service's own for the extension bundle it loads
/// into the session, and a start naming a larger archive is refused with no session created.
pub const MAX_BROWSER_EXTENSION_BYTES: u64 = 10 * 1024 * 1024;

/// The most bytes ONE enterprise policy file may hold — 5 MiB, the service's own ceiling for
/// the policy document it loads into the session, stated here for the same reason.
pub const MAX_BROWSER_ENTERPRISE_POLICY_BYTES: u64 = 5 * 1024 * 1024;

/// The most objects ONE start resolves.
///
/// The published bounds put a start's locations at 110 at most — `extensions` is 1..10 entries
/// and `enterprisePolicies` 0..100 (source: smithy_query query="shape"
/// shape="BrowserExtensions,BrowserEnterprisePolicies") — so this ceiling is above every start
/// the model admits. It is stated in HOST code all the same: each location costs one read of
/// the object store, and what one request may spend is decided here rather than by the request.
pub const MAX_OBJECTS_READ_PER_START: usize = 128;

/// The fixed text the refusal of an Amazon S3 object this account's object storage did not
/// serve carries, around the two values the request named it by.
///
/// The service words such a refusal ONE way for this member: it is the sentence the sibling
/// create of the very same `enterprisePolicies` member is refused in
/// (`service-com-amazonaws-bedrockagentcorecontrol`'s `state::s3_object_not_found_message`,
/// "S3 object not found - bucket: <bucket>, key: <key>"), so a location the browser tool
/// refuses at create and a location a session refuses at start read alike. It covers the store
/// holding nothing at the address and the version the location pinned not being one of that
/// object's, because each is the same fact about the address: no object stands there.
#[must_use]
pub fn s3_object_not_found_message(bucket: &str, key: &str) -> String {
    format!("S3 object not found - bucket: {bucket}, key: {key}")
}

/// The fixed text the refusal of an object the store would NOT LET THIS READ reach carries,
/// around the same two values — told apart from [`s3_object_not_found_message`] because the two
/// are different facts about the address which a caller fixes differently: one by staging the
/// object, the other by opening the read to the principal the start is made by.
///
/// It closes with what the caller has to CHANGE for the read to go through, because the two ways
/// an account loses a read of an object it addressed correctly — the principal not being granted
/// the read, and the bucket belonging to someone else — are the two things the sentence tells it
/// to verify. A refusal that stopped at the address would name the object and nothing a caller
/// could act on.
#[must_use]
pub fn s3_object_access_denied_message(bucket: &str, key: &str) -> String {
    format!(
        "Access denied to S3 object - bucket: {bucket}, key: {key}. Verify that the caller has \
         permission to access this bucket and is the bucket owner."
    )
}

/// How many bytes one mebibyte holds: the unit both ceilings above are stated in, and the unit
/// each size refusal states its own limit in.
const BYTES_PER_MIB: u64 = 1024 * 1024;

/// The fixed text the refusal of an EXTENSION archive the read DID serve and that holds more
/// bytes than an extension may load carries: the address, the LIMIT in force on an extension
/// ([`MAX_BROWSER_EXTENSION_BYTES`]) and the size the store reported for the object.
///
/// A size refusal states both numbers because that is what a caller acts on — which ceiling was
/// crossed, and by how much — and each configuration states its OWN limit, so two ceilings
/// cannot read alike on the wire. The size is written with its digits grouped in threes
/// ([`grouped_digits`]), which is how a byte count of more than a thousand is reported here.
#[must_use]
pub fn extension_too_large_message(bucket: &str, key: &str, bytes: u64) -> String {
    format!(
        "File size exceeds {} MB limit for bucket: {bucket}, key: {key}. Current size: {} bytes",
        MAX_BROWSER_EXTENSION_BYTES / BYTES_PER_MIB,
        grouped_digits(bytes)
    )
}

/// The same for one enterprise POLICY file past the ceiling a policy document may load under
/// ([`MAX_BROWSER_ENTERPRISE_POLICY_BYTES`]): its own limit, named as a policy file's, so the
/// refusal of a policy file and the refusal of an extension archive are told apart.
#[must_use]
pub fn enterprise_policy_too_large_message(bucket: &str, key: &str, bytes: u64) -> String {
    format!(
        "Policy file size exceeds {}MB limit for bucket: {bucket}, key: {key}. Current size: {} \
         bytes",
        MAX_BROWSER_ENTERPRISE_POLICY_BYTES / BYTES_PER_MIB,
        grouped_digits(bytes)
    )
}

/// `value`'s digits grouped in threes by commas, which is how a byte count of more than a
/// thousand is written in the sentences above ("10,485,761 bytes").
fn grouped_digits(value: u64) -> String {
    let digits = value.to_string();
    let mut grouped = String::with_capacity(digits.len() + digits.len() / 3);
    for (index, digit) in digits.char_indices() {
        if index > 0 && (digits.len() - index).is_multiple_of(3) {
            grouped.push(',');
        }
        grouped.push(digit);
    }
    grouped
}

/// The fixed text the refusal of an EXTENSION object the store serves as something other than a
/// zip archive carries, around the bucket and key the request named and the content type the
/// store states for the object.
///
/// A browser extension is loaded from a zip archive, so an object the store states another
/// content type for is one no extension could be loaded from — the fourth fact about an address
/// this resolution establishes. The sentence names BOTH types a caller has to act on: the one an
/// extension object must be served as, and the one this object actually is served as, so the
/// remedy (re-store the same bytes under the archive type) is readable off the refusal.
#[must_use]
pub fn s3_object_not_a_zip_message(bucket: &str, key: &str, served_as: &str) -> String {
    format!(
        "File must have {REQUIRED_EXTENSION_CONTENT_TYPE} content type for bucket: {bucket}, key: \
         {key}. Found: {served_as}"
    )
}

/// The content type an extension archive must be served as, which the refusal above names: the
/// archive media type registered for `.zip` (IANA media types), the first of
/// [`ZIP_CONTENT_TYPES`].
const REQUIRED_EXTENSION_CONTENT_TYPE: &str = "application/zip";

/// The content types an object holding a ZIP archive is served as.
///
/// The archive media type registered for `.zip` is `application/zip` (IANA media types), and an
/// object stored by a client that spelled it another way is served as one of the other two. An
/// object served as ANY other type — the byte stream Amazon S3 stores for a write that named no
/// type included, since the extension is loaded from an archive and a byte stream is not stated
/// to be one — is one no extension can be loaded from.
const ZIP_CONTENT_TYPES: &[&str] = &[
    "application/zip",
    "application/x-zip-compressed",
    "application/zip-compressed",
];

/// Why no session may be created for a request: an object one of its locations names cannot be
/// loaded into the session.
///
/// Carries the member that named it and the whole sentence, so the start operation only decides
/// which of its own modelled errors each travels in.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UnresolvedSessionObject {
    /// The request member the unusable location is, as a `fieldList` entry names one.
    pub member: String,
    pub message: String,
}

/// What a resolution of one configured object established.
#[derive(Debug, Clone, PartialEq, Eq)]
enum ResolvedObject {
    /// The store served the object's own metadata: it is there, it may be read, and these are
    /// the bytes it holds and the content type the store states for it (`None` where it states
    /// none).
    Readable {
        bytes: u64,
        content_type: Option<String>,
    },
    /// The store holds nothing at the address — at the version the location named, when it
    /// named one — or the address names no object anywhere.
    Absent,
    /// The store answered that the read is not permitted.
    Denied,
    /// Nothing about the object was established: no object store mounted to ask, or an answer
    /// no object can be read through.
    Unestablished,
}

/// WHICH configuration one location is resolved for: the ceiling in force on it, what the store
/// has to serve it as, the member of the request it stands in, and how a refusal past its
/// ceiling is worded. The two members that carry a location differ in exactly these, so the
/// resolution below is one reading parameterised by this rather than two.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ConfiguredObject {
    /// `extensions[]`: the archive the session loads an extension from.
    Extension,
    /// `enterprisePolicies[]`: the policy document the session applies.
    EnterprisePolicy,
}

impl ConfiguredObject {
    /// The most bytes an object of this configuration may hold.
    const fn max_bytes(self) -> u64 {
        match self {
            Self::Extension => MAX_BROWSER_EXTENSION_BYTES,
            Self::EnterprisePolicy => MAX_BROWSER_ENTERPRISE_POLICY_BYTES,
        }
    }

    /// Whether the object is loaded as a ZIP ARCHIVE, so the content type the store serves it as
    /// has to be one an archive is served as. A policy file is a document rather than an
    /// archive, so no archive type is required of it.
    const fn must_be_a_zip(self) -> bool {
        matches!(self, Self::Extension)
    }

    /// The sentence an object of this configuration past its own ceiling is refused in, naming
    /// that ceiling and the size the store reported.
    fn too_large_message(self, bucket: &str, key: &str, bytes: u64) -> String {
        match self {
            Self::Extension => extension_too_large_message(bucket, key, bytes),
            Self::EnterprisePolicy => enterprise_policy_too_large_message(bucket, key, bytes),
        }
    }

    /// Which member of the request the location at `position` stands in.
    fn member_path(self, position: usize) -> String {
        match self {
            Self::Extension => extension_member_path(position),
            Self::EnterprisePolicy => enterprise_policy_member_path(position),
        }
    }
}

/// Resolve every Amazon S3 object the start of a browser session is configured with.
///
/// `extensions` and `enterprise_policies` are the request's own members and `request_region` is
/// the Region the request was signed for, which is the Region of the object store the locations
/// are resolved against. `Ok(())` for a start every location resolved for — and for one whose
/// locations nothing was established about; the one refusal otherwise.
///
/// Call it with NO state guard held — it awaits.
pub async fn session_resource_objects(
    ctx: &::smithy_server_runtime::OperationContext<'_>,
    request_region: &str,
    extensions: Option<&[BrowserExtension]>,
    enterprise_policies: Option<&[BrowserEnterprisePolicy]>,
) -> Result<(), UnresolvedSessionObject> {
    let mut read = 0usize;
    for (position, extension) in extensions.unwrap_or_default().iter().enumerate() {
        if read >= MAX_OBJECTS_READ_PER_START {
            break;
        }
        read = read.saturating_add(1);
        let ResourceLocation::S3(location) = &extension.location;
        refused_location(
            ctx,
            request_region,
            location,
            ConfiguredObject::Extension,
            position,
        )
        .await?;
    }
    for (position, policy) in enterprise_policies.unwrap_or_default().iter().enumerate() {
        if read >= MAX_OBJECTS_READ_PER_START {
            break;
        }
        read = read.saturating_add(1);
        let ResourceLocation::S3(location) = &policy.location;
        refused_location(
            ctx,
            request_region,
            location,
            ConfiguredObject::EnterprisePolicy,
            position,
        )
        .await?;
    }
    Ok(())
}

/// `Err` when the object `location` names cannot be loaded into the session as the configuration
/// `configured` is, attributed to the member that configuration carries its `position`th
/// location in.
async fn refused_location(
    ctx: &::smithy_server_runtime::OperationContext<'_>,
    request_region: &str,
    location: &S3Location,
    configured: ConfiguredObject,
    position: usize,
) -> Result<(), UnresolvedSessionObject> {
    let message = match resolve_object(ctx, request_region, location).await {
        ResolvedObject::Readable { bytes, .. } if bytes > configured.max_bytes() => configured
            .too_large_message(location.bucket.trim(), location.prefix.trim(), bytes),
        // The object is there and within the ceiling. What is left is WHAT the store serves it
        // as: a configuration loaded from an archive cannot be loaded from an object the store
        // states another content type for.
        ResolvedObject::Readable { content_type, .. } => {
            // The type the store states is what the refusal reports as the one it FOUND, so a
            // caller reads what the object is served as beside what it has to be served as.
            let served_as = content_type.as_deref().unwrap_or_default();
            if configured.must_be_a_zip() && !served_as_a_zip(content_type.as_deref()) {
                s3_object_not_a_zip_message(
                    location.bucket.trim(),
                    location.prefix.trim(),
                    served_as.trim(),
                )
            } else {
                return Ok(());
            }
        }
        ResolvedObject::Absent => {
            s3_object_not_found_message(location.bucket.trim(), location.prefix.trim())
        }
        ResolvedObject::Denied => {
            s3_object_access_denied_message(location.bucket.trim(), location.prefix.trim())
        }
        // Nothing was established about the object, so nothing is the caller's fault and the
        // start is not refused.
        ResolvedObject::Unestablished => return Ok(()),
    };
    Err(UnresolvedSessionObject {
        member: configured.member_path(position),
        message,
    })
}

/// Whether an object the store states `content_type` for is one an archive is served as.
///
/// An object the store states NO type for at all is read as an archive: nothing was established
/// about what it holds, and this resolution refuses only what the store DID state. The
/// parameters a type may carry (`; charset=…`) are not part of the type itself, and the type is
/// case-insensitive (RFC 9110 section 8.3.1).
fn served_as_a_zip(content_type: Option<&str>) -> bool {
    let Some(stated) = content_type else {
        return true;
    };
    let stated = stated
        .split(';')
        .next()
        .unwrap_or_default()
        .trim()
        .to_ascii_lowercase();
    stated.is_empty() || ZIP_CONTENT_TYPES.contains(&stated.as_str())
}

/// What the object `location` names IS, read through this emulator's own Amazon S3 in the
/// Region the request was signed for.
///
/// The address is checked for being an address at all before anything is asked of the store: a
/// blank bucket or key, and a bucket name Amazon S3 holds no bucket under, name no object
/// anywhere, which is the same reading [`::service_common::s3_object_read::read_object`] makes
/// of such a value. A Region that is not a Region LABEL would re-point the authority of the
/// endpoint URL the client carries, so nothing is asked of it and nothing is established.
async fn resolve_object(
    ctx: &::smithy_server_runtime::OperationContext<'_>,
    request_region: &str,
    location: &S3Location,
) -> ResolvedObject {
    let (bucket, key) = (location.bucket.trim(), location.prefix.trim());
    if bucket.is_empty()
        || key.is_empty()
        || !::service_common::s3_bucket_name::is_well_formed(bucket)
    {
        return ResolvedObject::Absent;
    }
    let Some(region) = ::service_common::arn::region_label(request_region) else {
        return ResolvedObject::Unestablished;
    };
    let mut head = ::service_common::s3_client::s3_client(ctx.callback(), region)
        .head_object()
        .bucket(bucket)
        .key(key);
    // A location that pins a version is resolved AT that version, so what the start is checked
    // against is the version the caller named rather than the current object.
    if let Some(version) = location.version_id.as_deref().map(str::trim) {
        if !version.is_empty() {
            head = head.version_id(version);
        }
    }
    let answered = match head.send().await {
        Ok(answered) => answered,
        Err(failure) => {
            return match ::service_common::s3_object_read::answered_refusal(&failure) {
                ::service_common::s3_object_read::ObjectRead::Absent => ResolvedObject::Absent,
                ::service_common::s3_object_read::ObjectRead::Denied => ResolvedObject::Denied,
                _ => ResolvedObject::Unestablished,
            };
        }
    };
    // The store served the object's metadata, so it is there and may be read. An answer that
    // states no length at all states nothing about the size, and an empty object holds none.
    ResolvedObject::Readable {
        bytes: answered
            .content_length()
            .and_then(|length| u64::try_from(length).ok())
            .unwrap_or_default(),
        content_type: answered.content_type().map(str::to_string),
    }
}

/// Which member of the request an extension's location is, as the `fieldList` entry names it:
/// the list, the element's 1-based position in the spelling every refusal of this framework
/// names a collection position by ([`path::element`]), and the `s3` variant of the
/// `ResourceLocation` union the member targets — the same path the sibling create of the very
/// same member names it by.
fn extension_member_path(position: usize) -> String {
    format!(
        "{EXTENSIONS_MEMBER}.{}.{LOCATION_MEMBER}",
        path::element(position + 1)
    )
}

/// Likewise for one enterprise policy's location.
fn enterprise_policy_member_path(position: usize) -> String {
    format!(
        "{ENTERPRISE_POLICIES_MEMBER}.{}.{LOCATION_MEMBER}",
        path::element(position + 1)
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: a refused object is named by the bucket and the key the request carried, in the
    /// sentence the service words such a refusal in — fixed text around those two values. The
    /// expected sentences are spelled out here rather than built from the formatters under
    /// test, so a changed template fails this test.
    ///
    /// The rows differ along what the rule generalises over: the shape of the key (flat and
    /// nested), and — for a size refusal — which configuration's ceiling was passed and by how
    /// much.
    #[test]
    fn a_refused_object_is_named_in_the_sentence_the_service_words_it_in() {
        for (case, actual, expected) in [
            (
                "an object the store did not serve, at a flat key",
                s3_object_not_found_message("policies", "recommended.json"),
                "S3 object not found - bucket: policies, key: recommended.json",
            ),
            (
                "the same, at a nested key",
                s3_object_not_found_message("policies", "browser/managed/policy.json"),
                "S3 object not found - bucket: policies, key: browser/managed/policy.json",
            ),
            (
                "an object the store would not let the read reach",
                s3_object_access_denied_message("policies", "guarded/recommended.json"),
                "Access denied to S3 object - bucket: policies, key: guarded/recommended.json. \
                 Verify that the caller has permission to access this bucket and is the bucket \
                 owner.",
            ),
            (
                "an extension archive one byte past the ceiling an extension is loaded under",
                extension_too_large_message(
                    "extensions",
                    "bundle.zip",
                    MAX_BROWSER_EXTENSION_BYTES + 1,
                ),
                "File size exceeds 10 MB limit for bucket: extensions, key: bundle.zip. Current \
                 size: 10,485,761 bytes",
            ),
            (
                "a much larger extension archive, at a nested key",
                extension_too_large_message("extensions", "browser/addons/bundle.zip", 999),
                "File size exceeds 10 MB limit for bucket: extensions, key: \
                 browser/addons/bundle.zip. Current size: 999 bytes",
            ),
            (
                "a policy file one byte past the ceiling a policy is loaded under",
                enterprise_policy_too_large_message(
                    "policies",
                    "over-limit/recommended.json",
                    MAX_BROWSER_ENTERPRISE_POLICY_BYTES + 1,
                ),
                "Policy file size exceeds 5MB limit for bucket: policies, key: \
                 over-limit/recommended.json. Current size: 5,242,881 bytes",
            ),
            (
                "a policy file far past it, at a flat key",
                enterprise_policy_too_large_message("policies", "recommended.json", 12_345_678),
                "Policy file size exceeds 5MB limit for bucket: policies, key: \
                 recommended.json. Current size: 12,345,678 bytes",
            ),
            (
                "an extension object the store serves as something other than an archive",
                s3_object_not_a_zip_message(
                    "extensions",
                    "bundle.tar.gz",
                    "application/octet-stream",
                ),
                "File must have application/zip content type for bucket: extensions, key: \
                 bundle.tar.gz. Found: application/octet-stream",
            ),
            (
                "the same for an object the store serves as a document, at a nested key",
                s3_object_not_a_zip_message(
                    "extensions",
                    "browser/addons/manifest.json",
                    "application/json",
                ),
                "File must have application/zip content type for bucket: extensions, key: \
                 browser/addons/manifest.json. Found: application/json",
            ),
        ] {
            assert_eq!(
                actual, expected,
                "case {case:?}: expected {expected:?}, got {actual:?}"
            );
        }
    }

    /// RULE: a byte count a refusal reports is written with its digits grouped in threes,
    /// whatever its magnitude.
    ///
    /// The rows span what the rule generalises over: a count below the first group, one exactly
    /// at each group boundary, one just under it, the sizes each ceiling's refusal reports, and
    /// zero.
    #[test]
    fn a_reported_byte_count_is_written_in_groups_of_three_digits() {
        for (value, expected) in [
            (0u64, "0"),
            (7, "7"),
            (999, "999"),
            (1_000, "1,000"),
            (10_000, "10,000"),
            (999_999, "999,999"),
            (1_000_000, "1,000,000"),
            (MAX_BROWSER_ENTERPRISE_POLICY_BYTES + 1, "5,242,881"),
            (MAX_BROWSER_EXTENSION_BYTES + 1, "10,485,761"),
            (1_234_567_890, "1,234,567,890"),
        ] {
            let written = grouped_digits(value);
            assert_eq!(
                written, expected,
                "case {value}: expected {expected:?}, got {written:?}"
            );
        }
    }

    /// RULE: an object a configuration is loaded from as an ARCHIVE has to be one the store
    /// serves as an archive; a type that states nothing about the content is no statement that
    /// it is not one.
    ///
    /// The rows span what the rule generalises over: the archive type and the spellings a client
    /// may store it under, a type carrying parameters, the case it is spelled in, the type the
    /// store stores for an object whose write named none, no type at all, and document types.
    #[test]
    fn an_archive_is_one_the_store_serves_as_an_archive() {
        // (case, the content type the store states, whether an archive may be loaded from it)
        let rows: &[(&str, Option<&str>, bool)] = &[
            ("the registered archive type", Some("application/zip"), true),
            (
                "the compressed-zip spelling",
                Some("application/x-zip-compressed"),
                true,
            ),
            (
                "the other compressed spelling",
                Some("application/zip-compressed"),
                true,
            ),
            (
                "the archive type spelled in capitals",
                Some("APPLICATION/ZIP"),
                true,
            ),
            (
                "the archive type carrying a parameter",
                Some("application/zip; charset=binary"),
                true,
            ),
            (
                "the type Amazon S3 stores for a write that named none",
                Some("binary/octet-stream"),
                false,
            ),
            (
                "the generic byte stream a client may name",
                Some("application/octet-stream"),
                false,
            ),
            ("no content type at all", None, true),
            ("an empty content type", Some("  "), true),
            ("a plain-text document", Some("text/plain"), false),
            ("a JSON document", Some("application/json"), false),
            (
                "another archive format entirely",
                Some("application/gzip"),
                false,
            ),
        ];
        for (case, stated, expected) in rows {
            let read = served_as_a_zip(*stated);
            assert_eq!(
                read, *expected,
                "case {case:?}: expected served_as_a_zip={expected}, got {read}"
            );
        }
    }

    /// RULE: a location is attributed to the member of the request it stands in, by its 1-based
    /// position in that member's list.
    #[test]
    fn a_location_is_attributed_to_the_member_it_stands_in() {
        for (position, extension, policy) in [
            (
                0,
                "extensions.1.member.location.s3",
                "enterprisePolicies.1.member.location.s3",
            ),
            (
                3,
                "extensions.4.member.location.s3",
                "enterprisePolicies.4.member.location.s3",
            ),
            (
                99,
                "extensions.100.member.location.s3",
                "enterprisePolicies.100.member.location.s3",
            ),
        ] {
            let named = extension_member_path(position);
            assert_eq!(
                named, extension,
                "case {position}: expected {extension:?}, got {named:?}"
            );
            let named = enterprise_policy_member_path(position);
            assert_eq!(
                named, policy,
                "case {position}: expected {policy:?}, got {named:?}"
            );
        }
    }
}
