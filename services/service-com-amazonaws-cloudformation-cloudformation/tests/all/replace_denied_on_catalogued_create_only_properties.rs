// SPDX-License-Identifier: CC0-1.0

//! The stack policy a client protects a resource with, held against a change to a property
//! the OWNING SERVICE fixes when it creates the resource, end to end over the awsQuery wire.
//!
//! **The rule under test.** Which update action a stack policy is asked about follows from
//! what the plan says the update DOES to the resource: a planned change that recreates it
//! ("will be replaced with a new physical resource id") is an `Update:Replace`, one that keeps
//! its physical id is an `Update:Modify`. A property is one the resource cannot take a new
//! value for exactly when the service that owns it publishes no call that writes it on the
//! resource that exists — whether that property is the resource's NAME or one the type's own
//! create-only set names — so such a change is planned as `Action` `Modify` with `Replacement`
//! `True` and that property's `RequiresRecreation` `Always`, and a statement denying
//! `Update:Replace` on that logical id fails the update instead of letting it through.
//!
//! The two halves travel together: a plan that called such a change an in-place modify would
//! be weighed against `Update:Modify`, so a client's Deny on `Update:Replace` would never be
//! consulted and the resource it protects would be recreated anyway.
//!
//! The rows differ along what the rule generalises over: which create-only property the
//! revision restates (the protocol a subscription is delivered over, the endpoint it reaches,
//! the serial an access key is rotated with), which resource TYPE holds it — so the rule is
//! not keyed to one type's schema — and, as the row that must NOT be denied, a property of the
//! same resource that its owning service does write in place. Each row's create-only property
//! comes from its type's own published update behaviour: Amazon SNS answers `Subscribe` with a
//! subscription fixed to one topic, protocol and endpoint and publishes only
//! `SetSubscriptionAttributes` for a live one (whose `AttributeName` names none of those
//! three), while a `FilterPolicy` IS one of those attributes; and an access key belongs to the
//! user `CreateAccessKey` minted it for and carries the serial the template rotates it with.
//!
//! Both operations that deploy an update to a live stack are exercised: the denied plan is
//! carried out through `ExecuteChangeSet`, and the same revision is deployed through
//! `UpdateStack` once the Deny is lifted — which is what shows the denial blocked a
//! replacement that otherwise really happens. Each half is read off the resource itself: the
//! identifier the stack publishes for it, and — for the change the owning service writes in
//! place — the value Amazon SNS reports for that subscription through its own wire.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::change_set_lifecycle::settle_the_store;
use crate::harness::physical_resource_id;
use crate::stack_lifecycle::{
    acknowledging_iam, call, create_stack, member, resource_event_reason, router_with_engine,
    settled_stack, sns, xml_blocks, xml_text,
};
use service_com_amazonaws_cloudformation_cloudformation::state::change_plan::{
    replacement, requires_recreation,
};
use service_com_amazonaws_cloudformation_cloudformation::state::stack_policy::{
    update_action, RESOURCE_PREFIX,
};
use service_com_amazonaws_cloudformation_cloudformation::state::{
    change_action, resource_status, status,
};

/// The name every row creates its change set under.
const CHANGE_SET: &str = "protected-revision";

/// The blanket permission every documented stack policy that means to allow anything carries,
/// which the one Deny under test sits behind — so what a row proves is the Deny's own doing
/// and not the absence of a permission.
const ALLOW_EVERYTHING: &str =
    r#"{"Effect":"Allow","Action":"Update:*","Principal":"*","Resource":"*"}"#;

/// The statement a client protects one resource with: no permission to replace the resource
/// that logical id names, spelled with the action and the resource prefix the policy grammar
/// uses.
fn deny_replace(logical_id: &str) -> String {
    format!(
        r#"{{"Effect":"Deny","Action":"{}","Principal":"*","Resource":"{RESOURCE_PREFIX}{logical_id}"}}"#,
        update_action::REPLACE
    )
}

/// The policy document a row sets, its statements in document order.
fn policy_of(statements: &[&str]) -> String {
    format!(r#"{{"Statement":[{}]}}"#, statements.join(","))
}

/// The position of the Deny in the document every row sets, counted from ONE as a denial
/// reports it — the second statement, behind the blanket `Allow`.
const DENY_STATEMENT: usize = 2;

/// One row: the stack it deploys, the resource whose planned change the policy is asked
/// about, and the two revisions of that resource's properties.
struct Row {
    case: &'static str,
    stack: &'static str,
    /// The logical id the protected resource is declared under.
    protected: &'static str,
    /// The whole template, built from the stack's name and the protected resource's
    /// properties.
    template: fn(&str, &Value) -> String,
    before: fn() -> Value,
    after: fn() -> Value,
    /// The properties the second revision restates, which the plan must report a detail for.
    moved: &'static [&'static str],
    /// Whether restating them RECREATES the resource, which is what decides both halves of
    /// the rule: the `Replacement` the plan reports and the permission the policy is asked
    /// for.
    recreated: bool,
    /// Whether the template declares an IAM resource, which every deployment of it has to
    /// acknowledge.
    iam: bool,
    /// For a row whose resource is an Amazon SNS subscription and whose change that service
    /// writes IN PLACE: the attribute Amazon SNS must report the revision's own value for, so
    /// the in-place half of the rule is read off the live resource rather than inferred from
    /// the stack's status. `None` for a row whose change recreates the resource, which the new
    /// identifier already shows.
    subscription_attribute: Option<&'static str>,
}

/// A topic and one subscription on it, the subscription carrying `properties` beside the
/// `TopicArn` that names the topic of the same template.
fn subscription_template(stack: &str, properties: &Value) -> String {
    let mut declared = properties.clone();
    declared["TopicArn"] = json!({"Ref": "Topic"});
    json!({
        "Resources": {
            "Topic": {
                "Type": "AWS::SNS::Topic",
                "Properties": {"TopicName": format!("{stack}-topic")},
            },
            "Sub": {"Type": "AWS::SNS::Subscription", "Properties": declared},
        }
    })
    .to_string()
}

/// A user and one access key of that user, the key carrying `properties` beside the
/// `UserName` that names the user of the same template.
fn access_key_template(stack: &str, properties: &Value) -> String {
    let mut declared = properties.clone();
    declared["UserName"] = json!({"Ref": "User"});
    json!({
        "Resources": {
            "User": {
                "Type": "AWS::IAM::User",
                "Properties": {"UserName": format!("{stack}-user")},
            },
            "Key": {"Type": "AWS::IAM::AccessKey", "Properties": declared},
        }
    })
    .to_string()
}

fn rows() -> Vec<Row> {
    vec![
        // The protocol a subscription is delivered over: `Subscribe` fixes it and
        // `SetSubscriptionAttributes` writes no such attribute, so restating it asks for a
        // different subscription. The two values are protocols whose endpoint is written the
        // same way ("for the email protocol, the endpoint is an email address"), so this row
        // moves the protocol and nothing else.
        Row {
            case: "the protocol a subscription is delivered over",
            stack: "replace-deny-protocol",
            protected: "Sub",
            template: subscription_template,
            before: || json!({"Protocol": "email", "Endpoint": "alerts@example.com"}),
            after: || json!({"Protocol": "email-json", "Endpoint": "alerts@example.com"}),
            moved: &["Protocol"],
            recreated: true,
            iam: false,
            subscription_attribute: None,
        },
        // The endpoint it reaches, which `Subscribe` fixes alike: a second create-only
        // property of the same type.
        Row {
            case: "the endpoint a subscription delivers to",
            stack: "replace-deny-endpoint",
            protected: "Sub",
            template: subscription_template,
            before: || json!({"Protocol": "email", "Endpoint": "first@example.com"}),
            after: || json!({"Protocol": "email", "Endpoint": "second@example.com"}),
            moved: &["Endpoint"],
            recreated: true,
            iam: false,
            subscription_attribute: None,
        },
        // The other half of the rule on the same type: a filter policy IS one of the
        // attributes `SetSubscriptionAttributes` writes on a live subscription, so the plan
        // recreates nothing and the policy is asked for `Update:Modify` — which the Deny on
        // `Update:Replace` does not withhold.
        Row {
            case: "a filter policy the owning service writes in place",
            stack: "replace-deny-filter",
            protected: "Sub",
            template: subscription_template,
            before: || {
                json!({
                    "Protocol": "email",
                    "Endpoint": "filtered@example.com",
                    "FilterPolicy": {"colour": ["red"]},
                })
            },
            after: || {
                json!({
                    "Protocol": "email",
                    "Endpoint": "filtered@example.com",
                    "FilterPolicy": {"colour": ["blue"]},
                })
            },
            moved: &["FilterPolicy"],
            recreated: false,
            iam: false,
            subscription_attribute: Some("FilterPolicy"),
        },
        // Another TYPE, so the rule is not one type's schema: an access key carries the
        // serial the template rotates it with ("incrementing this value notifies
        // CloudFormation that you want to rotate your access key"), and rotating it replaces
        // the key.
        Row {
            case: "the serial an access key is rotated with",
            stack: "replace-deny-serial",
            protected: "Key",
            template: access_key_template,
            before: || json!({"Serial": 1}),
            after: || json!({"Serial": 2}),
            moved: &["Serial"],
            recreated: true,
            iam: true,
            subscription_attribute: None,
        },
    ]
}

/// `SetStackPolicy` with a document, asserted to succeed.
async fn set_policy(router: &MultiServiceRouter, case: &str, stack: &str, policy: &str) {
    let (code, body) = call(
        router,
        "SetStackPolicy",
        &[
            member("StackName", stack),
            member("StackPolicyBody", policy),
        ],
    )
    .await;
    assert_eq!(
        code, 200,
        "case {case:?}: SetStackPolicy must answer 200, got {code} {body}"
    );
}

/// The `StackStatus` a stack settles on, with the store's due transitions pulled into the
/// past first so what is waited for is the emulator's own settling rather than the clock.
async fn settled_status(
    router: &MultiServiceRouter,
    engine: &std::sync::Arc<engine::InMemoryEngine>,
    case: &str,
    stack: &str,
) -> String {
    settle_the_store(router, engine).await;
    let body = settled_stack(router, case, stack).await;
    xml_text(&body, "StackStatus").unwrap_or_default()
}

/// One value as a subscription's attribute map carries it: a string stays itself, and every
/// other JSON value is its own compact JSON — which is what a template declaring a policy as a
/// document asks for.
fn attribute_text(value: &Value) -> String {
    match value {
        Value::String(text) => text.clone(),
        other => other.to_string(),
    }
}

/// The attribute map Amazon SNS reports for one subscription, read through that service's own
/// wire — the only read it publishes of a subscription's configuration.
async fn subscription_attributes(
    router: &MultiServiceRouter,
    case: &str,
    arn: &str,
) -> Vec<(String, String)> {
    let (code, body) = sns(
        router,
        "GetSubscriptionAttributes",
        &[("SubscriptionArn", arn)],
    )
    .await;
    assert_eq!(
        code, 200,
        "case {case:?}: GetSubscriptionAttributes({arn}) must answer 200, got {code} {body}"
    );
    xml_blocks(&body, "entry")
        .iter()
        .filter_map(|entry| {
            Some((
                xml_text(entry, "key")?,
                xml_text(entry, "value").unwrap_or_default(),
            ))
        })
        .collect()
}

/// The `(Name, RequiresRecreation)` pairs one planned change's `Details` carries.
fn detail_recreations(planned: &str) -> Vec<(String, String)> {
    xml_blocks(planned, "Details")
        .first()
        .map(|details| {
            xml_blocks(details, "member")
                .iter()
                .map(|entry| {
                    (
                        xml_text(entry, "Name").unwrap_or_default(),
                        xml_text(entry, "RequiresRecreation").unwrap_or_default(),
                    )
                })
                .collect()
        })
        .unwrap_or_default()
}

#[tokio::test]
async fn a_create_only_change_is_planned_as_a_replacement_and_the_policy_blocks_it() {
    let (router, engine) = router_with_engine();
    for row in rows() {
        let created = (row.template)(row.stack, &(row.before)());
        let updated = (row.template)(row.stack, &(row.after)());
        let acknowledged: Vec<(String, String)> = if row.iam {
            acknowledging_iam(&[])
        } else {
            Vec::new()
        };

        let (code, body) = create_stack(&router, row.stack, &created, &acknowledged).await;
        assert_eq!(
            code, 200,
            "case {:?}: CreateStack must answer 200, got {code} {body}",
            row.case
        );
        let reported = settled_status(&router, &engine, row.case, row.stack).await;
        assert_eq!(
            reported,
            status::CREATE_COMPLETE,
            "case {:?}: the stack must create every resource it declares, got {reported:?}",
            row.case
        );
        let first_id = physical_resource_id(&router, row.case, row.stack, row.protected).await;

        // The plan a client reviews before executing, which is also what the policy in force
        // is weighed against.
        let mut members = vec![
            member("StackName", row.stack),
            member("ChangeSetName", CHANGE_SET),
            member("TemplateBody", &updated),
        ];
        members.extend_from_slice(&acknowledged);
        let (code, body) = call(&router, "CreateChangeSet", &members).await;
        assert_eq!(
            code, 200,
            "case {:?}: CreateChangeSet must answer 200, got {code} {body}",
            row.case
        );
        settle_the_store(&router, &engine).await;
        let (code, body) = call(
            &router,
            "DescribeChangeSet",
            &[
                member("ChangeSetName", CHANGE_SET),
                member("StackName", row.stack),
            ],
        )
        .await;
        assert_eq!(
            code, 200,
            "case {:?}: DescribeChangeSet must answer 200, got {code} {body}",
            row.case
        );
        let planned = xml_blocks(&body, "ResourceChange")
            .into_iter()
            .find(|change| {
                xml_text(change, "LogicalResourceId").as_deref() == Some(row.protected)
            })
            .unwrap_or_else(|| {
                panic!(
                    "case {:?}: the plan must carry the protected resource's own change, \
                     got {body}",
                    row.case
                )
            });
        assert_eq!(
            xml_text(&planned, "Action").as_deref(),
            Some(change_action::MODIFY),
            "case {:?}: a revision of a resource the stack has is a Modify, got {planned}",
            row.case
        );
        let expected_replacement = if row.recreated {
            replacement::TRUE
        } else {
            replacement::FALSE
        };
        assert_eq!(
            xml_text(&planned, "Replacement").as_deref(),
            Some(expected_replacement),
            "case {:?}: the plan must report Replacement {expected_replacement}, got {planned}",
            row.case
        );
        let expected_recreation = if row.recreated {
            requires_recreation::ALWAYS
        } else {
            requires_recreation::NEVER
        };
        let recreations = detail_recreations(&planned);
        for property in row.moved {
            let wanted = ((*property).to_string(), expected_recreation.to_string());
            assert!(
                recreations.contains(&wanted),
                "case {:?}: the plan must report {property} as {expected_recreation}, got \
                 {recreations:?}",
                row.case
            );
        }

        // The protection a client puts on that resource, and the execution of the very plan
        // just reviewed.
        set_policy(
            &router,
            row.case,
            row.stack,
            &policy_of(&[ALLOW_EVERYTHING, &deny_replace(row.protected)]),
        )
        .await;
        let (code, body) = call(
            &router,
            "ExecuteChangeSet",
            &[
                member("ChangeSetName", CHANGE_SET),
                member("StackName", row.stack),
            ],
        )
        .await;
        assert_eq!(
            code, 200,
            "case {:?}: ExecuteChangeSet must be accepted, got {code} {body}",
            row.case
        );
        let reported = settled_status(&router, &engine, row.case, row.stack).await;
        if row.recreated {
            assert_eq!(
                reported,
                status::UPDATE_ROLLBACK_COMPLETE,
                "case {:?}: the Deny on {} must fail the update, got {reported:?}",
                row.case,
                update_action::REPLACE
            );
            let reason = resource_event_reason(
                &router,
                row.stack,
                row.protected,
                resource_status::UPDATE_FAILED,
            )
            .await;
            let wanted = format!(
                "Action denied by stack policy: Statement [#{DENY_STATEMENT}] does not allow \
                 [{}] for resource [{RESOURCE_PREFIX}{}];",
                update_action::REPLACE, row.protected
            );
            assert_eq!(
                reason, wanted,
                "case {:?}: the denied resource's event must name the statement that \
                 blocked it, got {reason:?}",
                row.case
            );
        } else {
            assert_eq!(
                reported,
                status::UPDATE_COMPLETE,
                "case {:?}: a change the owning service writes in place is held to {}, which \
                 the same policy permits, got {reported:?}",
                row.case,
                update_action::MODIFY
            );
        }

        // Either way the resource keeps the identifier it had: the denied replacement did not
        // happen at all, and the permitted change reached the resource that exists.
        let kept_id = physical_resource_id(&router, row.case, row.stack, row.protected).await;
        assert_eq!(
            kept_id, first_id,
            "case {:?}: the resource must keep the identifier it had, got {kept_id:?}",
            row.case
        );

        // ...and where the owning service writes the change in place, its own read reports the
        // revision's value on that resource, so the permitted half of the rule is observed
        // rather than inferred from the stack's status.
        if let Some(attribute) = row.subscription_attribute {
            let wanted = attribute_text(&(row.after)()[attribute]);
            let held = subscription_attributes(&router, row.case, &kept_id).await;
            assert!(
                held.contains(&(attribute.to_string(), wanted.clone())),
                "case {:?}: Amazon SNS must report {attribute} as {wanted:?} on the \
                 subscription the update kept, got {held:?}",
                row.case
            );
        }

        // ...and the denial really was the policy's doing: the same revision, deployed once
        // the Deny is lifted, replaces the resource and the stack publishes the new
        // identifier.
        if row.recreated {
            set_policy(
                &router,
                row.case,
                row.stack,
                &policy_of(&[ALLOW_EVERYTHING]),
            )
            .await;
            let mut members = vec![
                member("StackName", row.stack),
                member("TemplateBody", &updated),
            ];
            members.extend_from_slice(&acknowledged);
            let (code, body) = call(&router, "UpdateStack", &members).await;
            assert_eq!(
                code, 200,
                "case {:?}: UpdateStack must be accepted once the Deny is lifted, got {code} \
                 {body}",
                row.case
            );
            let reported = settled_status(&router, &engine, row.case, row.stack).await;
            assert_eq!(
                reported,
                status::UPDATE_COMPLETE,
                "case {:?}: the permitted revision must be deployed, got {reported:?}",
                row.case
            );
            let replaced_id =
                physical_resource_id(&router, row.case, row.stack, row.protected).await;
            assert_ne!(
                replaced_id, first_id,
                "case {:?}: the revision the policy had blocked must recreate the resource, \
                 got {replaced_id:?}",
                row.case
            );
        }
    }
}
