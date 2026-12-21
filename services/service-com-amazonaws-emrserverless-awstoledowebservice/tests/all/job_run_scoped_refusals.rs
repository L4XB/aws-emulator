// SPDX-License-Identifier: CC0-1.0

//! How EMR Serverless refuses a request that addresses a JOB RUN by the two labels of
//! `/applications/{applicationId}/jobruns/{jobRunId}`.
//!
//! Every case goes through the real router (restJson1, SigV4 signing name
//! `emr-serverless`), so each one exercises routing, deserialization, the handler, the
//! persisted record and serialization — the same path an SDK client takes.
//!
//! Three rules are under test, each asserted over a TABLE of routes crossed with a table of
//! identifiers rather than over one recorded request:
//!
//! 1. The `jobRunId` label's FORM is read before anything is resolved: a value inside the
//!    modelled `@length(1..64)` / `@pattern ^[0-9a-z]+$` that is of no width an id of this
//!    service is written to names no job run of any application, so it is refused as CLIENT
//!    INPUT — HTTP 400 on the modelled `ValidationException`, in `__type` and in the
//!    `x-amzn-errortype` identity a client branches on — whatever the route's other label
//!    says.
//! 2. An id that IS of that form names ONE run together with the application label, so the
//!    pair is resolved AS A WHOLE, and what a pair naming no stored run is answered with
//!    follows from WHAT THE ROUTE DOES. A route that REPORTS the run or acts on it states
//!    the JOB RUN's own not-found refusal (HTTP 404 `ResourceNotFoundException`, the class's
//!    fixed sentence) whichever half of the pair failed — an application holding no such
//!    run, a run owned by ANOTHER application, or an `applicationId` naming no application
//!    at all. A route that MINTS AN ACCESS GRANT for the run (the dashboard URL) has nothing
//!    to mint the grant for, which is a fault in the request: HTTP 400 on the modelled
//!    `ValidationException` carrying the identifier class's own sentence, for every
//!    unresolvable reference alike. The application's own phrase belongs to the operations
//!    that address an application ITSELF.
//! 3. Neither refusal writes anything: the run and the application that DO exist are served
//!    exactly as before afterwards.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use super::application_lifecycle::{
    call, emulator, get_job_run, minimal_job_run, start_job_run, started_application, Answer,
};

/// The width every id this service issues has, written out here rather than read from the
/// crate, so a wrong width in `src/` cannot make this suite pass. Source: the ids
/// `CreateApplication` and `StartJobRun` answer with, asserted below.
const ID_WIDTH: usize = 16;

/// The fixed sentence a job run that the route's labels do not name is refused with.
/// Source: the recorded refusal of a job-run read and of a cancel.
const JOB_RUN_NOT_FOUND: &str = "Job Run with given ID doesn't exist";

/// The phrase that belongs to an application that does not exist, which no job-run route
/// may state. Source: the recorded refusal of an application report.
const APPLICATION_NOT_FOUND: &str = "Application does not exist";

/// The fixed lead the job-run REPORTS and the attempts listing refuse an identifier of no
/// such form with, followed by the identifier exactly as the URI label carried it.
const INVALID_ID_LEAD: &str = "Invalid ID: ";

/// The sentence the dashboard GRANT path states for a reference it cannot resolve: fixed
/// text for the identifier's class, terminated by a period and echoing nothing of the
/// request. Source: the recorded refusal of a dashboard read for a run that does not exist.
const GRANT_INVALID_ID: &str = "Job Run with given ID doesn't exist.";

/// One job-run-scoped route of this API. Source:
/// `smithy_query(query="operation",operation="GetJobRun,CancelJobRun,GetDashboardForJobRun,ListJobRunAttempts")`
/// — `GET` and `DELETE /applications/{applicationId}/jobruns/{jobRunId}`, and `GET` of that
/// path's `/dashboard` and `/attempts`.
struct Route {
    operation: &'static str,
    method: &'static str,
    /// What the route appends to `/applications/{applicationId}/jobruns/{jobRunId}`.
    suffix: &'static str,
    /// Whether the route MINTS an access grant for the run rather than reporting it or
    /// acting on it, which is what decides both of its refusals: a grant path answers every
    /// unresolvable reference as client input in the identifier class's own sentence, while
    /// a report echoes a malformed id and states the not-found class for an absent one.
    mints_a_grant: bool,
}

/// Every route that addresses one job run by the route's two labels.
const ROUTES: &[Route] = &[
    Route {
        operation: "GetJobRun",
        method: "GET",
        suffix: "",
        mints_a_grant: false,
    },
    Route {
        operation: "CancelJobRun",
        method: "DELETE",
        suffix: "",
        mints_a_grant: false,
    },
    Route {
        operation: "ListJobRunAttempts",
        method: "GET",
        suffix: "/attempts",
        mints_a_grant: false,
    },
    Route {
        operation: "GetDashboardForJobRun",
        method: "GET",
        suffix: "/dashboard",
        mints_a_grant: true,
    },
];

/// Identifiers inside the modelled length and pattern that are of NO width this service's
/// ids have — both sides of that width, both modelled `@length` bounds, digits, letters and
/// both, and the 23-character shape a caller typically mistypes an id into.
fn malformed_ids() -> Vec<String> {
    vec![
        "7".to_string(),
        "f".repeat(ID_WIDTH - 1),
        "f".repeat(ID_WIDTH + 1),
        "doesnotexist".to_string(),
        "00fakeabsentrun00000000".to_string(),
        "00fakeidnonexistent0000000000000".to_string(),
        "z".repeat(64),
    ]
}

/// Identifiers that ARE of this service's id form and name no run of the application under
/// test. The rows differ along their characters.
fn absent_ids_of_id_form() -> Vec<String> {
    vec![
        "0000000000000099".to_string(),
        "ffffffffffffffff".to_string(),
        "abcdefghij123456".to_string(),
        "9z9z9z9z9z9z9z9z".to_string(),
    ]
}

/// Call `route` with the identifiers it is given.
async fn call_route(
    router: &MultiServiceRouter,
    route: &Route,
    application_id: &str,
    job_run_id: &str,
) -> Answer {
    let uri = format!(
        "/applications/{application_id}/jobruns/{job_run_id}{}",
        route.suffix
    );
    call(router, route.method, &uri, None).await
}

/// Assert `answer` is the modelled `ValidationException`, in both places a client reads the
/// shape from, carrying `expected` and nothing else.
fn assert_validation(case: &str, answer: &Answer, expected: &str) {
    assert_eq!(
        answer.status, 400,
        "case {case:?}: expected 400, got {} with {:?}",
        answer.status, answer.body
    );
    assert_eq!(
        answer.error_code(),
        "ValidationException",
        "case {case:?}: expected ValidationException in __type, got {:?}",
        answer.body
    );
    assert_eq!(
        answer.resolved_error_shape(),
        Some("ValidationException"),
        "case {case:?}: expected the ValidationException identity, got {:?}",
        answer.error_type
    );
    assert_eq!(
        answer.at("/message"),
        json!(expected),
        "case {case:?}: expected the sentence {expected:?}, got {:?}",
        answer.body
    );
}

/// Assert `answer` is the job run's own not-found refusal, which states the resource class
/// and carries no identifier.
fn assert_job_run_not_found(case: &str, answer: &Answer, submitted: &[&str]) {
    assert_eq!(
        answer.status, 404,
        "case {case:?}: expected 404, got {} with {:?}",
        answer.status, answer.body
    );
    assert_eq!(
        answer.error_code(),
        "ResourceNotFoundException",
        "case {case:?}: expected ResourceNotFoundException in __type, got {:?}",
        answer.body
    );
    assert_eq!(
        answer.resolved_error_shape(),
        Some("ResourceNotFoundException"),
        "case {case:?}: expected the ResourceNotFoundException identity, got {:?}",
        answer.error_type
    );
    assert_eq!(
        answer.at("/message"),
        json!(JOB_RUN_NOT_FOUND),
        "case {case:?}: expected the job-run class sentence, got {:?}",
        answer.body
    );
    let rendered = answer.body.to_string();
    assert!(
        !rendered.contains(APPLICATION_NOT_FOUND),
        "case {case:?}: a job-run route must not name the application, got {rendered:?}"
    );
    for id in submitted {
        assert!(
            !rendered.contains(id),
            "case {case:?}: the refusal echoes no identifier, got {id:?} in {rendered:?}"
        );
    }
}

/// One application with one job run, and a second application that holds none: the ids of
/// both applications and of the run.
async fn fixture(router: &MultiServiceRouter) -> (String, String, String) {
    let owner = started_application(router, "tok-run-scope-owner").await;
    let other = started_application(router, "tok-run-scope-other").await;
    assert_eq!(
        owner.len(),
        ID_WIDTH,
        "an application id this service mints is {ID_WIDTH} characters, got {owner:?}"
    );
    let submitted = start_job_run(router, &owner, minimal_job_run("tok-run-scope-run")).await;
    assert_eq!(
        submitted.status, 200,
        "StartJobRun expected 200, got {} with {:?}",
        submitted.status, submitted.body
    );
    let job_run_id = submitted
        .at("/jobRunId")
        .as_str()
        .unwrap_or_default()
        .to_string();
    assert_eq!(
        job_run_id.len(),
        ID_WIDTH,
        "a job-run id this service mints is {ID_WIDTH} characters, got {job_run_id:?}"
    );
    (owner, other, job_run_id)
}

/// Rule 1: every job-run route refuses an identifier of no form this service's ids take as
/// client input, before it resolves anything.
#[tokio::test]
async fn a_job_run_route_refuses_an_identifier_of_no_id_form_as_client_input() {
    let router = emulator();
    let (owner, _other, job_run_id) = fixture(&router).await;

    for id in malformed_ids() {
        assert!(
            id.len() != ID_WIDTH && (1..=64).contains(&id.len()),
            "case {id:?}: a row must carry a modelled value of another width than {ID_WIDTH}"
        );
        for route in ROUTES {
            let expected = if route.mints_a_grant {
                GRANT_INVALID_ID.to_string()
            } else {
                format!("{INVALID_ID_LEAD}{id}")
            };
            // The form is read ahead of any lookup, so the application label cannot change
            // the answer: the application that owns the run, and one that exists nowhere.
            for application in [owner.as_str(), "00fakeapplicat00"] {
                let case = format!("{}({application}, {id})", route.operation);
                let answer = call_route(&router, route, application, &id).await;
                assert_validation(&case, &answer, &expected);
                if route.mints_a_grant {
                    assert!(
                        !answer.body.to_string().contains(id.as_str()),
                        "case {case:?}: this path's refusal echoes no identifier, got {:?}",
                        answer.body
                    );
                }
            }
        }
    }

    // The run's own id is still served, so the refusals above are the identifier's form and
    // not a dead route.
    let served = get_job_run(&router, &owner, &job_run_id).await;
    assert_eq!(
        served.status, 200,
        "the run's own id expected 200, got {} with {:?}",
        served.status, served.body
    );
}

/// Rule 2: an id of this service's form that the route's pair does not name is the job run's
/// own not-found refusal on the routes that REPORT the run, and the grant path's own client
/// -input refusal on the route that mints a grant for it — whichever half of the pair failed
/// to resolve.
#[tokio::test]
async fn a_job_run_route_states_the_job_run_class_for_a_pair_that_names_no_run() {
    let router = emulator();
    let (owner, other, job_run_id) = fixture(&router).await;

    /// Assert the answer for a pair naming no stored run, as the route's own kind words it.
    fn assert_unresolved(case: &str, route: &Route, answer: &Answer, submitted: &[&str]) {
        if route.mints_a_grant {
            assert_validation(case, answer, GRANT_INVALID_ID);
            for id in submitted {
                assert!(
                    !answer.body.to_string().contains(id),
                    "case {case:?}: the refusal echoes no identifier, got {id:?} in {:?}",
                    answer.body
                );
            }
        } else {
            assert_job_run_not_found(case, answer, submitted);
        }
    }

    for route in ROUTES {
        // (case, the applicationId, the jobRunId) — the three ways a pair of well-formed
        // ids can fail to name a stored run.
        for absent in absent_ids_of_id_form() {
            assert_ne!(
                absent, job_run_id,
                "case {absent:?}: a row here must name no run of this application"
            );
            let case = format!("{}(the owner, absent run {absent})", route.operation);
            let answer = call_route(&router, route, &owner, &absent).await;
            assert_unresolved(&case, route, &answer, &[absent.as_str()]);

            // The same id under an application that does not exist either: still the run.
            let case = format!("{}(no such application, absent run {absent})", route.operation);
            let answer = call_route(&router, route, &absent, &absent).await;
            assert_unresolved(&case, route, &answer, &[absent.as_str()]);
        }

        // A run id that names a REAL run — of another application. Run ids are scoped to
        // the application that owns them, so this pair names no run either.
        let case = format!("{}(another application's run)", route.operation);
        let answer = call_route(&router, route, &other, &job_run_id).await;
        assert_unresolved(&case, route, &answer, &[]);

        // And an application label that names nothing, with the run id that DOES name a
        // run under its owner.
        let case = format!("{}(no such application, a stored run)", route.operation);
        let answer = call_route(&router, route, "00fakeapplicat00", &job_run_id).await;
        assert_unresolved(&case, route, &answer, &[]);
    }
}

/// Rule 3: none of those refusals writes anything — the stored run is reported the same way
/// after them as before, and still has exactly the attempt it made.
#[tokio::test]
async fn a_refused_job_run_route_leaves_the_stored_run_alone() {
    let router = emulator();
    let (owner, other, job_run_id) = fixture(&router).await;

    let before = get_job_run(&router, &owner, &job_run_id).await;
    assert_eq!(
        before.status, 200,
        "GetJobRun expected 200, got {} with {:?}",
        before.status, before.body
    );
    let created_at = before.at("/jobRun/createdAt");

    for route in ROUTES {
        for id in malformed_ids().into_iter().chain(absent_ids_of_id_form()) {
            let refused = call_route(&router, route, &owner, &id).await;
            assert!(
                refused.status == 400 || refused.status == 404,
                "case {}({id}): expected a refusal, got {} with {:?}",
                route.operation,
                refused.status,
                refused.body
            );
        }
        let cross = call_route(&router, route, &other, &job_run_id).await;
        let expected_status = if route.mints_a_grant { 400 } else { 404 };
        assert_eq!(
            cross.status, expected_status,
            "case {}(another application's run): expected {expected_status}, got {} with {:?}",
            route.operation, cross.status, cross.body
        );
    }

    // The run is still there, still the one the submit created, and the attempts listing
    // still reports the single attempt it has made.
    let after = get_job_run(&router, &owner, &job_run_id).await;
    assert_eq!(
        after.status, 200,
        "GetJobRun after the refusals expected 200, got {} with {:?}",
        after.status, after.body
    );
    assert_eq!(
        after.at("/jobRun/createdAt"),
        created_at,
        "a refused call must not re-create the run, got {:?} then {:?}",
        created_at,
        after.at("/jobRun/createdAt")
    );
    assert_eq!(
        after.at("/jobRun/jobRunId"),
        json!(job_run_id.clone()),
        "the run still reports its own id, got {:?}",
        after.body
    );
    let attempts = call(
        &router,
        "GET",
        &format!("/applications/{owner}/jobruns/{job_run_id}/attempts"),
        None,
    )
    .await;
    assert_eq!(
        attempts.status, 200,
        "ListJobRunAttempts after the refusals expected 200, got {} with {:?}",
        attempts.status, attempts.body
    );
    assert_eq!(
        attempts
            .body
            .get("jobRunAttempts")
            .and_then(Value::as_array)
            .map(Vec::len),
        Some(1),
        "a run nothing retried still has one attempt, got {:?}",
        attempts.body
    );
}
