// SPDX-License-Identifier: CC0-1.0

//! The value a repository is published at, read label by label: it NAMES the registry
//! holding the repository, and it is an address this emulator ANSWERS that registry at.
//!
//! The rule under test: **`Repository$repositoryUri` carries the repository's own
//! registry's documented labels — the owning account's 12-digit registry id, then the fixed
//! labels `dkr` and `ecr`, then that registry's Region — as the FIRST PATH SEGMENT, after an
//! address this emulator answers that registry at, with the repository's own
//! name as the rest of the path.**
//!
//! ```text
//! smithy_query(query="doc",shape="Repository",member="repositoryUri",model_path="services/service-com-amazonaws-ecr-amazonec2containerregistry-v20150921/smithy-model/com-amazonaws-ecr-amazonec2containerregistry-v20150921.json")
//! ```
//!
//! `Repository$repositoryUri` is "The URI for the repository. You can use this URI for container
//! image `push` and `pull` operations", and the registry URL format AWS documents beside it
//! (`AuthorizationData$proxyEndpoint`: "The Amazon ECR registry URL format is
//! `https://aws_account_id.dkr.ecr.region.amazonaws.com`") is what fixes the label ordering. A
//! consumer READS those labels — everything that derives a task-definition image, a
//! Lambda `ImageUri`, a buildspec push target or a cross-account check from the value recovers
//! the owning account and the Region from them — and DIALS the authority ahead of them, which is
//! why the labels travel in the path while the authority is an address this emulator answers on:
//! no host it answers on can carry them, and a name composed out of them resolves nowhere near
//! this process, least of all in the zone AWS serves its own registries in.
//!
//! ```text
//! smithy_query(query="doc",shape="Repository",member="repositoryUri",model_path="services/service-com-amazonaws-ecr-amazonec2containerregistry-v20150921/smithy-model/com-amazonaws-ecr-amazonec2containerregistry-v20150921.json")
//! ```
//!
//! `Repository$repositoryUri` is "The URI for the repository. You can use this URI for container
//! image `push` and `pull` operations", and the registry URL format AWS documents beside it
//! (`AuthorizationData$proxyEndpoint`: "The Amazon ECR registry URL format is
//! `https://aws_account_id.dkr.ecr.region.amazonaws.com`") is what fixes the label ordering. A
//! consumer READS those leading labels — everything that derives a task-definition image, a
//! Lambda `ImageUri`, a buildspec push target or a cross-account check from the value recovers
//! the owning account and the Region from them — and DIALS the same authority, which is why the
//! labels are written over a zone and a port this emulator answers on rather than over the zone
//! AWS serves its own registries in.
//!
//! What this suite adds to its siblings — which pin the HOST FORM
//! (`crate::repository_uri_is_dialable_out_of_this_process`), read the member off every response
//! shape (`crate::repository_uri_on_every_repository_shaped_response`) and open a connection to
//! it (`crate::published_repository_address_is_dialable`) — is the LABEL WALK itself, spelled out
//! here rather than imported, plus the registry each authority resolves to.
//!
//! The rows differ along what the rule generalises over: the Region — and so the partition —
//! whose registry holds the repository, the form of the repository's own name, and the
//! `Repository`-shaped response the value is read off (the create, a named read, a page of a
//! registry-wide read, and the delete that echoes the record it removed).
//!
//! ```text
//! smithy_query(query="shape",shape="RepositoryName",model_path="services/service-com-amazonaws-ecr-amazonec2containerregistry-v20150921/smithy-model/com-amazonaws-ecr-amazonec2containerregistry-v20150921.json")
//! ```

use std::sync::Arc;

use serde_json::{json, Value};

use crate::wire::{
    assert_published_registry_authority, at, dialled_repository_reference, emulator_with_engine,
    given_layer_in_region, ok_in_region, published_registry_authority, registry_connect_and_get,
    registry_region_served_at, REGISTRY_HOST_LABELS, REGISTRY_ID,
};

/// The DNS suffixes AWS publishes its OWN endpoints under, spelled out here rather than imported
/// so a published authority slipping into one of them fails these rows.
///
/// Source: `service_common::data_plane_addressing::AWS_ENDPOINT_DNS_SUFFIXES`, the tree's one
/// list of them.
const AWS_ENDPOINT_DNS_SUFFIXES: [&str; 4] =
    [".amazonaws.com", ".amazonaws.com.cn", ".api.aws", ".on.aws"];

/// The media type a Docker v2 manifest is pushed and served under.
const DOCKER_V2_MANIFEST: &str = "application/vnd.docker.distribution.manifest.v2+json";

/// The media type of the config blob a Docker v2 manifest references.
const DOCKER_CONFIG_MEDIA_TYPE: &str = "application/vnd.docker.container.image.v1+json";

/// The tag every image of these rows is pushed under.
const TAG: &str = "v1";

/// One repository: the Region whose registry holds it, and the repository's own name.
struct Row {
    case: &'static str,
    region: &'static str,
    repository: &'static str,
}

/// The rows the tests drive: three partitions' Regions crossed with the name forms
/// `RepositoryName`'s pattern admits — the shortest it allows, a namespaced one, and one
/// carrying the punctuation it allows.
const ROWS: &[Row] = &[
    Row {
        case: "the shortest name the pattern admits, in a commercial Region",
        region: "us-west-2",
        repository: "ab",
    },
    Row {
        case: "a namespaced name, in another commercial Region",
        region: "ap-southeast-2",
        repository: "team/app",
    },
    Row {
        case: "a name carrying the punctuation the pattern allows, in a partition with a DNS \
               suffix of its own",
        region: "cn-north-1",
        repository: "a.b_c--d",
    },
    Row {
        case: "a plain name, in a GovCloud Region",
        region: "us-gov-east-1",
        repository: "published",
    },
];

/// The string at `pointer`, or a panic naming the case and the body that carried none.
fn text(case: &str, body: &Value, pointer: &str) -> String {
    at(body, pointer)
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: expected a string at {pointer}, got {body}"))
        .to_string()
}

/// Walk the registry identity `uri` carries — a `Repository$repositoryUri` — label by label
/// against the rule, assert the path ends in exactly `repository`, and answer the authority a
/// client would dial.
///
/// `registry_id` is the account reported BESIDE the value on the same response
/// (`Repository$registryId`), so the identity's first label and that member cannot disagree.
fn assert_names_its_registry(
    case: &str,
    uri: &str,
    region: &str,
    repository: &str,
    registry_id: &str,
) -> String {
    assert!(
        !uri.contains("://"),
        "case {case:?}: a container reference carries no scheme, got {uri:?}"
    );
    let (authority, namespace, path) = dialled_repository_reference(case, uri);
    assert_eq!(
        path, repository,
        "case {case:?}: expected the repository's own whole name at the end of the path of \
         {uri:?}, got {path:?}"
    );
    // The authority is DIALLED, so it is an address this emulator answers on rather than a name.
    assert_published_registry_authority(case, &authority);
    let labels: Vec<&str> = namespace.split('.').collect();
    let [first, dkr, ecr, region_label] = labels.as_slice() else {
        panic!(
            "case {case:?}: expected the registry id, {:?}, {:?} and the Region in the registry \
             identity of {uri:?}, got {namespace:?}",
            REGISTRY_HOST_LABELS[0], REGISTRY_HOST_LABELS[1]
        )
    };
    assert_eq!(
        *first, registry_id,
        "case {case:?}: expected the registry id reported beside it ({registry_id:?}) as the \
         first label of {namespace:?}, got {first:?}"
    );
    assert_eq!(
        first.len(),
        12,
        "case {case:?}: expected a 12-digit registry id as the first label of {namespace:?}, got \
         {first:?}"
    );
    assert!(
        first.chars().all(|digit| digit.is_ascii_digit()),
        "case {case:?}: expected a 12-digit registry id as the first label of {namespace:?}, got \
         {first:?}"
    );
    assert_eq!(
        [*dkr, *ecr],
        REGISTRY_HOST_LABELS,
        "case {case:?}: expected the fixed registry labels after the registry id of \
         {namespace:?}, got {:?}",
        [*dkr, *ecr]
    );
    assert_eq!(
        *region_label, region,
        "case {case:?}: expected the Region holding the repository as the fourth label of \
         {namespace:?}, got {region_label:?}"
    );
    let lowered = namespace.to_ascii_lowercase();
    assert!(
        !AWS_ENDPOINT_DNS_SUFFIXES
            .iter()
            .any(|suffix| lowered.ends_with(suffix)),
        "case {case:?}: expected the registry's labels and no zone at all, got {namespace:?}, \
         which is in a zone AWS publishes its own endpoints in"
    );
    authority
}

/// Assert that `authority` is the one this emulator publishes the registry of `region` at and
/// the one it ANSWERS that registry at: the engine's own record of the value, and the registry
/// an address of this emulator resolves to.
fn assert_serves_that_registry(
    engine: &Arc<engine::InMemoryEngine>,
    case: &str,
    authority: &str,
    region: &str,
) {
    let published = published_registry_authority(engine, region);
    assert_eq!(
        authority, published,
        "case {case:?}: expected the authority this emulator published for the registry of \
         {region:?} ({published:?}), got {authority:?}"
    );
    let served = registry_region_served_at(engine, authority);
    assert_eq!(
        served.as_deref(),
        Some(region),
        "case {case:?}: expected {authority:?} to be an address this emulator answers the \
         registry of {region:?} at, got {served:?}"
    );
}

// ---------------------------------------------------------------------------
// RULE: every `Repository`-shaped response publishes the repository at its own registry's DNS
// name over an address this emulator answers that registry at.
// ---------------------------------------------------------------------------

#[tokio::test]
async fn every_published_repository_uri_is_its_registrys_dns_name() {
    for row in ROWS {
        let (router, engine) = emulator_with_engine();
        let case = format!("{} ({}, {})", row.case, row.region, row.repository);

        let created = ok_in_region(
            &router,
            &case,
            row.region,
            "CreateRepository",
            &json!({"repositoryName": row.repository}),
        )
        .await;
        let registry_id = text(&case, &created, "/repository/registryId");
        assert_eq!(
            registry_id, REGISTRY_ID,
            "case {case:?}: expected the owning account beside the value, got {registry_id:?}"
        );
        let authority = assert_names_its_registry(
            &format!("{case}: the create"),
            &text(&case, &created, "/repository/repositoryUri"),
            row.region,
            row.repository,
            &registry_id,
        );
        assert_serves_that_registry(&engine, &case, &authority, row.region);

        // Every other `Repository`-shaped answer: a named read, the registry-wide page, and the
        // delete that echoes the record it removed. One serializer, so each reports the same
        // authority for one registry.
        for (operation, body, pointer) in [
            (
                "DescribeRepositories",
                json!({"repositoryNames": [row.repository]}),
                "/repositories/0/repositoryUri",
            ),
            (
                "DescribeRepositories",
                json!({}),
                "/repositories/0/repositoryUri",
            ),
            (
                "DeleteRepository",
                json!({"repositoryName": row.repository, "force": true}),
                "/repository/repositoryUri",
            ),
        ] {
            let answered = ok_in_region(&router, &case, row.region, operation, &body).await;
            let read_back = assert_names_its_registry(
                &format!("{case}: {operation} {body}"),
                &text(&case, &answered, pointer),
                row.region,
                row.repository,
                &registry_id,
            );
            assert_eq!(
                read_back, authority,
                "case {case:?}: expected {operation} to publish the same authority the create \
                 did ({authority:?}), got {read_back:?}"
            );
        }
    }
}

// ---------------------------------------------------------------------------
// RULE: a client holding nothing but that value opens a connection to the authority it carries
// and is served the repository the path names.
// ---------------------------------------------------------------------------

#[tokio::test]
async fn a_client_dials_the_published_name_and_is_served_the_repository_it_names() {
    for row in ROWS {
        let (router, engine) = emulator_with_engine();
        let case = format!("{} ({}, {})", row.case, row.region, row.repository);

        let created = ok_in_region(
            &router,
            &case,
            row.region,
            "CreateRepository",
            &json!({"repositoryName": row.repository}),
        )
        .await;
        let registry_id = text(&case, &created, "/repository/registryId");
        let uri = text(&case, &created, "/repository/repositoryUri");
        let authority = assert_names_its_registry(
            &case,
            &uri,
            row.region,
            row.repository,
            &registry_id,
        );

        // One image, pushed through the documented sequence, so what the pull answers is what
        // the push stored rather than anything this suite composed.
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
        let issued =
            ok_in_region(&router, &case, row.region, "GetAuthorizationToken", &json!({})).await;
        let token = text(&case, &issued, "/authorizationData/0/authorizationToken");

        // The version check every registry client makes first, spoken on a connection OPENED to
        // the published name itself.
        let (status, body) =
            registry_connect_and_get(&engine, &case, &authority, "/v2/", &token, None).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected the registry API at the published name {authority:?}, got \
             HTTP {status} with {body:?}"
        );

        // And the pull the value is FOR: the path it carries, under the tag the push used.
        let (status, pulled) = registry_connect_and_get(
            &engine,
            &case,
            &authority,
            &format!("/v2/{}/manifests/{TAG}", row.repository),
            &token,
            Some(DOCKER_V2_MANIFEST),
        )
        .await;
        assert_eq!(
            (status, pulled.as_str()),
            (200, manifest.as_str()),
            "case {case:?}: expected a pull at {uri:?} to answer the manifest the push stored, \
             got HTTP {status} with {pulled:?}"
        );
    }
}
