// SPDX-License-Identifier: CC0-1.0

//! The ADDRESS FAMILY of a Traffic Mirror filter rule's two CIDR blocks, driven over the wire
//! the service actually speaks (`ec2Query`, through the crate's shared [`super::ec2_query`]
//! harness).
//!
//! The rule under test: "DestinationCidrBlock and SourceCidrBlock must both be an IPv4 range
//! or an IPv6 range" (`ModifyTrafficMirrorFilterRule`) — a Traffic Mirror filter rule matches
//! traffic of ONE address family, so a call that would leave the rule holding a source block
//! and a destination block of different families is refused with EC2's parameter-VALUE class
//! (the fault is one member's value, not two members sent together), and the refusal commits
//! nothing. The rule is a fact of the stored rule rather than of one call, so both the create
//! and the modify of a rule answer it, and a pair within ONE family is accepted whichever
//! family that is.
//!
//! The rows differ along what the rule generalises over: which family each block names, which
//! member the request carries, whether one block or both are assigned, and which family the
//! rule already held — so no single row is the specification.

use ec2::state::{INVALID_PARAMETER_VALUE, TRAFFIC_DIRECTION_INGRESS};
use service_com_amazonaws_ec2_amazonec2 as ec2;
use smithy_server_runtime::MultiServiceRouter;

use super::ec2_query::{call, error_code, error_message};
use super::wire::{child, child_text, document, param, set_items, Param};

/// The Region every call here is signed for: a Traffic Mirror filter rule's modelled shape
/// names no Region, so the Region only selects the envelope.
const REGION: &str = "us-west-2";

/// The sentence EC2 words a source and destination pair that straddles the two address
/// families with. Fixed text: it names no value of the request.
pub(crate) const CIDR_FAMILY_MISMATCH_MESSAGE: &str =
    "SourceCidrBlock and DestinationCidrBlock must both be IPv4 or both be IPv6 CIDR blocks";

/// The `RuleAction` every rule here is created with, read off the modelled
/// `TrafficMirrorRuleAction` enum (`ec2::ops::types::TRAFFIC_MIRROR_RULE_ACTION_VALUES`).
const RULE_ACTION: &str = ec2::ops::types::TRAFFIC_MIRROR_RULE_ACTION_VALUES[0];

/// The number every rule here is created at.
const RULE_NUMBER: i32 = 100;

/// One call of `action`, signed for the Region above.
async fn invoke(router: &MultiServiceRouter, action: &str, params: &[Param]) -> (u16, String) {
    call(router, REGION, action, params).await
}

/// One call of `action` that has to succeed, and the body it answered.
async fn ok(case: &str, router: &MultiServiceRouter, action: &str, params: &[Param]) -> String {
    let (status, body) = invoke(router, action, params).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from {action}, got {status} with body {body}"
    );
    body
}

/// Pin that `action` refused `params` with HTTP 400, `code` and `message`.
async fn refused(
    case: &str,
    router: &MultiServiceRouter,
    action: &str,
    params: &[Param],
    code: &str,
    message: &str,
) {
    let (status, body) = invoke(router, action, params).await;
    assert_eq!(
        status, 400,
        "case {case:?}: expected HTTP 400 from {action}, got {status} with body {body}"
    );
    let answered_code = error_code(&body);
    assert_eq!(
        answered_code, code,
        "case {case:?}: expected the code {code} from {action}, got {answered_code:?} in {body}"
    );
    let answered_message = error_message(&body);
    assert_eq!(
        answered_message, message,
        "case {case:?}: expected the message {message:?} from {action}, got \
         {answered_message:?}"
    );
}

/// Create one Traffic Mirror filter and answer its id.
async fn created_filter(case: &str, router: &MultiServiceRouter) -> String {
    let body = ok(case, router, "CreateTrafficMirrorFilter", &[]).await;
    document(case, &body)
        .descendants()
        .find(|node| node.is_element() && child(*node, "trafficMirrorFilterId").is_some())
        .and_then(|node| child_text(node, "trafficMirrorFilterId"))
        .unwrap_or_else(|| panic!("case {case:?}: no <trafficMirrorFilterId> in {body}"))
}

/// The form fields of one `CreateTrafficMirrorFilterRule` on `filter_id` with those two
/// blocks.
fn create_rule_params(filter_id: &str, destination: &str, source: &str) -> Vec<Param> {
    vec![
        param("TrafficMirrorFilterId", filter_id),
        param("TrafficDirection", TRAFFIC_DIRECTION_INGRESS),
        param("RuleNumber", &RULE_NUMBER.to_string()),
        param("RuleAction", RULE_ACTION),
        param("DestinationCidrBlock", destination),
        param("SourceCidrBlock", source),
    ]
}

/// The `(destinationCidrBlock, sourceCidrBlock)` of every ingress rule the filter reports,
/// which is the reader of a stored rule: a rule lives in its direction's own set on the
/// filter that holds it (`TrafficMirrorFilter$IngressFilterRules`).
async fn reported_blocks(
    case: &str,
    router: &MultiServiceRouter,
    filter_id: &str,
) -> Vec<(Option<String>, Option<String>)> {
    let body = ok(
        case,
        router,
        "DescribeTrafficMirrorFilters",
        &[param("TrafficMirrorFilterId.1", filter_id)],
    )
    .await;
    let parsed = document(case, &body);
    let Some(filter) = parsed
        .descendants()
        .find(|node| node.is_element() && child(*node, "trafficMirrorFilterId").is_some())
    else {
        panic!("case {case:?}: no filter (no <trafficMirrorFilterId>) in {body}");
    };
    set_items(filter, "ingressFilterRuleSet")
        .into_iter()
        .map(|rule| {
            (
                child_text(rule, "destinationCidrBlock"),
                child_text(rule, "sourceCidrBlock"),
            )
        })
        .collect()
}

/// Create one filter and one ingress rule on it with those blocks, and answer
/// `(filter id, rule id)`.
async fn created_rule(
    case: &str,
    router: &MultiServiceRouter,
    destination: &str,
    source: &str,
) -> (String, String) {
    let filter_id = created_filter(case, router).await;
    let body = ok(
        case,
        router,
        "CreateTrafficMirrorFilterRule",
        &create_rule_params(&filter_id, destination, source),
    )
    .await;
    let rule_id = document(case, &body)
        .descendants()
        .find(|node| node.is_element() && child(*node, "trafficMirrorFilterRuleId").is_some())
        .and_then(|node| child_text(node, "trafficMirrorFilterRuleId"))
        .unwrap_or_else(|| panic!("case {case:?}: the created rule must carry an id: {body}"));
    (filter_id, rule_id)
}

/// RULE, at the CREATE: a rule asked for with blocks of two different address families is
/// refused `InvalidParameterValue` with EC2's sentence and stores no rule, while a pair
/// within ONE family is created and reported with exactly the blocks the request sent.
///
/// The rows differ along which family each block names and which of the two is the odd one
/// out, plus the two single-family pairs the same table admits.
#[tokio::test]
async fn a_created_rule_holds_both_blocks_in_one_address_family() {
    /// `(case, destination block, source block, whether the create is accepted)`.
    type Row = (&'static str, &'static str, &'static str, bool);

    let rows: Vec<Row> = vec![
        ("both IPv4", "10.0.0.0/24", "10.0.1.0/24", true),
        ("both IPv4, the whole space", "0.0.0.0/0", "10.1.0.0/16", true),
        ("both IPv6", "2001:db8:1::/64", "2001:db8:2::/64", true),
        ("both IPv6, the whole space", "::/0", "2001:db8::/32", true),
        (
            "an IPv6 destination against an IPv4 source",
            "2001:db8::/32",
            "10.0.1.0/24",
            false,
        ),
        (
            "an IPv4 destination against an IPv6 source",
            "192.168.0.0/16",
            "fd00::/8",
            false,
        ),
        (
            "an IPv6 destination against the whole IPv4 space",
            "fd00:1234::/32",
            "0.0.0.0/0",
            false,
        ),
    ];

    for (case, destination, source, accepted) in rows {
        let (router, _engine) = super::ec2_query::emulator();
        let filter_id = created_filter(case, &router).await;
        let params = create_rule_params(&filter_id, destination, source);

        if accepted {
            ok(case, &router, "CreateTrafficMirrorFilterRule", &params).await;
            let reported = reported_blocks(case, &router, &filter_id).await;
            assert_eq!(
                reported,
                vec![(Some(destination.to_string()), Some(source.to_string()))],
                "case {case:?}: expected the filter to report the created blocks, got \
                 {reported:?}"
            );
            continue;
        }

        refused(
            case,
            &router,
            "CreateTrafficMirrorFilterRule",
            &params,
            INVALID_PARAMETER_VALUE,
            CIDR_FAMILY_MISMATCH_MESSAGE,
        )
        .await;
        let reported = reported_blocks(case, &router, &filter_id).await;
        assert!(
            reported.is_empty(),
            "case {case:?}: a refused create must store no rule, got {reported:?}"
        );
    }
}

/// RULE, at the MODIFY: the pair is asked about the rule the modification would LEAVE, so a
/// request assigning one block is answered against the block the rule already holds — a
/// result straddling the two families is refused `InvalidParameterValue` with EC2's sentence
/// and the stored rule still reports the blocks it had, while a result within one family is
/// committed and reported.
///
/// The rows differ along the family the rule was created in, which member the request carries,
/// and whether it assigns one block or both.
#[tokio::test]
async fn a_modified_rule_holds_both_blocks_in_one_address_family() {
    /// `(case, created destination, created source, the modify's fields, the blocks the rule
    /// must then report — `None` for "refused, so unchanged")`.
    type Row = (
        &'static str,
        &'static str,
        &'static str,
        Vec<(&'static str, &'static str)>,
        Option<(&'static str, &'static str)>,
    );

    let rows: Vec<Row> = vec![
        (
            "an IPv6 destination onto an IPv4 rule",
            "10.0.0.0/24",
            "10.0.1.0/24",
            vec![("DestinationCidrBlock", "2001:db8::/32")],
            None,
        ),
        (
            "an IPv6 source onto an IPv4 rule",
            "10.0.0.0/24",
            "10.0.1.0/24",
            vec![("SourceCidrBlock", "fd00::/8")],
            None,
        ),
        (
            "an IPv4 destination onto an IPv6 rule",
            "2001:db8:1::/64",
            "2001:db8:2::/64",
            vec![("DestinationCidrBlock", "172.16.0.0/12")],
            None,
        ),
        (
            "one block of each family at once onto an IPv4 rule",
            "10.0.0.0/24",
            "10.0.1.0/24",
            vec![
                ("DestinationCidrBlock", "10.9.0.0/16"),
                ("SourceCidrBlock", "2001:db8:9::/64"),
            ],
            None,
        ),
        (
            "another IPv4 destination onto an IPv4 rule",
            "10.0.0.0/24",
            "10.0.1.0/24",
            vec![("DestinationCidrBlock", "192.168.5.0/24")],
            Some(("192.168.5.0/24", "10.0.1.0/24")),
        ),
        (
            "both blocks moved to IPv6 at once",
            "10.0.0.0/24",
            "10.0.1.0/24",
            vec![
                ("DestinationCidrBlock", "2001:db8:a::/64"),
                ("SourceCidrBlock", "2001:db8:b::/64"),
            ],
            Some(("2001:db8:a::/64", "2001:db8:b::/64")),
        ),
        (
            "both blocks moved to IPv4 at once",
            "2001:db8:1::/64",
            "2001:db8:2::/64",
            vec![
                ("DestinationCidrBlock", "10.7.0.0/16"),
                ("SourceCidrBlock", "10.8.0.0/16"),
            ],
            Some(("10.7.0.0/16", "10.8.0.0/16")),
        ),
        (
            "a modification carrying no block at all",
            "2001:db8:1::/64",
            "2001:db8:2::/64",
            vec![("Description", "probe app port")],
            Some(("2001:db8:1::/64", "2001:db8:2::/64")),
        ),
    ];

    for (case, destination, source, modified, expected) in rows {
        let (router, _engine) = super::ec2_query::emulator();
        let (filter_id, rule_id) = created_rule(case, &router, destination, source).await;

        let mut params = vec![param("TrafficMirrorFilterRuleId", &rule_id)];
        params.extend(modified.iter().map(|(name, value)| param(name, value)));

        match expected {
            Some(_) => {
                ok(case, &router, "ModifyTrafficMirrorFilterRule", &params).await;
            }
            None => {
                refused(
                    case,
                    &router,
                    "ModifyTrafficMirrorFilterRule",
                    &params,
                    INVALID_PARAMETER_VALUE,
                    CIDR_FAMILY_MISMATCH_MESSAGE,
                )
                .await;
            }
        }

        let (expected_destination, expected_source) = expected.unwrap_or((destination, source));
        let reported = reported_blocks(case, &router, &filter_id).await;
        assert_eq!(
            reported,
            vec![(
                Some(expected_destination.to_string()),
                Some(expected_source.to_string())
            )],
            "case {case:?}: expected the filter to report \
             ({expected_destination:?}, {expected_source:?}), got {reported:?}"
        );
    }
}
