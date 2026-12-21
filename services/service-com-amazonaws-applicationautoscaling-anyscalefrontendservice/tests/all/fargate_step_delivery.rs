// SPDX-License-Identifier: CC0-1.0

//! An alarm-driven step scaling policy over an ECS service on FARGATE capacity, down to the
//! tasks the step adds really running.
//!
//! RULE: an alarm's move into `ALARM` executes the actions that state names — `AlarmActions`
//! are "the actions to execute when this alarm transitions to the ALARM state from any other
//! state" (`PutMetricAlarmInput$AlarmActions`) — so the `StepScaling` policy whose `PolicyARN`
//! is one of them is executed, applies its step to the capacity of the target it was put on
//! ("ChangeInCapacity" being a change "by the specified number",
//! `StepScalingPolicyConfiguration$AdjustmentType`), and the service that OWNS that capacity
//! then provides it: `ecs:service:DesiredCount` is "the task count of an ECS service"
//! (`RegisterScalableTargetRequest$ScalableDimension`), and `Service$runningCount` is "the
//! number of tasks in the cluster that are in the RUNNING state", so the count the step raised
//! is a count of tasks that RUN. The movement is recorded as a scaling activity whose `Cause`
//! "describes what caused the scaling activity to happen" (`ScalingActivity$Cause`) by naming
//! the alarm and the policy.
//!
//! What this suite pins that no other one beside it does is the capacity the movement lands on:
//! `FARGATE` is "capacity Amazon Web Services manages" — "the FARGATE launch type runs your
//! tasks on Fargate On-Demand infrastructure" (`CreateServiceRequest$launchType`) — so NO
//! container instance is registered into the cluster, and the tasks the step adds still have to
//! come up. The suites that drive the same chain over the EC2 launch type read the count off
//! capacity a client registered; here the count is backed by capacity Amazon ECS owns.
//!
//! The rows differ along what the rule generalises over: the capacity the movement starts from
//! and the size of the step applied to it — a step smaller than the starting count, one equal to
//! it, and one larger than it — each inside the window the target is registered with, so no row's
//! movement is held at a bound.
//!
//! Every leg goes through the front door a client uses — the network through Amazon EC2, the role
//! through IAM, the cluster, revision and service through Amazon ECS, the target and the policy
//! through Application Auto Scaling, the alarm and the datapoints through CloudWatch — and every
//! value asserted is read back with `DescribeServices`, `DescribeAlarms` and
//! `DescribeScalingActivities`.

use std::time::{Duration, Instant};

use serde_json::{json, Value};

use crate::emulator::{alarm_triggered_cause, describes_the_trigger, Emulator, REGION};

/// The scalable target's namespace and dimension: "ecs:service:DesiredCount — The task count of
/// an ECS service" (`RegisterScalableTargetRequest$ScalableDimension`).
const NAMESPACE: &str = "ecs";
const DIMENSION: &str = "ecs:service:DesiredCount";

/// The window every row's target is registered with: both bounds leave every row's step room.
const MIN_CAPACITY: i64 = 1;
const MAX_CAPACITY: i64 = 8;

/// The cluster, the service and the task-definition family of every row. Each row drives its own
/// emulator, so the names are the same from row to row.
const CLUSTER: &str = "fargatestep";
const SERVICE: &str = "web";
const FAMILY: &str = "fargatestep-task";
const CONTAINER: &str = "app";

/// The policy the alarm executes, and the alarm that executes it.
const POLICY: &str = "fargate-out";
const ALARM: &str = "fargate-load-high";

/// The series the client publishes into, in a namespace a client may publish to itself, and the
/// threshold its datapoints are compared against.
const METRIC_NAMESPACE: &str = "Emulator/FargateStepDelivery";
const METRIC_NAME: &str = "Load";
const DIMENSION_NAME: &str = "Service";
const THRESHOLD: f64 = 50.0;
/// How far past the threshold every published datapoint is, which puts it in the one step below.
const BREACH: f64 = 25.0;

/// The alarm's evaluation cadence, in seconds: the shortest CloudWatch grades an alarm on —
/// "Valid values are 10, 20, 30, and any multiple of 60" (`PutMetricAlarmInput$Period`).
const ALARM_PERIOD_SECS: i32 = 10;

/// `StateValue` of an alarm that has graded a breaching datapoint.
const ALARM_STATE: &str = "ALARM";

/// How long a leg that expects something to move keeps looking, and how often it looks.
///
/// Nothing in the emulator sleeps for a leg: each poll is the TEST waiting for what the clock owes
/// (the tasks coming up, the alarm's evaluation, the execution that follows, the capacity the
/// owning service then runs), and each poll stops the instant its own condition holds — so the
/// deadline only turns a leg that never arrives into a failure rather than a hang, and is
/// generous enough that a loaded host cannot fail a leg that does arrive.
const LEG_WAIT: Duration = Duration::from_secs(120);
/// See [`LEG_WAIT`].
const LEG_POLL: Duration = Duration::from_millis(200);

/// One row: the count the service is created wanting, and the step the policy applies to it.
struct Row {
    case: &'static str,
    starting: i64,
    adjustment: i64,
}

/// The rows: a step smaller than the starting count, one equal to it, and one larger than it.
const ROWS: &[Row] = &[
    Row {
        case: "a one-task service scaled out by one",
        starting: 1,
        adjustment: 1,
    },
    Row {
        case: "a two-task service scaled out by two",
        starting: 2,
        adjustment: 2,
    },
    Row {
        case: "a one-task service scaled out by three",
        starting: 1,
        adjustment: 3,
    },
];

/// The three identity members of the row's `ecs` scalable target.
fn target() -> Value {
    json!({
        "ServiceNamespace": NAMESPACE,
        "ResourceId": format!("service/{CLUSTER}/{SERVICE}"),
        "ScalableDimension": DIMENSION,
    })
}

/// The dimension list the published series and the alarm both name it by.
fn dimension_list() -> Value {
    json!([{ "Name": DIMENSION_NAME, "Value": SERVICE }])
}

/// One Amazon EC2 call that must answer 200, read for the text of its first `<name>` element.
async fn ec2_element(
    emulator: &Emulator,
    action: &str,
    params: &[(&str, &str)],
    name: &str,
    case: &str,
) -> String {
    let (status, body) = emulator.call_ec2(action, params).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected Amazon EC2 to answer {action} with 200, got {status} {body}"
    );
    crate::emulator::xml_element(&body, name)
        .unwrap_or_else(|| panic!("case {case:?}: expected a <{name}> in {body}"))
}

/// One Amazon EC2 call that must answer 200 and whose answer nothing is read out of.
async fn ec2_ok(emulator: &Emulator, action: &str, params: &[(&str, &str)], case: &str) {
    let (status, body) = emulator.call_ec2(action, params).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected Amazon EC2 to answer {action} with 200, got {status} {body}"
    );
}

/// One Amazon ECS call that must answer 200.
async fn ecs_ok(emulator: &Emulator, operation: &str, request: Value, case: &str) -> Value {
    let (status, body) = emulator.call_ecs(operation, request).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected Amazon ECS to answer {operation} with 200, got {status} {body:?}"
    );
    body
}

/// A PUBLIC subnet of a network of the account, created through Amazon EC2's own API: an `awsvpc`
/// task is allocated its own network interface in the subnet its placement names, and the route
/// its subnet carries to an internet gateway is the path the container image is fetched over —
/// "to use an internet gateway, your subnet's route table must contain a route that directs
/// internet-bound traffic to the internet gateway" (Amazon VPC User Guide).
async fn given_public_subnet(emulator: &Emulator, case: &str) -> String {
    let vpc = ec2_element(emulator, "CreateVpc", &[("CidrBlock", "10.91.0.0/24")], "vpcId", case)
        .await;
    let zone = format!("{REGION}a");
    let subnet = ec2_element(
        emulator,
        "CreateSubnet",
        &[
            ("VpcId", vpc.as_str()),
            ("CidrBlock", "10.91.0.0/28"),
            ("AvailabilityZone", zone.as_str()),
        ],
        "subnetId",
        case,
    )
    .await;
    let gateway = ec2_element(emulator, "CreateInternetGateway", &[], "internetGatewayId", case)
        .await;
    ec2_ok(
        emulator,
        "AttachInternetGateway",
        &[
            ("InternetGatewayId", gateway.as_str()),
            ("VpcId", vpc.as_str()),
        ],
        case,
    )
    .await;
    let route_table =
        ec2_element(emulator, "CreateRouteTable", &[("VpcId", vpc.as_str())], "routeTableId", case)
            .await;
    ec2_ok(
        emulator,
        "AssociateRouteTable",
        &[
            ("RouteTableId", route_table.as_str()),
            ("SubnetId", subnet.as_str()),
        ],
        case,
    )
    .await;
    ec2_ok(
        emulator,
        "CreateRoute",
        &[
            ("RouteTableId", route_table.as_str()),
            ("DestinationCidrBlock", "0.0.0.0/0"),
            ("GatewayId", gateway.as_str()),
        ],
        case,
    )
    .await;
    subnet
}

/// The task execution role the revision names — "the task execution role that grants the Amazon
/// ECS container agent permission to make Amazon Web Services API calls on your behalf"
/// (`TaskDefinition$executionRoleArn`) — created through IAM's own API with the trust policy a
/// task role carries.
async fn given_execution_role(emulator: &Emulator, case: &str) -> String {
    let document = json!({
        "Version": "2012-10-17",
        "Statement": [{
            "Effect": "Allow",
            "Principal": { "Service": "ecs-tasks.amazonaws.com" },
            "Action": "sts:AssumeRole",
        }],
    })
    .to_string();
    let (status, body) = emulator
        .call_iam(
            "CreateRole",
            &[
                ("RoleName", "fargatestep-execution"),
                ("AssumeRolePolicyDocument", document.as_str()),
            ],
        )
        .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected IAM to answer CreateRole with 200, got {status} {body}"
    );
    crate::emulator::xml_element(&body, "Arn")
        .unwrap_or_else(|| panic!("case {case:?}: expected an <Arn> in {body}"))
}

/// The estate one row scales: the public subnet, the execution role, the cluster, a revision the
/// Fargate launch type admits, and the service created wanting `starting` tasks.
///
/// Nothing is registered INTO the cluster: "The FARGATE launch type runs your tasks on Fargate
/// On-Demand infrastructure" (`CreateServiceRequest$launchType`), so the capacity is Amazon ECS's
/// own.
async fn given_fargate_estate(emulator: &Emulator, row: &Row) {
    let case = row.case;
    let subnet = given_public_subnet(emulator, case).await;
    let role = given_execution_role(emulator, case).await;
    ecs_ok(emulator, "CreateCluster", json!({"clusterName": CLUSTER}), case).await;
    ecs_ok(
        emulator,
        "RegisterTaskDefinition",
        json!({
            "family": FAMILY,
            // "For Amazon ECS tasks on Fargate, the awsvpc network mode is required"
            // (`RegisterTaskDefinitionRequest$networkMode`), beside a task size of the Fargate
            // catalog.
            "networkMode": "awsvpc",
            "requiresCompatibilities": ["FARGATE"],
            "cpu": "256",
            "memory": "512",
            "executionRoleArn": role,
            "containerDefinitions": [{
                "name": CONTAINER,
                "image": "public.ecr.aws/docker/library/busybox:1.36",
                "essential": true,
                "command": ["sh", "-c", "sleep 3600"],
            }],
        }),
        case,
    )
    .await;
    ecs_ok(
        emulator,
        "CreateService",
        json!({
            "cluster": CLUSTER,
            "serviceName": SERVICE,
            "taskDefinition": FAMILY,
            "launchType": "FARGATE",
            "desiredCount": row.starting,
            "networkConfiguration": {
                "awsvpcConfiguration": {
                    "subnets": [subnet],
                    // The task's own public address, which is what makes the internet gateway
                    // its subnet routes through a path to the image's registry.
                    "assignPublicIp": "ENABLED",
                },
            },
        }),
        case,
    )
    .await;
}

/// Register the target the policy is put on.
async fn register(emulator: &Emulator, case: &str) {
    let mut request = target();
    request["MinCapacity"] = json!(MIN_CAPACITY);
    request["MaxCapacity"] = json!(MAX_CAPACITY);
    let (status, body) = emulator.call("RegisterScalableTarget", request).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected RegisterScalableTarget to answer 200, got {status} {body:?}"
    );
}

/// Put the row's `StepScaling` policy and answer its `PolicyARN` — "the Amazon Resource Name
/// (ARN) of the resulting scaling policy" (`PutScalingPolicyResponse$PolicyARN`), which is what
/// the alarm's action list names.
async fn put_step_policy(emulator: &Emulator, row: &Row) -> String {
    let case = row.case;
    let mut request = target();
    request["PolicyName"] = json!(POLICY);
    request["PolicyType"] = json!("StepScaling");
    request["StepScalingPolicyConfiguration"] = json!({
        "AdjustmentType": "ChangeInCapacity",
        "MetricAggregationType": "Maximum",
        // Nothing here breaches twice, so the wait between movements is named rather than left
        // to its default.
        "Cooldown": 120,
        // "If the metric value is above the breach threshold, the lower bound is inclusive":
        // the step of a scale-out is an interval of the difference ABOVE the threshold.
        "StepAdjustments": [{
            "MetricIntervalLowerBound": 0.0,
            "ScalingAdjustment": row.adjustment,
        }],
    });
    let (status, body) = emulator.call("PutScalingPolicy", request).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected PutScalingPolicy to answer 200, got {status} {body:?}"
    );
    body["PolicyARN"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: expected a PolicyARN, got {body:?}"))
        .to_string()
}

/// Put the alarm on the published series, with `policy_arn` among the actions its move into
/// `ALARM` executes.
async fn put_alarm(emulator: &Emulator, policy_arn: &str, case: &str) {
    let (status, body) = emulator
        .call_cloudwatch(
            "PutMetricAlarm",
            json!({
                "AlarmName": ALARM,
                "Namespace": METRIC_NAMESPACE,
                "MetricName": METRIC_NAME,
                "Dimensions": dimension_list(),
                "Statistic": "Maximum",
                "Period": ALARM_PERIOD_SECS,
                "EvaluationPeriods": 1,
                "DatapointsToAlarm": 1,
                "Threshold": THRESHOLD,
                "ComparisonOperator": "GreaterThanThreshold",
                "TreatMissingData": "missing",
                "AlarmActions": [policy_arn],
            }),
        )
        .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected PutMetricAlarm to answer 200, got {status} {body:?}"
    );
}

/// A time stamp inside the newest period the alarm's evaluation grades: the middle of the newest
/// window that has already CLOSED.
///
/// A metric is aggregated into periods anchored at multiples of the period and an alarm is graded
/// over the periods that are complete, so a datapoint meant to decide the alarm now is stamped
/// here rather than in the period the clock is still in.
fn graded_window_stamp() -> f64 {
    let period = f64::from(ALARM_PERIOD_SECS);
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .expect("the clock is after the epoch")
        .as_secs_f64();
    ((now / period).floor() - 1.0) * period + period / 2.0
}

/// Publish one datapoint past the threshold, the way a client under a load that does not let up
/// keeps publishing the series its alarm grades.
///
/// High resolution, because "data points with a period of less than 60 seconds are available only
/// for custom metrics defined with a StorageResolution of 1" (`MetricDatum$StorageResolution`).
async fn publish_breach(emulator: &Emulator, case: &str) {
    let (status, body) = emulator
        .call_cloudwatch(
            "PutMetricData",
            json!({
                "Namespace": METRIC_NAMESPACE,
                "MetricData": [{
                    "MetricName": METRIC_NAME,
                    "Dimensions": dimension_list(),
                    "Value": THRESHOLD + BREACH,
                    "Timestamp": graded_window_stamp(),
                    "StorageResolution": 1,
                }],
            }),
        )
        .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected PutMetricData to answer 200, got {status} {body:?}"
    );
}

/// The `StateValue` CloudWatch reports for the alarm now.
async fn alarm_state(emulator: &Emulator, case: &str) -> String {
    let (status, body) = emulator
        .call_cloudwatch("DescribeAlarms", json!({"AlarmNames": [ALARM]}))
        .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected DescribeAlarms to answer 200, got {status} {body:?}"
    );
    body["MetricAlarms"][0]["StateValue"]
        .as_str()
        .unwrap_or_default()
        .to_string()
}

/// The counts Amazon ECS reports for the row's service: the tasks it wants and the tasks it runs.
async fn counts(emulator: &Emulator, case: &str) -> (i64, i64) {
    let described = ecs_ok(
        emulator,
        "DescribeServices",
        json!({"cluster": CLUSTER, "services": [SERVICE]}),
        case,
    )
    .await;
    let service = &described["services"][0];
    (
        service["desiredCount"].as_i64().unwrap_or_default(),
        service["runningCount"].as_i64().unwrap_or_default(),
    )
}

/// The scaling activities the target's log holds.
async fn activities(emulator: &Emulator, case: &str) -> Vec<Value> {
    let (status, body) = emulator.call("DescribeScalingActivities", target()).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected DescribeScalingActivities to answer 200, got {status} {body:?}"
    );
    body["ScalingActivities"]
        .as_array()
        .cloned()
        .unwrap_or_default()
}

/// The `Cause` of every activity the log holds.
fn causes(listed: &[Value]) -> Vec<String> {
    listed
        .iter()
        .map(|activity| activity["Cause"].as_str().unwrap_or_default().to_string())
        .collect()
}

/// Re-read the service until its counts satisfy `reached`, publishing a datapoint on every probe
/// when `publishing`, and answer the counts it last read.
async fn awaited_counts(
    emulator: &Emulator,
    publishing: bool,
    reached: impl Fn((i64, i64)) -> bool,
    case: &str,
) -> (i64, i64) {
    let deadline = Instant::now() + LEG_WAIT;
    loop {
        if publishing {
            publish_breach(emulator, case).await;
        }
        let last = counts(emulator, case).await;
        if reached(last) || Instant::now() >= deadline {
            return last;
        }
        tokio::time::sleep(LEG_POLL).await;
    }
}

/// Drive one row: the Fargate estate, the policy, the alarm, the breach that executes it, and the
/// tasks the step adds.
async fn alarm_driven_step_runs_its_tasks(row: &Row) {
    let case = row.case;
    let scaled = row.starting + row.adjustment;
    let emulator = Emulator::with_ec2();
    given_fargate_estate(&emulator, row).await;

    // The estate is live: the service runs the tasks it was created wanting, on capacity Amazon
    // ECS owns — no container instance was registered into its cluster.
    let settled = awaited_counts(
        &emulator,
        false,
        |(desired, running)| desired == row.starting && running == row.starting,
        case,
    )
    .await;
    assert_eq!(
        settled,
        (row.starting, row.starting),
        "case {case:?}: expected the Fargate service to want and run {} task(s), got \
         (desiredCount, runningCount) {settled:?}",
        row.starting
    );

    register(&emulator, case).await;
    let policy_arn = put_step_policy(&emulator, row).await;
    put_alarm(&emulator, &policy_arn, case).await;

    // The alarm grades the published datapoints into ALARM.
    let deadline = Instant::now() + LEG_WAIT;
    let state = loop {
        publish_breach(&emulator, case).await;
        let last = alarm_state(&emulator, case).await;
        if last == ALARM_STATE || Instant::now() >= deadline {
            break last;
        }
        tokio::time::sleep(LEG_POLL).await;
    };
    assert_eq!(
        state, ALARM_STATE,
        "case {case:?}: expected the alarm on the published series to grade it into \
         {ALARM_STATE}, got {state:?}"
    );

    // Which executes the policy its action list names: the step is applied to the target's
    // capacity, and Amazon ECS runs the tasks that capacity is.
    let moved = awaited_counts(
        &emulator,
        true,
        |(desired, running)| desired >= scaled && running >= scaled,
        case,
    )
    .await;
    assert_eq!(
        moved,
        (scaled, scaled),
        "case {case:?}: expected the step of {} to leave the service wanting and running \
         {scaled} task(s), got (desiredCount, runningCount) {moved:?}",
        row.adjustment
    );

    // And the log says WHY it moved: a capacity movement whose cause names the alarm and the
    // policy its action list named.
    let wanted = alarm_triggered_cause(ALARM, POLICY);
    let deadline = Instant::now() + LEG_WAIT;
    loop {
        let listed = activities(&emulator, case).await;
        let named = listed
            .iter()
            .filter(|activity| !describes_the_trigger(activity))
            .any(|activity| activity["Cause"] == Value::String(wanted.clone()));
        if named {
            break;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected a capacity movement caused by {wanted:?}, got {:?}",
            causes(&listed)
        );
        tokio::time::sleep(LEG_POLL).await;
    }
}

/// One test per row, so each row drives its own estate and the rows do not share a clock.
#[tokio::test]
async fn a_step_smaller_than_the_starting_count_runs_its_added_tasks() {
    alarm_driven_step_runs_its_tasks(&ROWS[0]).await;
}

/// See [`a_step_smaller_than_the_starting_count_runs_its_added_tasks`].
#[tokio::test]
async fn a_step_equal_to_the_starting_count_runs_its_added_tasks() {
    alarm_driven_step_runs_its_tasks(&ROWS[1]).await;
}

/// See [`a_step_smaller_than_the_starting_count_runs_its_added_tasks`].
#[tokio::test]
async fn a_step_larger_than_the_starting_count_runs_its_added_tasks() {
    alarm_driven_step_runs_its_tasks(&ROWS[2]).await;
}
