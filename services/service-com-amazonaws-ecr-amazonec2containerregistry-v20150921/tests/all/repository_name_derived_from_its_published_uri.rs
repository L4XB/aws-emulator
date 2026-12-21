// SPDX-License-Identifier: CC0-1.0

//! The repository NAME a consumer derives from `Repository$repositoryUri`, and what that
//! derived name addresses. End to end over the wire.
//!
//! The rule under test: **the path of a published repository URI — everything after the FIRST
//! `/` — is exactly the repository's own `repositoryName`, so a consumer that reads the value
//! the way container tooling does (`registry, repository = uri.split('/', 1)`, with any `:<tag>`
//! or `@<digest>` it appended stripped back off) recovers a name the very same registry holds:
//! every operation taking a `RepositoryName` answers that derived name about its IMAGES — 200 for
//! a read of an empty repository, `ImageNotFoundException` for a tag nothing was pushed under —
//! and never `RepositoryNotFoundException`.**
//!
//! The documented sources the rows are read against:
//!
//! ```text
//! smithy_query(query="doc",shape="Repository",member="repositoryUri",model_path="services/service-com-amazonaws-ecr-amazonec2containerregistry-v20150921/smithy-model/com-amazonaws-ecr-amazonec2containerregistry-v20150921.json")
//! smithy_query(query="shape",shape="RepositoryName,ImageTag",model_path="services/service-com-amazonaws-ecr-amazonec2containerregistry-v20150921/smithy-model/com-amazonaws-ecr-amazonec2containerregistry-v20150921.json")
//! ```
//!
//! `Repository$repositoryUri` is "The URI for the repository. You can use this URI for container
//! image `push` and `pull` operations", and a container client uses it by dialling what precedes
//! the first `/` and asking that registry for the path — so everything downstream of the value (a
//! task definition's `containerDefinitions[].image`, a build's push target, a diagnosis walk that
//! goes image -> repository -> `ListImages`) reads the repository back out of it by that one
//! split. `RepositoryName` is `@length(2..256)` with the pattern
//! `^[a-z0-9]+((\.|_|__|-+)[a-z0-9]+)*(\/[a-z0-9]+((\.|_|__|-+)[a-z0-9]+)*)*$`, so a name may
//! itself carry `/` — which is why the split is on the FIRST `/` only and the whole remainder is
//! the name.
//!
//! What this suite adds to its siblings: `crate::described_repository_uri_registry_prefix` and
//! `crate::repository_identity_in_every_region` assert the SHAPE of the value (its path is the
//! name, its authority is an address this emulator answers that registry at). This suite closes
//! the loop a consumer closes: it feeds the derived name BACK into the operations that take a
//! `RepositoryName` — the reads, the refusal class a missing tag earns, and a push followed by a
//! read — so a value carrying anything at all between the authority and the name cannot pass,
//! because the derived name would then address no repository.
//!
//! The rows differ along what the rule generalises over: the form and the length of the
//! repository name (the shortest the model admits, a plain name, names carrying one and two `/`
//! separators of their own, a punctuated name, the longest the model admits), the Region whose
//! registry holds it (four partitions), and the reference form the consumer derived the name from
//! (the bare URI, a tag of each extreme the model admits, and a digest).

use serde_json::{json, Value};

use crate::wire::{
    at, call_in_region, dialled_repository_uri, emulator_with_engine, ok_in_region, REGISTRY_ID,
};

/// The error code a lookup of an image no push stored earns, which is what a repository that
/// RESOLVES answers a tag it does not hold with.
const IMAGE_NOT_FOUND: &str = "ImageNotFoundException";

/// The error code a call naming a repository this registry does not hold earns — the answer the
/// derived name must never draw.
const REPOSITORY_NOT_FOUND: &str = "RepositoryNotFoundException";

/// The `ImageFailureCode` `BatchGetImage` reports a per-entry miss with, inside a 200.
const IMAGE_NOT_FOUND_FAILURE: &str = "ImageNotFound";

/// How a member of a rendered `ImageIdentifier` reads when the request carried none.
const UNSET_MEMBER: &str = "null";

/// A manifest a push stores, declaring its own media type and referencing no blob (a manifest
/// cannot be pushed before the blobs it references are in the repository).
const MANIFEST: &str = concat!(
    r#"{"schemaVersion":2,"#,
    r#""mediaType":"application/vnd.docker.distribution.manifest.v2+json"}"#
);

/// A well-formed `sha256` digest nothing is ever pushed under, for the reference form that pins
/// a digest rather than a tag.
const PINNED_DIGEST: &str =
    "sha256:2c1f5a7b9d3e04687a5c2b9e1d4f70368bace92d5704f1b8a3c6d9e20f4b7a16";

/// One repository the rows drive: the Region whose registry holds it, and its name.
struct Row {
    case: &'static str,
    region: &'static str,
    name: String,
}

/// The repositories the rows drive: each name form `RepositoryName`'s pattern admits, each in a
/// Region of its own, so no row shares either dimension with its neighbour.
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "the shortest name the model admits",
            region: "eu-west-1",
            name: "ab".to_string(),
        },
        Row {
            case: "a plain name, as a deployment pipeline creates one",
            region: "us-west-2",
            name: "ecsdeploy-repo".to_string(),
        },
        Row {
            case: "a name carrying one separator of its own",
            region: "ap-south-1",
            name: "team/app".to_string(),
        },
        Row {
            case: "a name carrying two separators of its own",
            region: "cn-northwest-1",
            name: "org/team/service".to_string(),
        },
        Row {
            case: "a punctuated name",
            region: "us-gov-east-1",
            name: "a__b.c-1".to_string(),
        },
        Row {
            // `@length(2..256)`: the longest name the model admits still publishes as one path.
            case: "the longest name the model admits",
            region: "sa-east-1",
            name: "n".repeat(256),
        },
    ]
}

/// The string at `pointer`, or a panic naming the case and the body that carried none.
fn text(case: &str, body: &Value, pointer: &str) -> String {
    at(body, pointer)
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: expected a string at {pointer}, got {body}"))
        .to_string()
}

/// The repository a container-image reference names, derived the way every consumer of an ECR
/// image URI derives it: the registry is what precedes the FIRST `/`, the repository is the whole
/// remainder, less the `:<tag>` or `@<digest>` the reference pinned.
///
/// One derivation for every case here, so no case can read the value its own way.
fn repository_named_by(case: &str, reference: &str) -> String {
    let (_registry, path) = dialled_repository_uri(case, reference);
    let unpinned = match path.split_once('@') {
        Some((before, _digest)) => before,
        None => path.as_str(),
    };
    // A `RepositoryName` carries no `:` at all, so a `:` in the path separates the tag.
    match unpinned.rsplit_once(':') {
        Some((before, _tag)) => before,
        None => unpinned,
    }
    .to_string()
}

/// The sentence a lookup resolving to no stored image is refused with.
fn image_not_found_sentence(digest: &str, tag: &str, repository: &str) -> String {
    format!(
        "The image with imageId {{imageDigest:'{digest}', imageTag:'{tag}'}} does not exist \
         within the repository with name '{repository}' in the registry with id '{REGISTRY_ID}'"
    )
}

/// RULE: the name a consumer derives from the published URI — by the one split container tooling
/// makes — is the repository's own name, whatever reference form it derived it from.
#[tokio::test]
async fn every_reference_form_derives_the_repositorys_own_name() {
    // The tag forms a consumer appends to the value: the one a deployment writes, a version, and
    // each extreme `ImageTag`'s `@length(1..300)` admits.
    let longest_tag = "t".repeat(300);
    let (router, _engine) = emulator_with_engine();

    for row in rows() {
        let created = ok_in_region(
            &router,
            row.case,
            row.region,
            "CreateRepository",
            &json!({"repositoryName": row.name}),
        )
        .await;
        let uri = text(row.case, &created, "/repository/repositoryUri");

        // The reference forms a consumer composes on the value it was handed.
        let references = [
            ("the bare URI".to_string(), uri.clone()),
            ("a tag a deployment writes".to_string(), format!("{uri}:latest")),
            ("a version tag".to_string(), format!("{uri}:1.0")),
            (
                "the shortest tag the model admits".to_string(),
                format!("{uri}:a"),
            ),
            (
                "the longest tag the model admits".to_string(),
                format!("{uri}:{longest_tag}"),
            ),
            ("a pinned digest".to_string(), format!("{uri}@{PINNED_DIGEST}")),
        ];

        for (form, reference) in references {
            let case = format!("{}, {form}", row.case);
            let derived = repository_named_by(&case, &reference);
            assert_eq!(
                derived, row.name,
                "case {case:?}: expected {:?} derived from {reference:?}, got {derived:?}",
                row.name
            );
            // The registry half is ONE authority: the consumer's split leaves no second path
            // segment for a registry's identity to travel in.
            let (registry, _path) = dialled_repository_uri(&case, &reference);
            assert!(
                !registry.contains('/'),
                "case {case:?}: expected one authority ahead of the path of {reference:?}, got \
                 {registry:?}"
            );
        }
    }
}

/// RULE: the derived name addresses the repository the URI was published for — the reads of an
/// empty repository answer 200, a tag nothing was pushed under is refused about the IMAGE, and
/// nothing is ever refused about the repository.
#[tokio::test]
async fn the_derived_name_addresses_the_repository_the_uri_names() {
    let (router, _engine) = emulator_with_engine();

    for row in rows() {
        let created = ok_in_region(
            &router,
            row.case,
            row.region,
            "CreateRepository",
            &json!({"repositoryName": row.name}),
        )
        .await;
        let uri = text(row.case, &created, "/repository/repositoryUri");
        // What a task definition carries, and what a consumer reads back out of it.
        let image = format!("{uri}:latest");
        let derived = repository_named_by(row.case, &image);
        let case = format!("{}, derived {derived:?}", row.case);

        // The registry holds that name: a read of its images succeeds and reports none.
        let listed = ok_in_region(
            &router,
            &case,
            row.region,
            "ListImages",
            &json!({"repositoryName": derived}),
        )
        .await;
        assert_eq!(
            at(&listed, "/imageIds"),
            json!([]),
            "case {case:?}: expected an empty repository to list no images, got {listed}"
        );
        let described_images = ok_in_region(
            &router,
            &case,
            row.region,
            "DescribeImages",
            &json!({"repositoryName": derived}),
        )
        .await;
        assert_eq!(
            at(&described_images, "/imageDetails"),
            json!([]),
            "case {case:?}: expected an empty repository to describe no images, got \
             {described_images}"
        );

        // ...and it is the very repository the URI was published for: the read reports the name
        // and the value the create did.
        let described = ok_in_region(
            &router,
            &case,
            row.region,
            "DescribeRepositories",
            &json!({"repositoryNames": [derived]}),
        )
        .await;
        assert_eq!(
            text(&case, &described, "/repositories/0/repositoryName"),
            row.name,
            "case {case:?}: expected the derived name to read back the repository the URI names, \
             got {described}"
        );
        assert_eq!(
            text(&case, &described, "/repositories/0/repositoryUri"),
            uri,
            "case {case:?}: expected the read to report the URI the create published, got \
             {described}"
        );

        // The tag the reference pinned is simply unpushed, so the refusal is about the IMAGE —
        // the repository itself resolved.
        let refused = call_in_region(
            &router,
            row.region,
            "DescribeImages",
            &json!({"repositoryName": derived, "imageIds": [{"imageTag": "latest"}]}),
        )
        .await;
        assert_eq!(
            (refused.status, refused.error_code()),
            (400, IMAGE_NOT_FOUND),
            "case {case:?}: expected 400 {IMAGE_NOT_FOUND} for an unpushed tag, got {} with {:?}",
            refused.status,
            refused.body
        );
        let expected = image_not_found_sentence(UNSET_MEMBER, "latest", &derived);
        assert_eq!(
            refused.message(),
            expected,
            "case {case:?}: expected {expected:?}, got {:?}",
            refused.message()
        );

        // The same lookup through the batch read: a per-entry miss inside a 200, never a refusal
        // about the repository.
        let batched = ok_in_region(
            &router,
            &case,
            row.region,
            "BatchGetImage",
            &json!({"repositoryName": derived, "imageIds": [{"imageTag": "latest"}]}),
        )
        .await;
        assert_eq!(
            at(&batched, "/images"),
            json!([]),
            "case {case:?}: expected no images for an unpushed tag, got {batched}"
        );
        assert_eq!(
            text(&case, &batched, "/failures/0/failureCode"),
            IMAGE_NOT_FOUND_FAILURE,
            "case {case:?}: expected the per-entry miss {IMAGE_NOT_FOUND_FAILURE}, got {batched}"
        );
    }
}

/// RULE, the other direction: the derived name is the name a PUSH is made under, so an image
/// pushed to it is the image the published URI names — the read made under the repository's own
/// name reports it, and the batch read made under the derived name reports the repository's own
/// name beside it.
#[tokio::test]
async fn an_image_pushed_under_the_derived_name_is_the_one_the_uri_names() {
    let (router, _engine) = emulator_with_engine();

    for row in rows() {
        let created = ok_in_region(
            &router,
            row.case,
            row.region,
            "CreateRepository",
            &json!({"repositoryName": row.name}),
        )
        .await;
        let uri = text(row.case, &created, "/repository/repositoryUri");
        let derived = repository_named_by(row.case, &format!("{uri}:latest"));
        let case = format!("{}, pushed as {derived:?}", row.case);

        let pushed = ok_in_region(
            &router,
            &case,
            row.region,
            "PutImage",
            &json!({
                "repositoryName": derived,
                "imageManifest": MANIFEST,
                "imageTag": "latest",
            }),
        )
        .await;
        let digest = text(&case, &pushed, "/image/imageId/imageDigest");
        assert_eq!(
            text(&case, &pushed, "/image/repositoryName"),
            row.name,
            "case {case:?}: expected the push to name the repository the URI names, got {pushed}"
        );

        // The read made under the repository's OWN name sees what the derived name pushed.
        let listed = ok_in_region(
            &router,
            &case,
            row.region,
            "ListImages",
            &json!({"repositoryName": row.name}),
        )
        .await;
        assert_eq!(
            at(&listed, "/imageIds"),
            json!([{"imageDigest": digest, "imageTag": "latest"}]),
            "case {case:?}: expected the pushed image under the repository's own name, got \
             {listed}"
        );

        // ...and the batch read made under the DERIVED name serves that image, reporting the
        // repository and the registry holding it.
        let batched = ok_in_region(
            &router,
            &case,
            row.region,
            "BatchGetImage",
            &json!({"repositoryName": derived, "imageIds": [{"imageTag": "latest"}]}),
        )
        .await;
        assert_eq!(
            at(&batched, "/failures"),
            json!([]),
            "case {case:?}: expected no failure for the pushed tag, got {batched}"
        );
        assert_eq!(
            text(&case, &batched, "/images/0/imageManifest"),
            MANIFEST,
            "case {case:?}: expected the pushed manifest, got {batched}"
        );
        assert_eq!(
            text(&case, &batched, "/images/0/repositoryName"),
            row.name,
            "case {case:?}: expected the repository the URI names beside the image, got {batched}"
        );
        assert_eq!(
            text(&case, &batched, "/images/0/registryId"),
            REGISTRY_ID,
            "case {case:?}: expected the registry holding it beside the image, got {batched}"
        );
    }
}

/// RULE, the control: a name carrying the registry's own identity ahead of the repository names
/// no repository of this registry, so nothing the published URI derives may look like one — a
/// value carrying a second path segment would derive exactly such a name, and the reads would be
/// refused about the REPOSITORY instead of answering about its images.
#[tokio::test]
async fn a_registry_qualified_name_is_not_what_the_published_uri_derives() {
    let (router, _engine) = emulator_with_engine();
    // Short names only: a registry-identity segment plus the name has to stay inside
    // `RepositoryName`'s `@length(2..256)` to reach the lookup at all.
    let names = ["ab", "ecsdeploy-repo", "team/app", "a__b.c-1"];

    for region in ["eu-west-1", "us-west-2", "cn-northwest-1", "us-gov-east-1"] {
        for name in names {
            let case = format!("{region}, repository {name}");
            let created = ok_in_region(
                &router,
                &case,
                region,
                "CreateRepository",
                &json!({"repositoryName": name}),
            )
            .await;
            let uri = text(&case, &created, "/repository/repositoryUri");
            let derived = repository_named_by(&case, &format!("{uri}:latest"));

            // The identity a client composing a reference by hand may write as a path segment —
            // and what a URI carrying a second segment would hand a consumer.
            let qualified = format!("{REGISTRY_ID}.dkr.ecr.{region}/{name}");
            assert_ne!(
                derived, qualified,
                "case {case:?}: expected the published URI {uri:?} to derive the repository's own \
                 name, not a registry-qualified one"
            );
            let refused = call_in_region(
                &router,
                region,
                "ListImages",
                &json!({"repositoryName": qualified}),
            )
            .await;
            assert_eq!(
                (refused.status, refused.error_code()),
                (400, REPOSITORY_NOT_FOUND),
                "case {case:?}: expected 400 {REPOSITORY_NOT_FOUND} for {qualified:?}, got {} \
                 with {:?}",
                refused.status,
                refused.body
            );
            let expected = format!(
                "The repository with name '{qualified}' does not exist in the registry with id \
                 '{REGISTRY_ID}'"
            );
            assert_eq!(
                refused.message(),
                expected,
                "case {case:?}: expected {expected:?}, got {:?}",
                refused.message()
            );
        }
    }
}
