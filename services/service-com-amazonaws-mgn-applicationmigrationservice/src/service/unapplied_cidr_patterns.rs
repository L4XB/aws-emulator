// SPDX-License-Identifier: CC0-1.0

//! The one modelled requirement of this service the wire does NOT apply: the narrower half of
//! the `@pattern` declared on `Cidr`.
//!
//! # The rule
//!
//! A CIDR member of this API is accepted when it IS a CIDR block — four dotted decimal octets
//! of 0..255 and a prefix length inside the range the model's own expression admits — and the
//! length bounds the model declares on it hold. The expression
//! (`smithy_query(query="shape",shape="Cidr")`:
//! `^((25[0-4]|2[0-4][0-9]|1[0-9]{2}|[1-9]?[0-9])\.){3}(25[0-5]|2[0-4][0-9]|1[0-9]{2}|[1-9]?[0-9])\/(1[6-9]|2[0-8])$`,
//! `@length` 9..18) says more than that: it admits 255 only in the LAST octet, and it admits
//! no octet written with a leading zero. That narrower half is a documentation bound — the
//! recorded wire SERVES a target network whose CIDR the expression rejects on those grounds
//! and answers the created definition with the value echoed back, while the same recordings
//! refuse a value that is not a CIDR at all (`not-a-cidr`) and one whose prefix length falls
//! outside 16..28 in the validation envelope.
//!
//! So the exception is the EXPRESSION's and nothing wider. It is keyed on the expression a
//! violation quotes — which is the model's own, so every member targeting `Cidr` is covered
//! wherever it travels (a target network's three CIDRs in a create and in an update, both
//! CIDRs of every mapping) and no member targeting another shape is — and on the value being
//! a CIDR block, so everything the expression says that the CIDR form also says is still
//! applied. Every other requirement of the same request is refused exactly as before,
//! including that member's own `@length`.
//!
//! The two steps that serve such a request are `service_common`'s
//! ([`service_common::past_the_walk`]): [`is_unapplied_cidr_pattern`] is the only thing this
//! service states, and [`crate::service::before_the_walk`] asks it.

use aws_smithy_schema_server::constraints::{Violation, ViolationKind};

/// The expression the model declares on `Cidr`, exactly as a violation quotes it
/// (`smithy_query(query="shape",shape="Cidr")`).
///
/// Matched as a whole rather than by member name: it is what says a member targets that
/// shape, so the exception follows the model instead of a hand-kept list of members.
const CIDR_PATTERN: &str = r"^((25[0-4]|2[0-4][0-9]|1[0-9]{2}|[1-9]?[0-9])\.){3}(25[0-5]|2[0-4][0-9]|1[0-9]{2}|[1-9]?[0-9])\/(1[6-9]|2[0-8])$";

/// The prefix lengths that expression admits — `(1[6-9]|2[0-8])`, i.e. 16 through 28 — which
/// this service DOES apply: a recorded request whose prefix length falls outside them is
/// refused.
const SHORTEST_PREFIX: u8 = 16;
const LONGEST_PREFIX: u8 = 28;

/// The largest value an IPv4 octet carries.
const LARGEST_OCTET: u16 = 255;

/// How many octets an IPv4 address is written in.
const OCTETS: usize = 4;

/// Whether `violation` is the requirement this service does not apply: the `Cidr` expression,
/// broken by a value that is nonetheless a CIDR block.
///
/// Everything else the walk finds — a value that is not a CIDR block, a prefix length outside
/// the admitted range, that member's `@length` bounds, and every other member's expression —
/// is applied, so a request carrying one of those beside such a CIDR is still refused.
#[must_use]
pub fn is_unapplied_cidr_pattern(violation: &Violation) -> bool {
    let ViolationKind::Pattern(expression) = &violation.kind else {
        return false;
    };
    expression == CIDR_PATTERN && violation.value.as_deref().is_some_and(is_cidr_block)
}

/// Whether `value` is a CIDR block this API admits: four dotted decimal octets of at most
/// [`LARGEST_OCTET`], and a prefix length between [`SHORTEST_PREFIX`] and [`LONGEST_PREFIX`].
fn is_cidr_block(value: &str) -> bool {
    let Some((address, prefix)) = value.split_once('/') else {
        return false;
    };
    let Ok(prefix) = prefix.parse::<u8>() else {
        return false;
    };
    if !(SHORTEST_PREFIX..=LONGEST_PREFIX).contains(&prefix) {
        return false;
    }
    let mut octets = address.split('.');
    let four_octets = (0..OCTETS).all(|_| octets.next().is_some_and(is_octet));
    four_octets && octets.next().is_none()
}

/// Whether `octet` is a decimal number an IPv4 octet can hold. A value written with leading
/// zeros is one: the narrower expression rejects it, the CIDR form does not.
fn is_octet(octet: &str) -> bool {
    !octet.is_empty()
        && octet.bytes().all(|byte| byte.is_ascii_digit())
        && octet.parse::<u16>().is_ok_and(|number| number <= LARGEST_OCTET)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// One violation of `kind` about `path`, carrying `value` as the caller submitted it.
    fn violation(path: &str, kind: ViolationKind, value: Option<&str>) -> Violation {
        Violation {
            path: path.to_string(),
            kind,
            value: value.map(ToString::to_string),
            sensitive: false,
        }
    }

    /// RULE: only the `Cidr` expression goes unapplied, and only for a value that is a CIDR
    /// block. The rows span what the rule generalises over: which requirement broke (that
    /// expression, another member's expression, a length bound), which member and how deep it
    /// sits, and — for the expression itself — which kind of value broke it (an octet past the
    /// expression's 254 ceiling, a leading zero, a value that is no CIDR at all, a prefix
    /// length outside the admitted range, a missing prefix).
    #[test]
    fn only_a_cidr_block_outside_the_expression_is_unapplied() {
        let rows: &[(&str, Violation, bool)] = &[
            (
                "the recorded case: an octet the expression stops at 254, at the length maximum",
                violation(
                    "targetNetwork.outboundCidr",
                    ViolationKind::Pattern(CIDR_PATTERN.to_string()),
                    Some("255.255.255.255/28"),
                ),
                true,
            ),
            (
                "the same value at another member of the same structure",
                violation(
                    "targetNetwork.inboundCidr",
                    ViolationKind::Pattern(CIDR_PATTERN.to_string()),
                    Some("255.0.0.1/16"),
                ),
                true,
            ),
            (
                "a mapping's CIDR, one list element down",
                violation(
                    "cidrMappings.1.originalCidr",
                    ViolationKind::Pattern(CIDR_PATTERN.to_string()),
                    Some("10.255.0.0/20"),
                ),
                true,
            ),
            (
                "an octet written with leading zeros",
                violation(
                    "targetNetwork.inspectionCidr",
                    ViolationKind::Pattern(CIDR_PATTERN.to_string()),
                    Some("010.000.000.000/16"),
                ),
                true,
            ),
            (
                "a value that is not a CIDR at all",
                violation(
                    "targetNetwork.inboundCidr",
                    ViolationKind::Pattern(CIDR_PATTERN.to_string()),
                    Some("not-a-cidr"),
                ),
                false,
            ),
            (
                "a prefix length one below the shortest admitted",
                violation(
                    "targetNetwork.inboundCidr",
                    ViolationKind::Pattern(CIDR_PATTERN.to_string()),
                    Some("10.0.0.0/15"),
                ),
                false,
            ),
            (
                "a prefix length one above the longest admitted",
                violation(
                    "targetNetwork.inboundCidr",
                    ViolationKind::Pattern(CIDR_PATTERN.to_string()),
                    Some("10.0.0.0/29"),
                ),
                false,
            ),
            (
                "an octet past what an octet holds",
                violation(
                    "targetNetwork.inboundCidr",
                    ViolationKind::Pattern(CIDR_PATTERN.to_string()),
                    Some("256.0.0.0/16"),
                ),
                false,
            ),
            (
                "three octets only",
                violation(
                    "targetNetwork.inboundCidr",
                    ViolationKind::Pattern(CIDR_PATTERN.to_string()),
                    Some("10.0.0/16"),
                ),
                false,
            ),
            (
                "five octets",
                violation(
                    "targetNetwork.inboundCidr",
                    ViolationKind::Pattern(CIDR_PATTERN.to_string()),
                    Some("10.0.0.0.1/16"),
                ),
                false,
            ),
            (
                "no prefix at all",
                violation(
                    "targetNetwork.inboundCidr",
                    ViolationKind::Pattern(CIDR_PATTERN.to_string()),
                    Some("255.0.0.0"),
                ),
                false,
            ),
            (
                "the same member past its length maximum",
                violation(
                    "targetNetwork.outboundCidr",
                    ViolationKind::MaxLength(18),
                    Some("255.255.255.2555/28"),
                ),
                false,
            ),
            (
                "the same member under its length minimum",
                violation(
                    "targetNetwork.outboundCidr",
                    ViolationKind::MinLength(9),
                    Some("1/16"),
                ),
                false,
            ),
            (
                "another member's expression, broken by a CIDR-shaped value",
                violation(
                    "name",
                    ViolationKind::Pattern(r"^[^\s\x00]( *[^\s\x00])*$".to_string()),
                    Some("255.255.255.255/28"),
                ),
                false,
            ),
            (
                "the expression with no value recorded for the member",
                violation(
                    "targetNetwork.inboundCidr",
                    ViolationKind::Pattern(CIDR_PATTERN.to_string()),
                    None,
                ),
                false,
            ),
        ];

        for (case, violation, expected) in rows {
            let actual = is_unapplied_cidr_pattern(violation);
            assert_eq!(
                actual, *expected,
                "case {case:?}: expected is_unapplied_cidr_pattern to answer {expected}, got \
                 {actual} for {violation:?}"
            );
        }
    }
}
