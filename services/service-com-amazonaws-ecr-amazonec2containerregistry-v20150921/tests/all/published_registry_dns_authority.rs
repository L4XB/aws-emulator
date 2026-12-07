// SPDX-License-Identifier: CC0-1.0

//! The registry authority every `Repository` is published under, read across the REGIONS — and
//! so the partitions — a registry can live in.
//!
//! The rule under test: **`Repository$repositoryUri` carries the documented labels of the
//! registry that HOLDS the repository — the owning account's 12-digit registry id, the two fixed
//! labels `dkr` and `ecr` and the registry's Region — over the zone and the port of an address
//! this emulator answers that registry at, followed by `/` and the repository's own name as its
//! only path component.** The member says what the value is for:
//!
//! ```text
//! smithy_query(query="doc",shape="Repository",member="repositoryUri",model_path="services/service-com-amazonaws-ecr-amazonec2containerregistry-v20150921/smithy-model/com-amazonaws-ecr-amazonec2containerregistry-v20150921.json")
//! ```
//!
//! "The URI for the repository. You can use this URI for container image `push` and `pull`
//! operations" — so a consumer splits the value on the first `/`, READS off the labels ahead of
//! that `/` which account's and which Region's registry holds the repository, and resolves and
//! dials what follows them. A walk that joins a container image to its repository and decides,
//! from the repository's own published URI, that it lives in the caller's account and Region
//! reads exactly those labels; the layout is the one the registry URL format
//! `AuthorizationData$proxyEndpoint` writes down
//! (`https://aws_account_id.dkr.ecr.region.amazonaws.com`), with the zone and the port of THIS
//! process in place of the zone AWS serves its own registries in — a name there resolves at
//! genuine Amazon ECR, so announcing one would send the next push out of the emulated
//! environment carrying the credential its `docker login` was issued with.
//!
//! What this suite adds to its siblings — which read the member off every response shape
//! (`crate::repository_uri_on_every_repository_shaped_response`), against the authority the
//! engine recorded (`crate::repository_uri_registry_layout`) and on a connection opened to it
//! (`crate::published_repository_address_is_dialable`) — is the REGION LABEL as the dimension,
//! read against the Region the row created the repository in rather than against the engine's
//! record: the rows span Regions of every partition the AWS SDK partition metadata declares,
//! including ones no issue cited, crossed with the repository-name forms `RepositoryName`'s
//! pattern admits.
//!
//! Two invariants close it: the labels do not move with the address this emulator is served at,
//! and the authority they are written over is one this emulator ANSWERS the registry API at —
//! asserted by opening a connection to the published value itself.

use serde_json::{json, Value};

use crate::wire::{
    assert_published_registry_authority, at, emulator_served_at_with_engine, emulator_with_engine,
    given_layer_in_region, ok_in_region, published_registry_authority, registry_connect_and_get,
    registry_get, REGISTRY_ID,
};

/// One registry's Region, and the partition that Region belongs to — which is what a value
/// taking its Region from anywhere but the record would get wrong.
struct Holding {
    case: &'static str,
    region: &'static str,
}

/// The Regions the rows hold repositories in: one of every partition the AWS SDK partition
/// metadata (`endpoints.json`) declares, none of them the Region this crate's harness signs for
/// by default.
const HOLDING_REGIONS: &[Holding] = &[
    Holding {
        case: "the commercial partition",
        region: "us-east-1",
    },
    Holding {
        case: "another commercial Region",
        region: "ap-southeast-2",
    },
    Holding {
        case: "GovCloud",
        region: "us-gov-west-1",
    },
    Holding {
        case: "China",
        region: "cn-northwest-1",
    },
    Holding {
        case: "the European sovereign partition",
        region: "eusc-de-east-1",
    },
    Holding {
        case: "the US ISO partition",
        region: "us-iso-east-1",
    },
    Holding {
        case: "the US ISO-B partition",
        region: "us-isob-east-1",
    },
    Holding {
        case: "the US ISO-F partition",
        region: "us-isof-south-1",
    },
    Holding {
        case: "the EU ISO-E partition",
        region: "eu-isoe-west-1",
    },
];

/// The repository names the rows span, which are the forms `RepositoryName`'s pattern allows —
/// `^[a-z0-9]+((\.|_|__|-+)[a-z0-9]+)*(\/[a-z0-9]+((\.|_|__|-+)[a-z0-9]+)*)*$` with
/// `@length(min: 2, max: 256)` — the shortest the pattern admits, a plain name, a namespaced
/// one and one carrying the separators it allows:
///
/// ```text
/// smithy_query(query="shape",shape="RepositoryName",model_path="services/service-com-amazonaws-ecr-amazonec2containerregistry-v20150921/smithy-model/com-amazonaws-ecr-amazonec2containerregistry-v20150921.json")
/// ```
const REPOSITORY_NAMES: [&str; 4] = ["ab", "worker", "team/worker", "a.b_c--d"];

/// The media type a Docker v2 manifest is pushed and served under.
const DOCKER_V2_MANIFEST: &str = "application/vnd.docker.distribution.manifest.v2+json";

/// The media type of the config blob a Docker v2 manifest references.
const DOCKER_CONFIG_MEDIA_TYPE: &str = "application/vnd.docker.container.image.v1+json";

/// The tag the images of these rows are pushed under.
const TAG: &str = "v1";

/// The string at `pointer`, or a panic naming the case and the body that carried none.
fn text(case: &str, body: &Value, pointer: &str) -> String {
    at(body, pointer)
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: expected a string at {pointer}, got {body}"))
        .to_string()
}

/// The labels the registry this account owns in `region` is published under: its registry id,
/// the two fixed labels and the Region, with the trailing `.` the zone follows.
fn registry_labels(region: &str) -> String {
    format!("{REGISTRY_ID}.dkr.ecr.{region}.")
}

/// Assert that the `Repository` at `pointer` of `body` publishes `name` under the labels of the
/// registry holding it in `region`, and that the identity reported beside it names the same
/// registry. Answers the authority it was published at.
fn assert_published(case: &str, body: &Value, pointer: &str, region: &str, name: &str) -> String {
    let uri = text(case, body, &format!("{pointer}/repositoryUri"));
    let (authority, path) = uri
        .split_once('/')
        .unwrap_or_else(|| panic!("case {case:?}: {uri:?} names no repository path"));
    assert_eq!(
        path, name,
        "case {case:?}: expected the path of {uri:?} to be the repository's own name, got \
         {path:?}"
    );
    let labels = registry_labels(region);
    assert!(
        authority.to_ascii_lowercase().starts_with(&labels),
        "case {case:?}: expected the labels {labels:?} of the registry holding {name:?} ahead of \
         the zone it is served in, got {authority:?} in {uri:?}"
    );
    // The zone and the port those labels are written over: an address this emulator answers at.
    assert_published_registry_authority(case, authority);

    // The registry that HOLDS the repository, reported beside the value off the same record:
    // the owning account, and the Region the ARN names.
    let registry_id = text(case, body, &format!("{pointer}/registryId"));
    assert_eq!(
        registry_id, REGISTRY_ID,
        "case {case:?}: expected the owning account beside {uri:?}, got {registry_id:?}"
    );
    let arn = text(case, body, &format!("{pointer}/repositoryArn"));
    assert_eq!(
        arn.split(':').nth(3),
        Some(region),
        "case {case:?}: expected the ARN beside {uri:?} to name the Region holding the \
         repository, got {arn:?}"
    );
    authority.to_string()
}

/// Push one image into `repository` of `region`'s registry through the documented sequence, and
/// answer the manifest that push stored.
async fn given_image(
    router: &::smithy_server_runtime::MultiServiceRouter,
    case: &str,
    region: &str,
    repository: &str,
) -> String {
    let config_bytes = format!("config of {repository} in {region}").into_bytes();
    let config = given_layer_in_region(router, case, region, repository, &config_bytes).await;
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
        router,
        case,
        region,
        "PutImage",
        &json!({
            "repositoryName": repository,
            "imageManifest": manifest,
            "imageTag": TAG,
        }),
    )
    .await;
    manifest
}

/// The `docker login` credential this registry issues a caller in `region`, as the token decodes
/// for HTTP Basic.
async fn login_token(
    router: &::smithy_server_runtime::MultiServiceRouter,
    case: &str,
    region: &str,
) -> String {
    let issued = ok_in_region(router, case, region, "GetAuthorizationToken", &json!({})).await;
    text(case, &issued, "/authorizationData/0/authorizationToken")
}

/// RULE: every operation that reports a `Repository` publishes it under the labels of the
/// registry holding it — the account, the fixed labels and that registry's Region — with the
/// repository's own name as the path.
#[tokio::test]
async fn every_reported_repository_carries_its_registrys_labels() {
    for holding in HOLDING_REGIONS {
        let (router, engine) = emulator_with_engine();
        for name in REPOSITORY_NAMES {
            let case = format!("{} ({}), repository {name}", holding.case, holding.region);

            let created = ok_in_region(
                &router,
                &case,
                holding.region,
                "CreateRepository",
                &json!({"repositoryName": name}),
            )
            .await;
            let published = assert_published(&case, &created, "/repository", holding.region, name);
            // One authority per registry, as the engine recorded it: no operation composes a
            // second one.
            assert_eq!(
                published,
                published_registry_authority(&engine, holding.region),
                "case {case:?}: expected the authority the engine recorded for {:?}'s registry",
                holding.region
            );

            // The read a client discovers the push target through, by name and by enumerating
            // the registry, and the echo a delete answers with.
            let described = ok_in_region(
                &router,
                &case,
                holding.region,
                "DescribeRepositories",
                &json!({"repositoryNames": [name]}),
            )
            .await;
            assert_published(&case, &described, "/repositories/0", holding.region, name);

            let listed = ok_in_region(
                &router,
                &case,
                holding.region,
                "DescribeRepositories",
                &json!({}),
            )
            .await;
            let entries = at(&listed, "/repositories")
                .as_array()
                .cloned()
                .unwrap_or_default();
            let index = entries
                .iter()
                .position(|entry| entry["repositoryName"].as_str() == Some(name))
                .unwrap_or_else(|| {
                    panic!("case {case:?}: expected {name:?} in the registry's own listing, got {listed}")
                });
            assert_published(
                &case,
                &listed,
                &format!("/repositories/{index}"),
                holding.region,
                name,
            );

            let deleted = ok_in_region(
                &router,
                &case,
                holding.region,
                "DeleteRepository",
                &json!({"repositoryName": name}),
            )
            .await;
            assert_published(&case, &deleted, "/repository", holding.region, name);
        }
    }
}

/// RULE: the labels are the REGISTRY's, so they do not move with the address this emulator's own
/// API is served at — every reader is handed the account and the Region of the registry holding
/// the repository.
#[tokio::test]
async fn the_published_labels_do_not_move_with_the_address_the_emulator_is_served_at() {
    // The bases span what the rule generalises over: a loopback socket, another port of it, an
    // IPv6 socket, and a name an operator serves the process under.
    let bases = [
        "https://127.0.0.1:9297",
        "https://127.0.0.1:34567",
        "https://[::1]:9443",
        "https://registry.emulator.test:8443",
    ];
    let name = "served-anywhere";
    for holding in HOLDING_REGIONS {
        for base in bases {
            let case = format!("{} ({}), served at {base}", holding.case, holding.region);
            let (router, _engine) = emulator_served_at_with_engine(base);
            let created = ok_in_region(
                &router,
                &case,
                holding.region,
                "CreateRepository",
                &json!({"repositoryName": name}),
            )
            .await;
            assert_published(&case, &created, "/repository", holding.region, name);
        }
    }
}

/// RULE: one repository name held in several Regions is published under one authority each, every
/// one carrying its own registry's Region label, so two same-named repositories never collapse
/// onto one identity.
#[tokio::test]
async fn one_name_in_two_registries_is_published_under_two_authorities() {
    let name = "shared/by-two-registries";
    let (router, _engine) = emulator_with_engine();
    let mut published = Vec::new();
    for holding in HOLDING_REGIONS {
        let case = format!("{} ({})", holding.case, holding.region);
        let created = ok_in_region(
            &router,
            &case,
            holding.region,
            "CreateRepository",
            &json!({"repositoryName": name}),
        )
        .await;
        assert_published(&case, &created, "/repository", holding.region, name);
        let uri = text(&case, &created, "/repository/repositoryUri");
        published.push((case, uri));
    }
    for (case, uri) in &published {
        let same = published
            .iter()
            .filter(|(_other_case, other)| other == uri)
            .count();
        assert_eq!(
            same, 1,
            "case {case:?}: expected each Region's registry to publish {name:?} at an authority \
             of its own, but {uri:?} is reported for {same} of them"
        );
    }
}

/// RULE: the authority a repository is published at is one this emulator ANSWERS the registry
/// API at — a client holding nothing but the published value is served the version check and the
/// manifest the repository holds, both on a connection opened to that authority and at this
/// emulator's front door.
#[tokio::test]
async fn the_published_authority_answers_the_registry_api() {
    for holding in HOLDING_REGIONS {
        let (router, engine) = emulator_with_engine();
        let name = "answers/here";
        let case = format!("{} ({})", holding.case, holding.region);

        let created = ok_in_region(
            &router,
            &case,
            holding.region,
            "CreateRepository",
            &json!({"repositoryName": name}),
        )
        .await;
        let authority = assert_published(&case, &created, "/repository", holding.region, name);
        let uri = text(&case, &created, "/repository/repositoryUri");
        let path = uri
            .split_once('/')
            .map(|(_authority, path)| path.to_string())
            .unwrap_or_default();

        let manifest = given_image(&router, &case, holding.region, name).await;
        let token = login_token(&router, &case, holding.region).await;

        // A client inside this emulator opens a connection to the published authority itself,
        // with nothing else to go on.
        let (version_status, version_body) =
            registry_connect_and_get(&engine, &case, &authority, "/v2/", &token, None).await;
        assert_eq!(
            version_status, 200,
            "case {case:?}: expected the registry API to answer the version check on a \
             connection opened to {authority:?}, got HTTP {version_status} with {version_body:?}"
        );
        let (pull_status, pulled) = registry_connect_and_get(
            &engine,
            &case,
            &authority,
            &format!("/v2/{path}/manifests/{TAG}"),
            &token,
            Some(DOCKER_V2_MANIFEST),
        )
        .await;
        assert_eq!(
            (pull_status, pulled.as_str()),
            (200, manifest.as_str()),
            "case {case:?}: expected a pull at {uri:?} to answer the manifest the push stored, \
             got HTTP {pull_status} with {pulled:?}"
        );

        // And the same request addressed to that authority at this emulator's front door.
        let (front_status, front_body) = registry_get(
            &router,
            &authority,
            &format!("/v2/{path}/manifests/{TAG}"),
            &token,
            Some(DOCKER_V2_MANIFEST),
        )
        .await;
        assert_eq!(
            (front_status, front_body.as_str()),
            (200, manifest.as_str()),
            "case {case:?}: expected a pull addressed to {authority:?} at the front door to \
             answer the manifest the push stored, got HTTP {front_status} with {front_body:?}"
        );
    }
}
