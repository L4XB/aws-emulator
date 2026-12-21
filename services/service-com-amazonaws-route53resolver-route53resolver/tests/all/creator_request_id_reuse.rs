// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for what a `CreatorRequestId` the model marks
//! `@idempotencyToken` means to the writes that carry one.
//!
//! The rule under test: such a token identifies ONE request, so a later request
//! wearing a token already spent is either that very request again — answered
//! with the resource the token already made, creating nothing — or a DIFFERENT
//! one, which is refused and leaves the first resource exactly as it was. The
//! service's own refusal names what tells those two apart: "A creator request ID
//! with this name already exists … Enter a different name", so the question is
//! whether the `Name` the request carries is the one the token's resource holds.
//! Every write that carries such a token answers that question the same way, and
//! each plane words the refusal with its own coded sentence.
//!
//! Each case goes over the wire the service actually speaks (awsJson1_1,
//! `POST /` with `X-Amz-Target: Route53Resolver.<OperationName>`), through the
//! same router the emulator mounts, so what is asserted is the HTTP behaviour
//! and not a handler called directly. The transport helpers are the shared ones
//! in [`super::harness`].

use serde_json::{json, Value};

use super::harness::{call, emulator, error_type, ok, string_member, traced_message, Emulator};

/// The sentence a DNS Firewall write states for a token already spent on a
/// resource of another name, written out here rather than built from the
/// emulator's own constants so the wording itself is what this suite pins: the
/// service error code for the fault, the sentence that states it with the id of
/// the resource the token is spent on, and the sentence that says what to send
/// instead.
fn spent_token_sentence(existing_id: &str) -> String {
    format!(
        "[RSLVR-02000] A creator request ID with this name already exists: \
         \"{existing_id}\". Enter a different name."
    )
}

/// The sentence the query-logging plane states for the same fault, from its own
/// recorded refusal: that plane's code, the configuration the token is spent on,
/// and the token itself.
fn spent_query_log_token_sentence(existing_id: &str, token: &str) -> String {
    format!(
        "[RSLVR-01101] The query logging configuration '{existing_id}' with the \
         CreatorRequestId '{token}' already exists."
    )
}

/// One plane whose create carries an `@idempotencyToken` and whose request is
/// the token and a `Name`: the operation, the member its answer carries, and the
/// read that resolves what it made.
struct Plane {
    case: &'static str,
    create: &'static str,
    member: &'static str,
    read: &'static str,
    id_member: &'static str,
}

/// The two creates whose whole request is the token and the name, so one table
/// drives both.
const PLANES: [Plane; 2] = [
    Plane {
        case: "a DNS Firewall domain list",
        create: "CreateFirewallDomainList",
        member: "FirewallDomainList",
        read: "GetFirewallDomainList",
        id_member: "FirewallDomainListId",
    },
    Plane {
        case: "a DNS Firewall rule group",
        create: "CreateFirewallRuleGroup",
        member: "FirewallRuleGroup",
        read: "GetFirewallRuleGroup",
        id_member: "FirewallRuleGroupId",
    },
];

/// Assert `body` is the refusal of a DNS Firewall write whose token is spent on
/// `existing_id`: HTTP 400 `ValidationException`, the coded sentence, and the
/// trace clause of the request.
fn assert_spent_token_refusal(case: &str, status: u16, body: &Value, existing_id: &str) {
    assert_eq!(
        status, 400,
        "case {case:?}: a spent token naming another resource must be refused, got {status}: \
         {body}"
    );
    assert!(
        error_type(body).contains("ValidationException"),
        "case {case:?}: the refusal must name ValidationException, got {body}"
    );
    let message = string_member(body, "Message");
    let (stated, trace) = traced_message(&message).unwrap_or_else(|| {
        panic!("case {case:?}: the refusal must close with its trace clause, got {message:?}")
    });
    assert_eq!(
        stated,
        spent_token_sentence(existing_id),
        "case {case:?}: the refusal must state the spent-token fault, got {message:?}"
    );
    assert!(
        !trace.is_empty(),
        "case {case:?}: the clause must carry this request's trace id, got {message:?}"
    );
}

/// The `Id` the answer of `operation` reports under `member`.
fn made_id(body: &Value, member: &str) -> String {
    string_member(
        body.get(member)
            .unwrap_or_else(|| panic!("the answer carries a {member}, got {body}")),
        "Id",
    )
}

/// On both creates whose request is a token and a name, a replay of the token
/// with the SAME name answers the resource it already made, and a replay with
/// another name is refused with the coded sentence while the first resource
/// keeps its name.
///
/// The rows span what the rule generalises over: the plane the create belongs
/// to, and the form of the token — `CreatorRequestId` is length 1..255, so a
/// one-character token, a date/time stamp (the form its doc names) and the
/// longest token the model admits.
#[tokio::test]
async fn a_spent_token_naming_another_resource_is_refused_by_every_firewall_create() {
    let router = emulator();

    for plane in &PLANES {
        for (token_case, token) in [
            ("a one-character token", "t".to_string()),
            ("a date/time stamp", "2026-12-16T22:30:40Z".to_string()),
            ("the longest token the model admits", "k".repeat(255)),
        ] {
            let case = format!("{}: {token_case}", plane.case);
            let first_name = format!("first-{}", token.len());
            let other_name = format!("other-{}", token.len());

            let made = ok(
                &router,
                plane.create,
                json!({ "CreatorRequestId": token, "Name": first_name }),
            )
            .await;
            let id = made_id(&made, plane.member);

            // The same request again is a RETRY: it answers the resource the
            // token already made and creates nothing new.
            let retried = ok(
                &router,
                plane.create,
                json!({ "CreatorRequestId": token, "Name": first_name }),
            )
            .await;
            assert_eq!(
                made_id(&retried, plane.member),
                id,
                "case {case:?}: a retry must answer the resource the token made, got {retried}"
            );

            // The same token under another name is a different request wearing a
            // spent token.
            let (status, refused) = call(
                &router,
                plane.create,
                json!({ "CreatorRequestId": token, "Name": other_name }),
            )
            .await;
            assert_spent_token_refusal(&case, status, &refused, &id);

            // Nothing was written for the refused request: the resource the
            // token made still carries the name it was made with.
            let mut address = serde_json::Map::new();
            address.insert(plane.id_member.to_string(), json!(id));
            let read = ok(&router, plane.read, Value::Object(address)).await;
            let read = read
                .get(plane.member)
                .unwrap_or_else(|| panic!("case {case:?}: the read answers a {}", plane.member));
            assert_eq!(
                string_member(read, "Name"),
                first_name,
                "case {case:?}: the resource must keep the name it was made with, got {read}"
            );
        }
    }
}

/// Create one rule group over the wire and answer its id.
async fn rule_group(router: &Emulator, name: &str) -> String {
    let created = ok(
        router,
        "CreateFirewallRuleGroup",
        json!({ "CreatorRequestId": format!("group-{name}"), "Name": name }),
    )
    .await;
    made_id(&created, "FirewallRuleGroup")
}

/// Create one domain list over the wire and answer its id.
async fn domain_list(router: &Emulator, name: &str) -> String {
    let created = ok(
        router,
        "CreateFirewallDomainList",
        json!({ "CreatorRequestId": format!("list-{name}"), "Name": name }),
    )
    .await;
    made_id(&created, "FirewallDomainList")
}

/// The same rule holds for the DNS Firewall writes whose request carries more
/// than a name: `CreateFirewallRule` and `AssociateFirewallRuleGroup`. A replay
/// of the token under another name is refused, and the rule or association the
/// token made is left as it was.
#[tokio::test]
async fn a_spent_token_naming_another_resource_is_refused_by_the_rule_and_association_writes() {
    let router = emulator();
    let group = rule_group(&router, "token-group").await;
    let first_list = domain_list(&router, "token-list-one").await;
    let second_list = domain_list(&router, "token-list-two").await;
    router.hold_vpcs(["vpc-token-reuse"]);

    // A rule the token made, then the same token under another name — on
    // another domain list and at another priority, so what is refused is the
    // token and nothing else about the request.
    let made = ok(
        &router,
        "CreateFirewallRule",
        json!({
            "CreatorRequestId": "rule-token",
            "FirewallRuleGroupId": group,
            "FirewallDomainListId": first_list,
            "Priority": 120,
            "Action": "ALERT",
            "Name": "rule-first",
        }),
    )
    .await;
    assert_eq!(
        string_member(
            made.get("FirewallRule").expect("the create answers a rule"),
            "Name"
        ),
        "rule-first",
        "the create must answer the rule it made, got {made}"
    );
    let (status, refused) = call(
        &router,
        "CreateFirewallRule",
        json!({
            "CreatorRequestId": "rule-token",
            "FirewallRuleGroupId": group,
            "FirewallDomainListId": second_list,
            "Priority": 130,
            "Action": "ALERT",
            "Name": "rule-other",
        }),
    )
    .await;
    // A rule carries no id of its own, so the resource the token is spent on is
    // named by the group that holds it.
    assert_spent_token_refusal("a DNS Firewall rule", status, &refused, &group);

    let listed = ok(
        &router,
        "ListFirewallRules",
        json!({ "FirewallRuleGroupId": group.clone() }),
    )
    .await;
    let rules = listed
        .get("FirewallRules")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let names: Vec<String> = rules.iter().map(|rule| string_member(rule, "Name")).collect();
    assert_eq!(
        names,
        vec!["rule-first".to_string()],
        "the refused create must write nothing, got {rules:?}"
    );

    // An association the token made, then the same token under another name.
    let associated = ok(
        &router,
        "AssociateFirewallRuleGroup",
        json!({
            "CreatorRequestId": "assoc-token",
            "FirewallRuleGroupId": group,
            "VpcId": "vpc-token-reuse",
            "Priority": 1_200,
            "Name": "assoc-first",
        }),
    )
    .await;
    let association = made_id(&associated, "FirewallRuleGroupAssociation");
    let (status, refused) = call(
        &router,
        "AssociateFirewallRuleGroup",
        json!({
            "CreatorRequestId": "assoc-token",
            "FirewallRuleGroupId": group,
            "VpcId": "vpc-token-reuse",
            "Priority": 1_300,
            "Name": "assoc-other",
        }),
    )
    .await;
    assert_spent_token_refusal(
        "a DNS Firewall rule group association",
        status,
        &refused,
        &association,
    );
    let read = ok(
        &router,
        "GetFirewallRuleGroupAssociation",
        json!({ "FirewallRuleGroupAssociationId": association.clone() }),
    )
    .await;
    let read = read
        .get("FirewallRuleGroupAssociation")
        .expect("the read answers the association");
    assert_eq!(
        string_member(read, "Name"),
        "assoc-first",
        "the association must keep the name it was made with, got {read}"
    );
    assert_eq!(
        read.get("Priority").and_then(Value::as_i64),
        Some(1_200),
        "the refused associate must leave the association's Priority alone, got {read}"
    );
}

/// `CreateResolverQueryLogConfig` carries the same token trait and answers the
/// same question, with the query-logging plane's own `ResourceExistsException`:
/// a replay under another name mints no second configuration.
///
/// The rows span the form of the token, as the firewall table's do.
#[tokio::test]
async fn a_spent_token_naming_another_configuration_is_refused_by_the_query_logging_create() {
    let router = emulator();
    router.hold_query_log_destinations(["arn:aws:s3:::amzn-s3-demo-bucket"]);

    for (case, token) in [
        ("a one-character token", "q".to_string()),
        ("a date/time stamp", "2026-12-16T22:30:41Z".to_string()),
        ("the longest token the model admits", "z".repeat(255)),
    ] {
        let first_name = format!("qlc-first-{}", token.len());
        let other_name = format!("qlc-other-{}", token.len());
        let made = ok(
            &router,
            "CreateResolverQueryLogConfig",
            json!({
                "CreatorRequestId": token,
                "Name": first_name,
                "DestinationArn": "arn:aws:s3:::amzn-s3-demo-bucket",
            }),
        )
        .await;
        let id = made_id(&made, "ResolverQueryLogConfig");

        let retried = ok(
            &router,
            "CreateResolverQueryLogConfig",
            json!({
                "CreatorRequestId": token,
                "Name": first_name,
                "DestinationArn": "arn:aws:s3:::amzn-s3-demo-bucket",
            }),
        )
        .await;
        assert_eq!(
            made_id(&retried, "ResolverQueryLogConfig"),
            id,
            "case {case:?}: a retry must answer the configuration the token made, got {retried}"
        );

        let (status, refused) = call(
            &router,
            "CreateResolverQueryLogConfig",
            json!({
                "CreatorRequestId": token,
                "Name": other_name,
                "DestinationArn": "arn:aws:s3:::amzn-s3-demo-bucket",
            }),
        )
        .await;
        assert_eq!(
            status, 400,
            "case {case:?}: a spent token naming another configuration must be refused, got \
             {status}: {refused}"
        );
        assert!(
            error_type(&refused).contains("ResourceExistsException"),
            "case {case:?}: the refusal must name ResourceExistsException, got {refused}"
        );
        let message = string_member(&refused, "Message");
        let (stated, trace) = traced_message(&message).unwrap_or_else(|| {
            panic!("case {case:?}: the refusal must close with its trace clause, got {message:?}")
        });
        assert_eq!(
            stated,
            spent_query_log_token_sentence(&id, &token),
            "case {case:?}: the refusal must state the spent-token fault, got {message:?}"
        );
        assert!(
            !trace.is_empty(),
            "case {case:?}: the clause must carry this request's trace id, got {message:?}"
        );

        // No second configuration was minted, and the first keeps its name.
        let read = ok(
            &router,
            "GetResolverQueryLogConfig",
            json!({ "ResolverQueryLogConfigId": id.clone() }),
        )
        .await;
        let read = read
            .get("ResolverQueryLogConfig")
            .unwrap_or_else(|| panic!("case {case:?}: the read answers a configuration"));
        assert_eq!(
            string_member(read, "Name"),
            first_name,
            "case {case:?}: the configuration must keep the name it was made with, got {read}"
        );
    }
}
