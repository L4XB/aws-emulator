// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for what a Route 53 Resolver sharing policy may GRANT and
//! WHICH RESOURCE it may grant it on.
//!
//! Two rules are under test, each stated by the model on the member that carries
//! the document:
//!
//! * `PutResolverQueryLogConfigPolicy$ResolverQueryLogConfigPolicy` lists the
//!   operations a document "can specify in the Actions section of the
//!   statement", so a document naming an operation beyond them asks for a share
//!   the service cannot make and is refused with that plane's coded sentence;
//!   nothing is stored, so a read of the configuration's policy is denied.
//! * `PutResolverRulePolicy$ResolverRulePolicy` says "in the Resource section of
//!   the statement, specify the ARN for the rule that you want to share with
//!   another account. Specify the same ARN that you specified in Arn", so a
//!   statement naming another resource is refused with `InvalidPolicyDocument`
//!   and both rules stay readable.
//!
//! Every case goes over the wire the service actually speaks (awsJson1_1,
//! `POST /` with `X-Amz-Target: Route53Resolver.<OperationName>`), through the
//! same router the emulator mounts, so what is asserted is the HTTP behaviour
//! and not a handler called directly. The transport helpers are the shared ones
//! in [`super::harness`].

use serde_json::{json, Value};

use super::harness::{call, emulator, error_type, ok, string_member, Emulator};

/// An account other than the one this emulator's resources belong to, so a
/// document that names it shares the resource with somebody else.
const OTHER_ACCOUNT: &str = "123456789012";

/// The operations a share of one query logging configuration delegates.
///
/// Source: the model's documentation of the member that carries the document,
/// `smithy_query(query="doc",shape="PutResolverQueryLogConfigPolicyRequest",member="ResolverQueryLogConfigPolicy")`,
/// which lists the operations "you can specify ... in the `Actions` section of
/// the statement".
const QUERY_LOG_ACTIONS: &[&str] = &[
    "route53resolver:AssociateResolverQueryLogConfig",
    "route53resolver:DisassociateResolverQueryLogConfig",
    "route53resolver:ListResolverQueryLogConfigs",
];

/// The operations a share of one Resolver rule delegates, from the same place
/// in the model.
const RESOLVER_RULE_ACTIONS: &[&str] = &[
    "route53resolver:GetResolverRule",
    "route53resolver:AssociateResolverRule",
    "route53resolver:DisassociateResolverRule",
    "route53resolver:ListResolverRules",
    "route53resolver:ListResolverRuleAssociations",
];

/// The whole sentence a query-logging sharing document the service will not
/// attach is refused with — entirely fixed text behind the plane's code for the
/// fault, echoing nothing of the document.
const QUERY_LOG_POLICY_REFUSAL: &str =
    "[RSLVR-00312] The specified IAM policy for sharing a query logging configuration with \
     another AWS account is invalid.";

/// The whole message a Resolver rule's sharing document is refused with.
const RULE_POLICY_REFUSAL: &str = "[RSLVR-00312] Invalid Policy";

/// A document whose one statement shares `arn` with another account and
/// delegates `actions`.
fn document(actions: Value, arn: &str) -> String {
    json!({
        "Version": "2012-10-17",
        "Statement": [{
            "Effect": "Allow",
            "Principal": { "AWS": OTHER_ACCOUNT },
            "Action": actions,
            "Resource": arn,
        }],
    })
    .to_string()
}

/// The `Action` section naming every operation of `actions`.
fn action_list(actions: &[&str]) -> Value {
    Value::Array(actions.iter().map(|action| json!(action)).collect())
}

/// Create a query logging configuration and answer its ARN.
async fn query_log_config(router: &Emulator, creator: &str) -> String {
    router.hold_query_log_destinations(["arn:aws:s3:::amzn-s3-demo-bucket"]);
    let created = ok(
        router,
        "CreateResolverQueryLogConfig",
        json!({
            "CreatorRequestId": creator,
            "Name": creator,
            "DestinationArn": "arn:aws:s3:::amzn-s3-demo-bucket",
        }),
    )
    .await;
    string_member(
        created
            .get("ResolverQueryLogConfig")
            .expect("the create answers a ResolverQueryLogConfig"),
        "Arn",
    )
}

/// Create one SYSTEM Resolver rule — which needs no endpoint and no target
/// addresses — and answer its ARN.
async fn resolver_rule(router: &Emulator, name: &str) -> String {
    let created = ok(
        router,
        "CreateResolverRule",
        json!({
            "CreatorRequestId": name,
            "Name": name,
            "RuleType": "SYSTEM",
            "DomainName": format!("{name}.example.test"),
        }),
    )
    .await;
    string_member(
        created
            .get("ResolverRule")
            .expect("the create answers a ResolverRule"),
        "Arn",
    )
}

/// A query-logging sharing document that grants an operation outside the
/// shareable set is refused, and nothing is stored for it: the read of the
/// configuration's policy answers the plane's denial.
///
/// The rows span the ways a document can reach past the set: one operation
/// beyond it, the whole set plus one, an operation of another plane's set, the
/// wildcard that names every operation of the service, and the wildcard over
/// everything. A row of the set itself is attached, which is what shows the
/// refusals are about the operations named and not about the document.
#[tokio::test]
async fn a_query_logging_policy_granting_more_than_the_share_is_refused() {
    let router = emulator();
    let arn = query_log_config(&router, "share-actions").await;

    let mut with_extra: Vec<&str> = QUERY_LOG_ACTIONS.to_vec();
    with_extra.push("route53resolver:DeleteResolverQueryLogConfig");

    for (case, actions) in [
        (
            "one operation the share does not grant",
            json!(["route53resolver:DeleteResolverQueryLogConfig"]),
        ),
        ("the shareable set and one more", action_list(&with_extra)),
        (
            "an operation of another plane's set",
            json!(["route53resolver:GetResolverRule"]),
        ),
        (
            "every operation of the service, by wildcard",
            json!("route53resolver:*"),
        ),
        ("every operation at all, by wildcard", json!("*")),
    ] {
        let policy = document(actions, &arn);
        let (status, refused) = call(
            &router,
            "PutResolverQueryLogConfigPolicy",
            json!({ "Arn": arn.clone(), "ResolverQueryLogConfigPolicy": policy }),
        )
        .await;
        assert_eq!(
            status, 400,
            "case {case:?}: a document granting more than the share must be refused, got \
             {status}: {refused}"
        );
        assert!(
            error_type(&refused).contains("InvalidRequestException"),
            "case {case:?}: the refusal must name InvalidRequestException, got {refused}"
        );
        assert_eq!(
            string_member(&refused, "Message"),
            QUERY_LOG_POLICY_REFUSAL,
            "case {case:?}: the refusal must state this fault's coded sentence, got {refused}"
        );

        // Nothing was stored: a configuration with no policy grants the caller
        // nothing, which the read reports as the plane's denial.
        let (status, denied) = call(
            &router,
            "GetResolverQueryLogConfigPolicy",
            json!({ "Arn": arn.clone() }),
        )
        .await;
        assert_eq!(
            status, 400,
            "case {case:?}: with no policy stored the read must be denied, got {status}: {denied}"
        );
        assert!(
            error_type(&denied).contains("AccessDeniedException"),
            "case {case:?}: the read must answer AccessDeniedException, got {denied}"
        );
    }

    // A document naming the operations of the shareable set is attached and
    // read back.
    let shared = document(action_list(QUERY_LOG_ACTIONS), &arn);
    ok(
        &router,
        "PutResolverQueryLogConfigPolicy",
        json!({ "Arn": arn.clone(), "ResolverQueryLogConfigPolicy": shared }),
    )
    .await;
    let read = ok(
        &router,
        "GetResolverQueryLogConfigPolicy",
        json!({ "Arn": arn.clone() }),
    )
    .await;
    assert!(
        !string_member(&read, "ResolverQueryLogConfigPolicy").is_empty(),
        "the attached document must be reported back, got {read}"
    );
}

/// A rule's sharing document whose statement names a resource other than the
/// rule being shared is refused, and both rules stay readable with no policy
/// attached.
///
/// The rows span the ways a `Resource` can name something else: another rule's
/// ARN, the wildcard over every resource, a prefix wildcard, and a document
/// whose SECOND statement names the other rule.
#[tokio::test]
async fn a_rule_policy_naming_another_resource_is_refused() {
    let router = emulator();
    let shared = resolver_rule(&router, "shared-rule").await;
    let other = resolver_rule(&router, "other-rule").await;

    let actions = action_list(RESOLVER_RULE_ACTIONS);
    let two_statements = json!({
        "Version": "2012-10-17",
        "Statement": [
            {
                "Effect": "Allow",
                "Principal": { "AWS": OTHER_ACCOUNT },
                "Action": actions.clone(),
                "Resource": shared,
            },
            {
                "Effect": "Allow",
                "Principal": { "AWS": OTHER_ACCOUNT },
                "Action": actions.clone(),
                "Resource": other,
            },
        ],
    })
    .to_string();

    for (case, policy) in [
        ("another rule's ARN", document(actions.clone(), &other)),
        ("the wildcard over every resource", document(actions.clone(), "*")),
        (
            "a prefix wildcard over the rules of the account",
            document(actions.clone(), &format!("{shared}*")),
        ),
        ("a second statement naming another rule", two_statements),
    ] {
        let (status, refused) = call(
            &router,
            "PutResolverRulePolicy",
            json!({ "Arn": shared.clone(), "ResolverRulePolicy": policy }),
        )
        .await;
        assert_eq!(
            status, 400,
            "case {case:?}: a document naming another resource must be refused, got {status}: \
             {refused}"
        );
        assert!(
            error_type(&refused).contains("InvalidPolicyDocument"),
            "case {case:?}: the refusal must name InvalidPolicyDocument, got {refused}"
        );
        assert_eq!(
            string_member(&refused, "Message"),
            RULE_POLICY_REFUSAL,
            "case {case:?}: the refusal must state this fault's message, got {refused}"
        );

        // Neither rule carries a policy, so neither read reports one.
        for (rule_case, arn) in [("the rule being shared", &shared), ("the other rule", &other)] {
            let read = ok(
                &router,
                "GetResolverRulePolicy",
                json!({ "Arn": arn.clone() }),
            )
            .await;
            assert_eq!(
                string_member(&read, "ResolverRulePolicy"),
                "{}",
                "case {case:?}/{rule_case:?}: a refused document must store nothing, got {read}"
            );
        }
    }

    // The same document scoped to the rule being shared is attached, which is
    // what shows the refusals above are about the resource it named.
    ok(
        &router,
        "PutResolverRulePolicy",
        json!({
            "Arn": shared.clone(),
            "ResolverRulePolicy": document(actions, &shared),
        }),
    )
    .await;
    let read = ok(
        &router,
        "GetResolverRulePolicy",
        json!({ "Arn": shared.clone() }),
    )
    .await;
    assert!(
        string_member(&read, "ResolverRulePolicy").contains(&shared),
        "the attached document must be reported back, got {read}"
    );
}
