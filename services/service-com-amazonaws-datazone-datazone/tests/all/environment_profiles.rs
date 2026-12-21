// SPDX-License-Identifier: CC0-1.0

//! End-to-end HTTP tests for the ENVIRONMENT PROFILES a domain holds, and for the domain
//! VERSION the project-profile family is served at.
//!
//! Every case drives the service the way a client does — a real `restJson1` request through
//! the router — and uses only the response as evidence, so a handler answering from a
//! hardcoded value instead of from the store fails these tests.
//!
//! The rules under test, each asserted over a TABLE of inputs rather than one request:
//!
//! 1. A created environment profile is STORED in the domain addressed: the id the create
//!    minted resolves through `GetEnvironmentProfile`, that read reports exactly the members
//!    the create answered, and `ListEnvironmentProfiles` reports the same record. A profile
//!    belongs to its own domain, so another domain resolves neither its id nor its listing.
//! 2. A deleted environment profile is GONE: the read no longer resolves it and the listing
//!    no longer reports it, while the other profiles of the domain are untouched.
//! 3. The prerequisites are enforced against the store: a blueprint the domain does not
//!    hold and a project it does not hold are each refused as the miss they are, and a
//!    domain this store serves none of is denied before anything else is looked at.
//! 4. Project profiles are a V2-only API family, so every call of that family against a
//!    domain created at the older version is refused for the domain's VERSION — before the
//!    request's own members are examined — while the same call against a domain created at
//!    the newer version is served.

use crate::harness::{with_domain_version_v2, Answer, Emulator};
use serde_json::{json, Value};
// The service's own constants, so a drift between them and the values on the wire fails
// here.
use service_com_amazonaws_datazone_datazone::state::{
    CALLER_USER_PROFILE_ID, API_NOT_SUPPORTED_FOR_DOMAIN_VERSION_MESSAGE,
};

/// One environment-profile create this suite drives, spanning what the rule generalises
/// over: a profile with only the members the model requires, one naming an account and a
/// Region, and one carrying a description and the environment parameters an environment
/// made from it is given.
struct ProfileCase {
    label: &'static str,
    body: Value,
}

fn profile_cases(blueprint: &str, project: &str) -> Vec<ProfileCase> {
    vec![
        ProfileCase {
            label: "only the members the model requires",
            body: json!({
                "name": "bare",
                "environmentBlueprintIdentifier": blueprint,
                "projectIdentifier": project,
            }),
        },
        ProfileCase {
            label: "an account and a Region an environment is placed in",
            body: json!({
                "name": "placed",
                "environmentBlueprintIdentifier": blueprint,
                "projectIdentifier": project,
                // `AwsAccountId` is `^\d{12}$` and `AwsRegion` is
                // `^[a-z]{2}-[a-z]{4,10}-\d$` (smithy_query shape="AwsRegion").
                "awsAccountId": "123456789012",
                "awsAccountRegion": "eu-central-1",
            }),
        },
        ProfileCase {
            label: "a description and the parameters an environment is given",
            body: json!({
                "name": "described one",
                "description": "the profile every analytics environment is made from",
                "environmentBlueprintIdentifier": blueprint,
                "projectIdentifier": project,
                "awsAccountId": "210987654321",
                "awsAccountRegion": "ap-southeast-2",
                "userParameters": [
                    { "name": "bucket", "value": "analytics" },
                    { "name": "workgroup", "value": "primary" },
                ],
            }),
        },
    ]
}

/// Whether `id` satisfies `EnvironmentProfileId`'s modelled pattern `^[a-zA-Z0-9_-]{0,36}$`
/// (smithy_query shape="EnvironmentProfileId").
fn is_environment_profile_id(id: &str) -> bool {
    id.chars().count() <= 36
        && id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
}

/// An `EnvironmentBlueprintId` the domain really holds, read from the blueprints Amazon
/// DataZone registers with every domain.
async fn a_blueprint_id(dz: &Emulator, domain: &str) -> String {
    let listed = dz
        .call(
            "GET",
            &format!("/v2/domains/{domain}/environment-blueprints"),
            None,
        )
        .await;
    assert_eq!(
        listed.status, 200,
        "listing the blueprints of {domain:?}: expected 200, got {} {:?}",
        listed.status, listed.body
    );
    listed.body["items"][0]["id"]
        .as_str()
        .unwrap_or_else(|| panic!("a domain holds managed blueprints, got {:?}", listed.body))
        .to_string()
}

/// Create one environment profile, which must be admitted.
async fn create_profile(dz: &Emulator, domain: &str, label: &str, body: Value) -> Value {
    let created = dz
        .call(
            "POST",
            &format!("/v2/domains/{domain}/environment-profiles"),
            Some(body),
        )
        .await;
    assert_eq!(
        created.status, 201,
        "case {label:?}: creating the profile: expected 201, got {} {:?}",
        created.status, created.body
    );
    created.body
}

/// Read one environment profile back.
async fn read_profile(dz: &Emulator, domain: &str, profile: &str) -> Answer {
    dz.call(
        "GET",
        &format!("/v2/domains/{domain}/environment-profiles/{profile}"),
        None,
    )
    .await
}

/// The ids a listing of `domain`'s environment profiles reports, in the order reported.
async fn listed_ids(dz: &Emulator, domain: &str, query: &str) -> Vec<String> {
    let listed = dz
        .call(
            "GET",
            &format!("/v2/domains/{domain}/environment-profiles{query}"),
            None,
        )
        .await;
    assert_eq!(
        listed.status, 200,
        "listing the environment profiles of {domain:?}: expected 200, got {} {:?}",
        listed.status, listed.body
    );
    listed
        .body
        .get("items")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default()
        .iter()
        .map(|item| {
            item.get("id")
                .and_then(Value::as_str)
                .unwrap_or("<absent>")
                .to_string()
        })
        .collect()
}

#[tokio::test]
async fn a_created_environment_profile_is_stored_read_back_and_listed() {
    let dz = Emulator::new();
    let domain = dz.available_domain("environment-profiles").await;
    let blueprint = a_blueprint_id(&dz, &domain).await;
    let project = dz.project(&domain, "owning project").await;

    let mut minted: Vec<String> = Vec::new();
    for case in profile_cases(&blueprint, &project) {
        let created = create_profile(&dz, &domain, case.label, case.body.clone()).await;
        let id = created["id"].as_str().unwrap_or_default().to_string();

        // The id is the service's own, minted to the shape the model declares, and no two
        // profiles share one.
        assert!(
            is_environment_profile_id(&id) && !id.is_empty(),
            "case {:?}: expected a minted EnvironmentProfileId, got {id:?}",
            case.label
        );
        assert!(
            !minted.contains(&id),
            "case {:?}: expected an unused id, got the already-minted {id:?}",
            case.label
        );
        minted.push(id.clone());

        // The members the service supplies: the domain addressed, the caller's own
        // principal, and the blueprint and project the request named.
        for (member, expected) in [
            ("domainId", domain.as_str()),
            ("createdBy", CALLER_USER_PROFILE_ID),
            ("environmentBlueprintId", blueprint.as_str()),
            ("projectId", project.as_str()),
        ] {
            assert_eq!(
                created[member].as_str(),
                Some(expected),
                "case {:?}: expected {member} {expected:?}, got {:?}",
                case.label,
                created[member]
            );
        }
        // Nothing has updated the profile yet, so its last update IS its creation.
        assert!(
            created.get("createdAt").is_some(),
            "case {:?}: expected a createdAt, got {created:?}",
            case.label
        );
        assert_eq!(
            created.get("updatedAt"),
            created.get("createdAt"),
            "case {:?}: expected the creation reported as the last update, got {:?}",
            case.label,
            created.get("updatedAt")
        );
        // What the request stated is reported back unchanged, and a member it did not state
        // is reported absent rather than empty.
        for member in ["name", "description", "awsAccountId", "awsAccountRegion"] {
            assert_eq!(
                created.get(member),
                case.body.get(member),
                "case {:?}: expected {member} as declared ({:?}), got {:?}",
                case.label,
                case.body.get(member),
                created.get(member)
            );
        }

        // The read resolves the minted id and reports exactly the record the create
        // answered, so the response came from the store rather than from the request.
        let got = read_profile(&dz, &domain, &id).await;
        assert_eq!(
            got.status, 200,
            "case {:?}: reading the profile back: expected 200, got {} {:?}",
            case.label, got.status, got.body
        );
        assert_eq!(
            got.body, created,
            "case {:?}: expected the stored record, got {:?}",
            case.label, got.body
        );
    }

    // Every profile the domain holds is listed, each exactly once, and the filters narrow
    // the listing to the records that carry the value asked for.
    let mut listed = listed_ids(&dz, &domain, "").await;
    listed.sort();
    let mut expected = minted.clone();
    expected.sort();
    assert_eq!(
        listed, expected,
        "expected the listing to report every stored profile, got {listed:?}"
    );
    assert_eq!(
        listed_ids(&dz, &domain, "?name=bare").await.len(),
        1,
        "expected the name filter to select the one profile stored under that name"
    );
    assert_eq!(
        listed_ids(&dz, &domain, "?awsAccountId=123456789012")
            .await
            .len(),
        1,
        "expected the account filter to select the one profile placed in that account"
    );
    assert_eq!(
        listed_ids(
            &dz,
            &domain,
            &format!("?environmentBlueprintIdentifier={blueprint}")
        )
        .await
        .len(),
        minted.len(),
        "expected the blueprint filter to select every profile made from that blueprint"
    );

    // A profile belongs to the domain it was created in: another domain resolves neither
    // its id nor reports it in a listing.
    let elsewhere = dz.available_domain("environment-profiles-elsewhere").await;
    let other = read_profile(&dz, &elsewhere, &minted[0]).await;
    assert_eq!(
        (other.status, other.error_code.as_str()),
        (404, "ResourceNotFoundException"),
        "expected another domain to resolve none of this domain's profiles, got {} {:?}",
        other.status,
        other.body
    );
    assert!(
        listed_ids(&dz, &elsewhere, "").await.is_empty(),
        "expected a domain nothing wrote profiles to to list none"
    );
}

#[tokio::test]
async fn a_deleted_environment_profile_is_gone_and_the_rest_are_untouched() {
    let dz = Emulator::new();
    let domain = dz.available_domain("environment-profile-deletion").await;
    let blueprint = a_blueprint_id(&dz, &domain).await;
    let project = dz.project(&domain, "deletion project").await;

    let mut minted: Vec<String> = Vec::new();
    for case in profile_cases(&blueprint, &project) {
        let created = create_profile(&dz, &domain, case.label, case.body).await;
        minted.push(created["id"].as_str().unwrap_or_default().to_string());
    }

    // Each profile removed in turn: the delete answers, the read stops resolving it, the
    // listing stops reporting it, and the repeat of the delete is the miss it now is.
    let mut left = minted.clone();
    while let Some(id) = left.pop() {
        let deleted = dz
            .call(
                "DELETE",
                &format!("/v2/domains/{domain}/environment-profiles/{id}"),
                None,
            )
            .await;
        assert_eq!(
            deleted.status, 204,
            "deleting profile {id:?}: expected 204, got {} {:?}",
            deleted.status, deleted.body
        );
        let got = read_profile(&dz, &domain, &id).await;
        assert_eq!(
            (got.status, got.error_code.as_str()),
            (404, "ResourceNotFoundException"),
            "reading deleted profile {id:?}: expected a miss, got {} {:?}",
            got.status,
            got.body
        );
        let repeat = dz
            .call(
                "DELETE",
                &format!("/v2/domains/{domain}/environment-profiles/{id}"),
                None,
            )
            .await;
        assert_eq!(
            (repeat.status, repeat.error_code.as_str()),
            (404, "ResourceNotFoundException"),
            "repeating the delete of {id:?}: expected a miss, got {} {:?}",
            repeat.status,
            repeat.body
        );
        let mut listed = listed_ids(&dz, &domain, "").await;
        listed.sort();
        let mut expected = left.clone();
        expected.sort();
        assert_eq!(
            listed, expected,
            "after deleting {id:?}: expected the remaining profiles, got {listed:?}"
        );
    }
}

#[tokio::test]
async fn an_environment_profile_needs_a_stored_blueprint_a_stored_project_and_a_served_domain() {
    let dz = Emulator::new();
    let domain = dz.available_domain("environment-profile-refusals").await;
    let blueprint = a_blueprint_id(&dz, &domain).await;
    let project = dz.project(&domain, "refusal project").await;

    struct Refusal {
        label: &'static str,
        domain: String,
        body: Value,
        expected: (u16, &'static str),
    }
    let cases = vec![
        Refusal {
            label: "a blueprint the domain does not hold",
            domain: domain.clone(),
            body: json!({
                "name": "no blueprint",
                "environmentBlueprintIdentifier": "not-a-blueprint",
                "projectIdentifier": project,
            }),
            expected: (404, "ResourceNotFoundException"),
        },
        Refusal {
            label: "a project the domain does not hold",
            domain: domain.clone(),
            body: json!({
                "name": "no project",
                "environmentBlueprintIdentifier": blueprint,
                "projectIdentifier": "not-a-project",
            }),
            expected: (404, "ResourceNotFoundException"),
        },
        Refusal {
            label: "a domain this store serves none of",
            // `DomainId` is `^dzd[-_][a-zA-Z0-9_-]{1,36}$`, so this is a well-formed
            // identifier no domain was created under.
            domain: "dzd_notadomainatall".to_string(),
            body: json!({
                "name": "no domain",
                "environmentBlueprintIdentifier": blueprint,
                "projectIdentifier": project,
            }),
            expected: (403, "AccessDeniedException"),
        },
    ];
    for case in cases {
        let answer = dz
            .call(
                "POST",
                &format!("/v2/domains/{}/environment-profiles", case.domain),
                Some(case.body),
            )
            .await;
        assert_eq!(
            (answer.status, answer.error_code.as_str()),
            case.expected,
            "case {:?}: expected {:?}, got {} {:?}",
            case.label,
            case.expected,
            answer.status,
            answer.body
        );
    }

    // A read and a listing scoped to a domain this store serves none of are denied before
    // anything else about the request is looked at.
    for (label, path) in [
        (
            "a read in an unserved domain",
            "/v2/domains/dzd_notadomainatall/environment-profiles/anything".to_string(),
        ),
        (
            "a listing in an unserved domain",
            "/v2/domains/dzd_notadomainatall/environment-profiles".to_string(),
        ),
    ] {
        let answer = dz.call("GET", &path, None).await;
        assert_eq!(
            (answer.status, answer.error_code.as_str()),
            (403, "AccessDeniedException"),
            "case {label:?}: expected the domain-scoped denial, got {} {:?}",
            answer.status,
            answer.body
        );
    }
}

#[tokio::test]
async fn the_project_profile_family_is_served_only_at_the_newer_domain_version() {
    let dz = Emulator::new();
    // One domain at each version, created the same way otherwise, so the only thing that
    // differs between the two halves of this table is the version.
    let v1 = dz.available_domain("profile-version-v1").await;
    let v2 = dz.available_v2_domain("profile-version-v2").await;

    // The create first: the V2 domain serves it and the V1 domain refuses it for the
    // version, so the id the rest of the table addresses comes from the served one.
    let created = dz
        .call(
            "POST",
            &format!("/v2/domains/{v2}/project-profiles"),
            Some(json!({ "name": "served profile" })),
        )
        .await;
    assert_eq!(
        created.status, 201,
        "creating a profile in the newer domain version: expected 201, got {} {:?}",
        created.status, created.body
    );
    let profile = created.s("id");

    struct Call {
        label: &'static str,
        method: &'static str,
        path: &'static str,
        body: Option<Value>,
    }
    let calls = vec![
        Call {
            label: "CreateProjectProfile",
            method: "POST",
            path: "",
            body: Some(json!({ "name": "refused profile" })),
        },
        Call {
            label: "ListProjectProfiles",
            method: "GET",
            path: "",
            body: None,
        },
        Call {
            label: "GetProjectProfile",
            method: "GET",
            path: "/{profile}",
            body: None,
        },
        Call {
            label: "DeleteProjectProfile",
            method: "DELETE",
            path: "/{profile}",
            body: None,
        },
    ];
    for call in &calls {
        let suffix = call.path.replace("{profile}", &profile);
        let refused = dz
            .call(
                call.method,
                &format!("/v2/domains/{v1}/project-profiles{suffix}"),
                call.body.clone(),
            )
            .await;
        assert_eq!(
            (refused.status, refused.error_code.as_str()),
            (400, "ValidationException"),
            "case {:?}: expected the domain-version refusal, got {} {:?}",
            call.label,
            refused.status,
            refused.body
        );
        assert_eq!(
            refused.body.get("message").and_then(Value::as_str),
            Some(API_NOT_SUPPORTED_FOR_DOMAIN_VERSION_MESSAGE),
            "case {:?}: expected {API_NOT_SUPPORTED_FOR_DOMAIN_VERSION_MESSAGE:?}, got {:?}",
            call.label,
            refused.body
        );
    }
    // And the same calls against the domain created at the newer version are SERVED, so the
    // refusal above is about the version and not about the family being unimplemented. The
    // delete comes last, since it takes the profile the reads address away.
    for call in &calls {
        let suffix = call.path.replace("{profile}", &profile);
        let served = dz
            .call(
                call.method,
                &format!("/v2/domains/{v2}/project-profiles{suffix}"),
                call.body.clone(),
            )
            .await;
        assert!(
            (200..300).contains(&served.status),
            "case {:?}: expected the newer domain version to serve it, got {} {:?}",
            call.label,
            served.status,
            served.body
        );
    }
    // The delete really removed it: the read that answered a moment ago no longer resolves
    // the profile.
    let gone = dz
        .call(
            "GET",
            &format!("/v2/domains/{v2}/project-profiles/{profile}"),
            None,
        )
        .await;
    assert_eq!(
        (gone.status, gone.error_code.as_str()),
        (404, "ResourceNotFoundException"),
        "expected the deleted profile to be gone, got {} {:?}",
        gone.status,
        gone.body
    );
}

#[tokio::test]
async fn a_v2_domain_is_the_only_thing_the_version_gate_reads() {
    let dz = Emulator::new();
    // The gate is about the version the domain was CREATED at, so a domain created with the
    // version named explicitly at the older value is refused exactly like one that named
    // none at all.
    let explicit = dz
        .create_domain(json!({ "name": "explicit-v1", "domainVersion": "V1" }))
        .await;
    assert_eq!(
        explicit.status, 201,
        "creating the explicitly-V1 domain: expected 201, got {} {:?}",
        explicit.status, explicit.body
    );
    let explicit = explicit.s("id");
    dz.await_domain_status(&explicit, "AVAILABLE").await;

    let implicit = dz.available_domain("implicit-v1").await;
    for (label, domain) in [("domainVersion: V1", &explicit), ("no domainVersion", &implicit)] {
        let refused = dz
            .call(
                "GET",
                &format!("/v2/domains/{domain}/project-profiles"),
                None,
            )
            .await;
        assert_eq!(
            refused.body.get("message").and_then(Value::as_str),
            Some(API_NOT_SUPPORTED_FOR_DOMAIN_VERSION_MESSAGE),
            "case {label:?}: expected the domain-version refusal, got {} {:?}",
            refused.status,
            refused.body
        );
    }

    // And a domain created at the newer version serves the family however the request asked
    // for that version.
    let served = dz
        .create_domain(with_domain_version_v2(json!({ "name": "explicit-v2" })))
        .await;
    let served = served.s("id");
    dz.await_domain_status(&served, "AVAILABLE").await;
    let listed = dz
        .call("GET", &format!("/v2/domains/{served}/project-profiles"), None)
        .await;
    assert_eq!(
        listed.status, 200,
        "expected the newer domain version to serve the listing, got {} {:?}",
        listed.status, listed.body
    );
}
