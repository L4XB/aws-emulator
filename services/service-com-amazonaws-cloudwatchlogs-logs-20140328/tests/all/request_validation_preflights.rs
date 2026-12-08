// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the PRE-FLIGHT refusals this service answers a request with before it
//! does what the request asked for: a request CloudWatch Logs will not act on is refused rather
//! than served, and nothing it would have written is written.
//!
//! The rules under test, each stated one level above the request that exposed it:
//!
//! * a policy document larger than the service HOLDS for one of its resources is refused, so
//!   `PutDeliveryDestinationPolicy` assigns only a document that fits — the model's `@length`
//!   (1..51200) bounds what the protocol carries, not what the service keeps;
//! * the configurations a delivery source may be given are the ones the configuration-template
//!   catalogue publishes for the log type it sends
//!   (`ConfigurationTemplate$deliverySourceConfiguration`, "the schema of the delivery source
//!   configuration that is available for this log type [...] that can be set when calling
//!   `PutDeliverySource`"), so a put setting any other is refused and creates NO source — which
//!   is why the read that follows it answers that the source does not exist;
//! * a filter naming values that belong to another member's value — log types, which are named
//!   within a service — says which records to report only once that member is named too, so
//!   `DescribeConfigurationTemplates` requires `service` whenever `logTypes` is given;
//! * a call that acts on WHAT IT NAMES has nothing to do when it names none, so `UntagResource`
//!   refuses a `tagKeys` list that is empty;
//! * each entry of a cross-account read's `accountIdentifiers` names ONE account to search, so
//!   an account named twice is refused by every read that takes the member.
//!
//! Every case drives the service the way a client does — `POST /` with
//! `X-Amz-Target: Logs_20140328.<Operation>` through the router that mounts it — so a refusal a
//! handler does not actually answer cannot pass, and what a refused write did not create is read
//! back over the wire.
//!
//! Each table spans what its rule generalises over rather than one request: the size of the
//! document, the sending service and log type and the shape of the configuration map, the log
//! types a filter names and the filters it sits beside, the resource kind a removal names, and
//! the operation a repeated account is sent to.

use serde_json::{json, Value};

use service_com_amazonaws_cloudwatchlogs_logs_20140328::state::{
    delivery_destination_arn, log_group_arn,
};

use crate::harness::{Logs, REGION};

/// The refusal shapes these pre-flights answer with: a cross-member or document check is
/// answered with `ValidationException`, a tagging or listing parameter with the operation's own
/// `InvalidParameterException`, and a resource that does not exist with
/// `ResourceNotFoundException`.
const VALIDATION: &str = "ValidationException";
const INVALID_PARAMETER: &str = "InvalidParameterException";
const NOT_FOUND: &str = "ResourceNotFoundException";

/// The whole sentences the rules above are refused with, as AWS words each.
const POLICY_TOO_LONG: &str = "Delivery Destination Policy is too long.";
const NO_SOURCE_CONFIGURATION: &str = "No delivery source configuration allowed";
const SERVICE_REQUIRED: &str = "Service is required when logTypes is provided";
const NO_TAG_KEYS: &str = "No tag keys provided.";
const ACCOUNTS_NOT_UNIQUE: &str = "Account identifiers provided in request must be unique!";
const SOURCE_NOT_FOUND: &str = "Requested Delivery Source does not exist in this account.";

/// How large a policy document CloudWatch Logs holds for one of its resources: the ceiling it
/// states for the policy a logical destination carries (`PutDestinationPolicy$accessPolicy`,
/// "this can be up to 5120 bytes").
const POLICY_HELD_MAX_BYTES: usize = 5_120;

/// The maximum the model's `DeliveryDestinationPolicy` shape declares (`@length` 1..51200): the
/// bound the PROTOCOL carries, well past the one the service holds.
const POLICY_MODELLED_MAX: usize = 51_200;

/// The published bounds of `DeliverySourceConfigurationKey` and `DeliverySourceConfigurationValue`
/// (`@length` 1..255 each). Source:
/// `smithy_query(query="shape",shape="DeliverySourceConfiguration")`.
const CONFIGURATION_FIELD_MAX: usize = 255;

/// Sending resources of several services, each paired below with a log type that service sends
/// (`smithy_query(query="doc",shape="PutDeliverySourceRequest",member="logType")`).
const WORKMAIL_ARN: &str =
    "arn:aws:workmail:eu-west-2:123456789012:organization/m-1234EXAMPLEabcd1234abcd1234abcd1234";
const BUCKET_ARN: &str = "arn:aws:s3:::vended-logs-source";
const LOAD_BALANCER_ARN: &str =
    "arn:aws:elasticloadbalancing:eu-west-2:123456789012:loadbalancer/app/web/50dc6c495c0c9188";
const AGENTCORE_ARN: &str = "arn:aws:bedrock-agentcore:eu-west-2:123456789012:runtime/abcd1234";
const QUERY_LOG_GROUP_ARN: &str = "arn:aws:logs:eu-west-2:111122223333:log-group:*";

/// The bucket a delivery destination represents, so a destination exists to assign a policy to.
const DESTINATION_BUCKET_ARN: &str = "arn:aws:s3:::vended-logs-bucket";

/// Two accounts a cross-account read may name, written as the model's `AccountId` spells one
/// (`@length` 12..12, `@pattern ^\d{12}$`).
const ONE_ACCOUNT: &str = "111122223333";
const ANOTHER_ACCOUNT: &str = "444455556666";

/// A delivery destination policy of exactly `bytes` bytes: the two statements the operation
/// documents ("one statement enables general logs delivery, and the other allows delivery to the
/// chosen destination"), padded through the first statement's `Sid` so a case can sit on a size
/// bound.
fn policy_of_size(bytes: usize) -> String {
    let skeleton = padded_policy("");
    let padding = bytes.saturating_sub(skeleton.len());
    padded_policy(&"p".repeat(padding))
}

/// The two statements a delivery destination policy carries, the first with `sid`: each grants an
/// account a delivery action on this account's delivery resources, which is what makes the
/// document this grant rather than another resource's policy.
fn padded_policy(sid: &str) -> String {
    let destinations = ::engine::emulator_arn("logs", REGION, "delivery-destination:*");
    format!(
        "{{\"Version\":\"2012-10-17\",\"Statement\":[{{\"Sid\":\"{sid}\",\
         \"Effect\":\"Allow\",\"Principal\":{{\"AWS\":\"arn:aws:iam::210987654321:root\"}},\
         \"Action\":\"logs:GetDeliveryDestination\",\"Resource\":\"{destinations}\"}},\
         {{\"Sid\":\"general\",\
         \"Effect\":\"Allow\",\"Principal\":{{\"AWS\":\"arn:aws:iam::210987654321:root\"}},\
         \"Action\":\"logs:CreateDelivery\",\"Resource\":\"{destinations}\"}}]}}"
    )
}

/// A string map as the wire carries one.
fn map_value(entries: &[(&str, &str)]) -> Value {
    Value::Object(
        entries
            .iter()
            .map(|(key, value)| ((*key).to_string(), json!(value)))
            .collect(),
    )
}

/// The `deliveryDestinationPolicy` the destination `name` currently holds, or `None` when it
/// holds none — read over the wire, so what is asserted is what a client sees.
async fn assigned_policy(logs: &Logs, name: &str) -> Option<String> {
    let answer = logs
        .ok("GetDeliveryDestinationPolicy", &json!({"deliveryDestinationName": name}))
        .await;
    Some(
        answer
            .get("policy")?
            .get("deliveryDestinationPolicy")?
            .as_str()?
            .to_string(),
    )
}

/// A document the service HOLDS is assigned; one past that size is refused with the service's
/// fixed sentence, whatever else is right about it, and the destination keeps the policy it had.
#[tokio::test]
async fn a_policy_larger_than_the_service_holds_is_refused() {
    let logs = Logs::new();
    let name = "policy-sized";
    logs.ok(
        "PutDeliveryDestination",
        &json!({
            "name": name,
            "deliveryDestinationConfiguration": {"destinationResourceArn": DESTINATION_BUCKET_ARN},
            "outputFormat": "json",
        }),
    )
    .await;

    // Assigned: the smallest document this grant can be written as, and one on the exact size
    // the service holds.
    let held = policy_of_size(POLICY_HELD_MAX_BYTES);
    for (case, document) in [
        ("the document unpadded", padded_policy("general")),
        ("a document on the size the service holds", held.clone()),
    ] {
        logs.ok(
            "PutDeliveryDestinationPolicy",
            &json!({"deliveryDestinationName": name, "deliveryDestinationPolicy": document}),
        )
        .await;
        let reported = assigned_policy(&logs, name).await;
        assert_eq!(
            reported.as_deref(),
            Some(document.as_str()),
            "case {case:?}: expected the assigned document to be reported, got {reported:?}"
        );
    }

    // Refused: every size past it, up to the bound the protocol itself carries.
    for (case, bytes) in [
        ("one byte past the size the service holds", POLICY_HELD_MAX_BYTES + 1),
        ("twice the size the service holds", POLICY_HELD_MAX_BYTES * 2),
        ("the modelled maximum", POLICY_MODELLED_MAX),
    ] {
        let document = policy_of_size(bytes);
        assert_eq!(
            document.len(),
            bytes,
            "case {case:?}: the case must submit a document of {bytes} bytes, got {}",
            document.len()
        );
        let (code, said) = logs
            .refusal(
                "PutDeliveryDestinationPolicy",
                &json!({"deliveryDestinationName": name, "deliveryDestinationPolicy": document}),
            )
            .await;
        assert_eq!(
            code, VALIDATION,
            "case {case:?}: expected {VALIDATION}, got {code} {said:?}"
        );
        assert_eq!(
            said, POLICY_TOO_LONG,
            "case {case:?}: expected {POLICY_TOO_LONG:?}, got {said:?}"
        );

        // A refused assignment leaves the policy the destination already held.
        let reported = assigned_policy(&logs, name).await;
        assert_eq!(
            reported.as_deref(),
            Some(held.as_str()),
            "case {case:?}: a refused assignment keeps the held policy, got {reported:?}"
        );
    }
}

/// One `PutDeliverySource` that sets a delivery source configuration: the sender, the log type
/// it sends, and the configuration map the put carries.
#[derive(Debug)]
struct ConfigurationCase {
    label: &'static str,
    name: &'static str,
    resource_arn: &'static str,
    log_type: &'static str,
    configuration: Vec<(String, String)>,
}

/// Configurations across the shapes the map takes: one entry, several, and entries at both
/// published bounds of its key and value — each for a different sending service and log type.
fn configuration_cases() -> Vec<ConfigurationCase> {
    let entry = |key: &str, value: &str| (key.to_string(), value.to_string());
    let longest_key = "k".repeat(CONFIGURATION_FIELD_MAX);
    let longest_value = "v".repeat(CONFIGURATION_FIELD_MAX);
    vec![
        ConfigurationCase {
            label: "one entry on a bucket's access logs",
            name: "s3-access-logs",
            resource_arn: BUCKET_ARN,
            log_type: "S3_SERVER_ACCESS_LOGS",
            configuration: vec![entry("samplingRate", "50")],
        },
        ConfigurationCase {
            label: "two entries on a load balancer's access logs",
            name: "alb-access-logs",
            resource_arn: LOAD_BALANCER_ARN,
            log_type: "ALB_ACCESS_LOGS",
            configuration: vec![entry("samplingRate", "100"), entry("includeHeaders", "true")],
        },
        ConfigurationCase {
            label: "one entry on an agent runtime's traces",
            name: "agentcore-traces",
            resource_arn: AGENTCORE_ARN,
            log_type: "TRACES",
            configuration: vec![entry("includeHeaders", "false")],
        },
        ConfigurationCase {
            label: "a key and a value at the published maximum",
            name: "workmail-access-control",
            resource_arn: WORKMAIL_ARN,
            log_type: "ACCESS_CONTROL_LOGS",
            configuration: vec![entry(&longest_key, &longest_value)],
        },
        ConfigurationCase {
            label: "a key and a value at the published minimum",
            name: "insights-query-logs",
            resource_arn: QUERY_LOG_GROUP_ARN,
            log_type: "INSIGHTS_QUERY_LOGS",
            configuration: vec![entry("k", "v")],
        },
    ]
}

/// A put that sets a configuration the log type's template publishes none of is refused with the
/// service's fixed sentence and creates NO source, so the read that follows answers that the
/// source does not exist — while the same put without the member is served and reports the empty
/// configuration map.
#[tokio::test]
async fn a_delivery_source_configuration_the_log_type_publishes_none_of_is_refused() {
    let logs = Logs::new();

    for case in configuration_cases() {
        let ConfigurationCase {
            label,
            name,
            resource_arn,
            log_type,
            configuration,
        } = case;
        let entries: Vec<(&str, &str)> = configuration
            .iter()
            .map(|(key, value)| (key.as_str(), value.as_str()))
            .collect();
        let body = json!({
            "name": name,
            "resourceArn": resource_arn,
            "logType": log_type,
            "deliverySourceConfiguration": map_value(&entries),
        });
        let (code, said) = logs.refusal("PutDeliverySource", &body).await;
        assert_eq!(
            code, VALIDATION,
            "case {label:?}: expected {VALIDATION}, got {code} {said:?}"
        );
        assert_eq!(
            said, NO_SOURCE_CONFIGURATION,
            "case {label:?}: expected {NO_SOURCE_CONFIGURATION:?}, got {said:?}"
        );

        // The refused put created nothing: the absence check a client relies on reports absence.
        let (read_code, read_said) = logs
            .refusal("GetDeliverySource", &json!({"name": name}))
            .await;
        assert_eq!(
            read_code, NOT_FOUND,
            "case {label:?}: a refused put creates no source, got {read_code} {read_said:?}"
        );
        assert_eq!(
            read_said, SOURCE_NOT_FOUND,
            "case {label:?}: expected {SOURCE_NOT_FOUND:?}, got {read_said:?}"
        );

        // The same put with the member left out is served, and the source it creates reports the
        // configuration map empty.
        let put = logs
            .ok(
                "PutDeliverySource",
                &json!({"name": name, "resourceArn": resource_arn, "logType": log_type}),
            )
            .await;
        let reported = put
            .get("deliverySource")
            .and_then(|source| source.get("deliverySourceConfiguration"))
            .cloned();
        assert_eq!(
            reported,
            Some(json!({})),
            "case {label:?}: a source configured with nothing reports the empty map, got {put}"
        );
        let read = logs.ok("GetDeliverySource", &json!({"name": name})).await;
        assert_eq!(
            read.get("deliverySource").and_then(|source| source.get("name")),
            Some(&json!(name)),
            "case {label:?}: the created source reads back, got {read}"
        );
    }
}

/// A configuration KEY outside the bounds the model declares for it is refused for THAT bound —
/// the key shape's own clause, stated at the member it arrived on — rather than for the rule
/// above: a value outside a modelled constraint is answered for the constraint it breaks.
#[tokio::test]
async fn a_configuration_key_outside_its_modelled_bounds_is_refused_for_that_bound() {
    let logs = Logs::new();
    let past_maximum = "k".repeat(CONFIGURATION_FIELD_MAX + 1);
    for (case, key) in [
        ("a key one past the published maximum", past_maximum.as_str()),
        ("the empty key, which the minimum refuses", ""),
    ] {
        let (code, said) = logs
            .refusal(
                "PutDeliverySource",
                &json!({
                    "name": "configuration-key-bounds",
                    "resourceArn": WORKMAIL_ARN,
                    "logType": "ACCESS_CONTROL_LOGS",
                    "deliverySourceConfiguration": {key: "v"},
                }),
            )
            .await;
        assert_eq!(
            code, VALIDATION,
            "case {case:?}: expected {VALIDATION}, got {code} {said:?}"
        );
        assert!(
            said.contains("deliverySourceConfiguration")
                && said.contains("Map keys must satisfy constraint")
                && said.contains(&CONFIGURATION_FIELD_MAX.to_string()),
            "case {case:?}: expected the key shape's clause at the member, got {said:?}"
        );
    }
}

/// A `logTypes` filter is read within a service, so naming it without `service` is refused with
/// the service's fixed sentence — whatever log types it names and whatever else the request
/// filters by — while the other filters, which name values of their own published enumerations,
/// require nothing.
#[tokio::test]
async fn a_log_type_filter_without_its_service_is_refused() {
    let logs = Logs::new();

    for (case, body) in [
        ("one log type", json!({"logTypes": ["ACCESS_LOGS"]})),
        (
            "several log types",
            json!({"logTypes": ["APPLICATION_LOGS", "TRACES", "USAGE_LOGS"]}),
        ),
        (
            "a log type the catalogue does not publish",
            json!({"logTypes": ["NOT_A_LOG_TYPE"]}),
        ),
        (
            "a log type beside a destination type filter",
            json!({"logTypes": ["ACCESS_LOGS"], "deliveryDestinationTypes": ["S3"]}),
        ),
        (
            "a log type beside a resource type filter and a page size",
            json!({"logTypes": ["ACCESS_LOGS"], "resourceTypes": ["distribution"], "limit": 1}),
        ),
    ] {
        let (code, said) = logs.refusal("DescribeConfigurationTemplates", &body).await;
        assert_eq!(
            code, VALIDATION,
            "case {case:?}: expected {VALIDATION}, got {code} {said:?}"
        );
        assert_eq!(
            said, SERVICE_REQUIRED,
            "case {case:?}: expected {SERVICE_REQUIRED:?}, got {said:?}"
        );
    }

    // Named beside its service, and every other filter on its own, the catalogue is served.
    for (case, body) in [
        (
            "a log type beside its service",
            json!({"service": "cloudfront", "logTypes": ["ACCESS_LOGS"]}),
        ),
        (
            "a service that publishes no such log type",
            json!({"service": "workmail", "logTypes": ["ACCESS_LOGS"]}),
        ),
        ("a resource type alone", json!({"resourceTypes": ["distribution"]})),
        (
            "a destination type alone",
            json!({"deliveryDestinationTypes": ["S3"]}),
        ),
        ("no filter at all", json!({})),
    ] {
        let answer = logs.ok("DescribeConfigurationTemplates", &body).await;
        assert!(
            answer
                .get("configurationTemplates")
                .and_then(Value::as_array)
                .is_some(),
            "case {case:?}: the catalogue is served, got {answer}"
        );
    }
}

/// A removal that names no tag key is refused with the service's fixed sentence, whichever
/// resource it names and whether or not that resource carries tags — and the resource keeps
/// every tag it had. A list naming at least one key is served.
#[tokio::test]
async fn a_tag_removal_naming_no_key_is_refused() {
    let logs = Logs::new();

    // Two taggable resource kinds: a log group and a delivery destination, one carrying tags
    // and one carrying none.
    let group = "/aws/emulator/untag-preflight";
    logs.ok(
        "CreateLogGroup",
        &json!({"logGroupName": group, "tags": {"env": "prod", "owner": "obs"}}),
    )
    .await;
    let destination = "untag-preflight-destination";
    logs.ok(
        "PutDeliveryDestination",
        &json!({
            "name": destination,
            "deliveryDestinationConfiguration": {"destinationResourceArn": DESTINATION_BUCKET_ARN},
            "outputFormat": "json",
        }),
    )
    .await;
    let group_arn = log_group_arn(REGION, group, false);
    let destination_arn = delivery_destination_arn(REGION, destination);

    for (case, resource_arn) in [
        ("a log group carrying tags", group_arn.as_str()),
        ("a delivery destination carrying none", destination_arn.as_str()),
    ] {
        let (code, said) = logs
            .refusal(
                "UntagResource",
                &json!({"resourceArn": resource_arn, "tagKeys": []}),
            )
            .await;
        assert_eq!(
            code, INVALID_PARAMETER,
            "case {case:?}: expected {INVALID_PARAMETER}, got {code} {said:?}"
        );
        assert_eq!(
            said, NO_TAG_KEYS,
            "case {case:?}: expected {NO_TAG_KEYS:?}, got {said:?}"
        );
    }

    // The refused removals left the group's tag set exactly as it was, and a list naming a key
    // is served and removes it.
    let tags_of = |answer: &Value| {
        answer
            .get("tags")
            .cloned()
            .unwrap_or_else(|| panic!("ListTagsForResource must report tags, got {answer}"))
    };
    let before = tags_of(
        &logs
            .ok("ListTagsForResource", &json!({"resourceArn": group_arn}))
            .await,
    );
    assert_eq!(
        before,
        json!({"env": "prod", "owner": "obs"}),
        "case a refused removal: the stored tag set is untouched, got {before}"
    );
    logs.ok(
        "UntagResource",
        &json!({"resourceArn": group_arn, "tagKeys": ["env"]}),
    )
    .await;
    let after = tags_of(
        &logs
            .ok("ListTagsForResource", &json!({"resourceArn": group_arn}))
            .await,
    );
    assert_eq!(
        after,
        json!({"owner": "obs"}),
        "case a removal naming one key: that key leaves the set, got {after}"
    );
}

/// A cross-account read that names one account twice is refused with the service's fixed
/// sentence — on every read that takes `accountIdentifiers`, wherever the repetition sits —
/// while a list of distinct accounts is served.
#[tokio::test]
async fn a_repeated_account_identifier_is_refused_by_every_cross_account_read() {
    let logs = Logs::new();
    let own_account = ::engine::emulator_account_id().to_string();
    logs.ok(
        "CreateLogGroup",
        &json!({"logGroupName": "/aws/emulator/accounts"}),
    )
    .await;

    // (case, the operation, the accounts the read names, the rest of the request)
    let repeated: Vec<(&str, &str, Vec<&str>, Value)> = vec![
        (
            "the same account twice",
            "DescribeLogGroups",
            vec![ONE_ACCOUNT, ONE_ACCOUNT],
            json!({}),
        ),
        (
            "a repetition after another account, searching linked accounts",
            "DescribeLogGroups",
            vec![ONE_ACCOUNT, ANOTHER_ACCOUNT, ONE_ACCOUNT],
            json!({"includeLinkedAccounts": true}),
        ),
        (
            "this account named twice",
            "DescribeLogGroups",
            vec![own_account.as_str(), own_account.as_str()],
            json!({"includeLinkedAccounts": true}),
        ),
        (
            "a repetition on the log-group listing",
            "ListLogGroups",
            vec![ANOTHER_ACCOUNT, ANOTHER_ACCOUNT],
            json!({"includeLinkedAccounts": true}),
        ),
        (
            "a repetition on the aggregate listing",
            "ListAggregateLogGroupSummaries",
            vec![ONE_ACCOUNT, ONE_ACCOUNT],
            json!({"groupBy": "DATA_SOURCE_NAME_AND_TYPE"}),
        ),
    ];
    for (case, operation, accounts, rest) in repeated {
        let mut body = rest;
        body["accountIdentifiers"] = json!(accounts);
        let (code, said) = logs.refusal(operation, &body).await;
        assert_eq!(
            code, INVALID_PARAMETER,
            "case {case:?}: expected {INVALID_PARAMETER}, got {code} {said:?}"
        );
        assert_eq!(
            said, ACCOUNTS_NOT_UNIQUE,
            "case {case:?}: expected {ACCOUNTS_NOT_UNIQUE:?}, got {said:?}"
        );
        for account in accounts {
            assert!(
                !said.contains(account),
                "case {case:?}: the sentence states nothing of the request, got {said:?}"
            );
        }
    }

    // (case, the operation, a request whose accounts are distinct, the member it reports)
    let served: Vec<(&str, &str, Value, &str)> = vec![
        (
            "one account",
            "DescribeLogGroups",
            json!({"accountIdentifiers": [own_account.clone()], "includeLinkedAccounts": true}),
            "logGroups",
        ),
        (
            "two distinct accounts",
            "DescribeLogGroups",
            json!({
                "accountIdentifiers": [own_account.clone(), ONE_ACCOUNT],
                "includeLinkedAccounts": true,
            }),
            "logGroups",
        ),
        (
            "no accounts at all",
            "DescribeLogGroups",
            json!({"accountIdentifiers": []}),
            "logGroups",
        ),
        (
            "two distinct accounts on the log-group listing",
            "ListLogGroups",
            json!({
                "accountIdentifiers": [own_account.clone(), ANOTHER_ACCOUNT],
                "includeLinkedAccounts": true,
            }),
            "logGroups",
        ),
        (
            "two distinct accounts on the aggregate listing",
            "ListAggregateLogGroupSummaries",
            json!({
                "groupBy": "DATA_SOURCE_NAME_AND_TYPE",
                "accountIdentifiers": [own_account.clone(), ANOTHER_ACCOUNT],
                "includeLinkedAccounts": true,
            }),
            "aggregateLogGroupSummaries",
        ),
    ];
    for (case, operation, body, member) in served {
        let answer = logs.ok(operation, &body).await;
        assert!(
            answer.get(member).and_then(Value::as_array).is_some(),
            "case {case:?}: {operation} must report {member}, got {answer}"
        );
    }
}
