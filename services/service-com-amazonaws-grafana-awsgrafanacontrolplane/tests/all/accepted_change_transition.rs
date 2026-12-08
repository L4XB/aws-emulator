// SPDX-License-Identifier: CC0-1.0

//! The ACCEPTING half of a workspace's lifecycle rule, driven end to end through every
//! operation that starts asynchronous work on one.
//!
//! THE RULE UNDER TEST: accepting an asynchronous change on a workspace stores the
//! progressive `WorkspaceStatus` naming the work that call started and pends the return to
//! `ACTIVE` the clock then owes the record, falling due one [`LIFECYCLE_TRANSITION`] after
//! the call — and a workspace whose lifecycle is already in flight keeps the status and the
//! due instant the earlier accepted call left it, because a call that only writes to the
//! workspace does not take its place in the lifecycle.
//!
//! The crate holds that rule in ONE place
//! (`Workspace::accept_change` / `PendingTransition::returning_to_active`); these cases
//! drive it through each operation that used to spell it out for itself —
//! `CreateWorkspace`, `UpdateWorkspace`, `UpdateWorkspaceConfiguration` (both the status it
//! chooses), `AssociateLicense` and `DisassociateLicense` — so the one span, the one owed
//! status and the one in-flight guard are checked where a client can see them.
//!
//! Nothing here asserts on how long anything took: the due instant a call stored is
//! compared with instants read around that call, and a status the clock owes is waited for
//! by looking again until it holds.

use std::sync::Arc;
use std::time::{Duration, SystemTime};

use bytes::Bytes;
use serde_json::{json, Value};
use service_com_amazonaws_grafana_awsgrafanacontrolplane::state::{
    service_state, OwedChange, IN_FLIGHT_WORKSPACE_STATUSES, LIFECYCLE_TRANSITION,
    WORKSPACE_ACTIVE, WORKSPACE_CREATING, WORKSPACE_UPDATING, WORKSPACE_UPGRADING,
    WORKSPACE_VERSION_UPDATING,
};
use service_com_amazonaws_grafana_awsgrafanacontrolplane::EmulatedService;
use smithy_server_runtime::MultiServiceRouter;

/// A SigV4 credential scope naming this service: it is what routes a request here.
const SIGNED_FOR_EU_WEST_1: &str = "AWS4-HMAC-SHA256 \
     Credential=AKIDEXAMPLE/20260101/eu-west-1/grafana/aws4_request, \
     SignedHeaders=host, Signature=abc";

/// One of the two values `LicenseType` admits, the one whose association carries no Grafana
/// Labs token. Source: `smithy_query(query="shape", shape="LicenseType")`.
const ENTERPRISE_FREE_TRIAL: &str = "ENTERPRISE_FREE_TRIAL";

/// How long a case waits for a status the clock owes a workspace before giving up, and how
/// often it looks again. Nothing asserts on how long it actually took.
const CLOCK_DEADLINE: Duration = LIFECYCLE_TRANSITION.saturating_mul(120);
const POLL_INTERVAL: Duration = Duration::from_millis(25);

/// How far out a case pushes what the clock owes a workspace when it needs the workspace to
/// stay in flight: far beyond anything any case waits for, so no read materialises it.
const CLOCK_HOLD: Duration = Duration::from_secs(3_600);

/// The emulator under test: the router a client talks to, beside the one shared engine its
/// handlers write through, so a case can read the stored record back as persisted.
struct Emulator {
    router: MultiServiceRouter,
    engine: Arc<engine::InMemoryEngine>,
}

fn emulator() -> Emulator {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(EmulatedService::new(Arc::clone(&engine)));
    Emulator { router, engine }
}

/// What the emulator answered: the HTTP status and the JSON body.
struct Answer {
    status: u16,
    body: Value,
}

impl Answer {
    /// The reported `status` of the `workspace` member a workspace operation answers with.
    fn workspace_status(&self) -> &str {
        self.body["workspace"]["status"].as_str().unwrap_or_default()
    }

    /// The reported `licenseType` of that workspace, or `None` when it holds no licence.
    fn license_type(&self) -> Option<&str> {
        self.body["workspace"]["licenseType"].as_str()
    }
}

async fn control(emulator: &Emulator, method: &str, uri: &str, body: Option<Value>) -> Answer {
    let payload = body.map(|value| value.to_string()).unwrap_or_default();
    let mut builder = ::http::Request::builder()
        .method(method)
        .uri(uri)
        .header("host", "grafana.eu-west-1.amazonaws.com")
        .header("authorization", SIGNED_FOR_EU_WEST_1);
    if !payload.is_empty() {
        builder = builder.header("content-type", "application/json");
    }
    let request = builder
        .body(Bytes::from(payload))
        .expect("the test request is well formed");

    let response = emulator.router.dispatch(request).await;
    let status = response.status().as_u16();
    let bytes = response.into_body();
    let body = if bytes.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&bytes).unwrap_or_else(|error| {
            panic!(
                "{method} {uri} answered a body that is not JSON ({error}): {:?}",
                String::from_utf8_lossy(&bytes)
            )
        })
    };
    Answer { status, body }
}

async fn describe(emulator: &Emulator, id: &str) -> Answer {
    control(emulator, "GET", &format!("/workspaces/{id}"), None).await
}

/// What a call left on the stored workspace: the status it reports and the change the clock
/// owes it, with the instant that change falls due.
#[derive(Debug, Clone)]
struct Accepted {
    status: String,
    due: SystemTime,
    owed: OwedChange,
}

/// Read back what the stored workspace `id` carries, insisting the clock owes it something:
/// an accepted change must have left a transition behind.
fn accepted(emulator: &Emulator, id: &str, case: &str) -> Accepted {
    let state = service_state(&*emulator.engine).expect("the grafana store is reachable");
    let store = state.lock();
    let workspace = store
        .workspaces
        .get(id)
        .unwrap_or_else(|| panic!("case {case:?}: the store must hold the workspace {id}"));
    let pending = workspace.pending.as_ref().unwrap_or_else(|| {
        panic!(
            "case {case:?}: an accepted change must leave the clock owing the workspace a \
             further change, got status {:?} and nothing pending",
            workspace.status
        )
    });
    Accepted {
        status: workspace.status.clone(),
        due: pending.due,
        owed: pending.owed.clone(),
    }
}

/// Push what the clock owes the workspace `id` out beyond anything a case waits for, so the
/// lifecycle it is in stays in flight however long the case takes, and answer the due
/// instant written — which a later call must leave exactly where this put it.
fn hold_the_clock(emulator: &Emulator, id: &str, case: &str) -> SystemTime {
    let state = service_state(&*emulator.engine).expect("the grafana store is reachable");
    let mut store = state.lock();
    let workspace = store
        .workspaces
        .get_mut(id)
        .unwrap_or_else(|| panic!("case {case:?}: the store must hold the workspace {id}"));
    let pending = workspace
        .pending
        .as_mut()
        .unwrap_or_else(|| panic!("case {case:?}: the workspace {id} must have a change in flight"));
    pending.due = SystemTime::now() + CLOCK_HOLD;
    pending.due
}

/// Let what the clock owes the workspace `id` fall due from now on, so the next read
/// materialises it.
fn release_the_clock(emulator: &Emulator, id: &str, case: &str) {
    let state = service_state(&*emulator.engine).expect("the grafana store is reachable");
    let mut store = state.lock();
    let workspace = store
        .workspaces
        .get_mut(id)
        .unwrap_or_else(|| panic!("case {case:?}: the store must hold the workspace {id}"));
    if let Some(pending) = workspace.pending.as_mut() {
        pending.due = SystemTime::now();
    }
}

/// Look again at the workspace `id` until it reports `status`, or the deadline passes.
async fn await_status(emulator: &Emulator, id: &str, status: &str, case: &str) {
    let deadline = std::time::Instant::now() + CLOCK_DEADLINE;
    loop {
        let described = describe(emulator, id).await;
        if described.workspace_status() == status {
            return;
        }
        assert!(
            std::time::Instant::now() < deadline,
            "case {case:?}: workspace {id} never reached {status}, last read {} with {:?}",
            described.status,
            described.body
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// Create a workspace running `grafana_version` and answer its id, with nothing asserted
/// about the status it starts in: the create's own transition is a case of its own.
async fn create(emulator: &Emulator, grafana_version: &str, case: &str) -> String {
    let created = control(
        emulator,
        "POST",
        "/workspaces",
        Some(json!({
            "accountAccessType": "CURRENT_ACCOUNT",
            "permissionType": "CUSTOMER_MANAGED",
            "authenticationProviders": ["AWS_SSO"],
            "workspaceRoleArn": "arn:aws:iam::000000000000:role/GrafanaFixture",
            "grafanaVersion": grafana_version,
        })),
    )
    .await;
    assert_eq!(
        created.status, 202,
        "case {case:?}: the workspace must be created, got {} with {:?}",
        created.status, created.body
    );
    created.body["workspace"]["id"]
        .as_str()
        .unwrap_or_else(|| {
            panic!(
                "case {case:?}: CreateWorkspace must answer an id: {:?}",
                created.body
            )
        })
        .to_string()
}

/// A settled workspace running `grafana_version`: created through the API, then polled until
/// the clock has made it `ACTIVE`, so a case starts its own change from a workspace with
/// nothing in flight.
async fn active_workspace(emulator: &Emulator, grafana_version: &str, case: &str) -> String {
    let id = create(emulator, grafana_version, case).await;
    await_status(emulator, &id, WORKSPACE_ACTIVE, case).await;
    id
}

/// The one accepted call a row drives: an operation that used to spell the accept rule out
/// for itself.
#[derive(Debug)]
enum Accept {
    /// `CreateWorkspace`, which accepts the work on a record that did not exist yet.
    Create,
    /// `UpdateWorkspace`.
    Workspace,
    /// `UpdateWorkspaceConfiguration`, carrying the `grafanaVersion` the row names (and none
    /// when it names none), which is what decides the status it writes.
    Configuration { grafana_version: Option<&'static str> },
    /// `AssociateLicense`, on a workspace that holds no licence.
    AssociateLicense,
    /// `DisassociateLicense`, on a workspace that holds the licence it names.
    DisassociateLicense,
}

/// One row: the call it drives, the Grafana version the workspace runs before it, and the
/// progressive status the service must then report.
struct Row {
    case: &'static str,
    created_version: &'static str,
    accept: Accept,
    expected_status: &'static str,
}

fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "a create, which the enum names CREATING",
            created_version: "9.4",
            accept: Accept::Create,
            expected_status: WORKSPACE_CREATING,
        },
        Row {
            case: "an update of the workspace itself",
            created_version: "9.4",
            accept: Accept::Workspace,
            expected_status: WORKSPACE_UPDATING,
        },
        Row {
            case: "a configuration change naming no version",
            created_version: "9.4",
            accept: Accept::Configuration {
                grafana_version: None,
            },
            expected_status: WORKSPACE_UPDATING,
        },
        Row {
            case: "a configuration change that moves the Grafana version",
            created_version: "9.4",
            accept: Accept::Configuration {
                grafana_version: Some("10.4"),
            },
            expected_status: WORKSPACE_VERSION_UPDATING,
        },
        Row {
            case: "a licence association, which the enum names UPGRADING",
            created_version: "9.4",
            accept: Accept::AssociateLicense,
            expected_status: WORKSPACE_UPGRADING,
        },
        Row {
            case: "a licence removal, which the enum names no value for",
            created_version: "9.4",
            accept: Accept::DisassociateLicense,
            expected_status: WORKSPACE_UPDATING,
        },
    ]
}

/// Drive the row's call, answering the workspace it was accepted on and the instants either
/// side of the call, which bracket the instant the handler read.
async fn drive(emulator: &Emulator, row: &Row) -> (String, SystemTime, SystemTime) {
    let case = row.case;
    match &row.accept {
        Accept::Create => {
            let before = SystemTime::now();
            let id = create(emulator, row.created_version, case).await;
            (id, before, SystemTime::now())
        }
        Accept::Workspace => {
            let id = active_workspace(emulator, row.created_version, case).await;
            let before = SystemTime::now();
            let answered = control(
                emulator,
                "PUT",
                &format!("/workspaces/{id}"),
                Some(json!({ "workspaceDescription": case })),
            )
            .await;
            let after = SystemTime::now();
            assert_accepted(&answered, case);
            (id, before, after)
        }
        Accept::Configuration { grafana_version } => {
            let id = active_workspace(emulator, row.created_version, case).await;
            let mut body = json!({ "configuration": json!({ "was": case }).to_string() });
            if let Some(version) = grafana_version {
                body["grafanaVersion"] = json!(version);
            }
            let before = SystemTime::now();
            let answered = control(
                emulator,
                "PUT",
                &format!("/workspaces/{id}/configuration"),
                Some(body),
            )
            .await;
            let after = SystemTime::now();
            assert_accepted(&answered, case);
            (id, before, after)
        }
        Accept::AssociateLicense => {
            let id = active_workspace(emulator, row.created_version, case).await;
            let before = SystemTime::now();
            let answered = associate_license(emulator, &id).await;
            let after = SystemTime::now();
            assert_accepted(&answered, case);
            assert_eq!(
                answered.license_type(),
                Some(ENTERPRISE_FREE_TRIAL),
                "case {case:?}: the association must put the licence on the workspace, got {:?}",
                answered.license_type()
            );
            (id, before, after)
        }
        Accept::DisassociateLicense => {
            // A removal needs a workspace that HOLDS the licence, so the licence is put on
            // through the API first and its own transition settled before the removal under
            // test starts.
            let id = active_workspace(emulator, row.created_version, case).await;
            let associated = associate_license(emulator, &id).await;
            assert_accepted(&associated, case);
            release_the_clock(emulator, &id, case);
            await_status(emulator, &id, WORKSPACE_ACTIVE, case).await;
            let before = SystemTime::now();
            let answered = control(
                emulator,
                "DELETE",
                &format!("/workspaces/{id}/licenses/{ENTERPRISE_FREE_TRIAL}"),
                None,
            )
            .await;
            let after = SystemTime::now();
            assert_accepted(&answered, case);
            assert_eq!(
                answered.license_type(),
                None,
                "case {case:?}: the removal must take the licence off the workspace, got {:?}",
                answered.license_type()
            );
            (id, before, after)
        }
    }
}

async fn associate_license(emulator: &Emulator, id: &str) -> Answer {
    control(
        emulator,
        "POST",
        &format!("/workspaces/{id}/licenses/{ENTERPRISE_FREE_TRIAL}"),
        None,
    )
    .await
}

fn assert_accepted(answered: &Answer, case: &str) {
    assert_eq!(
        answered.status, 202,
        "case {case:?}: the change must be accepted, got {} with {:?}",
        answered.status, answered.body
    );
}

/// Every operation that accepts asynchronous work on a workspace leaves the SAME transition
/// behind: the progressive status naming its work, and `ACTIVE` owed one transition span
/// after the call — out of which the workspace settles on its own.
#[tokio::test]
async fn every_accepted_change_pends_the_same_return_to_active() {
    let emulator = emulator();

    for row in rows() {
        let case = row.case;
        let (id, before, after) = drive(&emulator, &row).await;
        // Read straight from the store: a read of a settled record would materialise the
        // transition under test rather than report it.
        let left = accepted(&emulator, &id, case);

        assert_eq!(
            left.status, row.expected_status,
            "case {case:?}: expected the stored status {:?}, got {:?}",
            row.expected_status, left.status
        );
        assert!(
            IN_FLIGHT_WORKSPACE_STATUSES.contains(&left.status.as_str()),
            "case {case:?}: expected a status a change in flight leaves behind, one of \
             {IN_FLIGHT_WORKSPACE_STATUSES:?}, got {:?}",
            left.status
        );
        assert_eq!(
            left.owed,
            OwedChange::Status(WORKSPACE_ACTIVE.to_string()),
            "case {case:?}: expected the clock to owe the workspace ACTIVE, got {:?}",
            left.owed
        );
        // The due instant is one span after the instant the handler read, which lies
        // between the two instants read around the call — so this bounds the SPAN the call
        // stored without timing the call itself.
        assert!(
            left.due >= before + LIFECYCLE_TRANSITION && left.due <= after + LIFECYCLE_TRANSITION,
            "case {case:?}: expected ACTIVE owed one transition span ({LIFECYCLE_TRANSITION:?}) \
             after the call, i.e. in {:?}..={:?}, got {:?}",
            before + LIFECYCLE_TRANSITION,
            after + LIFECYCLE_TRANSITION,
            left.due
        );
        // The status is reported as stored, and it is transient: released, the clock takes
        // the workspace to `ACTIVE` with nothing further called. The due instant is pushed
        // out first, so the read below reports the status the handler wrote instead of
        // racing the transition for it.
        hold_the_clock(&emulator, &id, case);
        let described = describe(&emulator, &id).await;
        assert_eq!(
            described.workspace_status(),
            row.expected_status,
            "case {case:?}: DescribeWorkspace must report {:?}, got {:?}",
            row.expected_status,
            described.workspace_status()
        );
        release_the_clock(&emulator, &id, case);
        await_status(&emulator, &id, WORKSPACE_ACTIVE, case).await;
    }
}

/// A licence call writes to a workspace without taking its place in the lifecycle: one
/// arriving while a change the service already accepted is in flight leaves the status that
/// change wrote, and the instant it falls due, exactly where they were — while the licence
/// record itself is written.
#[tokio::test]
async fn a_licence_call_leaves_an_in_flight_lifecycle_where_it_was() {
    let emulator = emulator();

    for (case, removes) in [
        ("an association on a workspace already updating", false),
        ("a removal on a workspace already updating", true),
    ] {
        let id = active_workspace(&emulator, "9.4", case).await;
        if removes {
            // The removal needs a licence to remove: put one on, and settle the transition
            // that association starts, before the update under test begins.
            assert_accepted(&associate_license(&emulator, &id).await, case);
            release_the_clock(&emulator, &id, case);
            await_status(&emulator, &id, WORKSPACE_ACTIVE, case).await;
        }

        // An update of the workspace is accepted, so the lifecycle is in flight; its due
        // instant is then pushed out, so the status stays as written however long the rest
        // of the case takes.
        let updated = control(
            &emulator,
            "PUT",
            &format!("/workspaces/{id}"),
            Some(json!({ "workspaceDescription": case })),
        )
        .await;
        assert_accepted(&updated, case);
        let held_due = hold_the_clock(&emulator, &id, case);

        let answered = if removes {
            control(
                &emulator,
                "DELETE",
                &format!("/workspaces/{id}/licenses/{ENTERPRISE_FREE_TRIAL}"),
                None,
            )
            .await
        } else {
            associate_license(&emulator, &id).await
        };
        assert_accepted(&answered, case);

        // The licence call did its own work...
        let expected_license = if removes {
            None
        } else {
            Some(ENTERPRISE_FREE_TRIAL)
        };
        assert_eq!(
            answered.license_type(),
            expected_license,
            "case {case:?}: expected the licence call to leave licenseType {expected_license:?}, \
             got {:?}",
            answered.license_type()
        );
        // ...and left the lifecycle the earlier call started untouched: the same status, and
        // the same instant the clock owes it `ACTIVE`.
        let left = accepted(&emulator, &id, case);
        assert_eq!(
            left.status, WORKSPACE_UPDATING,
            "case {case:?}: expected the workspace to keep the status the accepted update \
             wrote ({WORKSPACE_UPDATING:?}), got {:?}",
            left.status
        );
        assert_eq!(
            answered.workspace_status(),
            WORKSPACE_UPDATING,
            "case {case:?}: expected the answer to report {WORKSPACE_UPDATING:?}, got {:?}",
            answered.workspace_status()
        );
        assert_eq!(
            left.due, held_due,
            "case {case:?}: expected the change in flight to stay due at {held_due:?}, got {:?}",
            left.due
        );
        assert_eq!(
            left.owed,
            OwedChange::Status(WORKSPACE_ACTIVE.to_string()),
            "case {case:?}: expected the clock to still owe the workspace ACTIVE, got {:?}",
            left.owed
        );

        // And the workspace still settles out of that status on its own.
        release_the_clock(&emulator, &id, case);
        await_status(&emulator, &id, WORKSPACE_ACTIVE, case).await;
    }
}
