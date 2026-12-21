// SPDX-License-Identifier: CC0-1.0

//! The MANIFEST half of a `docker push`: the document a client PUTs once every blob the
//! image is built from is in the repository.
//!
//! # The rule this module implements
//!
//! `PUT /v2/<name>/manifests/<reference>` stores the submitted document as an image of the
//! repository, addressed by the digest the registry computes over the submitted bytes, and
//! answers `201 Created` stating that digest — the registry API's own spelling of the push
//! the control plane makes with `PutImage`, whose answer carries the same digest for the same
//! document. The `reference` is the tag the stored image is to answer to, and a reference
//! written the way CONTENT is addressed is a claim about the body: the registry digests what
//! it received and a claim that is not that digest stores nothing, exactly as a blob upload's
//! own claim is treated.
//!
//! It is served from the SAME image state as `PutImage` (`crate::state::Repo::images` and the
//! repository's tag index), so an image pushed either way is one image of one repository: the
//! manifest a `GET` of the same address serves, the image `BatchGetImage` and
//! `DescribeImages` report, and the image a tag of the repository points at.
//!
//! # What it refuses
//!
//! A manifest may only be stored once every blob it references is in the repository — "when
//! an image is pushed and all new image layers have been uploaded, the `PutImage` API is
//! called once" — so a document naming a blob this repository does not hold stores nothing,
//! and the repository never advertises an image that cannot be pulled. A tag this repository
//! does not allow to be moved is not moved: the push is refused and the image the tag points
//! at stays where it is. Each refusal is the registry API's own error document, with the code
//! and status that API's error-code table states for the condition.
//!
//! # What it creates
//!
//! A push to a name this registry holds no repository of creates that repository from the
//! `CREATE_ON_PUSH` repository creation template covering the name, the same creation the
//! blob upload and `InitiateLayerUpload` make ([`created_on_push`]): a client whose push
//! begins with a manifest — an image whose blobs this repository already holds — creates its
//! repository on that request rather than on a blob upload it never makes.

use super::*;

/// The methods the manifest endpoint serves: the `GET` and `HEAD` a pull reads a manifest
/// with, and the `PUT` the push that creates one makes.
pub(super) const MANIFEST_METHODS: &str = "GET, HEAD, PUT";

/// The leg of a push this module serves, as the audit record of a repository created on push
/// names it ([`created_on_push`]).
const MANIFEST_PUSH_OPERATION: &str = "RegistryManifestPush";

/// The most bytes of a manifest this registry stores, which is the bound the API states on
/// the same document: `imageManifest` is modelled `@length(1..4194304)` (`PutImage`), so a
/// larger document is one no push of either plane stores.
const MAX_MANIFEST_BYTES: usize = 4 * 1024 * 1024;

/// The body of a refusal of a document this registry will not store as a manifest.
const MANIFEST_INVALID_MESSAGE: &str = "manifest invalid";

/// The body of a refusal of a manifest naming a blob the repository does not hold.
const MANIFEST_BLOB_UNKNOWN_MESSAGE: &str = "blob unknown to registry";

/// The body of a refusal whose reference addresses content the submitted body is not.
const MANIFEST_DIGEST_INVALID_MESSAGE: &str = "provided digest did not match uploaded content";

/// The body of a refusal of a push that would move a tag this repository does not allow to be
/// moved.
const TAG_IMMUTABLE_MESSAGE: &str =
    "the image tag already exists and cannot be overwritten because the tag is immutable";

/// Serve one `PUT` of the manifest `reference` addresses in `repository`.
///
/// `path_name` is the repository as the REQUEST spelled it, which is what the stored
/// manifest's own address is published under, so a client that follows the `Location` it was
/// handed reaches the image this push stored.
pub(super) fn put_manifest<Eng: Send + Sync + 'static>(
    engine: &::std::sync::Arc<Eng>,
    state: &Store,
    req: &RtRequest,
    repository: &AddressedRepository<'_>,
    path_name: &str,
    reference: &str,
    now: ::std::time::SystemTime,
) -> RtResponse {
    let Some(content) = req.body().bytes() else {
        return unreadable_push();
    };
    // A manifest is a text document of the size the API states for one
    // ([`MAX_MANIFEST_BYTES`]); bytes that are not text are no manifest at all, and neither
    // is an empty body.
    if content.is_empty() || content.len() > MAX_MANIFEST_BYTES {
        return registry_error(400, "MANIFEST_INVALID", MANIFEST_INVALID_MESSAGE);
    }
    let Ok(manifest) = ::std::str::from_utf8(content) else {
        return registry_error(400, "MANIFEST_INVALID", MANIFEST_INVALID_MESSAGE);
    };
    // The digest of the document SUBMITTED, taken before the store is reached: the hashing
    // happens outside the lock every other request of this service waits on, and it is the
    // address the manifest is stored under.
    let digest = crate::state::manifest_digest(manifest);
    // A reference written the way content is addressed is a CLAIM about this body, and a
    // claim that is not the digest the registry computed stores nothing. Every other
    // reference is the tag the stored image answers to.
    let tag = if crate::state::is_layer_digest(reference) {
        if reference != digest {
            return registry_error(400, "DIGEST_INVALID", MANIFEST_DIGEST_INVALID_MESSAGE);
        }
        None
    } else {
        Some(reference)
    };
    // The signing jobs this push creates are decided by the registry's signing configuration
    // and by the AWS Signer profiles its rules name, so they are resolved with no lock of
    // this store held — the same order `PutImage` resolves them in, because the resolution
    // reads another service's store.
    let planned_signings = crate::state::signing::planned_signings(&**engine, repository.name, now);
    let pushed = Pushed {
        manifest,
        media_type: declared_media_type(req),
        digest: &digest,
        tag,
        now,
        planned_signings,
    };
    if let Some(refusal) = store_pushed_manifest(state, repository, pushed) {
        return refusal;
    }
    // The copies this push started under the registry's replication configuration are MADE at
    // the instant the clock owes each one, by a delivery task of the registry's, exactly as
    // for a push the API made. The call is inert when this push started no copy.
    crate::state::replication::deliver_when_due(::std::sync::Arc::clone(engine));
    ::tracing::info!(
        target: "emulator::audit",
        audit = true,
        operation = MANIFEST_PUSH_OPERATION,
        outcome = "stored",
        registry_id = %crate::state::registry_id(),
        region = %repository.region,
        digest = %digest,
        "registry manifest pushed"
    );

    let mut response = empty_registry_response(201);
    set_header(
        &mut response,
        "location",
        format!("{REGISTRY_V2_PATH_PREFIX}/{path_name}/manifests/{digest}"),
    );
    set_header(&mut response, CONTENT_DIGEST_HEADER, digest.clone());
    response
}

/// What one manifest push carries into the store.
struct Pushed<'a> {
    /// The submitted document, byte for byte.
    manifest: &'a str,
    /// The media type the request declared for it, where it declared one this registry
    /// records ([`declared_media_type`]).
    media_type: Option<String>,
    /// The digest the registry computed over the document, which is what it is stored under.
    digest: &'a str,
    /// The tag the stored image is to answer to, for a push addressed by one.
    tag: Option<&'a str>,
    /// The instant the push arrived.
    now: ::std::time::SystemTime,
    /// The signing jobs the registry's signing configuration owes the stored image.
    planned_signings: Vec<crate::state::signing::ImageSigning>,
}

/// Store the pushed manifest and move its tag, and answer the refusal the push earns instead
/// — `None` when the push was taken.
///
/// Everything this push writes happens here, under the store's lock, in the order `PutImage`
/// writes the same push in: the repository the push addresses (created from its template
/// where this registry holds none of that name), what the push would cost against the
/// registry's own bounds, the blobs the document references, the tag it would move, and only
/// then the image itself.
fn store_pushed_manifest(
    state: &Store,
    repository: &AddressedRepository<'_>,
    pushed: Pushed<'_>,
) -> Option<RtResponse> {
    let mut store = state.lock();
    if store
        .repository(repository.region, repository.name)
        .is_err()
    {
        if let Some(refusal) = created_on_push(&mut store, repository, MANIFEST_PUSH_OPERATION) {
            return Some(refusal);
        }
    }
    // What the push would COST this registry: the bytes of a manifest it does not already
    // hold, against the registry-wide budget every stored manifest and in-flight upload
    // shares (`crate::state::MAX_REGISTRY_CALLER_BYTES`).
    let manifest_bytes = match store.repository(repository.region, repository.name) {
        Ok(repo) if repo.images.contains_key(pushed.digest) => 0,
        Ok(_) => pushed.manifest.len(),
        Err(_) => return Some(registry_error(404, "NAME_UNKNOWN", NAME_UNKNOWN_MESSAGE)),
    };
    if !store.has_byte_budget_for(manifest_bytes) {
        return Some(registry_error(
            429,
            "TOOMANYREQUESTS",
            TOO_MANY_REQUESTS_MESSAGE,
        ));
    }
    // The copies this push starts are decided by the registry's replication configuration,
    // which spans every repository, so the rules are read before one repository is borrowed
    // for writing.
    let planned_replications = store.planned_replications(repository.name, pushed.now);
    let Ok(repo) = store.repository_mut(repository.region, repository.name) else {
        return Some(registry_error(404, "NAME_UNKNOWN", NAME_UNKNOWN_MESSAGE));
    };

    // A manifest is only storable once every blob it references is in the repository, so a
    // document naming one this repository does not hold stores nothing: the registry API's
    // own answer for a manifest whose content is not all here.
    if !repo.missing_layers(pushed.manifest).is_empty() {
        return Some(registry_error(
            404,
            "MANIFEST_BLOB_UNKNOWN",
            MANIFEST_BLOB_UNKNOWN_MESSAGE,
        ));
    }
    // A tag already pointing at ANOTHER manifest is moved only where this repository allows
    // that tag to be moved; the same manifest under the same tag is the content that tag
    // already addresses, so re-pushing it stores the content it already holds.
    if let Some(tag) = pushed.tag {
        let moves_the_tag = repo
            .digest_of_tag(tag)
            .is_some_and(|held| held != pushed.digest);
        if moves_the_tag && !repo.tag_is_mutable(tag) {
            return Some(registry_error(400, "DENIED", TAG_IMMUTABLE_MESSAGE));
        }
    }
    // The store is bounded: past its caps a push stores no further manifest and no further
    // tag (`crate::state::MAX_IMAGES_PER_REPOSITORY`).
    let new_image = !repo.images.contains_key(pushed.digest);
    let new_tag = pushed
        .tag
        .is_some_and(|tag| repo.digest_of_tag(tag).is_none());
    if (new_image && repo.images.len() >= crate::state::MAX_IMAGES_PER_REPOSITORY)
        || (new_tag && repo.tag_index.len() >= crate::state::MAX_TAGS_PER_REPOSITORY)
    {
        return Some(registry_error(
            429,
            "TOOMANYREQUESTS",
            TOO_MANY_REQUESTS_MESSAGE,
        ));
    }

    // The manifest is stored once per digest: re-pushing the same content under another tag
    // keeps the record, and therefore the instant it was first pushed. The copies and the
    // signing jobs the registry owes are set by the push that STORES the image, for the same
    // reason they are in `PutImage`: replication copies and signing signs an image as it
    // arrives.
    let digest = pushed.digest.to_string();
    repo.images.entry(digest.clone()).or_insert_with(|| {
        let mut stored = crate::state::ImageRecord::pushed(
            digest.clone(),
            pushed.manifest.to_string(),
            pushed
                .media_type
                .or_else(|| crate::state::manifest_media_type(pushed.manifest)),
            pushed.now,
        );
        stored.replications = planned_replications;
        stored.signings = pushed.planned_signings;
        stored
    });
    // Attaching the tag detaches it from whatever held it, and makes it a tag this account
    // pushed: the image it was taken from stays addressable by its digest, now untagged.
    if let Some(tag) = pushed.tag {
        repo.move_tag(tag, &digest);
    }
    // A manifest list's size is a statement about the images stored beside it, so every
    // image's reported size is recomputed here rather than frozen when its own manifest
    // arrived.
    repo.refresh_image_sizes();
    // "If set to `true`, images will be scanned after being pushed"
    // (`ImageScanningConfiguration$scanOnPush`): the scan the stored image is owed is started
    // here, on the image this push has just put in the repository, so a scan read of a
    // registry-pushed image reports the same run as one of an image the API pushed. This
    // plane announces nothing to EventBridge — a request authenticated by a registry
    // credential names no caller for such a record — so the run is started and not published.
    store.start_scan_on_push(repository.region, repository.name, &digest, pushed.now);
    None
}

/// The media type a push DECLARES for the manifest it is sending, read off its `Content-Type`
/// — the header a registry client states a manifest's schema in, which is the same fact
/// `PutImage`'s `imageManifestMediaType` carries ("the media type of the image manifest").
///
/// The value is a caller's, so only a media type is recorded: a short run of visible ASCII
/// naming a type and a subtype, taken without the parameters a `Content-Type` may carry. A
/// request declaring anything else declares nothing, and what the DOCUMENT states about
/// itself is recorded instead — the same fallback `PutImage` makes for a push that names no
/// media type.
fn declared_media_type(req: &RtRequest) -> Option<String> {
    let declared = req.headers().get(::http::header::CONTENT_TYPE.as_str())?;
    let media_type = declared.split(';').next().unwrap_or(declared).trim();
    let is_media_type = media_type.contains('/')
        && media_type.len() <= MAX_MEDIA_TYPE_LENGTH
        && media_type
            .chars()
            .all(|character| character.is_ascii_graphic());
    is_media_type.then(|| media_type.to_string())
}
