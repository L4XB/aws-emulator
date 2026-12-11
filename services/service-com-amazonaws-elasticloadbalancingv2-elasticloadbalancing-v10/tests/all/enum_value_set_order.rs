// SPDX-License-Identifier: CC0-1.0

//! The ORDER this service lists an enum's value set in when it refuses a value outside it
//! — over the wire, through the router.
//!
//! The rule: a constraint clause about an enum member states which values the enum admits
//! (`Member must satisfy enum value set: [<values>]`), and the ORDER those values are
//! listed in is the SERVICE's rather than the model's — it is neither the model's
//! declaration order nor a sort of them, so it cannot be derived from the model. An enum
//! this service publishes an order for is stated in that order whichever member, operation
//! or value tripped the constraint; every other part of the refusal — the status, the
//! `ValidationError` code, the envelope, the member path and the echoed value — stays
//! exactly as the boundary validator states it.
//!
//! The rows differ along what the rule generalises over: the rejected value (several
//! spellings outside the set, including one that differs only in case), the operation that
//! carried it, and the enum (one this service publishes an order for, and one it does not,
//! which keeps the order the model declares).

use crate::listener_rules::{create_listener, create_load_balancer};
use crate::provisioning_loop::{action, call, create_http_target_group, emulator, p};
use crate::target_group_attributes_and_modification::unescaped;
use smithy_server_runtime::MultiServiceRouter;

/// The awsQuery error code every refusal below carries.
const VALIDATION_ERROR: &str = "ValidationError";

/// The value set `TargetTypeEnum` is published with, in the order this service lists it.
///
/// The model declares the same four values in another order
/// (`smithy_query(query="shape",shape="TargetTypeEnum")` lists `instance`, `ip`, `lambda`,
/// `alb`), so a clause rendered from the model alone would read differently.
const TARGET_TYPE_SET: &str = "[lambda, ip, instance, alb]";

/// The clause one rejected enum value earns, in the envelope AWS states a single
/// constraint violation in.
fn expected(value: &str, path: &str, set: &str) -> String {
    format!(
        "1 validation error detected: Value '{value}' at '{path}' failed to satisfy constraint: \
         Member must satisfy enum value set: {set}"
    )
}

#[tokio::test]
async fn the_target_type_value_set_is_stated_in_the_order_this_service_publishes() {
    let (router, _engine) = emulator();

    // (case, the rejected TargetType)
    //
    // Every row is outside the enum: a value differing only in case, one differing in
    // case for another member of the set, a plausible synonym, and a value from another
    // API. What they share is the clause they earn, which states the whole value set.
    let rows: [(&str, &str); 5] = [
        ("the set's own value in upper case", "IP"),
        ("another of the set's values in upper case", "INSTANCE"),
        ("a value in mixed case", "Lambda"),
        ("a plausible synonym", "ec2"),
        ("a value of another API", "ip_address"),
    ];

    for (case, target_type) in rows {
        let mut form = action("CreateTargetGroup");
        form.push(p("Name", "enum-order-tg"));
        form.push(p("Protocol", "HTTP"));
        form.push(p("Port", "80"));
        form.push(p("VpcId", "vpc-12345678"));
        form.push(p("TargetType", target_type));
        let reply = call(&router, &form).await;
        let stated = reply.text("Message").map(|text| unescaped(&text));
        let want = expected(target_type, "targetType", TARGET_TYPE_SET);
        assert_eq!(
            (reply.status, reply.error_code(), stated.clone()),
            (400, VALIDATION_ERROR.to_string(), Some(want.clone())),
            "case {case:?}: expected 400 {VALIDATION_ERROR} {want:?}, got {} body {}",
            reply.status,
            reply.body
        );
    }

    // And the refused create wrote nothing: the target group is not there to be read.
    let mut form = action("DescribeTargetGroups");
    form.push(p("Names.member.1", "enum-order-tg"));
    let after = call(&router, &form).await;
    assert_eq!(
        (after.status, after.error_code().as_str()),
        (400, "TargetGroupNotFound"),
        "case after the refusals: nothing may have been created, got {} body {}",
        after.status,
        after.body
    );
}

#[tokio::test]
async fn an_enum_this_service_publishes_no_order_for_keeps_the_models_order() {
    let (router, _engine) = emulator();

    // `LoadBalancerSchemeEnum`'s values, in the order the model declares them
    // (`smithy_query(query="shape",shape="LoadBalancerSchemeEnum")`): this service
    // publishes no other order for them, so the clause states the one the emulator has a
    // source for.
    let mut form = action("CreateLoadBalancer");
    form.push(p("Name", "enum-order-lb"));
    form.push(p("Subnets.member.1", "subnet-11111111"));
    form.push(p("Subnets.member.2", "subnet-22222222"));
    form.push(p("Scheme", "INTERNAL"));
    let reply = call(&router, &form).await;
    let stated = reply.text("Message").map(|text| unescaped(&text));
    assert_eq!(
        (reply.status, reply.error_code().as_str()),
        (400, VALIDATION_ERROR),
        "case an unpublished enum: expected 400 {VALIDATION_ERROR}, got {} body {}",
        reply.status,
        reply.body
    );
    let stated = stated.unwrap_or_else(|| panic!("case an unpublished enum: no message in {}", reply.body));
    assert!(
        stated.starts_with(
            "1 validation error detected: Value 'INTERNAL' at 'scheme' failed to satisfy \
             constraint: Member must satisfy enum value set: ["
        ),
        "case an unpublished enum: expected the boundary validator's own clause, got {stated:?}"
    );
    assert!(
        stated.contains("internet-facing") && stated.contains("internal"),
        "case an unpublished enum: expected the model's values in the clause, got {stated:?}"
    );
}

/// The value set `LoadBalancerTypeEnum` is published with, in the order this service lists
/// it.
///
/// The model declares the same three values in another order
/// (`smithy_query(query="shape",shape="LoadBalancerTypeEnum")` lists `application`,
/// `network`, `gateway`), so a clause rendered from the model alone would read differently.
const LOAD_BALANCER_TYPE_SET: &str = "[gateway, network, application]";

/// The value set `ProtocolEnum` is published with, in the order this service lists it.
///
/// The model declares the same nine values in another order
/// (`smithy_query(query="shape",shape="ProtocolEnum")` lists `HTTP`, `HTTPS`, `TCP`, `TLS`,
/// `UDP`, `TCP_UDP`, `GENEVE`, `QUIC`, `TCP_QUIC`), and the published order is neither that
/// one nor a sort of it.
const PROTOCOL_SET: &str = "[UDP, TCP, TCP_UDP, GENEVE, HTTP, HTTPS, TLS, TCP_QUIC, QUIC]";

/// Send `form` and assert it is refused with the ONE clause that echoes `value` at `path`
/// and states `set`.
async fn refused_stating(
    router: &MultiServiceRouter,
    case: &str,
    form: &[(String, String)],
    value: &str,
    path: &str,
    set: &str,
) {
    let reply = call(router, form).await;
    let stated = reply.text("Message").map(|text| unescaped(&text));
    let want = expected(value, path, set);
    assert_eq!(
        (reply.status, reply.error_code(), stated),
        (400, VALIDATION_ERROR.to_string(), Some(want.clone())),
        "case {case:?}: expected 400 {VALIDATION_ERROR} {want:?}, got {} body {}",
        reply.status,
        reply.body
    );
}

#[tokio::test]
async fn the_load_balancer_type_value_set_is_stated_in_the_order_this_service_publishes() {
    let (router, _engine) = emulator();

    // (case, the operation, the member carrying the value, the member path the clause names
    // it by, the rejected load-balancer type)
    //
    // The rows cross what the rule generalises over: the operation and the member that
    // carried the value (a filter on a read, and a create's own member), and the form of the
    // value outside the set (a family of another generation, one of the set in another case,
    // a plausible synonym, and the empty string).
    let rows: [(&str, &str, &str, &str, &str); 6] = [
        (
            "a family of another generation on a read's filter",
            "DescribeSSLPolicies",
            "LoadBalancerType",
            "loadBalancerType",
            "classic",
        ),
        (
            "a family of the set in upper case",
            "DescribeSSLPolicies",
            "LoadBalancerType",
            "loadBalancerType",
            "APPLICATION",
        ),
        (
            "a plausible synonym of a family",
            "DescribeSSLPolicies",
            "LoadBalancerType",
            "loadBalancerType",
            "alb",
        ),
        (
            "an empty family",
            "DescribeSSLPolicies",
            "LoadBalancerType",
            "loadBalancerType",
            "",
        ),
        (
            "a family of another generation on the create",
            "CreateLoadBalancer",
            "Type",
            "type",
            "classic",
        ),
        (
            "a family of the set in mixed case on the create",
            "CreateLoadBalancer",
            "Type",
            "type",
            "Network",
        ),
    ];

    for (case, operation, member, path, value) in rows {
        let mut form = action(operation);
        if operation == "CreateLoadBalancer" {
            form.push(p("Name", "enum-order-type-lb"));
            form.push(p("Subnets.member.1", "subnet-11111111"));
            form.push(p("Subnets.member.2", "subnet-22222222"));
        }
        form.push(p(member, value));
        refused_stating(&router, case, &form, value, path, LOAD_BALANCER_TYPE_SET).await;
    }

    // Every value INSIDE the set is still served: the filter is honoured rather than
    // refused, which is what says the clause above is about the value, not the member.
    for family in ["application", "network", "gateway"] {
        let mut form = action("DescribeSSLPolicies");
        form.push(p("LoadBalancerType", family));
        let reply = call(&router, &form).await;
        assert_eq!(
            reply.status, 200,
            "case the family {family:?} inside the set: expected 200, got {} body {}",
            reply.status, reply.body
        );
    }
}

#[tokio::test]
async fn the_protocol_value_set_is_stated_in_the_order_this_service_publishes() {
    let (router, _engine) = emulator();
    let lb = create_load_balancer(&router, "enum-order-proto-lb").await;
    let tg = create_http_target_group(&router, "enum-order-proto-tg").await;
    let listener = create_listener(&router, &lb, &tg, 80).await;

    // (case, the operation, the member carrying the value, the member path the clause names
    // it by, the rejected protocol)
    //
    // The rows cross the operation and the member (a listener's own protocol on the modify
    // and on the create, a target group's, and the health check's on both target-group
    // operations) with the form of the value outside the set (a transport the API does not
    // carry, one of the set in another case, a value of another API, and one spelled with a
    // hyphen).
    let rows: [(&str, &str, &str, &str, &str); 6] = [
        (
            "a transport outside the set on the listener modify",
            "ModifyListener",
            "Protocol",
            "protocol",
            "SCTP",
        ),
        (
            "a protocol of the set in lower case on the listener modify",
            "ModifyListener",
            "Protocol",
            "protocol",
            "tcp_udp",
        ),
        (
            "a protocol of another API on the listener create",
            "CreateListener",
            "Protocol",
            "protocol",
            "HTTP2",
        ),
        (
            "a protocol spelled with a hyphen on the target-group create",
            "CreateTargetGroup",
            "Protocol",
            "protocol",
            "TCP-UDP",
        ),
        (
            "a probe protocol outside the set on the target-group create",
            "CreateTargetGroup",
            "HealthCheckProtocol",
            "healthCheckProtocol",
            "ICMP",
        ),
        (
            "a probe protocol outside the set on the target-group modify",
            "ModifyTargetGroup",
            "HealthCheckProtocol",
            "healthCheckProtocol",
            "PING",
        ),
    ];

    for (case, operation, member, path, value) in rows {
        let mut form = action(operation);
        match operation {
            "ModifyListener" => form.push(p("ListenerArn", &listener)),
            "CreateListener" => {
                form.push(p("LoadBalancerArn", &lb));
                form.push(p("Port", "8080"));
                form.push(p("DefaultActions.member.1.Type", "forward"));
                form.push(p("DefaultActions.member.1.TargetGroupArn", &tg));
            }
            "CreateTargetGroup" => {
                form.push(p("Name", "enum-order-proto-new"));
                form.push(p("Port", "80"));
                form.push(p("VpcId", "vpc-12345678"));
                if member != "Protocol" {
                    form.push(p("Protocol", "HTTP"));
                }
            }
            "ModifyTargetGroup" => form.push(p("TargetGroupArn", &tg)),
            other => panic!("case {case:?}: no form is written for {other:?}"),
        }
        form.push(p(member, value));
        refused_stating(&router, case, &form, value, path, PROTOCOL_SET).await;
    }

    // And the refused requests wrote nothing: the listener still speaks the protocol it was
    // created with.
    let mut form = action("DescribeListeners");
    form.push(p("ListenerArns.member.1", &listener));
    let after = call(&router, &form).await;
    assert_eq!(
        (after.status, after.text("Protocol")),
        (200, Some("HTTP".to_string())),
        "case after the refusals: the listener must keep the protocol it was created with, \
         got {} body {}",
        after.status,
        after.body
    );
}
