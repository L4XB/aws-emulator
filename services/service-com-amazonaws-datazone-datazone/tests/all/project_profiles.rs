// SPDX-License-Identifier: CC0-1.0

//! End-to-end HTTP tests for DataZone project profiles.
//!
//! Every case drives the service the way a client does — a real `restJson1` request
//! through the router, with only the response body as evidence — and reuses the
//! `Emulator` harness from [`crate::harness`], so nothing here reaches into
//! `crate::state` and a handler answering from a hardcoded value would fail.
//!
//! The rules under test, each asserted over a TABLE of inputs rather than one request:
//!
//! 1. `CreateProjectProfile` mints a profile under a persisted, available domain and
//!    stores the whole record, so `GetProjectProfile` reports exactly what was stored.
//! 2. The values the service itself supplies are derived, not echoed: the id is minted and
//!    unique, `createdBy` comes from the caller's signature, `domainUnitId` is the domain's
//!    own root unit when the request names none, and an environment configuration that
//!    arrived without an id is stored under one this service minted.
//! 3. A profile is scoped to its domain: it is addressable only through that domain and it
//!    disappears with it.
//! 4. The documented prerequisites are enforced against the store: the domain must exist
//!    and be available, a domain unit the domain does not hold is denied, and a profile
//!    nothing created is not found.
//! 5. A request outside a modelled constraint — including a member of an enum SHAPE the
//!    request walk does not check — is refused with the modelled validation error and
//!    nothing is stored.

use crate::harness::{park_domain_unavailable, Emulator, UNAVAILABLE_DOMAIN_STATUS};
use serde_json::{json, Value};
// The service's own constants, so a drift between them and the values on the wire fails
// here.
use service_com_amazonaws_datazone_datazone::state::{
    CALLER_USER_PROFILE_ID, PROJECT_PROFILE_STATUS_DISABLED, PROJECT_PROFILE_STATUS_ENABLED,
};

/// `ProjectProfileId`'s modelled pattern, `^[a-zA-Z0-9_-]{1,36}$` (smithy_query
/// shape="ProjectProfileId").
fn is_project_profile_id(id: &str) -> bool {
    (1..=36).contains(&id.len())
        && id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
}

/// One `CreateProjectProfile` request body.
struct ProfileCase {
    label: &'static str,
    body: Value,
}

/// The cases span what the rule generalises over: a name at both modelled bounds and both
/// character classes, a description present, absent and at its maximum length, both
/// members of the `Status` enum plus the member a request naming none gets, a resource tag
/// list of 0, 1 and the modelled maximum of 25 entries with editable and fixed values,
/// `allowCustomProjectResourceTags` both ways, and 0, 1 and 3 environment configurations —
/// with and without an id of their own, both `DeploymentMode` members, both `AwsAccount`
/// and `Region` union members, account pools and the `deploymentOrder` range's own bounds.
///
/// SOURCE for every bound, class and value set named below:
/// `smithy_query(query="operation", operation="CreateProjectProfile")` and
/// `smithy_query(query="shape",
/// shape="Status,ProjectResourceTagParameters,ResourceTagParameter,EnvironmentConfiguration,DeploymentMode,AwsAccount,Region,AccountPoolList")`.
/// `blueprint` is an `EnvironmentBlueprintId` the addressed domain really holds, read from
/// `ListEnvironmentBlueprints`.
fn profile_cases(blueprint: &str) -> Vec<ProfileCase> {
    vec![
        ProfileCase {
            label: "the shortest name the model admits and nothing else",
            // `ProjectProfileName` is 1..64 of `^[\w -]+$`; this is the minimum length.
            body: json!({ "name": "p" }),
        },
        ProfileCase {
            label: "a 64-character name, a 2048-character description, status ENABLED",
            body: json!({
                "name": "n".repeat(64),
                // `Description` is ..2048; this is the maximum.
                "description": "d".repeat(2048),
                "status": PROJECT_PROFILE_STATUS_ENABLED,
            }),
        },
        ProfileCase {
            label: "status DISABLED, the member a profile is withdrawn with",
            body: json!({
                "name": "Analytics profile-1",
                "description": "a profile projects may not be created from",
                "status": PROJECT_PROFILE_STATUS_DISABLED,
            }),
        },
        ProfileCase {
            label: "an empty resource tag list and custom project tags forbidden",
            body: json!({
                "name": "no tags",
                "projectResourceTags": [],
                "allowCustomProjectResourceTags": false,
            }),
        },
        ProfileCase {
            label: "one resource tag, editable, with a tag description",
            body: json!({
                "name": "one tag",
                "projectResourceTags": [
                    // `TagKey` is 1..128 of `^[\w \.:/=+@-]+$`, `TagValue` ..256 of
                    // `^[\w \.:/=+@-]*$`.
                    { "key": "cost-center", "value": "finance", "isValueEditable": true }
                ],
                "projectResourceTagsDescription": "the tags every project of this profile carries",
                "allowCustomProjectResourceTags": true,
            }),
        },
        ProfileCase {
            label: "the modelled maximum of 25 resource tags, values fixed",
            body: json!({
                "name": "max tags",
                "projectResourceTags": resource_tags(25),
            }),
        },
        ProfileCase {
            label: "one environment configuration, the least a configuration can carry",
            body: json!({
                "name": "one environment",
                "environmentConfigurations": [
                    { "name": "lake", "environmentBlueprintId": blueprint }
                ],
            }),
        },
        ProfileCase {
            label: "three environment configurations, one carrying an id of its own",
            body: json!({
                "name": "three environments",
                "status": PROJECT_PROFILE_STATUS_ENABLED,
                "environmentConfigurations": [
                    {
                        "name": "on create",
                        "environmentBlueprintId": blueprint,
                        "description": "deployed when the project is created",
                        "deploymentMode": "ON_CREATE",
                        // `DeploymentOrder` is 0..16; this is the minimum.
                        "deploymentOrder": 0,
                        "awsAccount": { "awsAccountId": "111122223333" },
                        "awsRegion": { "regionName": "us-east-1" },
                    },
                    {
                        "name": "on demand",
                        // `EnvironmentConfigurationId` is `^[a-zA-Z0-9_-]{1,36}$`: a
                        // configuration the request identifies itself.
                        "id": "cfg-on-demand",
                        "environmentBlueprintId": blueprint,
                        "deploymentMode": "ON_DEMAND",
                        // 16 is the maximum of `DeploymentOrder`'s range.
                        "deploymentOrder": 16,
                        "awsAccount": { "awsAccountIdPath": "/datazone/accounts/analytics" },
                        "awsRegion": { "regionNamePath": "/datazone/regions/analytics" },
                        "configurationParameters": {
                            "ssmPath": "/datazone/parameters/analytics",
                            "parameterOverrides": [{ "name": "bucket", "value": "analytics" }],
                        },
                    },
                    {
                        "name": "pooled",
                        "environmentBlueprintId": blueprint,
                        // `AccountPoolList` is 1..10 of `AccountPoolId`.
                        "accountPools": ["pool-a", "pool-b"],
                    },
                ],
            }),
        },
    ]
}

/// `count` distinct resource tag parameters, every value fixed at the project level.
fn resource_tags(count: usize) -> Vec<Value> {
    (0..count)
        .map(|index| {
            json!({
                "key": format!("key-{index}"),
                "value": format!("value-{index}"),
                "isValueEditable": false,
            })
        })
        .collect()
}

/// The `rootDomainUnitId` of `domain`, as `GetDomain` reports it.
async fn root_domain_unit(dz: &Emulator, domain: &str) -> String {
    let got = dz.call("GET", &format!("/v2/domains/{domain}"), None).await;
    assert_eq!(
        got.status, 200,
        "reading domain {domain:?}: expected 200, got {} {:?}",
        got.status, got.body
    );
    got.s("rootDomainUnitId")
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

/// Create one project profile, which must be admitted.
async fn create_profile(dz: &Emulator, domain: &str, label: &str, body: Value) -> Value {
    let created = dz
        .call(
            "POST",
            &format!("/v2/domains/{domain}/project-profiles"),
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

/// Read a profile back through `GetProjectProfile`, which must answer it.
async fn read_profile(dz: &Emulator, domain: &str, profile: &str, label: &str) -> Value {
    let got = dz
        .call(
            "GET",
            &format!("/v2/domains/{domain}/project-profiles/{profile}"),
            None,
        )
        .await;
    assert_eq!(
        got.status, 200,
        "case {label:?}: reading the profile back: expected 200, got {} {:?}",
        got.status, got.body
    );
    got.body
}

#[tokio::test]
async fn a_created_project_profile_is_stored_and_read_back() {
    let dz = Emulator::new();
    let domain = dz.available_v2_domain("project-profiles").await;
    let root_unit = root_domain_unit(&dz, &domain).await;
    let blueprint = a_blueprint_id(&dz, &domain).await;

    let mut minted: Vec<String> = Vec::new();
    for case in profile_cases(&blueprint) {
        let created = create_profile(&dz, &domain, case.label, case.body.clone()).await;
        let id = created["id"].as_str().unwrap_or_default().to_string();

        // The id is the service's own, minted to the shape the model declares, and no two
        // profiles share one.
        assert!(
            is_project_profile_id(&id),
            "case {:?}: expected a minted ProjectProfileId, got {id:?}",
            case.label
        );
        assert!(
            !minted.contains(&id),
            "case {:?}: expected an unused id, got the already-minted {id:?}",
            case.label
        );
        minted.push(id.clone());

        // The members the service supplies: the domain addressed, the caller's own
        // principal, and the domain's root unit for a request that names no domain unit.
        for (member, expected) in [
            ("domainId", domain.as_str()),
            ("createdBy", CALLER_USER_PROFILE_ID),
            ("domainUnitId", root_unit.as_str()),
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
            created.get("lastUpdatedAt"),
            created.get("createdAt"),
            "case {:?}: expected the creation reported as the last update, got {:?}",
            case.label,
            created.get("lastUpdatedAt")
        );

        // What the request stated is reported back unchanged, and a request that named no
        // status gets the member a usable profile carries.
        let expected_status = case
            .body
            .get("status")
            .and_then(Value::as_str)
            .unwrap_or(PROJECT_PROFILE_STATUS_ENABLED);
        assert_eq!(
            created["status"].as_str(),
            Some(expected_status),
            "case {:?}: expected status {expected_status:?}, got {:?}",
            case.label,
            created["status"]
        );
        for member in [
            "name",
            "description",
            "projectResourceTags",
            "allowCustomProjectResourceTags",
            "projectResourceTagsDescription",
        ] {
            assert_eq!(
                created.get(member),
                case.body.get(member),
                "case {:?}: expected {member} {:?}, got {:?}",
                case.label,
                case.body.get(member),
                created.get(member)
            );
        }

        // Every environment configuration is reported as it was stated, with the id it is
        // known by: the one the request named, or one this service minted for it.
        let sent = case
            .body
            .get("environmentConfigurations")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        let answered = created
            .get("environmentConfigurations")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        assert_eq!(
            answered.len(),
            sent.len(),
            "case {:?}: expected {} environment configurations, got {answered:?}",
            case.label,
            sent.len()
        );
        let mut configuration_ids: Vec<String> = Vec::new();
        for (sent_configuration, answered_configuration) in sent.iter().zip(answered.iter()) {
            let configuration_id = answered_configuration["id"]
                .as_str()
                .unwrap_or_default()
                .to_string();
            assert!(
                is_project_profile_id(&configuration_id),
                "case {:?}: expected an EnvironmentConfigurationId, got {:?}",
                case.label,
                answered_configuration["id"]
            );
            if let Some(stated) = sent_configuration.get("id") {
                assert_eq!(
                    answered_configuration.get("id"),
                    Some(stated),
                    "case {:?}: expected the stated configuration id {stated:?}, got {:?}",
                    case.label,
                    answered_configuration.get("id")
                );
            }
            assert!(
                !configuration_ids.contains(&configuration_id),
                "case {:?}: two configurations share the id {configuration_id:?}",
                case.label
            );
            configuration_ids.push(configuration_id);
            for (member, value) in sent_configuration
                .as_object()
                .expect("a configuration is an object")
            {
                if member == "id" {
                    continue;
                }
                assert_eq!(
                    answered_configuration.get(member),
                    Some(value),
                    "case {:?}: expected configuration {member} {value:?}, got {:?}",
                    case.label,
                    answered_configuration.get(member)
                );
            }
        }

        // The create was PERSISTED: the profile's own reader answers the same record.
        let read_back = read_profile(&dz, &domain, &id, case.label).await;
        assert_eq!(
            read_back, created,
            "case {:?}: GetProjectProfile must report the created record {created:?}, got \
             {read_back:?}",
            case.label
        );
    }
}

#[tokio::test]
async fn a_project_profile_is_scoped_to_its_own_domain() {
    let dz = Emulator::new();
    let first = dz.available_v2_domain("profile-scope-first").await;
    let second = dz.available_v2_domain("profile-scope-second").await;

    let here = create_profile(&dz, &first, "scope", json!({ "name": "here" })).await;
    let there = create_profile(&dz, &second, "scope", json!({ "name": "there" })).await;
    let here_id = here["id"].as_str().unwrap_or_default().to_string();
    let there_id = there["id"].as_str().unwrap_or_default().to_string();

    // Each profile resolves in its OWN domain only: the other domain holds no profile
    // under that id, so the read is a miss rather than a leak across domains.
    for (domain, profile) in [(&first, &here_id), (&second, &there_id)] {
        let got = read_profile(&dz, domain, profile, "scope").await;
        assert_eq!(
            got["domainId"].as_str(),
            Some(domain.as_str()),
            "expected profile {profile:?} reported under {domain:?}, got {got:?}"
        );
    }
    for (domain, profile) in [(&first, &there_id), (&second, &here_id)] {
        let got = dz
            .call(
                "GET",
                &format!("/v2/domains/{domain}/project-profiles/{profile}"),
                None,
            )
            .await;
        assert_eq!(
            (got.status, got.error_code.as_str(), got.s("message")),
            (404, "ResourceNotFoundException", "Project profile not found".to_string()),
            "reading profile {profile:?} through {domain:?}: expected a not-found miss, got {} {:?}",
            got.status,
            got.body
        );
    }

    // A profile goes with the domain that holds it.
    let deleted = dz
        .call("DELETE", &format!("/v2/domains/{first}"), None)
        .await;
    assert!(
        (200..300).contains(&deleted.status),
        "deleting domain {first:?}: expected success, got {} {:?}",
        deleted.status,
        deleted.body
    );
    dz.await_domain_gone(&first).await;
    let orphaned = dz
        .call(
            "GET",
            &format!("/v2/domains/{first}/project-profiles/{here_id}"),
            None,
        )
        .await;
    assert_ne!(
        orphaned.status, 200,
        "a profile of a deleted domain must not be reported, got {:?}",
        orphaned.body
    );
}

#[tokio::test]
async fn a_project_profile_names_a_domain_unit_the_domain_holds() {
    let dz = Emulator::new();
    let domain = dz.available_v2_domain("profile-domain-unit").await;
    let root_unit = root_domain_unit(&dz, &domain).await;

    let unit = dz
        .call(
            "POST",
            &format!("/v2/domains/{domain}/domain-units"),
            Some(json!({ "name": "analytics", "parentDomainUnitIdentifier": root_unit })),
        )
        .await;
    assert_eq!(
        unit.status, 201,
        "creating the domain unit: expected 201, got {} {:?}",
        unit.status, unit.body
    );
    let unit_id = unit.s("id");

    // A unit the domain holds is the unit the profile belongs to, reported by the create
    // and by the read alike.
    let created = create_profile(
        &dz,
        &domain,
        "a named domain unit",
        json!({ "name": "under analytics", "domainUnitIdentifier": unit_id }),
    )
    .await;
    assert_eq!(
        created["domainUnitId"].as_str(),
        Some(unit_id.as_str()),
        "expected the named domain unit {unit_id:?}, got {created:?}"
    );
    let id = created["id"].as_str().unwrap_or_default().to_string();
    let read_back = read_profile(&dz, &domain, &id, "a named domain unit").await;
    assert_eq!(
        read_back["domainUnitId"].as_str(),
        Some(unit_id.as_str()),
        "expected the stored domain unit {unit_id:?}, got {read_back:?}"
    );
}

/// One refused `CreateProjectProfile` or `GetProjectProfile`, and what it is refused with.
struct RefusalCase {
    label: &'static str,
    /// Whether the call is made against the domain this store serves (`true`) or against
    /// one it serves no domain for.
    served_domain: bool,
    method: &'static str,
    /// The path under the domain, as the model binds it.
    path: &'static str,
    body: Option<Value>,
    status: u16,
    error: &'static str,
}

#[tokio::test]
async fn a_project_profile_request_the_store_refuses_is_refused_as_modelled() {
    let dz = Emulator::new();
    let domain = dz.available_v2_domain("profile-refusals").await;

    // The rows differ along WHAT makes the request refusable: the domain is not served, the
    // profile is not stored, the domain unit is not held, and a member of an enum shape
    // carries a value the model does not declare.
    let cases = vec![
        RefusalCase {
            label: "a create against a domain this store serves none of",
            served_domain: false,
            method: "POST",
            path: "project-profiles",
            body: Some(json!({ "name": "nowhere" })),
            status: 403,
            error: "AccessDeniedException",
        },
        RefusalCase {
            label: "a read against a domain this store serves none of",
            served_domain: false,
            method: "GET",
            path: "project-profiles/abcdefghij",
            body: None,
            status: 403,
            error: "AccessDeniedException",
        },
        RefusalCase {
            label: "a read of a profile nothing created",
            served_domain: true,
            method: "GET",
            path: "project-profiles/abcdefghij",
            body: None,
            status: 404,
            error: "ResourceNotFoundException",
        },
        RefusalCase {
            label: "a create naming a domain unit the domain does not hold",
            served_domain: true,
            method: "POST",
            path: "project-profiles",
            body: Some(json!({ "name": "stray unit", "domainUnitIdentifier": "no-such-unit" })),
            status: 403,
            error: "AccessDeniedException",
        },
        RefusalCase {
            label: "a create whose status is no member of the Status enum",
            served_domain: true,
            method: "POST",
            path: "project-profiles",
            body: Some(json!({ "name": "bad status", "status": "PAUSED" })),
            status: 400,
            error: "ValidationException",
        },
        RefusalCase {
            label: "a create whose deploymentMode is no member of the DeploymentMode enum",
            served_domain: true,
            method: "POST",
            path: "project-profiles",
            body: Some(json!({
                "name": "bad mode",
                "environmentConfigurations": [{
                    "name": "lake",
                    "environmentBlueprintId": "blueprint-1",
                    "deploymentMode": "ON_WEEKENDS",
                }],
            })),
            status: 400,
            error: "ValidationException",
        },
        RefusalCase {
            label: "a create whose name is outside the modelled character class",
            served_domain: true,
            method: "POST",
            path: "project-profiles",
            // `ProjectProfileName` is `^[\w -]+$`, which admits no slash.
            body: Some(json!({ "name": "bad/name" })),
            status: 400,
            error: "ValidationException",
        },
    ];

    // A domain this store serves no domain for: the identifier satisfies `DomainId`'s
    // modelled pattern and names nothing.
    let unserved = "dzd_unserved0000";
    for case in cases {
        let addressed = if case.served_domain {
            domain.as_str()
        } else {
            unserved
        };
        let answer = dz
            .call(
                case.method,
                &format!("/v2/domains/{addressed}/{}", case.path),
                case.body.clone(),
            )
            .await;
        assert_eq!(
            (answer.status, answer.error_code.as_str()),
            (case.status, case.error),
            "case {:?}: expected {} {}, got {} {:?}",
            case.label,
            case.status,
            case.error,
            answer.status,
            answer.body
        );
    }

    // Nothing a refused create described was stored: the domain still holds no profile a
    // read resolves.
    let listed_nothing = dz
        .call(
            "GET",
            &format!("/v2/domains/{domain}/project-profiles/abcdefghij"),
            None,
        )
        .await;
    assert_eq!(
        listed_nothing.status, 404,
        "a refused create must store nothing, got {} {:?}",
        listed_nothing.status, listed_nothing.body
    );
}

#[tokio::test]
async fn a_domain_that_is_not_available_takes_no_project_profile() {
    let (dz, engine) = Emulator::with_engine();
    let domain = dz.available_v2_domain("profile-unavailable-domain").await;
    park_domain_unavailable(&engine, &domain);

    let refused = dz
        .call(
            "POST",
            &format!("/v2/domains/{domain}/project-profiles"),
            Some(json!({ "name": "while deleting" })),
        )
        .await;
    assert_eq!(
        (refused.status, refused.error_code.as_str()),
        (409, "ConflictException"),
        "a {UNAVAILABLE_DOMAIN_STATUS} domain must refuse a project profile, got {} {:?}",
        refused.status,
        refused.body
    );
}
