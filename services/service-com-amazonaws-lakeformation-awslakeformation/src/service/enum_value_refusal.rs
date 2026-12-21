// SPDX-License-Identifier: CC0-1.0

//! How this service words a value the REQUEST BOUNDARY refused for being outside a modelled
//! enum's value set.
//!
//! RULE: a member of a Lake Formation request that targets an enumerated type holds one of
//! that type's values or nothing at all — `ExternalFilteringConfiguration$Status` targets
//! `EnableStatus` and is `@required`
//! (`smithy_query(query="shape",shape="ExternalFilteringConfiguration")`) — and a value
//! outside that set is invalid input: Lake Formation answers it with the modelled
//! `InvalidInputException` ("The input provided was not valid", `errorKind` client,
//! `@httpError` 400 —
//! `smithy_query(query="operation",operation="CreateLakeFormationIdentityCenterConfiguration")`),
//! which every operation of this service that can carry such a member declares, over the
//! model's own constraint report naming the member, the value and the value set.
//!
//! WHY the seam: the boundary validator holds each member to its enumerated type's value set
//! before any handler runs, so a value outside it is refused there rather than by the handler
//! that would otherwise word it — and the framework's own wording for such a refusal names
//! `ValidationException`, a shape this model declares NOWHERE. `restJson1` resolves the error
//! shape from `x-amzn-errortype`, so a client of this service is handed a class its SDK
//! cannot resolve and cannot branch on. This is the same gap
//! [`super::blank_member_refusal`] closes for a member supplied with no content, and the same
//! answer: the CODE is replaced with the modelled one.
//!
//! What stays the framework's: the MESSAGE — the model's own constraint report, which is
//! what this service is recorded answering such a refusal with — and the status (400, which
//! is already the `@httpError` of the modelled error) and the body the pre-dispatch envelope
//! renders.

use ::smithy_server_runtime::{Refused, Violation, ViolationKind};

/// The modelled error this service answers invalid input with, as `x-amzn-errortype` names
/// the shape.
const INVALID_INPUT_EXCEPTION: &str = "InvalidInputException";

/// The modelled refusal for a request the boundary turned away because a member of it holds
/// a value its enumerated type does not carry, or `None` for every other refusal — which
/// keeps the framework's own answer.
///
/// The message is the framework's own report over EVERY violation of the request, not over
/// the enum one alone, so a request that breaks two rules still reports both exactly as it
/// did before; only the shape it is reported in changes.
pub fn outside_enum(violations: &[Violation]) -> Option<Refused> {
    if !violations.iter().any(outside_a_value_set) {
        return None;
    }
    Some(Refused {
        code: INVALID_INPUT_EXCEPTION.to_string(),
        message: ::aws_smithy_schema_server::envelope(violations)?,
    })
}

/// Whether `violation` is a value outside an enumerated type's value set.
fn outside_a_value_set(violation: &Violation) -> bool {
    matches!(violation.kind, ViolationKind::EnumValue(_))
}
