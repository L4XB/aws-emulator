// SPDX-License-Identifier: CC0-1.0

//! WHERE the `DryRun` permission probe is answered relative to the rules the MODEL declares
//! over the values a request states, driven over the wire the service speaks (`ec2Query`,
//! through the crate's shared [`super::ec2_query`] harness).
//!
//! The rule under test: `DryRun` "checks whether you have the required permissions for the
//! action, WITHOUT ACTUALLY MAKING THE REQUEST, and provides an error response. If you have the
//! required permissions, the error response is DryRunOperation" (the member's own doc, carried
//! by every input shape that declares it). The request is not made, so the values it states for
//! its members are never held to the rules the model declares for them — an enum catalog, a
//! `@range`, a `@length`, a `@pattern`: a probe carrying one outside its rule is answered the
//! probe's own verdict (HTTP 412, `DryRunOperation`, one fixed sentence), where the same
//! request WITHOUT the flag is refused for that value exactly as before.
//!
//! Two refusals stay in front of the verdict, because neither is a value held to a rule: a
//! member the request leaves out entirely, which leaves no request to probe, and a value no
//! member of its declared type can hold, which is a refusal of the request's own form.
//!
//! The MEMBERS EC2 is recorded holding to their catalogs ahead of the probe are the other
//! exception, and they are tabled in `dry_run_probe_and_the_values_read_ahead_of_it` rather than
//! here.
//!
//! No row is the specification: each is one input along what the rule generalises over — which
//! kind of rule the value breaks (catalog, range, length, pattern), how deep in the input the
//! member sits (the input shape itself, a nested structure, a list), which operation carries it
//! (a create, a modify, an enable, a report), and which side of each published bound the value
//! falls on.

use std::sync::Arc;

use service_com_amazonaws_ec2_amazonec2 as ec2;
use service_com_amazonaws_ec2_amazonec2::state::ComAmazonawsEc2Amazonec2State as Ec2State;
use smithy_server_runtime::MultiServiceRouter;

use super::ec2_query::{call, element, error_code, error_message};
use super::wire::{param, Param};

/// The Region every call here is signed for.
const REGION: &str = "us-east-1";

/// EC2's answer to a probe the caller may make, and the status it carries it on.
const DRY_RUN_CODE: &str = ec2::state::DRY_RUN_OPERATION;
const DRY_RUN_STATUS: u16 = ec2::state::DRY_RUN_OPERATION_STATUS;

/// The whole sentence that answer carries — fixed text, naming nothing of the request.
const DRY_RUN_MESSAGE: &str = ec2::state::DRY_RUN_OPERATION_MESSAGE;

/// The status every refusal of a REQUEST below carries.
const REFUSAL_STATUS: u16 = 400;

/// The code the framework's own refusal against a rule the model declares carries, for the
/// members whose EC2 wording this crate has not recorded: a `@range` or a `@length` keeps the
/// framework's clause and its code.
const MODEL_RULE_CODE: &str = "ValidationError";

/// The code EC2 answers a value outside a declared enum CATALOG with, whichever operation
/// carried it and whatever sentence the parameter's own refusal states.
const CATALOG_RULE_CODE: &str = "InvalidParameterValue";

/// A VPC id of the form EC2 issues that this account holds no VPC under: which VPC a peering
/// request names has nothing to do with where the probe is answered.
const UNHELD_VPC: &str = "vpc-0123456789abcdef0";

/// A subnet id of the same kind, for the endpoint create below.
const UNHELD_SUBNET: &str = "subnet-0123456789abcdef0";

/// A well-formed AMI id for the launch rows: `RunInstances` only has to accept the id for a
/// probe, and the rows below are about the VALUES the launch states beside it.
const LAUNCH_AMI: &str = "ami-0123456789abcdef0";

/// What the SAME request answers when it carries no flag at all.
#[derive(Debug, Clone, Copy)]
enum WithoutTheFlag {
    /// The call is served (HTTP 200).
    Served,
    /// The call is refused HTTP 400 with this code.
    Refused(&'static str),
}

/// One row: the case, the action, the request's members beside the flag, and what the same
/// request answers without it.
struct Row {
    case: &'static str,
    action: &'static str,
    params: Vec<Param>,
    without_the_flag: WithoutTheFlag,
}

/// The emulator the rows drive.
fn emulator() -> (MultiServiceRouter, Arc<engine::InMemoryEngine>) {
    super::ec2_query::emulator()
}

/// One EC2 `action` call carrying `params`.
async fn ec2_call(router: &MultiServiceRouter, action: &str, params: &[Param]) -> (u16, String) {
    call(router, REGION, action, params).await
}

/// Assert that `params` under the flag is answered the probe's verdict, and that the same
/// request without the flag answers `without_the_flag`.
async fn assert_the_probe_wins(router: &MultiServiceRouter, row: &Row) {
    let Row {
        case,
        action,
        params,
        without_the_flag,
    } = row;

    let mut probe = params.clone();
    probe.push(param("DryRun", "true"));
    let (status, body) = ec2_call(router, action, &probe).await;
    assert_eq!(
        status, DRY_RUN_STATUS,
        "case {case:?}: expected HTTP {DRY_RUN_STATUS} from a probe of {action}, got {status} \
         with body {body}"
    );
    let answered = error_code(&body);
    assert_eq!(
        answered, DRY_RUN_CODE,
        "case {case:?}: expected {DRY_RUN_CODE} from a probe of {action}, got {answered:?} in \
         {body}"
    );
    let message = error_message(&body);
    assert_eq!(
        message, DRY_RUN_MESSAGE,
        "case {case:?}: expected the probe's own sentence, got {message:?}"
    );

    assert_without_the_flag(router, case, action, params, *without_the_flag).await;
}

/// Assert what `params` answers when it carries no flag.
async fn assert_without_the_flag(
    router: &MultiServiceRouter,
    case: &str,
    action: &str,
    params: &[Param],
    expected: WithoutTheFlag,
) {
    let (status, body) = ec2_call(router, action, params).await;
    match expected {
        WithoutTheFlag::Served => assert_eq!(
            status, 200,
            "case {case:?}: without the flag {action} must be served, got {status} with body \
             {body}"
        ),
        WithoutTheFlag::Refused(code) => {
            let answered = error_code(&body);
            assert_eq!(
                (status, answered.as_str()),
                (REFUSAL_STATUS, code),
                "case {case:?}: without the flag {action} must be refused {code}, got {status} \
                 with body {body}"
            );
        }
    }
}

/// The members every `CreateFleet` row below carries beside the one it is about: the two the
/// model makes `@required` (`smithy_query(query="operation",operation="CreateFleet")`), so the
/// row is about its own member rather than about a member the request left out.
fn fleet(extra: Vec<Param>) -> Vec<Param> {
    let mut params = fleet_named_template("probe-template");
    params.extend(extra);
    params
}

/// A `CreateFleet` naming its launch template by `name`, which is the member carrying both a
/// `@length` (3..128) and a `@pattern`
/// (`smithy_query(query="shape",shape="FleetLaunchTemplateSpecificationRequest")`), beside the
/// target capacity every fleet request states.
fn fleet_named_template(name: &str) -> Vec<Param> {
    vec![
        param("TargetCapacitySpecification.TotalTargetCapacity", "1"),
        param(
            "LaunchTemplateConfigs.1.LaunchTemplateSpecification.LaunchTemplateName",
            name,
        ),
    ]
}

/// EC2's refusal of a launch template name outside the rule that member publishes, which is the
/// one wording this crate answers for both halves of that rule.
const MALFORMED_TEMPLATE_NAME: &str = "InvalidLaunchTemplateName.MalformedException";

/// `RegionName.<index>` fields naming `region` `count` times: the entries of
/// `GetSpotPlacementScores$RegionNames`, whose `@length` publishes a maximum of 10
/// (`smithy_query(query="operation",operation="GetSpotPlacementScores")`). Every entry names the
/// Region the call is signed for, which is a Region the report can score, so the only thing a
/// row varies is how MANY entries it sends.
fn region_names(count: usize) -> Vec<Param> {
    (1..=count)
        .map(|index| param(&format!("RegionName.{index}"), REGION))
        .collect()
}

/// A `GetSpotPlacementScores` asking for `capacity`, the member whose `@range` publishes
/// 1..2000000000 (the same `smithy_query` call as above).
fn placement_scores(capacity: &str, extra: Vec<Param>) -> Vec<Param> {
    let mut params = vec![param("TargetCapacity", capacity)];
    params.extend(extra);
    params
}

/// RULE: a probe is answered its own verdict — HTTP 412 `DryRunOperation`, one fixed sentence —
/// in front of every rule the model declares over the values the request states, whatever kind
/// of rule it is and however deep in the input the member at fault sits; the same request
/// without the flag is refused for that value exactly as it was.
#[tokio::test]
async fn a_probe_is_answered_before_the_values_it_states_are_held_to_the_models_rules() {
    let (router, engine) = emulator();
    let endpoints = || {
        engine
            .state::<Ec2State>()
            .lock()
            .instance_connect_endpoints
            .len()
    };
    let before = endpoints();

    let rows = vec![
        // An enum CATALOG, at every depth the model puts one at.
        Row {
            case: "a catalog member on a required member of the input itself",
            action: "EnableImageBlockPublicAccess",
            // `ImageBlockPublicAccessEnabledState` publishes `block-new-sharing` alone; this is
            // the SNAPSHOT setting's own word, which this catalog does not share.
            params: vec![param("ImageBlockPublicAccessState", "block-all-sharing")],
            without_the_flag: WithoutTheFlag::Refused(CATALOG_RULE_CODE),
        },
        Row {
            case: "a catalog member on an optional member of the input itself",
            action: "ModifyAccountVpcEncryptionControl",
            params: vec![param("Mode", "attempt-everything")],
            without_the_flag: WithoutTheFlag::Refused(CATALOG_RULE_CODE),
        },
        Row {
            case: "a catalog member on a member of a nested structure",
            action: "CreateVpcPeeringConnection",
            // `MultipathResilienceMode` publishes `always-on` alone
            // (`smithy_query(query="shape",shape="CreatePeeringConnectionOptionsRequest")`).
            params: vec![
                param("VpcId", UNHELD_VPC),
                param("RequesterPeeringConnectionOptions.AllowMultipathResilience", "true"),
                param(
                    "RequesterPeeringConnectionOptions.MultipathResilienceMode",
                    "sometimes-on",
                ),
            ],
            without_the_flag: WithoutTheFlag::Refused(CATALOG_RULE_CODE),
        },
        Row {
            case: "a catalog member on a member of a create's nested options",
            action: "CreateFleet",
            // `ReservedCapacityAllocationStrategy` publishes `prioritized` alone
            // (`smithy_query(query="shape",shape="ReservedCapacityOptionsRequest")`).
            params: fleet(vec![param(
                "ReservedCapacityOptions.AllocationStrategy",
                "lowest-price",
            )]),
            without_the_flag: WithoutTheFlag::Refused(CATALOG_RULE_CODE),
        },
        Row {
            case: "a catalog member on an address-type member",
            action: "CreateInstanceConnectEndpoint",
            // `IpAddressType` publishes ipv4, dualstack and ipv6
            // (`smithy_query(query="shape",shape="IpAddressType")`).
            params: vec![
                param("SubnetId", UNHELD_SUBNET),
                param("IpAddressType", "ipv5"),
            ],
            without_the_flag: WithoutTheFlag::Refused(CATALOG_RULE_CODE),
        },
        // A `@range`, from both sides of each published bound.
        Row {
            case: "a value one past the largest the range publishes",
            action: "GetSpotPlacementScores",
            params: placement_scores("2000000001", Vec::new()),
            without_the_flag: WithoutTheFlag::Refused(MODEL_RULE_CODE),
        },
        Row {
            case: "a value one below the smallest the range publishes",
            action: "GetSpotPlacementScores",
            params: placement_scores("0", Vec::new()),
            without_the_flag: WithoutTheFlag::Refused(MODEL_RULE_CODE),
        },
        Row {
            case: "the smallest value the range publishes",
            action: "GetSpotPlacementScores",
            params: placement_scores("1", Vec::new()),
            without_the_flag: WithoutTheFlag::Served,
        },
        Row {
            case: "the largest value the range publishes",
            action: "GetSpotPlacementScores",
            params: placement_scores("2000000000", Vec::new()),
            without_the_flag: WithoutTheFlag::Served,
        },
        // A `@length`, over a list and over a string.
        Row {
            case: "a list one entry past the longest the length publishes",
            action: "GetSpotPlacementScores",
            params: placement_scores("1", region_names(11)),
            without_the_flag: WithoutTheFlag::Refused(MODEL_RULE_CODE),
        },
        Row {
            case: "a list at the longest the length publishes",
            action: "GetSpotPlacementScores",
            params: placement_scores("1", region_names(10)),
            without_the_flag: WithoutTheFlag::Served,
        },
        Row {
            case: "a name one character below the shortest the length publishes",
            action: "CreateFleet",
            params: fleet_named_template("ab"),
            without_the_flag: WithoutTheFlag::Refused(MALFORMED_TEMPLATE_NAME),
        },
        Row {
            case: "a name one character past the longest the length publishes",
            action: "CreateFleet",
            params: fleet_named_template(&"n".repeat(129)),
            without_the_flag: WithoutTheFlag::Refused(MALFORMED_TEMPLATE_NAME),
        },
        // A `@pattern`.
        Row {
            case: "a name carrying a character the pattern does not admit",
            action: "CreateFleet",
            params: fleet_named_template("not a template name!"),
            without_the_flag: WithoutTheFlag::Refused(MALFORMED_TEMPLATE_NAME),
        },
        // A catalog on a member of a structure nested under a LIST ENTRY, which is as deep as
        // this input goes: `FleetHttpTokensState` publishes optional and required
        // (`smithy_query(query="shape",shape="FleetInstanceMetadataOptionsRequest")`).
        Row {
            case: "a catalog member on a member nested under a list entry",
            action: "CreateFleet",
            params: fleet(vec![param(
                "LaunchTemplateConfigs.1.Overrides.1.MetadataOptions.HttpTokens",
                "always",
            )]),
            // EC2's own wording for that parameter is recorded, so the real call is refused
            // under the code its clients branch on rather than the framework's.
            without_the_flag: WithoutTheFlag::Refused("InvalidParameterValue"),
        },
        // A catalog on the element of a list nested three structures deep: `Protocol` publishes
        // tcp and udp (`smithy_query(query="shape",shape="Protocol")`).
        Row {
            case: "a catalog member on a list element deep inside the input",
            action: "CreateNetworkInsightsAccessScope",
            params: vec![
                param("ClientToken", "probe-token"),
                param(
                    "MatchPath.1.Source.PacketHeaderStatement.Protocol.1",
                    "icmp",
                ),
            ],
            without_the_flag: WithoutTheFlag::Refused(CATALOG_RULE_CODE),
        },
        // A `@range` on a member of a structure nested under a list entry of a SENSITIVE
        // structure, whose value no refusal may echo: `AdditionalKeyExchangeRound` publishes
        // 1..7 (`smithy_query(query="shape",shape="VpnAdditionalKeyExchangeRequest")`).
        Row {
            case: "a round one past the largest the range publishes",
            action: "ModifyVpnTunnelOptions",
            params: vec![
                param("VpnConnectionId", "vpn-0123456789abcdef0"),
                param("VpnTunnelOutsideIpAddress", "203.0.113.10"),
                param(
                    "TunnelOptions.Phase1AdditionalKeyExchange.1.AdditionalKeyExchangeRound",
                    "8",
                ),
                param(
                    "TunnelOptions.Phase1AdditionalKeyExchange.1.KeyExchangeMethod.1.Value",
                    "14",
                ),
            ],
            without_the_flag: WithoutTheFlag::Refused(MODEL_RULE_CODE),
        },
        // The same catalog as the peering connection above, on the other peering surface:
        // `TransitGatewayPeeringAttachmentMultipathResilienceMode` publishes `always-on` alone
        // (`smithy_query(query="shape",
        // shape="CreateTransitGatewayPeeringAttachmentRequestOptions")`).
        Row {
            case: "a catalog member on a peering attachment's options",
            action: "CreateTransitGatewayPeeringAttachment",
            params: vec![
                param("TransitGatewayId", "tgw-0123456789abcdef0"),
                param("PeerTransitGatewayId", "tgw-0fedcba9876543210"),
                param("PeerAccountId", "000000000000"),
                param("PeerRegion", "eu-west-1"),
                param("Options.AllowMultipathResilience", "true"),
                param("Options.MultipathResilienceMode", "sometimes-on"),
            ],
            without_the_flag: WithoutTheFlag::Refused(CATALOG_RULE_CODE),
        },
        // The LAUNCH is no exception to the rule: its own checks (the members it reads
        // against each other, the catalogs this service publishes) stand in front of the
        // verdict — `dry_run_probe_against_request_validation` tables those — and a rule the
        // MODEL declares over a value still stands behind it. `HostnameType` publishes
        // `ip-name` and `resource-name` (`smithy_query(query="shape",shape="HostnameType")`).
        Row {
            case: "a catalog member on a launch's private-DNS options",
            action: "RunInstances",
            params: vec![
                param("ImageId", LAUNCH_AMI),
                param("MinCount", "1"),
                param("MaxCount", "1"),
                param("PrivateDnsNameOptions.HostnameType", "instance-name"),
            ],
            without_the_flag: WithoutTheFlag::Refused(CATALOG_RULE_CODE),
        },
        // The same catalog spelled in another ASCII case, which the API does not read as the
        // member it publishes either.
        Row {
            case: "a launch's hostname type spelled in another case",
            action: "RunInstances",
            params: vec![
                param("ImageId", LAUNCH_AMI),
                param("MinCount", "1"),
                param("MaxCount", "1"),
                param("PrivateDnsNameOptions.HostnameType", "IP-Name"),
            ],
            without_the_flag: WithoutTheFlag::Refused(CATALOG_RULE_CODE),
        },
    ];

    for row in &rows {
        assert_the_probe_wins(&router, row).await;
    }

    // Every probe performed nothing, and so did every request the rows made without the flag:
    // each of those was refused too, bar the reports, which write nothing at all.
    let (status, body) = ec2_call(&router, "GetImageBlockPublicAccessState", &[]).await;
    assert_eq!(
        status, 200,
        "the setting must still be readable, got {status} with body {body}"
    );
    let state = element(&body, "imageBlockPublicAccessState")
        .unwrap_or_else(|| panic!("expected an imageBlockPublicAccessState member, got {body}"));
    assert_eq!(
        state,
        ec2::state::IMAGE_BLOCK_PUBLIC_ACCESS_UNBLOCKED,
        "a probe must enable nothing: expected the setting to read {:?}, got {state:?}",
        ec2::state::IMAGE_BLOCK_PUBLIC_ACCESS_UNBLOCKED
    );
    let after = endpoints();
    assert_eq!(
        after, before,
        "a probe must create nothing: the store held {before} endpoints and now holds {after}"
    );
}

/// RULE: what stays in FRONT of the probe is what is wrong with the request rather than with a
/// value held to a rule — a member the request states no value for at all, a value no member of
/// its declared type can hold, and a parameter no shape of the model declares. Each is answered
/// the same way with the flag and without it.
#[tokio::test]
async fn a_request_that_cannot_be_read_is_answered_in_front_of_the_probe() {
    let (router, _engine) = emulator();

    // (case, action, the members beside the flag, the code both the probe and the real call
    // answer)
    let rows: Vec<(&str, &str, Vec<Param>, &str)> = vec![
        (
            "a required member the request states no value for",
            "EnableImageBlockPublicAccess",
            Vec::new(),
            "MissingParameter",
        ),
        (
            "a required member left out beside a value outside its own catalog",
            "CreateFleet",
            vec![param("ReservedCapacityOptions.AllocationStrategy", "lowest-price")],
            "MissingParameter",
        ),
        (
            "a value no member declared as an integer can hold",
            "GetSpotPlacementScores",
            placement_scores("as much as there is", Vec::new()),
            "InvalidParameterValue",
        ),
        (
            "a parameter no shape of the model declares, beside a value outside its catalog",
            "CreateFleet",
            fleet(vec![
                param("ReservedCapacityOptions.AllocationStrategy", "lowest-price"),
                param("ReservedCapacityPreference", "whatever-is-cheapest"),
            ]),
            "UnknownParameter",
        ),
    ];

    for (case, action, params, code) in rows {
        for flag in [None, Some("true")] {
            let case = match flag {
                Some(_) => format!("{case} (a probe)"),
                None => format!("{case} (the real call)"),
            };
            let mut sent = params.clone();
            if let Some(flag) = flag {
                sent.push(param("DryRun", flag));
            }
            let (status, body) = ec2_call(&router, action, &sent).await;
            assert_eq!(
                status, REFUSAL_STATUS,
                "case {case:?}: expected HTTP {REFUSAL_STATUS} from {action}, got {status} with \
                 body {body}"
            );
            let answered = error_code(&body);
            assert_eq!(
                answered, code,
                "case {case:?}: expected {code} from {action}, got {answered:?} in {body}"
            );
        }
    }
}
