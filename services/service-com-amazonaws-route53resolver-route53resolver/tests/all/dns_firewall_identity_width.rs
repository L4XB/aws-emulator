// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the width of the ids the DNS Firewall slice mints.
//!
//! The id a Route 53 Resolver response reports is its resource kind's prefix
//! followed by the lower-case hex digits AWS mints for THAT kind, and the kinds
//! do not share one width: a DNS Firewall id carries
//! [`FIREWALL_ID_HEX_DIGITS`] of them — the width of the ids DNS Firewall
//! publishes its OWN managed domain lists under, `rslvr-fdl-fe17696f22a445f6`
//! and its three siblings
//! (`smithy_query(query="shape",shape="FirewallDomainList")` names the first in
//! `ManagedOwnerName`'s doc; the ids are the published catalog's) — while a
//! Resolver endpoint's carries [`MINTED_ID_HEX_DIGITS`]. An ARN the slice
//! reports is that id under the resource segment of its kind, so the ARN follows
//! the id.
//!
//! Every case goes over the wire the service actually speaks (awsJson1_1,
//! `POST /` with `X-Amz-Target: Route53Resolver.<OperationName>`), through the
//! same router the emulator mounts, so what is asserted is the HTTP behaviour
//! and not a handler called directly. The transport helpers are the shared ones
//! in [`super::harness`].

use serde_json::{json, Value};
use service_com_amazonaws_route53resolver_route53resolver::state::{
    FIREWALL_ID_HEX_DIGITS, MANAGED_FIREWALL_DOMAIN_LISTS, MINTED_ID_HEX_DIGITS,
};

use super::harness::{emulator, ok, string_member, Emulator, ACCOUNT, REGION};

/// Assert `id` is `prefix` followed by exactly `digits` lower-case hex digits,
/// inside `ResourceId`'s modelled length (1..64).
fn assert_id_width(case: &str, id: &str, prefix: &str, digits: usize) {
    let hex = id.strip_prefix(prefix).unwrap_or_else(|| {
        panic!("case {case:?}: an id of this kind is minted as {prefix}<hex>, got {id:?}")
    });
    assert_eq!(
        hex.len(),
        digits,
        "case {case:?}: expected {digits} hex digits after {prefix:?}, got {id:?} with {} of them",
        hex.len()
    );
    assert!(
        hex.chars()
            .all(|digit| digit.is_ascii_hexdigit() && !digit.is_ascii_uppercase()),
        "case {case:?}: every digit after {prefix:?} must be lower-case hex, got {id:?}"
    );
    assert!(
        !id.is_empty() && id.len() <= 64,
        "case {case:?}: the id must satisfy ResourceId's length 1..64, got {id:?}"
    );
}

/// Create one DNS Firewall rule group and answer its `Id`.
async fn rule_group(router: &Emulator, name: &str) -> String {
    let created = ok(
        router,
        "CreateFirewallRuleGroup",
        json!({ "CreatorRequestId": format!("width-{name}"), "Name": name }),
    )
    .await;
    string_member(
        created
            .get("FirewallRuleGroup")
            .expect("the create answers a FirewallRuleGroup"),
        "Id",
    )
}

/// Create one DNS Firewall domain list and answer its `Id`.
async fn domain_list(router: &Emulator, name: &str) -> String {
    let created = ok(
        router,
        "CreateFirewallDomainList",
        json!({ "CreatorRequestId": format!("width-{name}"), "Name": name }),
    )
    .await;
    string_member(
        created
            .get("FirewallDomainList")
            .expect("the create answers a FirewallDomainList"),
        "Id",
    )
}

/// Associate `group` with `vpc` at `priority` and answer the association.
async fn associate(
    router: &Emulator,
    token: &str,
    group: &str,
    vpc: &str,
    priority: i64,
) -> Value {
    let created = ok(
        router,
        "AssociateFirewallRuleGroup",
        json!({
            "CreatorRequestId": token,
            "FirewallRuleGroupId": group,
            "VpcId": vpc,
            "Priority": priority,
            "Name": format!("width-{token}"),
        }),
    )
    .await;
    created
        .get("FirewallRuleGroupAssociation")
        .expect("the associate answers a FirewallRuleGroupAssociation")
        .clone()
}

/// Every id the DNS Firewall slice mints is as wide as the ids the service
/// publishes its own managed domain lists under, and every association ARN is
/// that association's id under this resource's segment.
///
/// The table spans what the rule generalises over — the resource KIND, so the
/// prefix, the operation that mints the id and the width it is minted at: a
/// domain list, a rule group, a rule-group-to-VPC association (the kind the
/// recorded association id fixes), the threat-protection id of an advanced rule
/// and a VPC's firewall configuration id, which is derived from the VPC rather
/// than taken from the id sequence. A Resolver endpoint is in the table as the
/// contrast: its kind is minted at the Resolver width, which is a DIFFERENT
/// number, so the assertion is on each kind's own width and not on one width for
/// the service.
#[tokio::test]
async fn every_dns_firewall_id_is_minted_at_the_published_width() {
    let router = emulator();
    router.hold_vpcs(["vpc-0123456789abcdef0", "vpc-00112233445566778"]);
    router.hold_subnets(["subnet-00000000000000021", "subnet-00000000000000022"]);

    let list = domain_list(&router, "list").await;
    let group = rule_group(&router, "group").await;
    let second_group = rule_group(&router, "group-two").await;

    // Two associations, of two rule groups with two VPCs at two priorities, so
    // the width is asserted on more than the one association a fixture made.
    let first = associate(&router, "width-assoc-one", &group, "vpc-0123456789abcdef0", 101).await;
    let second = associate(
        &router,
        "width-assoc-two",
        &second_group,
        "vpc-00112233445566778",
        9899,
    )
    .await;

    // An AutoAllowlist rule is the kind of rule DNS Firewall mints a
    // threat-protection id for.
    let advanced = ok(
        &router,
        "CreateFirewallRule",
        json!({
            "CreatorRequestId": "width-advanced-rule",
            "FirewallRuleGroupId": group,
            "Name": "width-advanced-rule",
            "Priority": 100,
            "Action": "ALLOW",
            "FirewallRuleType": { "AutoAllowlist": { "InitialDataTimeframeHours": 24 } },
        }),
    )
    .await;
    let threat_protection = string_member(
        advanced
            .get("FirewallRule")
            .expect("the create answers a FirewallRule"),
        "FirewallThreatProtectionId",
    );

    let config = ok(
        &router,
        "GetFirewallConfig",
        json!({ "ResourceId": "vpc-0123456789abcdef0" }),
    )
    .await;
    let config_id = string_member(
        config
            .get("FirewallConfig")
            .expect("the read answers a FirewallConfig"),
        "Id",
    );

    let endpoint = ok(
        &router,
        "CreateResolverEndpoint",
        json!({
            "CreatorRequestId": "width-endpoint",
            "Direction": "OUTBOUND",
            "SecurityGroupIds": ["sg-00000000000000001"],
            "IpAddresses": [
                { "SubnetId": "subnet-00000000000000021" },
                { "SubnetId": "subnet-00000000000000022" },
            ],
        }),
    )
    .await;
    let endpoint_id = string_member(
        endpoint
            .get("ResolverEndpoint")
            .expect("the create answers a ResolverEndpoint"),
        "Id",
    );

    let first_id = string_member(&first, "Id");
    let second_id = string_member(&second, "Id");
    let cases: &[(&str, &str, &str, usize)] = &[
        (
            "a DNS Firewall domain list",
            &list,
            "rslvr-fdl-",
            FIREWALL_ID_HEX_DIGITS,
        ),
        (
            "a DNS Firewall rule group",
            &group,
            "rslvr-frg-",
            FIREWALL_ID_HEX_DIGITS,
        ),
        (
            "a second rule group",
            &second_group,
            "rslvr-frg-",
            FIREWALL_ID_HEX_DIGITS,
        ),
        (
            "a rule-group-to-VPC association",
            &first_id,
            "rslvr-frgassoc-",
            FIREWALL_ID_HEX_DIGITS,
        ),
        (
            "a second rule-group-to-VPC association",
            &second_id,
            "rslvr-frgassoc-",
            FIREWALL_ID_HEX_DIGITS,
        ),
        (
            "an advanced rule's threat protection",
            &threat_protection,
            "rslvr-ftp-",
            FIREWALL_ID_HEX_DIGITS,
        ),
        (
            "a VPC's firewall configuration",
            &config_id,
            "rslvr-fc-",
            FIREWALL_ID_HEX_DIGITS,
        ),
        (
            "an outbound Resolver endpoint",
            &endpoint_id,
            "rslvr-out-",
            MINTED_ID_HEX_DIGITS,
        ),
    ];
    for (case, id, prefix, digits) in cases {
        assert_id_width(case, id, prefix, *digits);
    }

    // The published managed lists are the source the firewall width is taken
    // from, so they carry it too: a client that validates one id of this slice
    // against another accepts both.
    for published in MANAGED_FIREWALL_DOMAIN_LISTS {
        assert_id_width(
            published.name,
            published.published_id,
            "rslvr-fdl-",
            FIREWALL_ID_HEX_DIGITS,
        );
    }

    // The ARN of an association is its id under this kind's resource segment, in
    // the region the request was signed for, so the ARN moves with the id.
    for (case, association) in [("the first", &first), ("the second", &second)] {
        let id = string_member(association, "Id");
        assert_eq!(
            association.get("Arn").and_then(Value::as_str),
            Some(
                format!(
                    "arn:aws:route53resolver:{REGION}:{ACCOUNT}:firewall-rule-group-association/{id}"
                )
                .as_str()
            ),
            "case {case:?}: the ARN must carry the association's own id, got {association}"
        );
    }
}

/// A repeated `CreatorRequestId` re-reports the association that request already
/// made — the same `Id` and `Arn`, and no second association — and once the
/// association is gone the token is released, so the next associate mints a new
/// id of the same width.
///
/// That is what the member is for: "a unique string that identifies the request
/// and that allows failed requests to be retried without the risk of running the
/// operation twice"
/// (`smithy_query(query="doc",shape="AssociateFirewallRuleGroupRequest",member="CreatorRequestId")`).
#[tokio::test]
async fn a_repeated_associate_request_id_re_reports_its_own_association() {
    let router = emulator();
    router.hold_vpcs(["vpc-0123456789abcdef0"]);
    let group = rule_group(&router, "retry-group").await;

    let made = associate(&router, "retried-assoc", &group, "vpc-0123456789abcdef0", 101).await;
    let again = associate(&router, "retried-assoc", &group, "vpc-0123456789abcdef0", 101).await;
    for member in ["Id", "Arn", "CreationTime"] {
        assert_eq!(
            string_member(&again, member),
            string_member(&made, member),
            "case {member:?}: a retried associate must answer with the association the first \
             one made, got {again}"
        );
    }

    let listed = ok(
        &router,
        "ListFirewallRuleGroupAssociations",
        json!({ "VpcId": "vpc-0123456789abcdef0" }),
    )
    .await;
    let associations = listed
        .get("FirewallRuleGroupAssociations")
        .and_then(Value::as_array)
        .unwrap_or_else(|| panic!("the listing answers an array, got {listed}"));
    assert_eq!(
        associations.len(),
        1,
        "a retried associate must not make a second association, got {listed}"
    );

    // The token is released with the association it made, so a request that
    // reuses it afterwards makes a NEW association rather than resolving to the
    // removed one.
    ok(
        &router,
        "DisassociateFirewallRuleGroup",
        json!({ "FirewallRuleGroupAssociationId": string_member(&made, "Id") }),
    )
    .await;
    let remade = associate(&router, "retried-assoc", &group, "vpc-0123456789abcdef0", 101).await;
    assert_ne!(
        string_member(&remade, "Id"),
        string_member(&made, "Id"),
        "an associate after the association was removed must mint a new id, got {remade}"
    );
    assert_id_width(
        "the re-made association",
        &string_member(&remade, "Id"),
        "rslvr-frgassoc-",
        FIREWALL_ID_HEX_DIGITS,
    );
}
