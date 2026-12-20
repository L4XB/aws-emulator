// SPDX-License-Identifier: CC0-1.0

//! The security policy a Classic listener is CREATED with.
//!
//! RULE: a listener that terminates TLS negotiates a protocol version and a cipher suite
//! with each client, and which ones it offers is a policy — so a listener created on a
//! TLS-terminating protocol (`HTTPS`, `SSL`) is given the current default predefined
//! security policy, which `DescribeLoadBalancers` reports under that listener's
//! `PolicyNames` and `DescribeLoadBalancerPolicies` describes as a policy of that load
//! balancer, of the SSL negotiation policy type and carrying the whole attribute set that
//! type publishes. A listener that terminates no TLS (`HTTP`, `TCP`) negotiates nothing and
//! is created carrying no policy at all.
//!
//! Neither listener-creating operation takes a policy member — `Listener` carries only its
//! protocols, its ports and its `SSLCertificateId` — so "created without naming a policy" is
//! every create, which is why the policy follows from the PROTOCOL alone.
//!
//! The rows differ along what the rule generalises over: the listener's protocol, across
//! both transport families and both ways a listener is created (with the load balancer, and
//! added to one afterwards). A policy a caller then enables REPLACES the set, which is the
//! last case: the default is what a listener is created with, not something re-applied to a
//! listener a caller has configured.

use smithy_server_runtime::MultiServiceRouter;

use super::wire::{call, kid, kid_text, member_texts, members, param, parse, Wire};

/// The Region every request below is signed for.
const REGION: &str = "us-east-1";

/// The current default predefined security policy, from the table of predefined SSL
/// security policies the Classic Load Balancer documentation publishes: the configuration
/// that table marks as the default.
const DEFAULT_SECURITY_POLICY: &str = "ELBSecurityPolicy-2016-08";

/// The policy type an SSL negotiation configuration is of, as
/// `DescribeLoadBalancerPolicyTypes` reports it.
const SSL_NEGOTIATION_POLICY_TYPE: &str = "SSLNegotiationPolicyType";

/// The attribute a policy created from a predefined security policy is described by, naming
/// the predefined policy it was created from — the one
/// `CreateLoadBalancerPolicy` takes to create such a policy.
const REFERENCE_SECURITY_POLICY_ATTRIBUTE: &str = "Reference-Security-Policy";

/// A certificate ARN a TLS-terminating listener is created with: a server certificate
/// uploaded to IAM, whose own service holds it.
const SERVER_CERTIFICATE: &str = "arn:aws:iam::000000000000:server-certificate/listener";

/// One row: a listener's front-end protocol and the policies a describe must then report for
/// it.
struct Row {
    case: &'static str,
    protocol: &'static str,
    instance_protocol: &'static str,
    /// `true` where the protocol terminates a TLS connection, so the listener negotiates
    /// one.
    terminates_tls: bool,
}

/// Every protocol `Listener$Protocol` documents, in both transport families.
const ROWS: &[Row] = &[
    Row {
        case: "an HTTPS listener",
        protocol: "HTTPS",
        instance_protocol: "HTTP",
        terminates_tls: true,
    },
    Row {
        case: "an SSL listener",
        protocol: "SSL",
        instance_protocol: "TCP",
        terminates_tls: true,
    },
    Row {
        case: "an HTTP listener",
        protocol: "HTTP",
        instance_protocol: "HTTP",
        terminates_tls: false,
    },
    Row {
        case: "a TCP listener",
        protocol: "TCP",
        instance_protocol: "TCP",
        terminates_tls: false,
    },
];

impl Row {
    /// The `PolicyNames` a describe must report for a listener of this row.
    fn expected_policies(&self) -> Vec<String> {
        match self.terminates_tls {
            true => vec![DEFAULT_SECURITY_POLICY.to_string()],
            false => Vec::new(),
        }
    }

    /// The create parameters of one listener of this row at `port`, numbered `slot` in the
    /// request's list.
    fn listener_params(&self, slot: usize, port: i32) -> Vec<(String, String)> {
        let mut params = vec![
            param(&format!("Listeners.member.{slot}.Protocol"), self.protocol),
            param(
                &format!("Listeners.member.{slot}.LoadBalancerPort"),
                &port.to_string(),
            ),
            param(
                &format!("Listeners.member.{slot}.InstanceProtocol"),
                self.instance_protocol,
            ),
            param(&format!("Listeners.member.{slot}.InstancePort"), "8080"),
        ];
        if self.terminates_tls {
            params.push(param(
                &format!("Listeners.member.{slot}.SSLCertificateId"),
                SERVER_CERTIFICATE,
            ));
        }
        params
    }
}

/// The `PolicyNames` `DescribeLoadBalancers` reports for the listener at `port`.
async fn described_listener_policies(
    router: &MultiServiceRouter,
    case: &str,
    load_balancer_name: &str,
    port: i32,
) -> Vec<String> {
    let described = call(
        router,
        REGION,
        "DescribeLoadBalancers",
        &[param("LoadBalancerNames.member.1", load_balancer_name)],
    )
    .await;
    let doc = parse(&described.body);
    let result = described.result(&doc);
    let description = *members(result, "LoadBalancerDescriptions")
        .first()
        .unwrap_or_else(|| panic!("case {case:?}: no load balancer in {}", described.body));
    let wrapper = members(description, "ListenerDescriptions")
        .into_iter()
        .find(|member| {
            kid(member, "Listener")
                .and_then(|listener| kid_text(listener, "LoadBalancerPort"))
                .is_some_and(|reported| reported == port.to_string())
        })
        .unwrap_or_else(|| {
            panic!(
                "case {case:?}: no listener at port {port} in {}",
                described.body
            )
        });
    member_texts(wrapper, "PolicyNames")
}

/// What `DescribeLoadBalancerPolicies` reports for `load_balancer_name`: each policy's name
/// with its type and the attributes it is described by, keyed by attribute name.
async fn held_policies(
    router: &MultiServiceRouter,
    case: &str,
    load_balancer_name: &str,
) -> Vec<(String, String, std::collections::BTreeMap<String, String>)> {
    let described = call(
        router,
        REGION,
        "DescribeLoadBalancerPolicies",
        &[param("LoadBalancerName", load_balancer_name)],
    )
    .await;
    assert_eq!(
        described.status, 200,
        "case {case:?}: DescribeLoadBalancerPolicies must answer 200, got {}",
        described.body
    );
    let doc = parse(&described.body);
    let result = described.result(&doc);
    members(result, "PolicyDescriptions")
        .into_iter()
        .map(|policy| {
            (
                kid_text(policy, "PolicyName").unwrap_or_default(),
                kid_text(policy, "PolicyTypeName").unwrap_or_default(),
                members(policy, "PolicyAttributeDescriptions")
                    .into_iter()
                    .map(|attribute| {
                        (
                            kid_text(attribute, "AttributeName").unwrap_or_default(),
                            kid_text(attribute, "AttributeValue").unwrap_or_default(),
                        )
                    })
                    .collect(),
            )
        })
        .collect()
}

/// Create the load balancer `name` with one listener of `row` at `port`.
async fn create_load_balancer(
    router: &MultiServiceRouter,
    row: &Row,
    name: &str,
    port: i32,
) -> Wire {
    let mut params = vec![
        param("LoadBalancerName", name),
        param("AvailabilityZones.member.1", &format!("{REGION}a")),
    ];
    params.extend(row.listener_params(1, port));
    call(router, REGION, "CreateLoadBalancer", &params).await
}

/// A listener created with its load balancer carries the policy its protocol negotiates,
/// and the load balancer HOLDS the configuration published under that policy's name.
#[tokio::test]
async fn a_listener_created_with_its_load_balancer_negotiates_the_default_policy() {
    for row in ROWS {
        let router = super::wire::emulator();
        let name = "created-with-the-load-balancer";
        let created = create_load_balancer(&router, row, name, 443).await;
        assert_eq!(
            created.status, 200,
            "case {:?}: CreateLoadBalancer must answer 200, got {}",
            row.case, created.body
        );

        assert_eq!(
            described_listener_policies(&router, row.case, name, 443).await,
            row.expected_policies(),
            "case {:?}: wrong PolicyNames, got {:?}",
            row.case,
            described_listener_policies(&router, row.case, name, 443).await
        );

        // A policy a listener negotiates is a policy OF the load balancer, so the
        // configuration published under that name is one a describe reports whole: of the
        // SSL negotiation policy type, carrying every attribute that type publishes.
        let held = held_policies(&router, row.case, name).await;
        match row.terminates_tls {
            true => {
                let (policy_name, policy_type_name, attributes) = held
                    .first()
                    .unwrap_or_else(|| {
                        panic!("case {:?}: the load balancer must hold the policy its listener negotiates, got {held:?}", row.case)
                    })
                    .clone();
                assert_eq!(
                    (policy_name.as_str(), policy_type_name.as_str()),
                    (DEFAULT_SECURITY_POLICY, SSL_NEGOTIATION_POLICY_TYPE),
                    "case {:?}: wrong held policy, got {held:?}",
                    row.case
                );
                // The description names the predefined security policy the listener
                // negotiates, which is what a caller reads it to learn.
                assert_eq!(
                    attributes
                        .get(REFERENCE_SECURITY_POLICY_ATTRIBUTE)
                        .map(String::as_str),
                    Some(DEFAULT_SECURITY_POLICY),
                    "case {:?}: the description must reference the predefined policy, got \
                     {attributes:?}",
                    row.case
                );
                // Beside it, the configuration that policy publishes: the protocol
                // attributes, the server cipher-order attribute and one per cipher suite,
                // each valued by whether it is enabled.
                assert_eq!(
                    attributes.get("Protocol-TLSv1.2").map(String::as_str),
                    Some("true"),
                    "case {:?}: the published configuration must be described too, got \
                     {attributes:?}",
                    row.case
                );
                assert_eq!(
                    attributes.get("Protocol-SSLv3").map(String::as_str),
                    Some("false"),
                    "case {:?}: an attribute the configuration leaves off is described as \
                     disabled, got {attributes:?}",
                    row.case
                );
                assert_eq!(
                    held.len(),
                    1,
                    "case {:?}: the load balancer must hold only that policy, got {held:?}",
                    row.case
                );
            }
            false => assert!(
                held.is_empty(),
                "case {:?}: a load balancer whose listener negotiates no TLS holds no policy, \
                 got {held:?}",
                row.case
            ),
        }
    }
}

/// A listener ADDED to a load balancer is created the same way: the operation takes no
/// policy member either, so the policy follows from its protocol.
#[tokio::test]
async fn a_listener_added_to_a_load_balancer_negotiates_the_default_policy() {
    for row in ROWS {
        let router = super::wire::emulator();
        let name = "listener-added-afterwards";
        // The load balancer itself is created with a plain HTTP listener, so the only
        // listener under test is the one added below.
        let created = create_load_balancer(&router, &ROWS[2], name, 80).await;
        assert_eq!(
            created.status, 200,
            "case {:?}: CreateLoadBalancer must answer 200, got {}",
            row.case, created.body
        );

        let mut params = vec![param("LoadBalancerName", name)];
        params.extend(row.listener_params(1, 8443));
        let added = call(&router, REGION, "CreateLoadBalancerListeners", &params).await;
        assert_eq!(
            added.status, 200,
            "case {:?}: CreateLoadBalancerListeners must answer 200, got {}",
            row.case, added.body
        );

        assert_eq!(
            described_listener_policies(&router, row.case, name, 8443).await,
            row.expected_policies(),
            "case {:?}: wrong PolicyNames on the added listener, got {:?}",
            row.case,
            described_listener_policies(&router, row.case, name, 8443).await
        );
        // The listener the load balancer was created with negotiates no TLS, so it carries
        // no policy whatever the added one does.
        assert!(
            described_listener_policies(&router, row.case, name, 80)
                .await
                .is_empty(),
            "case {:?}: the HTTP listener must keep its own empty set, got {:?}",
            row.case,
            described_listener_policies(&router, row.case, name, 80).await
        );
    }
}

/// The default is what a listener is CREATED with: a set a caller enables afterwards
/// replaces it, and is not replaced by it.
#[tokio::test]
async fn a_policy_a_caller_enables_replaces_the_default() {
    let router = super::wire::emulator();
    let name = "policies-the-caller-set";
    let created = create_load_balancer(&router, &ROWS[0], name, 443).await;
    assert_eq!(
        created.status, 200,
        "CreateLoadBalancer must answer 200, got {}",
        created.body
    );

    // One policy of the caller's own, enabled on the TLS-terminating listener in place of
    // the default the create gave it.
    let policy = call(
        &router,
        REGION,
        "CreateLoadBalancerPolicy",
        &[
            param("LoadBalancerName", name),
            param("PolicyName", "caller-negotiation"),
            param("PolicyTypeName", SSL_NEGOTIATION_POLICY_TYPE),
        ],
    )
    .await;
    assert_eq!(
        policy.status, 200,
        "CreateLoadBalancerPolicy must answer 200, got {}",
        policy.body
    );
    let enabled = call(
        &router,
        REGION,
        "SetLoadBalancerPoliciesOfListener",
        &[
            param("LoadBalancerName", name),
            param("LoadBalancerPort", "443"),
            param("PolicyNames.member.1", "caller-negotiation"),
        ],
    )
    .await;
    assert_eq!(
        enabled.status, 200,
        "SetLoadBalancerPoliciesOfListener must answer 200, got {}",
        enabled.body
    );
    assert_eq!(
        described_listener_policies(&router, "a set the caller enabled", name, 443).await,
        vec!["caller-negotiation".to_string()],
        "the set the caller enabled must replace the default, got {:?}",
        described_listener_policies(&router, "a set the caller enabled", name, 443).await
    );

    // Adding another listener does not put the default back on a listener a caller has
    // configured: only the listener being created is given one.
    let added = call(
        &router,
        REGION,
        "CreateLoadBalancerListeners",
        &[
            param("LoadBalancerName", name),
            param("Listeners.member.1.Protocol", "HTTPS"),
            param("Listeners.member.1.LoadBalancerPort", "8443"),
            param("Listeners.member.1.InstancePort", "8080"),
            param("Listeners.member.1.SSLCertificateId", SERVER_CERTIFICATE),
        ],
    )
    .await;
    assert_eq!(
        added.status, 200,
        "CreateLoadBalancerListeners must answer 200, got {}",
        added.body
    );
    assert_eq!(
        described_listener_policies(&router, "another listener added", name, 443).await,
        vec!["caller-negotiation".to_string()],
        "the configured listener must keep the caller's set, got {:?}",
        described_listener_policies(&router, "another listener added", name, 443).await
    );
    assert_eq!(
        described_listener_policies(&router, "another listener added", name, 8443).await,
        vec![DEFAULT_SECURITY_POLICY.to_string()],
        "the listener just created must negotiate the default, got {:?}",
        described_listener_policies(&router, "another listener added", name, 8443).await
    );
}
