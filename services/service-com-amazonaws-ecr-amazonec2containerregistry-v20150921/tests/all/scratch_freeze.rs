// SPDX-License-Identifier: CC0-1.0

//! The tag a pull through cache published is FROZEN on the image that pull cached: reading it,
//! however often and on whichever plane, changes nothing a later caller sees.
//!
//! Every case goes through the router, so it exercises routing, the registry plane's own
//! authentication, the handler, the persisted state and serialization — the same path a
//! client takes.
//!
//! The RULE asserted here: **the first pull under a pull through cache rule is what caches the
//! upstream image and publishes it under the tag that pull asked for; every later read of that
//! reference — the control plane's `BatchGetImage` and `DescribeImages`, and a `docker pull` on
//! the registry endpoint — reports that same cached image, and caches nothing further.** So a
//! repeated pull neither re-imports the upstream nor moves the tag: the repository holds the
//! one image the first pull cached, whatever the account's tag-mutability posture for it is.
//!
//! The rows differ along what the rule generalises over: which plane the repeated read arrives
//! on, and whether the template covering the cached name holds its tags immutable.

use bytes::Bytes;
use serde_json::json;
use smithy_server_runtime::MultiServiceRouter;

use crate::registry_v2_pull::given_credential;
use crate::wire::{at, call, emulator, ok, registry_host_in, REGION};

/// The upstream the rule below caches from, and the `UpstreamRegistry` value naming it
/// (smithy_query operation=CreatePullThroughCacheRule, member=upstreamRegistryUrl).
const UPSTREAM_URL: &str = "public.ecr.aws";

/// See [`UPSTREAM_URL`].
const UPSTREAM_REGISTRY: &str = "ecr-public";

/// The header a registry states the content digest of what it served in.
const CONTENT_DIGEST_HEADER: &str = "docker-content-digest";

/// The digest a `docker pull` of `path` is answered, as the registry states it.
async fn pulled_digest(router: &MultiServiceRouter, path: &str, credential: &str) -> (u16, String) {
    let request = ::http::Request::builder()
        .method("GET")
        .uri(path)
        .header("host", registry_host_in(REGION))
        .header("authorization", credential)
        .body(Bytes::new())
        .expect("the test request is well formed");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let digest = response
        .headers()
        .get(CONTENT_DIGEST_HEADER)
        .map(|value| String::from_utf8_lossy(value.as_bytes()).to_string())
        .unwrap_or_default();
    (status, digest)
}

/// Reading a cached reference again reports the image the first pull cached, on either plane,
/// and leaves the repository holding exactly that one image.
#[tokio::test]
async fn reading_a_cached_reference_again_reports_the_image_the_first_pull_cached() {
    // (case, the prefix the rule and the template cover, the tag mutability the template
    // authors, the path under the prefix, the tag the pull asks for)
    let rows = [
        (
            "a cached tag the template holds immutable",
            "freeze-immutable",
            "IMMUTABLE",
            "docker/library/alpine",
            "3.20",
        ),
        (
            "a cached tag the template leaves mutable",
            "freeze-mutable",
            "MUTABLE",
            "docker/library/busybox",
            "1.36.1",
        ),
    ];

    for (case, prefix, mutability, path, tag) in rows {
        let router = emulator();
        let credential = given_credential(&router).await;
        ok(
            &router,
            case,
            "CreateRepositoryCreationTemplate",
            &json!({
                "prefix": prefix,
                "appliedFor": ["PULL_THROUGH_CACHE"],
                "imageTagMutability": mutability,
            }),
        )
        .await;
        ok(
            &router,
            case,
            "CreatePullThroughCacheRule",
            &json!({
                "ecrRepositoryPrefix": prefix,
                "upstreamRegistryUrl": UPSTREAM_URL,
                "upstreamRegistry": UPSTREAM_REGISTRY,
            }),
        )
        .await;
        let repository = format!("{prefix}/{path}");

        // The first pull: it caches the upstream image and publishes it under the tag.
        let (status, cached) =
            pulled_digest(&router, &format!("/v2/{repository}/manifests/{tag}"), &credential).await;
        assert_eq!(
            status, 200,
            "case {case:?}: the first pull must be served from the cache it fills, got {status}"
        );
        assert!(
            cached.starts_with("sha256:"),
            "case {case:?}: the pull must state the cached image's digest, got {cached:?}"
        );

        // Every later read of the same reference, on either plane, reports that image.
        for attempt in ["the second pull", "the third pull"] {
            let (status, again) =
                pulled_digest(&router, &format!("/v2/{repository}/manifests/{tag}"), &credential)
                    .await;
            assert_eq!(
                (status, again.as_str()),
                (200, cached.as_str()),
                "case {case:?}/{attempt}: a repeated pull must report the cached image, got \
                 {status} with {again:?}"
            );
        }
        let read = call(
            &router,
            "BatchGetImage",
            &json!({"repositoryName": repository, "imageIds": [{"imageTag": tag}]}),
        )
        .await;
        assert_eq!(
            at(&read.body, "/images/0/imageId/imageDigest"),
            json!(cached),
            "case {case:?}: the control plane must report the cached image, got {}",
            read.body
        );

        // And the reads cached nothing further: the repository holds the one image.
        let described = ok(
            &router,
            case,
            "DescribeImages",
            &json!({"repositoryName": repository}),
        )
        .await;
        let held: Vec<String> = described["imageDetails"]
            .as_array()
            .unwrap_or_else(|| panic!("case {case:?}: expected image details, got {described}"))
            .iter()
            .map(|detail| detail["imageDigest"].as_str().unwrap_or_default().to_string())
            .collect();
        assert_eq!(
            held,
            vec![cached.clone()],
            "case {case:?}: the repeated reads must have cached nothing further, got {held:?}"
        );
    }
}
