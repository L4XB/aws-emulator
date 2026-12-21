// SPDX-License-Identifier: CC0-1.0

//! What the ACCESS POLICY of the Amazon SNS topic an identity's notifications would be
//! published to decides about BINDING that topic — end to end over the wire, with Amazon SNS
//! mounted beside this service on ONE engine exactly as the assembled router mounts them.
//!
//! The RULE these cases pin: Amazon SES publishes an identity's bounce, complaint and delivery
//! notifications to the bound topic as its own service principal, so the topic's own resource
//! policy decides that publish before the topic is bound. A document's explicit `Deny` of the
//! publish for that principal is terminal — a topic of the account the identity belongs to needs
//! no grant of its own, so every other answer its policy gives leaves the topic bindable — and a
//! topic the policy withholds the publish from takes no notification at all, so
//! `SetIdentityNotificationTopic` refuses it in the member that named it (HTTP 400,
//! `InvalidParameterValue`, `"SNS topic "` + the `SnsTopic` the request carried + `" is
//! invalid."`) and NOTHING is stored: the identity keeps the topic it already had.
//!
//! The table spans what the rule generalises over: the effect and the shape of the statements
//! the topic's policy carries (the action spelled out, spelled with a wildcard and spelled as
//! another action; the principal named as this service, as another service and as every
//! principal; the resource named as this topic, as every resource and as another topic; a deny
//! beside an allow), the condition keys a statement scopes itself by and the values the publish
//! carries for them (the account the identity belongs to and the identity itself, each matched,
//! each mismatched and one matched by an ARN pattern), and the class of notification the request
//! names. The recorded case is ONE row of it.
//!
//! Every topic and policy here is written through Amazon SNS's OWN operations over the
//! in-process callback, so what the pre-flight reads is what Amazon SNS really holds. Each row
//! also holds the pre-flight to being a READ of the destination: after the call the topic's
//! policy is byte-identical to the one the row stored, Amazon SES having granted itself nothing.
//!
//! The same reading backs the topic a receipt rule's action publishes to
//! (`ses_receipt_rule_sns_topic_policy.rs`), which answers it in that member's own refusal.

use crate::harness::{
    account, allow_ses_publish, call, create_sns_topic as create_topic, deny_ses_publish, element,
    emulator_with_sns, error_envelope, field, map_entries, set_topic_policy, stored_topic_policy,
    topic_policy as policy, ANOTHER_ACCOUNT, REGION, SES_SERVICE_PRINCIPAL,
};
use serde_json::{json, Value};
use service_com_amazonaws_ses_simpleemailservice::ops::NOTIFICATION_TYPE_VALUES;
use smithy_server_runtime::MultiServiceRouter;

/// The ARN of the email identity `name` of this account in [`REGION`], which is the resource the
/// notification publish is made on behalf of and therefore what `aws:SourceArn` carries.
fn identity_arn(name: &str) -> String {
    format!("arn:aws:ses:{REGION}:{}:identity/{name}", account())
}

/// What a row's policy is written about: its own topic, the account the identity belongs to, the
/// identity the topic is bound to, and a topic that is NOT the one the request names.
struct Target {
    /// The ARN Amazon SNS minted for the row's own topic.
    topic_arn: String,
    /// The account this emulator serves, which is the account the identity belongs to.
    account_id: String,
    /// The ARN of the identity whose notifications the topic would take.
    identity_arn: String,
    /// Another topic's ARN, for a statement that is about a different resource.
    other_topic_arn: String,
}

/// One row of the table: what the topic says about the publish, and whether binding it must be
/// refused.
struct PolicyCase {
    /// What the row is, named in every assertion it makes.
    case: &'static str,
    /// The topic and identity names the row uses, which are its own.
    name: &'static str,
    /// The topic's access policy, or `None` to leave the one Amazon SNS generates in place.
    policy: Option<fn(&Target) -> Value>,
    /// Whether binding the topic must be refused.
    refused: bool,
}

/// The rows: one identity and one topic each, differing in what the topic's policy says about
/// the publish Amazon SES would make for that identity.
///
/// The policy document, the deny and the allow every row is written from are the shared
/// topic-policy fixtures ([`crate::harness::topic_policy`] and its two statements), so this suite
/// and the receipt-rule one state them once between them.
const POLICY_CASES: &[PolicyCase] = &[
    PolicyCase {
        case: "the access policy Amazon SNS generates for a topic whose owner set none",
        name: "default-policy",
        policy: None,
        refused: false,
    },
    PolicyCase {
        case: "an explicit deny of the publish to the Amazon SES service principal",
        name: "denied",
        policy: Some(|target| policy(json!([deny_ses_publish(&target.topic_arn)]))),
        refused: true,
    },
    PolicyCase {
        case: "a deny written with a wildcard action",
        name: "denied-wildcard-action",
        policy: Some(|target| {
            policy(json!([{
                "Sid": "deny-every-sns-action",
                "Effect": "Deny",
                "Principal": {"Service": SES_SERVICE_PRINCIPAL},
                "Action": "SNS:*",
                "Resource": target.topic_arn,
            }]))
        }),
        refused: true,
    },
    PolicyCase {
        case: "a deny of the publish to every principal on every resource",
        name: "denied-every-principal",
        policy: Some(|_| {
            policy(json!([{
                "Sid": "deny-everyone",
                "Effect": "Deny",
                "Principal": "*",
                "Action": "sns:Publish",
                "Resource": "*",
            }]))
        }),
        refused: true,
    },
    PolicyCase {
        case: "an allow and a deny of the same publish, where the deny wins",
        name: "denied-beside-allow",
        policy: Some(|target| {
            policy(json!([
                allow_ses_publish(&target.topic_arn),
                deny_ses_publish(&target.topic_arn),
            ]))
        }),
        refused: true,
    },
    PolicyCase {
        case: "a deny scoped to the account the identity belongs to",
        name: "denied-this-account",
        policy: Some(|target| {
            policy(json!([{
                "Sid": "deny-this-account",
                "Effect": "Deny",
                "Principal": {"Service": SES_SERVICE_PRINCIPAL},
                "Action": "sns:Publish",
                "Resource": target.topic_arn,
                "Condition": {"StringEquals": {"aws:SourceAccount": target.account_id}},
            }]))
        }),
        refused: true,
    },
    PolicyCase {
        case: "a deny scoped to the identity whose notifications the topic would take",
        name: "denied-this-identity",
        policy: Some(|target| {
            policy(json!([{
                "Sid": "deny-this-identity",
                "Effect": "Deny",
                "Principal": {"Service": SES_SERVICE_PRINCIPAL},
                "Action": "sns:Publish",
                "Resource": target.topic_arn,
                "Condition": {"StringEquals": {"aws:SourceArn": target.identity_arn}},
            }]))
        }),
        refused: true,
    },
    PolicyCase {
        case: "a deny scoped by an ARN pattern over the identities of this account",
        name: "denied-identity-pattern",
        policy: Some(|target| {
            policy(json!([{
                "Sid": "deny-every-identity-here",
                "Effect": "Deny",
                "Principal": {"Service": SES_SERVICE_PRINCIPAL},
                "Action": "sns:Publish",
                "Resource": target.topic_arn,
                "Condition": {"ArnLike": {"aws:SourceArn": format!(
                    "arn:aws:ses:{REGION}:{}:identity/*",
                    target.account_id
                )}},
            }]))
        }),
        refused: true,
    },
    PolicyCase {
        case: "an allow of the publish to the Amazon SES service principal",
        name: "allowed",
        policy: Some(|target| policy(json!([allow_ses_publish(&target.topic_arn)]))),
        refused: false,
    },
    PolicyCase {
        case: "a deny of another Amazon SNS action",
        name: "denied-other-action",
        policy: Some(|target| {
            policy(json!([{
                "Sid": "deny-subscribe",
                "Effect": "Deny",
                "Principal": {"Service": SES_SERVICE_PRINCIPAL},
                "Action": "sns:Subscribe",
                "Resource": target.topic_arn,
            }]))
        }),
        refused: false,
    },
    PolicyCase {
        case: "a deny of the publish to another service principal",
        name: "denied-other-principal",
        policy: Some(|target| {
            policy(json!([{
                "Sid": "deny-another-service",
                "Effect": "Deny",
                "Principal": {"Service": "events.amazonaws.com"},
                "Action": "sns:Publish",
                "Resource": target.topic_arn,
            }]))
        }),
        refused: false,
    },
    PolicyCase {
        case: "a deny of the publish on another topic",
        name: "denied-other-topic",
        policy: Some(|target| policy(json!([deny_ses_publish(&target.other_topic_arn)]))),
        refused: false,
    },
    PolicyCase {
        case: "a deny scoped to another account",
        name: "denied-other-account",
        policy: Some(|target| {
            policy(json!([{
                "Sid": "deny-another-account",
                "Effect": "Deny",
                "Principal": {"Service": SES_SERVICE_PRINCIPAL},
                "Action": "sns:Publish",
                "Resource": target.topic_arn,
                "Condition": {"StringEquals": {"aws:SourceAccount": ANOTHER_ACCOUNT}},
            }]))
        }),
        refused: false,
    },
    PolicyCase {
        case: "a deny scoped to another identity",
        name: "denied-other-identity",
        policy: Some(|target| {
            policy(json!([{
                "Sid": "deny-another-identity",
                "Effect": "Deny",
                "Principal": {"Service": SES_SERVICE_PRINCIPAL},
                "Action": "sns:Publish",
                "Resource": target.topic_arn,
                "Condition": {"StringEquals": {"aws:SourceArn": identity_arn(
                    "someone-else@example.com"
                )}},
            }]))
        }),
        refused: false,
    },
];

/// The sentence Amazon SES refuses an `SnsTopic` it could not publish to with: the fixed text
/// around the value the REQUEST carried. Written out here, so the suite pins the wording rather
/// than reading it back from the code under test.
fn refusal(topic_arn: &str) -> String {
    format!("SNS topic {topic_arn} is invalid.")
}

/// `VerifyEmailIdentity`, which is what puts an address in the identity list.
async fn verify_email(router: &MultiServiceRouter, address: &str) {
    let (status, body) = call(
        router,
        "VerifyEmailIdentity",
        &[field("EmailAddress", address)],
    )
    .await;
    assert_eq!(
        status, 200,
        "VerifyEmailIdentity({address:?}): expected 200, got {status} with {body}"
    );
}

/// `SetIdentityNotificationTopic`, as `(status, body)`.
async fn set_topic(
    router: &MultiServiceRouter,
    identity: &str,
    notification_type: &str,
    topic: &str,
) -> (u16, String) {
    call(
        router,
        "SetIdentityNotificationTopic",
        &[
            field("Identity", identity),
            field("NotificationType", notification_type),
            field("SnsTopic", topic),
        ],
    )
    .await
}

/// The topic `GetIdentityNotificationAttributes` reports for `notification_type`, read from the
/// identity's own entry — the round trip through the reader that reports what was bound. `None`
/// when the identity reports no member for that class at all, which is how this wire states that
/// the class has no topic.
async fn reported_topic(
    router: &MultiServiceRouter,
    identity: &str,
    notification_type: &str,
) -> Option<String> {
    let (status, body) = call(
        router,
        "GetIdentityNotificationAttributes",
        &[field("Identities.member.1", identity)],
    )
    .await;
    assert_eq!(
        status, 200,
        "GetIdentityNotificationAttributes({identity:?}): expected 200, got {status} with {body}"
    );
    let attributes = map_entries(&body)
        .into_iter()
        .find(|(key, _)| key == identity)
        .map(|(_, value)| value)
        .unwrap_or_else(|| panic!("{identity:?} must be reported"));
    element(&attributes, &format!("{notification_type}Topic"))
}

/// Assert that `body` is the modelled refusal of the topic `topic_arn`, at HTTP 400.
fn assert_refused(case: &str, status: u16, body: &str, topic_arn: &str) {
    let (code, message) = error_envelope(body);
    let answered = (status, code, message);
    let expected = (
        400,
        Some("InvalidParameterValue".to_string()),
        Some(refusal(topic_arn)),
    );
    assert_eq!(
        answered, expected,
        "case {case:?}: expected {expected:?}, got {answered:?} with {body}"
    );
}

/// A topic is bound to one class of an identity's notifications only where the topic's own
/// access policy leaves Amazon SES the publish, and a refused call leaves the identity's
/// last-good topic — and the topic's policy — exactly as they were.
#[tokio::test]
async fn the_topic_access_policy_decides_whether_the_topic_is_bound() {
    let router = emulator_with_sns();
    let other_topic_arn = create_topic(&router, "the fixtures", "ses-policy-other").await;
    // The rule holds for every class of notification, so the rows are driven through them in
    // turn.
    for (index, row) in POLICY_CASES.iter().enumerate() {
        let notification_type = NOTIFICATION_TYPE_VALUES[index % NOTIFICATION_TYPE_VALUES.len()];
        let case = format!("{} as the {notification_type} topic", row.case);
        let identity = format!("{}@example.com", row.name);
        verify_email(&router, &identity).await;

        // The identity starts out with a topic whose policy says nothing about the publish, so
        // what a refused call must leave behind is an observable last-good state.
        let live = create_topic(&router, &case, &format!("ses-policy-control-{index}")).await;
        let (status, body) = set_topic(&router, &identity, notification_type, &live).await;
        assert_eq!(
            status, 200,
            "case {case:?}: the identity's first topic: expected 200, got {status} with {body}"
        );

        let topic_arn = create_topic(&router, &case, &format!("ses-policy-{}", row.name)).await;
        if let Some(written) = row.policy {
            let target = Target {
                topic_arn: topic_arn.clone(),
                account_id: account(),
                identity_arn: identity_arn(&identity),
                other_topic_arn: other_topic_arn.clone(),
            };
            set_topic_policy(&router, &case, &topic_arn, &written(&target).to_string()).await;
        }
        let policy_before = stored_topic_policy(&router, &case, &topic_arn).await;

        let (status, body) = set_topic(&router, &identity, notification_type, &topic_arn).await;
        let reported = reported_topic(&router, &identity, notification_type).await;

        if row.refused {
            assert_refused(&case, status, &body, &topic_arn);
            assert_eq!(
                reported.as_deref(),
                Some(live.as_str()),
                "case {case:?}: the refused call must leave the bound topic on {live}, got \
                 {reported:?}"
            );
        } else {
            assert_eq!(
                status, 200,
                "case {case:?}: expected the topic to be bound, got {status} with {body}"
            );
            assert_eq!(
                reported.as_deref(),
                Some(topic_arn.as_str()),
                "case {case:?}: expected the identity to report {topic_arn}, got {reported:?}"
            );
        }

        // Whichever way it went, the pre-flight only READ the topic: Amazon SES granted itself
        // nothing on the way through.
        let policy_after = stored_topic_policy(&router, &case, &topic_arn).await;
        assert_eq!(
            policy_after, policy_before,
            "case {case:?}: the topic's policy must be left as it was, got {policy_after}"
        );
    }
}

/// The restore leg: the refusal is about the topic's policy, not about the request, so the
/// IDENTICAL call is served the moment the deny is taken out — and refused again the moment it
/// is written back, because nothing about the topic is cached.
#[tokio::test]
async fn the_same_call_is_served_once_the_policy_leaves_the_publish() {
    let router = emulator_with_sns();
    let case = "a call re-issued once the topic's policy leaves the publish";
    let identity = "policy-restore@example.com";
    verify_email(&router, identity).await;
    let topic_arn = create_topic(&router, case, "ses-policy-restored").await;
    let denying = policy(json!([deny_ses_publish(&topic_arn)])).to_string();
    let allowing = policy(json!([allow_ses_publish(&topic_arn)])).to_string();

    set_topic_policy(&router, case, &topic_arn, &denying).await;
    let (status, body) = set_topic(&router, identity, "Bounce", &topic_arn).await;
    assert_refused(case, status, &body, &topic_arn);
    let reported = reported_topic(&router, identity, "Bounce").await;
    assert_eq!(
        reported, None,
        "case {case:?}: the refused call must bind no topic, and a class with no topic is \
         reported by no member at all, got {reported:?}"
    );

    set_topic_policy(&router, case, &topic_arn, &allowing).await;
    let (status, body) = set_topic(&router, identity, "Bounce", &topic_arn).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected the re-issued call to be served, got {status} with {body}"
    );
    let reported = reported_topic(&router, identity, "Bounce").await;
    assert_eq!(
        reported.as_deref(),
        Some(topic_arn.as_str()),
        "case {case:?}: expected the identity to report {topic_arn}, got {reported:?}"
    );

    set_topic_policy(&router, case, &topic_arn, &denying).await;
    let (status, body) = set_topic(&router, identity, "Bounce", &topic_arn).await;
    assert_refused(case, status, &body, &topic_arn);
    let reported = reported_topic(&router, identity, "Bounce").await;
    assert_eq!(
        reported.as_deref(),
        Some(topic_arn.as_str()),
        "case {case:?}: the refused call must leave the bound topic in place, got {reported:?}"
    );
}
