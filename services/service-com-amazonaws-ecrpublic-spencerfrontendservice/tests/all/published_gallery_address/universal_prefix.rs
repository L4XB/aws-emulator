// SPDX-License-Identifier: CC0-1.0

//! What the AUTHORITY of every published URI is SHAPED like, read off the authority itself and
//! driven end to end over the wire.
//!
//! The parent suite asserts the VALUE this registry publishes. This child asserts the SHAPE
//! that value has to have, from `Registry$registryUri`, "The URI of a public registry. The URI
//! contains a universal prefix and the registry alias": the authority ahead of the first `/` is
//! a DNS NAME whose first two labels are literally `public` and `ecr`
//! (`state::registry_address::GALLERY_HOST_LABELS`) over a non-empty domain, and it carries
//! NOTHING of the deployment serving it — no port, no `dkr` label, no account id, no Region
//! label, no address literal, that `<account>.dkr.ecr.<region>` form belonging to the private
//! registry. Behind it come the registry's own alias and, for a repository, that repository's
//! name.
//!
//! The rows span the class the shape generalises over: the socket this emulator is SERVED at
//! (each loopback spelling, a port a caller cannot predict, no port at all, and a process
//! served on no port) crossed with the endpoint a CALLER states (its own socket, a port nothing
//! here bound, no endpoint at all), the repository-name forms the modelled `RepositoryName`
//! admits, and all four operations that publish such a URI. Nothing of what a row varies may
//! reach the authority, which is what the assertions read: a published value carrying a row's
//! port, address or Region fails here whatever the implementation composes it from.

use std::sync::Arc;

use serde_json::{json, Value};
use service_com_amazonaws_ecrpublic_spencerfrontendservice::state::registry_address;
use service_com_amazonaws_ecrpublic_spencerfrontendservice::state::GALLERY_HOST;
use service_com_amazonaws_ecrpublic_spencerfrontendservice::EmulatedService;
use smithy_server_runtime::MultiServiceRouter;

use crate::repository_image_lifecycle::{call_addressed, registry_alias, REGISTRY_ID};

/// The Region every call in this suite is signed for, and a string no published URI may carry:
/// a public registry is one global registry, so no Region belongs in one.
const SIGNED_REGION: &str = "us-east-1";

/// The label the PRIVATE registry's authority carries and a public one never does
/// (`<account>.dkr.ecr.<region>`), asserted absent so a published authority cannot drift into
/// the private form.
const PRIVATE_REGISTRY_LABEL: &str = "dkr";

/// One address this emulator is served at, and one endpoint a caller states while reaching it:
/// the two things the published authority has to be independent of.
struct Case {
    case: &'static str,
    /// The base this emulator reports as its own endpoint, or `None` for a process served on no
    /// port at all (`smithy_server_runtime::UNSERVED_URL_BASE`).
    served: Option<&'static str>,
    /// The `Host` the call states, where it states one.
    host: Option<&'static str>,
}

/// The rows the table drives: the sockets the core can bind, in each spelling and with ports a
/// caller cannot predict, crossed with what a caller claims about where it dialled.
fn cases() -> Vec<Case> {
    vec![
        Case {
            case: "served on the loopback IPv4 socket, dialled at that socket",
            served: Some("https://127.0.0.1:9297"),
            host: Some("127.0.0.1:9297"),
        },
        Case {
            case: "served on a port a caller cannot predict, stating no endpoint",
            served: Some("https://127.0.0.1:41125"),
            host: None,
        },
        Case {
            case: "served under the zone RFC 6761 reserves for that interface",
            served: Some("https://localhost:39355"),
            host: Some("localhost:39355"),
        },
        Case {
            case: "served on the loopback IPv6 socket, dialled by a name nothing here bound",
            served: Some("https://[::1]:38001"),
            host: Some("gallery.example.test:41815"),
        },
        Case {
            case: "served with no port stated",
            served: Some("https://127.0.0.1"),
            host: None,
        },
        Case {
            case: "served on no port at all",
            served: None,
            host: None,
        },
    ]
}

/// The repository names each row creates, spanning the forms the modelled `RepositoryName`
/// `^[a-z0-9]+((\.|_|__|-+)[a-z0-9]+)*(\/[a-z0-9]+((\.|_|__|-+)[a-z0-9]+)*)*$` (length 2..205)
/// admits: the shortest the bound allows, a flat name, a name carrying each separator, and
/// namespaced names of two and three segments. Source: the model, via
/// `smithy_query(query="shape", shape="Repository")`.
const REPOSITORY_NAMES: [&str; 5] = [
    "ab",
    "nginx",
    "team.app_v1-2",
    "project-a/nginx-web-app",
    "org/team/app",
];

/// One emulator carrying only this service, served at `served`.
fn emulator_served_at(served: Option<&str>) -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    // The signature itself is not what these cases are about; the credential scope still routes
    // the request to `ecr-public`.
    router.set_request_authentication(false);
    if let Some(base) = served {
        router.set_url_base(
            smithy_server_runtime::EndpointUrl::parse(base).expect("the base URL must parse"),
        );
    }
    router.register_service(EmulatedService::new(engine));
    router
}

/// The string at `path` of `body` — an object member by name, a list element by index.
fn string_at(case: &str, body: &Value, path: &[&str]) -> String {
    let mut value = body;
    for step in path {
        value = match step.parse::<usize>() {
            Ok(index) => &value[index],
            Err(_) => &value[*step],
        };
    }
    value
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: expected a string at {path:?}, got {body}"))
        .to_string()
}

/// Assert the SHAPE of the authority `uri` leads with, and that the path behind it is
/// `expected_path`.
///
/// Read off the authority's own DNS labels rather than compared against a value the crate
/// composes, so a published authority that carries a port, an address, the private registry's
/// label, the account or the Region fails here whatever the implementation reads.
fn assert_universal_prefix_shape(case: &str, uri: &str, expected_path: &str) {
    let (authority, path) = uri
        .split_once('/')
        .unwrap_or_else(|| panic!("case {case:?}: {uri:?} names no path"));
    assert_eq!(
        path, expected_path,
        "case {case:?}: expected the path {expected_path:?}, got {path:?} in {uri:?}"
    );
    assert!(
        !authority.contains(':'),
        "case {case:?}: a port in a published URI is a port in the registry component of an \
         image name, got {authority:?} in {uri:?}"
    );
    let labels: Vec<&str> = authority.split('.').collect();
    let [public, ecr] = registry_address::GALLERY_HOST_LABELS;
    assert!(
        labels.len() > 2 && labels[0] == public && labels[1] == ecr,
        "case {case:?}: expected the fixed {public}.{ecr}. labels over a non-empty domain, got \
         {authority:?} in {uri:?}"
    );
    assert!(
        labels[2..].iter().all(|label| !label.is_empty()),
        "case {case:?}: expected a non-empty domain behind the fixed labels, got {authority:?}"
    );
    assert!(
        labels.iter().all(|label| {
            label
                .chars()
                .all(|character| character.is_ascii_alphanumeric() || character == '-')
        }),
        "case {case:?}: expected a DNS name rather than an address, got {authority:?}"
    );
    for forbidden in [PRIVATE_REGISTRY_LABEL, REGISTRY_ID, SIGNED_REGION] {
        assert!(
            !labels.contains(&forbidden),
            "case {case:?}: expected no {forbidden:?} label in a public registry's authority, \
             got {authority:?}"
        );
    }
    // The one authority AWS publishes a public registry at is this shape over its own gallery
    // domain, which is what a client that reads the two fixed labels is reading for.
    assert!(
        registry_address::names_the_public_gallery(authority),
        "case {case:?}: expected an authority this service reads as a public registry's, got \
         {authority:?}"
    );
    assert_eq!(
        registry_address::gallery_zone_of(authority).is_some(),
        registry_address::gallery_zone_of(GALLERY_HOST).is_some(),
        "case {case:?}: expected the layout of the authority AWS publishes, got {authority:?}"
    );
}

#[tokio::test]
async fn every_published_authority_is_a_universal_prefix_carrying_nothing_of_this_deployment() {
    // RULE: the authority of every published URI is the two fixed labels over a non-empty
    // domain — a DNS name with no port, no address, no account and no Region — and the path
    // behind it is the registry's alias and the repository's own name. Neither the socket this
    // emulator is served on nor the endpoint the caller states reaches it.
    for case in cases() {
        let router = emulator_served_at(case.served);
        let alias = registry_alias();

        let registries =
            call_addressed(&router, case.case, case.host, None, "DescribeRegistries", json!({}))
                .await;
        let registry_uri = string_at(case.case, &registries, &["registries", "0", "registryUri"]);
        assert_universal_prefix_shape(case.case, &registry_uri, &alias);

        for name in REPOSITORY_NAMES {
            let row = format!("{}, repository {name}", case.case);
            let created = call_addressed(
                &router,
                &row,
                case.host,
                None,
                "CreateRepository",
                json!({"repositoryName": name}),
            )
            .await;
            let named = call_addressed(
                &router,
                &row,
                case.host,
                None,
                "DescribeRepositories",
                json!({"repositoryNames": [name]}),
            )
            .await;
            let page = call_addressed(
                &router,
                &row,
                case.host,
                None,
                "DescribeRepositories",
                json!({}),
            )
            .await;
            let listed = page["repositories"]
                .as_array()
                .and_then(|page| {
                    page.iter()
                        .find(|repository| repository["repositoryName"] == json!(name))
                        .cloned()
                })
                .unwrap_or_else(|| panic!("case {row:?}: expected it listed, got {page}"));
            let deleted = call_addressed(
                &router,
                &row,
                case.host,
                None,
                "DeleteRepository",
                json!({"repositoryName": name}),
            )
            .await;

            for (operation, repository) in [
                ("CreateRepository", created["repository"].clone()),
                (
                    "DescribeRepositories by name",
                    named["repositories"][0].clone(),
                ),
                ("DescribeRepositories", listed),
                ("DeleteRepository", deleted["repository"].clone()),
            ] {
                let row = format!("{row}, {operation}");
                let uri = string_at(&row, &repository, &["repositoryUri"]);
                assert_universal_prefix_shape(&row, &uri, &format!("{alias}/{name}"));
                // The repository's URI is the registry's URI extended by that repository's own
                // name, which is the composition a client splits and extends.
                assert_eq!(
                    uri,
                    format!("{registry_uri}/{name}"),
                    "case {row:?}: expected the registry URI followed by the repository name, \
                     got {uri:?}"
                );
            }
        }
    }
}
