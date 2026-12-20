// SPDX-License-Identifier: CC0-1.0

//! The wording this service states its failures in.
//!
//! One place for the texts more than one handler states, so six operations cannot
//! word the same failure six ways. Each constant names the modelled member it fills
//! and quotes the model for its text; a text only one operation states stays in that
//! operation's own file.

use crate::ops::types::{ValidationException, ValidationExceptionField};

/// `InternalServerException$message` — what the service says when it cannot reach
/// its own store.
///
/// The model documents `InternalServerException` as "the request processing failed
/// because of an unknown error, exception, or failure. Retry your request", which is
/// exactly this case: the engine the operation was built from does not hold this
/// service's state, so there is nothing to report and retrying is all the caller can
/// do.
pub const STORE_UNREACHABLE: &str =
    "The request processing failed because of an unknown error, exception, or failure. Retry your request.";

/// `ResourceNotFoundException$message` — what the service says when nothing on the
/// account matches the identifier the request named.
///
/// The model documents the error as "the requested resource couldn't be found.
/// Verify that the resource ID is correct"; the resource the caller asked for is
/// named in the modelled `resourceId` and `resourceType` members beside it, which is
/// what those members are for.
pub const RESOURCE_NOT_FOUND: &str =
    "The requested resource couldn't be found. Verify that the resource ID is correct.";

/// `ResourceNotFoundException$resourceType` for a payment instrument — the resource
/// type the service's own ARNs name it by
/// (`arn:…:payments::…:payment-instrument:…`).
pub const PAYMENT_INSTRUMENT_RESOURCE_TYPE: &str = "payment-instrument";

/// `ResourceNotFoundException$resourceType` for an invoice or a credit memo.
pub const FINANCIAL_RECORD_RESOURCE_TYPE: &str = "financial-record";

/// `ValidationExceptionReason$FIELD_VALIDATION_FAILED` — "one or more members failed
/// validation. `fieldList` names them."
pub const REASON_FIELD_VALIDATION_FAILED: &str = "FIELD_VALIDATION_FAILED";

/// `AccessDeniedExceptionReason$NOT_AUTHORIZED` — "your IAM policies don't allow this
/// action", which is the reason every refusal of this service's authorization gate
/// carries.
pub const REASON_NOT_AUTHORIZED: &str = "NOT_AUTHORIZED";

/// `ValidationException$message` for a request whose own members failed validation:
/// how MANY of them did, and nothing else.
///
/// The detail of each one belongs to `fieldList` — "the request members that failed
/// validation. This member is populated when `reason` is `FIELD_VALIDATION_FAILED`" —
/// so no member name and no submitted value appears in the message.
pub fn validation_errors_detected(members: usize) -> String {
    format!("{members} validation error(s) detected")
}

/// `ValidationException` for the members that failed validation: the count in the
/// message, the modelled reason, and one `fieldList` entry per member.
///
/// `fields` is `(the member's path from the request root, the requirement it failed)`,
/// which is what `ValidationExceptionField` carries — "the name of the request member
/// that failed validation" and "a description of why this member failed validation".
pub fn field_validation_failed(fields: &[(String, String)]) -> ValidationException {
    ValidationException {
        message: validation_errors_detected(fields.len()),
        reason: REASON_FIELD_VALIDATION_FAILED.to_string(),
        field_list: Some(
            fields
                .iter()
                .map(|(name, requirement)| ValidationExceptionField {
                    name: name.clone(),
                    message: requirement.clone(),
                })
                .collect(),
        ),
    }
}

/// `ValidationExceptionField$message` for a member carrying a value outside the set
/// the enum the model types it as declares.
///
/// `declared` is that enum's members, in the order the model declares them; the SET is
/// listed in the order this service's front door walks its table of those values
/// ([`service_common::validation_message::hashed_enum_order`]), and the sentence is the
/// framework's own ([`service_common::validation_message::requirement`]) — so a refusal a
/// handler words and one the request gate words state one wording and one order.
pub fn enum_value_set<T: ::std::fmt::Display>(declared: &[T]) -> String {
    let values: Vec<String> = declared
        .iter()
        .map(::std::string::ToString::to_string)
        .collect();
    ::service_common::validation_message::requirement(
        ::smithy_server_runtime::ViolationKind::EnumValue(
            ::service_common::validation_message::hashed_enum_order(&values)
                .into_iter()
                .map(str::to_string)
                .collect(),
        ),
    )
}

/// `ValidationException$message` when a request names both ways of identifying a
/// financial record, or neither.
///
/// Both `GetFinancialRecord` and the `FinancialRecordKey` union state the same rule:
/// "specify exactly one member: the ID that Amazon Web Services Payments issued, in
/// `identifier`, or the invoice ID that Amazon Web Services Invoicing issued, in
/// `invoiceIdentifier`. If you specify both or neither, the request fails with
/// `ValidationException`."
pub const EXACTLY_ONE_IDENTIFIER: &str =
    "Specify exactly one of identifier or invoiceIdentifier.";

/// `GetFinancialRecordRequest$identifier` / `FinancialRecordKey$identifier`, as a
/// `ValidationExceptionField$name` names it.
pub const IDENTIFIER_MEMBER: &str = "identifier";

/// `GetFinancialRecordRequest$invoiceIdentifier` /
/// `FinancialRecordKey$invoiceIdentifier`, as a `ValidationExceptionField$name`
/// names it.
pub const INVOICE_IDENTIFIER_MEMBER: &str = "invoiceIdentifier";
