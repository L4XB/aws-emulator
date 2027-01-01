// SPDX-License-Identifier: CC0-1.0

//! The ONE refusal a request of this service that would MUTATE a tag in the platform's
//! reserved key namespace earns — a key WRITTEN and a key REMOVED alike.
//!
//! The namespace itself, the casing it is matched in and the sentence the refusal carries are
//! the Chime family's one statement of the rule (`::service_common::chime_tags`), closed the
//! same way at every member; what is stated here is only its projection onto the shape and
//! the `Code` THIS model declares — the same `BadRequestException` (HTTP 400) and the same
//! [`super::BAD_REQUEST_CODE`] every other refusal of a tag write of this crate carries.
//!
//! One function because every route of this crate that carries a caller's tag KEYS asks the
//! same question: the two generic tagging writes (`TagResource`, `UntagResource`) and each
//! create that carries `Tags` (`smithy_query(query="digest")`: `CreateAppInstance`,
//! `CreateAppInstanceUser`, `CreateAppInstanceBot`). A route that did not ask it would admit,
//! at create time, a key the tagging route refuses, and `ListTagsForResource` would then
//! report a reserved key as an ordinary tag.
//!
//! Asked of the WHOLE key list before any state is touched: such a call is all-or-nothing, so
//! an ordinary key sent beside a reserved one is neither written nor removed, and a create
//! carrying one mints no resource at all.

use crate::ops::types::BadRequestException;

/// The sentence that refusal carries, re-exported from the family's one statement of the rule
/// so this crate's handlers and suites name it without spelling a second copy.
///
/// The family's generic tagging routes are served by whichever member a request reached, so
/// the sentence belongs to the family rather than to one member: see
/// `::service_common::chime_tags`.
pub use ::service_common::chime_tags::SYSTEM_TAG_MUTATION_REFUSED;

/// The refusal a request asking for one of `keys` to be written or removed earns, or `None`
/// when every key it names is an ordinary one.
///
/// A payload, not a variant of one operation's error enum: each route declares its own enum
/// over the modelled `BadRequestException` (HTTP 400), so the handler lifts this into its own
/// variant and nothing here needs to know which route is serving the call.
#[must_use]
pub fn system_tag_mutation_refusal<'a, I>(keys: I) -> Option<BadRequestException>
where
    I: IntoIterator<Item = &'a str>,
{
    ::service_common::chime_tags::mutates_a_system_tag(keys).then(|| BadRequestException {
        code: Some(super::BAD_REQUEST_CODE.to_string()),
        message: Some(SYSTEM_TAG_MUTATION_REFUSED.to_string()),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The decision is about the WHOLE list and about the namespace a key BEGINS in, whatever
    /// its casing — and it is the same question for one key and for many.
    #[test]
    fn a_reserved_key_anywhere_in_the_list_refuses_the_whole_list() {
        let cases: &[(&str, &[&str], bool)] = &[
            ("no keys at all", &[], false),
            ("one ordinary key", &["team"], false),
            ("ordinary keys", &["team", "owner", "cost-centre"], false),
            // The namespace is where a key BEGINS: one that merely carries the prefix
            // further along is ordinary (`::service_common::chime_tags`).
            ("the prefix further along", &["team:aws:owner"], false),
            ("the prefix without its colon", &["awsteam"], false),
            ("the reserved namespace", &["aws:owner"], true),
            ("the namespace upper-cased", &["AWS:owner"], true),
            ("the namespace mixed-cased", &["Aws:Owner"], true),
            ("the bare namespace", &["aws:"], true),
            ("a reserved key last", &["team", "aws:owner"], true),
            ("a reserved key first", &["aws:owner", "team"], true),
        ];
        for (case, keys, refused) in cases {
            let refusal = system_tag_mutation_refusal(keys.iter().copied());
            assert_eq!(
                refusal.is_some(),
                *refused,
                "case {case:?} ({keys:?}): expected refused={refused}, got {refusal:?}"
            );
            if let Some(payload) = refusal {
                assert_eq!(
                    payload.code.as_deref(),
                    Some(super::super::BAD_REQUEST_CODE),
                    "case {case:?}: expected the model's BadRequest code, got {:?}",
                    payload.code
                );
                assert_eq!(
                    payload.message.as_deref(),
                    Some(SYSTEM_TAG_MUTATION_REFUSED),
                    "case {case:?}: expected the family's refusal sentence, got {:?}",
                    payload.message
                );
            }
        }
    }
}
