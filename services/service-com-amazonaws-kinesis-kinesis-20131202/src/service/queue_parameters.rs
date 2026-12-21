// SPDX-License-Identifier: CC0-1.0

//! The QUEUE RECORD operations' own parameter bounds: the error class and the sentence this
//! service refuses a request that breaks one with.
//!
//! The queue record surface — the five batch operations carrying an `Entries` list and the two
//! receives carrying the delivery parameters — declares NO `ValidationException`
//! (`smithy_query(query="operation",operation="AcknowledgeQueueRecords,AcknowledgeDeadLetterQueueRecords,UpdateQueueRecordsVisibility,UpdateDeadLetterQueueRecordsVisibility,RestoreDeadLetterQueueRecords,ReceiveQueueRecords,ReceiveDeadLetterQueueRecords")`:
//! each lists `AccessDeniedException`, `InternalFailureException`, `InvalidArgumentException`,
//! `ResourceNotFoundException` and `ThrottlingException`, the receives adding the KMS family).
//! A refusal worded in the shared constraint envelope ([`super::validation`]) would therefore
//! name an error shape a client modelling these operations cannot deserialize into any typed
//! exception it holds, and the one parameter error they DO declare is
//! `InvalidArgumentException` — "A specified parameter exceeds its restrictions, is not
//! supported, or can't be used. For more information, see the returned message."
//! (`smithy_query(query="shape",shape="InvalidArgumentException")`).
//!
//! So the bounds those parameters carry are stated as that error, in AWS's sentence for the
//! class of parameter, ahead of the envelope. The classes, each general over the surface rather
//! than over the operations one report cited:
//!
//! * the BATCH SIZE: a request naming more entries than the `Entries` member's own `@length`
//!   maximum admits is refused with that maximum and the number of entries it named
//!   (`service_common::validation_message::batch_entry_count_refusal`) — the count sentence
//!   rather than a clause quoting every entry, which is what a `@length` on a list earns from
//!   the walk, since that bound is checked on the member before the walk descends into the
//!   elements — and one naming NO entry is refused with what it should have carried at least
//!   one of (`service_common::validation_message::empty_batch_refusal`), the other end of the
//!   same bound and a request about which there is no count to state;
//! * a RANGED PARAMETER: a value outside the `@range` one of the receive parameters declares is
//!   refused with the value as submitted, the member as the API spells it, and the interval the
//!   member admits (`service_common::validation_message::parameter_value_refusal` over
//!   `must_be_between_if_provided`, whose bounds come off the model through
//!   `service_common::validation_message::declared_range`, since a violation carries only the
//!   bound the value missed);
//! * the QUEUE the request addresses: a `QueueARN` outside the member's own `@length` is refused
//!   with that length requirement, the value withheld;
//!
//! A `QueueARN` the member's own `@pattern` excludes is answered by the OPERATION's own layer where
//! that layer reads the queue ARN grammar, and by the modelled expression everywhere else — which
//! of the two is the recorded answer of the operation the value arrived at, and no trait of the
//! model states it:
//!
//! * on the DEAD-LETTER record operations ([`DEAD_LETTER_RECORD_OPERATIONS`]) the grammar is the
//!   operation's own, so such a value is refused with the part of it the value breaks
//!   ([`crate::state::queue_arn_value_refusal`]) — the same sentence the handler behind this layer
//!   states for an ARN the expression ADMITS and no queue can be resolved by
//!   ([`crate::state::queue_arn_form_refusal`]), so one defect reads alike whichever layer sees
//!   it — as far as the value can be READ as an ARN of this service naming a resource;
//! * on the live-queue record operations, and for a value no ARN of this service can be read out
//!   of, the modelled expression is what the value broke and the refusal keeps the shared
//!   constraint envelope ([`super::validation`]), which names the member and the expression it had
//!   to match and nothing of the value.
//!
//! What is ENFORCED is still the model's and still the framework's: the violations handed here
//! are the ones that walk found ([`super::stated_refusal`]), so this cannot refuse a request
//! the walk admits nor admit one it refuses — only the CLASS and the WORDS of the answer are
//! this service's. Every operation outside this surface (the queue control plane — `CreateQueue`,
//! `DeleteQueue`, `DescribeQueue`, `UpdateQueue`, `ListQueues` — which models
//! `ValidationException` itself) keeps the envelope that module words.
//!
//! * the RECEIPT HANDLE a batch entry carries: a request supplying NO value for it — the member
//!   absent, or present and empty — is refused with the sentence naming the parameter the request
//!   has to carry, and a value outside the member's own `@length` (1..1024 on every one of the five
//!   request-entry shapes) with that length requirement and the value withheld, both naming the
//!   member as the API reaches it through the batch — the one bound of this surface broken INSIDE
//!   an entry that is stated here, because a value that long is no handle an entry can report a
//!   fault for: the per-ENTRY report (`AcknowledgeQueueRecordsErrorEntry$ErrorCode`, "One of
//!   ResourceNotFoundException, InvalidArgumentException, ThrottlingException, or
//!   InternalFailureException") is about handles the request was ADMITTED to carry. Every other
//!   bound broken inside an entry (an entry's `VisibilityTimeoutSeconds`) keeps the shared
//!   constraint envelope.

use ::aws_smithy_schema::Schema;
use ::aws_smithy_schema_server::constraints::{path, Violation, ViolationKind};
use ::service_common::validation_message::{
    batch_entry_count_refusal, declared_range, empty_batch_refusal, list_item_count,
    must_be_between_if_provided, parameter_value_refusal, withheld_parameter_value_refusal,
};
use ::smithy_server_runtime::{Operation, Refused};

/// The parameter error every operation of this surface declares, and the only one of its
/// client errors that is about a VALUE the request carried.
const INVALID_ARGUMENT_EXCEPTION: &str = "InvalidArgumentException";

/// The member a batch operation of this surface carries its entries in, as the model names it
/// (`AcknowledgeQueueRecordsInput$Entries` and its four siblings, each `@length 1..10`).
const ENTRIES: &str = "Entries";

/// The member every request entry of this surface carries its handle in, as the model names it
/// (`AcknowledgeQueueRecordsRequestEntry$ReceiptHandle` and its four siblings, each `@length
/// 1..1024`).
const RECEIPT_HANDLE: &str = "ReceiptHandle";

/// What a batch of this surface should carry at least one of, as its empty-batch sentence names
/// it: the bare noun, so one sentence serves every batch operation of the surface rather than
/// one per request-entry shape.
const ENTRY: &str = "entry";

/// The member every operation of this surface addresses its queue by, as the model names it
/// (`@length 1..2048`, `@pattern ^arn:aws.*:kinesis:.*:\d{12}:queue/\S+$`) — the one spelling of
/// that name, shared with the layer that states the same refusal behind this one
/// ([`crate::state::QUEUE_ARN_PARAMETER`]).
const QUEUE_ARN: &str = crate::state::QUEUE_ARN_PARAMETER;

/// The operations whose parameter bounds are stated as [`INVALID_ARGUMENT_EXCEPTION`]: the
/// QUEUE RECORD surface, which is exactly the set of this service's operations that act on the
/// records of a queue and whose model declares no `ValidationException` (the header's
/// `smithy_query`).
///
/// Keyed by [`Operation::NAME`], the name the generated routing table is keyed by, and checked
/// against the MODEL by the tests below, so an operation that joins or leaves this surface is a
/// test failure rather than a silently wrong error class.
const QUEUE_RECORD_OPERATIONS: &[&str] = &[
    "AcknowledgeDeadLetterQueueRecords",
    "AcknowledgeQueueRecords",
    "ReceiveDeadLetterQueueRecords",
    "ReceiveQueueRecords",
    "RestoreDeadLetterQueueRecords",
    "UpdateDeadLetterQueueRecordsVisibility",
    "UpdateQueueRecordsVisibility",
];

/// The operations of that surface that act on a queue's DEAD-LETTER records, whose own layer reads
/// the queue ARN grammar where the live-queue ones leave a value the modelled expression excludes
/// to that expression (the header).
///
/// Keyed by [`Operation::NAME`] like the surface itself, and checked against the MODEL by the
/// tests below — they are exactly the queue record operations whose request shape is the
/// dead-letter one — so an operation that joins or leaves this family is a test failure rather
/// than a refusal silently worded by the other layer.
const DEAD_LETTER_RECORD_OPERATIONS: &[&str] = &[
    "AcknowledgeDeadLetterQueueRecords",
    "ReceiveDeadLetterQueueRecords",
    "RestoreDeadLetterQueueRecords",
    "UpdateDeadLetterQueueRecordsVisibility",
];

/// This service's answer to the parameter bounds `violations` broke on the operation `O`, or
/// `None` when `O` is not of this surface and when the refusal is about no bound stated here —
/// which leaves it to the shared constraint envelope, where every other clause of this service
/// lives.
///
/// The FIRST bound of this surface the walk reported decides the sentence: one sentence names
/// one parameter, so a request breaking two is answered for the one the walk reached first,
/// which is the order the input shape declares its members in.
pub(super) fn refusal<O: Operation>(violations: &[Violation]) -> Option<Refused> {
    if !QUEUE_RECORD_OPERATIONS.contains(&O::NAME) {
        return None;
    }
    let dead_letter = DEAD_LETTER_RECORD_OPERATIONS.contains(&O::NAME);
    let message = violations
        .iter()
        .find_map(|violation| stated(O::INPUT_SCHEMA, violation, dead_letter))?;
    Some(Refused {
        code: INVALID_ARGUMENT_EXCEPTION.to_owned(),
        message,
    })
}

/// The sentence `violation` earns on an input shape of this surface, or `None` when it is about
/// none of the bounds stated here.
///
/// `dead_letter` is whether the operation is one of the DEAD-LETTER family, which decides how much
/// of the queue ARN grammar its own layer names — the one clause of this module that follows the
/// OPERATION rather than the surface (the header).
fn stated(input: &Schema, violation: &Violation, dead_letter: bool) -> Option<String> {
    batch_size(violation)
        .or_else(|| entry_receipt_handle(violation))
        .or_else(|| parameter_range(input, violation))
        .or_else(|| queue_arn_length(violation))
        .or_else(|| queue_arn_grammar(violation, dead_letter))
}

/// The sentence for a batch entry's `ReceiptHandle` the request supplies no usable value for: the
/// one that says the request must carry the parameter, where it carried NO value for it — absent,
/// or present and empty, which supplies none — and the length requirement the value had to
/// satisfy, with the value withheld, where it carried one outside the member's own `@length`.
///
/// The member is named as the API reaches it — the batch member, then the entry member — because
/// the position a violation carries names the ELEMENT the value sat in (`entries.1.member
/// .receiptHandle`), which is a fact of one request rather than of the parameter the bound belongs
/// to. The value is not echoed for the same reason the queue ARN's length refusal withholds its
/// value ([`queue_arn_length`]): it is the one thing about the request already known to be outside
/// the length it may be quoted at.
///
/// Holds for either end of that `@length` and for every batch operation of the surface, since all
/// five declare the member the same way. `None` for every other member inside an entry.
fn entry_receipt_handle(violation: &Violation) -> Option<String> {
    let positioned_in_entry = violation
        .path
        .strip_prefix(&format!("{}.", path::member(ENTRIES)))?
        .ends_with(&format!(".{}", path::member(RECEIPT_HANDLE)));
    if !positioned_in_entry {
        return None;
    }
    let parameter = format!("{ENTRIES}.{RECEIPT_HANDLE}");
    // A REQUIRED member the request carried no value for is not a value outside a bound: a member
    // that is absent, and one carrying the empty value, alike supply none, so both earn the
    // sentence that names the parameter the request has to carry.
    if supplies_no_value(violation) {
        return Some(absent_parameter_refusal(&parameter));
    }
    let requirement = length_requirement(&violation.kind)?;
    Some(withheld_parameter_value_refusal(&parameter, &requirement))
}

/// Whether `violation` is about a member the request supplied NO value for: one absent from the
/// request, and one present with the empty value, which carries nothing to check a bound against.
fn supplies_no_value(violation: &Violation) -> bool {
    matches!(violation.kind, ViolationKind::MissingRequiredMember)
        || violation.value.as_deref().is_none_or(str::is_empty)
}

/// How this surface states that the request has to carry a parameter it supplied no value for:
/// the member as the API spells it, and nothing of the request.
fn absent_parameter_refusal(parameter: &str) -> String {
    format!("The request must contain the parameter {parameter}.")
}

/// The sentence for a `QueueARN` the member's own `@pattern` excludes, on an operation of the
/// DEAD-LETTER family, whose own parameter layer owns the queue ARN grammar: the part of that
/// grammar the value breaks, with the value withheld
/// ([`crate::state::queue_arn_value_refusal`]).
///
/// `None` on the live-queue family, whose layer reads no queue ARN grammar at all, and `None` for
/// a value no ARN of this service can be read out of: both keep the shared constraint envelope,
/// which names the member and the expression it had to match.
fn queue_arn_grammar(violation: &Violation, dead_letter: bool) -> Option<String> {
    if !dead_letter || violation.path != path::member(QUEUE_ARN) {
        return None;
    }
    if !matches!(violation.kind, ViolationKind::Pattern(_)) {
        return None;
    }
    crate::state::queue_arn_value_refusal(violation.value.as_deref()?)
}

/// The requirement clause a value outside a member's own `@length` earns: the bound it missed,
/// stated as the requirement it is. `None` for every other class of violation.
///
/// One clause for every length bound this module states — the queue the request addresses and the
/// record an entry names — so two members' bounds cannot be worded differently.
fn length_requirement(kind: &ViolationKind) -> Option<String> {
    match kind {
        ViolationKind::MaxLength(maximum) => {
            Some(format!("must have length less than or equal to {maximum}."))
        }
        ViolationKind::MinLength(minimum) => Some(format!(
            "must have length greater than or equal to {minimum}."
        )),
        _ => None,
    }
}

/// The sentence for a `QueueARN` outside the member's OWN `@length`: the length requirement the
/// value had to satisfy, with the value withheld.
///
/// The member's length is its own bound, so a value that breaks it is answered for that bound
/// and the value is not echoed: it is the one thing about the request already known to be too
/// long to quote. A value the member's `@pattern` excludes is answered by
/// [`queue_arn_grammar`] on the operations whose own layer reads that grammar and keeps the shared
/// constraint envelope on every other, while an ARN that expression admits and no queue can be
/// resolved by is answered by the HANDLER ([`crate::state::queue_arn_form_refusal`]).
fn queue_arn_length(violation: &Violation) -> Option<String> {
    if violation.path != path::member(QUEUE_ARN) {
        return None;
    }
    let requirement = length_requirement(&violation.kind)?;
    Some(withheld_parameter_value_refusal(QUEUE_ARN, &requirement))
}

/// The sentence for a batch outside the `Entries` member's own `@length`: the count sentence for
/// one carrying too many entries, and the empty-batch sentence for one carrying none.
///
/// `None` for every other member's length and for a batch under a minimum ABOVE one, which is a
/// bound this model declares nowhere (every batch member of the surface is `@length 1..10`) and
/// so a sentence no recording of this service shows: it keeps the clause the walk reported.
fn batch_size(violation: &Violation) -> Option<String> {
    if violation.path != path::member(ENTRIES) {
        return None;
    }
    let carried = list_item_count(violation.value.as_deref()?)?;
    match &violation.kind {
        ViolationKind::MaxLength(maximum) => Some(batch_entry_count_refusal(
            usize::try_from(*maximum).ok()?,
            carried,
        )),
        ViolationKind::MinLength(_) if carried == 0 => Some(empty_batch_refusal(ENTRY)),
        _ => None,
    }
}

/// The sentence for a value outside a ranged parameter of this surface: the value as the request
/// carried it, the member as the API spells it, and the interval the member declares — both
/// bounds, read off the input shape, because the violation carries only the one the value
/// missed.
///
/// Holds for a value under the minimum exactly as for one over the maximum, and for every ranged
/// member of the input rather than the one a report cited. `None` for a member the input shape
/// declares no `@range` for, and for a value nested inside a collection — whose path names the
/// element rather than a member of the input — so a bound broken inside an entry keeps the
/// clause the walk reported it at.
fn parameter_range(input: &Schema, violation: &Violation) -> Option<String> {
    if !matches!(
        violation.kind,
        ViolationKind::MinValue(_) | ViolationKind::MaxValue(_)
    ) {
        return None;
    }
    let range = declared_range(input, &violation.path)?;
    Some(parameter_value_refusal(
        &range.member,
        violation.value.as_deref()?,
        &must_be_between_if_provided(range.min.as_deref()?, range.max.as_deref()?),
    ))
}

#[cfg(test)]
mod tests;
