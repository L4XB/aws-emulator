// SPDX-License-Identifier: CC0-1.0

//! `CreateWorkloadIdentityProvider` and its reporting half `GetWorkloadIdentityProvider`,
//! end to end over the awsQuery wire.
//!
//! Every assertion drives a `MultiServiceRouter` holding this service over one shared
//! `InMemoryEngine`, exactly as the production router does, so what is under test is the HTTP
//! behaviour (status, awsQuery error code, XML members) of a provider that was PERSISTED,
//! never a handler called directly.
//!
//! The rule under test is that a create PERSISTS the provider in the collection its
//! `ResourceScope` names, under an ARN built from that collection and the name the request
//! chose, with an id minted from the account's own counter — and that the read REPORTS what
//! was persisted: the name, scope, scheme, domain, description, tags and creation instant,
//! plus the JWT signers IAM creates with the provider and the endpoints they publish under.
//! A second create for a name, or for a domain, the collection already holds is refused and
//! writes nothing.
//!
//! Each suite is a TABLE whose rows differ along what that rule generalises over (the naming
//! scheme and whether the provider claims a domain, the domain's label depth, whether a
//! description is supplied, the tag count and the order the tags arrive in, whether the scope
//! is stated or left to its default, and which endpoint this emulator is served at), so no
//! single request is the specification.
//!
//! The awsQuery harness (`call`, `element`, `elements`, `error_code`, `param`, `borrowed`) is
//! the one `tests/all/user_lifecycle.rs` and `tests/all/role_lifecycle.rs` own and every
//! suite in this crate shares; the endpoint a row serves this emulator at is set per router
//! here, because the provider's publishing endpoints are built on it
//! (`MultiServiceRouter::set_url_base`).

use std::collections::BTreeMap;
use std::sync::Arc;

use smithy_server_runtime::{EndpointUrl, MultiServiceRouter};

use service_com_amazonaws_iam_awsidentitymanagementv20100508::state;

use crate::organizations_access_report_generation::record_organization;
use crate::role_lifecycle::{borrowed, optional, param, reported_tags};
use crate::user_lifecycle::{account_id, call, element, elements, error_code};

/// The awsQuery error code and status `EntityAlreadyExistsException` carries
/// (`smithy_query(query="operation", operation="CreateWorkloadIdentityProvider")` ->
/// `awsQueryError {code: EntityAlreadyExists, httpResponseCode: 409}`).
const ALREADY_EXISTS_CODE: &str = "EntityAlreadyExists";
const ALREADY_EXISTS_STATUS: u16 = 409;

/// The same pair for `InvalidInputException` (`code: InvalidInput, httpResponseCode: 400`).
const INVALID_INPUT_CODE: &str = "InvalidInput";
const INVALID_INPUT_STATUS: u16 = 400;

/// The same pair for `NoSuchEntityException` (`code: NoSuchEntity, httpResponseCode: 404`).
const NO_SUCH_ENTITY_CODE: &str = "NoSuchEntity";
const NO_SUCH_ENTITY_STATUS: u16 = 404;

/// The addresses a row serves this emulator at: the base a router carries when nothing is
/// served (`smithy_server_runtime::UNSERVED_URL_BASE`), a host with a port, and an address of
/// the loopback interface with a port — the provider's publishing endpoints are built on this
/// address, so it is one of the things the rule generalises over.
const ENDPOINTS: &[&str] = &[
    smithy_server_runtime::UNSERVED_URL_BASE,
    "https://emulator.test:8443",
    "https://127.0.0.1:41983",
];

/// A router serving only this service at `endpoint`, over an engine the test also holds (the
/// organization rows have to reach the store, because no operation of this service records an
/// organization). The suite drives unsigned requests, exactly as the shared harness does.
fn router_at(endpoint: &str) -> (MultiServiceRouter, Arc<engine::InMemoryEngine>) {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.set_url_base(
        EndpointUrl::parse(endpoint)
            .unwrap_or_else(|| panic!("the suite's endpoint {endpoint:?} must parse")),
    );
    router.register_service(
        service_com_amazonaws_iam_awsidentitymanagementv20100508::EmulatedService::new(
            engine.clone(),
        ),
    );
    (router, engine)
}

/// One `CreateWorkloadIdentityProvider` request, with the members the row exercises.
struct ProviderCase {
    /// `ProviderName` — "the friendly name of the provider to create".
    name: &'static str,
    /// `Scheme`, one of the values `workloadIdentityProviderSchemeType` declares.
    scheme: &'static str,
    /// `WorkloadIdentityDomain`, "required when Scheme is SPIFFE … Do not include it when
    /// Scheme is NONE".
    domain: Option<&'static str>,
    /// `Description`, which a provider need not carry.
    description: Option<&'static str>,
    /// `ResourceScope`, or `None` for a request that leaves it to its default.
    scope: Option<&'static str>,
    /// The tags the request carries, in request order.
    tags: Vec<(&'static str, &'static str)>,
}

impl ProviderCase {
    fn params(&self) -> Vec<(String, String)> {
        let mut params = vec![param("ProviderName", self.name), param("Scheme", self.scheme)];
        if let Some(domain) = self.domain {
            params.push(param("WorkloadIdentityDomain", domain));
        }
        if let Some(description) = self.description {
            params.push(param("Description", description));
        }
        if let Some(scope) = self.scope {
            params.push(param("ResourceScope", scope));
        }
        for (index, (key, value)) in self.tags.iter().enumerate() {
            let position = index + 1;
            params.push(param(&format!("Tags.member.{position}.Key"), key));
            params.push(param(&format!("Tags.member.{position}.Value"), value));
        }
        params
    }

    fn expected_tags(&self) -> BTreeMap<String, String> {
        self.tags
            .iter()
            .map(|(key, value)| ((*key).to_string(), (*value).to_string()))
            .collect()
    }

    /// The scope the provider is created at: the one the request named, or `ACCOUNT` for a
    /// request that named none ("if you do not include this parameter, it defaults to
    /// ACCOUNT").
    fn expected_scope(&self) -> &'static str {
        self.scope.unwrap_or("ACCOUNT")
    }
}

/// The table every suite here is written against: a `NONE`-scheme provider claiming no domain,
/// `SPIFFE` providers claiming domains of one, two and several labels, a description present
/// and absent, the scope stated and left out, and tag counts from none to several arriving in
/// an order that is not the sorted one.
fn provider_cases() -> Vec<ProviderCase> {
    vec![
        ProviderCase {
            name: "PathsOnly",
            scheme: "NONE",
            domain: None,
            description: None,
            scope: None,
            tags: Vec::new(),
        },
        ProviderCase {
            name: "PaymentsProd",
            scheme: "SPIFFE",
            domain: Some("payments.example.com"),
            description: Some("The payments fleet's issuer"),
            scope: Some("ACCOUNT"),
            tags: vec![("env", "prod")],
        },
        ProviderCase {
            name: "single-label",
            scheme: "SPIFFE",
            domain: Some("example"),
            description: None,
            scope: Some("ACCOUNT"),
            tags: vec![("zeta", "last"), ("alpha", "first"), ("mu", "middle")],
        },
        ProviderCase {
            name: "deep.named_provider-9",
            scheme: "SPIFFE",
            domain: Some("a.b.c.d.prod.example.org"),
            description: Some("Nested trust domain"),
            scope: None,
            tags: vec![("team", "platform"), ("env", "dev")],
        },
        ProviderCase {
            name: "NoDomainDescribed",
            scheme: "NONE",
            domain: None,
            description: Some("Renders the path alone"),
            scope: Some("ACCOUNT"),
            tags: Vec::new(),
        },
    ]
}

/// The ARN a provider named `name` in `collection` carries:
/// `arn:aws:iam::<collection>:workload-identity-provider/<name>` — IAM is global, so the
/// region segment is EMPTY, and the collection fills the account segment.
fn expected_arn(collection: &str, name: &str) -> String {
    format!("arn:aws:iam::{collection}:workload-identity-provider/{name}")
}

/// Assert the response reports the provider `case` created in `collection`, served at
/// `endpoint`. Shared by the create and by the read, which report the same record.
fn assert_reports_provider(
    case_name: &str,
    body: &str,
    case: &ProviderCase,
    collection: &str,
    endpoint: &str,
    id_prefix: &str,
) -> String {
    let arn = element(body, "Arn");
    assert_eq!(
        arn,
        expected_arn(collection, case.name),
        "case {case_name:?}: the ARN must name the provider in its collection, got {arn:?}"
    );
    // `arnType` is modelled len 20..2048 — the constraint on the value this mints.
    assert!(
        arn.len() >= 20 && arn.len() <= 2048,
        "case {case_name:?}: the ARN must be 20..2048 characters, got {} in {arn:?}",
        arn.len()
    );
    let provider_id = element(body, "ProviderId");
    // "IAM prefixes it with AWPA for an account-scoped provider and AWPO for an
    // organization-scoped provider" (`$ProviderId`), and `idType` is len 16..128, `^[\w]+$`.
    assert!(
        provider_id.starts_with(id_prefix)
            && (16..=128).contains(&provider_id.len())
            && provider_id
                .chars()
                .all(|character| character.is_ascii_alphanumeric() || character == '_'),
        "case {case_name:?}: expected an id prefixed {id_prefix} matching idType, got \
         {provider_id:?}"
    );
    let reported_name = element(body, "ProviderName");
    assert_eq!(
        reported_name, case.name,
        "case {case_name:?}: the name must be reported as supplied, got {reported_name:?}"
    );
    let scope = element(body, "ResourceScope");
    assert_eq!(
        scope,
        case.expected_scope(),
        "case {case_name:?}: expected the resolved scope, got {scope:?}"
    );
    let scheme = element(body, "Scheme");
    assert_eq!(
        scheme, case.scheme,
        "case {case_name:?}: the scheme must be reported as supplied, got {scheme:?}"
    );
    let domain = optional(body, "WorkloadIdentityDomain");
    assert_eq!(
        domain.as_deref(),
        case.domain,
        "case {case_name:?}: expected the claimed domain {:?}, got {domain:?}",
        case.domain
    );
    // "If you omit it, the provider carries no description and responses omit the Description
    // element" (`$Description`).
    let description = optional(body, "Description");
    assert_eq!(
        description.as_deref(),
        case.description,
        "case {case_name:?}: expected the description {:?}, got {description:?}",
        case.description
    );
    // "The tags attached to the provider. Present only when the provider carries tags"
    // (`$Tags`), reported sorted by key as every tagged IAM resource's are.
    let mut sorted_keys: Vec<String> = case.tags.iter().map(|(key, _)| (*key).to_string()).collect();
    sorted_keys.sort();
    assert_eq!(
        elements(body, "Key"),
        sorted_keys,
        "case {case_name:?}: expected the tags sorted by key, got {body}"
    );
    assert_eq!(
        reported_tags(body),
        case.expected_tags(),
        "case {case_name:?}: expected the tags the request carried, got {body}"
    );
    assert!(
        !element(body, "CreateDate").is_empty(),
        "case {case_name:?}: expected a CreateDate, got {body}"
    );

    // "IAM creates one JSON Web Token (JWT) outbound signer for each supported signing
    // algorithm along with the provider" (`CreateWorkloadIdentityProvider`), and on a create
    // "the X509 list is empty, because you attach a certificate authority after the provider
    // exists" (`$OutboundSigners`).
    let signing_algorithms = elements(body, "SigningAlgorithm");
    let expected_algorithms: Vec<String> = state::WORKLOAD_IDENTITY_JWT_SIGNERS
        .iter()
        .map(|signer| signer.signing_algorithm.to_string())
        .collect();
    assert_eq!(
        signing_algorithms, expected_algorithms,
        "case {case_name:?}: expected one JWT signer per supported algorithm, got {body}"
    );
    let key_algorithms = elements(body, "KeyAlgorithm");
    let expected_keys: Vec<String> = state::WORKLOAD_IDENTITY_JWT_SIGNERS
        .iter()
        .map(|signer| signer.key_algorithm.to_string())
        .collect();
    assert_eq!(
        key_algorithms, expected_keys,
        "case {case_name:?}: expected each signer's key algorithm, got {body}"
    );
    assert_eq!(
        elements(body, "StartSigningTime").len(),
        expected_algorithms.len(),
        "case {case_name:?}: expected each JWT signer to report since when it signs, got {body}"
    );
    assert!(
        !body.contains("CertificateAuthorityId"),
        "case {case_name:?}: expected no X.509 signer on a provider nothing attached a \
         certificate authority to, got {body}"
    );
    // The publishing endpoints lead back to THIS emulator, under the provider's own id, so a
    // caller can resolve the JWKS and the trust bundle where it is told to.
    let served = endpoint.trim_end_matches('/');
    let issuer = element(body, "OidcIssuerUri");
    assert_eq!(
        issuer,
        format!("{served}/workload-identity-provider/{provider_id}"),
        "case {case_name:?}: expected the issuer under the served endpoint, got {issuer:?}"
    );
    let bundle = element(body, "BundleEndpointUrl");
    assert!(
        bundle.starts_with(&issuer) && bundle != issuer,
        "case {case_name:?}: expected the trust bundle endpoint under the issuer, got \
         {bundle:?}"
    );
    provider_id
}

// ---------------------------------------------------------------------------
// Create, then read back
// ---------------------------------------------------------------------------

/// RULE: every row creates a provider that `GetWorkloadIdentityProvider` then reports
/// identically — and two providers of one collection never share an id.
#[tokio::test]
async fn a_created_provider_round_trips_through_get_workload_identity_provider() {
    for endpoint in ENDPOINTS {
        let (router, _engine) = router_at(endpoint);
        let mut minted: Vec<String> = Vec::new();

        for case in provider_cases() {
            let case_name = format!("{endpoint}: {}", case.name);
            let params = case.params();
            let (status, created) = call(
                &router,
                "CreateWorkloadIdentityProvider",
                &borrowed(&params),
            )
            .await;
            assert_eq!(
                status, 200,
                "case {case_name:?}: expected HTTP 200, got {status} with body {created}"
            );
            let provider_id = assert_reports_provider(
                &case_name,
                &created,
                &case,
                account_id(),
                endpoint,
                "AWPA",
            );
            assert!(
                !minted.contains(&provider_id),
                "case {case_name:?}: expected an id no other provider carries, got the held \
                 {provider_id:?}"
            );
            minted.push(provider_id.clone());

            // The read reports the SAME record, resolved by the ARN the create answered with.
            let arn = expected_arn(account_id(), case.name);
            let read_params = vec![param("WorkloadIdentityProviderArn", &arn)];
            let (status, read) = call(
                &router,
                "GetWorkloadIdentityProvider",
                &borrowed(&read_params),
            )
            .await;
            assert_eq!(
                status, 200,
                "case {case_name:?}: expected HTTP 200 from GetWorkloadIdentityProvider, got \
                 {status} with body {read}"
            );
            let read_id = assert_reports_provider(
                &case_name,
                &read,
                &case,
                account_id(),
                endpoint,
                "AWPA",
            );
            assert_eq!(
                read_id, provider_id,
                "case {case_name:?}: the id must not change for the life of the provider, got \
                 {read_id:?}"
            );
            assert_eq!(
                element(&read, "CreateDate"),
                element(&created, "CreateDate"),
                "case {case_name:?}: the read must report the instant the create minted, got \
                 {read}"
            );
        }
    }
}

// ---------------------------------------------------------------------------
// The two identities a collection holds at most one provider under
// ---------------------------------------------------------------------------

/// RULE: "the provider's name must be unique within the collection it is created in. A name
/// conflict returns EntityAlreadyExistsException" — and the provider the collection already
/// holds is left exactly as it was.
#[tokio::test]
async fn a_name_the_collection_already_holds_is_refused() {
    let (router, _engine) = router_at("https://emulator.test:8443");
    for (index, case) in provider_cases().into_iter().enumerate() {
        let params = case.params();
        let (status, created) = call(
            &router,
            "CreateWorkloadIdentityProvider",
            &borrowed(&params),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {:?}: expected HTTP 200, got {status} with body {created}",
            case.name
        );
        let held_id = element(&created, "ProviderId");

        // The second create carries the SAME name and a domain nothing claims, so the name is
        // the only thing that collides.
        let again = vec![
            param("ProviderName", case.name),
            param("Scheme", "SPIFFE"),
            param("WorkloadIdentityDomain", &format!("retry-{index}.example.net")),
        ];
        let (status, refused) =
            call(&router, "CreateWorkloadIdentityProvider", &borrowed(&again)).await;
        assert_eq!(
            status, ALREADY_EXISTS_STATUS,
            "case {:?}: expected HTTP {ALREADY_EXISTS_STATUS}, got {status} with body {refused}",
            case.name
        );
        assert_eq!(
            error_code(&refused),
            ALREADY_EXISTS_CODE,
            "case {:?}: expected the code {ALREADY_EXISTS_CODE:?}, got {refused}",
            case.name
        );

        // Nothing was written: the provider still carries the id, scheme and domain of the
        // create that succeeded.
        let arn = expected_arn(account_id(), case.name);
        let read_params = vec![param("WorkloadIdentityProviderArn", &arn)];
        let (status, read) = call(
            &router,
            "GetWorkloadIdentityProvider",
            &borrowed(&read_params),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {:?}: expected the held provider to still read back, got {status}: {read}",
            case.name
        );
        assert_eq!(
            element(&read, "ProviderId"),
            held_id,
            "case {:?}: the refused create must leave the held provider alone, got {read}",
            case.name
        );
        assert_eq!(
            element(&read, "Scheme"),
            case.scheme,
            "case {:?}: the refused create must leave the held scheme alone, got {read}",
            case.name
        );
    }
}

/// RULE: a domain roots the identifiers of ONE provider, so a create claiming a domain the
/// collection already roots a provider at is refused `EntityAlreadyExists` and nothing is
/// written under the name it asked for.
#[tokio::test]
async fn a_domain_another_provider_claims_is_refused() {
    let (router, _engine) = router_at("https://emulator.test:8443");
    // The rows span the domain shapes the rule holds over: one label, two, and several.
    let domains = ["example", "payments.example.com", "a.b.prod.example.org"];
    for (index, domain) in domains.iter().enumerate() {
        let holder = format!("Holder{index}");
        let newcomer = format!("Newcomer{index}");
        let params = vec![
            param("ProviderName", &holder),
            param("Scheme", "SPIFFE"),
            param("WorkloadIdentityDomain", domain),
        ];
        let (status, created) = call(
            &router,
            "CreateWorkloadIdentityProvider",
            &borrowed(&params),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {domain:?}: expected HTTP 200, got {status} with body {created}"
        );

        let claiming = vec![
            param("ProviderName", &newcomer),
            param("Scheme", "SPIFFE"),
            param("WorkloadIdentityDomain", domain),
        ];
        let (status, refused) = call(
            &router,
            "CreateWorkloadIdentityProvider",
            &borrowed(&claiming),
        )
        .await;
        assert_eq!(
            status, ALREADY_EXISTS_STATUS,
            "case {domain:?}: expected HTTP {ALREADY_EXISTS_STATUS}, got {status} with body \
             {refused}"
        );
        assert_eq!(
            error_code(&refused),
            ALREADY_EXISTS_CODE,
            "case {domain:?}: expected the code {ALREADY_EXISTS_CODE:?}, got {refused}"
        );

        // Nothing was written under the refused name.
        let arn = expected_arn(account_id(), &newcomer);
        let read_params = vec![param("WorkloadIdentityProviderArn", &arn)];
        let (status, read) = call(
            &router,
            "GetWorkloadIdentityProvider",
            &borrowed(&read_params),
        )
        .await;
        assert_eq!(
            status, NO_SUCH_ENTITY_STATUS,
            "case {domain:?}: expected the refused create to write nothing, got {status}: {read}"
        );
        assert_eq!(
            error_code(&read),
            NO_SUCH_ENTITY_CODE,
            "case {domain:?}: expected the code {NO_SUCH_ENTITY_CODE:?}, got {read}"
        );

        // A domain NO provider claims is still created, so the refusal is about the claim and
        // not about the second create.
        let free = vec![
            param("ProviderName", &newcomer),
            param("Scheme", "SPIFFE"),
            param("WorkloadIdentityDomain", &format!("free-{index}.example.net")),
        ];
        let (status, accepted) =
            call(&router, "CreateWorkloadIdentityProvider", &borrowed(&free)).await;
        assert_eq!(
            status, 200,
            "case {domain:?}: expected an unclaimed domain to be created, got {status}: \
             {accepted}"
        );
    }
}

// ---------------------------------------------------------------------------
// What each naming scheme admits
// ---------------------------------------------------------------------------

/// RULE: `WorkloadIdentityDomain` "is required when Scheme is SPIFFE … Do not include it when
/// Scheme is NONE", so each scheme admits exactly one shape and the other is refused
/// `InvalidInput` with nothing written.
#[tokio::test]
async fn a_scheme_admits_only_its_own_domain_shape() {
    let (router, _engine) = router_at("https://emulator.test:8443");
    // The rows span both schemes in both shapes, with the domain's label depth varied on the
    // side that carries one.
    let rows: Vec<(&str, &str, Option<&str>, bool)> = vec![
        ("SPIFFE with a domain", "SPIFFE", Some("served.example.com"), true),
        ("SPIFFE with no domain", "SPIFFE", None, false),
        ("NONE with no domain", "NONE", None, true),
        ("NONE with a domain", "NONE", Some("refused.example.com"), false),
        ("SPIFFE with a nested domain", "SPIFFE", Some("a.b.served.example.org"), true),
        ("NONE with a single-label domain", "NONE", Some("refused"), false),
    ];
    for (index, (case, scheme, domain, served)) in rows.iter().enumerate() {
        let name = format!("Scheme{index}");
        let mut params = vec![param("ProviderName", &name), param("Scheme", scheme)];
        if let Some(domain) = domain {
            params.push(param("WorkloadIdentityDomain", domain));
        }
        let (status, body) = call(
            &router,
            "CreateWorkloadIdentityProvider",
            &borrowed(&params),
        )
        .await;
        if *served {
            assert_eq!(
                status, 200,
                "case {case:?}: expected HTTP 200, got {status} with body {body}"
            );
            continue;
        }
        assert_eq!(
            status, INVALID_INPUT_STATUS,
            "case {case:?}: expected HTTP {INVALID_INPUT_STATUS}, got {status} with body {body}"
        );
        assert_eq!(
            error_code(&body),
            INVALID_INPUT_CODE,
            "case {case:?}: expected the code {INVALID_INPUT_CODE:?}, got {body}"
        );
        // Nothing was written for a refused create.
        let arn = expected_arn(account_id(), &name);
        let read_params = vec![param("WorkloadIdentityProviderArn", &arn)];
        let (status, read) = call(
            &router,
            "GetWorkloadIdentityProvider",
            &borrowed(&read_params),
        )
        .await;
        assert_eq!(
            status, NO_SUCH_ENTITY_STATUS,
            "case {case:?}: expected the refused create to write nothing, got {status}: {read}"
        );
    }
}

// ---------------------------------------------------------------------------
// The collection the scope names
// ---------------------------------------------------------------------------

/// RULE: an `ORGANIZATION`-scoped create is served only where the account's organization owns
/// IAM resources — "your organization cannot create organization-level resources until the
/// management account enables the capability" — and the provider it creates then lives in that
/// organization: its ARN names the organization and its id carries the organization prefix.
#[tokio::test]
async fn an_organization_scoped_create_needs_the_organizations_capability() {
    let endpoint = "https://emulator.test:8443";
    let organization_id = "o-a1b2c3d4e5";

    // Row 1: an account in no organization at all has no such collection.
    let (router, _engine) = router_at(endpoint);
    let params = vec![
        param("ProviderName", "OrgScoped"),
        param("Scheme", "NONE"),
        param("ResourceScope", "ORGANIZATION"),
    ];
    let (status, body) = call(
        &router,
        "CreateWorkloadIdentityProvider",
        &borrowed(&params),
    )
    .await;
    assert_eq!(
        status, INVALID_INPUT_STATUS,
        "case \"no organization\": expected HTTP {INVALID_INPUT_STATUS}, got {status}: {body}"
    );
    assert_eq!(
        error_code(&body),
        INVALID_INPUT_CODE,
        "case \"no organization\": expected the code {INVALID_INPUT_CODE:?}, got {body}"
    );

    // Row 2: an organization that has not opted in to owning IAM resources.
    let (router, engine) = router_at(endpoint);
    record_organization(&engine, organization_id, account_id());
    let (status, body) = call(
        &router,
        "CreateWorkloadIdentityProvider",
        &borrowed(&params),
    )
    .await;
    assert_eq!(
        status, INVALID_INPUT_STATUS,
        "case \"capability off\": expected HTTP {INVALID_INPUT_STATUS}, got {status}: {body}"
    );
    assert_eq!(
        error_code(&body),
        INVALID_INPUT_CODE,
        "case \"capability off\": expected the code {INVALID_INPUT_CODE:?}, got {body}"
    );

    // Row 3: the capability enabled, so the organization is a collection to create in.
    let (router, engine) = router_at(endpoint);
    record_organization(&engine, organization_id, account_id());
    {
        let store = state::service_state(&*engine).expect("the IAM store");
        let mut held = store.lock();
        held.organization
            .as_mut()
            .expect("the organization just recorded")
            .enabled_root_access_features
            .insert(state::FEATURE_ORGANIZATION_IAM_RESOURCES.to_string());
    }
    let case = ProviderCase {
        name: "OrgScoped",
        scheme: "SPIFFE",
        domain: Some("org.example.com"),
        description: Some("The organization's issuer"),
        scope: Some("ORGANIZATION"),
        tags: vec![("owner", "security")],
    };
    let params = case.params();
    let (status, created) = call(
        &router,
        "CreateWorkloadIdentityProvider",
        &borrowed(&params),
    )
    .await;
    assert_eq!(
        status, 200,
        "case \"capability on\": expected HTTP 200, got {status} with body {created}"
    );
    let provider_id = assert_reports_provider(
        "capability on",
        &created,
        &case,
        organization_id,
        endpoint,
        "AWPO",
    );

    // The provider lives in the organization's collection, so that ARN is what resolves it.
    let arn = expected_arn(organization_id, case.name);
    let read_params = vec![param("WorkloadIdentityProviderArn", &arn)];
    let (status, read) = call(
        &router,
        "GetWorkloadIdentityProvider",
        &borrowed(&read_params),
    )
    .await;
    assert_eq!(
        status, 200,
        "case \"capability on\": expected the organization-scoped provider to read back, got \
         {status}: {read}"
    );
    assert_eq!(
        element(&read, "ProviderId"),
        provider_id,
        "case \"capability on\": expected the same provider, got {read}"
    );
    // The ACCOUNT collection holds nothing under that name: the two collections are distinct.
    let account_arn = expected_arn(account_id(), case.name);
    let read_params = vec![param("WorkloadIdentityProviderArn", &account_arn)];
    let (status, read) = call(
        &router,
        "GetWorkloadIdentityProvider",
        &borrowed(&read_params),
    )
    .await;
    assert_eq!(
        status, NO_SUCH_ENTITY_STATUS,
        "case \"capability on\": expected the account collection to hold nothing, got {status}: \
         {read}"
    );
}

// ---------------------------------------------------------------------------
// Reads of what nothing is held under
// ---------------------------------------------------------------------------

/// RULE: a read addressing an ARN the collection holds no provider under is refused
/// `NoSuchEntity` (HTTP 404).
#[tokio::test]
async fn a_read_of_an_arn_nothing_is_held_under_is_refused() {
    let (router, _engine) = router_at("https://emulator.test:8443");
    // The rows span what the rule generalises over: a provider ARN of this collection nothing
    // is held under, one of another collection, a name that differs only in case from a held
    // one, and an ARN of another IAM resource type entirely.
    let (status, created) = call(
        &router,
        "CreateWorkloadIdentityProvider",
        &[("ProviderName", "Held"), ("Scheme", "NONE")],
    )
    .await;
    assert_eq!(status, 200, "expected the fixture create to be served: {created}");
    let rows = vec![
        ("a name nothing is held under", expected_arn(account_id(), "Absent")),
        ("another collection's ARN", expected_arn("o-a1b2c3d4e5", "Held")),
        ("the held name in another case", expected_arn(account_id(), "held")),
        (
            "an ARN of another resource type",
            format!("arn:aws:iam::{}:saml-provider/Held", account_id()),
        ),
    ];
    for (case, arn) in rows {
        let params = vec![param("WorkloadIdentityProviderArn", &arn)];
        let (status, body) = call(
            &router,
            "GetWorkloadIdentityProvider",
            &borrowed(&params),
        )
        .await;
        assert_eq!(
            status, NO_SUCH_ENTITY_STATUS,
            "case {case:?}: expected HTTP {NO_SUCH_ENTITY_STATUS}, got {status} with body {body}"
        );
        assert_eq!(
            error_code(&body),
            NO_SUCH_ENTITY_CODE,
            "case {case:?}: expected the code {NO_SUCH_ENTITY_CODE:?}, got {body}"
        );
    }
}
