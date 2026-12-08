// SPDX-License-Identifier: CC0-1.0

//! The gallery ADDRESS this service publishes — for the registry and for every repository
//! in it — driven end to end over the wire.
//!
//! ONE rule is under test, because the model states one kind of value twice:
//! `Registry$registryUri` ("The URI of a public registry. The URI contains a universal
//! prefix and the registry alias") and `Repository$repositoryUri` ("The URI for the
//! repository. You can use this URI for container image `push` and `pull` operations") are
//! both published on the service's UNIVERSAL REGISTRY PREFIX: the authority's first two DNS
//! labels are literally `public` and `ecr`, followed by the non-empty domain the public
//! gallery of this partition is served in, and nothing else — no port, no account id, no
//! `dkr` label and no Region label, that `<account>.dkr.ecr.<region>` form belonging to the
//! private registry. Then comes the account's primary registry alias
//! (`RegistryAlias$primaryRegistryAlias`, "displayed in both the repository URL and the image
//! URI used in the docker pull commands") — the opaque eight-character identifier the registry
//! was assigned — and, for a repository, its own name. The owning account is reported in
//! `registryId`, and a public registry is one global registry per account, so no Region
//! appears either.
//!
//! The class the rule generalises over is the endpoint a call arrived on, the address this
//! emulator is served at, the repository name and the operation reporting the URI — and what
//! is published is INVARIANT under the first two of those: an endpoint a request states is the
//! caller's own claim about where it dialled, and the socket this process happens to be served
//! on is an address of this deployment rather than the name this API reports. So the rows span
//! the endpoint forms a caller reaches this emulator by — the emulator's own socket, a loopback
//! name with another port, a bracketed IPv6 literal, an endpoint carried only on the request
//! URI, this service's own endpoint host, the gallery AWS serves, a `Host` that is no endpoint
//! at all, a routable address a wildcard bind was reached by, a host name an operator points a
//! client at, a public-registry name a caller wrote over another zone, and no `Host` at all —
//! and the sockets this emulator can be served on, crossed with the repository-name forms the
//! modelled `RepositoryName` pattern admits. No row is the recorded request.
//!
//! The composition AWS documents is preserved throughout: a repository's URI is the
//! registry's URI followed by the repository's name, and the four operations that publish
//! one (`CreateRepository`, `DescribeRepositories` filtered and unfiltered,
//! `DeleteRepository`, `DescribeRegistries`) agree for the same repository, so a consumer
//! checking `repositoryUri == registryUri + "/" + repositoryName` reads a pair that holds.
//!
//! A PAGE of repositories is where the composition is read element by element: every element
//! of `DescribeRepositories$repositories` carries the registry's URI followed by THAT
//! element's own `repositoryName`, so a client that enumerates push targets and then pushes
//! to each one names the repository it meant rather than its neighbour. That is asserted over
//! the page a registry holding several repositories answers with, over each page of a
//! `maxResults` walk, and over what is left after one repository is deleted.
//!
//! What the rule is FOR is the last tests: an image pushed to a repository is pulled back
//! through a container reference composed on the `repositoryUri` the API handed out — the
//! reading of a reference takes the published prefix, the gallery AWS serves and an address
//! this emulator answers on alike — and the same composition holds over DRAWN endpoints and
//! DRAWN repository names rather than a written list alone.
//!
//! Because what is published is a NAME rather than a socket of this process, the suite also
//! guards the other half of that: this service never reaches for it. The published value is
//! answered from the repositories this registry holds, in process, and the crate's own sources
//! carry no outbound client, no socket dial, no name resolution and no process spawn — a guard
//! a later change cannot quietly drop, since the test below reads those sources.

use std::sync::Arc;

use serde_json::{json, Value};
use service_com_amazonaws_ecrpublic_spencerfrontendservice::state::registry_address;
use service_com_amazonaws_ecrpublic_spencerfrontendservice::state::{gallery_pull, GALLERY_HOST};
use service_com_amazonaws_ecrpublic_spencerfrontendservice::EmulatedService;
use smithy_server_runtime::MultiServiceRouter;

use crate::repository_image_lifecycle::{
    call_addressed, registry_alias, ARN_PREFIX, PUBLIC_REGISTRY_LABELS, REGISTRY_ID,
};

/// The same rule against what a request CLAIMS about the endpoint it reached — its `Host`
/// field, an absolute-form target and the `X-Forwarded-*` fields a front end writes — and the
/// order a catalogue is reported in. A child module of this suite, because it is the same
/// published address read from the other side; the `#[path]` names its file because this
/// suite's own module path is set by one (see `tests/all.rs`).
#[path = "published_gallery_address/served_endpoint.rs"]
mod served_endpoint;

/// The SHAPE that authority has to have, read off its own DNS labels rather than compared
/// against a value: a child module of this suite for the same reason `served_endpoint` is one.
#[path = "published_gallery_address/universal_prefix.rs"]
mod universal_prefix;

/// The address this emulator is SERVED at in most of this suite: the base a call that reached
/// it on no usable endpoint of its own is told to come back to. What is published does not
/// follow it — a separate test serves one emulator per form of that address and asserts so.
const SERVED_URL_BASE: &str = "https://127.0.0.1:9297";

/// The `host[:port]` half of [`SERVED_URL_BASE`]: the bare serving socket every call in this
/// suite is answered at, which no published URI names.
const SERVED_ENDPOINT: &str = "127.0.0.1:9297";

/// The AUTHORITY every URI this registry publishes carries: the ECR Public universal registry
/// prefix, spelled out rather than derived so what is asserted is the value itself.
///
/// Source: `Registry$registryUri`'s "universal prefix", which AWS serves the public gallery at
/// (the crate's `state::GALLERY_HOST`, asserted equal to this below).
const PUBLISHED_AUTHORITY: &str = "public.ecr.aws";

/// The Region every call in this suite is signed for, and the one Region string a published
/// URI is checked against: a public registry is global, so no Region may appear in one.
const SIGNED_REGION: &str = "us-east-1";

/// One endpoint a caller reaches this emulator on: where the endpoint travels — the `Host`
/// header, the request URI's authority, or neither.
struct Endpoint {
    case: &'static str,
    host: Option<&'static str>,
    uri_authority: Option<&'static str>,
}

/// The endpoints the table drives, spanning the forms a caller reaches this emulator by.
///
/// Every row is published the SAME authority — [`PUBLISHED_AUTHORITY`] — because the universal
/// prefix is a property of the service and an endpoint a request states is the caller's own
/// claim about where it dialled. That is the point of the table: the endpoint the row states
/// varies over the emulator's own socket, a loopback name on another port, a bracketed IPv6
/// literal, an endpoint carried only on the request URI, an endpoint AWS serves, one that names
/// another service, one no listener of this process answers at, a value that is no address at
/// all, and no endpoint whatever — and what is published never moves.
fn endpoints() -> Vec<Endpoint> {
    vec![
        Endpoint {
            case: "the emulator's own socket",
            host: Some(SERVED_ENDPOINT),
            uri_authority: None,
        },
        Endpoint {
            case: "a loopback name with another port",
            host: Some("localhost:39355"),
            uri_authority: None,
        },
        Endpoint {
            case: "a bracketed IPv6 loopback literal",
            host: Some("[::1]:38001"),
            uri_authority: None,
        },
        Endpoint {
            case: "an endpoint carried only on the request URI",
            host: None,
            uri_authority: Some("127.0.0.1:8443"),
        },
        Endpoint {
            case: "this service's endpoint host, which AWS publishes",
            host: Some("api.ecr-public.us-east-1.amazonaws.com"),
            uri_authority: None,
        },
        Endpoint {
            case: "the gallery AWS serves",
            host: Some(GALLERY_HOST),
            uri_authority: None,
        },
        Endpoint {
            case: "a Host that is no endpoint at all",
            host: Some("elsewhere.example.com/gallery"),
            uri_authority: None,
        },
        Endpoint {
            case: "a routable address a wildcard bind was reached by",
            host: Some("10.1.2.3:5000"),
            uri_authority: None,
        },
        Endpoint {
            case: "a host name an operator points a client at",
            host: Some("emulator.internal:8080"),
            uri_authority: None,
        },
        Endpoint {
            case: "no endpoint on the request at all",
            host: None,
            uri_authority: None,
        },
        Endpoint {
            // The public-registry form written over another zone, which is what a client
            // holding an older reference states: a claim is no evidence of what this service
            // publishes, so the published prefix does not move with it.
            case: "a public-registry name over another zone",
            host: Some("public.ecr.localhost:9297"),
            uri_authority: None,
        },
    ]
}

/// The repository names the tables create, spanning the forms the modelled `RepositoryName`
/// `^[a-z0-9]+((\.|_|__|-+)[a-z0-9]+)*(\/[a-z0-9]+((\.|_|__|-+)[a-z0-9]+)*)*$` (length
/// 2..205) admits — a name at the shortest the bound allows, a flat name, one carrying each
/// separator, and namespaced names of two and three segments. Source: the model, via
/// `smithy_query(query="shape", shape="Repository")`.
const REPOSITORY_NAMES: [&str; 5] = [
    "ab",
    "nginx",
    "team.app_v1-2",
    "project-a/nginx-web-app",
    "org/team/app",
];

/// One emulator: a router carrying only this service over one shared engine, served at
/// [`SERVED_URL_BASE`], with the engine it keeps its registry in handed back — so a pull
/// decided in process reads the very registry the wire calls wrote.
fn emulator_with_engine() -> (MultiServiceRouter, Arc<engine::InMemoryEngine>) {
    emulator_served_at(Some(SERVED_URL_BASE))
}

/// One emulator, for a case that drives it over the wire alone.
fn emulator() -> MultiServiceRouter {
    emulator_with_engine().0
}

/// One emulator carrying only this service over one shared engine, served at `base` — and the
/// engine it keeps its registry in.
fn emulator_served_at(base: Option<&str>) -> (MultiServiceRouter, Arc<engine::InMemoryEngine>) {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    // The signature itself is not what these cases are about; the credential scope below
    // still routes the request to `ecr-public`.
    router.set_request_authentication(false);
    if let Some(base) = base {
        router.set_url_base(
            ::smithy_server_runtime::EndpointUrl::parse(base).expect("the base URL must parse"),
        );
    }
    router.register_service(EmulatedService::new(Arc::clone(&engine)));
    (router, engine)
}

/// One `awsJson1_1` call that must answer 200, addressed to the endpoint `endpoint`
/// describes.
async fn call_at(
    router: &MultiServiceRouter,
    endpoint: &Endpoint,
    operation: &str,
    body: Value,
) -> Value {
    call_addressed(
        router,
        endpoint.case,
        endpoint.host,
        endpoint.uri_authority,
        operation,
        body,
    )
    .await
}

/// One `awsJson1_1` call that must answer 200 and states no endpoint of its own.
async fn call_unaddressed(
    router: &MultiServiceRouter,
    case: &str,
    operation: &str,
    body: Value,
) -> Value {
    call_addressed(router, case, None, None, operation, body).await
}

/// The string `value` carries, or a panic naming the case and what was read instead.
fn string_at(case: &str, value: &Value, label: &str) -> String {
    value
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: expected a string {label}, got {value}"))
        .to_string()
}

/// Assert every property the published authority has to carry, so no row can pass on a value a
/// registry client would reject: it is a bare `host` and nothing else — no scheme, no path, no
/// userinfo and NO PORT, a port here being a port inside the registry component of an image
/// name — its first two labels are literally the fixed public-registry labels
/// ([`PUBLIC_REGISTRY_LABELS`]) over a non-empty domain, it is the universal prefix AWS
/// publishes ([`PUBLISHED_AUTHORITY`]), it carries neither the owning account, nor a Region,
/// nor the private registry's `dkr` label, and it reads back as naming a public registry
/// ([`registry_address::names_the_public_gallery`], the reading side of the publishing, so a
/// container reference a client composes on what it was handed resolves to this gallery).
fn assert_published_authority(case: &str, authority: &str) {
    assert!(
        service_common::data_plane_addressing::is_host_shaped(authority)
            && !authority.contains('/')
            && !authority.contains('@')
            && !authority.contains(':'),
        "case {case:?}: expected a bare host carrying no port, got {authority:?}"
    );
    let [public, ecr] = PUBLIC_REGISTRY_LABELS;
    let labels: Vec<&str> = authority.split('.').collect();
    assert!(
        labels.len() > 2
            && labels[0] == public
            && labels[1] == ecr
            && !labels[2..].join(".").is_empty(),
        "case {case:?}: expected {public}.{ecr}.<domain>, got {authority:?}"
    );
    assert_eq!(
        authority, PUBLISHED_AUTHORITY,
        "case {case:?}: expected the universal registry prefix AWS publishes, got {authority:?}"
    );
    for forbidden in ["dkr", REGISTRY_ID, SIGNED_REGION] {
        assert!(
            !authority.contains(forbidden),
            "case {case:?}: expected no {forbidden:?} in the published authority, got \
             {authority:?}"
        );
    }
    assert!(
        registry_address::names_the_public_gallery(authority),
        "case {case:?}: expected an authority that names a public registry, got {authority:?}"
    );
}

/// The authority a published URI names, and the path a client extends on it — with every
/// property of that authority asserted ([`assert_published_authority`]).
fn dialled(case: &str, uri: &str) -> (String, String) {
    let (authority, path) = uri
        .split_once('/')
        .unwrap_or_else(|| panic!("case {case:?}: {uri:?} names no path"));
    assert_published_authority(case, authority);
    (authority.to_string(), path.to_string())
}

/// The form of the alias AWS assigns an account's public registry, asserted on the value
/// reported — spelled out here rather than taken from the crate so a reworded alias fails:
/// an OPAQUE identifier of eight characters alternating a lowercase letter and a digit, well
/// inside the modelled `RegistryAliasName` (`^[a-z][a-z0-9]+(?:[._-][a-z0-9]+)*$`, length
/// 2..50 — source: `smithy_query(query="shape", shape="RegistryAliasName")`).
fn assert_alias_form(case: &str, alias: &str) {
    let characters: Vec<char> = alias.chars().collect();
    assert_eq!(
        characters.len(),
        8,
        "case {case:?}: expected an eight-character registry alias, got {alias:?}"
    );
    for (position, character) in characters.iter().enumerate() {
        let (wanted, holds) = if position % 2 == 0 {
            ("a lowercase letter", character.is_ascii_lowercase())
        } else {
            ("a digit", character.is_ascii_digit())
        };
        assert!(
            holds,
            "case {case:?}: expected {wanted} at position {position} of {alias:?}, got \
             {character:?}"
        );
    }
}

/// The registry URI `DescribeRegistries` publishes to `router`, asserted to be the universal
/// prefix scoped by the registry's PRIMARY alias — the one flagged
/// `RegistryAlias$primaryRegistryAlias` on that very answer, which is the alias a pull URL
/// shows — and to carry neither the owning account nor a Region.
fn published_registry_uri(case: &str, answered: &Value) -> String {
    let registry = &answered["registries"][0];
    let uri = string_at(case, &registry["registryUri"], "registryUri");
    let primary = registry["aliases"]
        .as_array()
        .unwrap_or_else(|| panic!("case {case:?}: expected the registry's alias records, got {answered}"))
        .iter()
        .find(|alias| alias["primaryRegistryAlias"] == json!(true))
        .map(|alias| string_at(case, &alias["name"], "aliases[].name"))
        .unwrap_or_else(|| {
            panic!("case {case:?}: expected one alias flagged primaryRegistryAlias, got {answered}")
        });
    assert_eq!(
        uri,
        format!("{PUBLISHED_AUTHORITY}/{primary}"),
        "case {case:?}: expected the universal prefix scoped by the primary alias, got {uri:?}"
    );
    assert!(
        !uri.contains(REGISTRY_ID),
        "case {case:?}: the owning account is reported in registryId, never in {uri:?}"
    );
    assert!(
        !uri.contains(SIGNED_REGION),
        "case {case:?}: a public registry is global, so no Region belongs in {uri:?}"
    );
    uri
}

#[tokio::test]
async fn every_published_uri_carries_the_universal_registry_prefix() {
    // RULE: `registryUri` is the universal registry prefix scoped by the registry's alias and
    // `repositoryUri` is that URI followed by the repository's own name — whatever endpoint the
    // call states, and on each of the four operations that publish one.
    for endpoint in endpoints() {
        let router = emulator();
        let case = endpoint.case;
        let registries = call_at(&router, &endpoint, "DescribeRegistries", json!({})).await;
        let registry_uri = published_registry_uri(case, &registries);
        dialled(case, &registry_uri);

        for name in REPOSITORY_NAMES {
            let case = format!("{case}, repository {name}");
            let expected = format!("{registry_uri}/{name}");

            let created = call_at(
                &router,
                &endpoint,
                "CreateRepository",
                json!({"repositoryName": name}),
            )
            .await;
            let named = call_at(
                &router,
                &endpoint,
                "DescribeRepositories",
                json!({"repositoryNames": [name]}),
            )
            .await;
            let listed = call_at(&router, &endpoint, "DescribeRepositories", json!({})).await;
            let deleted = call_at(
                &router,
                &endpoint,
                "DeleteRepository",
                json!({"repositoryName": name}),
            )
            .await;
            let published = [
                ("CreateRepository", created["repository"].clone()),
                (
                    "DescribeRepositories by name",
                    named["repositories"][0].clone(),
                ),
                (
                    "DescribeRepositories",
                    listed["repositories"]
                        .as_array()
                        .and_then(|page| {
                            page.iter()
                                .find(|repository| repository["repositoryName"] == json!(name))
                                .cloned()
                        })
                        .unwrap_or_else(|| {
                            panic!("case {case:?}: expected it listed, got {listed}")
                        }),
                ),
                ("DeleteRepository", deleted["repository"].clone()),
            ];
            for (operation, repository) in published {
                let uri = string_at(&case, &repository["repositoryUri"], "repositoryUri");
                assert_eq!(
                    uri, expected,
                    "case {case:?}: expected {operation} to publish {expected:?}, got {uri:?}"
                );
                let (_authority, path) = dialled(&case, &uri);
                assert_eq!(
                    path,
                    format!("{}/{name}", registry_alias()),
                    "case {case:?}: expected {operation} to publish the alias-scoped \
                     repository path, got {path:?}"
                );
                // Nothing the request claimed about where it dialled reaches the value,
                // unless the claim was itself the prefix AWS publishes.
                for stated in [endpoint.host, endpoint.uri_authority].into_iter().flatten() {
                    if stated == PUBLISHED_AUTHORITY {
                        continue;
                    }
                    assert!(
                        !uri.contains(stated),
                        "case {case:?}: expected {operation} to publish nothing the request \
                         stated ({stated:?}), got {uri:?}"
                    );
                }
            }

            // The ARN and the registry id are LABELS of the stored record, so neither moves
            // with the endpoint the call arrived on either.
            let arn = string_at(
                &case,
                &created["repository"]["repositoryArn"],
                "repository.repositoryArn",
            );
            assert_eq!(
                arn,
                format!("{ARN_PREFIX}{name}"),
                "case {case:?}: expected the stored repository ARN, got {arn:?}"
            );
            assert_eq!(
                string_at(
                    &case,
                    &created["repository"]["registryId"],
                    "repository.registryId"
                ),
                REGISTRY_ID,
                "case {case:?}: expected the registry id of this account, got {created}"
            );
        }
    }
}

/// The bases this emulator can be served at, one row each: the sockets the core can bind —
/// the loopback IPv4 socket, another loopback address and port, the IPv6 loopback socket, the
/// zone RFC 6761 reserves for that interface, that interface with no port stated — and a
/// process served on no port at all, which reports the unserved base
/// (`smithy_server_runtime::UNSERVED_URL_BASE`).
///
/// None of them reaches a published URI: that is the rule this table drives.
const SERVED_BASES: [(&str, Option<&str>); 6] = [
    ("served on the loopback IPv4 socket the core binds", Some(SERVED_URL_BASE)),
    ("served on another loopback address and port", Some("https://127.3.2.1:34427")),
    ("served on the loopback IPv6 socket", Some("https://[::1]:38001")),
    ("served under the zone reserved for that interface", Some("https://localhost:39355")),
    ("served on the loopback interface with no port stated", Some("https://127.0.0.1")),
    ("served on no port at all", None),
];

#[tokio::test]
async fn the_published_authority_does_not_move_with_the_address_this_emulator_is_served_at() {
    // RULE's other side: the universal prefix is a property of the service, so the socket this
    // process is served on — and the port that socket carries — never reaches a published URI.
    // The rows serve one emulator per form of that address, crossed with the repository-name
    // forms the modelled `RepositoryName` pattern admits.
    for (case, base) in SERVED_BASES {
        let (router, _engine) = emulator_served_at(base);
        let registries = call_unaddressed(&router, case, "DescribeRegistries", json!({})).await;
        let registry_uri = string_at(
            case,
            &registries["registries"][0]["registryUri"],
            "registries[0].registryUri",
        );
        assert_eq!(
            registry_uri,
            format!("{PUBLISHED_AUTHORITY}/{}", registry_alias()),
            "case {case:?}: expected the universal prefix scoped by the registry's alias, got \
             {registry_uri:?}"
        );
        // The serving socket's own authority, port included, appears nowhere in it.
        if let Some(base) = base {
            let served_authority = base
                .split_once("://")
                .map_or(base, |(_scheme, authority)| authority);
            assert!(
                !registry_uri.contains(served_authority),
                "case {case:?}: expected nothing of the serving address {served_authority:?} in \
                 {registry_uri:?}"
            );
        }

        for name in REPOSITORY_NAMES {
            let case = format!("{case}, repository {name}");
            let expected = format!("{registry_uri}/{name}");
            let created = call_unaddressed(
                &router,
                &case,
                "CreateRepository",
                json!({"repositoryName": name}),
            )
            .await;
            let deleted = call_unaddressed(
                &router,
                &case,
                "DeleteRepository",
                json!({"repositoryName": name}),
            )
            .await;
            for (operation, repository) in [
                ("CreateRepository", &created["repository"]),
                ("DeleteRepository", &deleted["repository"]),
            ] {
                let uri = string_at(&case, &repository["repositoryUri"], "repositoryUri");
                assert_eq!(
                    uri, expected,
                    "case {case:?}: expected {operation} to publish {expected:?}, got {uri:?}"
                );
                dialled(&case, &uri);
            }
        }
    }
}

#[tokio::test]
async fn the_registry_alias_every_published_uri_carries_is_the_identifier_aws_assigns() {
    // RULE's other half: the alias scoping every published URI is the opaque identifier the
    // registry was assigned — reported on `Registry$aliases` as both the primary and the
    // default alias — and the same one in every operation that publishes a URI.
    let router = emulator();
    let endpoints = endpoints();
    let endpoint = &endpoints[0];
    let described = call_at(&router, endpoint, "DescribeRegistries", json!({})).await;
    let registry = &described["registries"][0];
    let reported = string_at(
        endpoint.case,
        &registry["aliases"][0]["name"],
        "aliases[0].name",
    );
    assert_alias_form("the alias the registry reports", &reported);
    assert_eq!(
        reported,
        registry_alias(),
        "expected the alias this account's registry is assigned, got {reported:?}"
    );
    for flag in ["primaryRegistryAlias", "defaultRegistryAlias"] {
        assert_eq!(
            registry["aliases"][0][flag],
            json!(true),
            "expected the assigned alias to be flagged {flag}, got {described}"
        );
    }

    for name in REPOSITORY_NAMES {
        let case = format!("repository {name}");
        let created = call_at(
            &router,
            endpoint,
            "CreateRepository",
            json!({"repositoryName": name}),
        )
        .await;
        let listed = call_at(&router, endpoint, "DescribeRepositories", json!({})).await;
        let deleted = call_at(
            &router,
            endpoint,
            "DeleteRepository",
            json!({"repositoryName": name}),
        )
        .await;
        let published = [
            ("CreateRepository", created["repository"].clone()),
            (
                "DescribeRepositories",
                listed["repositories"]
                    .as_array()
                    .and_then(|page| {
                        page.iter()
                            .find(|repository| repository["repositoryName"] == json!(name))
                            .cloned()
                    })
                    .unwrap_or_else(|| panic!("case {case:?}: expected it listed, got {listed}")),
            ),
            ("DeleteRepository", deleted["repository"].clone()),
        ];
        for (operation, repository) in published {
            let uri = string_at(&case, &repository["repositoryUri"], "repositoryUri");
            let (_authority, path) = dialled(&case, &uri);
            let alias = path
                .split_once('/')
                .map(|(alias, _repository)| alias.to_string())
                .unwrap_or_else(|| panic!("case {case:?}: {uri:?} names no repository"));
            assert_alias_form(&format!("{operation} on {case}"), &alias);
            assert_eq!(
                alias, reported,
                "case {case:?}: expected {operation} to scope {uri:?} by the alias the \
                 registry reports, got {alias:?}"
            );
        }
    }
}

/// The page sizes a paginated read of the repositories is driven at.
///
/// `DescribeRepositories$maxResults` is modelled `range 1..1000` (source:
/// `smithy_query(query="operation", operation="DescribeRepositories")`), so the rows span its
/// published lower bound, sizes that split the stored repositories unevenly, the size that is
/// exactly the number held, and the published upper bound, which holds them all in one page.
const PAGE_SIZES: [usize; 5] = [1, 2, 3, REPOSITORY_NAMES.len(), 1000];

/// Every `(repositoryName, repositoryUri)` pair one `DescribeRepositories` page carries, in
/// the order the page carries them — the two members a client has to read TOGETHER, since the
/// URI names the repository the same element names.
fn page_pairs(case: &str, answered: &Value) -> Vec<(String, String)> {
    answered["repositories"]
        .as_array()
        .unwrap_or_else(|| panic!("case {case:?}: expected a page of repositories, got {answered}"))
        .iter()
        .map(|repository| {
            (
                string_at(case, &repository["repositoryName"], "repositoryName"),
                string_at(case, &repository["repositoryUri"], "repositoryUri"),
            )
        })
        .collect()
}

#[tokio::test]
async fn every_element_of_a_page_publishes_its_own_repositorys_uri() {
    // RULE element by element: a page of repositories carries, for each element, the
    // registry's URI followed by THAT element's own name — on the whole page, on every page
    // of a `maxResults` walk, and on what is left after a delete.
    let router = emulator();
    let case = "a registry holding several repositories";
    for name in REPOSITORY_NAMES {
        call_unaddressed(
            &router,
            case,
            "CreateRepository",
            json!({"repositoryName": name}),
        )
        .await;
    }
    let registry_uri = format!("{PUBLISHED_AUTHORITY}/{}", registry_alias());

    let whole = call_unaddressed(&router, case, "DescribeRepositories", json!({})).await;
    for (name, uri) in page_pairs(case, &whole) {
        assert_eq!(
            uri,
            format!("{registry_uri}/{name}"),
            "case {case:?}: expected the element named {name:?} to publish its own URI, got \
             {uri:?}"
        );
        dialled(case, &uri);
    }

    for page_size in PAGE_SIZES {
        let case = format!("maxResults {page_size}");
        let mut walked: Vec<(String, String)> = Vec::new();
        let mut next_token: Option<String> = None;
        // One request per repository at the smallest page size, plus the request that finds
        // the walk already finished, so a token that fails to advance ends the loop rather
        // than spinning here.
        for _ in 0..=REPOSITORY_NAMES.len() {
            let mut request = json!({"maxResults": page_size});
            if let Some(token) = next_token.as_deref() {
                request["nextToken"] = json!(token);
            }
            let answered =
                call_unaddressed(&router, &case, "DescribeRepositories", request).await;
            walked.extend(page_pairs(&case, &answered));
            next_token = answered["nextToken"].as_str().map(str::to_string);
            if next_token.is_none() {
                break;
            }
        }
        assert_eq!(
            walked.len(),
            REPOSITORY_NAMES.len(),
            "case {case:?}: expected every repository once over the walk, got {walked:?}"
        );
        for (name, uri) in &walked {
            assert_eq!(
                *uri,
                format!("{registry_uri}/{name}"),
                "case {case:?}: expected the element named {name:?} to publish its own URI, \
                 got {uri:?}"
            );
        }
    }

    // What is left after a delete publishes the same composition, and the deleted repository
    // is gone from the page rather than renamed onto a neighbour's URI.
    let removed = REPOSITORY_NAMES[0];
    call_unaddressed(
        &router,
        "after a delete",
        "DeleteRepository",
        json!({"repositoryName": removed}),
    )
    .await;
    let left = call_unaddressed(&router, "after a delete", "DescribeRepositories", json!({})).await;
    let pairs = page_pairs("after a delete", &left);
    assert_eq!(
        pairs.len(),
        REPOSITORY_NAMES.len() - 1,
        "case \"after a delete\": expected the remaining repositories, got {pairs:?}"
    );
    for (name, uri) in pairs {
        assert_ne!(
            name, removed,
            "case \"after a delete\": expected the deleted repository gone, got {uri:?}"
        );
        assert_eq!(
            uri,
            format!("{registry_uri}/{name}"),
            "case \"after a delete\": expected the element named {name:?} to publish its own \
             URI, got {uri:?}"
        );
    }
}

#[tokio::test]
async fn a_reference_composed_on_a_published_uri_pulls_the_image_pushed_to_it() {
    // What the rule is FOR: a client pushes to the URI the API handed it, and a container
    // runtime pulls the reference it composed on that URI. The rows span the reference forms a
    // runtime writes (a tag, the implicit tag, and a digest) over a namespaced repository
    // name, the reference a container definition spells by hand on the gallery AWS serves, and
    // the forms a client that dialled this emulator directly may hold — all of which name this
    // registry by its alias.
    let (router, engine) = emulator_with_engine();
    let endpoints = endpoints();
    let endpoint = &endpoints[0];
    let case = endpoint.case;
    let name = "team/app";
    let created = call_at(
        &router,
        endpoint,
        "CreateRepository",
        json!({"repositoryName": name}),
    )
    .await;
    let published = string_at(
        case,
        &created["repository"]["repositoryUri"],
        "repository.repositoryUri",
    );
    assert_eq!(
        published,
        format!("{PUBLISHED_AUTHORITY}/{}/{name}", registry_alias()),
        "case {case:?}: expected the universal prefix, the alias and the name, got \
         {published:?}"
    );
    let pushed = call_at(
        &router,
        endpoint,
        "PutImage",
        json!({
            "repositoryName": name,
            "imageManifest": json!({"schemaVersion": 2, "layers": []}).to_string(),
            "imageTag": "latest",
        }),
    )
    .await;
    let digest = string_at(
        case,
        &pushed["image"]["imageId"]["imageDigest"],
        "image.imageId.imageDigest",
    );

    for reference in [
        format!("{published}:latest"),
        published.clone(),
        format!("{published}@{digest}"),
        format!("{GALLERY_HOST}/{}/{name}:latest", registry_alias()),
        // An address this emulator answers on, with and without the fixed labels written over
        // it: a form no answer of this registry carries, which a client that dialled this
        // process directly may still hold. Reading it is unchanged by what is published, so
        // such a reference keeps resolving to this gallery.
        format!("{SERVED_ENDPOINT}/{}/{name}:latest", registry_alias()),
        format!(
            "{}.{}.{}/{}/{name}:latest",
            PUBLIC_REGISTRY_LABELS[0],
            PUBLIC_REGISTRY_LABELS[1],
            service_common::data_plane_addressing::LOOPBACK_ZONE,
            registry_alias(),
        ),
    ] {
        let parsed = gallery_pull::parse_gallery_reference(&reference).unwrap_or_else(|| {
            panic!("case {reference:?}: expected a reference into this gallery")
        });
        assert_eq!(
            parsed.registry_alias,
            registry_alias(),
            "case {reference:?}: expected the alias the URI was published with, got {:?}",
            parsed.registry_alias
        );
        assert_eq!(
            parsed.repository_name, name,
            "case {reference:?}: expected the repository the URI names, got {:?}",
            parsed.repository_name
        );
        assert!(
            gallery_pull::serves_registry_alias(&*engine, &parsed.registry_alias),
            "case {reference:?}: expected this registry to serve the alias it published"
        );
        let served = gallery_pull::serve_pull(&*engine, &parsed);
        assert_eq!(
            served,
            Ok(Some(digest.clone())),
            "case {reference:?}: expected the pushed manifest digest, got {served:?}"
        );
    }

    // A reference on another registry's authority is not this gallery's to answer.
    for foreign in [
        format!("quay.io/{}/{name}:latest", registry_alias()),
        format!("{REGISTRY_ID}.dkr.ecr.{SIGNED_REGION}.amazonaws.com/{name}:latest"),
    ] {
        assert!(
            gallery_pull::parse_gallery_reference(&foreign).is_none(),
            "case {foreign:?}: expected no reference into this gallery"
        );
    }
}

/// The seed the cases below are DRAWN with, named in every assertion they make so a failure
/// is reproducible from its message alone. Thirty-two bytes, which is what the generator's
/// RNG takes.
const DRAWN_SEED: &str = "ecr-public gallery address seed.";

/// How many drawn cases the composition property is driven over: bounded, because each case
/// stands an emulator up and drives several calls through it.
const DRAWN_COMPOSITION_CASES: usize = 16;

/// The hosts a drawn endpoint is built on: the loopback interface in each spelling the core
/// binds, the unspecified address a wildcard bind answers on, a routable literal, the gallery
/// AWS serves, a host AWS publishes an endpoint at, a host whose first label the front door
/// reads as a service, names an operator may point a client at, and the public-registry form a
/// client may hold from an older reference or a hand-written container definition — the fixed
/// labels over another zone once and twice.
///
/// Every one is URI-safe, because a drawn endpoint travels either on the `Host` field or as the
/// authority of an absolute-form request target.
const DRAWN_HOSTS: &[&str] = &[
    "127.0.0.1",
    "localhost",
    "[::1]",
    "0.0.0.0",
    "10.1.2.3",
    GALLERY_HOST,
    "api.ecr-public.us-east-1.amazonaws.com",
    "ecr.localhost",
    "emulator.internal",
    "gallery.example.test",
    "public.ecr.localhost",
    "public.ecr.public.ecr.localhost",
];

/// The ports a drawn endpoint may carry: the bounds of the port range, the port this suite's
/// emulator is served on, and values either side of it. A drawn endpoint may also carry none,
/// which is how a client that assumes the implicit HTTPS port states one.
const DRAWN_PORTS: &[u16] = &[1, 443, 8443, 9297, 39355, 65535];

/// The characters a drawn repository name is spelled with, and the separators it may carry
/// inside a segment: a sample of the classes the modelled `RepositoryName` pattern
/// `^(?:[a-z0-9]+(?:[._-][a-z0-9]+)*/)*[a-z0-9]+(?:[._-][a-z0-9]+)*$` admits. Source: the
/// model, via `smithy_query(query="shape", shape="Repository")`.
const DRAWN_NAME_CHARACTERS: &[char] = &['a', 'm', 'z', '0', '7', '9'];
const DRAWN_NAME_SEPARATORS: &[char] = &['.', '_', '-'];

/// One drawn case: the endpoint a caller states, where that endpoint travels, and the name it
/// asks a repository for.
#[derive(Debug, Clone)]
struct DrawnCase {
    host: Option<String>,
    uri_authority: Option<String>,
    name: String,
}

impl DrawnCase {
    /// How this case reads in an assertion: the seed it was drawn with and everything the
    /// request states, so the case can be reproduced and told from its neighbours.
    fn described(&self) -> String {
        format!(
            "seed {DRAWN_SEED:?}, Host {:?}, request-URI authority {:?}, repository {:?}",
            self.host, self.uri_authority, self.name
        )
    }
}

/// Repository names the modelled `RepositoryName` pattern admits: one to three `/`-separated
/// namespace segments, each one to three atoms of two to five characters joined by the
/// separators the pattern allows. Every drawn name is therefore at least the two characters
/// the modelled length floor asks for and far inside its 205-character ceiling.
fn drawn_name_strategy() -> impl proptest::strategy::Strategy<Value = String> {
    use proptest::strategy::Strategy;

    let atom = proptest::collection::vec(proptest::sample::select(DRAWN_NAME_CHARACTERS), 2..=5)
        .prop_map(|characters| characters.into_iter().collect::<String>());
    let segment = (
        atom.clone(),
        proptest::collection::vec(
            (proptest::sample::select(DRAWN_NAME_SEPARATORS), atom),
            0..=2,
        ),
    )
        .prop_map(|(head, tail)| {
            let mut segment = head;
            for (separator, atom) in tail {
                segment.push(separator);
                segment.push_str(&atom);
            }
            segment
        });
    proptest::collection::vec(segment, 1..=3).prop_map(|segments| segments.join("/"))
}

/// Cases over [`DRAWN_HOSTS`] crossed with [`DRAWN_PORTS`] (or no port), the two places a
/// request states the endpoint it reached, and [`drawn_name_strategy`].
fn drawn_case_strategy() -> impl proptest::strategy::Strategy<Value = DrawnCase> {
    use proptest::strategy::Strategy;

    (
        proptest::sample::select(DRAWN_HOSTS),
        proptest::option::of(proptest::sample::select(DRAWN_PORTS)),
        proptest::bool::ANY,
        drawn_name_strategy(),
    )
        .prop_map(|(host, port, on_the_request_uri, name)| {
            let endpoint = match port {
                Some(port) => format!("{host}:{port}"),
                None => host.to_string(),
            };
            match on_the_request_uri {
                true => DrawnCase {
                    host: None,
                    uri_authority: Some(endpoint),
                    name,
                },
                false => DrawnCase {
                    host: Some(endpoint),
                    uri_authority: None,
                    name,
                },
            }
        })
}

/// `count` cases from [`drawn_case_strategy`], drawn with [`DRAWN_SEED`]. Nothing is written
/// to disk: failure persistence is off and the drawn cases are values.
fn drawn_cases(count: usize) -> Vec<DrawnCase> {
    use proptest::strategy::{Strategy, ValueTree};
    use proptest::test_runner::{Config, RngAlgorithm, TestRng, TestRunner};

    assert_eq!(
        DRAWN_SEED.len(),
        32,
        "the generator's seed is 32 bytes, got {}",
        DRAWN_SEED.len()
    );
    let mut runner = TestRunner::new_with_rng(
        Config {
            cases: count as u32,
            failure_persistence: None,
            ..Config::default()
        },
        TestRng::from_seed(RngAlgorithm::ChaCha, DRAWN_SEED.as_bytes()),
    );
    let strategy = drawn_case_strategy();
    (0..count)
        .map(|case| {
            strategy
                .new_tree(&mut runner)
                .unwrap_or_else(|error| {
                    panic!("seed {DRAWN_SEED:?}: case {case} could not be drawn: {error}")
                })
                .current()
        })
        .collect()
}

#[tokio::test]
async fn every_drawn_endpoint_and_repository_name_publishes_the_universal_prefix_composition() {
    // RULE, over DRAWN inputs rather than a written list: whatever endpoint a caller states and
    // whichever name the modelled `RepositoryName` pattern admits, `registryUri` is the
    // universal registry prefix scoped by the registry's alias, and every `repositoryUri` is
    // that registryUri followed by that repository's own name, on the create, on both read
    // shapes and on the delete. No drawn case is the recorded request.
    for case in drawn_cases(DRAWN_COMPOSITION_CASES) {
        let described = case.described();
        let router = emulator();
        let host = case.host.as_deref();
        let uri_authority = case.uri_authority.as_deref();
        let registries = call_addressed(
            &router,
            &described,
            host,
            uri_authority,
            "DescribeRegistries",
            json!({}),
        )
        .await;
        let registry_uri = string_at(
            &described,
            &registries["registries"][0]["registryUri"],
            "registries[0].registryUri",
        );
        assert_eq!(
            registry_uri,
            format!("{PUBLISHED_AUTHORITY}/{}", registry_alias()),
            "case {described:?}: expected the universal prefix scoped by the registry's alias, \
             got {registry_uri:?}"
        );

        let name = case.name.as_str();
        let created = call_addressed(
            &router,
            &described,
            host,
            uri_authority,
            "CreateRepository",
            json!({"repositoryName": name}),
        )
        .await;
        let named = call_addressed(
            &router,
            &described,
            host,
            uri_authority,
            "DescribeRepositories",
            json!({"repositoryNames": [name]}),
        )
        .await;
        let page = call_addressed(
            &router,
            &described,
            host,
            uri_authority,
            "DescribeRepositories",
            json!({}),
        )
        .await;
        let deleted = call_addressed(
            &router,
            &described,
            host,
            uri_authority,
            "DeleteRepository",
            json!({"repositoryName": name}),
        )
        .await;
        let expected = format!("{registry_uri}/{name}");
        for (operation, repository) in [
            ("CreateRepository", created["repository"].clone()),
            (
                "DescribeRepositories by name",
                named["repositories"][0].clone(),
            ),
            ("DescribeRepositories", page["repositories"][0].clone()),
            ("DeleteRepository", deleted["repository"].clone()),
        ] {
            let uri = string_at(&described, &repository["repositoryUri"], "repositoryUri");
            assert_eq!(
                uri, expected,
                "case {described:?}: expected {operation} to publish {expected:?}, got {uri:?}"
            );
            dialled(&described, &uri);
        }
    }
}

/// The constructs that would make this service reach for something outside itself, each with
/// the name a reader can look for: an outbound HTTP client, a socket dial, a name resolution, a
/// datagram socket and a process spawn.
///
/// Spelled out here rather than imported, because the point is that none of them appears in
/// this crate's own sources — see
/// [`what_this_service_publishes_is_answered_in_process_and_reached_for_by_nothing`].
const OUTBOUND_CONSTRUCTS: [(&str, &str); 7] = [
    ("an outbound HTTP client", "reqwest"),
    ("a hyper client", "hyper::client"),
    ("a hyper-util client", "hyper_util::client"),
    ("a TCP dial", "TcpStream"),
    ("a datagram socket", "UdpSocket"),
    ("a name resolution", "to_socket_addrs"),
    ("a process spawn", "Command::new"),
];

/// Every `.rs` file of this crate's `src/`, as `(path, source)`.
fn crate_sources() -> Vec<(String, String)> {
    fn walk(directory: &std::path::Path, out: &mut Vec<(String, String)>) {
        let entries = std::fs::read_dir(directory)
            .unwrap_or_else(|error| panic!("cannot read {}: {error}", directory.display()));
        for entry in entries {
            let path = entry
                .unwrap_or_else(|error| panic!("cannot read {}: {error}", directory.display()))
                .path();
            if path.is_dir() {
                walk(&path, out);
            } else if path.extension().is_some_and(|extension| extension == "rs") {
                let source = std::fs::read_to_string(&path)
                    .unwrap_or_else(|error| panic!("cannot read {}: {error}", path.display()));
                out.push((path.display().to_string(), source));
            }
        }
    }

    let source_root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut out = Vec::new();
    walk(&source_root, &mut out);
    assert!(
        !out.is_empty(),
        "expected this crate's sources under {}, found none",
        source_root.display()
    );
    out
}

#[tokio::test]
async fn what_this_service_publishes_is_answered_in_process_and_reached_for_by_nothing() {
    // The other half of publishing a NAME rather than a socket of this process: the value is
    // resolved HERE, and nothing in this service reaches for it.
    //
    // First half — a reference composed on the published URI is answered out of what this
    // registry holds, with no connection of any kind: the image pushed through the API is the
    // digest the in-process reading resolves, and a repository this registry does not hold is
    // refused by that same reading rather than looked for elsewhere.
    let (router, engine) = emulator_with_engine();
    let case = "a reference composed on what was published";
    let name = "answered/in-process";
    let created = call_unaddressed(
        &router,
        case,
        "CreateRepository",
        json!({"repositoryName": name}),
    )
    .await;
    let published = string_at(
        case,
        &created["repository"]["repositoryUri"],
        "repository.repositoryUri",
    );
    let pushed = call_unaddressed(
        &router,
        case,
        "PutImage",
        json!({
            "repositoryName": name,
            "imageManifest": json!({"schemaVersion": 2, "layers": []}).to_string(),
            "imageTag": "latest",
        }),
    )
    .await;
    let digest = string_at(
        case,
        &pushed["image"]["imageId"]["imageDigest"],
        "image.imageId.imageDigest",
    );
    let reference = format!("{published}:latest");
    let parsed = gallery_pull::parse_gallery_reference(&reference).unwrap_or_else(|| {
        panic!("case {case:?}: expected {reference:?} to name this gallery")
    });
    let served = gallery_pull::serve_pull(&*engine, &parsed);
    assert_eq!(
        served,
        Ok(Some(digest.clone())),
        "case {case:?}: expected {reference:?} to be answered from this registry's own store, \
         got {served:?}"
    );
    let absent = format!(
        "{PUBLISHED_AUTHORITY}/{}/held/nowhere:latest",
        registry_alias()
    );
    let absent_reference = gallery_pull::parse_gallery_reference(&absent)
        .unwrap_or_else(|| panic!("case {case:?}: expected {absent:?} to name this gallery"));
    assert!(
        gallery_pull::serve_pull(&*engine, &absent_reference).is_err(),
        "case {case:?}: expected {absent:?} to be refused by this registry rather than looked \
         for anywhere else"
    );

    // Second half — this crate's own sources carry none of the constructs that would reach
    // outside the process, so no published name is ever dialled, resolved or handed to a
    // subprocess from here. Asserted over the sources rather than argued in a comment, so a
    // later change that adds one fails this case.
    let sources = crate_sources();
    for (what, construct) in OUTBOUND_CONSTRUCTS {
        let found: Vec<&str> = sources
            .iter()
            .filter(|(_path, source)| source.contains(construct))
            .map(|(path, _source)| path.as_str())
            .collect();
        assert!(
            found.is_empty(),
            "case {what:?}: expected no {construct:?} in this service's sources, found it in \
             {found:?}"
        );
    }
}
