// SPDX-License-Identifier: CC0-1.0

//! The PROJECT a catalogue read is scoped to, driven end to end through the same
//! `MultiServiceRouter` the emulator boots.
//!
//! # The rule
//!
//! An operation that carries an optional `projectIdentifier` is scoped to that project, so
//! the scope is resolved before the call is served: an identifier naming no project of this
//! account — in either spelling `ProjectIdentifier` admits, the bare id and the
//! `project/<id>` ARN — is refused 400 `ValidationException` with the project family's one
//! fixed sentence, "The requested project was not found." (no identifier, no account, no
//! region in it). A project the account really holds is served, and so is `default`, the id
//! `ProjectResourceId` documents as "the account's default project"
//! (`smithy_query(query="shape",shape="ProjectResourceId")`). `GetProject`, which is
//! ADDRESSED by the project rather than scoped to it, answers the same sentence under its own
//! modelled `ResourceNotFoundException` (404).
//!
//! # What the table below generalises over
//!
//! [`a_project_scoped_read_resolves_the_project_it_is_scoped_to`] crosses every operation of
//! this service that carries an optional `projectIdentifier` and is implemented
//! (`GetFoundationModel`, `ListFoundationModels`, `GetInferenceProfile`,
//! `ListInferenceProfiles` —
//! `smithy_query(query="operation",operation="GetFoundationModel,ListFoundationModels,GetInferenceProfile,ListInferenceProfiles")`)
//! with the identifiers a scope arrives as: a project this account created (bare id and ARN),
//! the default project (bare id and ARN), an id nothing created, an id of the generated form
//! nothing created, the ARN spelling of one, a project of ANOTHER region, and a bare word.

use serde_json::{json, Value};

use crate::support::{emulator, label, Emulator, Reply, ACCOUNT, REGION};

/// The sentence a project that is not there is reported with. Spelled out here rather than
/// read off the crate, so a re-wording of it fails this suite instead of following it.
const PROJECT_NOT_FOUND: &str = "The requested project was not found.";

/// A region these suites do NOT sign for, so a project created in it is another
/// account-region's project.
const OTHER_REGION: &str = "eu-central-1";

/// A model the published catalogue offers, which is what makes the read itself serveable.
const MODEL_ID: &str = "amazon.nova-lite-v1:0";

/// The ARN spelling of the project `id` in `region`, as `ProjectArn` spells it.
fn project_arn(region: &str, id: &str) -> String {
    format!("arn:aws:bedrock:{region}:{ACCOUNT}:project/{id}")
}

/// Create a project in `region` and hand back its `ProjectResourceId`.
async fn create_project(emu: &Emulator, region: &str, name: &str) -> String {
    let reply = emu
        .call_in_region(region, "POST", "/projects", Some(json!({ "name": name })))
        .await;
    assert_eq!(
        reply.status, 200,
        "case {name:?}: CreateProject must be accepted, got {} {:?}",
        reply.status, reply.body
    );
    reply.text("id")
}

/// The four implemented operations that carry an optional `projectIdentifier`, each as the
/// request it is reached by: the path, and whether the scope travels in a query string that
/// already carries another parameter.
fn scoped_requests(profile: &str, project: &str) -> Vec<(String, String)> {
    vec![
        (
            "GetFoundationModel".to_string(),
            format!(
                "/foundation-models/{}?projectIdentifier={}",
                label(MODEL_ID),
                label(project)
            ),
        ),
        (
            "ListFoundationModels".to_string(),
            format!("/foundation-models?projectIdentifier={}", label(project)),
        ),
        (
            "GetInferenceProfile".to_string(),
            format!(
                "/inference-profiles/{}?projectIdentifier={}",
                label(profile),
                label(project)
            ),
        ),
        (
            "ListInferenceProfiles".to_string(),
            format!("/inference-profiles?projectIdentifier={}", label(project)),
        ),
    ]
}

/// That one answer is the refusal this suite is about.
fn assert_refused(case: &str, reply: &Reply) {
    assert_eq!(
        (reply.status, reply.error.as_deref()),
        (400, Some("ValidationException")),
        "case {case:?}: expected 400 ValidationException, got {} {:?}",
        reply.status,
        reply.body
    );
    let stated = reply.get("message").as_str().unwrap_or_default().to_string();
    assert_eq!(
        stated, PROJECT_NOT_FOUND,
        "case {case:?}: expected {PROJECT_NOT_FOUND:?}, got {stated:?}"
    );
}

#[tokio::test]
async fn a_project_scoped_read_resolves_the_project_it_is_scoped_to() {
    let emu = emulator();
    let held = create_project(&emu, REGION, "scoped reads").await;
    let elsewhere = create_project(&emu, OTHER_REGION, "another region's project").await;
    // A published cross-region inference profile exists in every region this catalogue
    // serves, so the profile read has something to report when the scope resolves. Its
    // identifier comes from the listing rather than being written out here.
    let listing = emu.call("GET", "/inference-profiles", None).await;
    let summaries = listing.get("inferenceProfileSummaries");
    let profile = summaries
        .as_array()
        .and_then(|rows| rows.first())
        .and_then(|row| row.get("inferenceProfileId"))
        .and_then(Value::as_str)
        .expect("the published catalogue publishes at least one inference profile")
        .to_string();

    // (case, the identifier the scope arrives as, whether this account holds that project)
    let scopes: Vec<(String, String, bool)> = vec![
        ("a project this account created".to_string(), held.clone(), true),
        (
            "the ARN of a project this account created".to_string(),
            project_arn(REGION, &held),
            true,
        ),
        (
            "the account's default project".to_string(),
            "default".to_string(),
            true,
        ),
        (
            "the ARN of the account's default project".to_string(),
            project_arn(REGION, "default"),
            true,
        ),
        (
            "a generated id nothing created".to_string(),
            "proj_aaaaaaaaaaaaaaaaaaaa".to_string(),
            false,
        ),
        (
            "the ARN of a generated id nothing created".to_string(),
            project_arn(REGION, "proj_aaaaaaaaaaaaaaaaaaaa"),
            false,
        ),
        ("a bare word".to_string(), "nope".to_string(), false),
        (
            "a project this account holds in another region".to_string(),
            elsewhere.clone(),
            false,
        ),
        (
            "the ARN of a project this account holds in another region".to_string(),
            project_arn(OTHER_REGION, &elsewhere),
            false,
        ),
    ];

    for (scope_case, project, held_here) in scopes {
        for (operation, path) in scoped_requests(&profile, &project) {
            let case = format!("{operation} / {scope_case}");
            let reply = emu.call("GET", &path, None).await;
            if held_here {
                assert_eq!(
                    reply.status, 200,
                    "case {case:?}: a scope this account holds is served, got {} {:?}",
                    reply.status, reply.body
                );
            } else {
                assert_refused(&case, &reply);
            }
        }
    }

    // The same misses, addressed BY the project rather than scoped to it: `GetProject`
    // answers the same sentence under the error its own model declares for a resource that is
    // not there.
    for (case, identifier) in [
        ("a generated id nothing created", "proj_aaaaaaaaaaaaaaaaaaaa".to_string()),
        ("a bare word", "nope".to_string()),
        (
            "a project this account holds in another region",
            elsewhere.clone(),
        ),
    ] {
        let reply = emu
            .call("GET", &format!("/projects/{}", label(&identifier)), None)
            .await;
        assert_eq!(
            (reply.status, reply.error.as_deref()),
            (404, Some("ResourceNotFoundException")),
            "case \"GetProject / {case}\": expected 404 ResourceNotFoundException, got {} {:?}",
            reply.status,
            reply.body
        );
        let stated = reply.get("message").as_str().unwrap_or_default().to_string();
        assert_eq!(
            stated, PROJECT_NOT_FOUND,
            "case \"GetProject / {case}\": expected {PROJECT_NOT_FOUND:?}, got {stated:?}"
        );
    }
}
