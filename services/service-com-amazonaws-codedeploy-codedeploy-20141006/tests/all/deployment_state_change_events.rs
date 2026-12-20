// SPDX-License-Identifier: CC0-1.0

//! What a deployment ANNOUNCES on the account's event bus: the CodeDeploy
//! deployment state-change event each state it reaches is published as, read where
//! a client reads it — off the Amazon SQS queue the matching rule targets.
//!
//! The RULE asserted here: every state a deployment REACHES is published once onto
//! the account's default event bus under the `source` `aws.codedeploy` and the
//! `detail-type` `CodeDeploy Deployment State-change Notification`, carrying the
//! deployment's identity in `detail` — its `deploymentId`, its `application`, the
//! `deploymentGroup` it ran against and its own `region` — with the `state` it
//! reached, and naming the application and the deployment group in the envelope's
//! `resources`; a rule on that bus whose `EventPattern` matches then delivers it to
//! that rule's targets, and a rule that matches something else receives none of
//! them.
//!
//! The rows span what the rule generalises over rather than one recorded
//! deployment: WHICH state the deployment reaches (its start, and each of the
//! outcomes it can hold — success, failure, and the stop a caller asks for, which
//! has its own test below because it needs a deployment held in flight), and WHICH
//! compute platform it runs on, because nothing about the announcement is a
//! platform's.
//!
//! EventBridge and Amazon SQS are mounted BESIDE CodeDeploy on the SAME engine, the
//! way the assembled emulator runs them, so the publication travels the real
//! in-process callback, through the real bus, to a real queue: nothing here reads
//! the publisher's own queue to decide whether delivery happened.

use std::time::{Duration, Instant};

use serde_json::{json, Value};
use service_com_amazonaws_codedeploy_codedeploy_20141006 as codedeploy;

use crate::codedeploy_lifecycle::{
    all_at_once_config, require_platform_members, s3_revision, terminal_deployment, Emulator,
};

/// The Region every call below is signed for, which is therefore the Region the
/// deployments run in and the Region their events are published in.
const REGION: &str = "us-east-1";

/// The `source`, the `detail-type` and the bus a CodeDeploy deployment state
/// change travels on, spelled out here rather than imported from the service
/// crate, so a wrong constant in the implementation cannot make this suite pass.
const EVENT_SOURCE: &str = "aws.codedeploy";
const DETAIL_TYPE: &str = "CodeDeploy Deployment State-change Notification";
const DEFAULT_BUS: &str = "default";

/// The service role every deployment group here is created with; CodeDeploy only
/// stores it.
const SERVICE_ROLE: &str = "arn:aws:iam::123456789012:role/CodeDeployRole";

/// The service principal EventBridge delivers to an SQS target as, which the
/// queue's own policy has to allow the send for.
const EVENTS_PRINCIPAL: &str = "events.amazonaws.com";

/// How long a case waits for an event the clock's own transitions owe, and how
/// often it looks. Generous: the publish follows the transition that owed it, and
/// nothing here asserts on how long either took.
const DELIVERY_DEADLINE: Duration = Duration::from_secs(60);
/// See [`DELIVERY_DEADLINE`].
const DELIVERY_INTERVAL: Duration = Duration::from_millis(25);

/// One SQS call that must succeed, answering its parsed body.
async fn sqs(emulator: &Emulator, operation: &str, body: Value) -> Value {
    let (status, parsed) = emulator.sqs_json(REGION, operation, body).await;
    assert_eq!(
        status, 200,
        "setup: SQS {operation} must succeed, got {status} with {parsed:?}"
    );
    parsed
}

/// One EventBridge call that must succeed, answering its parsed body.
async fn events(emulator: &Emulator, operation: &str, body: Value) -> Value {
    let (status, parsed) = emulator.events_json(REGION, operation, body).await;
    assert_eq!(
        status, 200,
        "setup: EventBridge {operation} must succeed, got {status} with {parsed:?}"
    );
    parsed
}

/// Create the queue `name` with its own policy allowing EventBridge the send — the
/// grant AWS documents for a queue a rule delivers to, and what a queue needs to
/// receive anything at all — answering its url and the ARN a rule names it by.
async fn given_queue(emulator: &Emulator, name: &str) -> (String, String) {
    let created = sqs(emulator, "CreateQueue", json!({"QueueName": name})).await;
    let url = created["QueueUrl"]
        .as_str()
        .unwrap_or_else(|| panic!("setup: CreateQueue({name}) answered no QueueUrl: {created}"))
        .to_string();
    let attributes = sqs(
        emulator,
        "GetQueueAttributes",
        json!({"QueueUrl": &url, "AttributeNames": ["QueueArn"]}),
    )
    .await;
    let arn = attributes["Attributes"]["QueueArn"]
        .as_str()
        .unwrap_or_else(|| panic!("setup: the queue {name} reported no QueueArn: {attributes}"))
        .to_string();
    let policy = json!({
        "Version": "2012-10-17",
        "Statement": [{
            "Sid": "AllowEventBridgeDelivery",
            "Effect": "Allow",
            "Principal": {"Service": EVENTS_PRINCIPAL},
            "Action": "sqs:SendMessage",
            "Resource": &arn,
        }],
    })
    .to_string();
    sqs(
        emulator,
        "SetQueueAttributes",
        json!({"QueueUrl": &url, "Attributes": {"Policy": policy}}),
    )
    .await;
    (url, arn)
}

/// An ENABLED rule on the default bus carrying `pattern`, targeting the queue at
/// `queue_arn`.
async fn given_rule(emulator: &Emulator, name: &str, pattern: &Value, queue_arn: &str) {
    events(
        emulator,
        "PutRule",
        json!({
            "Name": name,
            "EventBusName": DEFAULT_BUS,
            "EventPattern": pattern.to_string(),
            "State": "ENABLED",
        }),
    )
    .await;
    let targeted = events(
        emulator,
        "PutTargets",
        json!({
            "Rule": name,
            "EventBusName": DEFAULT_BUS,
            "Targets": [{"Id": "the-queue", "Arn": queue_arn}],
        }),
    )
    .await;
    assert_eq!(
        targeted["FailedEntryCount"],
        json!(0),
        "setup: every target of {name:?} must be accepted, got {targeted}"
    );
}

/// The pattern that selects every deployment state change of this service.
fn state_change_pattern() -> Value {
    json!({"source": [EVENT_SOURCE], "detail-type": [DETAIL_TYPE]})
}

/// Everything waiting on the queue at `url`, removed from it as it is read, so a
/// later look reports what arrived AFTER this one rather than re-reading what the
/// queue is holding invisible.
async fn drain(emulator: &Emulator, url: &str) -> Vec<Value> {
    let received = sqs(
        emulator,
        "ReceiveMessage",
        json!({"QueueUrl": url, "MaxNumberOfMessages": 10}),
    )
    .await;
    let mut envelopes = Vec::new();
    for message in received["Messages"].as_array().cloned().unwrap_or_default() {
        let body = message["Body"].as_str().unwrap_or_default();
        envelopes.push(serde_json::from_str::<Value>(body).unwrap_or(Value::Null));
        if let Some(handle) = message["ReceiptHandle"].as_str() {
            sqs(
                emulator,
                "DeleteMessage",
                json!({"QueueUrl": url, "ReceiptHandle": handle}),
            )
            .await;
        }
    }
    envelopes
}

/// Collect envelopes off the queue at `url` until `wanted` have arrived or
/// [`DELIVERY_DEADLINE`] passes.
async fn collect(emulator: &Emulator, case: &str, url: &str, wanted: usize) -> Vec<Value> {
    let deadline = Instant::now() + DELIVERY_DEADLINE;
    let mut arrived: Vec<Value> = Vec::new();
    while arrived.len() < wanted {
        arrived.extend(drain(emulator, url).await);
        if arrived.len() >= wanted {
            break;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected {wanted} state-change event(s) on {url}, got {arrived:?}"
        );
        tokio::time::sleep(DELIVERY_INTERVAL).await;
    }
    arrived
}

/// The ARNs the envelope of a deployment of `application`/`group` must name, in
/// the forms the CodeDeploy User Guide gives for those two resources.
fn expected_resources(application: &str, group: &str) -> Value {
    let account = engine::EMULATOR_ACCOUNT_ID;
    json!([
        format!("arn:aws:codedeploy:{REGION}:{account}:application:{application}"),
        format!("arn:aws:codedeploy:{REGION}:{account}:deploymentgroup:{application}/{group}"),
    ])
}

/// Assert the envelope and the `detail` of one announced state change.
fn assert_envelope(
    case: &str,
    envelope: &Value,
    application: &str,
    group: &str,
    deployment_id: &str,
    state: &str,
) {
    for (pointer, expected) in [
        ("/source", json!(EVENT_SOURCE)),
        ("/detail-type", json!(DETAIL_TYPE)),
        ("/account", json!(engine::EMULATOR_ACCOUNT_ID)),
        ("/region", json!(REGION)),
        ("/resources", expected_resources(application, group)),
        ("/detail/region", json!(REGION)),
        ("/detail/application", json!(application)),
        ("/detail/deploymentGroup", json!(group)),
        ("/detail/deploymentId", json!(deployment_id)),
        ("/detail/state", json!(state)),
    ] {
        let actual = envelope.pointer(pointer).cloned().unwrap_or(Value::Null);
        assert_eq!(
            actual, expected,
            "case {case:?}: expected {pointer} to be {expected}, got {actual} in {envelope}"
        );
    }
}

/// The states, in the order they arrived, of the envelopes of `deployment_id`.
fn states_of(delivered: &[Value], deployment_id: &str) -> Vec<String> {
    delivered
        .iter()
        .filter(|envelope| envelope.pointer("/detail/deploymentId") == Some(&json!(deployment_id)))
        .map(|envelope| {
            envelope
                .pointer("/detail/state")
                .and_then(Value::as_str)
                .unwrap_or("<missing>")
                .to_string()
        })
        .collect()
}

/// Create an application and a deployment group of `platform` on it, answering the
/// group's name.
async fn given_group(emulator: &Emulator, application: &str, platform: &str, extras: &Value) {
    emulator
        .ok(
            "CreateApplication",
            json!({"applicationName": application, "computePlatform": platform}),
        )
        .await;
    let mut request = json!({
        "applicationName": application,
        "deploymentGroupName": group_name(application),
        "serviceRoleArn": SERVICE_ROLE,
    });
    for (member, value) in extras.as_object().cloned().unwrap_or_default() {
        request[member] = value;
    }
    require_platform_members(platform, &mut request);
    emulator.ok("CreateDeploymentGroup", request).await;
}

/// The one deployment group of `application`, so a row's group is named from its
/// own application and no row deploys to another row's group.
fn group_name(application: &str) -> String {
    format!("{application}-dg")
}

/// Create a deployment of `application`'s group, answering its id.
async fn create_deployment(emulator: &Emulator, application: &str, platform: &str) -> String {
    let mut request = json!({
        "applicationName": application,
        "deploymentGroupName": group_name(application),
        "revision": s3_revision("state-change-bucket", "app.zip"),
    });
    if let Some(config) = all_at_once_config(platform) {
        request["deploymentConfigName"] = json!(config);
    }
    emulator.ok("CreateDeployment", request).await["deploymentId"]
        .as_str()
        .unwrap_or_else(|| panic!("CreateDeployment({application}) answered no deploymentId"))
        .to_string()
}

/// RULE: every state a deployment reaches — its start, then its outcome — is
/// published once as a CodeDeploy deployment state-change event naming that
/// deployment's identity, and delivered to the rule that matches it; a rule for
/// another service's events receives none of them.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn each_state_a_deployment_reaches_reaches_the_rule_that_matches_it() {
    /// One row: the application it deploys, the platform it runs on, the group
    /// members that decide its outcome, and the states it must announce in order.
    ///
    /// A group that resolves at least one deployment target ends `Succeeded`, one
    /// that resolves none ends `Failed` (see `codedeploy_deployment_outcome`).
    struct Row {
        case: &'static str,
        application: &'static str,
        platform: &'static str,
        extras: Value,
        outcome: &'static str,
        states: &'static [&'static str],
    }

    let rows = vec![
        Row {
            case: "a Lambda deployment that succeeds",
            application: "state-change-lambda",
            platform: "Lambda",
            extras: json!({}),
            outcome: "Succeeded",
            states: &["START", "SUCCESS"],
        },
        Row {
            case: "an Amazon ECS deployment that succeeds",
            application: "state-change-ecs",
            platform: "ECS",
            extras: json!({"ecsServices": [{"clusterName": "cluster", "serviceName": "web"}]}),
            outcome: "Succeeded",
            states: &["START", "SUCCESS"],
        },
        Row {
            case: "an EC2/on-premises deployment that fails",
            application: "state-change-server",
            platform: "Server",
            extras: json!({}),
            outcome: "Failed",
            states: &["START", "FAILURE"],
        },
    ];

    let emulator = Emulator::with_event_bus_and_sqs();
    let (matching_url, matching_arn) = given_queue(&emulator, "deployment-state-changes").await;
    let (other_url, other_arn) = given_queue(&emulator, "unrelated-events").await;
    given_rule(
        &emulator,
        "codedeploy-state-changes",
        &state_change_pattern(),
        &matching_arn,
    )
    .await;
    given_rule(
        &emulator,
        "another-services-events",
        &json!({"source": ["aws.ecs"], "detail-type": ["ECS Task State Change"]}),
        &other_arn,
    )
    .await;

    // Every row deploys to its OWN group, so the deployments run side by side and
    // none is refused for a group that is already running one.
    let mut deployed: Vec<(&Row, String)> = Vec::new();
    for row in &rows {
        given_group(&emulator, row.application, row.platform, &row.extras).await;
        let deployment_id = create_deployment(&emulator, row.application, row.platform).await;
        deployed.push((row, deployment_id));
    }

    // Each deployment reaches the outcome its row states, read back through the
    // reader a polling client uses: one record, reported two ways.
    for (row, deployment_id) in &deployed {
        let info = terminal_deployment(&emulator, deployment_id, row.case).await;
        assert_eq!(
            info["status"].as_str(),
            Some(row.outcome),
            "case {:?}: expected the deployment to end {}, got {info:?}",
            row.case,
            row.outcome
        );
    }

    let wanted: usize = rows.iter().map(|row| row.states.len()).sum();
    let delivered = collect(&emulator, "every row", &matching_url, wanted).await;

    for (row, deployment_id) in &deployed {
        let states = states_of(&delivered, deployment_id);
        assert_eq!(
            states,
            row.states.iter().map(ToString::to_string).collect::<Vec<_>>(),
            "case {:?}: expected the states {:?} of {deployment_id}, got {states:?} among \
             {delivered:?}",
            row.case,
            row.states
        );
        for state in row.states {
            let announced: Vec<&Value> = delivered
                .iter()
                .filter(|envelope| {
                    envelope.pointer("/detail/deploymentId") == Some(&json!(deployment_id))
                        && envelope.pointer("/detail/state") == Some(&json!(state))
                })
                .collect();
            assert_eq!(
                announced.len(),
                1,
                "case {:?}: expected exactly one {state} event for {deployment_id}, got \
                 {announced:?}",
                row.case
            );
            assert_envelope(
                row.case,
                announced[0],
                row.application,
                &group_name(row.application),
                deployment_id,
                state,
            );
        }
    }

    // The rule that cannot match this service's events received none of them.
    let withheld = drain(&emulator, &other_url).await;
    assert!(
        withheld.is_empty(),
        "a rule for another service's events must receive none of these, got {withheld:?}"
    );

    // And nothing is left owed: every queued state change was published by the
    // pass that owed it.
    let owed = codedeploy::state::service_state(&*emulator.engine)
        .expect("the shared in-memory store is reachable")
        .lock()
        .pending_state_change_event_count();
    assert_eq!(
        owed, 0,
        "every queued state change must have been published, got {owed} waiting"
    );
}

/// RULE, the third outcome: the stop a caller asks for is a state the deployment
/// reaches like any other, so it is announced as a `STOP` state change of that
/// deployment.
///
/// The group TERMINATES its original instances after a 60-minute wait, which holds
/// every deployment to it open, so the deployment is still in flight when the stop
/// arrives — the window is closed by this test's own call and never by how fast the
/// host ran.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_stopped_deployment_announces_its_stop() {
    let case = "a deployment a caller stopped";
    let application = "state-change-stops";
    let emulator = Emulator::with_event_bus_and_sqs();
    let (url, queue_arn) = given_queue(&emulator, "stopped-deployment-events").await;
    given_rule(
        &emulator,
        "codedeploy-state-changes",
        &state_change_pattern(),
        &queue_arn,
    )
    .await;

    let extras = json!({
        "deploymentStyle": {
            "deploymentType": "BLUE_GREEN",
            "deploymentOption": "WITH_TRAFFIC_CONTROL",
        },
        "blueGreenDeploymentConfiguration": {
            "terminateBlueInstancesOnDeploymentSuccess": {
                "action": "TERMINATE",
                "terminationWaitTimeInMinutes": 60,
            },
            // A configuration a group may carry has to state when the replacement
            // environment takes traffic; rerouting it straight away leaves this
            // case about the termination wait alone.
            "deploymentReadyOption": {
                "actionOnTimeout": "CONTINUE_DEPLOYMENT",
                "waitTimeInMinutes": 0,
            },
        },
        "ec2TagFilters": [{"Key": "Name", "Value": "web", "Type": "KEY_AND_VALUE"}],
    });
    given_group(&emulator, application, "Server", &extras).await;
    let deployment_id = create_deployment(&emulator, application, "Server").await;

    // The stop is asked for once the deployment has STARTED, so both states this
    // case waits for are states it really reached: a deployment stopped before the
    // clock started it never reached its start at all.
    let started = crate::codedeploy_lifecycle::poll_deployment_until(
        &emulator,
        &deployment_id,
        case,
        DELIVERY_DEADLINE,
        |info| info["status"].as_str() != Some("Created"),
    )
    .await;
    assert_eq!(
        started["status"].as_str(),
        Some("InProgress"),
        "case {case:?}: a started deployment held open by its termination wait is InProgress: \
         {started:?}"
    );

    let stopped = emulator
        .ok("StopDeployment", json!({"deploymentId": &deployment_id}))
        .await;
    assert_eq!(
        stopped["status"].as_str(),
        Some("Succeeded"),
        "case {case:?}: the stop must have taken effect, got {stopped:?}"
    );
    let info = terminal_deployment(&emulator, &deployment_id, case).await;
    assert_eq!(
        info["status"].as_str(),
        Some("Stopped"),
        "case {case:?}: a stopped deployment lands Stopped: {info:?}"
    );

    // The start the clock owed it, then the stop: both states it reached.
    let delivered = collect(&emulator, case, &url, 2).await;
    let states = states_of(&delivered, &deployment_id);
    assert_eq!(
        states,
        vec!["START".to_string(), "STOP".to_string()],
        "case {case:?}: expected the states of {deployment_id} to be START then STOP, got \
         {states:?} among {delivered:?}"
    );
    let stop = delivered
        .iter()
        .find(|envelope| envelope.pointer("/detail/state") == Some(&json!("STOP")))
        .unwrap_or_else(|| panic!("case {case:?}: no STOP event among {delivered:?}"));
    assert_envelope(
        case,
        stop,
        application,
        &group_name(application),
        &deployment_id,
        "STOP",
    );
}
