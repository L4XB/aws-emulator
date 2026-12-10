// SPDX-License-Identifier: CC0-1.0

//! What NAMES a registry by its labels, and what a repository is PUBLISHED at — one value for
//! both questions, and this suite is what holds it to both.
//!
//! The rule under test: **`Repository$repositoryUri` NAMES the registry holding the repository
//! by its labels — the owning account's registry id, the fixed labels `dkr` and `ecr` and the
//! Region (`AuthorizationData$proxyEndpoint`: "The Amazon ECR registry URL format is
//! `https://aws_account_id.dkr.ecr.region.amazonaws.com`") — over the zone and the port of an
//! ADDRESS this emulator answers that registry at, with the repository's own name as the path;
//! the same labels over the zone AWS serves ITS registries in are a name this emulator READS and
//! SERVES but never announces, because it resolves at genuine Amazon ECR.**
//!
//! ```text
//! smithy_query(query="doc",shape="Repository",member="repositoryUri",model_path="services/service-com-amazonaws-ecr-amazonec2containerregistry-v20150921/smithy-model/com-amazonaws-ecr-amazonec2containerregistry-v20150921.json")
//! ```
//!
//! "The URI for the repository. You can use this URI for container image `push` and `pull`
//! operations": the value is both READ and DIALLED — a client splits it on the first `/`, takes
//! which account's and which Region's registry holds the repository off the authority's leading
//! labels, opens a connection to it and asks it for the repository the path names — so what is
//! published carries the documented labels AND is an address a client can open a connection to as
//! it stands. The labels over AWS's OWN zone are not: there they resolve at genuine Amazon ECR,
//! which would send the next push out of the emulated environment carrying the credential its
//! `docker login` was issued with.
//!
//! WHICH account's and WHICH Region's registry holds the repository is reported by the members
//! modelled for it, off the same record: `Repository$registryId` is the owning account and
//! `Repository$repositoryArn` names the Region — read on every row here — and the address itself
//! serves that one registry, which `crate::published_authority_resolves_to_the_registry_serving_it`
//! reaches and `crate::published_registry_dns_authority` reads per Region.
//!
//! The rows differ along what the rule generalises over: the Region — and so the partition —
//! whose registry holds the repository, and the form of the repository's own name.

use serde_json::{json, Value};

use crate::wire::{
    assert_published_registry_authority, assert_published_registry_namespace, at,
    dialled_repository_reference, emulator, given_layer_in_region, ok_in_region, registry_host_in,
    REGISTRY_ID,
};

/// The two fixed labels every Amazon ECR registry host carries between the owning account's id
/// and the Region, as the registry URL format `AuthorizationData$proxyEndpoint` documents it
/// (`https://aws_account_id.dkr.ecr.region.amazonaws.com`). Spelled out here rather than
/// imported, so a reading that drops them fails these rows.
const REGISTRY_LABEL_RUN: &str = ".dkr.ecr.";

/// The media type a Docker v2 manifest is pushed and served under.
const DOCKER_V2_MANIFEST: &str = "application/vnd.docker.distribution.manifest.v2+json";

/// The media type of the config blob a Docker v2 manifest references.
const DOCKER_CONFIG_MEDIA_TYPE: &str = "application/vnd.docker.container.image.v1+json";

/// The tag every image of these rows is pushed under.
const TAG: &str = "v1";

/// One repository: the Region whose registry holds it and the repository's own name.
struct Row {
    case: &'static str,
    region: &'static str,
    repository: &'static str,
}

/// The rows the test drives.
const ROWS: &[Row] = &[
    Row {
        case: "the shortest name the pattern admits, in a commercial Region",
        region: "us-west-2",
        repository: "ab",
    },
    Row {
        case: "a namespaced name, in a partition with a DNS suffix of its own",
        region: "cn-north-1",
        repository: "team/app",
    },
    Row {
        case: "a name carrying the punctuation the pattern allows, in a GovCloud Region",
        region: "us-gov-east-1",
        repository: "a.b_c--d",
    },
];

/// The string at `pointer`, or a panic naming the case and the body that carried none.
fn text(case: &str, body: &Value, pointer: &str) -> String {
    at(body, pointer)
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: expected a string at {pointer}, got {body}"))
        .to_string()
}

/// Assert that `published` — a `Repository$repositoryUri` — names its registry by the documented
/// labels, is addressed at an address this emulator answers at, and ends in the repository
/// `name`.
fn assert_published_as_an_address(case: &str, member: &str, published: &str, name: &str) {
    let (authority, namespace, path) = dialled_repository_reference(case, published);
    assert_eq!(
        path, name,
        "case {case:?}: expected the path of {member} to end in the repository's own name \
         {name:?}, got {path:?}"
    );
    assert!(
        namespace.to_ascii_lowercase().contains(REGISTRY_LABEL_RUN),
        "case {case:?}: expected {member} to name the registry holding the repository by the \
         documented labels ({REGISTRY_LABEL_RUN:?}), which is what a client reads the owning \
         account and the Region back out of, got {published:?}"
    );
    // The forms the shared harness pins for every published value: an address this emulator
    // answers that registry at, carrying the port serving it, and the registry's own labels
    // after it.
    assert_published_registry_authority(case, &authority);
    assert_published_registry_namespace(case, &namespace);
}

// ---------------------------------------------------------------------------
// RULE: a repository is published at its registry's own name over an address this emulator
// answers that registry at, and the registry host AWS publishes still NAMES that registry on the
// wire — read, served, and never announced.
// ---------------------------------------------------------------------------

#[tokio::test]
async fn every_published_value_names_the_registry_holding_the_repository() {
    for row in ROWS {
        let case = format!("{} ({}, {})", row.case, row.region, row.repository);
        let router = emulator();

        let created = ok_in_region(
            &router,
            &case,
            row.region,
            "CreateRepository",
            &json!({"repositoryName": row.repository}),
        )
        .await;
        assert_published_as_an_address(
            &case,
            "the URI the create published",
            &text(&case, &created, "/repository/repositoryUri"),
            row.repository,
        );
        // The identity of the registry holding it, reported beside the address off the same
        // record: the owning account, and the Region the ARN names.
        let registry_id = text(&case, &created, "/repository/registryId");
        assert_eq!(
            registry_id, REGISTRY_ID,
            "case {case:?}: expected the owning account beside the address, got {registry_id:?}"
        );
        let arn = text(&case, &created, "/repository/repositoryArn");
        assert_eq!(
            arn.split(':').nth(3),
            Some(row.region),
            "case {case:?}: expected the ARN beside the address to name the Region holding the \
             repository, got {arn:?}"
        );

        // Every other operation that reports the repository, and the delete that echoes the
        // record it removed.
        for (operation, body, pointer) in [
            (
                "DescribeRepositories",
                json!({"repositoryNames": [row.repository]}),
                "/repositories/0/repositoryUri",
            ),
            (
                "DeleteRepository",
                json!({"repositoryName": row.repository, "force": true}),
                "/repository/repositoryUri",
            ),
        ] {
            let answered = ok_in_region(&router, &case, row.region, operation, &body).await;
            assert_published_as_an_address(
                &case,
                &format!("the URI {operation} published"),
                &text(&case, &answered, pointer),
                row.repository,
            );
        }

        // And the one value that is NOT such a name: the URL a `docker login` is pointed at is
        // dialled as it was handed over, so it is the endpoint this emulator answered this
        // caller at rather than a registry's name.
        let issued = ok_in_region(
            &router,
            &case,
            row.region,
            "GetAuthorizationToken",
            &json!({}),
        )
        .await;
        let login = text(&case, &issued, "/authorizationData/0/proxyEndpoint");
        assert!(
            !login.to_ascii_lowercase().contains(REGISTRY_LABEL_RUN),
            "case {case:?}: expected the registry URL a docker login is pointed at to be the \
             endpoint this emulator answered this caller at rather than a registry name, got \
             {login:?}"
        );
    }
}

/// RULE: the registry host AWS publishes — the account, the fixed labels and the Region — still
/// NAMES the registry those labels name: a `/v2` request addressed to it reaches the very
/// repository a client pushed, so a reference a client wrote by hand in AWS's spelling resolves
/// here even though nothing is announced in that zone.
#[tokio::test]
async fn the_registry_host_aws_publishes_still_names_the_registry_it_labels() {
    for row in ROWS {
        let case = format!("{} ({}, {})", row.case, row.region, row.repository);
        let router = emulator();

        ok_in_region(
            &router,
            &case,
            row.region,
            "CreateRepository",
            &json!({"repositoryName": row.repository}),
        )
        .await;

        // One image, pushed through the documented sequence, so what a pull answers is what the
        // push stored rather than anything this suite composed.
        let config_bytes = format!("config of {} in {}", row.repository, row.region).into_bytes();
        let config =
            given_layer_in_region(&router, &case, row.region, row.repository, &config_bytes).await;
        let manifest = json!({
            "schemaVersion": 2,
            "mediaType": DOCKER_V2_MANIFEST,
            "config": {
                "mediaType": DOCKER_CONFIG_MEDIA_TYPE,
                "digest": config,
                "size": config_bytes.len(),
            },
            "layers": [],
        })
        .to_string();
        ok_in_region(
            &router,
            &case,
            row.region,
            "PutImage",
            &json!({
                "repositoryName": row.repository,
                "imageManifest": manifest,
                "imageTag": TAG,
            }),
        )
        .await;
        let issued = ok_in_region(
            &router,
            &case,
            row.region,
            "GetAuthorizationToken",
            &json!({}),
        )
        .await;
        let token = text(&case, &issued, "/authorizationData/0/authorizationToken");

        // The registry host AWS publishes for that Region's registry, written by hand the way a
        // client's own reference is.
        let aws_host = registry_host_in(row.region);
        assert!(
            aws_host.to_ascii_lowercase().contains(REGISTRY_LABEL_RUN),
            "case {case:?}: expected the registry host AWS publishes to carry the documented \
             labels, got {aws_host:?}"
        );
        let (status, body) = crate::wire::registry_get(
            &router,
            &aws_host,
            &format!("/v2/{}/manifests/{TAG}", row.repository),
            &token,
            Some(DOCKER_V2_MANIFEST),
        )
        .await;
        assert_eq!(
            (status, body.as_str()),
            (200, manifest.as_str()),
            "case {case:?}: expected a pull addressed to {aws_host:?} to answer the manifest the \
             push stored, got HTTP {status} with {body:?}"
        );
    }
}
