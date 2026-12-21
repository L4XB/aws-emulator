// SPDX-License-Identifier: CC0-1.0

//! What the SECOND pod that wants an image a pull through cache rule covers is served, and
//! what the registry holds once a node group's nodes have pulled through that rule more
//! than once.
//!
//! The RULE under test: **the kubelet of a node a pod was scheduled onto fetches the
//! container's image from the registry its reference addresses, and a reference under the
//! `ecrRepositoryPrefix` of a pull through cache rule is served out of this account's
//! private registry — "a way to cache images from an upstream registry source in your
//! Amazon ECR private registry" (`CreatePullThroughCacheRule`) — so the upstream image is
//! imported ONCE, by the first pull that addresses it, and every later pull of that same
//! reference is served from the mirrored repository that import materialised: the same
//! manifest digest, with no second repository and no second image behind it. A reference
//! asking for another release of a mirrored repository, or for another path under the same
//! prefix, is an image of its own, so it is imported in its turn — into the same repository
//! under its own tag, or into a repository of its own.**
//!
//! Which is what a managed node group is for: its nodes run a pod, then another, then the
//! pod a second node group's nodes take, and each of them pulls. A mirror that was created
//! only for the first of those, or created again for every one, would leave the registry
//! reporting something no sequence of pulls could have produced.
//!
//! The rows differ along what the rule generalises over: how the pull that follows relates
//! to the one before it — the same reference again from another pod of the same node group,
//! the same reference from a pod on ANOTHER cluster's node group under another node role,
//! another release of the repository the first pull mirrored, and another path under the
//! same rule's prefix.
//!
//! What this adds to the suite beside it, `nodegroup_node_pulls_its_cached_image.rs` — whose
//! estate, cache rule and node roles it reuses rather than standing a second copy of them up
//! — is the pulls AFTER the first: that suite pulls each reference once, so what a repeated
//! pull is served and what the registry is left holding is only decided here.
//!
//! Every digest asserted here is read back out of the registry's own record of the image
//! (`DescribeImages`), never written down in this file, and every wait is for a CONDITION,
//! re-read until it holds or a generous deadline passes; nothing here measures elapsed time.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::kubernetes_api::{dial, Kubeconfig};
use crate::kubernetes_container_run::pod_until;
use crate::nodegroup_node_pulls_its_cached_image::{
    cluster_with_a_ready_node, create_cache_rule, described_repositories, ecr, emulator, node_role,
    proxy_registry_host, CONTAINER, ECR_READ_POLICY, WORKER_NODE_POLICY,
};

/// The prefix the rule every row pulls through caches its mirrors under.
const PREFIX: &str = "cached-twice";

/// The program every container of this suite runs: it writes a line and exits zero, so a
/// pod that was served its image reaches a terminal phase of its own accord.
const COMMAND: &[&str] = &["sh", "-c", "echo pulled-ok"];

/// Whether a row's pull must resolve to the digest the suite's FIRST pull resolved — the
/// same reference being the same image — or to an image of its own.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Resolves {
    AsTheFirstPull,
    ToAnImageOfItsOwn,
}

/// One pull of the sequence: the pod that makes it, the estate whose node group takes that
/// pod, the reference it addresses under the rule's prefix, and what the registry must hold
/// once it has been served.
struct Pull {
    case: &'static str,
    pod: &'static str,
    /// Whether the pod is created on the SECOND cluster — a node group of its own, under a
    /// node role of its own — rather than on the first.
    on_the_second_estate: bool,
    /// The path under the rule's prefix the reference addresses.
    path: &'static str,
    /// The release the reference asks for.
    tag: &'static str,
    /// Every repository the registry must hold once this pull has been served, as paths
    /// under the rule's prefix.
    repositories_after: &'static [&'static str],
    /// How many images the repository this pull addressed must hold once it has been
    /// served: one per release that was imported into it.
    images_after: usize,
    resolves: Resolves,
}

/// The sequence under test, in the order it is driven: each row is a pull made after every
/// row above it has been served.
const PULLS: &[Pull] = &[
    Pull {
        case: "the first pull of a reference the rule covers",
        pod: "cached-first",
        on_the_second_estate: false,
        path: "amazonlinux/amazonlinux",
        tag: "latest",
        repositories_after: &["amazonlinux/amazonlinux"],
        images_after: 1,
        resolves: Resolves::AsTheFirstPull,
    },
    Pull {
        case: "the same reference again, from another pod of the same node group",
        pod: "cached-again",
        on_the_second_estate: false,
        path: "amazonlinux/amazonlinux",
        tag: "latest",
        repositories_after: &["amazonlinux/amazonlinux"],
        images_after: 1,
        resolves: Resolves::AsTheFirstPull,
    },
    Pull {
        case: "the same reference from a pod on another cluster's node group",
        pod: "cached-elsewhere",
        on_the_second_estate: true,
        path: "amazonlinux/amazonlinux",
        tag: "latest",
        repositories_after: &["amazonlinux/amazonlinux"],
        images_after: 1,
        resolves: Resolves::AsTheFirstPull,
    },
    Pull {
        case: "another release of the repository the first pull mirrored",
        pod: "cached-release",
        on_the_second_estate: false,
        path: "amazonlinux/amazonlinux",
        tag: "2023",
        repositories_after: &["amazonlinux/amazonlinux"],
        images_after: 2,
        resolves: Resolves::ToAnImageOfItsOwn,
    },
    Pull {
        case: "another path under the same rule's prefix",
        pod: "cached-other-path",
        on_the_second_estate: false,
        path: "pause",
        tag: "3.9",
        repositories_after: &["amazonlinux/amazonlinux", "pause"],
        images_after: 1,
        resolves: Resolves::ToAnImageOfItsOwn,
    },
];

/// The repository of the account's registry a row's reference addresses.
fn repository_of(path: &str) -> String {
    format!("{PREFIX}/{path}")
}

/// The manifest a row's pod is created from: one container running that row's reference
/// under a restart policy that starts nothing again, so the pod reports the phase its
/// container reached.
fn manifest(pull: &Pull, image: &str) -> Value {
    json!({
        "metadata": { "name": pull.pod },
        "spec": {
            "restartPolicy": "Never",
            "containers": [{
                "name": CONTAINER,
                "image": image,
                "command": COMMAND,
            }],
        },
    })
}

/// The images Amazon ECR's own read reports for `repository`.
async fn described_images(router: &MultiServiceRouter, case: &str, repository: &str) -> Vec<Value> {
    let (status, body) = ecr(
        router,
        "DescribeImages",
        &json!({ "repositoryName": repository }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: the images of {repository:?} must be served, got {status} {body}"
    );
    body["imageDetails"]
        .as_array()
        .cloned()
        .unwrap_or_default()
}

/// The digest the registry holds `tag` of `repository` at, read off that service's own
/// record of the image rather than stated here.
fn digest_of_tag(case: &str, images: &[Value], tag: &str) -> String {
    let detail = images
        .iter()
        .find(|detail| {
            detail["imageTags"]
                .as_array()
                .is_some_and(|tags| tags.iter().any(|held| held == &json!(tag)))
        })
        .unwrap_or_else(|| {
            panic!("case {case:?}: the registry must hold the tag {tag:?}, got {images:?}")
        });
    detail["imageDigest"]
        .as_str()
        .unwrap_or_else(|| {
            panic!("case {case:?}: the held image must report its digest, got {detail}")
        })
        .to_string()
}

/// The digest a served pod's container reports for the image it was given: `imageID` is
/// `<repository>@<digest>`, "ImageID of the container's image", so the digest is what
/// follows the separator.
fn reported_digest(case: &str, status: &Value) -> String {
    let image_id = status["imageID"].as_str().unwrap_or_default();
    image_id
        .split_once('@')
        .unwrap_or_else(|| {
            panic!(
                "case {case:?}: the container must report <repository>@<digest>, got \
                 {image_id:?}"
            )
        })
        .1
        .to_string()
}

#[tokio::test]
async fn a_covered_image_is_imported_once_and_every_later_pull_is_served_from_the_mirror() {
    let (router, engine) = emulator();

    // THE RULE AND THE TWO ESTATES ITS PULLS ARE MADE FROM: two clusters, each with a
    // managed node group of its own under a node role of its own, both carrying the grants a
    // node that pulls needs.
    create_cache_rule(&router, PREFIX).await;
    let first_role = node_role(
        &router,
        "eksCachedImportFirstNodeRole",
        &[WORKER_NODE_POLICY, ECR_READ_POLICY],
    )
    .await;
    let second_role = node_role(
        &router,
        "eksCachedImportSecondNodeRole",
        &[WORKER_NODE_POLICY, ECR_READ_POLICY],
    )
    .await;
    let (first, _) = cluster_with_a_ready_node(
        &router,
        &engine,
        "cached-import-first",
        &first_role,
        "i-0eee5555eee5555ee",
        "10.0.5.55",
    )
    .await;
    let (second, _) = cluster_with_a_ready_node(
        &router,
        &engine,
        "cached-import-second",
        &second_role,
        "i-0fff6666fff6666ff",
        "10.0.6.66",
    )
    .await;
    let registry = proxy_registry_host(&router).await;
    let held = described_repositories(&router).await;
    assert!(
        held.is_empty(),
        "setup: the registry must hold no repository before any pull, got {held:?}"
    );

    // The digest the FIRST pull of the sequence resolved to, which the rows that address the
    // same reference again must be served.
    let mut first_digest: Option<String> = None;

    for pull in PULLS {
        let case = pull.case;
        let config: &Kubeconfig = if pull.on_the_second_estate {
            &second
        } else {
            &first
        };
        let repository = repository_of(pull.path);
        let image = format!("{registry}/{repository}:{}", pull.tag);

        let created = dial(
            config,
            case,
            "POST",
            "/api/v1/namespaces/default/pods",
            Some(&manifest(pull, &image)),
        )
        .await;
        assert_eq!(
            created.status, 201,
            "case {case:?}: the pod must be created, got {created:?}"
        );
        let concluded = pod_until(
            config,
            case,
            pull.pod,
            "the pod to reach a terminal phase",
            |read| {
                read.body["status"]["phase"] == json!("Succeeded")
                    || read.body["status"]["phase"] == json!("Failed")
            },
        )
        .await;
        assert_eq!(
            concluded.body["status"]["phase"],
            json!("Succeeded"),
            "case {case:?}: the served pull leaves the container's own status to decide the \
             phase, got {}",
            concluded.body
        );
        let status = concluded.body["status"]["containerStatuses"][0].clone();
        assert_eq!(
            status["state"]["terminated"]["exitCode"],
            json!(0),
            "case {case:?}: expected the status the program exited with, got {status}"
        );

        // WHAT THE REGISTRY SERVED IT: the digest the container reports is the one that
        // service holds the tag the pull asked for at.
        let served = reported_digest(case, &status);
        let images = described_images(&router, case, &repository).await;
        assert_eq!(
            served,
            digest_of_tag(case, &images, pull.tag),
            "case {case:?}: the container must report the digest the registry holds for \
             {:?}, got {served:?} against {images:?}",
            pull.tag
        );

        // AND WHAT THE IMPORT LEFT BEHIND: one image per release imported into the
        // repository the reference addressed, and one repository per path pulled through the
        // rule — never a second copy made for a pull that was already mirrored.
        assert_eq!(
            images.len(),
            pull.images_after,
            "case {case:?}: expected {} image(s) in {repository:?}, got {images:?}",
            pull.images_after
        );
        let mut reported = described_repositories(&router).await;
        reported.sort();
        let mut expected: Vec<String> = pull
            .repositories_after
            .iter()
            .map(|path| repository_of(path))
            .collect();
        expected.sort();
        assert_eq!(
            reported, expected,
            "case {case:?}: expected the registry to hold {expected:?}, got {reported:?}"
        );

        match pull.resolves {
            Resolves::AsTheFirstPull => match &first_digest {
                None => first_digest = Some(served),
                Some(first) => assert_eq!(
                    &served, first,
                    "case {case:?}: the same reference is the image the first pull \
                     imported, got {served:?} against {first:?}"
                ),
            },
            Resolves::ToAnImageOfItsOwn => {
                let first = first_digest
                    .as_deref()
                    .unwrap_or_else(|| panic!("case {case:?}: the first pull runs before it"));
                assert_ne!(
                    served, first,
                    "case {case:?}: another reference is an image of its own, got the \
                     digest {served:?} the first pull resolved"
                );
            }
        }
    }
}
