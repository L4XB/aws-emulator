// SPDX-License-Identifier: CC0-1.0

//! End-to-end cover for the NAT configuration of a transit gateway attachment:
//! `ModifyTransitGatewayAttachmentNatConfiguration` and
//! `GetTransitGatewayAttachmentNatConfiguration`, driven over the wire the service actually
//! speaks: `ec2Query` — an `application/x-www-form-urlencoded` POST whose body carries
//! `Action=…`, answered with XML (README.md / OPERATIONS.md "Wire protocol").
//!
//! The rules under test are the ones the model publishes for one NAT gateway rule: a rule
//! translates a source range to a NAT range OF THE SAME PREFIX LENGTH ("must have the same
//! prefix length as `MatchSourceCidr`", `TransitGatewayNatRuleRequest$NatCidr`), that NAT range
//! lies inside a private (RFC 1918) or shared (RFC 6598) range, and the NAT ranges of one
//! attachment do not overlap each other — each refused with HTTP 400 `InvalidParameterValue`
//! and the sentence AWS words for that class, whose variable parts come from the request. A
//! rule set that satisfies them is applied asynchronously, which is what the transient
//! `enabling`/`pending` states a modify answers mean, and the clock carries them to `enabled`
//! and `activated`; a reset takes every rule away again.
//!
//! The tables below span those classes rather than one recorded request: the prefix lengths
//! differ, each refused NAT range is drawn from a different public block, and the overlap rows
//! differ in whether the two ranges are identical, nested or merely adjacent-and-overlapping.

use std::time::{Duration, Instant};

use ec2::state::{
    NAT_GATEWAY_SUPPORT_STATE_DISABLED, NAT_GATEWAY_SUPPORT_STATE_ENABLED,
    NAT_GATEWAY_SUPPORT_STATE_ENABLING, NAT_SYSTEM_ROUTE_SUPPORT_DISABLE,
    NAT_SYSTEM_ROUTE_SUPPORT_ENABLE, TRANSITION_DELAY,
    TRANSIT_GATEWAY_NAT_RULE_STATE_ACTIVATED, TRANSIT_GATEWAY_NAT_RULE_STATE_PENDING,
};
use service_com_amazonaws_ec2_amazonec2 as ec2;
use smithy_server_runtime::MultiServiceRouter;

use super::ec2_query::{call, element, elements, error_code, error_message};
use super::wire::{Param, param};

/// The Region every call here is signed for: the account's default VPC and its per-zone
/// subnets are seeded for the emulator's default Region, and the attachment attaches that VPC.
const REGION: &str = "us-east-1";

/// The code EC2 answers a parameter value it will not take.
const INVALID_PARAMETER_VALUE: &str = "InvalidParameterValue";

/// How long a poll waits for a move the clock owes: generously past [`TRANSITION_DELAY`], so a
/// loaded or a fast machine both see the condition rather than a span.
fn generous_deadline() -> Duration {
    TRANSITION_DELAY * 40
}

/// One rule as the request carries it, at `index` of the `NatGatewayRule` list.
fn rule(index: usize, number: i32, match_source_cidr: &str, nat_cidr: &str) -> Vec<Param> {
    let at = index + 1;
    vec![
        param(&format!("NatGatewayRule.{at}.RuleNumber"), &number.to_string()),
        param(
            &format!("NatGatewayRule.{at}.MatchSourceCidr"),
            match_source_cidr,
        ),
        param(&format!("NatGatewayRule.{at}.NatCidr"), nat_cidr),
    ]
}

/// A VPC with one subnet in it, as `(vpc id, subnet id)`: one VPC attaches to one transit
/// gateway once, so every network of a run carries its own CIDR.
async fn network(router: &MultiServiceRouter, case: &str, nth: u8) -> (String, String) {
    let (status, body) = call(
        router,
        REGION,
        "CreateVpc",
        &[param("CidrBlock", &format!("10.{nth}.0.0/16"))],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: setup CreateVpc must be served, got {status}: {body}"
    );
    let vpc_id = element(&body, "vpcId")
        .unwrap_or_else(|| panic!("case {case:?}: the create must answer a VPC id: {body}"));
    let (status, body) = call(
        router,
        REGION,
        "CreateSubnet",
        &[
            param("VpcId", &vpc_id),
            param("CidrBlock", &format!("10.{nth}.1.0/24")),
            param("AvailabilityZone", &format!("{REGION}a")),
        ],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: setup CreateSubnet must be served, got {status}: {body}"
    );
    let subnet_id = element(&body, "subnetId")
        .unwrap_or_else(|| panic!("case {case:?}: the create must answer a subnet id: {body}"));
    (vpc_id, subnet_id)
}

/// A transit gateway and one VPC attachment of a VPC of its own, settled in their terminal
/// states — the attachment a NAT configuration is read and written for.
async fn an_available_attachment(router: &MultiServiceRouter, case: &str, nth: u8) -> String {
    let (status, body) = call(router, REGION, "CreateTransitGateway", &[]).await;
    assert_eq!(
        status, 200,
        "case {case:?}: setup CreateTransitGateway must be served, got {status}: {body}"
    );
    let transit_gateway_id = element(&body, "transitGatewayId")
        .unwrap_or_else(|| panic!("case {case:?}: the create must answer a gateway id: {body}"));
    let (vpc_id, subnet_id) = network(router, case, nth).await;
    let (status, body) = call(
        router,
        REGION,
        "CreateTransitGatewayVpcAttachment",
        &[
            param("TransitGatewayId", &transit_gateway_id),
            param("VpcId", &vpc_id),
            param("SubnetIds.1", &subnet_id),
        ],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: setup CreateTransitGatewayVpcAttachment must be served, got {status}: \
         {body}"
    );
    let attachment_id = element(&body, "transitGatewayAttachmentId")
        .unwrap_or_else(|| panic!("case {case:?}: the create must answer an attachment id: {body}"));
    // The attachment comes up asynchronously, and the NAT configuration can only be modified
    // on one that is in service: poll for THAT condition rather than for a span of the clock.
    let deadline = Instant::now() + generous_deadline();
    loop {
        let (status, body) = call(
            router,
            REGION,
            "DescribeTransitGatewayVpcAttachments",
            &[param("TransitGatewayAttachmentIds.1", &attachment_id)],
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: DescribeTransitGatewayVpcAttachments must be served, got {status}: \
             {body}"
        );
        if element(&body, "state").as_deref() == Some("available") {
            return attachment_id;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: the attachment must reach 'available', last report was {body}"
        );
        tokio::time::sleep(TRANSITION_DELAY / 10).await;
    }
}

/// One `ModifyTransitGatewayAttachmentNatConfiguration` carrying `params` beside the
/// attachment id.
async fn modify(
    router: &MultiServiceRouter,
    attachment_id: &str,
    params: &[Param],
) -> (u16, String) {
    let mut body = vec![param("TransitGatewayAttachmentId", attachment_id)];
    body.extend(params.iter().cloned());
    call(
        router,
        REGION,
        "ModifyTransitGatewayAttachmentNatConfiguration",
        &body,
    )
    .await
}

/// One `GetTransitGatewayAttachmentNatConfiguration` for `attachment_id`.
async fn read_configuration(router: &MultiServiceRouter, attachment_id: &str) -> (u16, String) {
    call(
        router,
        REGION,
        "GetTransitGatewayAttachmentNatConfiguration",
        &[param("TransitGatewayAttachmentId", attachment_id)],
    )
    .await
}

/// RULE: a rule whose two ranges carry different prefix lengths is refused, naming BOTH
/// lengths as the request stated them; one whose NAT range is not inside a private (RFC 1918)
/// or shared (RFC 6598) range is refused naming that range; and two rules whose NAT ranges
/// overlap are refused naming both.
#[tokio::test]
async fn a_nat_rule_is_held_to_the_rules_the_model_publishes_for_one() {
    let (router, _engine) = super::ec2_query::emulator();
    let attachment_id = an_available_attachment(&router, "the refusal table", 11).await;

    // (case, the rules the request carries, the message AWS words for that class)
    let rows: Vec<(&str, Vec<Param>, String)> = vec![
        (
            "a NAT range one bit smaller than the source range",
            rule(0, 1, "10.1.0.0/24", "100.64.12.0/25"),
            "MatchSourceCidr and NatCidr must have the same prefix length, got /24 and /25"
                .to_string(),
        ),
        (
            "a NAT range much larger than the source range",
            rule(0, 7, "10.2.0.0/28", "172.16.4.0/22"),
            "MatchSourceCidr and NatCidr must have the same prefix length, got /28 and /22"
                .to_string(),
        ),
        (
            "a NAT range in documentation address space",
            rule(0, 1, "10.3.0.0/24", "198.51.100.0/24"),
            "NatCidr '198.51.100.0/24' must be a private (RFC 1918) or CGNAT (RFC 6598) CIDR"
                .to_string(),
        ),
        (
            "a NAT range in public unicast space",
            rule(0, 2, "10.4.0.0/16", "11.0.0.0/16"),
            "NatCidr '11.0.0.0/16' must be a private (RFC 1918) or CGNAT (RFC 6598) CIDR"
                .to_string(),
        ),
        (
            "a NAT range straddling the bottom of a private block",
            rule(0, 3, "10.5.0.0/15", "172.14.0.0/15"),
            "NatCidr '172.14.0.0/15' must be a private (RFC 1918) or CGNAT (RFC 6598) CIDR"
                .to_string(),
        ),
        (
            "two rules naming the same NAT range",
            [
                rule(0, 1, "10.6.0.0/25", "100.64.12.0/25"),
                rule(1, 2, "10.7.0.0/25", "100.64.12.0/25"),
            ]
            .concat(),
            "NatCidr '100.64.12.0/25' overlaps with NatCidr '100.64.12.0/25'".to_string(),
        ),
        (
            "a NAT range nested inside an earlier one",
            [
                rule(0, 1, "10.8.0.0/16", "10.100.0.0/16"),
                rule(1, 2, "10.9.0.0/24", "10.100.1.0/24"),
            ]
            .concat(),
            "NatCidr '10.100.1.0/24' overlaps with NatCidr '10.100.0.0/16'".to_string(),
        ),
        (
            "a NAT range overlapping an earlier one from below",
            [
                rule(0, 1, "10.10.0.0/23", "192.168.2.0/23"),
                rule(1, 2, "10.11.0.0/24", "192.168.3.0/24"),
            ]
            .concat(),
            "NatCidr '192.168.3.0/24' overlaps with NatCidr '192.168.2.0/23'".to_string(),
        ),
    ];

    for (case, rules, expected) in rows {
        let mut params = rules.clone();
        params.push(param("NatGatewaySupport", "enable"));
        let (status, body) = modify(&router, &attachment_id, &params).await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected HTTP 400, got {status} with {body}"
        );
        assert_eq!(
            error_code(&body),
            INVALID_PARAMETER_VALUE,
            "case {case:?}: expected {INVALID_PARAMETER_VALUE}, got {body}"
        );
        assert_eq!(
            error_message(&body),
            expected,
            "case {case:?}: expected {expected:?}, got {:?}",
            error_message(&body)
        );
    }

    // A refused modification writes nothing: the configuration still reads at its resting
    // values, so no refusal above left half a rule set behind.
    let (status, body) = read_configuration(&router, &attachment_id).await;
    assert_eq!(
        status, 200,
        "case \"after the refusals\": the get must be served, got {status}: {body}"
    );
    assert_eq!(
        element(&body, "natGatewaySupport").as_deref(),
        Some(NAT_GATEWAY_SUPPORT_STATE_DISABLED),
        "case \"after the refusals\": NAT gateway support must still be disabled, got {body}"
    );
    assert!(
        elements(&body, "natCidr").is_empty(),
        "case \"after the refusals\": no rule must have been stored, got {body}"
    );
}

/// RULE: a rule set the model admits is APPLIED — the modify answers the change being made
/// (`enabling`, each rule `pending`), the clock carries it to `enabled` with each rule
/// `activated`, and a get reports exactly what was stored — and a reset takes every rule away
/// again, leaving the attachment at the resting values.
#[tokio::test]
async fn a_valid_rule_set_applies_and_resets() {
    let case = "a rule set that applies and resets";
    let (router, engine) = super::ec2_query::emulator();
    let attachment_id = an_available_attachment(&router, case, 12).await;
    // What the store accounts for before any rule is written, so the reset below can be shown
    // to give back exactly what the rules it takes away were charged.
    let before_any_rule = engine
        .state::<ec2::state::ComAmazonawsEc2Amazonec2State>()
        .lock()
        .stored_bytes();

    // Two rules of different prefix lengths, each translating to a range of a different
    // reserved block, so what is read back cannot be one constant.
    let mut params = [
        rule(0, 10, "10.20.0.0/24", "100.64.12.0/24"),
        rule(1, 20, "10.21.0.0/26", "172.16.9.0/26"),
    ]
    .concat();
    params.push(param("NatGatewaySupport", "enable"));
    params.push(param("NatSystemRouteSupport", "disable"));
    let (status, body) = modify(&router, &attachment_id, &params).await;
    assert_eq!(
        status, 200,
        "case {case:?}: the modify must be served, got {status}: {body}"
    );
    assert_eq!(
        element(&body, "natGatewaySupport").as_deref(),
        Some(NAT_GATEWAY_SUPPORT_STATE_ENABLING),
        "case {case:?}: the modify must answer the change being applied, got {body}"
    );
    assert_eq!(
        element(&body, "natSystemRouteSupport").as_deref(),
        Some(NAT_SYSTEM_ROUTE_SUPPORT_DISABLE),
        "case {case:?}: the modify must answer the system-route support it was given, got {body}"
    );
    assert_eq!(
        elements(&body, "state"),
        vec![
            TRANSIT_GATEWAY_NAT_RULE_STATE_PENDING.to_string(),
            TRANSIT_GATEWAY_NAT_RULE_STATE_PENDING.to_string(),
        ],
        "case {case:?}: every rule must be answered as being applied, got {body}"
    );

    // The change is applied asynchronously: poll the get for the CONDITION — support enabled —
    // rather than for a span of the clock.
    let deadline = Instant::now() + generous_deadline();
    let settled = loop {
        let (status, body) = read_configuration(&router, &attachment_id).await;
        assert_eq!(
            status, 200,
            "case {case:?}: the get must be served, got {status}: {body}"
        );
        if element(&body, "natGatewaySupport").as_deref() == Some(NAT_GATEWAY_SUPPORT_STATE_ENABLED)
        {
            break body;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: NAT gateway support must reach 'enabled', last report was {body}"
        );
        tokio::time::sleep(TRANSITION_DELAY / 10).await;
    };
    assert_eq!(
        elements(&settled, "matchSourceCidr"),
        vec!["10.20.0.0/24".to_string(), "10.21.0.0/26".to_string()],
        "case {case:?}: the get must report the source ranges that were stored, got {settled}"
    );
    assert_eq!(
        elements(&settled, "natCidr"),
        vec!["100.64.12.0/24".to_string(), "172.16.9.0/26".to_string()],
        "case {case:?}: the get must report the NAT ranges that were stored, got {settled}"
    );
    assert_eq!(
        elements(&settled, "ruleNumber"),
        vec!["10".to_string(), "20".to_string()],
        "case {case:?}: the get must report the rule numbers that were stored, got {settled}"
    );
    assert_eq!(
        elements(&settled, "state"),
        vec![
            TRANSIT_GATEWAY_NAT_RULE_STATE_ACTIVATED.to_string(),
            TRANSIT_GATEWAY_NAT_RULE_STATE_ACTIVATED.to_string(),
        ],
        "case {case:?}: every rule must be in effect once support is enabled, got {settled}"
    );
    assert_eq!(
        element(&settled, "transitGatewayAttachmentId").as_deref(),
        Some(attachment_id.as_str()),
        "case {case:?}: the get must report the attachment it was asked about, got {settled}"
    );

    // "Because you can't enable NAT gateway support without rules, also set NatGatewaySupport
    // to disable in the same request if NAT gateway support is currently enabled"
    // (`ResetNatGatewayRules`).
    let (status, body) = modify(
        &router,
        &attachment_id,
        &[
            param("ResetNatGatewayRules", "true"),
            param("NatGatewaySupport", "disable"),
            param("NatSystemRouteSupport", NAT_SYSTEM_ROUTE_SUPPORT_ENABLE),
        ],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: the reset must be served, got {status}: {body}"
    );
    let deadline = Instant::now() + generous_deadline();
    let reset = loop {
        let (status, body) = read_configuration(&router, &attachment_id).await;
        assert_eq!(
            status, 200,
            "case {case:?}: the get must be served, got {status}: {body}"
        );
        if element(&body, "natGatewaySupport").as_deref()
            == Some(NAT_GATEWAY_SUPPORT_STATE_DISABLED)
            && elements(&body, "natCidr").is_empty()
        {
            break body;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: the reset must leave no rule and support disabled, last report was \
             {body}"
        );
        tokio::time::sleep(TRANSITION_DELAY / 10).await;
    };
    assert_eq!(
        element(&reset, "natSystemRouteSupport").as_deref(),
        Some(NAT_SYSTEM_ROUTE_SUPPORT_ENABLE),
        "case {case:?}: the reset must leave the system-route support it was given, got {reset}"
    );
    // The rules the reset took away are charged to nobody: the clock that removed them gave
    // their bytes back, so the store accounts for exactly what it did before any rule existed.
    let after_the_reset = engine
        .state::<ec2::state::ComAmazonawsEc2Amazonec2State>()
        .lock()
        .stored_bytes();
    assert_eq!(
        after_the_reset, before_any_rule,
        "case {case:?}: the reset must give back the bytes its rules were charged, the store \
         holds {after_the_reset} of the {before_any_rule} it held before any rule"
    );
}

/// RULE: an attachment nobody has configured is REPORTED at the resting values rather than
/// refused — NAT gateway support disabled, system routes for the translated ranges enabled, and
/// no rules — and support cannot be enabled over no rules at all.
#[tokio::test]
async fn an_unconfigured_attachment_rests_disabled_and_cannot_be_enabled_over_no_rules() {
    let case = "an attachment nobody configured";
    let (router, _engine) = super::ec2_query::emulator();
    let attachment_id = an_available_attachment(&router, case, 13).await;

    let (status, body) = read_configuration(&router, &attachment_id).await;
    assert_eq!(
        status, 200,
        "case {case:?}: the get must be served, got {status}: {body}"
    );
    assert_eq!(
        element(&body, "natGatewaySupport").as_deref(),
        Some(NAT_GATEWAY_SUPPORT_STATE_DISABLED),
        "case {case:?}: expected NAT gateway support disabled, got {body}"
    );
    assert_eq!(
        element(&body, "natSystemRouteSupport").as_deref(),
        Some(NAT_SYSTEM_ROUTE_SUPPORT_ENABLE),
        "case {case:?}: expected system-route support enabled, got {body}"
    );
    assert!(
        elements(&body, "natCidr").is_empty(),
        "case {case:?}: expected no rules at all, got {body}"
    );

    // "To enable NAT gateway support, the attachment must have at least one NAT gateway rule"
    // (`NatGatewaySupport`).
    let case = "enabling support over no rules";
    let (status, body) = modify(
        &router,
        &attachment_id,
        &[param("NatGatewaySupport", "enable")],
    )
    .await;
    assert_eq!(
        status, 400,
        "case {case:?}: expected HTTP 400, got {status} with {body}"
    );
    assert_eq!(
        error_code(&body),
        INVALID_PARAMETER_VALUE,
        "case {case:?}: expected {INVALID_PARAMETER_VALUE}, got {body}"
    );
}
