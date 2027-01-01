// SPDX-License-Identifier: CC0-1.0

//! The window a DEPLOYMENT PACKAGE replacement opens, what the function reports for it, and
//! which refusal a request carrying a stale `RevisionId` earns while it is open.
//!
//! RULE 1: replacing a function's deployment package does not move the function's `State`:
//! the deployment is tracked by `LastUpdateStatus` — "The LastUpdateStatus,
//! LastUpdateStatusReason, and LastUpdateStatusReasonCode fields in the response from
//! GetFunctionConfiguration indicate when the update is complete"
//! (`smithy_query(query="operation", operation="UpdateFunctionConfiguration")`) — so a
//! function that was settled when the package arrived keeps `State` `Active` with no reason
//! beside it, and the call and every read inside the window report the update as `InProgress`
//! until the clock makes it due. The identity the answer describes is the one the deployment
//! landed on: the unpublished configuration for a plain update, and the version a publishing
//! update minted — whose `FunctionArn` carries that version's qualifier, whose `Version` names
//! it, and which is itself still being created, so it reports `Pending`/`Creating` and no
//! `LastUpdateStatus` at all until the same instant falls due. A `DryRun` persists nothing and
//! reports the deployment it VALIDATED — the restore that deployment would put the function
//! through included, the phase the model's `StateReasonCode` declares as `Restoring` — so the
//! next read of the function finds it exactly as it still stands.
//!
//! RULE 2: a `RevisionId` precondition is decided independently of that window: a revision the
//! function has moved past is refused `PreconditionFailedException` (412) whether or not an
//! update is in flight, because the two refusals tell a client opposite things to do — refresh
//! the revision, or wait for work to finish — and waiting would never make a stale revision
//! current. A request carrying the CURRENT revision is the one the window refuses
//! (`ResourceConflictException`, 409). Either refusal leaves the function exactly as it was:
//! a change AWS does not take is not a change a read of the function can see.
//!
//! The rows differ along what the rules generalise over: whether the call publishes a version,
//! whether it is a dry run, the size of the package submitted, how many versions the function
//! already held, which operation takes the precondition (`UpdateFunctionCode` and
//! `UpdateFunctionConfiguration`) and whether an update is in flight when it arrives.
//!
//! Nothing here sleeps and nothing is timed: a span the CLOCK owes is brought forward by
//! moving the stored due instant, which is what the clock itself would do, and the reads that
//! must land INSIDE a window are made against an instant held far in the future, so they
//! cannot arrive late on a loaded host.

use std::sync::Arc;
use std::time::{Duration, SystemTime};

use serde_json::{json, Value};
use service_com_amazonaws_lambda_awsgirapiservice::state::ComAmazonawsLambdaAwsgirapiserviceState;
use smithy_server_runtime::MultiServiceRouter;

use crate::function_lifecycle::{
    create_function, function_arn, json_call, package_bytes, router_on, zip_file, Answer, ROLE,
};

/// Where `CreateFunction`, the code update and the configuration read are bound.
const FUNCTIONS_URI: &str = "/2015-03-31/functions";

/// The `State` values the window runs between, from the model's `State` enum
/// (`smithy_query(query="shape", shape="State")`: `Pending | Active | Inactive | Failed |
/// Deactivating | Deactivated | ActiveNonInvocable | Deleting`).
const STATE_PENDING: &str = "Pending";
/// See [`STATE_PENDING`].
const STATE_ACTIVE: &str = "Active";

/// The `StateReasonCode` a function carries while a package it has been given is being put in
/// place, and the sentence beside it. From the model's `StateReasonCode` enum
/// (`smithy_query(query="shape", shape="StateReasonCode")`, which declares `Restoring` beside
/// `Creating`); written out here rather than read from a crate constant, so a change to either
/// fails this suite.
const RESTORING_CODE: &str = "Restoring";
/// See [`RESTORING_CODE`].
const RESTORING_REASON: &str = "The function is being restored.";

/// The same pair for a resource still being CREATED, which a version a publishing update
/// minted is.
const CREATING_CODE: &str = "Creating";
/// See [`CREATING_CODE`].
const CREATING_REASON: &str = "The function is being created.";

/// The `LastUpdateStatus` values of the update window's two ends, from the model's
/// `LastUpdateStatus` enum.
const UPDATE_IN_PROGRESS: &str = "InProgress";
/// See [`UPDATE_IN_PROGRESS`].
const UPDATE_SUCCESSFUL: &str = "Successful";

/// The unpublished version's label, from the model's `Version` pattern
/// (`smithy_query(query="shape", shape="Version")`: `^(\$LATEST|[0-9]+)$`).
const VERSION_LATEST: &str = "$LATEST";

/// A `RevisionId` no function of this suite ever had, spelled as the service's own revisions
/// are.
const FOREIGN_REVISION: &str = "11111111-2222-3333-4444-555555555555";

/// The sentence a `RevisionId` precondition that did not hold is refused with — fixed text,
/// naming the readers that report the current revision.
const REVISION_SENTENCE: &str = "The Revision Id provided does not match the latest Revision Id. \
     Call the GetFunction/GetAlias API to retrieve the latest Revision Id";

/// How far ahead a stored due instant is moved to hold a window OPEN for the reads that must
/// find it open, and how far back to make its close due. Far outside any span this suite's own
/// calls take, so neither half depends on how fast the host runs.
const HELD: Duration = Duration::from_secs(3600);

/// The error classes the two refusals of rule 2 fall in, with the status each is answered at
/// (`smithy_query(query="operation", operation="UpdateFunctionCode")`).
const STALE_REVISION: (u16, &str) = (412, "PreconditionFailedException");
/// See [`STALE_REVISION`].
const UPDATE_CONFLICT: (u16, &str) = (409, "ResourceConflictException");

/// The response body as text, for an assertion that has to show what came back.
fn text(answer: &Answer) -> String {
    String::from_utf8_lossy(&answer.body).to_string()
}

/// The `message` of a refusal, under either casing this model's error shapes spell it.
fn message(answer: &Answer) -> String {
    let body = answer.json();
    body.get("message")
        .or_else(|| body.get("Message"))
        .and_then(Value::as_str)
        .map_or_else(|| text(answer), str::to_string)
}

/// The three members a lifecycle phase is reported through, as one tuple.
fn lifecycle(answer: &Answer) -> (Option<String>, Option<String>, Option<String>) {
    (
        answer.string("State"),
        answer.string("StateReason"),
        answer.string("StateReasonCode"),
    )
}

/// What a resource in the phase named by `reason`/`code` reports.
fn phase(reason: &str, code: &str) -> (Option<String>, Option<String>, Option<String>) {
    (
        Some(STATE_PENDING.to_string()),
        Some(reason.to_string()),
        Some(code.to_string()),
    )
}

/// What a resource whose phases are all over reports: the settled state and NO reason at all.
fn settled() -> (Option<String>, Option<String>, Option<String>) {
    (Some(STATE_ACTIVE.to_string()), None, None)
}

/// `UpdateFunctionCode` on `name`, with the request body given.
async fn update_code(router: &MultiServiceRouter, name: &str, body: &Value) -> Answer {
    json_call(router, "PUT", &format!("{FUNCTIONS_URI}/{name}/code"), body).await
}

/// `UpdateFunctionConfiguration` on `name`, with the request body given.
async fn update_configuration(
    router: &MultiServiceRouter,
    name: &str,
    body: &Value,
) -> Answer {
    json_call(
        router,
        "PUT",
        &format!("{FUNCTIONS_URI}/{name}/configuration"),
        body,
    )
    .await
}

/// `GetFunctionConfiguration` on `name`, unqualified or at one qualifier.
async fn read_configuration(
    router: &MultiServiceRouter,
    name: &str,
    qualifier: Option<&str>,
) -> Answer {
    let uri = match qualifier {
        Some(qualifier) => {
            format!("{FUNCTIONS_URI}/{name}/configuration?Qualifier={qualifier}")
        }
        None => format!("{FUNCTIONS_URI}/{name}/configuration"),
    };
    json_call(router, "GET", &uri, &Value::Null).await
}

/// `PublishVersion` on `name`, carrying a description of its own so each call publishes a
/// configuration the function has not published yet.
async fn publish_version(router: &MultiServiceRouter, name: &str, round: u32) -> Answer {
    json_call(
        router,
        "POST",
        &format!("{FUNCTIONS_URI}/{name}/versions"),
        &json!({ "Description": format!("snapshot {round}") }),
    )
    .await
}

/// The `RevisionId` the unpublished configuration of `name` is at, read through the real
/// `GetFunctionConfiguration`.
async fn current_revision(router: &MultiServiceRouter, case: &str, name: &str) -> String {
    let answer = read_configuration(router, name, None).await;
    answer
        .string("RevisionId")
        .unwrap_or_else(|| panic!("case {case:?}: expected a RevisionId, got {}", text(&answer)))
}

/// Move every due instant of the function `name` — its activation, the completion of an update
/// in flight and the creation of each version still reporting one — by `shift`: ahead to hold
/// every window open, and back to make every close due. This is what waiting would do, without
/// waiting.
fn move_due_instants(
    engine: &Arc<engine::InMemoryEngine>,
    name: &str,
    shift: Duration,
    ahead: bool,
) {
    let state = engine.state::<ComAmazonawsLambdaAwsgirapiserviceState>();
    let mut store = state.lock();
    let function = store
        .functions
        .get_mut(name)
        .unwrap_or_else(|| panic!("expected the store to hold the function {name:?}"));
    let now = SystemTime::now();
    let moved = if ahead { now + shift } else { now - shift };
    function.active_due = moved;
    if function.last_update_due.is_some() {
        function.last_update_due = Some(moved);
    }
    for version in function.versions.values_mut() {
        if version.creating_due.is_some() {
            version.creating_due = Some(moved);
        }
    }
}

/// Create the function `name`, which must be accepted, and bring its provisioning to a close:
/// "When the code is Creating, you can't invoke or modify the function", and every row here
/// starts from a function that can be modified.
async fn given_active(
    router: &MultiServiceRouter,
    engine: &Arc<engine::InMemoryEngine>,
    name: &str,
) {
    let created = create_function(
        router,
        &json!({
            "FunctionName": name,
            "Role": ROLE,
            "Runtime": "python3.13",
            "Handler": "index.handler",
            "Code": { "ZipFile": zip_file(&package_bytes(64)) },
        }),
    )
    .await;
    assert_eq!(
        created.status,
        201,
        "setup: CreateFunction {name:?} must answer 201, got {} {}",
        created.status,
        text(&created)
    );
    move_due_instants(engine, name, HELD, false);
    let active = read_configuration(router, name, None).await;
    assert_eq!(
        active.string("State").as_deref(),
        Some(STATE_ACTIVE),
        "setup: {name:?} must be active before the row runs, got {}",
        text(&active)
    );
}

/// One row of rule 1: the shape of the code update under test.
struct Deployment {
    /// What failure messages name this row by, and the function name it runs against.
    case: &'static str,
    /// How many bytes the package it submits carries.
    package: usize,
    /// Whether it publishes a version.
    publish: bool,
    /// Whether it is a validation that persists nothing.
    dry_run: bool,
    /// How many versions the function already holds when the row runs.
    held_versions: u32,
}

impl Deployment {
    /// The `Version` the answer must name: the version a publishing update minted, and the
    /// unpublished one otherwise.
    fn version(&self) -> String {
        if self.publish {
            (self.held_versions + 1).to_string()
        } else {
            VERSION_LATEST.to_string()
        }
    }

    /// The `UpdateFunctionCode` body.
    fn body(&self) -> Value {
        json!({
            "ZipFile": zip_file(&package_bytes(self.package)),
            "Publish": self.publish,
            "DryRun": self.dry_run,
        })
    }
}

/// Every shape of deployment rule 1 covers: a plain update, one publishing the function's
/// first version, one publishing a later number, a validation that persists nothing, and
/// packages of several sizes.
const DEPLOYMENTS: &[Deployment] = &[
    Deployment {
        case: "a plain code update",
        package: 128,
        publish: false,
        dry_run: false,
        held_versions: 0,
    },
    Deployment {
        case: "a code update publishing the first version",
        package: 256,
        publish: true,
        dry_run: false,
        held_versions: 0,
    },
    Deployment {
        case: "a code update publishing version 3",
        package: 4096,
        publish: true,
        dry_run: false,
        held_versions: 2,
    },
    Deployment {
        case: "a validation that deploys nothing",
        package: 512,
        publish: false,
        dry_run: true,
        held_versions: 1,
    },
];

/// RULE 1: a deployment reports the phase it puts the identity it landed on through, that
/// identity's own ARN, and settles out of it when the clock makes the deployment due.
#[tokio::test]
async fn a_code_deployment_reports_the_window_it_opens() {
    let engine = Arc::new(engine::InMemoryEngine::new());
    let router = router_on(&engine);

    for (index, row) in DEPLOYMENTS.iter().enumerate() {
        let case = row.case;
        let name = format!("deployment-window-{index}");
        given_active(&router, &engine, &name).await;
        for round in 1..=row.held_versions {
            // "Lambda doesn't publish a version if the function's configuration and code
            // haven't changed since the last version", and what that rule compares is the
            // FUNCTION's own code and configuration — a description the publish request states
            // is not a change to it — so each held version follows a change of its own. The
            // window that change opens is brought forward rather than waited out.
            let described = json_call(
                &router,
                "PUT",
                &format!("{FUNCTIONS_URI}/{name}/configuration"),
                &json!({ "Description": format!("snapshot {round}") }),
            )
            .await;
            assert_eq!(
                described.status,
                200,
                "case {case:?}: UpdateFunctionConfiguration must answer 200, got {} {}",
                described.status,
                text(&described)
            );
            move_due_instants(&engine, &name, HELD, false);
            let published = publish_version(&router, &name, round).await;
            assert_eq!(
                published.status,
                201,
                "case {case:?}: PublishVersion must answer 201, got {} {}",
                published.status,
                text(&published)
            );
        }

        let answer = update_code(&router, &name, &row.body()).await;
        assert_eq!(
            answer.status,
            200,
            "case {case:?}: expected the deployment to be served, got {} {}",
            answer.status,
            text(&answer)
        );
        let version = row.version();
        assert_eq!(
            answer.string("Version").as_deref(),
            Some(version.as_str()),
            "case {case:?}: expected Version {version:?}, got {}",
            text(&answer)
        );
        // The ARN of the identity the deployment landed on: the function's own for an update
        // of the unpublished configuration, and the version's for one that published.
        let expected_arn = if version == VERSION_LATEST {
            function_arn(&name)
        } else {
            format!("{}:{version}", function_arn(&name))
        };
        assert_eq!(
            answer.string("FunctionArn"),
            Some(expected_arn.clone()),
            "case {case:?}: expected the ARN {expected_arn:?}, got {}",
            text(&answer)
        );
        // A version a publishing update minted is still being CREATED, and reports no status
        // for an update that was never applied to it; the unpublished configuration stays
        // settled — a code update is tracked by `LastUpdateStatus`, not by `State` — with the
        // update in flight beside it. A validation reports the restore it validated and the
        // status of the last update really performed, because it performed none.
        let (expected_phase, expected_status) = if row.publish {
            (phase(CREATING_REASON, CREATING_CODE), None)
        } else if row.dry_run {
            (
                phase(RESTORING_REASON, RESTORING_CODE),
                Some(UPDATE_SUCCESSFUL),
            )
        } else {
            (settled(), Some(UPDATE_IN_PROGRESS))
        };
        assert_eq!(
            lifecycle(&answer),
            expected_phase.clone(),
            "case {case:?}: expected the phase {expected_phase:?}, got {}",
            text(&answer)
        );
        assert_eq!(
            answer.string("LastUpdateStatus").as_deref(),
            expected_status,
            "case {case:?}: expected LastUpdateStatus {expected_status:?}, got {}",
            text(&answer)
        );

        // What a READ of that identity reports, which is where the window is observed from. A
        // validation persisted nothing, so the function stands exactly as it did.
        let qualifier = (version != VERSION_LATEST).then(|| version.clone());
        let read = read_configuration(&router, &name, qualifier.as_deref()).await;
        assert_eq!(
            read.status,
            200,
            "case {case:?}: expected 200 from the read, got {} {}",
            read.status,
            text(&read)
        );
        assert_eq!(
            lifecycle(&read),
            if row.dry_run {
                settled()
            } else {
                expected_phase.clone()
            },
            "case {case:?}: expected the read inside the window to agree with the answer, got {}",
            text(&read)
        );

        // The close is owed by the CLOCK: once it has fallen due the very next read reports a
        // settled identity, with no reason beside it and the status an applied update leaves.
        move_due_instants(&engine, &name, HELD, false);
        let closed = read_configuration(&router, &name, qualifier.as_deref()).await;
        assert_eq!(
            lifecycle(&closed),
            settled(),
            "case {case:?}: expected the identity to settle once the deployment fell due, got {}",
            text(&closed)
        );
        assert_eq!(
            closed.string("LastUpdateStatus").as_deref(),
            Some(UPDATE_SUCCESSFUL),
            "case {case:?}: expected LastUpdateStatus {UPDATE_SUCCESSFUL:?} once settled, got {}",
            text(&closed)
        );
    }
}

/// Which operation a precondition row arrives on.
#[derive(Clone, Copy)]
enum Operation {
    /// `UpdateFunctionCode`, carrying a package of its own.
    Code,
    /// `UpdateFunctionConfiguration`, carrying one member of its own.
    Configuration,
}

impl Operation {
    /// What failure messages name it by.
    fn label(self) -> &'static str {
        match self {
            Self::Code => "UpdateFunctionCode",
            Self::Configuration => "UpdateFunctionConfiguration",
        }
    }

    /// The request body, carrying `revision` as the `RevisionId` precondition.
    fn body(self, revision: &str) -> Value {
        match self {
            Self::Code => json!({
                "ZipFile": zip_file(&package_bytes(192)),
                "RevisionId": revision,
            }),
            Self::Configuration => json!({
                "Description": "a change the precondition guards",
                "RevisionId": revision,
            }),
        }
    }

    /// Send it against `name`.
    async fn send(
        self,
        router: &MultiServiceRouter,
        name: &str,
        revision: &str,
    ) -> Answer {
        match self {
            Self::Code => update_code(router, name, &self.body(revision)).await,
            Self::Configuration => {
                update_configuration(router, name, &self.body(revision)).await
            }
        }
    }
}

/// One row of rule 2: which revision the request carries, whether an update is in flight when
/// it arrives, and what it must be answered with.
struct Precondition {
    case: &'static str,
    /// Whether the revision the request carries is one the function never had.
    stale: bool,
    /// Whether a code deployment is still in flight when the request arrives.
    in_flight: bool,
    /// The status and wire error code the call must answer; `None` where it must be served.
    refusal: Option<(u16, &'static str)>,
}

/// The rows, the two conditions crossed.
const PRECONDITIONS: &[Precondition] = &[
    Precondition {
        case: "a stale revision with nothing in flight",
        stale: true,
        in_flight: false,
        refusal: Some(STALE_REVISION),
    },
    Precondition {
        case: "a stale revision while a deployment is in flight",
        stale: true,
        in_flight: true,
        refusal: Some(STALE_REVISION),
    },
    Precondition {
        case: "the current revision while a deployment is in flight",
        stale: false,
        in_flight: true,
        refusal: Some(UPDATE_CONFLICT),
    },
    Precondition {
        case: "the current revision with nothing in flight",
        stale: false,
        in_flight: false,
        refusal: None,
    },
];

/// The members a REFUSED change must leave exactly as they were: the configuration an
/// `UpdateFunctionConfiguration` would have written, the package identity an
/// `UpdateFunctionCode` would have written, and the revision either would have minted.
async fn stored_members(router: &MultiServiceRouter, name: &str) -> Vec<(String, Value)> {
    let read = read_configuration(router, name, None).await;
    let body = read.json();
    [
        "Description",
        "RevisionId",
        "CodeSha256",
        "CodeSize",
        "Role",
        "LastUpdateStatus",
    ]
    .iter()
    .map(|member| {
        (
            (*member).to_string(),
            body.get(member).cloned().unwrap_or(Value::Null),
        )
    })
    .collect()
}

/// RULE 2: the revision precondition is decided independently of the update window, on both
/// operations that take one — and a change either of them REFUSES leaves the function exactly
/// as it was.
#[tokio::test]
async fn a_stale_revision_is_refused_whatever_is_in_flight() {
    let engine = Arc::new(engine::InMemoryEngine::new());
    let router = router_on(&engine);

    for (index, row) in PRECONDITIONS.iter().enumerate() {
        for operation in [Operation::Code, Operation::Configuration] {
            let case = format!("{} on {}", row.case, operation.label());
            let name = format!("precondition-{index}-{}", operation.label().to_lowercase());
            given_active(&router, &engine, &name).await;

            // The revision is read BEFORE the window is opened, so a row that opens one still
            // carries the revision the function was at when the caller read it — which the
            // deployment then moves past, exactly as a client racing an update would.
            let revision = if row.stale {
                FOREIGN_REVISION.to_string()
            } else {
                current_revision(&router, &case, &name).await
            };
            if row.in_flight {
                let opened = update_code(
                    &router,
                    &name,
                    &json!({ "ZipFile": zip_file(&package_bytes(320)) }),
                )
                .await;
                assert_eq!(
                    opened.status,
                    200,
                    "case {case:?}: the deployment that opens the window must be served, got {} {}",
                    opened.status,
                    text(&opened)
                );
                // Held open by the stored instant, so the request below is inside it whatever
                // the host was doing while it was made.
                move_due_instants(&engine, &name, HELD, true);
            }
            // The current revision of a function whose window is open is the one the
            // deployment left it at, which is what a caller reading it now holds.
            let revision = if row.stale || !row.in_flight {
                revision
            } else {
                current_revision(&router, &case, &name).await
            };

            let before = stored_members(&router, &name).await;
            let answer = operation.send(&router, &name, &revision).await;
            match row.refusal {
                Some((status, code)) => {
                    assert_eq!(
                        (answer.status, answer.error_code()),
                        (status, code.to_string()),
                        "case {case:?}: expected {status} {code}, got {} {} {}",
                        answer.status,
                        answer.error_code(),
                        text(&answer)
                    );
                    if status == STALE_REVISION.0 {
                        assert_eq!(
                            message(&answer),
                            REVISION_SENTENCE,
                            "case {case:?}: expected the sentence {REVISION_SENTENCE:?}, got {:?}",
                            message(&answer)
                        );
                    }
                    // A refused change is not a change: nothing of the configuration it
                    // carried is stored, so a client reading the function back sees exactly
                    // what it saw before the call.
                    let after = stored_members(&router, &name).await;
                    assert_eq!(
                        after, before,
                        "case {case:?}: a refused change must leave the function as it was, \
                         got {after:?}"
                    );
                }
                None => assert_eq!(
                    answer.status,
                    200,
                    "case {case:?}: expected the change to be served, got {} {}",
                    answer.status,
                    text(&answer)
                ),
            }
        }
    }
}
