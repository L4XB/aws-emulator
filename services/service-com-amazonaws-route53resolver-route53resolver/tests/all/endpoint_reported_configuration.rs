// SPDX-License-Identifier: CC0-1.0

//! What every `ResolverEndpoint` response reports about the endpoint's own
//! configuration and the lifecycle step it stands in.
//!
//! One rule under test: a response describes the endpoint with the
//! configuration the SERVICE resolved for it — the IP address type it answers
//! on, each feature flag its direction has with that flag's documented default,
//! and the sentence its current status states — so the create, the read, the
//! update, the address writes and the delete all describe one endpoint the same
//! way. The protocol combinations a direction can answer on are part of that
//! configuration: one outside its documented catalog is refused rather than
//! stored.
//!
//! Every case goes over the wire the service actually speaks, through the shared
//! [`super::harness`].

use std::time::{Duration, Instant};

use serde_json::{json, Value};
use service_com_amazonaws_route53resolver_route53resolver::state::{
    DEFAULT_ENDPOINT_TYPE, ENDPOINT_STATUS_MESSAGE_CREATING, ENDPOINT_STATUS_MESSAGE_DELETING,
    ENDPOINT_STATUS_MESSAGE_OPERATIONAL, ENDPOINT_STATUS_MESSAGE_UPDATING,
    RSLVR_CODE_ENDPOINT_PROTOCOLS_DOH_AND_DOH_FIPS, RSLVR_CODE_ENDPOINT_PROTOCOL_SWAP,
    RSLVR_CODE_ENDPOINT_TYPE_SUBNET_SUPPORT,
};

use super::harness::{call, emulator, error_type, ok, string_member, Emulator};

/// `StatusMessage`'s modelled maximum length, from the member's `length` trait
/// (0..255) on `ResolverEndpoint$StatusMessage`
/// (`smithy_query(query="shape",shape="ResolverEndpoint")`).
const STATUS_MESSAGE_MAX: usize = 255;

/// How long a case waits for a transition the clock owes before giving up.
///
/// Generous on purpose: the CONDITION is what is waited for, so a loaded host
/// only makes the wait longer and never changes the outcome.
const SETTLE_DEADLINE: Duration = Duration::from_secs(60);

/// How long one look at the endpoint is apart from the next.
const POLL_INTERVAL: Duration = Duration::from_millis(50);

/// The `ResolverEndpoint` of a create/get/update/associate/delete response.
fn endpoint(body: &Value) -> &Value {
    body.get("ResolverEndpoint")
        .unwrap_or_else(|| panic!("the response carries a ResolverEndpoint, got {body}"))
}

/// Create an endpoint of `direction` with two addresses, plus whatever `extra`
/// members the row asks for, and answer its `ResolverEndpoint`.
///
/// The subnets are registered in the account's own Amazon EC2 store first: an
/// endpoint's addresses live in subnets of the caller's VPC, and the write path
/// resolves every `SubnetId` against that store.
async fn create(router: &Emulator, creator: &str, direction: &str, extra: &Value) -> Value {
    let subnets: Vec<String> = (0..2).map(|index| format!("subnet-{creator}-{index}")).collect();
    router.hold_subnets(subnets.clone());
    let mut body = json!({
        "CreatorRequestId": creator,
        "Direction": direction,
        "SecurityGroupIds": ["sg-00000000000000001"],
        "IpAddresses": subnets
            .iter()
            .map(|subnet| json!({ "SubnetId": subnet }))
            .collect::<Vec<Value>>(),
    });
    for (member, value) in extra.as_object().expect("the row's extra members") {
        body[member] = value.clone();
    }
    endpoint(&ok(router, "CreateResolverEndpoint", body).await).clone()
}

/// The sentence a Resolver endpoint states for the step `status` names.
///
/// The catalog is the service's own, as `crate::state` holds it; a response is
/// asserted against the sentence for the status IT reports, so a case never has
/// to guess which step the clock had reached.
fn sentence_for(status: &str) -> &'static str {
    match status {
        "CREATING" => ENDPOINT_STATUS_MESSAGE_CREATING,
        "OPERATIONAL" => ENDPOINT_STATUS_MESSAGE_OPERATIONAL,
        "UPDATING" => ENDPOINT_STATUS_MESSAGE_UPDATING,
        "DELETING" => ENDPOINT_STATUS_MESSAGE_DELETING,
        other => panic!("a Resolver endpoint of this emulator never reports status {other:?}"),
    }
}

/// The step `message` states, with the trace clause a provisioning step opens
/// with taken off: that clause carries the trace id of the request that started
/// the work, which is a different value on every call.
fn stated_step(message: &str) -> &str {
    trace_clause(message).map_or(message, |(_, stated)| stated)
}

/// The trace id `message` opens with and the step it states, or `None` when it
/// opens with no trace clause.
fn trace_clause(message: &str) -> Option<(&str, &str)> {
    message
        .strip_prefix("[Trace id: ")
        .and_then(|rest| rest.split_once("] "))
}

/// Assert that `reported` describes its own lifecycle step: the sentence for the
/// status it reports, inside the member's modelled length, opened by the trace
/// clause exactly where Resolver opens one.
fn assert_states_its_step(case: &str, reported: &Value) {
    let status = string_member(reported, "Status");
    let message = string_member(reported, "StatusMessage");
    assert_eq!(
        stated_step(&message),
        sentence_for(&status),
        "case {case:?}: an endpoint in {status:?} must state that step, got {reported}"
    );
    // The steps Resolver reaches by PROVISIONING the endpoint's network
    // interfaces — putting them in place and taking them down with the endpoint
    // — are the ones it states under a trace; every other step states fixed text
    // alone.
    let traced = trace_clause(&message);
    match status.as_str() {
        "CREATING" | "DELETING" => {
            let (trace, _) = traced.unwrap_or_else(|| {
                panic!("case {case:?}: a provisioning step states its trace, got {message:?}")
            });
            assert!(
                !trace.is_empty(),
                "case {case:?}: the trace clause must carry the request's trace id, \
                 got {message:?}"
            );
        }
        _ => assert!(
            traced.is_none(),
            "case {case:?}: this step states its sentence alone, got {message:?}"
        ),
    }
    assert!(
        message.len() <= STATUS_MESSAGE_MAX,
        "case {case:?}: StatusMessage must satisfy its modelled length 0..{STATUS_MESSAGE_MAX}, \
         got {message:?}"
    );
}

/// One row of the configuration table: what the create asks for, and what every
/// response for that endpoint must then report.
struct ConfigurationCase {
    case: &'static str,
    direction: &'static str,
    /// Members the create carries beside the required ones.
    extra: Value,
    /// The `ResolverEndpointType` every response must report.
    endpoint_type: &'static str,
    /// Each feature flag and the value it must report, `None` for a flag the
    /// endpoint's direction has none of, which no response carries.
    flags: Vec<(&'static str, Option<bool>)>,
}

/// Assert that `reported` carries the row's configuration.
fn assert_configuration(case: &ConfigurationCase, reported: &Value, from: &str) {
    assert_eq!(
        string_member(reported, "ResolverEndpointType"),
        case.endpoint_type,
        "case {:?}: {from} must report the resolved endpoint type, got {reported}",
        case.case
    );
    for (flag, expected) in &case.flags {
        assert_eq!(
            reported.get(*flag).and_then(Value::as_bool),
            *expected,
            "case {:?}: {from} must report {flag} as {expected:?}, got {reported}",
            case.case
        );
    }
}

/// Every endpoint response reports the configuration the service resolved: the
/// endpoint's IP address type, the feature flags its direction has with their
/// documented `false` default, and the sentence its status states.
///
/// The table spans what the rule generalises over: the three directions the
/// model defines — which is what decides WHICH feature flags an endpoint has —
/// an endpoint type the request names and one it leaves to the service, and
/// flags a request sets itself.
#[tokio::test]
async fn every_endpoint_response_reports_the_resolved_configuration() {
    // The flags, and the direction each describes, are the model's own:
    // `Dns64Enabled` is "whether DNS64 is enabled for the inbound Resolver
    // endpoint", `Ipv6InternetAccessEnabled` and `TargetNameServerMetricsEnabled`
    // describe an outbound one (the latter "is not supported for inbound
    // Resolver endpoints"), and `RniEnhancedMetricsEnabled` is "for the Resolver
    // endpoints", whichever way they face.
    let cases = vec![
        ConfigurationCase {
            case: "outbound, nothing but the required members",
            direction: "OUTBOUND",
            extra: json!({}),
            endpoint_type: DEFAULT_ENDPOINT_TYPE,
            flags: vec![
                ("RniEnhancedMetricsEnabled", Some(false)),
                ("TargetNameServerMetricsEnabled", Some(false)),
                ("Ipv6InternetAccessEnabled", Some(false)),
                ("Dns64Enabled", None),
            ],
        },
        ConfigurationCase {
            case: "inbound, nothing but the required members",
            direction: "INBOUND",
            extra: json!({}),
            endpoint_type: DEFAULT_ENDPOINT_TYPE,
            flags: vec![
                ("RniEnhancedMetricsEnabled", Some(false)),
                ("Dns64Enabled", Some(false)),
                ("TargetNameServerMetricsEnabled", None),
                ("Ipv6InternetAccessEnabled", None),
            ],
        },
        ConfigurationCase {
            case: "inbound delegation, nothing but the required members",
            direction: "INBOUND_DELEGATION",
            extra: json!({}),
            endpoint_type: DEFAULT_ENDPOINT_TYPE,
            flags: vec![
                ("RniEnhancedMetricsEnabled", Some(false)),
                ("Dns64Enabled", Some(false)),
                ("TargetNameServerMetricsEnabled", None),
                ("Ipv6InternetAccessEnabled", None),
            ],
        },
        ConfigurationCase {
            case: "outbound, dual-stack asked for",
            direction: "OUTBOUND",
            extra: json!({ "ResolverEndpointType": "DUALSTACK" }),
            endpoint_type: "DUALSTACK",
            flags: vec![
                ("RniEnhancedMetricsEnabled", Some(false)),
                ("TargetNameServerMetricsEnabled", Some(false)),
                ("Ipv6InternetAccessEnabled", Some(false)),
            ],
        },
        ConfigurationCase {
            case: "outbound, every flag of its direction asked for",
            direction: "OUTBOUND",
            extra: json!({
                "ResolverEndpointType": "IPV4",
                "RniEnhancedMetricsEnabled": true,
                "TargetNameServerMetricsEnabled": true,
                "Ipv6InternetAccessEnabled": true,
            }),
            endpoint_type: "IPV4",
            flags: vec![
                ("RniEnhancedMetricsEnabled", Some(true)),
                ("TargetNameServerMetricsEnabled", Some(true)),
                ("Ipv6InternetAccessEnabled", Some(true)),
                ("Dns64Enabled", None),
            ],
        },
        ConfigurationCase {
            case: "inbound, every flag of its direction asked for",
            direction: "INBOUND",
            extra: json!({ "RniEnhancedMetricsEnabled": true, "Dns64Enabled": true }),
            endpoint_type: DEFAULT_ENDPOINT_TYPE,
            flags: vec![
                ("RniEnhancedMetricsEnabled", Some(true)),
                ("Dns64Enabled", Some(true)),
                ("TargetNameServerMetricsEnabled", None),
                ("Ipv6InternetAccessEnabled", None),
            ],
        },
    ];

    for case in &cases {
        // Each row gets its own emulator, so the store holds exactly this row.
        let router = emulator();
        let created = create(&router, "req-config", case.direction, &case.extra).await;
        let id = string_member(&created, "Id");
        assert_configuration(case, &created, "the create");
        assert_states_its_step(case.case, &created);

        let fetched = ok(
            &router,
            "GetResolverEndpoint",
            json!({ "ResolverEndpointId": id }),
        )
        .await;
        assert_configuration(case, endpoint(&fetched), "the read");
        assert_states_its_step(case.case, endpoint(&fetched));

        let listed = ok(&router, "ListResolverEndpoints", json!({})).await;
        let only = listed
            .get("ResolverEndpoints")
            .and_then(Value::as_array)
            .and_then(|page| page.first())
            .unwrap_or_else(|| panic!("case {:?}: the listing reports the endpoint", case.case))
            .clone();
        assert_configuration(case, &only, "the listing");
        assert_states_its_step(case.case, &only);

        let updated = ok(
            &router,
            "UpdateResolverEndpoint",
            json!({ "ResolverEndpointId": id, "Name": "renamed" }),
        )
        .await;
        assert_configuration(case, endpoint(&updated), "the update");
        assert_states_its_step(case.case, endpoint(&updated));

        let deleted = ok(
            &router,
            "DeleteResolverEndpoint",
            json!({ "ResolverEndpointId": id }),
        )
        .await;
        assert_eq!(
            string_member(endpoint(&deleted), "Status"),
            "DELETING",
            "case {:?}: the delete answers with the endpoint on its way out, got {deleted}",
            case.case
        );
        assert_configuration(case, endpoint(&deleted), "the delete");
        assert_states_its_step(case.case, endpoint(&deleted));
    }
}

/// An endpoint with work in flight states that step, and states the settled one
/// once the clock owes the transition: the create's own step, the step an
/// address write puts it in, and the settled step it reaches on its own.
#[tokio::test]
async fn an_endpoint_states_the_step_each_call_leaves_it_in() {
    let router = emulator();
    let created = create(&router, "req-steps", "OUTBOUND", &json!({})).await;
    let id = string_member(&created, "Id");
    assert_eq!(
        stated_step(&string_member(&created, "StatusMessage")),
        ENDPOINT_STATUS_MESSAGE_CREATING,
        "a just-created endpoint states that Resolver is creating it, got {created}"
    );

    // The settled step is waited for by LOOKING AGAIN until it has landed, never
    // for a span of the clock.
    let settled = wait_for_status(&router, &id, "OPERATIONAL", "after the create").await;
    assert_eq!(
        string_member(endpoint(&settled), "StatusMessage"),
        ENDPOINT_STATUS_MESSAGE_OPERATIONAL,
        "a settled endpoint states that it is operational, got {settled}"
    );

    router.hold_subnets(["subnet-req-steps-new"]);
    let new_ip = router.address_in_subnet("subnet-req-steps-new", 10);
    let added = ok(
        &router,
        "AssociateResolverEndpointIpAddress",
        json!({
            "ResolverEndpointId": id,
            "IpAddress": { "SubnetId": "subnet-req-steps-new", "Ip": new_ip.clone() },
        }),
    )
    .await;
    assert_eq!(
        string_member(endpoint(&added), "Status"),
        "UPDATING",
        "attaching an address moves the endpoint to UPDATING, got {added}"
    );
    assert_eq!(
        string_member(endpoint(&added), "StatusMessage"),
        ENDPOINT_STATUS_MESSAGE_UPDATING,
        "an endpoint with an address write in flight states that step, got {added}"
    );

    let removed = ok(
        &router,
        "DisassociateResolverEndpointIpAddress",
        json!({
            "ResolverEndpointId": id,
            "IpAddress": { "SubnetId": "subnet-req-steps-new", "Ip": new_ip },
        }),
    )
    .await;
    assert_eq!(
        string_member(endpoint(&removed), "StatusMessage"),
        ENDPOINT_STATUS_MESSAGE_UPDATING,
        "an endpoint detaching an address states that step, got {removed}"
    );

    let resettled = wait_for_status(&router, &id, "OPERATIONAL", "after the address writes").await;
    assert_eq!(
        string_member(endpoint(&resettled), "StatusMessage"),
        ENDPOINT_STATUS_MESSAGE_OPERATIONAL,
        "an endpoint whose address writes have settled states that it is operational, \
         got {resettled}"
    );

    // A write that changes no address of the endpoint is not work on its network
    // interfaces, which is what `UPDATING` describes, so it leaves the settled
    // endpoint settled.
    let renamed = ok(
        &router,
        "UpdateResolverEndpoint",
        json!({ "ResolverEndpointId": id, "Name": "renamed" }),
    )
    .await;
    assert_eq!(
        string_member(endpoint(&renamed), "Status"),
        "OPERATIONAL",
        "a rename must not drive a settled endpoint out of OPERATIONAL, got {renamed}"
    );
    assert_eq!(
        string_member(endpoint(&renamed), "StatusMessage"),
        ENDPOINT_STATUS_MESSAGE_OPERATIONAL,
        "a renamed endpoint still states that it is operational, got {renamed}"
    );
}

/// Read the endpoint until it reports `expected` as its `Status`.
async fn wait_for_status(router: &Emulator, id: &str, expected: &str, case: &str) -> Value {
    let deadline = Instant::now() + SETTLE_DEADLINE;
    loop {
        let fetched = ok(
            router,
            "GetResolverEndpoint",
            json!({ "ResolverEndpointId": id }),
        )
        .await;
        if string_member(endpoint(&fetched), "Status") == expected {
            return fetched;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: the endpoint must reach {expected}, got {fetched}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// An inbound endpoint is not swapped off the one protocol its traffic relies
/// on in a single step: the new protocol has to stand beside the old one first.
///
/// Documented on `Protocols`: "You can't change the protocol of an inbound
/// endpoint directly from only Do53 to only DoH, or DoH-FIPS. This is to prevent
/// a sudden disruption to incoming traffic that relies on Do53." The table spans
/// both protocols the swap could name, the two-step change the service does
/// serve, and the outbound endpoint the rule is not about.
#[tokio::test]
async fn an_inbound_endpoint_is_not_swapped_off_its_only_protocol_in_one_step() {
    // Each row: the direction of the endpoint, the protocols the update names,
    // and the protocols the endpoint must answer on afterwards — the ones it
    // was asked for when the change is served, and `Do53` alone when it is
    // refused.
    let cases: Vec<(&str, &str, Value, Option<Value>)> = vec![
        (
            "inbound, Do53 swapped for DoH",
            "INBOUND",
            json!(["DoH"]),
            None,
        ),
        (
            "inbound, Do53 swapped for DoH-FIPS",
            "INBOUND",
            json!(["DoH-FIPS"]),
            None,
        ),
        (
            "inbound, DoH added beside Do53",
            "INBOUND",
            json!(["Do53", "DoH"]),
            Some(json!(["Do53", "DoH"])),
        ),
        (
            "outbound, Do53 swapped for DoH",
            "OUTBOUND",
            json!(["DoH"]),
            Some(json!(["DoH"])),
        ),
    ];

    for (case, direction, protocols, served) in cases {
        let router = emulator();
        let created = create(&router, "req-swap", direction, &json!({})).await;
        let id = string_member(&created, "Id");
        assert_eq!(
            created.get("Protocols"),
            Some(&json!(["Do53"])),
            "case {case:?}: an endpoint created without Protocols answers on Do53, got {created}"
        );

        let (status, parsed) = call(
            &router,
            "UpdateResolverEndpoint",
            json!({ "ResolverEndpointId": id, "Protocols": protocols.clone() }),
        )
        .await;
        let expected = match &served {
            Some(expected) => {
                assert_eq!(
                    status, 200,
                    "case {case:?}: the change must be served, got {status}: {parsed}"
                );
                expected.clone()
            }
            None => {
                assert_eq!(
                    status, 400,
                    "case {case:?}: the swap must be refused, got {status}: {parsed}"
                );
                assert!(
                    error_type(&parsed).contains("InvalidRequestException"),
                    "case {case:?}: the refusal must be the modelled InvalidRequestException, \
                     got {parsed}"
                );
                // The fault states both protocols, in the lower case Resolver
                // writes one in there, under its own service error code.
                let to = protocols[0]
                    .as_str()
                    .expect("the row names one protocol")
                    .to_lowercase();
                assert_eq!(
                    string_member(&parsed, "Message"),
                    format!(
                        "[{RSLVR_CODE_ENDPOINT_PROTOCOL_SWAP}] Cannot swap from \"do53\" to \
                         \"{to}\", as it might impact existing \"do53\" traffic. Must add \
                         \"{to}\" protocol first and then remove \"do53\"."
                    ),
                    "case {case:?}: unexpected message, got {parsed}"
                );
                json!(["Do53"])
            }
        };

        let fetched = ok(
            &router,
            "GetResolverEndpoint",
            json!({ "ResolverEndpointId": id }),
        )
        .await;
        assert_eq!(
            endpoint(&fetched).get("Protocols"),
            Some(&expected),
            "case {case:?}: the endpoint must answer on the protocols the service accepted, \
             got {fetched}"
        );
    }
}

/// An endpoint reports the IP address type the SERVICE granted it: a migration
/// to a type a subnet the endpoint answers in cannot give its interface an
/// address of is refused, and the endpoint goes on reporting — and being read
/// back with — the type it had.
///
/// `ResolverEndpointType` "is applied to all IP addresses", so a type that needs
/// an IPv6 address needs one in every subnet the endpoint answers in. The table
/// spans a placement where no subnet spans IPv6, one where only some do, and one
/// where every subnet does.
#[tokio::test]
async fn an_endpoint_is_migrated_only_to_a_type_every_subnet_it_answers_in_supports() {
    // Each row: how many of the endpoint's two subnets span IPv6, and whether
    // the migration to DUALSTACK is served.
    let cases: [(&str, usize, bool); 3] = [
        ("no subnet spans IPv6", 0, false),
        ("one of the two subnets spans IPv6", 1, false),
        ("both subnets span IPv6", 2, true),
    ];

    for (case, with_ipv6, served) in cases {
        let router = emulator();
        let created = create(&router, "req-support", "OUTBOUND", &json!({})).await;
        let id = string_member(&created, "Id");
        let subnets: Vec<String> = (0..2)
            .map(|index| format!("subnet-req-support-{index}"))
            .collect();
        for subnet in subnets.iter().take(with_ipv6) {
            router.hold_subnet_ipv6_block(subnet, "2001:db8:1234:5678::/64");
        }

        let (status, parsed) = call(
            &router,
            "UpdateResolverEndpoint",
            json!({ "ResolverEndpointId": id, "ResolverEndpointType": "DUALSTACK" }),
        )
        .await;
        let expected_type = if served {
            assert_eq!(
                status, 200,
                "case {case:?}: a placement that supports the type must be migrated, \
                 got {status}: {parsed}"
            );
            "DUALSTACK"
        } else {
            assert_eq!(
                status, 400,
                "case {case:?}: the migration must be refused, got {status}: {parsed}"
            );
            assert!(
                error_type(&parsed).contains("InvalidRequestException"),
                "case {case:?}: the refusal must be the modelled InvalidRequestException, \
                 got {parsed}"
            );
            // The fault names the endpoint's subnets, split into the ones that
            // support the type and the ones that do not, under its own Resolver
            // service error code.
            let (supported, unsupported) = subnets.split_at(with_ipv6);
            assert_eq!(
                string_member(&parsed, "Message"),
                format!(
                    "[{RSLVR_CODE_ENDPOINT_TYPE_SUBNET_SUPPORT}] The subnet, \"[{}], [{}]\" \
                     does not support \"DUALSTACK\" resolver endpoint type.",
                    supported.join(", "),
                    unsupported.join(", ")
                ),
                "case {case:?}: unexpected message, got {parsed}"
            );
            DEFAULT_ENDPOINT_TYPE
        };

        let fetched = ok(
            &router,
            "GetResolverEndpoint",
            json!({ "ResolverEndpointId": id }),
        )
        .await;
        assert_eq!(
            string_member(endpoint(&fetched), "ResolverEndpointType"),
            expected_type,
            "case {case:?}: the endpoint must report the type the service granted it, \
             got {fetched}"
        );
    }
}

/// No one endpoint answers DNS queries on both DoH and DoH-FIPS: a request that
/// asks for both is refused, by the create and by the update alike, and nothing
/// is written.
///
/// `Protocols`' documented catalog pairs `Do53` with one of the two — "Do53 and
/// DoH in combination. Do53 and DoH-FIPS in combination. Do53 alone. DoH alone.
/// DoH-FIPS alone. None, which is treated as Do53" — and never one with the
/// other. The table spans that catalog: a combination of each size, each
/// protocol on its own (`DoH-FIPS` included, which the issue did not cite), both
/// orders the refused pair can be written in, and the absent list.
#[tokio::test]
async fn an_endpoint_never_answers_on_both_doh_and_doh_fips() {
    let cases: Vec<(&str, Option<Value>, bool)> = vec![
        ("no Protocols at all", None, true),
        ("Do53 alone", Some(json!(["Do53"])), true),
        ("DoH alone", Some(json!(["DoH"])), true),
        ("DoH-FIPS alone", Some(json!(["DoH-FIPS"])), true),
        (
            "Do53 and DoH in combination",
            Some(json!(["Do53", "DoH"])),
            true,
        ),
        (
            "Do53 and DoH-FIPS in combination",
            Some(json!(["Do53", "DoH-FIPS"])),
            true,
        ),
        (
            "DoH-FIPS and DoH together",
            Some(json!(["DoH-FIPS", "DoH"])),
            false,
        ),
        (
            "the same pair the other way round",
            Some(json!(["DoH", "DoH-FIPS"])),
            false,
        ),
    ];

    for (case, protocols, accepted) in cases {
        let router = emulator();

        // The create: the pair is refused with the modelled error, and no
        // endpoint is stored for it.
        let subnets: Vec<String> = (0..2).map(|index| format!("subnet-proto-{index}")).collect();
        router.hold_subnets(subnets.clone());
        let mut body = json!({
            "CreatorRequestId": "req-protocols",
            "Direction": "INBOUND",
            "SecurityGroupIds": ["sg-00000000000000001"],
            "IpAddresses": subnets
                .iter()
                .map(|subnet| json!({ "SubnetId": subnet }))
                .collect::<Vec<Value>>(),
        });
        if let Some(protocols) = &protocols {
            body["Protocols"] = protocols.clone();
        }
        let (status, parsed) = call(&router, "CreateResolverEndpoint", body).await;
        if accepted {
            assert_eq!(
                status, 200,
                "case {case:?}: a supported combination must be served, got {status}: {parsed}"
            );
            assert_eq!(
                endpoint(&parsed).get("Protocols"),
                Some(&protocols.unwrap_or_else(|| json!(["Do53"]))),
                "case {case:?}: the endpoint must answer on the protocols it was given, \
                 or Do53 when it was given none, got {parsed}"
            );
            continue;
        }
        assert_eq!(
            status, 400,
            "case {case:?}: the pair must be refused, got {status}: {parsed}"
        );
        assert!(
            error_type(&parsed).contains("InvalidParameterException"),
            "case {case:?}: the refusal must be the modelled InvalidParameterException, \
             got {parsed}"
        );
        // The fault is stated under its own Resolver service error code, which
        // is what tells it apart from the other faults of this operation.
        assert_eq!(
            string_member(&parsed, "Message"),
            format!(
                "[{RSLVR_CODE_ENDPOINT_PROTOCOLS_DOH_AND_DOH_FIPS}] Resolver Endpoint cannot \
                 have both DoH and DoH FIPS protocols."
            ),
            "case {case:?}: unexpected message, got {parsed}"
        );
        let listed = ok(&router, "ListResolverEndpoints", json!({})).await;
        assert_eq!(
            listed
                .get("ResolverEndpoints")
                .and_then(Value::as_array)
                .map_or(0, Vec::len),
            0,
            "case {case:?}: a refused create must store no endpoint, got {listed}"
        );

        // And the update: an endpoint already standing on a combination the
        // service serves is not moved onto the pair either.
        let created = create(&router, "req-protocol-update", "INBOUND", &json!({})).await;
        let id = string_member(&created, "Id");
        let before = created.get("Protocols").cloned();
        let (status, parsed) = call(
            &router,
            "UpdateResolverEndpoint",
            json!({
                "ResolverEndpointId": id,
                "Protocols": protocols.clone().expect("a refused row names the pair"),
            }),
        )
        .await;
        assert_eq!(
            status, 400,
            "case {case:?}: the update must refuse the pair too, got {status}: {parsed}"
        );
        let fetched = ok(
            &router,
            "GetResolverEndpoint",
            json!({ "ResolverEndpointId": id }),
        )
        .await;
        assert_eq!(
            endpoint(&fetched).get("Protocols"),
            before.as_ref(),
            "case {case:?}: a refused update must leave the stored protocols alone, got {fetched}"
        );
    }
}
