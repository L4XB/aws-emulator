// SPDX-License-Identifier: CC0-1.0

//! The Amazon SQS queues a WORKER environment is made of, driven end to end over
//! the service's awsQuery surface with Amazon SQS mounted beside it.
//!
//! RULE: a worker-tier environment's queues are reported by the ROLE each plays in
//! the environment — `WorkerQueue` for the tier's work queue and
//! `WorkerDeadLetterQueue` for the queue its redrive policy names — with that
//! queue's own URL beside it, and the queue that URL addresses is one Amazon SQS
//! really holds, carrying the attributes Elastic Beanstalk creates it with: the
//! daemon's configured visibility timeout, the longest retention Amazon SQS
//! allows, and `MaxRetries` as the `maxReceiveCount` of the redrive policy naming
//! the dead-letter queue.
//!
//! The second rule here is the other half of that configuration: an option value
//! outside the range the platform version PUBLISHES for it is refused at
//! `CreateEnvironment` and no environment is created, so the daemon's retry bound
//! is held to its published range at both ends.
//!
//! Both tables span what the rules generalise over — the values the configuration
//! states (none, each published bound, a value past each bound, a value that is
//! not a number) — and every assertion names its case and prints what the
//! emulator answered. Nothing here reaches into the store except to pick a
//! worker-capable platform version, so a queue that is not really in Amazon SQS
//! fails these tests.

use std::collections::BTreeMap;

use serde_json::{json, Value};

use service_com_amazonaws_elasticbeanstalk_awselasticbeanstalkservice as eb;

use crate::harness::{Answer, Emulator};
use crate::lifecycle::TEST_REGION;

/// The application every environment below is launched under.
const APPLICATION: &str = "worker-queue-app";

/// The namespace the worker daemon's options live in, as the published option
/// reference names it.
const SQSD: &str = "aws:elasticbeanstalk:sqsd";

/// The worker tier, by the two members that name it ("For Standard-mode EC2-based
/// backend application with Amazon SQS – `Worker`", "For Worker tier –
/// `SQS/HTTP`").
///
/// `pub(crate)`: the suite that drives the worker DAEMON launches its environments
/// the same way, so neither suite keeps a second statement of what the tier is.
pub(crate) const WORKER_TIER: &[(&str, &str)] = &[("Tier.Name", "Worker"), ("Tier.Type", "SQS/HTTP")];

/// One awsJson call against the Amazon SQS service mounted beside Elastic
/// Beanstalk, answered as it came back — a refusal included, which one row below
/// asserts.
pub(crate) async fn sqs_call(emulator: &Emulator, operation: &str, body: &Value) -> Answer {
    let request = http::Request::builder()
        .method("POST")
        .uri("/")
        .header("host", format!("sqs.{TEST_REGION}.amazonaws.com"))
        .header("content-type", "application/x-amz-json-1.0")
        .header("x-amz-target", format!("AmazonSQS.{operation}"))
        .header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 Credential=AKIDTESTEXAMPLE/20261021/{TEST_REGION}/sqs/\
                 aws4_request, SignedHeaders=host, Signature=0123456789abcdef"
            ),
        )
        .body(bytes::Bytes::from(body.to_string()))
        .expect("a well-formed request");
    emulator.dispatch(request).await
}

/// The same call, asserting Amazon SQS answered it, with its document parsed.
pub(crate) async fn sqs(emulator: &Emulator, operation: &str, body: &Value, case: &str) -> Value {
    let answer = sqs_call(emulator, operation, body).await;
    assert_eq!(
        answer.status, 200,
        "case {case:?}: expected 200 from SQS {operation}, got {} and body {}",
        answer.status, answer.body
    );
    serde_json::from_str(&answer.body).unwrap_or(Value::Null)
}

/// The attributes Amazon SQS holds for the queue `queue_url`.
async fn queue_attributes(
    emulator: &Emulator,
    queue_url: &str,
    case: &str,
) -> BTreeMap<String, String> {
    let answered = sqs(
        emulator,
        "GetQueueAttributes",
        &json!({"QueueUrl": queue_url, "AttributeNames": ["All"]}),
        case,
    )
    .await;
    answered["Attributes"]
        .as_object()
        .map(|attributes| {
            attributes
                .iter()
                .map(|(name, value)| {
                    (
                        name.clone(),
                        value.as_str().unwrap_or_default().to_string(),
                    )
                })
                .collect()
        })
        .unwrap_or_default()
}

/// Create [`APPLICATION`] on `emulator`.
async fn application(emulator: &Emulator) {
    let created = emulator
        .call("CreateApplication", &[("ApplicationName", APPLICATION)])
        .await;
    assert_eq!(
        created.status, 200,
        "fixture: expected 200 from CreateApplication, got {} and body {}",
        created.status, created.body
    );
}

/// The `SolutionStackName` of a platform version whose branch supports the worker
/// tier, which is the platform the daemon's options belong to. Read from the
/// service's own published catalogue, so this cannot name a platform the catalogue
/// does not offer.
///
/// `pub(crate)` for the daemon suite beside this one, which launches on the same
/// platform.
pub(crate) fn worker_solution_stack(emulator: &Emulator) -> String {
    let store = emulator.store();
    let stack = eb::state::SOLUTION_STACKS
        .iter()
        .find(|stack| store.lock().supports_worker_tier(Some(stack)))
        .expect("the service publishes a platform version for the worker tier");
    stack.name()
}

/// The `CreateEnvironment` parameters that launch `environment` as a worker
/// environment configured with `sqsd` — one `OptionSettings` member per option.
fn worker_launch(
    environment: &str,
    solution_stack: &str,
    sqsd: &[(&str, &str)],
) -> Vec<(String, String)> {
    let mut params: Vec<(String, String)> = vec![
        ("ApplicationName".to_string(), APPLICATION.to_string()),
        ("EnvironmentName".to_string(), environment.to_string()),
        ("SolutionStackName".to_string(), solution_stack.to_string()),
    ];
    params.extend(
        WORKER_TIER
            .iter()
            .map(|(name, value)| ((*name).to_string(), (*value).to_string())),
    );
    for (index, (option, value)) in sqsd.iter().enumerate() {
        let member = index + 1;
        params.push((
            format!("OptionSettings.member.{member}.Namespace"),
            SQSD.to_string(),
        ));
        params.push((
            format!("OptionSettings.member.{member}.OptionName"),
            (*option).to_string(),
        ));
        params.push((
            format!("OptionSettings.member.{member}.Value"),
            (*value).to_string(),
        ));
    }
    params
}

/// Call `CreateEnvironment` with `params`.
async fn create_environment(emulator: &Emulator, params: &[(String, String)]) -> Answer {
    let params: Vec<(&str, &str)> = params
        .iter()
        .map(|(name, value)| (name.as_str(), value.as_str()))
        .collect();
    emulator.call("CreateEnvironment", &params).await
}

/// The queues the environment `environment` reports, by the ROLE each entry is
/// named under.
async fn reported_queues(
    emulator: &Emulator,
    environment: &str,
    case: &str,
) -> BTreeMap<String, String> {
    let answer = emulator
        .call(
            "DescribeEnvironmentResources",
            &[("EnvironmentName", environment)],
        )
        .await;
    assert_eq!(
        answer.status, 200,
        "case {case:?}: expected 200 from DescribeEnvironmentResources, got {} and body {}",
        answer.status, answer.body
    );
    answer
        .elements_at("EnvironmentResources/Queues/member")
        .iter()
        .map(|queue| {
            (
                queue.value("Name").unwrap_or_default().to_string(),
                queue.value("URL").unwrap_or_default().to_string(),
            )
        })
        .collect()
}

/// The published description of the sqsd option `option_name`, which is where the
/// bounds the rows below are stated against come from.
fn published_option(option_name: &str) -> &'static eb::state::ConfigurationOption {
    eb::state::WORKER_TIER_CONFIGURATION_OPTIONS
        .iter()
        .find(|option| option.key() == (SQSD, option_name))
        .unwrap_or_else(|| panic!("the catalog publishes {option_name} of {SQSD}"))
}

/// One row of the provisioning table: the daemon configuration an environment is
/// launched with, and the attributes its work queue then carries.
struct Provisioned {
    case: &'static str,
    environment: &'static str,
    sqsd: &'static [(&'static str, &'static str)],
    visibility_timeout: &'static str,
    max_receive_count: &'static str,
}

/// RULE: a worker environment's queues are reported by their role, and the queue
/// each URL addresses is one Amazon SQS holds with the attributes the daemon's
/// configuration states.
#[tokio::test]
async fn the_worker_queues_are_reported_by_role_and_held_by_amazon_sqs() {
    // The rows differ along the values the configuration states: none at all (so
    // every attribute is the option's published default), each option at a
    // published bound, and the two bounds the other way round.
    let rows = [
        Provisioned {
            case: "the daemon's published defaults",
            environment: "worker-defaults",
            sqsd: &[],
            visibility_timeout: published_option("VisibilityTimeout").default_value,
            max_receive_count: published_option("MaxRetries").default_value,
        },
        Provisioned {
            case: "the maximum visibility timeout, the minimum retention and one retry",
            environment: "worker-maximum",
            sqsd: &[
                ("VisibilityTimeout", "43200"),
                ("RetentionPeriod", "60"),
                ("MaxRetries", "1"),
            ],
            visibility_timeout: "43200",
            max_receive_count: "1",
        },
        Provisioned {
            case: "no visibility timeout at all and the maximum retries",
            environment: "worker-minimum",
            sqsd: &[("VisibilityTimeout", "0"), ("MaxRetries", "100")],
            visibility_timeout: "0",
            max_receive_count: "100",
        },
    ];

    // SQS is mounted beside Elastic Beanstalk on ONE engine, which is what the
    // assembled emulator does: the queues this service provisions are created by
    // calling that service in process.
    let emulator = Emulator::with_notification_services();
    application(&emulator).await;
    let solution_stack = worker_solution_stack(&emulator);

    for row in &rows {
        let case = row.case;
        let launched = create_environment(
            &emulator,
            &worker_launch(row.environment, &solution_stack, row.sqsd),
        )
        .await;
        assert_eq!(
            launched.status, 200,
            "case {case:?}: expected 200 from CreateEnvironment, got {} and body {}",
            launched.status, launched.body
        );

        let queues = reported_queues(&emulator, row.environment, case).await;
        let work_queue = queues
            .get(eb::state::QUEUE_ROLE_WORKER)
            .unwrap_or_else(|| {
                panic!("case {case:?}: the environment must report a WorkerQueue, got {queues:?}")
            })
            .clone();
        let dead_letter_queue = queues
            .get(eb::state::QUEUE_ROLE_WORKER_DEAD_LETTER)
            .unwrap_or_else(|| {
                panic!(
                    "case {case:?}: the environment must report a WorkerDeadLetterQueue, got \
                     {queues:?}"
                )
            })
            .clone();
        for (role, url) in &queues {
            assert!(
                !url.is_empty(),
                "case {case:?}: the {role} entry must carry the queue's URL, got {queues:?}"
            );
        }

        // The queue the URL addresses is one Amazon SQS holds, with the
        // attributes the daemon's configuration states on it.
        let attributes = queue_attributes(&emulator, &work_queue, case).await;
        let dead_letter = queue_attributes(&emulator, &dead_letter_queue, case).await;
        let dead_letter_arn = dead_letter
            .get("QueueArn")
            .cloned()
            .unwrap_or_else(|| panic!("case {case:?}: the dead-letter queue has an ARN"));
        // (the attribute, the value Elastic Beanstalk creates the queue with)
        let expected: [(&str, &str); 2] = [
            ("VisibilityTimeout", row.visibility_timeout),
            // The queue keeps a message for the longest period Amazon SQS allows,
            // whatever the daemon's own retention period says: that option bounds
            // how long the DAEMON goes on offering the task.
            ("MessageRetentionPeriod", "1209600"),
        ];
        for (attribute, value) in expected {
            let actual = attributes.get(attribute).map(String::as_str);
            assert_eq!(
                actual,
                Some(value),
                "case {case:?}: expected {attribute} {value:?}, got {actual:?} in {attributes:?}"
            );
        }
        // "MaxRetries: the number of times the daemon retries a message before
        // moving it to the dead-letter queue" — which is the `maxReceiveCount` of
        // the policy naming that queue.
        let policy: Value = attributes
            .get("RedrivePolicy")
            .and_then(|policy| serde_json::from_str(policy).ok())
            .unwrap_or_else(|| {
                panic!("case {case:?}: the work queue carries a redrive policy, got {attributes:?}")
            });
        assert_eq!(
            policy["deadLetterTargetArn"].as_str(),
            Some(dead_letter_arn.as_str()),
            "case {case:?}: the redrive policy must name the environment's dead-letter queue, \
             got {policy:?}"
        );
        assert_eq!(
            policy["maxReceiveCount"].to_string().trim_matches('"'),
            row.max_receive_count,
            "case {case:?}: expected maxReceiveCount {:?}, got {policy:?}",
            row.max_receive_count
        );

        // The autogenerated queue is a STANDARD queue: it carries no FIFO
        // attribute, it takes a message sent to the URL the environment reports,
        // and Amazon SQS refuses a deduplication token on it.
        assert_eq!(
            attributes.get("FifoQueue").map(String::as_str),
            None,
            "case {case:?}: the autogenerated work queue is a standard queue, got {attributes:?}"
        );
        sqs(
            &emulator,
            "SendMessage",
            &json!({"QueueUrl": work_queue, "MessageBody": "a task"}),
            case,
        )
        .await;
        let received = sqs(
            &emulator,
            "ReceiveMessage",
            &json!({"QueueUrl": work_queue, "MaxNumberOfMessages": 10}),
            case,
        )
        .await;
        let bodies: Vec<&str> = received["Messages"]
            .as_array()
            .map(|messages| {
                messages
                    .iter()
                    .filter_map(|message| message["Body"].as_str())
                    .collect()
            })
            .unwrap_or_default();
        assert_eq!(
            bodies,
            vec!["a task"],
            "case {case:?}: the reported URL must address the queue the work was sent to, got \
             {received:?}"
        );
        let deduplicated = sqs_call(
            &emulator,
            "SendMessage",
            &json!({
                "QueueUrl": work_queue,
                "MessageBody": "a task",
                "MessageDeduplicationId": "token",
            }),
        )
        .await;
        assert_eq!(
            deduplicated.status, 400,
            "case {case:?}: a standard queue refuses a deduplication token, got {} and body {}",
            deduplicated.status, deduplicated.body
        );
    }
}

/// One row of the validation table: the `MaxRetries` a launch states, and the
/// requirement it fails — `None` for a value the option takes.
struct Retries {
    case: &'static str,
    environment: &'static str,
    value: String,
    requirement: Option<String>,
}

/// RULE: a configuration option value outside the range the platform version
/// publishes for it is refused at `CreateEnvironment`, naming the option and the
/// requirement it failed, and no environment is created.
#[tokio::test]
async fn the_daemon_retry_bound_is_held_to_its_published_range() {
    // The bounds come from the option's own published description, so a row
    // cannot disagree with the `MinValue` / `MaxValue`
    // `DescribeConfigurationOptions` reports for the same option.
    let published = published_option("MaxRetries");
    let minimum = published.min_value.expect("MaxRetries publishes a minimum");
    let maximum = published.max_value.expect("MaxRetries publishes a maximum");
    let rows = [
        Retries {
            case: "below the published minimum",
            environment: "retries-below",
            value: (minimum - 1).to_string(),
            requirement: Some(format!("Value is less than minimum allowed value: {minimum}")),
        },
        Retries {
            case: "the published minimum",
            environment: "retries-minimum",
            value: minimum.to_string(),
            requirement: None,
        },
        Retries {
            case: "the option's published default",
            environment: "retries-default",
            value: published.default_value.to_string(),
            requirement: None,
        },
        Retries {
            case: "the published maximum",
            environment: "retries-maximum",
            value: maximum.to_string(),
            requirement: None,
        },
        Retries {
            case: "above the published maximum",
            environment: "retries-above",
            value: (maximum + 1).to_string(),
            requirement: Some(format!("Value exceeds maximum allowed value: {maximum}")),
        },
        Retries {
            case: "a value that is not a number",
            environment: "retries-text",
            value: "many".to_string(),
            // The requirement the service reports for a value that is not a
            // number on an option its description bounds by a range.
            requirement: Some("Value is not a number".to_string()),
        },
    ];

    let emulator = Emulator::new();
    application(&emulator).await;
    let solution_stack = worker_solution_stack(&emulator);

    for row in &rows {
        let case = row.case;
        let answered = create_environment(
            &emulator,
            &worker_launch(
                row.environment,
                &solution_stack,
                &[("MaxRetries", row.value.as_str())],
            ),
        )
        .await;
        let Some(requirement) = row.requirement.as_deref() else {
            assert_eq!(
                answered.status, 200,
                "case {case:?}: expected 200 from CreateEnvironment for {:?}, got {} and body {}",
                row.value, answered.status, answered.body
            );
            continue;
        };
        assert_eq!(
            answered.error_code(),
            "ConfigurationValidationException",
            "case {case:?}: expected the configuration to be refused, got {}",
            answered.body
        );
        let expected = format!(
            "{}Invalid option value: '{}' (Namespace: '{SQSD}', OptionName: 'MaxRetries'): \
             {requirement}",
            eb::state::CONFIGURATION_VALIDATION_PREFIX,
            row.value,
        );
        assert_eq!(
            answered.error_message(),
            expected,
            "case {case:?}: unexpected refusal in {}",
            answered.body
        );
        // "and no environment is created": the name the refused launch asked for
        // is one this account holds no environment under.
        let described = emulator
            .call(
                "DescribeEnvironments",
                &[("EnvironmentNames.member.1", row.environment)],
            )
            .await;
        let names = described.values_at("Environments/member/EnvironmentName");
        assert!(
            names.is_empty(),
            "case {case:?}: a refused launch creates no environment, got {names:?}"
        );
    }
}
