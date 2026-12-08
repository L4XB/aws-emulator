// SPDX-License-Identifier: CC0-1.0

//! Which application a `ComposeEnvironments` acts inside, and what it answers when the request
//! names none that this account holds.
//!
//! The rule under test: **a compose acts INSIDE an application — `ApplicationName` is "the name
//! of the application to which the specified source bundles belong" — so the application is
//! what the call resolves first, and there is no application-less compose. A request whose
//! `ApplicationName` does not resolve to an application this account holds, whether it names
//! one that is not there or names none at all, is refused `400` with the query error code
//! `MissingParameter` and the whole `Message` `Application could not be found`, before anything
//! else of the request is looked at and without touching this account's environments. A request
//! naming an application that IS there resolves it, and whatever its version labels then
//! describe is the composition's own business (`crate::composed_environments`) — one carrying no
//! version label names no source bundle at all, so it is served `200` with an empty
//! `Environments` list and no `NextToken`.**
//!
//! That the refusal is the query family's absent-parameter code rather than the
//! `InvalidParameterValue` / `No Application named '<name>' found.` every operation addressing a
//! resource INSIDE an application answers (`crate::not_found_messages`) is this operation's
//! own: the compose states the parameter as missing rather than the application as unusable.
//! The message is FIXED text — it names neither the value the request supplied nor anything of
//! this account's state — so the rows below vary the value freely and all expect the one
//! sentence.
//!
//! The rows span what the rule generalises over: whether the member is stated at all; a stated
//! name that is not an application of this account, at the published bounds of
//! `ApplicationName` (`len 1..100`) as well as in between; a name that differs from an
//! existing application only in case, since a name identifies an application exactly; an
//! application that WAS there and has since been deleted, so the lookup is of live state and
//! not of a name the request shapes; and, orthogonally, whatever else the request carries — no
//! version label, one, several, and a group name — so the application decides the call ahead of
//! all of it. The complement is a row per case against an application that IS there: the one
//! carrying no version label is served, and each of the others is shown to have got PAST this
//! refusal.
//!
//! Everything is read off the awsQuery wire through the harness `lifecycle.rs` owns. Nothing
//! here waits on the wall clock: the one wait is for a deleted application to STOP being
//! reported, polled for that CONDITION under the harness's generous deadline.

use std::time::Instant;

use crate::composed_environments::reports;
use crate::harness::{Answer, Emulator};
use crate::lifecycle::{POLL_INTERVAL, STATUS_DEADLINE};

/// The application every served row acts inside.
const APPLICATION: &str = "compose-lookup-app";

/// The error code a compose refuses an application it cannot resolve with: the query family's
/// generic absent-parameter code, which this operation answers for a request that supplied no
/// application it could act inside.
const MISSING_PARAMETER: &str = "MissingParameter";

/// The whole `Message` of that refusal — fixed text, with nothing of the request or of this
/// account's state in it.
const APPLICATION_COULD_NOT_BE_FOUND: &str = "Application could not be found";

/// The status it is served on.
const REFUSED_STATUS: u16 = 400;

/// The published bounds of `ApplicationName`, from the member's own constraint in this
/// service's Smithy model (`ApplicationName`, `len 1..100`).
const APPLICATION_NAME_MIN: usize = 1;
const APPLICATION_NAME_MAX: usize = 100;

/// What else one request carries beside the application it names, so the application is shown
/// to decide the call ahead of every other member.
fn payloads() -> Vec<(&'static str, Vec<(&'static str, String)>)> {
    vec![
        ("no other member", vec![]),
        (
            "one version label",
            vec![("VersionLabels.member.1", "v1".to_string())],
        ),
        (
            "several version labels",
            vec![
                ("VersionLabels.member.1", "v1".to_string()),
                ("VersionLabels.member.2", "v2".to_string()),
            ],
        ),
        (
            "a version label and a group name",
            vec![
                ("VersionLabels.member.1", "v1".to_string()),
                ("GroupName", "group-1".to_string()),
            ],
        ),
    ]
}

/// Call the operation with `application` stated where the row states one, plus `extra`.
async fn compose(
    emulator: &Emulator,
    application: Option<&str>,
    extra: &[(&'static str, String)],
) -> Answer {
    let mut params: Vec<(String, String)> = Vec::new();
    if let Some(application) = application {
        params.push(("ApplicationName".to_string(), application.to_string()));
    }
    for (name, value) in extra {
        params.push(((*name).to_string(), value.clone()));
    }
    let params: Vec<(&str, &str)> = params
        .iter()
        .map(|(name, value)| (name.as_str(), value.as_str()))
        .collect();
    emulator.call("ComposeEnvironments", &params).await
}

/// Create the application the served rows act inside.
async fn given_application(emulator: &Emulator, name: &str) {
    let created = emulator
        .call("CreateApplication", &[("ApplicationName", name)])
        .await;
    assert_eq!(
        created.status, 200,
        "case {name:?}: expected 200 from CreateApplication, got {} and body {}",
        created.status, created.body
    );
}

/// The applications this account reports.
async fn reported_applications(emulator: &Emulator, case: &str) -> Vec<String> {
    let described = emulator.call("DescribeApplications", &[]).await;
    assert_eq!(
        described.status, 200,
        "case {case:?}: expected 200 from DescribeApplications, got {} and body {}",
        described.status, described.body
    );
    described
        .values_at("Applications/member/ApplicationName")
        .iter()
        .map(|name| (*name).to_string())
        .collect()
}

/// Assert `answer` is the refusal of a compose that resolved no application.
fn assert_refused(case: &str, answer: &Answer) {
    assert_eq!(
        answer.status, REFUSED_STATUS,
        "case {case:?}: expected HTTP {REFUSED_STATUS}, got {} and body {}",
        answer.status, answer.body
    );
    assert_eq!(
        answer.error_code(),
        MISSING_PARAMETER,
        "case {case:?}: expected the error code {MISSING_PARAMETER}, got {} and body {}",
        answer.error_code(),
        answer.body
    );
    assert_eq!(
        answer.error_message(),
        APPLICATION_COULD_NOT_BE_FOUND,
        "case {case:?}: expected the whole Message {APPLICATION_COULD_NOT_BE_FOUND:?}, got {:?}",
        answer.error_message()
    );
}

/// Assert `answer` is the served compose of a request that named no source bundle: an empty
/// environment list and no page to continue from.
fn assert_served(case: &str, answer: &Answer) {
    assert_eq!(
        answer.status, 200,
        "case {case:?}: expected HTTP 200, got {} and body {}",
        answer.status, answer.body
    );
    assert!(
        answer
            .values_at("Environments/member/EnvironmentName")
            .is_empty(),
        "case {case:?}: the compose must report no environment, got {}",
        answer.body
    );
    assert!(
        !reports(&answer.body, "NextToken"),
        "case {case:?}: there is no page to continue from, got {}",
        answer.body
    );
}

/// RULE: an `ApplicationName` that resolves to no application of this account is refused for
/// the parameter — whichever unresolvable value it carries and whatever else the request
/// carries — and the same request naming an application that IS there is served.
#[tokio::test]
async fn a_compose_naming_no_application_of_the_account_is_refused_for_the_parameter() {
    let emulator = Emulator::new();
    given_application(&emulator, APPLICATION).await;

    // (case, the ApplicationName the request states, if any)
    let unresolvable: Vec<(String, Option<String>)> = vec![
        ("the member omitted".to_string(), None),
        (
            "a name no application of the account holds".to_string(),
            Some("no-such-app".to_string()),
        ),
        (
            "a name of the shortest length the member admits".to_string(),
            Some("x".repeat(APPLICATION_NAME_MIN)),
        ),
        (
            "a name of exactly the published length maximum".to_string(),
            Some("n".repeat(APPLICATION_NAME_MAX)),
        ),
        (
            // A name identifies an application exactly, so one differing only in case names
            // another application — one that does not exist.
            "a name differing from an existing application only in case".to_string(),
            Some(APPLICATION.to_uppercase()),
        ),
    ];

    for (named, application) in &unresolvable {
        for (carries, extra) in payloads() {
            let case = format!("{named}, carrying {carries}");
            let answer = compose(&emulator, application.as_deref(), &extra).await;
            assert_refused(&case, &answer);
        }
    }

    // The complement, on the very same payloads: the application that IS there resolves. The
    // payload that names no version label composes nothing and is served; each of the others
    // names labels this application holds no version of, which the composition refuses on its
    // own — and that refusal is NOT this one, which is what says the application resolved.
    for (carries, extra) in payloads() {
        let case = format!("an application of the account, carrying {carries}");
        let answer = compose(&emulator, Some(APPLICATION), &extra).await;
        if extra.is_empty() {
            assert_served(&case, &answer);
        } else {
            assert_ne!(
                answer.error_message(),
                APPLICATION_COULD_NOT_BE_FOUND,
                "case {case:?}: the application resolved, so the call must not be refused for \
                 it, got body {}",
                answer.body
            );
        }
    }

    // Neither answer created anything: the account holds the one application it was given and
    // no environment at all.
    let case = "what the composes left behind";
    assert_eq!(
        reported_applications(&emulator, case).await,
        vec![APPLICATION.to_string()],
        "case {case:?}: a compose must create no application"
    );
    let environments = emulator.call("DescribeEnvironments", &[]).await;
    assert!(
        environments
            .values_at("Environments/member/EnvironmentId")
            .is_empty(),
        "case {case:?}: a compose must create no environment, got {}",
        environments.body
    );
}

/// RULE, against LIVE state rather than against the shape of the name: an application that was
/// there and has since been deleted no longer resolves, so the same compose that was served
/// before the delete is refused for the parameter after it.
#[tokio::test]
async fn a_compose_is_refused_once_the_application_it_named_is_deleted() {
    let emulator = Emulator::new();
    let application = "compose-lookup-doomed-app";
    given_application(&emulator, application).await;

    let case = "before the delete";
    let answer = compose(&emulator, Some(application), &[]).await;
    assert_served(case, &answer);

    let deleted = emulator
        .call("DeleteApplication", &[("ApplicationName", application)])
        .await;
    assert_eq!(
        deleted.status, 200,
        "case {case:?}: expected 200 from DeleteApplication, got {} and body {}",
        deleted.status, deleted.body
    );

    // Deletion is asynchronous, so this polls the CONDITION — the application no longer being
    // reported — under the harness's generous deadline rather than waiting a fixed time.
    let case = "after the delete";
    let deadline = Instant::now() + STATUS_DEADLINE;
    loop {
        let held = reported_applications(&emulator, case).await;
        if !held.contains(&application.to_string()) {
            break;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: the deleted application was still reported, got {held:?}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }

    let answer = compose(&emulator, Some(application), &[]).await;
    assert_refused(case, &answer);
}
