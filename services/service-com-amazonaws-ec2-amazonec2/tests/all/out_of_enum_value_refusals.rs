// SPDX-License-Identifier: CC0-1.0

//! How this service refuses a value outside a catalog the model declares, driven over the wire
//! it speaks (`ec2Query`, through the crate's shared [`super::ec2_query`] harness).
//!
//! The rule under test: EC2 declares no error shapes at all
//! (`smithy_query(query="operation", …)` reports `errors: []` for every operation), so the
//! `<Code>` of an ec2Query error body is the whole vocabulary a client can branch on — and the
//! code EC2 answers a value its catalog does not hold with is `InvalidParameterValue`, the code
//! its clients key fixable-parameter handling on, never a model-constraint code. The SENTENCE is
//! the one EC2 words for that parameter where this service has recorded it, and AWS's own
//! validation clause for the value otherwise.
//!
//! No row is the specification: each is one input along what the rule generalises over — which
//! operation carries the value, how deep in the input the member sits (the input shape itself, a
//! nested structure, an element of a list, a list inside a structure inside a list), whether the
//! parameter's own sentence names the value, the member, both or neither, and whether the member
//! is named as the model declares it or as the wire spells it.

use service_com_amazonaws_ec2_amazonec2::state::ComAmazonawsEc2Amazonec2State as Ec2State;

use super::ec2_query::{call, element, emulator, error_code, error_message};
use super::wire::{param, Param};

/// The Region every call here is signed for.
const REGION: &str = "us-east-1";

/// The code EC2 answers a value outside a modelled catalog with, on every operation.
const REFUSAL_CODE: &str = "InvalidParameterValue";

/// The status it carries.
const REFUSAL_STATUS: u16 = 400;

/// The opening of AWS's own validation clause for a value, which the refusal of a parameter
/// whose own sentence this service has not recorded carries whole.
const VALIDATION_CLAUSE: &str = "1 validation error detected: ";

/// One row: the case, the action, the request's members, and the sentence the refusal carries.
struct Row {
    case: &'static str,
    action: &'static str,
    params: Vec<Param>,
    message: String,
}

/// The two members `CreateFleet` makes `@required`
/// (`smithy_query(query="operation",operation="CreateFleet")`), so a row is about its own member
/// rather than about one the request left out.
fn fleet(extra: Vec<Param>) -> Vec<Param> {
    let mut params = vec![
        param("TargetCapacitySpecification.TotalTargetCapacity", "1"),
        param(
            "LaunchTemplateConfigs.1.LaunchTemplateSpecification.LaunchTemplateName",
            "fleet-template",
        ),
    ];
    params.extend(extra);
    params
}

/// The members `GetInstanceTypesFromInstanceRequirements` makes `@required` — the two lists and
/// the requirements' own two bounded attributes (the same `smithy_query` call, on that operation
/// and on `InstanceRequirementsRequest`) — with `extra` beside them.
fn instance_type_lookup(extra: Vec<Param>) -> Vec<Param> {
    let mut params = vec![
        param("ArchitectureType.1", "x86_64"),
        param("VirtualizationType.1", "hvm"),
        param("InstanceRequirements.VCpuCount.Min", "2"),
        param("InstanceRequirements.MemoryMiB.Min", "1024"),
    ];
    params.extend(extra);
    params
}

/// The sentence the instance-requirement members are refused in, which names the member as the
/// API spells it and the words that member takes.
fn requirement_message(member: &str, value: &str, offered: &str) -> String {
    format!("The value '{value}' for {member} is not valid. Valid values: [{offered}]")
}

/// RULE: a value outside a catalog the model declares is refused HTTP 400
/// `InvalidParameterValue` — EC2's own code for a parameter a caller has to fix — with the
/// sentence EC2 words for that parameter, on every operation and at every depth.
#[tokio::test]
async fn a_value_outside_a_modelled_catalog_is_refused_as_a_parameter_value() {
    let (router, _engine) = emulator();
    // A transit gateway the account really holds, so the multicast domain row is about the
    // value its options carry rather than about a gateway nothing resolves.
    let (status, body) = call(&router, REGION, "CreateTransitGateway", &[]).await;
    assert_eq!(
        status, 200,
        "the account must hold a transit gateway, got {status} with body {body}"
    );
    let gateway = element(&body, "transitGatewayId")
        .unwrap_or_else(|| panic!("the create must report the gateway it minted: {body}"));

    let rows = vec![
        // A member of a structure the request carries for itself, whose catalog publishes ONE
        // word: the sentence states that word and echoes nothing of the request.
        Row {
            case: "a fleet's reserved-capacity allocation strategy",
            action: "CreateFleet",
            params: fleet(vec![param(
                "ReservedCapacityOptions.AllocationStrategy",
                "lowest-price",
            )]),
            message: "AllocationStrategy must be \"prioritized\"".to_string(),
        },
        // A member of another structure of the same request, named in the sentence as the model
        // declares it, with the value the caller sent.
        Row {
            case: "a fleet's target capacity unit",
            action: "CreateFleet",
            params: fleet(vec![param(
                "TargetCapacitySpecification.TargetCapacityUnitType",
                "cores",
            )]),
            message: "Invalid value 'cores' for TargetCapacityUnitType.".to_string(),
        },
        // The same instance-requirement member as the lookup rows below, carried inside a LIST
        // entry of a fleet's launch template configs: the parameter is the member, not the
        // operation that carried it, so the sentence is the same one.
        Row {
            case: "an accelerator manufacturer inside a fleet's launch template overrides",
            action: "CreateFleet",
            params: fleet(vec![
                param(
                    "LaunchTemplateConfigs.1.Overrides.1.InstanceRequirements.VCpuCount.Min",
                    "2",
                ),
                param(
                    "LaunchTemplateConfigs.1.Overrides.1.InstanceRequirements.MemoryMiB.Min",
                    "1024",
                ),
                param(
                    "LaunchTemplateConfigs.1.Overrides.1.InstanceRequirements.\
                     AcceleratorManufacturer.1",
                    "ibm",
                ),
            ]),
            message: requirement_message(
                "AcceleratorManufacturers",
                "ibm",
                "amazon-web-services, amd, nvidia, xilinx, habana",
            ),
        },
        // An element of a list nested in the requirements the lookup is made with.
        Row {
            case: "a CPU manufacturer the catalog does not publish",
            action: "GetInstanceTypesFromInstanceRequirements",
            params: instance_type_lookup(vec![param(
                "InstanceRequirements.CpuManufacturer.1",
                "arm",
            )]),
            message: requirement_message(
                "CpuManufacturers",
                "arm",
                "intel, amd, amazon-web-services, apple",
            ),
        },
        // A member whose own catalog is a single word of the requirements rather than a list.
        Row {
            case: "a burstable performance requirement outside its catalog",
            action: "GetInstanceTypesFromInstanceRequirements",
            params: instance_type_lookup(vec![param(
                "InstanceRequirements.BurstablePerformance",
                "sometimes",
            )]),
            message: requirement_message(
                "BurstablePerformance",
                "sometimes",
                "included, required, excluded",
            ),
        },
        // An element of a list three structures deep, whose sentence names the protocol in the
        // SINGULAR — the one entry the service could not read.
        Row {
            case: "a protocol a packet header statement cannot match on",
            action: "CreateNetworkInsightsAccessScope",
            params: vec![
                param("ClientToken", "access-scope-token"),
                param(
                    "MatchPath.1.Source.PacketHeaderStatement.Protocol.1",
                    "icmp",
                ),
            ],
            message: "Protocol (icmp) is not valid".to_string(),
        },
        // A member of the input shape itself, whose sentence names the member as the WIRE
        // spells it and echoes no part of the request.
        Row {
            case: "an address type an endpoint cannot answer on",
            action: "CreateInstanceConnectEndpoint",
            params: vec![
                param("SubnetId", "subnet-0000000000000ffff"),
                param("IpAddressType", "ipv5"),
            ],
            message: "The value for ipAddressType isn't valid. Valid values: ipv4, ipv6, \
                      dualstack"
                .to_string(),
        },
        // The account-wide metadata defaults, whose catalogs are wider than the per-instance
        // options' and whose sentence offers its words in double quotes.
        Row {
            case: "an account-wide metadata endpoint default outside its catalog",
            action: "ModifyInstanceMetadataDefaults",
            params: vec![param("HttpEndpoint", "enable")],
            message: "Invalid value for HttpEndpoint. Expected \"enabled\", \"disabled\", or \
                      \"no-preference\"."
                .to_string(),
        },
        // The same surface's token requirement, spelled in another ASCII case — which the API
        // does not read as the word its catalog publishes.
        Row {
            case: "an account-wide token default spelled in another case",
            action: "ModifyInstanceMetadataDefaults",
            params: vec![param("HttpTokens", "Required")],
            message: "Invalid value for HttpTokens. Expected \"optional\", \"required\", or \
                      \"no-preference\"."
                .to_string(),
        },
        // An account-wide exclusion, whose sentence names the parameter as the wire spells it,
        // the value the request sent and the words it takes.
        Row {
            case: "an account-wide service exclusion outside enable and disable",
            action: "ModifyAccountVpcEncryptionControl",
            params: vec![param("VpcLattice", "exclude")],
            message: "Value (exclude) for parameter vpcLattice is invalid. Must be one of: \
                      enable, disable"
                .to_string(),
        },
        // Another member of that same configuration, to show the sentence names the member the
        // request carried rather than one written down for the surface.
        Row {
            case: "another account-wide exclusion outside enable and disable",
            action: "ModifyAccountVpcEncryptionControl",
            params: vec![param("Lambda", "exclude")],
            message: "Value (exclude) for parameter lambda is invalid. Must be one of: enable, \
                      disable"
                .to_string(),
        },
        // A transit gateway's options, whose sentence names the member as the model declares it
        // and the value the request sent, and states no value set at all.
        Row {
            case: "a transit gateway's DNS support outside enable and disable",
            action: "CreateTransitGateway",
            params: vec![param("Options.DnsSupport", "enabled")],
            message: "Value (enabled) for parameter DnsSupport is invalid.".to_string(),
        },
        Row {
            case: "a multicast domain's IGMP support outside enable and disable",
            action: "CreateTransitGatewayMulticastDomain",
            params: vec![
                param("TransitGatewayId", &gateway),
                param("Options.Igmpv2Support", "enabled"),
            ],
            message: "Value (enabled) for parameter Igmpv2Support is invalid.".to_string(),
        },
        Row {
            case: "a multicast domain's shared-association acceptance outside its catalog",
            action: "CreateTransitGatewayMulticastDomain",
            params: vec![
                param("TransitGatewayId", &gateway),
                param("Options.AutoAcceptSharedAssociations", "enabled"),
            ],
            message: "Value (enabled) for parameter AutoAcceptSharedAssociations is invalid."
                .to_string(),
        },
        // A fleet's own TYPE, whose sentence names the enum rather than the member the request
        // spells and offers the types a fleet may be of.
        Row {
            case: "a fleet type outside the catalog its member publishes",
            action: "CreateFleet",
            params: vec![
                param("TargetCapacitySpecification.TotalTargetCapacity", "1"),
                param(
                    "LaunchTemplateConfigs.1.LaunchTemplateSpecification.LaunchTemplateName",
                    "out-of-enum-template",
                ),
                param("Type", "sustain"),
            ],
            message: "FleetType must be \"request\", \"maintain\" or \"instant\"".to_string(),
        },
    ];

    for Row {
        case,
        action,
        params,
        message,
    } in rows
    {
        let (status, body) = call(&router, REGION, action, &params).await;
        let code = error_code(&body);
        assert_eq!(
            (status, code.as_str()),
            (REFUSAL_STATUS, REFUSAL_CODE),
            "case {case:?}: expected HTTP {REFUSAL_STATUS} {REFUSAL_CODE} from {action}, got \
             {status} with body {body}"
        );
        let answered = error_message(&body);
        assert_eq!(
            answered, message,
            "case {case:?}: expected {message:?} from {action}, got {answered:?}"
        );
    }
}

/// RULE, on the half of the class whose per-parameter sentence this service has NOT recorded:
/// the code is the same `InvalidParameterValue`, and the sentence is AWS's own validation clause
/// for the value — naming the member the walk paths, the value the request sent and the words the
/// catalog publishes — rather than a second dialect invented here.
#[tokio::test]
async fn an_unrecorded_parameter_keeps_awss_own_clause_under_ec2s_code() {
    let (router, _engine) = emulator();

    // (case, the member the request states, the value it states, the path the clause names)
    let rows: [(&str, &str, &str, &str); 2] = [
        (
            "a fleet's spot allocation strategy",
            "SpotOptions.AllocationStrategy",
            "cheapest",
            "spotOptions.allocationStrategy",
        ),
        (
            "a fleet's default target capacity type",
            "TargetCapacitySpecification.DefaultTargetCapacityType",
            "reserved",
            "targetCapacitySpecification.defaultTargetCapacityType",
        ),
    ];

    for (case, member, value, path) in rows {
        let (status, body) = call(
            &router,
            REGION,
            "CreateFleet",
            &fleet(vec![param(member, value)]),
        )
        .await;
        let code = error_code(&body);
        assert_eq!(
            (status, code.as_str()),
            (REFUSAL_STATUS, REFUSAL_CODE),
            "case {case:?}: expected HTTP {REFUSAL_STATUS} {REFUSAL_CODE}, got {status} with \
             body {body}"
        );
        let answered = error_message(&body);
        assert!(
            answered.starts_with(VALIDATION_CLAUSE),
            "case {case:?}: expected AWS's own validation clause, got {answered:?}"
        );
        assert!(
            answered.contains(&format!("Value '{value}' at '{path}'")),
            "case {case:?}: expected the clause to name {path:?} and {value:?}, got {answered:?}"
        );
    }
}

/// RULE: the refused request changes nothing — a value outside a catalog is read before the call
/// would have begun, so the store holds exactly what it held.
#[tokio::test]
async fn a_refused_value_leaves_the_store_as_it_was() {
    let (router, engine) = emulator();
    let fleets = || engine.state::<Ec2State>().lock().fleets.len();
    let before = fleets();

    for value in ["lowest-price", "Prioritized", "PRIORITIZED"] {
        let (status, body) = call(
            &router,
            REGION,
            "CreateFleet",
            &fleet(vec![param("ReservedCapacityOptions.AllocationStrategy", value)]),
        )
        .await;
        assert_eq!(
            (status, error_code(&body).as_str()),
            (REFUSAL_STATUS, REFUSAL_CODE),
            "case {value:?}: expected the parameter refusal, got {status} with body {body}"
        );
    }

    let after = fleets();
    assert_eq!(
        after, before,
        "a refused create must store nothing: the store held {before} fleets and now holds \
         {after}"
    );
}
