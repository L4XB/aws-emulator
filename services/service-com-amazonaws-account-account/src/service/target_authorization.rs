// SPDX-License-Identifier: CC0-1.0

//! The refusal this service answers when the member naming WHAT a call acts on
//! carries a value that names no such thing at all.
//!
//! Two operations' families take such a member: the three alternate-contact
//! operations take `AlternateContactType`, which selects the contact the call
//! acts on, and the three Region operations take `RegionName`, which selects the
//! Region. Each is what the call's authorization is scoped to, so a value naming
//! none of them leaves nothing to decide authorization ABOUT: the call is refused
//! with the modelled `AccessDeniedException` (HTTP 403, a common error of every
//! operation of this service, `smithy_query(query="service_info")`) naming the
//! signing identity, the action it asked for, and which target the request failed
//! to name — not with a complaint about the value's form.
//!
//! That refusal is decided BEFORE the request is admitted, which is why it lives
//! here rather than in a handler: the framework's own walk refuses a value
//! outside a modelled constraint (an `AlternateContactType` outside its enum's
//! value set, a `RegionName` outside `RegionName`'s modelled length) under
//! `ValidationException` at HTTP 400 before any handler runs, and the refusal
//! hook can reword such a refusal but not reshape it — it chooses a code and a
//! sentence, and the framework writes them into its own body with the status its
//! protocol picked for a refusal. A 403 carrying a modelled error shape therefore
//! cannot be answered from there, so it is answered here, serialized through the
//! model's own schema: the same path, and therefore the same body, as the
//! `AccessDeniedException` a handler returns.
//!
//! Everything else is left exactly as it was. A request whose target member is
//! fine — including one whose value is shaped like a target this service simply
//! does not hold, which is a refusal the HANDLER decides
//! ([`crate::state::region_opt_target`],
//! [`crate::state::Account::reported_region_status`]) — is handed on untouched,
//! and so is every other violation, which keeps this service's own validation
//! wording.

use ::aws_smithy_schema_server::constraints::{path, ViolationKind};
use smithy_server_runtime::{ServerHttpProtocol, Violation};

use crate::ops::types::AccessDeniedException;

/// The wire error code the refusal is answered under: the modelled
/// `AccessDeniedException`.
const ACCESS_DENIED_EXCEPTION: &str = "AccessDeniedException";

/// `AccessDeniedException`'s modelled `@httpError`
/// (`smithy_query(query="shape", shape="AccessDeniedException")`: `errorKind:
/// client`, `httpError: 403`).
const ACCESS_DENIED_STATUS: u16 = 403;

/// One member that names what a call acts on: the member itself, which of its
/// violations mean the value names no such target, and the refusal that earns.
struct ScopedTarget {
    /// The input member, as the model declares it.
    member: &'static str,
    /// Whether a violation of that member says the value names no target at all,
    /// rather than saying something else about the request.
    names_no_target: fn(&ViolationKind) -> bool,
    /// The modelled refusal for the operation the request addressed, stated in
    /// [`crate::state`] beside every other refusal of this service.
    refusal: fn(&str) -> AccessDeniedException,
}

/// `AlternateContactType`: the contact an alternate-contact call acts on.
///
/// The member targets an enumerated type, so the value names a contact type
/// exactly when it is one of the values that type admits — and a violation of
/// the enumerated type is the walk's report that it is not.
const CONTACT_TYPE: ScopedTarget = ScopedTarget {
    member: "AlternateContactType",
    names_no_target: |kind| matches!(kind, ViolationKind::EnumValue(_)),
    refusal: crate::state::unauthorized_alternate_contact_type,
};

/// `RegionName`: the Region a Region call acts on.
///
/// The member is modelled `@length(min: 1, max: 50)`, which is the form of a
/// Region code, so a value outside that length is no Region code and names no
/// Region. A value INSIDE it is shaped like one, and whether this service holds
/// it is a question of its Region catalog rather than of the value's form — that
/// refusal is the handler's and is left to it.
const TARGET_REGION: ScopedTarget = ScopedTarget {
    member: "RegionName",
    names_no_target: |kind| {
        matches!(
            kind,
            ViolationKind::MinLength(_) | ViolationKind::MaxLength(_)
        )
    },
    refusal: crate::state::unauthorized_target_region,
};

/// Which member names the target of each operation that has one, keyed by the
/// operation's own name — the routing key the generated table is keyed by.
///
/// An operation absent from this table has no such member: nothing it carries
/// scopes the decision, so no value of its input can leave that decision
/// undecidable.
const SCOPED_TARGETS: &[(&str, &ScopedTarget)] = &[
    ("GetAlternateContact", &CONTACT_TYPE),
    ("PutAlternateContact", &CONTACT_TYPE),
    ("DeleteAlternateContact", &CONTACT_TYPE),
    ("GetRegionOptStatus", &TARGET_REGION),
    ("EnableRegion", &TARGET_REGION),
    ("DisableRegion", &TARGET_REGION),
];

/// The refusal `operation` earns for `violations`, or `None` when none of them
/// says the request named no target the call could be authorized for.
///
/// A violation's `path` is the member's lowerCamel wire name, spelled by the
/// framework's own path speller, so the member above is matched through that
/// same speller rather than through a spelling of this file's own. An ABSENT
/// member is not this refusal: the request then names no target because it
/// carries none, which is the missing-property finding this service words for
/// every required member.
fn unnamed_target(operation: &str, violations: &[Violation]) -> Option<AccessDeniedException> {
    let (_, target) = SCOPED_TARGETS
        .iter()
        .find(|(addressed, _)| *addressed == operation)?;
    let member = path::member(target.member);
    violations
        .iter()
        .any(|violation| violation.path == member && (target.names_no_target)(&violation.kind))
        .then(|| (target.refusal)(operation))
}

/// That refusal as a wire response, serialized through the model's own schema in
/// the envelope of the protocol the request is served in — the same path the
/// handler's own `AccessDeniedException` takes, and therefore the same body.
///
/// `None` leaves the request to the rest of the walk: either nothing here
/// refuses it, or the refusal would not serialize, in which case the framework's
/// own refusal still answers rather than nothing at all.
pub(crate) fn refused_target(
    protocol: &dyn ServerHttpProtocol,
    operation: &str,
    violations: &[Violation],
) -> Option<aws_smithy_runtime_api::http::Response> {
    let refusal = unnamed_target(operation, violations)?;
    protocol
        .serialize_error(
            &refusal,
            &crate::ops::types::SCHEMA_ACCESS_DENIED_EXCEPTION,
            ACCESS_DENIED_EXCEPTION,
            ACCESS_DENIED_STATUS,
        )
        .map_err(|error| {
            ::tracing::warn!(
                operation,
                %error,
                "this service's authorization refusal would not serialize; the request keeps \
                 the framework's own refusal"
            );
        })
        .ok()
}

#[cfg(test)]
mod tests {
    //! WHICH violations this refusal answers, over the members that name a call's
    //! target and the operations that carry them. The wire answer itself is
    //! driven through the router in `tests/all/refused_member_payload_wording.rs`.

    use super::*;

    /// A violation of `member` of `kind`, as the framework's walk reports one.
    fn violation(member: &str, kind: ViolationKind) -> Violation {
        Violation {
            path: path::member(member),
            kind,
            value: None,
            sensitive: false,
        }
    }

    /// The enumerated type's value set, as a violation of it carries it.
    fn enum_values() -> ViolationKind {
        ViolationKind::EnumValue(vec!["BILLING".to_string()])
    }

    #[test]
    fn only_a_value_that_names_no_target_is_an_authorization_refusal() {
        // (case, operation, violations, whether the refusal is answered)
        let cases: &[(&str, &str, Vec<Violation>, bool)] = &[
            (
                "a contact type outside its value set",
                "GetAlternateContact",
                vec![violation("AlternateContactType", enum_values())],
                true,
            ),
            (
                "a contact type outside its value set on the write",
                "PutAlternateContact",
                vec![violation("AlternateContactType", enum_values())],
                true,
            ),
            (
                "a contact type absent altogether",
                "DeleteAlternateContact",
                vec![violation(
                    "AlternateContactType",
                    ViolationKind::MissingRequiredMember,
                )],
                false,
            ),
            (
                "a Region name past the modelled maximum",
                "GetRegionOptStatus",
                vec![violation("RegionName", ViolationKind::MaxLength(50))],
                true,
            ),
            (
                "an empty Region name on an opt-in",
                "EnableRegion",
                vec![violation("RegionName", ViolationKind::MinLength(1))],
                true,
            ),
            (
                "an empty Region name on an opt-out",
                "DisableRegion",
                vec![violation("RegionName", ViolationKind::MinLength(1))],
                true,
            ),
            (
                "another member of the same operation",
                "GetRegionOptStatus",
                vec![violation(
                    "AccountId",
                    ViolationKind::Pattern("^\\d{12}$".to_string()),
                )],
                false,
            ),
            (
                "an enumerated member of an operation with no target",
                "ListRegions",
                vec![violation("RegionOptStatusContains.1.member", enum_values())],
                false,
            ),
            ("no violation at all", "GetAlternateContact", vec![], false),
        ];

        for (case, operation, violations, expected) in cases {
            let actual = unnamed_target(operation, violations);
            assert_eq!(
                actual.is_some(),
                *expected,
                "case {case:?}: expected an authorization refusal: {expected}, got {actual:?}"
            );
        }
    }

    /// The sentence names the action the request addressed, so two operations
    /// carrying one member are refused with two different actions — and the note
    /// is the one that names the target the request failed to name.
    #[test]
    fn the_refusal_names_the_action_the_request_addressed() {
        // (case, operation, the member at fault, its violation, the note)
        let cases: Vec<(&str, &str, &str, ViolationKind, &str)> = vec![
            (
                "the contact read",
                "GetAlternateContact",
                "AlternateContactType",
                enum_values(),
                crate::state::INVALID_ALTERNATE_CONTACT_TYPE,
            ),
            (
                "the contact delete",
                "DeleteAlternateContact",
                "AlternateContactType",
                enum_values(),
                crate::state::INVALID_ALTERNATE_CONTACT_TYPE,
            ),
            (
                "the Region status read",
                "GetRegionOptStatus",
                "RegionName",
                ViolationKind::MaxLength(50),
                crate::state::INVALID_TARGET_REGION,
            ),
            (
                "the Region opt-in",
                "EnableRegion",
                "RegionName",
                ViolationKind::MinLength(1),
                crate::state::INVALID_TARGET_REGION,
            ),
        ];

        for (case, operation, member, kind, note) in cases {
            let refusal = unnamed_target(operation, &[violation(member, kind)])
                .unwrap_or_else(|| panic!("case {case:?}: the refusal must be answered"));
            let expected = format!(
                "User: {} is not authorized to perform: {}:{operation} ({note})",
                ::service_common::caller_principal::ambient_user_arn(),
                crate::state::ACTION_NAMESPACE,
            );
            assert_eq!(
                refusal.message, expected,
                "case {case:?}: expected {expected:?}, got {:?}",
                refusal.message
            );
        }
    }
}
