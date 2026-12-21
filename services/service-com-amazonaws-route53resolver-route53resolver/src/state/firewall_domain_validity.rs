// SPDX-License-Identifier: CC0-1.0

//! What a DNS Firewall domain list admits as an ENTRY, beyond the form of a
//! domain specification: the length a specification may have and still name a
//! domain once it is rooted, which operation may name a wildcard, and the coded
//! bodies each refusal carries.
//!
//! The form itself is [`firewall_domain_is_wellformed`], which reads the
//! characters and labels `UpdateFirewallDomains$Domains`' doc states. What lives
//! here is what the service requires of a specification BESIDE its form, so the
//! write paths that put domains on a list — the update and the import — decide a
//! domain the same way.

use super::*;

/// The Route 53 Resolver service error code for a request carrying a domain that
/// is not a valid domain.
///
/// Carried for the same reason as [`RSLVR_CODE_INVALID_DOMAIN_FILE_URL`]: the
/// HTTP status (400) and the exception shape name together do not say which
/// Resolver fault occurred, and the model states no message text.
pub const RSLVR_CODE_FIREWALL_DOMAINS_NOT_VALID: &str = "RSLVR-02020";

/// The Route 53 Resolver service error code for a `DENY` that named a wildcard.
pub const RSLVR_CODE_AUTO_ALLOWLIST_DENY_WILDCARD: &str = "RSLVR-02404";

/// The most characters a FULLY QUALIFIED domain name may hold, the root label it
/// ends in included.
///
/// A domain list holds every entry rooted ([`firewall_domain_canonical`]), so
/// what a specification has to satisfy is this bound once the root label is
/// added to it — which is one character more than the specification itself
/// carries. `FirewallDomainName`'s modelled length (1..255) bounds the
/// SUBMITTED value and so leaves room for a specification that no longer names a
/// domain once it is rooted; such a value passes the boundary validator and is
/// refused here instead ([`firewall_domain_names_a_domain`]).
pub const MAX_ROOTED_FIREWALL_DOMAIN_CHARS: usize = 255;

/// Whether `domain` names a domain a DNS Firewall list can hold: a well-formed
/// specification ([`firewall_domain_is_wellformed`]) that is still within the
/// length of a fully qualified name once it is rooted
/// ([`MAX_ROOTED_FIREWALL_DOMAIN_CHARS`]).
///
/// Both halves are about the VALUE and not about the operation that carried it,
/// so every path that writes a domain onto a list asks this one question of it.
pub fn firewall_domain_names_a_domain(domain: &str) -> bool {
    firewall_domain_is_wellformed(domain)
        && firewall_domain_canonical(domain).len() <= MAX_ROOTED_FIREWALL_DOMAIN_CHARS
}

/// The `ValidationException` a request naming a domain the service does not
/// admit is refused with, naming `domain` as the example.
///
/// The service reports ONE fault for every way a value fails to name a domain —
/// the characters and labels of the specification, and the length of the name it
/// would become — so this is one body with one variable part: the offending
/// value, stated as the EXAMPLE and rooted the way a list would have held it
/// ([`firewall_domain_canonical`] without the case folding, which is a property
/// of the stored entry rather than of the value the request wrote).
///
/// The sentence the service closes with carries a trailing space before the
/// trace clause of the request ([`traced_message`]), as
/// [`firewall_rule_group_has_rule`]'s carries one between its two sentences; the
/// space belongs to the body the service writes, so it is written here and not
/// in the formatter.
pub fn firewall_domains_not_valid(domain: &str, trace_root: &str) -> ValidationException {
    let stated = rslvr_message_sentences(
        RSLVR_CODE_FIREWALL_DOMAINS_NOT_VALID,
        &[
            "The request contains domains that aren’t valid",
            &format!("Example: \"{}\"", canonical_domain_name(domain)),
            "Correct the domains and try again",
        ],
    );
    ValidationException {
        message: Some(traced_message(format!("{stated} "), trace_root)),
    }
}

/// Whether `domain` is a WILDCARD specification: one that stands for every name
/// under it rather than for a name of its own.
///
/// The form is the optional starting asterisk
/// `UpdateFirewallDomains$Domains`' doc admits, so a specification is a wildcard
/// exactly when it starts with one.
pub fn firewall_domain_is_wildcard(domain: &str) -> bool {
    domain.starts_with('*')
}

/// The `ValidationException` a `DENY` naming a wildcard is refused with.
///
/// `UpdateFirewallDomains$Operation`'s doc states the rule for that operation:
/// "DENY — For an AutoAllowlist rule's managed domain list only, mark the
/// specified observed domains as denied … Specify fully qualified domain names.
/// Wildcards aren't accepted." A denial is about the domains the rule OBSERVED,
/// each of which is a name a VPC resolved, so there is nothing for a wildcard to
/// name. The sentence states that fault behind the service's own code for it and
/// names the offending value from the request, and closes with the trace clause
/// of the request ([`traced_message`]) as the DNS Firewall refusals do.
pub fn auto_allowlist_deny_wildcard(domain: &str, trace_root: &str) -> ValidationException {
    ValidationException {
        message: Some(traced_message(
            rslvr_message(
                RSLVR_CODE_AUTO_ALLOWLIST_DENY_WILDCARD,
                &format!(
                    "The DENY operation only accepts fully qualified domain names (no wildcards) \
                     for AutoAllowlist domain lists: {domain}"
                ),
            ),
            trace_root,
        )),
    }
}
