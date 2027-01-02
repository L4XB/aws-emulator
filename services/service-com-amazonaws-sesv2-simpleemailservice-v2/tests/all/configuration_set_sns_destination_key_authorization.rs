// SPDX-License-Identifier: CC0-1.0

//! Attaching an SNS event destination to a configuration set when the topic SEALS what is
//! published to it, end to end over HTTP with Amazon SNS and AWS Key Management Service
//! mounted beside this service on one engine.
//!
//! The RULE these cases pin: a topic carrying a `KmsMasterKeyId` has every message published to
//! it encrypted under that key as the publish is made, so the KEY's own policy is a second
//! authority over the publish beside the topic's access policy — and it has to ALLOW this
//! service's own principal (`ses.amazonaws.com`) both of the operations that seal one message,
//! `kms:GenerateDataKey` and `kms:Decrypt`. A key whose policy admits this service neither or
//! only one of them seals nothing for it, so the write that would establish the destination is
//! refused with the modelled input error (`BadRequestException`, HTTP 400) naming the topic and
//! the permissions its key's policy has to grant, and nothing is stored; a key whose policy
//! admits both — including a grant scoped to the account or the configuration set the events
//! come from, or confined to the requests reaching the key through Amazon SNS — refuses
//! nothing, and the destination is stored and read back with the topic the definition named.
//!
//! The table below spans what the rule generalises over: which of the two sealing operations
//! the key's policy grants this service (both, each alone, neither), how the grant spells them
//! (named, with the wildcard forms AWS's own documents carry), who it grants them to (this
//! service, another service, the account root alone), the condition keys it scopes itself by
//! and the operator it compares them with (the account the events come from and another
//! account, the configuration set they come from — by equality and by ARN pattern — and
//! another set, the service the seal reaches the key through and another service), a deny
//! beside an allow, who MANAGES the key (the account's own, and the Amazon Web Services
//! managed key behind the predefined `alias/aws/sns` alias, whose policy a customer cannot
//! edit to admit this service at all), and a topic standing on no key, which this authority
//! says nothing about. The recorded cases are rows of it.
//!
//! The last cases carry the same rule onto the rest of the surface: the refusal is lifted the
//! moment the key policy admits this service, a key whose own state admits no cryptographic use
//! withholds the seal until it is enabled again, and an update that would move an existing
//! destination onto a topic whose key does not admit it is refused and leaves the stored
//! definition alone.

use serde_json::{json, Value};

use crate::configuration_sets::{Reply, Ses};

/// The Region every call below is signed for — the one `Ses::call` signs for — and so the
/// Region of the topics, of the keys and of the configuration-set ARN a key policy condition
/// may name.
const REGION: &str = "us-east-1";

/// The service principal this service publishes a configuration set's events as, as a key
/// policy names it.
const SES_SERVICE_PRINCIPAL: &str = "ses.amazonaws.com";

/// The predefined Amazon Web Services alias naming the Amazon Web Services managed key Amazon
/// SNS encrypts a topic with when the account picks that key: `alias/aws/<service-name>`, whose
/// policy AWS writes for the service that owns the key.
const AWS_MANAGED_SNS_KEY_ALIAS: &str = "alias/aws/sns";

/// The event destination every case below attaches.
const DESTINATION: &str = "events";

/// The account every resource below belongs to: the one account this emulator answers for.
fn account_id() -> String {
    ::engine::emulator_account_id().to_string()
}

/// The ARN of the topic `name`, as SNS mints it for this emulator's account.
fn topic_arn(name: &str) -> String {
    format!("arn:aws:sns:{REGION}:{}:{name}", account_id())
}

/// The ARN of the configuration set `name`, as this service addresses one.
fn configuration_set_arn(name: &str) -> String {
    format!(
        "arn:aws:ses:{REGION}:{}:configuration-set/{name}",
        account_id()
    )
}

/// What a row's key policy is written about: the account the events would come from, the
/// configuration set they would come from, and the service endpoint the seal reaches the key
/// through.
struct Target {
    account_id: String,
    configuration_set_arn: String,
    /// `sns.<region>.amazonaws.com`: the value of `kms:ViaService` for a cryptographic
    /// operation Amazon SNS performs while it publishes.
    via_service: String,
}

/// An Amazon SNS client over the in-process callback into this emulator — the same seam the
/// handler reads the topic's attributes through.
fn sns(ses: &Ses) -> ::aws_sdk_sns::Client {
    let callback = ses.callback();
    let config = ::aws_sdk_sns::Config::builder()
        .behavior_version(::aws_sdk_sns::config::BehaviorVersion::latest())
        .region(::aws_sdk_sns::config::Region::new(REGION.to_string()))
        .endpoint_url(format!("https://sns.{REGION}.amazonaws.com"))
        .credentials_provider(callback.aws_credentials_provider())
        .http_client(callback.http_client())
        .retry_config(::aws_sdk_sns::config::retry::RetryConfig::disabled())
        .timeout_config(::aws_sdk_sns::config::timeout::TimeoutConfig::disabled())
        .identity_cache(::aws_sdk_sns::config::IdentityCache::no_cache())
        .stalled_stream_protection(::aws_sdk_sns::config::StalledStreamProtectionConfig::disabled())
        .build();
    ::aws_sdk_sns::Client::from_conf(config)
}

/// A KMS client over the same in-process callback — the same seam the handler reads the key
/// and its policy through.
fn kms(ses: &Ses) -> ::aws_sdk_kms::Client {
    let callback = ses.callback();
    let config = ::aws_sdk_kms::Config::builder()
        .behavior_version(::aws_sdk_kms::config::BehaviorVersion::latest())
        .region(::aws_sdk_kms::config::Region::new(REGION.to_string()))
        .endpoint_url(format!("https://kms.{REGION}.amazonaws.com"))
        .credentials_provider(callback.aws_credentials_provider())
        .http_client(callback.http_client())
        .retry_config(::aws_sdk_kms::config::retry::RetryConfig::disabled())
        .timeout_config(::aws_sdk_kms::config::timeout::TimeoutConfig::disabled())
        .identity_cache(::aws_sdk_kms::config::IdentityCache::no_cache())
        .stalled_stream_protection(::aws_sdk_kms::config::StalledStreamProtectionConfig::disabled())
        .build();
    ::aws_sdk_kms::Client::from_conf(config)
}

/// A customer managed key carrying `policy`, created through the KMS API. Answers the key ARN
/// KMS minted for it.
async fn given_key(ses: &Ses, case: &str, policy: &Value) -> String {
    let created = kms(ses)
        .create_key()
        .policy(policy.to_string())
        .send()
        .await
        .unwrap_or_else(|error| panic!("case {case:?}: CreateKey failed: {error:?}"));
    created
        .key_metadata()
        .and_then(|metadata| metadata.arn())
        .unwrap_or_else(|| panic!("case {case:?}: CreateKey reported no key ARN"))
        .to_string()
}

/// Make `policy` the key policy of the key `key_arn`.
async fn put_key_policy(ses: &Ses, case: &str, key_arn: &str, policy: &Value) {
    kms(ses)
        .put_key_policy()
        .key_id(key_arn)
        .policy_name("default")
        .policy(policy.to_string())
        .send()
        .await
        .unwrap_or_else(|error| panic!("case {case:?}: PutKeyPolicy({key_arn}) failed: {error:?}"));
}

/// The topic `name`, created through the SNS API and sealing its messages under
/// `master_key_id` when the row names one. Answers the ARN SNS minted for it.
async fn given_topic(ses: &Ses, case: &str, name: &str, master_key_id: Option<&str>) -> String {
    let client = sns(ses);
    let created = client
        .create_topic()
        .name(name)
        .send()
        .await
        .unwrap_or_else(|error| panic!("case {case:?}: CreateTopic({name}) failed: {error:?}"));
    let arn = created.topic_arn().unwrap_or_default().to_string();
    assert_eq!(
        arn,
        topic_arn(name),
        "case {case:?}: CreateTopic({name}) answered an ARN the cases do not name"
    );
    if let Some(master_key_id) = master_key_id {
        client
            .set_topic_attributes()
            .topic_arn(&arn)
            .attribute_name("KmsMasterKeyId")
            .attribute_value(master_key_id)
            .send()
            .await
            .unwrap_or_else(|error| {
                panic!("case {case:?}: SetTopicAttributes({arn}, KmsMasterKeyId) failed: {error:?}")
            });
    }
    arn
}

/// The statement every key policy below carries: the account root administers the key, which
/// is what KMS's own policy-lockout safety check requires of a document a caller attaches. It
/// names no service principal, so it admits this service nothing.
fn account_root_statement() -> Value {
    json!({
        "Sid": "Enable IAM User Permissions",
        "Effect": "Allow",
        "Principal": {"AWS": format!("arn:aws:iam::{}:root", account_id())},
        "Action": "kms:*",
        "Resource": "*",
    })
}

/// A key policy document carrying the account-root statement and `statements` after it.
fn key_policy(statements: Value) -> Value {
    let mut all = vec![account_root_statement()];
    match statements {
        Value::Array(written) => all.extend(written),
        Value::Null => {}
        one => all.push(one),
    }
    json!({"Version": "2012-10-17", "Id": "case-key-policy", "Statement": all})
}

/// One statement granting `principal` the actions `actions` on the key the policy is attached
/// to, under `condition` when the row writes one.
fn grant(principal: &str, actions: Value, condition: Option<Value>) -> Value {
    let mut statement = json!({
        "Sid": "sealing-grant",
        "Effect": "Allow",
        "Principal": {"Service": principal},
        "Action": actions,
        "Resource": "*",
    });
    if let Some(condition) = condition {
        statement["Condition"] = condition;
    }
    statement
}

/// The grant a key policy written for this service carries: both sealing operations for this
/// service's principal, under `condition` when the row writes one.
fn seal_grant(condition: Option<Value>) -> Value {
    grant(
        SES_SERVICE_PRINCIPAL,
        json!(["kms:GenerateDataKey", "kms:Decrypt"]),
        condition,
    )
}

/// Convenience calls for the path these cases drive, over the shared harness.
trait EventDestinations {
    async fn create_destination(&self, set: &str, name: &str, definition: Value) -> Reply;
    async fn update_destination(&self, set: &str, name: &str, definition: Value) -> Reply;
    async fn get_destinations(&self, set: &str) -> Reply;
}

impl EventDestinations for Ses {
    async fn create_destination(&self, set: &str, name: &str, definition: Value) -> Reply {
        self.call(
            "POST",
            &format!("/v2/email/configuration-sets/{set}/event-destinations"),
            Some(json!({"EventDestinationName": name, "EventDestination": definition})),
        )
        .await
    }

    async fn update_destination(&self, set: &str, name: &str, definition: Value) -> Reply {
        self.call(
            "PUT",
            &format!("/v2/email/configuration-sets/{set}/event-destinations/{name}"),
            Some(json!({"EventDestination": definition})),
        )
        .await
    }

    async fn get_destinations(&self, set: &str) -> Reply {
        self.call(
            "GET",
            &format!("/v2/email/configuration-sets/{set}/event-destinations"),
            None,
        )
        .await
    }
}

/// The definition an SNS event destination publishing to `topic_arn` carries.
fn sns_definition(topic_arn: &str) -> Value {
    json!({
        "Enabled": true,
        "MatchingEventTypes": ["SEND"],
        "SnsDestination": {"TopicArn": topic_arn},
    })
}

/// The configuration set `name`, which the setup requires to be served.
async fn given_set(ses: &Ses, case: &str, name: &str) {
    let created = ses.create_set(json!({"ConfigurationSetName": name})).await;
    assert_eq!(
        created.status,
        200,
        "case {case:?}: setup CreateConfigurationSet expected 200, got {} {} ({})",
        created.status,
        created.error_code(),
        created.message()
    );
}

/// The topic ARN the destination `name` of `set` reports, or `None` when the set reports no
/// destination under that name.
async fn reported_topic(ses: &Ses, case: &str, set: &str, name: &str) -> Option<String> {
    let reply = ses.get_destinations(set).await;
    assert_eq!(
        reply.status,
        200,
        "case {case:?}: read of {set}'s event destinations expected 200, got {} {} ({})",
        reply.status,
        reply.error_code(),
        reply.message()
    );
    let destinations = match reply.member("EventDestinations") {
        Value::Array(destinations) => destinations,
        // A set holding no destination is read as the member carrying no value.
        Value::Null => Vec::new(),
        other => panic!("case {case:?}: expected an array of event destinations, got {other:?}"),
    };
    destinations
        .into_iter()
        .find(|destination| destination.get("Name").and_then(Value::as_str) == Some(name))
        .map(|destination| {
            destination
                .pointer("/SnsDestination/TopicArn")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string()
        })
}

/// The sentence a destination refused for its topic's key carries: the topic the definition
/// named, and the permissions that topic's key policy has to grant this service for the
/// destination to work. Written out here, so the suite pins the wording rather than reading it
/// back from the code under test.
fn refusal(topic_arn: &str) -> String {
    format!(
        "Access denied to KMS key for SNS topic <{topic_arn}>. Verify the KMS key policy grants \
         Amazon SES the kms:GenerateDataKey and kms:Decrypt permissions."
    )
}

/// Assert the attach `reply` was refused for the key of `topic_arn`, and that nothing was
/// stored under `DESTINATION`.
async fn assert_refused(ses: &Ses, case: &str, set: &str, topic_arn: &str, reply: &Reply) {
    assert_eq!(
        reply.status,
        400,
        "case {case:?}: expected 400, got {} {} ({})",
        reply.status,
        reply.error_code(),
        reply.message()
    );
    assert_eq!(
        reply.error_code(),
        "BadRequestException",
        "case {case:?}: expected BadRequestException, got {} ({})",
        reply.error_code(),
        reply.message()
    );
    assert_eq!(
        reply.message(),
        refusal(topic_arn),
        "case {case:?}: expected the key-policy refusal, got {:?}",
        reply.message()
    );
    assert_eq!(
        reported_topic(ses, case, set, DESTINATION).await,
        None,
        "case {case:?}: a refused destination must leave nothing behind"
    );
}

/// Assert the attach `reply` was served, and that the destination reports `topic_arn`.
async fn assert_served(ses: &Ses, case: &str, set: &str, topic_arn: &str, reply: &Reply) {
    assert_eq!(
        reply.status,
        200,
        "case {case:?}: expected 200, got {} {} ({})",
        reply.status,
        reply.error_code(),
        reply.message()
    );
    assert!(
        reply.is_empty_body(),
        "case {case:?}: the output shape declares no members, so the body must be empty, got {:?}",
        reply.member("EventDestinations")
    );
    let reported = reported_topic(ses, case, set, DESTINATION).await;
    assert_eq!(
        reported.as_deref(),
        Some(topic_arn),
        "case {case:?}: expected the stored destination to publish to {topic_arn:?}, got \
         {reported:?}"
    );
}

/// What a row puts the topic's `KmsMasterKeyId` on.
enum TopicKey {
    /// No key at all: the topic seals nothing, so this authority says nothing about it.
    None,
    /// A customer managed key the row creates, carrying the policy its function writes.
    Customer(fn(&Target) -> Value),
    /// The Amazon Web Services managed key behind the predefined `alias/aws/sns` alias,
    /// whose policy AWS writes and a customer cannot edit.
    AwsManaged,
}

/// One row of the table: the key the destination's topic seals its messages under, and whether
/// the attach is refused.
struct KeyCase {
    case: &'static str,
    /// The configuration set and the topic the row uses, which are its own.
    set: &'static str,
    topic: &'static str,
    key: TopicKey,
    /// Whether this service must refuse the destination.
    refused: bool,
}

/// The rows: the same attach, differing in what the topic's key says about it.
const KEY_CASES: &[KeyCase] = &[
    KeyCase {
        case: "a key whose policy grants this service both sealing operations",
        set: "admits-ses-set",
        topic: "admits-ses-topic",
        key: TopicKey::Customer(|_| key_policy(json!([seal_grant(None)]))),
        refused: false,
    },
    KeyCase {
        case: "a grant written with the wildcard spellings AWS's own key policies carry",
        set: "wildcard-actions-set",
        topic: "wildcard-actions-topic",
        key: TopicKey::Customer(|_| {
            key_policy(json!([grant(
                SES_SERVICE_PRINCIPAL,
                json!(["kms:GenerateDataKey*", "kms:Decrypt"]),
                None,
            )]))
        }),
        refused: false,
    },
    KeyCase {
        case: "a grant of every KMS action to this service",
        set: "every-action-set",
        topic: "every-action-topic",
        key: TopicKey::Customer(|_| {
            key_policy(json!([grant(SES_SERVICE_PRINCIPAL, json!("kms:*"), None)]))
        }),
        refused: false,
    },
    KeyCase {
        case: "a grant scoped to the account the events come from",
        set: "source-account-set",
        topic: "source-account-topic",
        key: TopicKey::Customer(|target| {
            key_policy(json!([seal_grant(Some(json!({
                "StringEquals": {"aws:SourceAccount": target.account_id},
            })))]))
        }),
        refused: false,
    },
    KeyCase {
        case: "a grant scoped to the configuration set the events come from",
        set: "source-arn-set",
        topic: "source-arn-topic",
        key: TopicKey::Customer(|target| {
            key_policy(json!([seal_grant(Some(json!({
                "StringEquals": {"aws:SourceArn": target.configuration_set_arn},
            })))]))
        }),
        refused: false,
    },
    KeyCase {
        case: "a grant scoped to this account's configuration sets by a pattern",
        set: "source-arn-pattern-set",
        topic: "source-arn-pattern-topic",
        key: TopicKey::Customer(|target| {
            key_policy(json!([seal_grant(Some(json!({
                "ArnLike": {
                    "aws:SourceArn": format!(
                        "arn:aws:ses:*:{}:configuration-set/*",
                        target.account_id,
                    ),
                },
            })))]))
        }),
        refused: false,
    },
    KeyCase {
        case: "a grant confined to the requests that reach the key through Amazon SNS",
        set: "via-service-set",
        topic: "via-service-topic",
        key: TopicKey::Customer(|target| {
            key_policy(json!([seal_grant(Some(json!({
                "StringEquals": {"kms:ViaService": target.via_service},
            })))]))
        }),
        refused: false,
    },
    KeyCase {
        case: "a topic sealing nothing, on no key at all",
        set: "no-key-set",
        topic: "no-key-topic",
        key: TopicKey::None,
        refused: false,
    },
    KeyCase {
        case: "a key whose policy grants this service the decrypt alone",
        set: "decrypt-only-set",
        topic: "decrypt-only-topic",
        key: TopicKey::Customer(|_| {
            key_policy(json!([grant(
                SES_SERVICE_PRINCIPAL,
                json!("kms:Decrypt"),
                None,
            )]))
        }),
        refused: true,
    },
    KeyCase {
        case: "a key whose policy grants this service the data key alone",
        set: "data-key-only-set",
        topic: "data-key-only-topic",
        key: TopicKey::Customer(|_| {
            key_policy(json!([grant(
                SES_SERVICE_PRINCIPAL,
                json!("kms:GenerateDataKey"),
                None,
            )]))
        }),
        refused: true,
    },
    KeyCase {
        case: "a key whose policy does not mention this service at all",
        set: "silent-policy-set",
        topic: "silent-policy-topic",
        key: TopicKey::Customer(|_| key_policy(Value::Null)),
        refused: true,
    },
    KeyCase {
        case: "a grant scoped to another account than the events come from",
        set: "other-account-set",
        topic: "other-account-topic",
        key: TopicKey::Customer(|_| {
            key_policy(json!([seal_grant(Some(json!({
                "StringEquals": {"aws:SourceAccount": "210987654321"},
            })))]))
        }),
        refused: true,
    },
    KeyCase {
        case: "a grant scoped to another configuration set than the events come from",
        set: "other-set-set",
        topic: "other-set-topic",
        key: TopicKey::Customer(|_| {
            key_policy(json!([seal_grant(Some(json!({
                "StringEquals": {"aws:SourceArn": configuration_set_arn("somebody-elses-set")},
            })))]))
        }),
        refused: true,
    },
    KeyCase {
        case: "a grant confined to requests reaching the key through another service",
        set: "other-via-service-set",
        topic: "other-via-service-topic",
        key: TopicKey::Customer(|_| {
            key_policy(json!([seal_grant(Some(json!({
                "StringEquals": {"kms:ViaService": format!("lambda.{REGION}.amazonaws.com")},
            })))]))
        }),
        refused: true,
    },
    KeyCase {
        case: "a grant of both sealing operations to another service principal",
        set: "other-principal-set",
        topic: "other-principal-topic",
        key: TopicKey::Customer(|_| {
            key_policy(json!([grant(
                "events.amazonaws.com",
                json!(["kms:GenerateDataKey", "kms:Decrypt"]),
                None,
            )]))
        }),
        refused: true,
    },
    KeyCase {
        case: "a grant of both sealing operations and a deny of one of them",
        set: "allow-and-deny-set",
        topic: "allow-and-deny-topic",
        key: TopicKey::Customer(|_| {
            key_policy(json!([
                seal_grant(None),
                {
                    "Sid": "deny-the-data-key",
                    "Effect": "Deny",
                    "Principal": {"Service": SES_SERVICE_PRINCIPAL},
                    "Action": "kms:GenerateDataKey",
                    "Resource": "*",
                },
            ]))
        }),
        refused: true,
    },
    KeyCase {
        case: "the Amazon Web Services managed key behind the predefined SNS alias",
        set: "aws-managed-set",
        topic: "aws-managed-topic",
        key: TopicKey::AwsManaged,
        refused: true,
    },
];

/// The topic a row attaches its destination to, with the key its row names already on it.
async fn given_row_topic(ses: &Ses, case: &KeyCase) -> String {
    let target = Target {
        account_id: account_id(),
        configuration_set_arn: configuration_set_arn(case.set),
        via_service: format!("sns.{REGION}.amazonaws.com"),
    };
    let master_key_id = match case.key {
        TopicKey::None => None,
        TopicKey::Customer(write) => {
            Some(given_key(ses, case.case, &write(&target)).await)
        }
        TopicKey::AwsManaged => Some(AWS_MANAGED_SNS_KEY_ALIAS.to_string()),
    };
    given_topic(ses, case.case, case.topic, master_key_id.as_deref()).await
}

#[tokio::test]
async fn an_sns_destination_is_served_exactly_where_the_topics_key_admits_this_service() {
    for row in KEY_CASES {
        let ses = Ses::with_sns_and_kms();
        let arn = given_row_topic(&ses, row).await;
        given_set(&ses, row.case, row.set).await;

        let reply = ses
            .create_destination(row.set, DESTINATION, sns_definition(&arn))
            .await;
        if row.refused {
            assert_refused(&ses, row.case, row.set, &arn, &reply).await;
        } else {
            assert_served(&ses, row.case, row.set, &arn, &reply).await;
        }
    }
}

#[tokio::test]
async fn the_same_attach_succeeds_once_the_key_policy_admits_this_service() {
    let case = "a key policy that starts admitting this service between two identical attaches";
    let ses = Ses::with_sns_and_kms();
    let key_arn = given_key(&ses, case, &key_policy(Value::Null)).await;
    let arn = given_topic(&ses, case, "probe-topic", Some(&key_arn)).await;
    given_set(&ses, case, "probe-set").await;

    let refused = ses
        .create_destination("probe-set", DESTINATION, sns_definition(&arn))
        .await;
    assert_refused(&ses, case, "probe-set", &arn, &refused).await;

    put_key_policy(&ses, case, &key_arn, &key_policy(json!([seal_grant(None)]))).await;
    let accepted = ses
        .create_destination("probe-set", DESTINATION, sns_definition(&arn))
        .await;
    assert_served(&ses, case, "probe-set", &arn, &accepted).await;
}

#[tokio::test]
async fn a_key_whose_state_admits_no_cryptographic_use_withholds_the_publish() {
    // A key no cryptographic operation can use right now seals nothing for anybody, so no event
    // could ever be published to a topic standing on it — however freely its policy admits this
    // service — and enabling the key again lifts the refusal with nothing else changed.
    let case = "a key disabled between two identical attaches";
    let ses = Ses::with_sns_and_kms();
    let key_arn = given_key(&ses, case, &key_policy(json!([seal_grant(None)]))).await;
    let arn = given_topic(&ses, case, "disabled-key-topic", Some(&key_arn)).await;
    given_set(&ses, case, "disabled-key-set").await;

    kms(&ses)
        .disable_key()
        .key_id(&key_arn)
        .send()
        .await
        .unwrap_or_else(|error| panic!("case {case:?}: DisableKey({key_arn}) failed: {error:?}"));
    let refused = ses
        .create_destination("disabled-key-set", DESTINATION, sns_definition(&arn))
        .await;
    assert_refused(&ses, case, "disabled-key-set", &arn, &refused).await;

    kms(&ses)
        .enable_key()
        .key_id(&key_arn)
        .send()
        .await
        .unwrap_or_else(|error| panic!("case {case:?}: EnableKey({key_arn}) failed: {error:?}"));
    let accepted = ses
        .create_destination("disabled-key-set", DESTINATION, sns_definition(&arn))
        .await;
    assert_served(&ses, case, "disabled-key-set", &arn, &accepted).await;
}

#[tokio::test]
async fn an_update_onto_a_topic_whose_key_withholds_the_seal_leaves_the_destination_alone() {
    let case = "an update moving a destination onto a topic whose key does not admit this service";
    let ses = Ses::with_sns_and_kms();
    let admitting = given_key(&ses, case, &key_policy(json!([seal_grant(None)]))).await;
    let withholding = given_key(&ses, case, &key_policy(Value::Null)).await;
    let served_topic = given_topic(&ses, case, "served-topic", Some(&admitting)).await;
    let withheld_topic = given_topic(&ses, case, "withheld-topic", Some(&withholding)).await;
    given_set(&ses, case, "update-set").await;

    let created = ses
        .create_destination("update-set", DESTINATION, sns_definition(&served_topic))
        .await;
    assert_served(&ses, case, "update-set", &served_topic, &created).await;

    let refused = ses
        .update_destination("update-set", DESTINATION, sns_definition(&withheld_topic))
        .await;
    assert_eq!(
        refused.status,
        400,
        "case {case:?}: expected 400, got {} {} ({})",
        refused.status,
        refused.error_code(),
        refused.message()
    );
    assert_eq!(
        refused.error_code(),
        "BadRequestException",
        "case {case:?}: expected BadRequestException, got {} ({})",
        refused.error_code(),
        refused.message()
    );
    assert_eq!(
        refused.message(),
        refusal(&withheld_topic),
        "case {case:?}: expected the key-policy refusal, got {:?}",
        refused.message()
    );
    let reported = reported_topic(&ses, case, "update-set", DESTINATION).await;
    assert_eq!(
        reported.as_deref(),
        Some(served_topic.as_str()),
        "case {case:?}: a refused update must leave the destination on {served_topic:?}, got \
         {reported:?}"
    );
}
