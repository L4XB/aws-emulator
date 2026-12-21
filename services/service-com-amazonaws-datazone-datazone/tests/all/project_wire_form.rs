// SPDX-License-Identifier: CC0-1.0

//! What a DataZone PROJECT response carries on the wire, and what a project's identity and
//! membership follow from.
//!
//! Every case drives the service the way a client does — a real `restJson1` request through
//! the router — and uses only the response body as evidence, so a handler that answered from
//! a hardcoded value instead of from the store would fail these tests.
//!
//! The rules under test, each asserted over a TABLE of inputs rather than one request:
//!
//! 1. A timestamp member whose model declares `@timestampFormat("date-time")` is written to
//!    this service's restJson1 wire as an RFC 3339 date-time STRING, never as the
//!    epoch-seconds number the protocol defaults to — and the catalog the correction is
//!    applied over is exactly the set of such members, re-derived here from the model file.
//! 2. A project is assigned to a domain UNIT: the one the create names, or the domain's root
//!    unit when the create names none, and every answer that reports the project reports it.
//!    A read of one also reports the KIND of project it is under `projectType`: `CLOSED` for
//!    a project created from a project profile, and the version of its domain for one
//!    created without.
//! 3. A RENAME must not collide: an `UpdateProject` that would give a project a name another
//!    project of the same domain already holds is refused with `ConflictException` (409),
//!    naming the project that holds it, and nothing is written.
//! 4. The user that CREATES a project holds the owner designation in it from the instant the
//!    project exists, and a listing reports every member by the id of the user profile its
//!    domain holds for the principal the membership names.

use crate::harness::{Answer, Emulator};
use serde_json::{json, Value};
use std::collections::BTreeSet;

use service_com_amazonaws_datazone_datazone::state::{
    CALLER_USER_PROFILE_ID, DESIGNATION_PROJECT_OWNER,
};

/// The shipped Smithy model, so the catalog of date-time members the service names is
/// checked against the model itself rather than against a list copied by hand.
const MODEL: &str = include_str!("../../smithy-model/com-amazonaws-datazone-datazone.json");

/// Every timestamp member this model declares, as `(member id, the format it declares or
/// None)` — derived from the model file itself. A member may declare the format itself;
/// otherwise it inherits whatever its target timestamp shape declares.
fn modelled_timestamp_members() -> Vec<(String, Option<String>)> {
    let model: Value = serde_json::from_str(MODEL).expect("the crate's Smithy model parses");
    let shapes = model["shapes"]
        .as_object()
        .expect("the model declares shapes")
        .clone();
    let mut members = Vec::new();
    for (shape_id, shape) in &shapes {
        let Some(declared) = shape.get("members").and_then(Value::as_object) else {
            continue;
        };
        for (member, definition) in declared {
            let target = definition["target"].as_str().unwrap_or_default();
            let targets_timestamp = target == "smithy.api#Timestamp"
                || shapes
                    .get(target)
                    .is_some_and(|target| target["type"] == "timestamp");
            if !targets_timestamp {
                continue;
            }
            let format = definition
                .get("traits")
                .and_then(|traits| traits.get("smithy.api#timestampFormat"))
                .or_else(|| {
                    shapes
                        .get(target)
                        .and_then(|target| target.get("traits"))
                        .and_then(|traits| traits.get("smithy.api#timestampFormat"))
                })
                .and_then(Value::as_str)
                .map(str::to_string);
            members.push((format!("{shape_id}${member}"), format));
        }
    }
    members
}

/// The service names EXACTLY the members its model declares `@timestampFormat("date-time")`
/// on — the catalog the shared protocol correction is applied over — and names none of the
/// timestamp members the model leaves on the protocol's own form. Derived from the model
/// file, so a model that gains or loses such a member fails this rather than silently going
/// onto the wire in the wrong form.
#[test]
fn the_service_names_exactly_the_date_time_members_its_model_declares() {
    let members = modelled_timestamp_members();
    let named: BTreeSet<&str> =
        service_com_amazonaws_datazone_datazone::ops::types::date_time_wire::DATE_TIME_MEMBERS
            .iter()
            .copied()
            .collect();

    let declared_date_time: BTreeSet<&str> = members
        .iter()
        .filter(|(_, format)| format.as_deref() == Some("date-time"))
        .map(|(id, _)| id.as_str())
        .collect();
    let missing: Vec<&&str> = declared_date_time.difference(&named).collect();
    let extra: Vec<&&str> = named.difference(&declared_date_time).collect();
    assert!(
        missing.is_empty() && extra.is_empty(),
        "case \"date-time members\": the service must name exactly the members the model \
         declares date-time on; it does not name {missing:?} and names {extra:?} that the \
         model does not"
    );

    // This model declares both forms, so the catalog has to be selective: every other
    // timestamp member keeps the protocol's own epoch-seconds form.
    let other_form: BTreeSet<&str> = members
        .iter()
        .filter(|(_, format)| format.as_deref() != Some("date-time"))
        .map(|(id, _)| id.as_str())
        .collect();
    assert!(
        !other_form.is_empty(),
        "case \"other members\": this model declares timestamp members with no date-time \
         format too, so the catalog must be selective"
    );
    let overlap: Vec<&&str> = other_form.intersection(&named).collect();
    assert!(
        overlap.is_empty(),
        "case \"other members\": a member the model does not declare date-time on must not \
         be named by the service, found {overlap:?}"
    );
}

/// Seconds since the Unix epoch, now — the window a reported instant has to fall in.
fn unix_seconds() -> i64 {
    i64::try_from(
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .expect("the host clock is at or after the Unix epoch")
            .as_secs(),
    )
    .expect("the epoch second fits an i64")
}

/// The epoch second the date-time STRING `member` of `body` names, failing with the case
/// when the member is absent or is not a date-time string — a JSON number here is the exact
/// defect this pins, and a reader that accepted either form would not see it.
fn date_time_seconds(case: &str, body: &Value, member: &str) -> i64 {
    let value = body
        .get(member)
        .unwrap_or_else(|| panic!("case {case:?}: expected a {member} member, got {body}"));
    let text = value.as_str().unwrap_or_else(|| {
        panic!("case {case:?}: {member} is a date-time string on the wire, got {value}")
    });
    ::aws_smithy_types::DateTime::from_str(
        text,
        ::aws_smithy_types::date_time::Format::DateTime,
    )
    .unwrap_or_else(|error| panic!("case {case:?}: {member} {text:?} must parse: {error}"))
    .secs()
}

/// Create a project in `domain` and answer the whole answer.
async fn create_project(dz: &Emulator, domain: &str, body: Value) -> Answer {
    dz.call("POST", &format!("/v2/domains/{domain}/projects"), Some(body))
        .await
}

/// `UpdateProject` with `body` on one project.
async fn update_project(dz: &Emulator, domain: &str, project: &str, body: Value) -> Answer {
    dz.call(
        "PATCH",
        &format!("/v2/domains/{domain}/projects/{project}"),
        Some(body),
    )
    .await
}

/// `GetProject`.
async fn get_project(dz: &Emulator, domain: &str, project: &str) -> Answer {
    dz.call(
        "GET",
        &format!("/v2/domains/{domain}/projects/{project}"),
        None,
    )
    .await
}

/// The `ListProjects` summary of one project.
async fn project_summary(dz: &Emulator, domain: &str, project: &str) -> Value {
    let listed = dz
        .call("GET", &format!("/v2/domains/{domain}/projects"), None)
        .await;
    assert_eq!(
        listed.status, 200,
        "expected 200 from ListProjects, got {} {:?}",
        listed.status, listed.body
    );
    listed
        .body
        .get("items")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .find(|item| item.get("id").and_then(Value::as_str) == Some(project))
        .cloned()
        .unwrap_or_else(|| panic!("ListProjects must report project {project:?}: {:?}", listed.body))
}

/// The members `ListProjectMemberships` reports, as `(kind, identifier, designation)` in the
/// order the answer lists them.
fn reported_members(answer: &Answer) -> Vec<(String, String, String)> {
    answer
        .body
        .get("members")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default()
        .iter()
        .map(|member| {
            let details = member.get("memberDetails");
            let (kind, identifier) = match details.and_then(|d| d.get("user")) {
                Some(user) => ("user", user.get("userId")),
                None => (
                    "group",
                    details
                        .and_then(|d| d.get("group"))
                        .and_then(|g| g.get("groupId")),
                ),
            };
            (
                kind.to_string(),
                identifier
                    .and_then(Value::as_str)
                    .unwrap_or("<absent>")
                    .to_string(),
                member
                    .get("designation")
                    .and_then(Value::as_str)
                    .unwrap_or("<absent>")
                    .to_string(),
            )
        })
        .collect()
}

/// RULE 1, over every answer that reports a project: `createdAt` and `lastUpdatedAt` (and a
/// summary's `updatedAt`) are RFC 3339 date-time STRINGS naming the instant the project was
/// created or last changed at. The rows differ along the call that answers them — the
/// create, the read, the update and the listing's summary — and along whether the project
/// has been changed since it was created.
#[tokio::test]
async fn every_project_instant_is_reported_as_a_date_time_string() {
    let dz = Emulator::new();
    let domain = dz.available_domain("project-instants").await;
    let before = unix_seconds();

    let created = create_project(&dz, &domain, json!({ "name": "instants" })).await;
    assert_eq!(
        created.status, 201,
        "expected 201 from CreateProject, got {} {:?}",
        created.status, created.body
    );
    let id = created.s("id");
    let read = get_project(&dz, &domain, &id).await;
    let updated = update_project(&dz, &domain, &id, json!({ "description": "changed" })).await;
    let summary = project_summary(&dz, &domain, &id).await;
    let after = unix_seconds();

    let rows: Vec<(&str, Value, &[&str])> = vec![
        (
            "CreateProject",
            created.body.clone(),
            &["createdAt", "lastUpdatedAt"],
        ),
        ("GetProject", read.body.clone(), &["createdAt", "lastUpdatedAt"]),
        (
            "UpdateProject",
            updated.body.clone(),
            &["createdAt", "lastUpdatedAt"],
        ),
        // `ProjectSummary` names the same instants `createdAt`/`updatedAt`
        // (smithy_query query="shape" shape="ProjectSummary").
        ("ListProjects", summary, &["createdAt", "updatedAt"]),
    ];
    for (case, body, members) in rows {
        for member in members {
            let seconds = date_time_seconds(case, &body, member);
            assert!(
                (before..=after).contains(&seconds),
                "case {case:?}: {member} must name an instant inside the window \
                 [{before}, {after}], got {seconds}"
            );
        }
        // An instant is reported at whole-second resolution, so the text carries no
        // fractional group and closes with the UTC designator.
        for member in members {
            let text = body
                .get(member)
                .and_then(Value::as_str)
                .unwrap_or("<absent>")
                .to_string();
            assert!(
                text.ends_with('Z') && !text.contains('.'),
                "case {case:?}: {member} must be a whole-second UTC date-time, got {text:?}"
            );
        }
    }
}

/// RULE 2: a project hangs under a domain UNIT — the one the create names, or the domain's
/// root unit when the create names none — and every answer that reports the project reports
/// it; a read of a project created without a project profile also reports its type, which is
/// then the version of its domain ([`a_read_reports_the_kind_of_project_it_is`] spans the
/// whole of that rule). The rows differ along whether the create names a unit and along the
/// domain's own version.
#[tokio::test]
async fn a_project_reports_the_domain_unit_it_hangs_under_and_its_type() {
    let dz = Emulator::new();
    // `DomainVersion` is V1 | V2 (smithy_query query="shape" shape="DomainVersion"); a
    // create that names none gets V1.
    for (case, requested_version, expected_version) in [
        ("a domain at the default version", None, "V1"),
        ("a domain created at V1", Some("V1"), "V1"),
        ("a domain created at V2", Some("V2"), "V2"),
    ] {
        let mut body = json!({ "name": format!("unit-domain-{expected_version}-{}", case.len()) });
        if let Some(version) = requested_version {
            body["domainVersion"] = json!(version);
        }
        let domain_answer = dz.create_domain(body).await;
        assert_eq!(
            domain_answer.status, 201,
            "case {case:?}: expected 201 from CreateDomain, got {} {:?}",
            domain_answer.status, domain_answer.body
        );
        let domain = domain_answer.s("id");
        dz.await_domain_status(&domain, "AVAILABLE").await;
        let root_unit = domain_answer.s("rootDomainUnitId");

        // A child unit of the root, so a create that NAMES a unit names one the domain
        // really holds.
        let child = dz
            .call(
                "POST",
                &format!("/v2/domains/{domain}/domain-units"),
                Some(json!({ "name": "child-unit", "parentDomainUnitIdentifier": root_unit })),
            )
            .await;
        assert_eq!(
            child.status, 201,
            "case {case:?}: expected 201 from CreateDomainUnit, got {} {:?}",
            child.status, child.body
        );
        let child_unit = child.s("id");

        for (row, request, expected_unit) in [
            ("no domain unit named", json!({ "name": "root project" }), &root_unit),
            (
                "a domain unit named",
                json!({ "name": "child project", "domainUnitId": child_unit }),
                &child_unit,
            ),
        ] {
            let created = create_project(&dz, &domain, request).await;
            assert_eq!(
                created.status, 201,
                "case {case:?}/{row:?}: expected 201 from CreateProject, got {} {:?}",
                created.status, created.body
            );
            let id = created.s("id");
            assert_eq!(
                created.s("domainUnitId"),
                *expected_unit,
                "case {case:?}/{row:?}: CreateProject must report the project's domain unit"
            );

            let read = get_project(&dz, &domain, &id).await;
            assert_eq!(
                read.s("domainUnitId"),
                *expected_unit,
                "case {case:?}/{row:?}: GetProject must report the project's domain unit"
            );
            // The project's TYPE: these projects name no project profile, so the kind of
            // project each is follows the version of the domain it lives in.
            assert_eq!(
                read.s("projectType"),
                expected_version,
                "case {case:?}/{row:?}: GetProject must report the project's type, got {:?}",
                read.body
            );

            let patched = update_project(&dz, &domain, &id, json!({ "description": "moved" })).await;
            assert_eq!(
                patched.s("domainUnitId"),
                *expected_unit,
                "case {case:?}/{row:?}: UpdateProject must report the project's domain unit"
            );
            assert_eq!(
                project_summary(&dz, &domain, &id)
                    .await
                    .get("domainUnitId")
                    .and_then(Value::as_str),
                Some(expected_unit.as_str()),
                "case {case:?}/{row:?}: ListProjects must report the project's domain unit"
            );

            // An update that MOVES the project reports the unit it was moved to.
            let moved = update_project(&dz, &domain, &id, json!({ "domainUnitId": root_unit })).await;
            assert_eq!(
                moved.s("domainUnitId"),
                root_unit,
                "case {case:?}/{row:?}: UpdateProject must report the unit it moved the \
                 project to"
            );
        }
    }
}

/// RULE 2b: the type a read reports for a project is the KIND of project it is — `CLOSED`
/// for a project created FROM a project profile, and the version of the domain it lives in
/// for one created without. The rows differ along both axes the rule spans: the domain's own
/// version, and whether the create named a project profile (which only the domain version
/// that serves the project-profile API family can do).
#[tokio::test]
async fn a_read_reports_the_kind_of_project_it_is() {
    // The `projectType` of a profile-backed project, read from the service's own constant so
    // a drift between it and the value on the wire fails here.
    const CLOSED: &str = service_com_amazonaws_datazone_datazone::state::PROJECT_TYPE_CLOSED;

    let dz = Emulator::new();
    // `DomainVersion` is V1 | V2 (smithy_query query="shape" shape="DomainVersion"); a create
    // that names none gets V1.
    for (case, requested_version, expected_version) in [
        ("a domain at the default version", None, "V1"),
        ("a domain created at V1", Some("V1"), "V1"),
        ("a domain created at V2", Some("V2"), "V2"),
    ] {
        let mut body = json!({ "name": format!("kind-domain-{expected_version}-{}", case.len()) });
        if let Some(version) = requested_version {
            body["domainVersion"] = json!(version);
        }
        let created_domain = dz.create_domain(body).await;
        assert_eq!(
            created_domain.status, 201,
            "case {case:?}: expected 201 from CreateDomain, got {} {:?}",
            created_domain.status, created_domain.body
        );
        let domain = created_domain.s("id");
        dz.await_domain_status(&domain, "AVAILABLE").await;

        // One project profile of this domain, so a row can create a project FROM one — in
        // the domain version that serves the project-profile API family at all: a create in
        // the older one is refused as an API that version does not serve, so there is no
        // profile-backed project to read there.
        let profile = dz
            .call(
                "POST",
                &format!("/v2/domains/{domain}/project-profiles"),
                Some(json!({ "name": "the kind profile" })),
            )
            .await;
        let mut rows = vec![(
            "created without a project profile",
            json!({ "name": "profileless project" }),
            expected_version,
        )];
        if expected_version == "V2" {
            assert_eq!(
                profile.status, 201,
                "case {case:?}: expected 201 from CreateProjectProfile, got {} {:?}",
                profile.status, profile.body
            );
            rows.push((
                "created from a project profile",
                json!({ "name": "profiled project", "projectProfileId": profile.s("id") }),
                CLOSED,
            ));
        } else {
            assert_eq!(
                profile.status, 400,
                "case {case:?}: a project profile is not served at this domain version, got {} \
                 {:?}",
                profile.status,
                profile.body
            );
        }

        for (row, request, expected_type) in rows {
            let created = create_project(&dz, &domain, request).await;
            assert_eq!(
                created.status, 201,
                "case {case:?}/{row:?}: expected 201 from CreateProject, got {} {:?}",
                created.status, created.body
            );
            let read = get_project(&dz, &domain, &created.s("id")).await;
            assert_eq!(
                (read.status, read.s("projectType")),
                (200, expected_type.to_string()),
                "case {case:?}/{row:?}: expected projectType {expected_type:?}, got {} {:?}",
                read.status,
                read.body
            );
        }
    }
}

/// RULE 3: renaming a project onto a name another project of the same domain already holds
/// is a 409 `ConflictException` naming the project that holds it, and changes nothing. The
/// rows differ along the name's shape and along which of the two projects is renamed; a
/// rename to the project's OWN name, and one onto a name held in ANOTHER domain, are
/// applied.
#[tokio::test]
async fn renaming_a_project_onto_another_projects_name_is_a_conflict() {
    let dz = Emulator::new();
    let domain = dz.available_domain("rename-conflict").await;
    let elsewhere = dz.available_domain("rename-conflict-elsewhere").await;

    // The rows differ along what the rule generalises over: the shape and the length of the
    // name that collides.
    for (case, held, renamed) in [
        ("a short name", "p", "other"),
        ("a name with spaces", "the first project", "the second project"),
        ("underscores and digits", "Project_2 name", "Project_3 name"),
        ("a name at the modelled maximum", &"a".repeat(64), &"b".repeat(64)),
    ] {
        let holder = create_project(&dz, &domain, json!({ "name": held })).await;
        assert_eq!(
            holder.status, 201,
            "case {case:?}: expected 201 for the project that holds the name, got {} {:?}",
            holder.status, holder.body
        );
        let holder_id = holder.s("id");
        let mover = create_project(&dz, &domain, json!({ "name": renamed })).await;
        assert_eq!(
            mover.status, 201,
            "case {case:?}: expected 201 for the project being renamed, got {} {:?}",
            mover.status, mover.body
        );
        let mover_id = mover.s("id");

        // The collision, in both directions: either project renamed onto the other's name
        // is refused, naming the project that holds it.
        for (from, onto, holds) in [
            (&mover_id, held, &holder_id),
            (&holder_id, renamed, &mover_id),
        ] {
            let refused = update_project(&dz, &domain, from, json!({ "name": onto })).await;
            assert_eq!(
                (refused.status, refused.error_code.as_str()),
                (409, "ConflictException"),
                "case {case:?}: renaming {from} onto {onto:?} must conflict, got {} {:?}",
                refused.status,
                refused.body
            );
            assert_eq!(
                refused.s("message"),
                format!("Conflict with project {holds}"),
                "case {case:?}: the refusal must name the project that holds the name"
            );
            assert_eq!(
                refused.h("x-amzn-errortype"),
                "ConflictException",
                "case {case:?}: the refusal must name its error shape in the header"
            );
        }
        // Nothing was written by either refusal: both projects keep their names.
        assert_eq!(
            get_project(&dz, &domain, &holder_id).await.s("name"),
            held,
            "case {case:?}: a refused rename must leave the holder's name alone"
        );
        assert_eq!(
            get_project(&dz, &domain, &mover_id).await.s("name"),
            renamed,
            "case {case:?}: a refused rename must leave the renamed project's name alone"
        );

        // A rename to the name the project ALREADY holds is not a collision with itself.
        let same = update_project(&dz, &domain, &mover_id, json!({ "name": renamed })).await;
        assert_eq!(
            same.status, 200,
            "case {case:?}: renaming a project to its own name must be applied, got {} {:?}",
            same.status, same.body
        );

        // A name is unique inside ONE domain: another domain's project may hold it.
        let other_domain = create_project(&dz, &elsewhere, json!({ "name": held })).await;
        assert_eq!(
            other_domain.status, 201,
            "case {case:?}: a name held in another domain must be free here, got {} {:?}",
            other_domain.status, other_domain.body
        );
        let applied = update_project(
            &dz,
            &elsewhere,
            &other_domain.s("id"),
            json!({ "name": renamed }),
        )
        .await;
        assert_eq!(
            applied.status, 200,
            "case {case:?}: a rename onto a name held in another domain must be applied, \
             got {} {:?}",
            applied.status, applied.body
        );
    }

    // A rename of a project the domain does not hold is a miss, not a collision.
    let absent = update_project(&dz, &domain, "nosuchproject", json!({ "name": "p" })).await;
    assert_eq!(
        (absent.status, absent.error_code.as_str()),
        (404, "ResourceNotFoundException"),
        "renaming a project that does not exist must be a miss, got {} {:?}",
        absent.status,
        absent.body
    );
}

/// RULE 4: the creator of a project holds the owner designation in it from the instant the
/// project exists, and every member is reported by the id of the user profile its domain
/// holds for the principal the membership names. The rows differ along what the create
/// carries — no assignment, assignments naming other principals, and an assignment naming the
/// creator itself — and along how a membership names its user: by a profile id, by the IAM
/// ARN the profile is for, and by a principal the domain holds no profile for.
#[tokio::test]
async fn the_creator_holds_the_owner_membership_and_members_are_reported_by_profile() {
    let dz = Emulator::new();
    let domain = dz.available_domain("creator-membership").await;
    let creator = (
        "user".to_string(),
        CALLER_USER_PROFILE_ID.to_string(),
        DESIGNATION_PROJECT_OWNER.to_string(),
    );

    for (case, request, expected) in [
        ("no assignment", json!({ "name": "owned project" }), vec![]),
        (
            "two assignments",
            json!({
                "name": "assigned project",
                "membershipAssignments": [
                    { "member": { "userIdentifier": "u-one" }, "designation": "PROJECT_CONTRIBUTOR" },
                    { "member": { "userIdentifier": "u-two" }, "designation": "PROJECT_CATALOG_VIEWER" },
                ],
            }),
            vec![
                ("u-one", "PROJECT_CONTRIBUTOR"),
                ("u-two", "PROJECT_CATALOG_VIEWER"),
            ],
        ),
        (
            "an assignment naming the creator",
            json!({
                "name": "self assigned project",
                "membershipAssignments": [
                    { "member": { "userIdentifier": CALLER_USER_PROFILE_ID }, "designation": "PROJECT_CONTRIBUTOR" },
                ],
            }),
            vec![],
        ),
    ] {
        let created = create_project(&dz, &domain, request).await;
        assert_eq!(
            created.status, 201,
            "case {case:?}: expected 201 from CreateProject, got {} {:?}",
            created.status, created.body
        );
        let id = created.s("id");
        let listed = dz
            .call(
                "GET",
                &format!("/v2/domains/{domain}/projects/{id}/memberships"),
                None,
            )
            .await;
        assert_eq!(
            listed.status, 200,
            "case {case:?}: expected 200 from ListProjectMemberships, got {} {:?}",
            listed.status, listed.body
        );
        let reported = reported_members(&listed);
        // The creator's membership is the project's FIRST, whatever the create assigned —
        // except where an assignment re-designated the creator itself, which replaces the
        // designation and keeps the place.
        let creator_designation = if case == "an assignment naming the creator" {
            "PROJECT_CONTRIBUTOR".to_string()
        } else {
            creator.2.clone()
        };
        assert_eq!(
            reported.first(),
            Some(&(creator.0.clone(), creator.1.clone(), creator_designation)),
            "case {case:?}: the creator's membership must be the project's first, got \
             {reported:?}"
        );
        let rest: Vec<(String, String, String)> = reported.into_iter().skip(1).collect();
        let want: Vec<(String, String, String)> = expected
            .iter()
            .map(|(user, designation)| {
                (
                    "user".to_string(),
                    (*user).to_string(),
                    (*designation).to_string(),
                )
            })
            .collect();
        assert_eq!(
            rest, want,
            "case {case:?}: the assigned memberships must follow the creator's, in the \
             order they were assigned"
        );
    }

    // A member added by the IAM ARN the domain holds a profile for is reported by that
    // profile's id; one added by a principal the domain holds no profile for is reported by
    // the identifier as given.
    let profile = dz
        .call(
            "POST",
            &format!("/v2/domains/{domain}/user-profiles"),
            Some(json!({ "userIdentifier": "arn:aws:iam::123456789012:user/dana" })),
        )
        .await;
    assert_eq!(
        profile.status, 201,
        "expected 201 from CreateUserProfile, got {} {:?}",
        profile.status, profile.body
    );
    let profile_id = profile.s("id");
    let project = create_project(&dz, &domain, json!({ "name": "resolved members" })).await;
    let project_id = project.s("id");
    for (case, identifier, expected) in [
        (
            "by the IAM ARN the profile is for",
            "arn:aws:iam::123456789012:user/dana".to_string(),
            profile_id.clone(),
        ),
        (
            "by the profile's own id",
            profile_id.clone(),
            profile_id.clone(),
        ),
        (
            "by a principal the domain holds no profile for",
            "u-no-profile".to_string(),
            "u-no-profile".to_string(),
        ),
    ] {
        let added = dz
            .call(
                "POST",
                &format!("/v2/domains/{domain}/projects/{project_id}/createMembership"),
                Some(json!({
                    "member": { "userIdentifier": identifier },
                    "designation": "PROJECT_CONTRIBUTOR",
                })),
            )
            .await;
        assert_eq!(
            added.status, 201,
            "case {case:?}: expected 201 from CreateProjectMembership, got {} {:?}",
            added.status, added.body
        );
        let listed = dz
            .call(
                "GET",
                &format!("/v2/domains/{domain}/projects/{project_id}/memberships"),
                None,
            )
            .await;
        let reported = reported_members(&listed);
        assert!(
            reported.contains(&(
                "user".to_string(),
                expected.clone(),
                "PROJECT_CONTRIBUTOR".to_string()
            )),
            "case {case:?}: expected the member to be reported as {expected:?}, got \
             {reported:?}"
        );
    }
}
