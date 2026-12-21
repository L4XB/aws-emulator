// SPDX-License-Identifier: CC0-1.0

//! The refusal classes CodeCommit answers with the error TYPE alone.
//!
//! Most of this service's refusals carry a sentence, and the sibling modules here word
//! them. A few classes carry none: the error body names the code and nothing else, with
//! the `message` member the shape models absent from it, even though the model permits
//! one. The classes observed to answer that way are the concurrent-update refusal of a
//! pull request merge (`TipOfSourceReferenceIsDifferentException`), the refusal of a
//! call that names a repository the pull request it addresses does not target
//! (`RepositoryNotAssociatedWithPullRequestException`), and the refusal of an event-type
//! filter outside the modelled enum (`InvalidPullRequestEventTypeException`).
//!
//! A client comparing whole error payloads, or reporting on the message it reads, sees a
//! member the service never sent if one is synthesised here, so every handler raising one
//! of those classes words it with [`unworded_refusal`] — which states the absence once,
//! rather than leaving each call site to look like an oversight.
//!
//! One of those classes is raised BEFORE dispatch, by the request boundary that refuses a
//! value outside a modelled enum (`crate::service::refusal_for`). The renderer there
//! writes the `message` member of every refusal it answers, so the absence can only be
//! expressed as empty content; [`unworded_boundary_refusal`] is that expression, named
//! here beside the other so the two paths cannot drift apart. A client reads the two
//! alike: an absent member and an empty one are both no message to an AWS SDK.

/// What a refusal of one of the classes above carries in its `message` member: nothing
/// at all, so the member is left out of the serialized body.
#[must_use]
pub fn unworded_refusal() -> Option<String> {
    None
}

/// The same absence where the answer is rendered before any handler runs and the member
/// cannot be left out: no message CONTENT.
#[must_use]
pub fn unworded_boundary_refusal() -> String {
    String::new()
}
