// SPDX-License-Identifier: CC0-1.0

//! Which IMAGE a container's reported manifest digest identifies — driven end to end over the
//! shared wire harness in [`crate::ecs_wire`], so every value asserted is read back through
//! `DescribeTasks`.
//!
//! The rule under test: **a container reports the manifest digest of the image IT runs
//! (`Container$imageDigest`, "The container image manifest digest"), so the value is a function
//! of that container definition's own image reference and of nothing else — two containers of
//! one task running two different releases report two different digests, every container
//! running ONE release reports the one digest whichever task it belongs to and however the
//! reference spells that release, and a container whose image no registry this emulator holds
//! resolved reports no digest at all.**
//!
//! [`crate::published_image_digest`] asks the same question of one container per task, one task
//! per release: that is the registry's half, which release a reference names. This suite is the
//! other half — that the digest identifies the IMAGE rather than the container, the task or the
//! read that reported it — which is what a client comparing a running task's digest against the
//! one it pushed, or against another task's, depends on.
//!
//! The rows differ along what the rule generalises over: WHICH release the reference names (four
//! repositories, two releases of one of them), whether the reference spells that release the way
//! another container of the same task spells it — the mirrored registry's bare name, that
//! registry's own namespace, a name carrying no tag at all, and the gallery's alias for the same
//! mirror — whether this emulator holds the repository's own entry or only the mirrored
//! catalogue's listing of it, and whether a registry it holds answers for the reference at all.
//!
//! What is asserted is the digest's FORM, its IDENTITY and WHOSE it is — `sha256:` and that
//! algorithm's 64 hexadecimal digits, equal for every container of one release, distinct between
//! releases, and equal to the digest the REGISTRY that serves that release publishes for it
//! ([`registry_digest`], that registry's own answer) — never one run's value: the digest is the
//! registry's, taken over the manifest it resolved, and Amazon ECS reports it rather than
//! composing one of its own.

use std::collections::BTreeMap;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::ecs_wire::{
    assert_absent, awsvpc_network_configuration, container_of, create_cluster, is_sha256_digest,
    list, ok, poll_until, service, string,
};

/// The cluster both tasks below run in.
const CLUSTER: &str = "containerimagedigest";

/// The one revision both tasks run, whose containers name the rows' images.
const FAMILY: &str = "containerimagedigest";

/// `Task$lastStatus` of a task whose containers are running, which is after its images were
/// fetched.
const RUNNING: &str = "RUNNING";

/// A program that keeps a container up for as long as its task lives, so every container settles
/// the same way whatever the image it ran declares as its own program.
const STAYS_UP: [&str; 3] = ["sh", "-c", "while true; do sleep 1; done"];

/// One container of the revision: the reference it runs, and WHICH release that reference names
/// — the key containers of one release share, and `None` for a reference no registry this
/// emulator holds answers for.
struct Row {
    name: &'static str,
    image: &'static str,
    release: Option<&'static str>,
}

/// The containers, all of them in the ONE revision both tasks run.
fn rows() -> Vec<Row> {
    vec![
        Row {
            name: "movingrelease",
            image: "busybox:latest",
            release: Some("busybox:latest"),
        },
        Row {
            // The same release, spelled with the namespace the mirrored images live in: one
            // release is one manifest, so this container of the same task reports the digest its
            // sibling does.
            name: "movingreleasenamespaced",
            image: "library/busybox:latest",
            release: Some("busybox:latest"),
        },
        Row {
            name: "pinnedrelease",
            image: "busybox:1.36",
            release: Some("busybox:1.36"),
        },
        Row {
            name: "secondrepository",
            image: "nginx:1.27",
            release: Some("nginx:1.27"),
        },
        Row {
            name: "thirdrepository",
            image: "httpd:2.4",
            release: Some("httpd:2.4"),
        },
        Row {
            // A repository the mirrored catalogue LISTS whose own entry this emulator does not
            // hold: the mirror publishes its releases, so the fetch is served and the manifest it
            // resolves is that release's own.
            name: "unheldentry",
            image: "maven:3",
            release: Some("maven:3"),
        },
        Row {
            // The same release again, named with NO tag: a reference that names none asks for the
            // moving tag a container runtime completes it with, so this container of the same
            // task reports that release's digest too.
            name: "implicittag",
            image: "busybox",
            release: Some("busybox:latest"),
        },
        Row {
            // And the same release through the GALLERY's own alias for the mirror it is carried
            // in: one release is one manifest whichever registry's spelling addresses it.
            name: "galleryalias",
            image: "public.ecr.aws/docker/library/busybox:latest",
            release: Some("busybox:latest"),
        },
        Row {
            // Another registry altogether, which no store here lists: nothing resolved a manifest
            // for it, so the container has no digest to report.
            name: "otherregistry",
            image: "registry.example.com/library/busybox:1.36",
            release: None,
        },
    ]
}

/// How much memory each container of the revision reserves, small enough that every row fits
/// inside the task size below.
const CONTAINER_MEMORY: u32 = 64;

/// What the REGISTRY that serves the release `image` names answers for it: the manifest digest
/// it publishes for that release, taken from that registry's OWN reading of the reference
/// ([`::service_com_amazonaws_ecrpublic_spencerfrontendservice::state::published_images`] for the
/// mirror of the Docker Official Images and for the gallery's alias of it), and `None` for a
/// reference no registry this emulator holds answers for.
///
/// The oracle every row is checked against. `Container$imageDigest` is "The container image
/// manifest digest", which is the digest the registry resolved the container's reference to — so
/// the value a container reports belongs to the registry that holds the image rather than being
/// one Amazon ECS composed, which is what a client comparing a running task's digest against the
/// one the registry handed it depends on.
///
/// A reference naming no tag names the moving one both registries read such a reference as naming
/// ([`::service_com_amazonaws_ecrpublic_spencerfrontendservice::state::gallery_pull::DEFAULT_IMAGE_TAG`]).
fn registry_digest(image: &str) -> Option<String> {
    use ::service_com_amazonaws_ecrpublic_spencerfrontendservice::state::{
        gallery_pull, published_images,
    };

    // A reference into the gallery is read by the gallery's own reader; every other spelling here
    // names the registry those images are mirrored from, whose catalogue answers for the
    // repository path as that registry spells it.
    if let Some(reference) = gallery_pull::parse_gallery_reference(image) {
        return published_images::published_image_digest(&reference);
    }
    let (repository_path, image_tag) = image
        .rsplit_once(':')
        .unwrap_or((image, gallery_pull::DEFAULT_IMAGE_TAG));
    published_images::official_image_digest(repository_path, image_tag)
}

/// Register the one revision, every row a container of it.
async fn register(router: &MultiServiceRouter, rows: &[Row], case: &str) {
    let containers: Vec<Value> = rows
        .iter()
        .map(|row| {
            json!({
                "name": row.name,
                "image": row.image,
                "memory": CONTAINER_MEMORY,
                "essential": true,
                "command": STAYS_UP,
            })
        })
        .collect();
    ok(
        router,
        "RegisterTaskDefinition",
        json!({
            "family": FAMILY,
            "networkMode": "awsvpc",
            "cpu": "512",
            "memory": "1024",
            "requiresCompatibilities": ["FARGATE"],
            "containerDefinitions": containers,
        }),
        case,
    )
    .await;
}

/// Run one task of the revision and answer its ARN.
async fn run(router: &MultiServiceRouter, case: &str) -> String {
    let body = ok(
        router,
        "RunTask",
        json!({
            "cluster": CLUSTER,
            "taskDefinition": FAMILY,
            "launchType": "FARGATE",
            "count": 1,
            "networkConfiguration": awsvpc_network_configuration(),
        }),
        case,
    )
    .await;
    let tasks = list(&body, "tasks", case);
    let task = tasks
        .first()
        .unwrap_or_else(|| panic!("case {case:?}: expected RunTask to place one task, got {body}"));
    string(task, "taskArn", case)
}

/// One task, as `DescribeTasks` reports it.
async fn describe_task(router: &MultiServiceRouter, task_arn: &str, case: &str) -> Value {
    let body = ok(
        router,
        "DescribeTasks",
        json!({ "cluster": CLUSTER, "tasks": [task_arn] }),
        case,
    )
    .await;
    list(&body, "tasks", case)
        .into_iter()
        .next()
        .unwrap_or_else(|| panic!("case {case:?}: expected one task back, got {body}"))
}

/// That task once its containers are RUNNING — which is after their images were fetched — read
/// again until they are.
async fn running_task(router: &MultiServiceRouter, task_arn: &str, case: &str) -> Value {
    poll_until(
        case,
        "the task to reach RUNNING, which is after its images were fetched",
        || describe_task(router, task_arn, case),
        |task| task["lastStatus"] == json!(RUNNING),
    )
    .await
}

/// The digest each row's container of `task` reports, keyed by the container's name — and the
/// absence a row no registry resolved reports asserted on the way.
fn reported_digests(task: &Value, rows: &[Row], case: &str) -> BTreeMap<&'static str, String> {
    let mut reported = BTreeMap::new();
    for row in rows {
        let container = container_of(task, row.name, case);
        let case = format!("{case}: {} running {}", row.name, row.image);
        let Some(release) = row.release else {
            assert_absent(&container, "imageDigest", &case);
            continue;
        };
        let digest = string(&container, "imageDigest", &case);
        assert!(
            is_sha256_digest(&digest),
            "case {case:?}: expected the sha256 manifest digest of the release {release:?}, got \
             {digest:?}"
        );
        // And it is the REGISTRY's digest for that release, not one Amazon ECS composed.
        let registrys = registry_digest(row.image);
        assert_eq!(
            registrys.as_deref(),
            Some(digest.as_str()),
            "case {case:?}: expected the digest the registry serving the release {release:?} \
             publishes for it ({registrys:?}), got {digest:?}"
        );
        reported.insert(row.name, digest);
    }
    reported
}

#[tokio::test]
async fn a_containers_digest_identifies_the_image_that_container_runs() {
    let case = "one revision, two tasks";
    let router = service();
    create_cluster(&router, CLUSTER, case).await;

    let rows = rows();
    register(&router, &rows, case).await;
    // Both tasks are placed first and read afterwards: each settles on its own clock, so the
    // pair costs one start rather than two.
    let first_arn = run(&router, case).await;
    let second_arn = run(&router, case).await;

    let first = reported_digests(&running_task(&router, &first_arn, case).await, &rows, case);
    let second = reported_digests(&running_task(&router, &second_arn, case).await, &rows, case);

    // The digest is the IMAGE's: every container running one release reports the one digest,
    // whichever container of whichever task it is and however its reference spells that release.
    let mut by_release: BTreeMap<&str, (&str, String)> = BTreeMap::new();
    for row in &rows {
        let Some(release) = row.release else { continue };
        let digest = first
            .get(row.name)
            .unwrap_or_else(|| panic!("case {case:?}: expected a digest for {}", row.name));
        assert_eq!(
            second.get(row.name),
            Some(digest),
            "case {case:?}: expected {} to report the digest of {} in every task that runs it, \
             got {:?} against {digest:?}",
            row.name,
            row.image,
            second.get(row.name)
        );
        match by_release.get(release) {
            Some((first_container, first_digest)) => assert_eq!(
                digest, first_digest,
                "case {case:?}: expected {} running {} to report the digest {first_container} \
                 already reported for the release {release:?}, got {digest:?} against \
                 {first_digest:?}",
                row.name, row.image
            ),
            None => {
                by_release.insert(release, (row.name, digest.clone()));
            }
        }
    }

    // And two releases are two manifests, so no two of them share a digest — which is what makes
    // the value identify WHICH image a container is on, rather than merely being well formed.
    let reported: Vec<(&&str, &(&str, String))> = by_release.iter().collect();
    for (index, (release, (container, digest))) in reported.iter().enumerate() {
        for (other_release, (other_container, other_digest)) in &reported[index + 1..] {
            assert_ne!(
                digest, other_digest,
                "case {case:?}: expected {container} running the release {release:?} and \
                 {other_container} running {other_release:?} to report two digests, got \
                 {digest:?} twice"
            );
        }
    }
    assert_eq!(
        by_release.len(),
        5,
        "case {case:?}: expected the five releases the containers name to be reported, got \
         {by_release:?}"
    );

    // A read reports: the same task read again carries the same digests.
    let again = reported_digests(&describe_task(&router, &first_arn, case).await, &rows, case);
    assert_eq!(
        again, first,
        "case {case:?}: expected a second read of the task to report the digests the first \
         reported, got {again:?} against {first:?}"
    );
}
