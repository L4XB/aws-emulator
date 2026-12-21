// SPDX-License-Identifier: CC0-1.0

//! How this service words a value the REQUEST BOUNDARY refused for not being an Amazon Web
//! Services ACCOUNT ID.
//!
//! RULE: a member of a Lake Formation request that names an account targets `AccountIdString`,
//! whose whole declaration is `@pattern ^\d{12}$`
//! (`smithy_query(query="shape",shape="AccountIdString")`) — no length, no enumeration — so a
//! value outside it is not an account id at all, and Lake Formation refuses it with the
//! modelled `InvalidInputException` ("The input provided was not valid", `errorKind` client,
//! `@httpError` 400) carrying the sentence that member's rule is published as: the member's
//! own name and the form an account id takes ([`crate::state::not_an_account_id`]).
//!
//! It holds for every member of this model that targets that shape, at whatever depth and in
//! whatever operation, because the rule belongs to the SHAPE: `RegisterResource` and
//! `UpdateResource` each declare one (`ExpectedResourceOwnerAccount`,
//! `smithy_query(query="shape",shape="RegisterResourceRequest,UpdateResourceRequest")`).
//!
//! WHY the seam: the boundary validator holds the member to that pattern before any handler
//! runs, so the value is refused there rather than by the handler that would otherwise word it
//! — and the framework's own wording states the regular expression itself, under
//! `ValidationException`, a shape this model declares nowhere. A caller never wrote that
//! expression and its SDK cannot resolve that shape.

use ::smithy_server_runtime::{Refused, Violation, ViolationKind};

/// The modelled error this service answers invalid input with, as `x-amzn-errortype` names
/// the shape.
const INVALID_INPUT_EXCEPTION: &str = "InvalidInputException";

/// The expression `AccountIdString` declares, which a value at such a member has to satisfy.
/// Matched against the REQUIREMENT the framework's walk recorded, so every member of this
/// model targeting that shape is answered alike and no other pattern is caught by it.
const ACCOUNT_ID_PATTERN: &str = r"^\d{12}$";

/// The modelled refusal for a request the boundary turned away because a member that has to
/// name an account carries something that is not an account id, or `None` for every other
/// refusal — which keeps whatever the next rule, or the framework, words it as.
pub fn outside_the_account_id_form(violations: &[Violation]) -> Option<Refused> {
    let member = violations.iter().find_map(not_an_account_id)?;
    Some(Refused {
        code: INVALID_INPUT_EXCEPTION.to_string(),
        message: crate::state::not_an_account_id(&member),
    })
}

/// The member `violation` refuses for not being an account id, spelled as the MODEL spells it
/// — or `None` when the violation is not that class.
fn not_an_account_id(violation: &Violation) -> Option<String> {
    match &violation.kind {
        ViolationKind::Pattern(pattern) if pattern == ACCOUNT_ID_PATTERN => {
            Some(super::blank_member_refusal::member_name(&violation.path))
        }
        _ => None,
    }
}
