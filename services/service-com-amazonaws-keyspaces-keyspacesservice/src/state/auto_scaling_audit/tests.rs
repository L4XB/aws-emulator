// SPDX-License-Identifier: CC0-1.0

//! The Application Auto Scaling calls a table's auto scaling settings are MADE OF, as the
//! account's event history records them — driven end to end over this service's own
//! `awsJson1_0` wire, so what is asserted is what an auditing client reads.
//!
//! RULE: a call this service makes to another service's API on the CALLER'S behalf is a
//! management event of the account under the CALLED service's `eventSource` and operation,
//! attributed to the identity whose call needed it, with `invokedBy` naming this service in the
//! Region — and only a call that was actually made is recorded. Configuring a capacity's auto
//! scaling is a `RegisterScalableTarget` and the `PutScalingPolicy` that steers it, turning it
//! off is the `DeregisterScalableTarget` that retires it, and a capacity that carries no target
//! to retire is no call at all. A call of this service's OWN surface is recorded under the CQL
//! statement it runs, and one refused for a missing permission carries the denial's code and the
//! sentence the caller was answered with.
//!
//! The steps span what the rule generalises over: both capacity dimensions, a capacity turned
//! on and one turned off, a turn-off repeated on a capacity that has nothing left to retire, a
//! delete that retires what remains, and the two outcomes a configuring call can have.

use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime};

use ::serde_json::{json, Value};
use ::service_com_amazonaws_iam_awsidentitymanagementv20100508::state as iam;
use ::service_com_amazonaws_sts_awssecuritytokenservicev20110615::state as sts;
use ::service_common::management_events::{ManagementEvent, ManagementEventLog};
use ::smithy_server_runtime::MultiServiceRouter;

/// The Region every request below is signed for, and so the Region its records belong to.
const REGION: &str = "us-west-2";

/// The keyspace and table the steps configure.
const KEYSPACE: &str = "audited_ks";
const TABLE: &str = "audited_tb";

/// The role that holds this service's actions AND the Application Auto Scaling ones, the
/// session assumed from it, and the access key id that session signs with.
const PERMITTED_ROLE: &str = "keyspaces-operator";
const PERMITTED_SESSION: &str = "operator-session";
const PERMITTED_KEY_ID: &str = "ASIAEXAMPLEPERMITTED";

/// The role that holds this service's actions ALONE, with its session and key id.
const DENIED_ROLE: &str = "keyspaces-reader";
const DENIED_SESSION: &str = "reader-session";
const DENIED_KEY_ID: &str = "ASIAEXAMPLEDENIED001";

/// The name of the inline policy each role carries.
const POLICY_NAME: &str = "inline";

/// How long a seeded session lasts: an hour, STS's own default.
const SESSION_SECONDS: i32 = 3_600;

/// The `eventSource` the records of the called service carry.
const AUTO_SCALING_SOURCE: &str = "application-autoscaling.amazonaws.com";

/// How long a wait for a clock-owed status transition is given before the test gives up: far
/// longer than the span itself, so a loaded machine takes more turns of the loop rather than a
/// different answer.
const SETTLE_DEADLINE: Duration = Duration::from_secs(60);

/// How often that wait looks again.
const SETTLE_POLL: Duration = Duration::from_millis(50);

/// One emulator holding one shared engine, driven over HTTP exactly as the router does.
struct Emulator {
    router: MultiServiceRouter,
    engine: Arc<::engine::InMemoryEngine>,
}

impl Emulator {
    fn start() -> Self {
        let engine: Arc<::engine::InMemoryEngine> = Arc::new(::engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::new();
        // Signature verification is the emulator's own concern and is exercised elsewhere;
        // these requests carry a well-formed credential scope so they route, carry a Region and
        // name the access key id whose session is under test.
        router.set_request_authentication(false);
        router.register_service(crate::EmulatedService::new(Arc::clone(&engine)));
        Self { router, engine }
    }

    /// Call one operation as the session `access_key_id` names.
    async fn call_as(&self, access_key_id: &str, operation: &str, body: Value) -> (u16, Value) {
        let request = ::http::Request::builder()
            .method(::http::Method::POST)
            .uri("/")
            .header("host", format!("cassandra.{REGION}.amazonaws.com"))
            .header("content-type", "application/x-amz-json-1.0")
            .header("x-amz-target", format!("KeyspacesService.{operation}"))
            .header(
                "authorization",
                format!(
                    "AWS4-HMAC-SHA256 Credential={access_key_id}/20260101/{REGION}/cassandra/\
                     aws4_request, SignedHeaders=host;x-amz-target, Signature=abc123"
                ),
            )
            .body(::bytes::Bytes::from(
                ::serde_json::to_vec(&body).expect("the test request body serializes"),
            ))
            .expect("a well-formed test request");
        let response = self.router.dispatch(request).await;
        let status = response.status().as_u16();
        let raw = response.body();
        let parsed = if raw.is_empty() {
            Value::Null
        } else {
            ::serde_json::from_slice(raw).unwrap_or(Value::Null)
        };
        (status, parsed)
    }

    /// Every record the account's event history holds, as a lookup reports them.
    fn history(&self) -> Vec<Value> {
        let log = self.engine.state::<ManagementEventLog>();
        let held = log.lock();
        held.iter()
            .map(ManagementEvent::to_cloudtrail_event_json)
            .collect()
    }

    /// The records appended since `seen`, with the new length to carry forward.
    fn since(&self, seen: usize) -> (Vec<Value>, usize) {
        let history = self.history();
        let length = history.len();
        (history.into_iter().skip(seen).collect(), length)
    }

    /// Poll the table until the change the clock owes it has settled, or a deadline far beyond
    /// that span has passed.
    async fn wait_until_active(&self) {
        let deadline = Instant::now() + SETTLE_DEADLINE;
        loop {
            let (_, body) = self
                .call_as(
                    PERMITTED_KEY_ID,
                    "GetTable",
                    json!({"keyspaceName": KEYSPACE, "tableName": TABLE}),
                )
                .await;
            if body["status"] == json!(crate::state::TABLE_STATUS_ACTIVE) {
                return;
            }
            assert!(
                Instant::now() < deadline,
                "the table must settle into ACTIVE, last read {body}"
            );
            ::tokio::time::sleep(SETTLE_POLL).await;
        }
    }
}

/// The ARN the account holds `role` under.
fn role_arn(role: &str) -> String {
    format!("arn:aws:iam::{}:role/{role}", ::engine::emulator_account_id())
}

/// The principal ARN an assumed-role session speaks for — what a record names it by.
fn session_arn(role: &str, session: &str) -> String {
    format!(
        "arn:aws:sts::{}:assumed-role/{role}/{session}",
        ::engine::emulator_account_id()
    )
}

/// Record the role, its inline policy and the assumed-role session `access_key_id` signs with,
/// exactly as `iam:CreateRole`, `iam:PutRolePolicy` and `sts:AssumeRole` record them — including
/// the account's session directory, which is what lets a record name the session.
fn given_session(
    engine: &Arc<::engine::InMemoryEngine>,
    role: &str,
    session: &str,
    access_key_id: &str,
    actions: &[&str],
) {
    let role_arn = role_arn(role);
    let iam_store = iam::service_state(&**engine).expect("the IAM store");
    {
        let mut store = iam_store.lock();
        store.roles.insert(
            iam::name_key(role),
            ::service_com_amazonaws_iam_awsidentitymanagementv20100508::ops::types::Role {
                path: "/".to_string(),
                role_name: role.to_string(),
                role_id: format!("AROAEXAMPLE{}", role.to_uppercase()),
                arn: role_arn.clone(),
                create_date: ::aws_smithy_types::DateTime::from_secs(0),
                assume_role_policy_document: None,
                description: None,
                max_session_duration: None,
                max_signin_session_duration: None,
                permissions_boundary: None,
                tags: None,
                role_last_used: None,
                source_role_template: None,
            },
        );
        store.role_inline_policies.insert(
            iam::name_key(role),
            BTreeMap::from([(
                iam::name_key(POLICY_NAME),
                iam::InlinePolicy {
                    policy_name: POLICY_NAME.to_string(),
                    policy_document: json!({
                        "Version": "2012-10-17",
                        "Statement": [
                            {"Effect": "Allow", "Action": actions, "Resource": "*"},
                        ],
                    })
                    .to_string(),
                },
            )]),
        );
    }
    let vend = sts::NewSession {
        role_arn: Some(role_arn.clone()),
        ..sts::NewSession::new(
            sts::Identity {
                user_id: sts::role_id(&role_arn),
                account: ::engine::emulator_account_id().to_string(),
                arn: session_arn(role, session),
            },
            sts::SessionKind::AssumedRole,
            SESSION_SECONDS,
        )
    };
    let now = SystemTime::now();
    let minted = vend.into_session(access_key_id, now);
    sts::service_state(&**engine)
        .expect("the STS store")
        .lock()
        .insert(minted.clone())
        .expect("the session is recorded");
    sts::remember_audited_session(&**engine, &minted, now);
}

/// The `ResourceId` the table's scalable targets are registered under.
fn resource_id() -> String {
    crate::state::auto_scaling_resource_id(KEYSPACE, TABLE)
}

/// The `PolicyName` this service gives the policy it manages for the table.
fn policy_name() -> String {
    format!("{KEYSPACE}-{TABLE}-scaling-policy")
}

/// Settings that turn a capacity's auto scaling ON, with every member of the configuration
/// stated so the recorded document is fully determined.
fn enabled(minimum: i64, maximum: i64, target: f64) -> Value {
    json!({
        "autoScalingDisabled": false,
        "minimumUnits": minimum,
        "maximumUnits": maximum,
        "scalingPolicy": {
            "targetTrackingScalingPolicyConfiguration": {
                "targetValue": target,
                "scaleOutCooldown": 60,
                "scaleInCooldown": 30,
                "disableScaleIn": false,
            },
        },
    })
}

/// The `requestParameters` a `RegisterScalableTarget` record of `dimension` carries.
fn registered(dimension: &str, minimum: i64, maximum: i64) -> Value {
    json!({
        "serviceNamespace": crate::state::AUTO_SCALING_NAMESPACE,
        "resourceId": resource_id(),
        "scalableDimension": dimension,
        "minCapacity": minimum,
        "maxCapacity": maximum,
    })
}

/// The `requestParameters` a `PutScalingPolicy` record of `dimension` carries.
fn policy_put(dimension: &str, metric: &str, target: f64) -> Value {
    json!({
        "serviceNamespace": crate::state::AUTO_SCALING_NAMESPACE,
        "resourceId": resource_id(),
        "scalableDimension": dimension,
        "policyName": policy_name(),
        "policyType": "TargetTrackingScaling",
        "targetTrackingScalingPolicyConfiguration": {
            "targetValue": target,
            "predefinedMetricSpecification": {"predefinedMetricType": metric},
            "scaleOutCooldown": 60,
            "scaleInCooldown": 30,
            "disableScaleIn": false,
        },
    })
}

/// The `requestParameters` a `DeregisterScalableTarget` record of `dimension` carries.
fn deregistered(dimension: &str) -> Value {
    json!({
        "serviceNamespace": crate::state::AUTO_SCALING_NAMESPACE,
        "resourceId": resource_id(),
        "scalableDimension": dimension,
    })
}

/// Hold the records `appended` carries for the CALLED service to the calls `expected` names, in
/// order, and to nothing else: each under that service's `eventSource`, attributed to
/// `session_arn` with `invokedBy` naming this service in the Region.
fn assert_on_behalf_of(
    case: &str,
    appended: &[Value],
    session_arn: &str,
    expected: &[(&str, Value)],
) {
    let made: Vec<&Value> = appended
        .iter()
        .filter(|record| record["eventSource"] == json!(AUTO_SCALING_SOURCE))
        .collect();
    let names: Vec<&str> = made
        .iter()
        .map(|record| record["eventName"].as_str().unwrap_or_default())
        .collect();
    let wanted: Vec<&str> = expected.iter().map(|(name, _)| *name).collect();
    assert_eq!(
        names, wanted,
        "case {case:?}: expected the calls {wanted:?} to be recorded, got {names:?}"
    );
    for (record, (name, parameters)) in made.iter().zip(expected) {
        for (member, value) in [
            ("awsRegion", json!(REGION)),
            ("readOnly", json!(false)),
            ("requestParameters", parameters.clone()),
        ] {
            assert_eq!(
                record[member], value,
                "case {case:?}: expected {name}'s {member} {value}, got {record}"
            );
        }
        assert_eq!(
            record["userIdentity"]["arn"],
            json!(session_arn),
            "case {case:?}: expected {name} attributed to {session_arn}, got {record}"
        );
        assert_eq!(
            record["userIdentity"]["invokedBy"],
            json!(format!("cassandra.{REGION}.amazonaws.com")),
            "case {case:?}: expected {name} to name this service as the caller, got {record}"
        );
    }
}

/// The ONE record `appended` holds for this service's own surface.
fn own_record<'a>(case: &str, appended: &'a [Value]) -> &'a Value {
    let mut own = appended
        .iter()
        .filter(|record| {
            record["eventSource"] == json!(crate::service::management_events::EVENT_SOURCE)
        });
    let record = own
        .next()
        .unwrap_or_else(|| panic!("case {case:?}: expected a record of this service's own call"));
    assert!(
        own.next().is_none(),
        "case {case:?}: expected exactly one record of this service's own call, got {appended:?}"
    );
    record
}

/// RULE: every Application Auto Scaling call this service makes while configuring a table's auto
/// scaling is recorded as the CALLER's own call to that service, and a write that made no call
/// records none.
#[tokio::test]
async fn auto_scaling_writes_are_recorded_as_the_callers_calls_to_application_auto_scaling() {
    let emulator = Emulator::start();
    given_session(
        &emulator.engine,
        PERMITTED_ROLE,
        PERMITTED_SESSION,
        PERMITTED_KEY_ID,
        &["cassandra:*", "application-autoscaling:*"],
    );
    let operator = session_arn(PERMITTED_ROLE, PERMITTED_SESSION);
    let read_dimension = crate::state::TableCapacity::Read.scalable_dimension();
    let write_dimension = crate::state::TableCapacity::Write.scalable_dimension();
    let read_metric = crate::state::TableCapacity::Read.predefined_metric();
    let write_metric = crate::state::TableCapacity::Write.predefined_metric();

    let (status, body) = emulator
        .call_as(
            PERMITTED_KEY_ID,
            "CreateKeyspace",
            json!({"keyspaceName": KEYSPACE}),
        )
        .await;
    assert_eq!(
        status, 200,
        "case \"the keyspace the table lives in\": expected 200, got {status} {body}"
    );
    let (_, mut seen) = emulator.since(0);

    // A create that configures BOTH capacities: each is registered and each gets the policy
    // that steers it, so four calls are made for the caller.
    let (status, body) = emulator
        .call_as(
            PERMITTED_KEY_ID,
            "CreateTable",
            json!({
                "keyspaceName": KEYSPACE,
                "tableName": TABLE,
                "schemaDefinition": {
                    "allColumns": [
                        {"name": "pk", "type": "text"},
                        {"name": "payload", "type": "int"},
                    ],
                    "partitionKeys": [{"name": "pk"}],
                },
                "capacitySpecification": {
                    "throughputMode": "PROVISIONED",
                    "readCapacityUnits": 1,
                    "writeCapacityUnits": 1,
                },
                "autoScalingSpecification": {
                    "readCapacityAutoScaling": enabled(2, 4, 70.0),
                    "writeCapacityAutoScaling": enabled(1, 2, 55.0),
                },
            }),
        )
        .await;
    assert_eq!(
        status, 200,
        "case \"a create configuring both capacities\": expected 200, got {status} {body}"
    );
    let (appended, next) = emulator.since(seen);
    seen = next;
    assert_on_behalf_of(
        "a create configuring both capacities",
        &appended,
        &operator,
        &[
            ("RegisterScalableTarget", registered(read_dimension, 2, 4)),
            ("PutScalingPolicy", policy_put(read_dimension, read_metric, 70.0)),
            ("RegisterScalableTarget", registered(write_dimension, 1, 2)),
            ("PutScalingPolicy", policy_put(write_dimension, write_metric, 55.0)),
        ],
    );

    // A turn-off of ONE capacity deregisters that capacity's target and leaves the other's
    // alone, so exactly one call is made. The wait reads the table, which is itself a recorded
    // call, so the snapshot the step is read against is taken once the table has settled.
    emulator.wait_until_active().await;
    let (_, next) = emulator.since(seen);
    seen = next;
    let (status, body) = emulator
        .call_as(
            PERMITTED_KEY_ID,
            "UpdateTable",
            json!({
                "keyspaceName": KEYSPACE,
                "tableName": TABLE,
                "autoScalingSpecification": {
                    "writeCapacityAutoScaling": {"autoScalingDisabled": true},
                },
            }),
        )
        .await;
    assert_eq!(
        status, 200,
        "case \"the write capacity turned off\": expected 200, got {status} {body}"
    );
    let (appended, next) = emulator.since(seen);
    seen = next;
    assert_on_behalf_of(
        "the write capacity turned off",
        &appended,
        &operator,
        &[("DeregisterScalableTarget", deregistered(write_dimension))],
    );

    // The SAME turn-off again: that capacity carries no target to retire, so no call is made
    // and nothing is recorded for the called service.
    emulator.wait_until_active().await;
    let (_, next) = emulator.since(seen);
    seen = next;
    let (status, body) = emulator
        .call_as(
            PERMITTED_KEY_ID,
            "UpdateTable",
            json!({
                "keyspaceName": KEYSPACE,
                "tableName": TABLE,
                "autoScalingSpecification": {
                    "writeCapacityAutoScaling": {"autoScalingDisabled": true},
                },
            }),
        )
        .await;
    assert_eq!(
        status, 200,
        "case \"the write capacity turned off again\": expected 200, got {status} {body}"
    );
    let (appended, next) = emulator.since(seen);
    seen = next;
    assert_on_behalf_of(
        "the write capacity turned off again",
        &appended,
        &operator,
        &[],
    );

    // Deleting the table retires what is left, which is the read capacity's target alone.
    emulator.wait_until_active().await;
    let (_, next) = emulator.since(seen);
    seen = next;
    let (status, body) = emulator
        .call_as(
            PERMITTED_KEY_ID,
            "DeleteTable",
            json!({"keyspaceName": KEYSPACE, "tableName": TABLE}),
        )
        .await;
    assert_eq!(
        status, 200,
        "case \"the table deleted\": expected 200, got {status} {body}"
    );
    let (appended, _) = emulator.since(seen);
    assert_on_behalf_of(
        "the table deleted",
        &appended,
        &operator,
        &[("DeregisterScalableTarget", deregistered(read_dimension))],
    );
    assert_eq!(
        own_record("the table deleted", &appended)["eventName"],
        json!("DropTable"),
        "case \"the table deleted\": expected the record to name the statement the call ran"
    );
}

/// RULE: a configuring call refused for a missing Application Auto Scaling permission is
/// recorded under the statement it would have run, with the denial's own code and the sentence
/// the caller was answered with — and makes no call to the called service at all.
#[tokio::test]
async fn a_refused_auto_scaling_change_is_recorded_as_a_denial_and_makes_no_call() {
    let emulator = Emulator::start();
    given_session(
        &emulator.engine,
        PERMITTED_ROLE,
        PERMITTED_SESSION,
        PERMITTED_KEY_ID,
        &["cassandra:*", "application-autoscaling:*"],
    );
    given_session(
        &emulator.engine,
        DENIED_ROLE,
        DENIED_SESSION,
        DENIED_KEY_ID,
        // This service's own actions ALONE: the calls it makes for the caller are not this
        // service's to hold.
        &["cassandra:*"],
    );
    let write_dimension = crate::state::TableCapacity::Write.scalable_dimension();

    let (status, body) = emulator
        .call_as(
            PERMITTED_KEY_ID,
            "CreateKeyspace",
            json!({"keyspaceName": KEYSPACE}),
        )
        .await;
    assert_eq!(
        status, 200,
        "setup: the keyspace must be created, got {status} {body}"
    );
    let (status, body) = emulator
        .call_as(
            PERMITTED_KEY_ID,
            "CreateTable",
            json!({
                "keyspaceName": KEYSPACE,
                "tableName": TABLE,
                "schemaDefinition": {
                    "allColumns": [
                        {"name": "pk", "type": "text"},
                        {"name": "payload", "type": "int"},
                    ],
                    "partitionKeys": [{"name": "pk"}],
                },
                "capacitySpecification": {
                    "throughputMode": "PROVISIONED",
                    "readCapacityUnits": 1,
                    "writeCapacityUnits": 1,
                },
                "autoScalingSpecification": {
                    "writeCapacityAutoScaling": enabled(1, 2, 55.0),
                },
            }),
        )
        .await;
    assert_eq!(
        status, 200,
        "setup: the auto-scaled table must be created, got {status} {body}"
    );
    emulator.wait_until_active().await;
    let (_, seen) = emulator.since(0);

    let disable = json!({
        "keyspaceName": KEYSPACE,
        "tableName": TABLE,
        "autoScalingSpecification": {
            "writeCapacityAutoScaling": {"autoScalingDisabled": true},
        },
    });
    let (status, refusal) = emulator
        .call_as(DENIED_KEY_ID, "UpdateTable", disable.clone())
        .await;
    assert_eq!(
        status, 403,
        "case \"the disable a missing permission refuses\": expected 403, got {status} {refusal}"
    );
    let (appended, seen) = emulator.since(seen);
    let record = own_record("the disable a missing permission refuses", &appended);
    for (member, expected) in [
        ("eventName", json!("AlterTable")),
        ("errorCode", json!("AccessDenied")),
        ("errorMessage", refusal["message"].clone()),
        (
            "userIdentity",
            json!(session_arn(DENIED_ROLE, DENIED_SESSION)),
        ),
    ] {
        let actual = if member == "userIdentity" {
            record["userIdentity"]["arn"].clone()
        } else {
            record[member].clone()
        };
        assert_eq!(
            actual, expected,
            "case \"the disable a missing permission refuses\": expected {member} {expected}, \
             got {record}"
        );
    }
    assert_on_behalf_of(
        "the disable a missing permission refuses",
        &appended,
        &session_arn(DENIED_ROLE, DENIED_SESSION),
        &[],
    );

    // The permitted twin of that very call: served, and the deregistration it performs is
    // recorded as that session's own call to the called service.
    let (status, body) = emulator
        .call_as(PERMITTED_KEY_ID, "UpdateTable", disable)
        .await;
    assert_eq!(
        status, 200,
        "case \"the permitted twin of the refused disable\": expected 200, got {status} {body}"
    );
    let (appended, _) = emulator.since(seen);
    let record = own_record("the permitted twin of the refused disable", &appended);
    assert_eq!(
        record["eventName"],
        json!("AlterTable"),
        "case \"the permitted twin of the refused disable\": expected the statement's name, \
         got {record}"
    );
    assert!(
        record.get("errorCode").is_none_or(Value::is_null),
        "case \"the permitted twin of the refused disable\": expected no errorCode, got {record}"
    );
    assert_on_behalf_of(
        "the permitted twin of the refused disable",
        &appended,
        &session_arn(PERMITTED_ROLE, PERMITTED_SESSION),
        &[("DeregisterScalableTarget", deregistered(write_dimension))],
    );
}
