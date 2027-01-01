// SPDX-License-Identifier: CC0-1.0

//! How the SANDBOX and MEMORY families word an execution role this service could not take on.
//!
//! Each family of this endpoint names the role it failed on in its own words — a browser's is
//! the `Browser role` ([`super::browser_role_validation_failed`]), built by the one sentence
//! [`super::unassumable_role_refusal`] states for the families that name the resource whose
//! role failed. What lives here is the wording of the two families that carry neither the
//! member nor the sentence of those: a code interpreter, whose sessions reach "Amazon Web
//! Services services" as the role it is handed, and a memory, whose strategies extract and
//! consolidate its records as the role the request names.
//!
//! The QUESTION those families ask is the one every operation that stores a role this service
//! runs as shares ([`super::execution_role_is_unassumable`]); only the wording is a family's
//! own, which is why only the wording is here.

use super::*;

/// The modelled validation error for a CODE INTERPRETER execution role this service could not
/// assume.
///
/// The interpreter RUNS AS the role the create names — "the IAM role that provides permissions
/// for the code interpreter to access Amazon Web Services services" — so a role this service
/// cannot take on is one no session of it could ever run under. The sentence names that role by
/// the resource whose role failed, as the sandbox family words it, and the member it arrived
/// in, `executionRoleArn`, is reported in the `fieldList`.
pub fn code_interpreter_role_validation_failed(role_arn: &str) -> ValidationException {
    unassumable_role_refusal("CodeInterpreter role", EXECUTION_ROLE_ARN_MEMBER, role_arn)
}

/// The modelled validation error for a MEMORY execution role this service could not assume.
///
/// A memory's strategies extract and consolidate its records as the role the request names
/// ("the IAM role that provides permissions for the memory to access Amazon Web Services
/// services"), so the memory RUNS AS it: a role this service cannot take on is one no
/// extraction could ever run under.
///
/// The memory plane words this as its OWN class rather than in the sandbox sentence: the
/// operation that failed is named in it and the remedy is the trust policy, while the role the
/// request carried is not quoted back — the member it arrived in is reported in the `fieldList`
/// the shape declares for exactly that. `operation` is the operation the request reached, so an
/// update states its own name where a create states the create's.
pub fn memory_role_validation_failed(operation: &str) -> ValidationException {
    ValidationException {
        message: format!(
            "Validation failed during {operation}: Please provide a role with a valid trust \
             policy"
        ),
        reason: VALIDATION_REASON_FIELD_VALIDATION_FAILED.to_string(),
        field_list: Some(vec![ValidationExceptionField {
            name: memory_strategies::MEMORY_EXECUTION_ROLE_MEMBER.to_string(),
            message: ROLE_UNASSUMABLE.to_string(),
        }]),
    }
}
