// SPDX-License-Identifier: CC0-1.0

//! The security policy a TLS-terminating Classic listener negotiates with.
//!
//! A listener that terminates TLS negotiates a protocol version and a cipher suite with each
//! client, and WHICH ones it offers is a policy. The two listener-creating operations take
//! no policy member at all — `Listener` carries only its protocols, its ports and its
//! `SSLCertificateId` — so a listener that terminates TLS is created with the current
//! DEFAULT predefined security policy ([`DEFAULT_SECURITY_POLICY`]), which is what a reader
//! then reports under the listener's `PolicyNames`. A listener that terminates no TLS
//! negotiates nothing and is created with no policy.
//!
//! A policy a listener names is a policy OF the load balancer, which
//! `DescribeLoadBalancerPolicies` describes — so the configuration this service publishes
//! under that name is held in the load balancer's own policy set
//! ([`hold_predefined_listener_policies`]) beside the policies a caller created, under the
//! one name a policy of one load balancer is unique by.
//!
//! Which configuration each predefined name publishes is the catalog's
//! ([`super::predefined_security_policy`]): the policy a listener is given and the sample
//! policy published beside it are the same SSL negotiation configuration, so neither is a
//! second copy of the other.

use super::{
    predefined_security_policy, LoadBalancer, PolicyAttributeEntry, PolicyKind, PolicyRecord,
    SamplePolicy, MAX_POLICIES_PER_LOAD_BALANCER,
};

/// The predefined security policy a TLS-terminating listener is created with: the CURRENT
/// default one.
///
/// Source: the predefined-SSL-security-policy table of the Classic Load Balancer
/// documentation, whose current default configuration this names — the same configuration
/// the catalog publishes as a sample policy ([`super::SAMPLE_POLICIES`]), so the two cannot
/// disagree about what it negotiates.
pub const DEFAULT_SECURITY_POLICY: &str = "ELBSecurityPolicy-2016-08";

/// The listener protocols that TERMINATE a TLS connection, and so negotiate one: the secure
/// member of each of the two transport families [`super::LISTENER_PROTOCOLS`] names.
pub const TLS_TERMINATING_PROTOCOLS: &[&str] = &["HTTPS", "SSL"];

/// The attribute a policy created from a PREDEFINED security policy carries beside the
/// configuration itself: the name of the predefined policy it was created from.
///
/// Source: the attribute `CreateLoadBalancerPolicy` takes to create a policy from a
/// predefined security policy rather than from an explicit protocol and cipher list, which
/// is how the Classic Load Balancer documentation has a listener given one — so a policy
/// that IS a predefined security policy is described carrying it, and a caller reads which
/// published configuration the listener negotiates off that one attribute rather than off
/// the whole cipher list.
pub const REFERENCE_SECURITY_POLICY_ATTRIBUTE: &str = "Reference-Security-Policy";

/// Whether a listener on `protocol` terminates a TLS connection.
pub fn terminates_tls(protocol: &str) -> bool {
    TLS_TERMINATING_PROTOCOLS.contains(&protocol)
}

/// The policies a listener on `protocol` is CREATED with: the current default predefined
/// security policy for one that terminates TLS, and none for one that does not.
pub fn default_listener_policies(protocol: &str) -> Vec<String> {
    match terminates_tls(protocol) {
        true => vec![DEFAULT_SECURITY_POLICY.to_string()],
        false => Vec::new(),
    }
}

/// Hold, in `record`'s own policy set, the configuration this service publishes for every
/// predefined policy its listeners name.
///
/// Called by every operation that creates a listener, so the policy a listener was given is
/// one `DescribeLoadBalancerPolicies` describes for that load balancer rather than a name
/// nothing resolves. A name the load balancer already holds a policy under is left exactly as
/// it is — that policy is the one every reader reports — and a name this service predefines
/// nothing under holds nothing, so only a published configuration is ever written.
///
/// Bounded by the same quota a caller's own policy is ([`MAX_POLICIES_PER_LOAD_BALANCER`]):
/// the policy set of one load balancer is one set, whoever put a policy in it.
pub fn hold_predefined_listener_policies(record: &mut LoadBalancer) {
    let named: ::std::collections::BTreeSet<String> = record
        .listeners
        .iter()
        .flat_map(|listener| listener.policy_names.iter().cloned())
        .filter(|policy_name| !record.policies.contains_key(policy_name))
        .collect();
    for policy_name in named {
        let Some(published) = predefined_security_policy(&policy_name) else {
            continue;
        };
        if record.policies.len() >= MAX_POLICIES_PER_LOAD_BALANCER {
            return;
        }
        record.policies.insert(
            policy_name.clone(),
            PolicyRecord {
                kind: PolicyKind::Other {
                    policy_type_name: published.policy_type_name.to_string(),
                    attributes: predefined_policy_attributes(&policy_name, published),
                },
                name: policy_name,
            },
        );
    }
}

/// How a policy that IS a predefined security policy is described: the name of the
/// predefined policy it was created from ([`REFERENCE_SECURITY_POLICY_ATTRIBUTE`]), then the
/// configuration that policy publishes — every protocol, the server cipher-order attribute
/// and one entry per cipher suite, each valued by whether this configuration enables it.
fn predefined_policy_attributes(
    policy_name: &str,
    published: &SamplePolicy,
) -> Vec<PolicyAttributeEntry> {
    let mut attributes = Vec::with_capacity(published.attribute_entries().len() + 1);
    attributes.push(PolicyAttributeEntry {
        name: REFERENCE_SECURITY_POLICY_ATTRIBUTE.to_string(),
        value: Some(policy_name.to_string()),
    });
    attributes.extend(published.attribute_entries());
    attributes
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A listener is created with a policy exactly when it terminates TLS.
    #[test]
    fn the_default_policy_follows_the_protocol() {
        // Every protocol the model documents for the member, and a value outside the set.
        let rows: &[(&str, bool)] = &[
            ("HTTPS", true),
            ("SSL", true),
            ("HTTP", false),
            ("TCP", false),
            ("", false),
        ];
        for (protocol, terminates) in rows {
            let expected: Vec<String> = match terminates {
                true => vec![DEFAULT_SECURITY_POLICY.to_string()],
                false => Vec::new(),
            };
            assert_eq!(
                default_listener_policies(protocol),
                expected,
                "case {protocol:?}: expected {expected:?}, got {:?}",
                default_listener_policies(protocol)
            );
        }
    }

    /// The default policy name resolves to a published SSL negotiation configuration, so the
    /// policy a listener is given is one a describe can report whole.
    #[test]
    fn the_default_policy_names_a_published_configuration() {
        let published = predefined_security_policy(DEFAULT_SECURITY_POLICY).unwrap_or_else(|| {
            panic!("case {DEFAULT_SECURITY_POLICY}: expected a published configuration")
        });
        assert_eq!(
            published.policy_type_name,
            super::super::SSL_NEGOTIATION_POLICY_TYPE,
            "case {DEFAULT_SECURITY_POLICY}: expected an SSL negotiation policy, got {}",
            published.policy_type_name
        );
        let described = predefined_policy_attributes(DEFAULT_SECURITY_POLICY, published);
        assert_eq!(
            described.len(),
            super::super::ssl_negotiation_attribute_names().count() + 1,
            "case {DEFAULT_SECURITY_POLICY}: expected the whole attribute set and the \
             reference, got {}",
            described.len()
        );
        assert_eq!(
            described.first().map(|attribute| (
                attribute.name.as_str(),
                attribute.value.as_deref().unwrap_or_default()
            )),
            Some((
                REFERENCE_SECURITY_POLICY_ATTRIBUTE,
                DEFAULT_SECURITY_POLICY
            )),
            "case {DEFAULT_SECURITY_POLICY}: the description must name the predefined policy \
             it was created from, got {:?}",
            described.first()
        );
    }
}
