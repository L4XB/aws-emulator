// SPDX-License-Identifier: CC0-1.0

//! The refusal this service answers a request whose BLOB ID member is absent with,
//! worded in one place for both operations that take one.
//!
//! # The rule
//!
//! `BlobIdRequiredException` is the refusal for a blob id member the request did not
//! send, and the message names that member: a comparison takes TWO blob id members, so
//! which one was left out is the one thing a caller cannot work out from the code
//! alone ([`crate::state::blob_id_required_message`], where this crate words that
//! code). Nothing else of the request reaches the text.
//!
//! A blob id that IS present and does not name a git object is a different refusal
//! and carries a message of its own: `InvalidBlobIdException` naming the rejected
//! value ([`crate::state::invalid_blob_id_message`]), raised by the handler that reads
//! the member, because `ObjectId` carries no modelled constraint and such a value
//! reaches the handler.
//!
//! A member the model marks `@required` never reaches a handler — it is non-`Option`
//! on the generated input shape, so the request is refused while it is being read —
//! which is why this refusal is stated at the request boundary
//! ([`super::EmulatedService::override_refusal`], which this module answers for the
//! blob id members) rather than by either handler.

use smithy_server_runtime::{Refused, Violation, ViolationKind};

/// The members that carry the object name of a blob and that the model marks
/// `@required`: `GetBlob`'s `blobId` and `GetBlobDifferences`'s `afterBlobId`. Every
/// other member of the service that carries an `ObjectId` naming a blob is optional
/// (a comparison's `beforeBlobId`) or belongs to an output, so no request can leave
/// one of those out.
const REQUIRED_BLOB_ID_MEMBERS: &[&str] = &["blobId", "afterBlobId"];

/// The error code the model declares for a blob id a request did not send, which is
/// also the `__type` an SDK maps to its typed exception.
const BLOB_ID_REQUIRED: &str = "BlobIdRequiredException";

/// How this service words `violation` when it is a blob id member the request did not
/// send, or `None` when it is about anything else — in which case the member's own
/// error decides ([`super::refusal_for`]).
pub fn refusal_for(violation: &Violation) -> Option<Refused> {
    let absent_blob_id = matches!(violation.kind, ViolationKind::MissingRequiredMember)
        && REQUIRED_BLOB_ID_MEMBERS.contains(&violation.path.as_str());
    absent_blob_id.then(|| Refused {
        code: BLOB_ID_REQUIRED.to_string(),
        message: crate::state::blob_id_required_message(&violation.path),
    })
}
