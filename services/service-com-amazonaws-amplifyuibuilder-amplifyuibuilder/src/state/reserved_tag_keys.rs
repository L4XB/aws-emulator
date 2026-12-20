// SPDX-License-Identifier: CC0-1.0

//! The reserved tag-key namespace, who may name a key in it, and the refusal everyone else
//! gets.
//!
//! Every tag key a request of this service carries targets `TagKey`
//! (`smithy_query(query="shape", shape="Tags,TagKeyList,TagKey")`): the KEY shape of the
//! `Tags` map a tag write and each create carry, and the MEMBER shape of the `TagKeyList` a
//! removal names. That shape carries `@pattern("^(?!aws:)[a-zA-Z+-=._:/]+$")`, whose leading
//! negative lookahead makes a key beginning with the reserved prefix UNREPRESENTABLE — Amazon
//! Web Services keeps that namespace for the records services write themselves, and states
//! the reservation as case insensitive, so no spelling of the prefix is a key a CALLER may set
//! or remove.
//!
//! The framework's constraint walk cannot honour that pattern — a negative lookahead is
//! outside the regex dialect it compiles, and a pattern it cannot compile is treated as
//! satisfied rather than as violated — so the rule lives here, in the one place every
//! operation that reads a tag key off a request consults before it touches any state. A
//! caller's request naming a reserved key is refused with the modelled
//! `InvalidParameterException` (400) and NOTHING of it is written — not the offending pair,
//! and not the pairs beside it, since every key is examined before anything is merged.
//!
//! The refusal says WHICH of the two things a caller may not do to a reserved key was asked
//! for ([`RESERVED_TAG_KEY_SET_MESSAGE`], [`RESERVED_TAG_KEY_REMOVE_MESSAGE`]), and nothing
//! else: both sentences are fixed text, naming neither the key nor the resource the call
//! addressed.
//!
//! The reservation is about WHO names the key, not about the key alone: the tags in that
//! namespace EXIST, because AWS's own services write them through no public API — which is how
//! a component, form or theme a CloudFormation stack provisioned carries the three records
//! that service keeps about every resource it provisions. So a tag write is handed
//! [`tag_key_origin`] beside the keys, and a reserved key travels only on the path a client
//! cannot reach.

use crate::ops::types::InvalidParameterException;

/// Which path a tag write arrived on, which is what decides whether a key in the reserved
/// namespace may be written ([`reserved_tag_key_refusal`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TagKeyOrigin {
    /// A request a CLIENT made, arriving from a socket. A key in the reserved namespace is
    /// AWS's own, so such a request may neither set nor remove one.
    Caller,
    /// A request another emulated service made in-process while provisioning or managing a
    /// resource of its own — the path the records AWS writes from inside itself arrive on,
    /// which no client's request can be. A key in the reserved namespace travels on it.
    Service,
}

/// Where the tag keys this request names came from.
///
/// In this emulator one service reaches another ONLY through the in-process callback
/// ([`::smithy_server_runtime::OperationContext::callback`]), so that callback is the inside
/// path, and the signal is the [`::smithy_server_runtime::CallbackRecursionDepth`] request
/// EXTENSION the framework's callback transport stamps on every in-process call. An extension
/// never travels over the wire: nothing a client can send — on any socket, signed with any
/// credential — sets it, so a client's reserved key is refused whatever it carries. It is the
/// same framework signal other service crates read to tell an in-process call from a client's
/// request, so nothing about the transport is reconstructed here.
#[must_use]
pub fn tag_key_origin(ctx: &::smithy_server_runtime::OperationContext<'_>) -> TagKeyOrigin {
    match ctx
        .parts()
        .extensions
        .get::<::smithy_server_runtime::CallbackRecursionDepth>()
    {
        Some(_) => TagKeyOrigin::Service,
        None => TagKeyOrigin::Caller,
    }
}

/// The tag-key prefix Amazon Web Services keeps for the records services write themselves,
/// matched case insensitively — the literal the `TagKey` pattern's negative lookahead names.
pub const RESERVED_TAG_KEY_PREFIX: &str = "aws:";

/// The sentence a request WRITING a tag key in the reserved namespace is refused with.
///
/// ONE fixed literal for the class, like [`crate::state::ENTITY_NAME_NOT_VALID_MESSAGE`] and
/// the other messages of this service: it interpolates nothing from the request — not the key
/// it refused, not the resource the call addressed — so every write naming such a key is
/// refused with the same sentence, which says only which rule was broken.
pub const RESERVED_TAG_KEY_SET_MESSAGE: &str =
    "Invalid tag key. Customers cannot set tag keys starting with aws: (case insensitive)";

/// The sentence a request REMOVING a tag key in the reserved namespace is refused with.
///
/// Its own sentence: setting and removing are two things a caller may not do to a reserved
/// key, and the service says which one was asked for. Fixed text, for the reason
/// [`RESERVED_TAG_KEY_SET_MESSAGE`] is.
pub const RESERVED_TAG_KEY_REMOVE_MESSAGE: &str =
    "Invalid tag key. Customers cannot remove tag keys starting with aws: (case insensitive)";

/// Whether `key` sits in the reserved namespace: it STARTS with
/// [`RESERVED_TAG_KEY_PREFIX`], compared without regard to case.
///
/// The comparison is over BYTES, so a key whose leading bytes are part of a multi-byte
/// character is answered `false` rather than splitting that character.
pub fn is_reserved_tag_key(key: &str) -> bool {
    let prefix = RESERVED_TAG_KEY_PREFIX.as_bytes();
    let bytes = key.as_bytes();
    bytes.len() >= prefix.len() && bytes[..prefix.len()].eq_ignore_ascii_case(prefix)
}

/// The `InvalidParameterException` payload a request naming a reserved tag key is refused
/// with — carrying `message`, the sentence for what that call asked of the namespace — or
/// `None` when the request may name every key `keys` yields.
///
/// `origin` is WHO named the keys ([`tag_key_origin`]): the namespace is reserved against a
/// CALLER, so a request that arrived on the in-process path writes in it unrefused, which is
/// how the records a provisioning service keeps about a resource of its own reach that
/// resource.
///
/// EVERY key the request carries is examined, not only the first: the rule is a property of
/// the key, so a map or a list whose reserved key sits anywhere in it is refused exactly as
/// one whose first key is reserved.
///
/// The keys arrive as a trait object rather than through a generic parameter, so the walk is
/// compiled once for the crate however many operations consult it.
pub fn reserved_tag_key_refusal(
    message: &'static str,
    origin: TagKeyOrigin,
    keys: &mut dyn Iterator<Item = &str>,
) -> Option<InvalidParameterException> {
    if origin == TagKeyOrigin::Service {
        return None;
    }
    for key in keys {
        if is_reserved_tag_key(key) {
            return Some(InvalidParameterException {
                message: Some(message.to_string()),
            });
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The prefix is reserved whatever case it is spelled in, and a key is reserved only
    /// where the prefix is what it STARTS with.
    #[test]
    fn the_reserved_prefix_is_recognised_case_insensitively_and_only_at_the_start() {
        // (key, whether the key is reserved)
        let cases = [
            ("aws:region", true),
            ("AWS:region", true),
            ("Aws:region", true),
            ("aWs:", true),
            ("aws:", true),
            ("aws", false),
            ("awsregion", false),
            ("my-aws:region", false),
            ("env", false),
            ("", false),
            // A key whose leading bytes are part of one multi-byte character is not the
            // prefix, and asking is not allowed to split that character.
            ("ünstable", false),
        ];
        for (key, reserved) in cases {
            assert_eq!(
                is_reserved_tag_key(key),
                reserved,
                "case {key:?}: expected reserved={reserved}, got {}",
                is_reserved_tag_key(key)
            );
            for message in [
                RESERVED_TAG_KEY_SET_MESSAGE,
                RESERVED_TAG_KEY_REMOVE_MESSAGE,
            ] {
                let refusal = reserved_tag_key_refusal(
                    message,
                    TagKeyOrigin::Caller,
                    &mut std::iter::once(key),
                );
                assert_eq!(
                    refusal.is_some(),
                    reserved,
                    "case {key:?} refused with {message:?}: expected a refusal={reserved}, got \
                     {refusal:?}"
                );
                if let Some(refusal) = refusal {
                    assert_eq!(
                        refusal.message.as_deref(),
                        Some(message),
                        "case {key:?}: the refusal must carry that call's sentence, got {:?}",
                        refusal.message
                    );
                }
                // The same key on the in-process path is the records a service writes about
                // a resource of its own, which nothing refuses.
                let inside = reserved_tag_key_refusal(
                    message,
                    TagKeyOrigin::Service,
                    &mut std::iter::once(key),
                );
                assert!(
                    inside.is_none(),
                    "case {key:?} on the in-process path: a service's own record must not be \
                     refused, got {inside:?}"
                );
            }
        }
    }

    /// A reserved key anywhere in the set is refused, and a set carrying none is not.
    #[test]
    fn every_key_of_a_set_is_examined() {
        // (case, the keys, whether the set is refused)
        let cases: [(&str, &[&str], bool); 6] = [
            ("no key at all", &[], false),
            ("one allowed key", &["env"], false),
            ("three allowed keys", &["env", "owner", "tier"], false),
            ("the only key is reserved", &["aws:cost"], true),
            (
                "the last of three keys is reserved",
                &["env", "owner", "AWS:cost"],
                true,
            ),
            (
                "the first of three keys is reserved",
                &["aws:cost", "env", "owner"],
                true,
            ),
        ];
        for (case, keys, refused) in cases {
            let refusal = reserved_tag_key_refusal(
                RESERVED_TAG_KEY_SET_MESSAGE,
                TagKeyOrigin::Caller,
                &mut keys.iter().copied(),
            );
            assert_eq!(
                refusal.is_some(),
                refused,
                "case {case:?}: expected a refusal={refused}, got {refusal:?}"
            );
        }
    }
}
