// SPDX-License-Identifier: CC0-1.0

//! The repository Amazon ECR creates while populating a pull through cache, and what a push
//! may then do to the tag that cache published — end to end over the wire.
//!
//! Every case goes through the router, so it exercises routing, deserialization, the handler,
//! the persisted state and serialization — the same path a client takes.
//!
//! The RULE asserted over the table below: **a repository Amazon ECR creates while populating
//! a pull through cache is created FROM the repository creation template covering its name
//! whose `appliedFor` names `PULL_THROUGH_CACHE`, and carries that template's settings from
//! the moment it exists — its `imageTagMutability` and the exclusion filters that go with it,
//! and the `resourceTags` it states — so the account's tag-mutability posture governs the tag
//! the cache published: a push aiming another manifest at that tag is refused
//! `ImageTagAlreadyExistsException` exactly where the template made the tag immutable, and
//! accepted exactly where it did not.**
//!
//! The rows differ along what the rule generalises over: which mutability the template
//! authors, which exclusion filters go with it and whether they cover the cached tag, how the
//! prefix is spelled, and how many namespace levels the cached path carries under it.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::wire::{
    at, call, emulator, given_layer, layer_digest, ok, refused, REGION, REGISTRY_ID,
};

/// The Docker image manifest schema a push sends, as `imageManifestMediaType` names it
/// (smithy_query operation=PutImage, member=imageManifestMediaType).
const DOCKER_V2_MANIFEST: &str = "application/vnd.docker.distribution.manifest.v2+json";

/// The media type a Docker image configuration blob carries.
const DOCKER_CONFIG_MEDIA_TYPE: &str = "application/vnd.docker.container.image.v1+json";

/// The media type a Docker filesystem layer carries.
const DOCKER_LAYER_MEDIA_TYPE: &str = "application/vnd.docker.image.rootfs.diff.tar.gzip";

/// The upstream a row's rule caches from, and the `UpstreamRegistry` value naming it
/// (smithy_query operation=CreatePullThroughCacheRule, member=upstreamRegistryUrl).
const UPSTREAM_URL: &str = "public.ecr.aws";

/// See [`UPSTREAM_URL`].
const UPSTREAM_REGISTRY: &str = "ecr-public";

/// The error a push over a tag the repository holds immutable is refused with.
const TAG_ALREADY_EXISTS: &str = "ImageTagAlreadyExistsException";

/// Register the template for `prefix` applying to the pull-through-cache scenario, with the
/// tag mutability `mutability` and whatever exclusion filters go with it.
async fn given_template(
    router: &MultiServiceRouter,
    case: &str,
    prefix: &str,
    mutability: &str,
    filters: &Value,
) {
    let mut request = json!({
        "prefix": prefix,
        "appliedFor": ["PULL_THROUGH_CACHE"],
        "imageTagMutability": mutability,
        "resourceTags": [{"Key": "cached-by", "Value": "template"}],
    });
    if !filters.as_array().is_none_or(Vec::is_empty) {
        request["imageTagMutabilityExclusionFilters"] = filters.clone();
    }
    ok(router, case, "CreateRepositoryCreationTemplate", &request).await;
}

/// Register the pull through cache rule caching `prefix` from the public gallery.
async fn given_rule(router: &MultiServiceRouter, case: &str, prefix: &str) {
    ok(
        router,
        case,
        "CreatePullThroughCacheRule",
        &json!({
            "ecrRepositoryPrefix": prefix,
            "upstreamRegistryUrl": UPSTREAM_URL,
            "upstreamRegistry": UPSTREAM_REGISTRY,
        }),
    )
    .await;
}

/// Pull `tag` of `repository` through the cache — the read that creates the repository — and
/// answer the digest the cached image was stored under.
pub(crate) async fn given_cached_image(
    router: &MultiServiceRouter,
    case: &str,
    repository: &str,
    tag: &str,
) -> String {
    let read = call(
        router,
        "BatchGetImage",
        &json!({"repositoryName": repository, "imageIds": [{"imageTag": tag}]}),
    )
    .await;
    assert_eq!(
        read.status, 200,
        "case {case:?}: the first pull under the rule must cache the upstream image, got {} \
         with {:?}",
        read.status, read.body
    );
    at(&read.body, "/images/0/imageId/imageDigest")
        .as_str()
        .unwrap_or_else(|| {
            panic!(
                "case {case:?}: the cached image must have a digest: {}",
                read.body
            )
        })
        .to_string()
}

/// A manifest referencing blobs put into `repository` under `seed`, so each call builds a
/// document of its own.
pub(crate) async fn given_manifest(
    router: &MultiServiceRouter,
    case: &str,
    repository: &str,
    seed: &str,
) -> String {
    let config_bytes = format!("{seed}-config").into_bytes();
    let config = given_layer(router, case, repository, &config_bytes).await;
    let layer_bytes = format!("{seed}-layer").into_bytes();
    let layer = given_layer(router, case, repository, &layer_bytes).await;
    json!({
        "schemaVersion": 2,
        "mediaType": DOCKER_V2_MANIFEST,
        "config": {
            "mediaType": DOCKER_CONFIG_MEDIA_TYPE,
            "digest": config,
            "size": config_bytes.len(),
        },
        "layers": [{
            "mediaType": DOCKER_LAYER_MEDIA_TYPE,
            "digest": layer,
            "size": layer_bytes.len(),
        }],
    })
    .to_string()
}

/// One row of the templated-cache table.
struct Row {
    /// What this row is about, named by every assertion it makes.
    case: &'static str,
    /// The prefix the template and the rule are both registered for.
    prefix: &'static str,
    /// The path under the prefix the pull addresses.
    path: &'static str,
    /// The tag it asks for.
    tag: &'static str,
    /// The `imageTagMutability` the template authors.
    mutability: &'static str,
    /// The exclusion filters that go with it, where the setting takes any.
    filters: fn() -> Value,
    /// Whether a push may then aim another manifest at the tag the cache published.
    movable: bool,
}

/// A repository a pull through cache creates is created FROM the template covering it, and
/// that template's tag-mutability posture governs the tag the cache published.
#[tokio::test]
async fn a_cache_created_repository_carries_the_settings_of_its_template() {
    let rows = [
        Row {
            case: "an immutable template over a plain prefix",
            prefix: "rct-immutable",
            path: "docker/library/alpine",
            tag: "3.20",
            mutability: "IMMUTABLE",
            filters: || json!([]),
            movable: false,
        },
        Row {
            case: "a mutable template over a nested prefix",
            prefix: "team/rct-mutable",
            path: "docker/library/busybox",
            tag: "1.36.1",
            mutability: "MUTABLE",
            filters: || json!([]),
            movable: true,
        },
        Row {
            case: "an immutable-with-exclusion template whose filter covers the cached tag",
            prefix: "rct-excluded",
            path: "docker/library/nginx",
            tag: "1.27",
            mutability: "IMMUTABLE_WITH_EXCLUSION",
            filters: || json!([{"filterType": "WILDCARD", "filter": "1.*"}]),
            movable: true,
        },
        Row {
            case: "a mutable-with-exclusion template whose filter covers the cached tag",
            prefix: "rct-locked",
            path: "docker/library/httpd",
            tag: "2.4",
            mutability: "MUTABLE_WITH_EXCLUSION",
            filters: || json!([{"filterType": "WILDCARD", "filter": "2.*"}]),
            movable: false,
        },
    ];

    for row in &rows {
        let case = row.case;
        let router = emulator();
        let filters = (row.filters)();
        given_template(&router, case, row.prefix, row.mutability, &filters).await;
        given_rule(&router, case, row.prefix).await;
        let repository = format!("{}/{}", row.prefix, row.path);
        let cached = given_cached_image(&router, case, &repository, row.tag).await;

        let described = ok(
            &router,
            case,
            "DescribeRepositories",
            &json!({"repositoryNames": [repository]}),
        )
        .await;
        assert_eq!(
            at(&described, "/repositories/0/imageTagMutability"),
            json!(row.mutability),
            "case {case:?}: the cache-created repository must carry the template's tag \
             mutability, got {described}"
        );
        assert_eq!(
            at(&described, "/repositories/0/imageTagMutabilityExclusionFilters"),
            if filters.as_array().is_none_or(Vec::is_empty) {
                // A repository carrying no exclusion filter reports none at all.
                Value::Null
            } else {
                filters.clone()
            },
            "case {case:?}: the cache-created repository must carry the template's exclusion \
             filters, got {described}"
        );
        let tags = ok(
            &router,
            case,
            "ListTagsForResource",
            &json!({
                "resourceArn":
                    format!("arn:aws:ecr:{REGION}:{REGISTRY_ID}:repository/{repository}"),
            }),
        )
        .await;
        assert_eq!(
            at(&tags, "/tags"),
            json!([{"Key": "cached-by", "Value": "template"}]),
            "case {case:?}: the cache-created repository must carry the template's resource \
             tags, got {tags}"
        );

        // What the template's posture DOES: a push aiming another manifest at the tag the
        // cache published is taken exactly where that posture allows the tag to move.
        let rival = given_manifest(&router, case, &repository, "rival").await;
        let request = json!({
            "repositoryName": repository,
            "imageManifest": rival,
            "imageTag": row.tag,
        });
        let expected_digest = if row.movable {
            let moved = ok(&router, case, "PutImage", &request).await;
            assert_eq!(
                at(&moved, "/image/imageId/imageDigest"),
                json!(layer_digest(rival.as_bytes())),
                "case {case:?}: a repository whose template allows this tag to move must take \
                 the push, got {moved}"
            );
            layer_digest(rival.as_bytes())
        } else {
            let body = refused(&router, case, "PutImage", &request, TAG_ALREADY_EXISTS).await;
            assert_eq!(
                body["message"],
                json!(format!(
                    "The image tag '{}' already exists in the '{repository}' repository and \
                     cannot be overwritten because the tag is immutable.",
                    row.tag
                )),
                "case {case:?}: the refusal must name the tag and the repository, got {body}"
            );
            cached
        };
        let resolved = call(
            &router,
            "BatchGetImage",
            &json!({"repositoryName": repository, "imageIds": [{"imageTag": row.tag}]}),
        )
        .await;
        assert_eq!(
            at(&resolved.body, "/images/0/imageId/imageDigest"),
            json!(expected_digest),
            "case {case:?}: the tag must resolve to the image the registry's own posture \
             leaves it on, got {}",
            resolved.body
        );
    }
}
