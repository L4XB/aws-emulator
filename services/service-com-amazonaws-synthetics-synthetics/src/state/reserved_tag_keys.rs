// SPDX-License-Identifier: CC0-1.0

//! The reserved tag-key namespace, who may name a key in it, and the refusal everyone else
//! gets.
//!
//! Every tag key a request of this service carries targets `TagKey`
//! (`smithy_query(query="shape", shape="TagKey,TagMap,TagKeyList")`): the KEY shape of the
//! `TagMap` a tag write and each create carry, and the MEMBER shape of the `TagKeyList` a
//! removal names. That shape carries `@pattern("^(?!aws:)[a-zA-Z+-=._:/]+$")`, whose leading
//! negative lookahead makes a key beginning with [`RESERVED_TAG_KEY_PREFIX`] no key at all —
//! Amazon Web Services keeps that namespace for the records its own services write, and the
//! sentence it refuses such a key with states the reservation as case insensitive, so no
//! spelling of the prefix is a key a CALLER may set or remove.
//!
//! The framework's constraint walk cannot honour that pattern — a negative lookahead is
//! outside the regex dialect it compiles, and a pattern it cannot compile is treated as
//! satisfied rather than as violated — so the rule lives here, in the one place the
//! ARN-addressed tag plane consults before it reads or writes any tag state. A caller's
//! request naming a reserved key is refused with the modelled `BadRequestException` (400) and
//! NOTHING of it happens: not the offending key, and not the keys beside it, since every key
//! is examined before the resource is even resolved.
//!
//! The refusal says WHICH of the two things a caller may not do to a reserved key was asked
//! for ([`RESERVED_TAG_KEY_SET_MESSAGE`], [`RESERVED_TAG_KEY_REMOVE_MESSAGE`]) and nothing
//! else: both sentences are fixed text, naming neither the key, nor the member it arrived in,
//! nor the resource the call addressed.
//!
//! The reservation is about WHO names the key, not about the key alone: the tags in that
//! namespace EXIST on canaries and groups, because AWS's own services write them through no
//! public API — which is how a canary another service provisioned carries the records that
//! service keeps about every resource it manages. So the tag plane is handed
//! [`tag_key_origin`] beside the keys, and a reserved key travels only on the in-process path
//! no client can reach.
//!
//! A child module of [`super`] rather than more of that file: the namespace, its two
//! sentences and the path that may write in it are one concern.

use crate::ops::types::BadRequestException;

/// The tag-key prefix Amazon Web Services keeps for the records its own services write —
/// the literal the `TagKey` pattern's negative lookahead excludes, matched however a key
/// cases it ([`is_reserved_tag_key`]).
pub const RESERVED_TAG_KEY_PREFIX: &str = "aws:";

/// The sentence a request WRITING a tag key in the reserved namespace is refused with.
///
/// ALL fixed text: it interpolates nothing from the request — not the key it refused, not the
/// resource the call addressed — so every write naming such a key is refused with the same
/// sentence, which says only which rule was broken and that the namespace is matched without
/// regard to case.
pub const RESERVED_TAG_KEY_SET_MESSAGE: &str =
    "Invalid tag key. Customers cannot set tag keys starting with aws: (case insensitive)";

/// The sentence a request REMOVING a tag key in the reserved namespace is refused with.
///
/// Its own sentence: setting and removing are the two things a caller may not do to a
/// reserved key, and the service says which one was asked for. Fixed text, for the reason
/// [`RESERVED_TAG_KEY_SET_MESSAGE`] is.
pub const RESERVED_TAG_KEY_REMOVE_MESSAGE: &str =
    "Invalid tag key. Customers cannot remove tag keys starting with aws: (case insensitive)";

/// Which path a tag request arrived on, which is what decides whether a key in the reserved
/// namespace may be named ([`reserved_tag_key_refusal`]).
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
/// In this emulator one service reaches another ONLY through the in-process callback, so the
/// signal is the [`::smithy_server_runtime::CallbackRecursionDepth`] request EXTENSION the
/// framework's callback transport stamps on every such call. An extension has no
/// representation on the wire at all: nothing a client sends — on any socket, signed with any
/// credential — sets it, so a client's reserved key is refused whatever it carries.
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

/// Whether `key` sits in the reserved namespace: it STARTS with
/// [`RESERVED_TAG_KEY_PREFIX`], compared without regard to case.
///
/// Only where the key BEGINS with the prefix — a key carrying it anywhere else is a key of
/// the customer's own — and the comparison is over ASCII bytes, so a key whose leading bytes
/// are part of one multi-byte character, and a key shorter than the prefix, carry no prefix
/// at all.
#[must_use]
pub fn is_reserved_tag_key(key: &str) -> bool {
    let prefix = RESERVED_TAG_KEY_PREFIX.as_bytes();
    let bytes = key.as_bytes();
    bytes.len() >= prefix.len() && bytes[..prefix.len()].eq_ignore_ascii_case(prefix)
}

/// The `BadRequestException` payload a request naming a reserved tag key is refused with —
/// carrying `message`, the sentence for what that call asked of the namespace — or `None`
/// when the request may name every key `keys` yields.
///
/// `origin` is WHO named the keys ([`tag_key_origin`]): the namespace is reserved against a
/// CALLER, so a request that arrived on the in-process path names such a key unrefused, which
/// is how the records a provisioning service keeps about a resource of its own reach that
/// resource.
///
/// EVERY key the request carries is examined, not only the first: the rule is a property of
/// the key, so a map or a list whose reserved key sits anywhere in it is refused exactly as
/// one whose first key is reserved.
///
/// The keys arrive as a trait object rather than through a generic parameter, so the walk is
/// compiled once for the crate however many operations consult it.
#[must_use]
pub fn reserved_tag_key_refusal(
    message: &'static str,
    origin: TagKeyOrigin,
    keys: &mut dyn Iterator<Item = &str>,
) -> Option<BadRequestException> {
    if origin == TagKeyOrigin::Service {
        return None;
    }
    for key in keys {
        if is_reserved_tag_key(key) {
            return Some(BadRequestException {
                message: Some(message.to_string()),
            });
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: a key lies in the reserved namespace exactly when it BEGINS with the prefix,
    /// however that prefix is cased — and a CALLER naming one is refused with the sentence
    /// for what it asked, while the in-process path, where AWS's own records are written,
    /// names it unrefused.
    ///
    /// The rows differ along how the prefix is cased, where in the key it sits, how long the
    /// key is beside it, and whether the key's opening characters are ASCII at all. The
    /// prefix is read from the constant, so no row pins a spelling of its own.
    #[test]
    fn a_key_is_reserved_exactly_when_it_begins_with_the_prefix_in_any_case() {
        let prefix = RESERVED_TAG_KEY_PREFIX;
        let letters = prefix.trim_end_matches(':');
        let rows: Vec<(&str, String, bool)> = vec![
            ("the prefix alone", prefix.to_string(), true),
            (
                "the prefix with a record of AWS's own behind it",
                format!("{prefix}cloudformation:stack-name"),
                true,
            ),
            (
                "the prefix in capitals",
                format!("{}owner", prefix.to_uppercase()),
                true,
            ),
            (
                "the prefix with its first letter capitalised",
                format!("A{}owner", &prefix[1..]),
                true,
            ),
            (
                "the prefix cased either way, letter by letter",
                format!("aWs{}owner", &prefix[letters.len()..]),
                true,
            ),
            (
                "the prefix's letters without its separator",
                format!("{letters}-owner"),
                false,
            ),
            (
                "the prefix's letters with another letter before the separator",
                format!("{letters}x:owner"),
                false,
            ),
            (
                "the prefix inside the key rather than at its start",
                format!("team:{prefix}owner"),
                false,
            ),
            (
                "the prefix one character into the key",
                format!("_{prefix}owner"),
                false,
            ),
            (
                "a non-ASCII character where the prefix would start",
                format!("é{prefix}owner"),
                false,
            ),
            ("a key shorter than the prefix", letters[..1].to_string(), false),
            ("the empty key", String::new(), false),
            ("a key of the customer's own", "team".to_string(), false),
        ];
        for (case, key, reserved) in rows {
            let got = is_reserved_tag_key(&key);
            assert_eq!(
                got, reserved,
                "case {case:?}: expected is_reserved_tag_key({key:?}) to be {reserved}, got {got}"
            );
            for message in [
                RESERVED_TAG_KEY_SET_MESSAGE,
                RESERVED_TAG_KEY_REMOVE_MESSAGE,
            ] {
                let refusal = reserved_tag_key_refusal(
                    message,
                    TagKeyOrigin::Caller,
                    &mut std::iter::once(key.as_str()),
                );
                assert_eq!(
                    refusal.is_some(),
                    reserved,
                    "case {case:?} asked with {message:?}: expected a refusal={reserved}, got \
                     {refusal:?}"
                );
                if let Some(refusal) = refusal {
                    assert_eq!(
                        refusal.message.as_deref(),
                        Some(message),
                        "case {case:?}: expected that call's own sentence, got {:?}",
                        refusal.message
                    );
                }
                // The namespace is AWS's own, so the in-process path names every one of
                // these keys unrefused: the reservation is a rule about WHO names the key.
                let inside = reserved_tag_key_refusal(
                    message,
                    TagKeyOrigin::Service,
                    &mut std::iter::once(key.as_str()),
                );
                assert!(
                    inside.is_none(),
                    "case {case:?} on the in-process path: a service's own record must not be \
                     refused, got {inside:?}"
                );
            }
        }
    }

    /// A reserved key ANYWHERE in the set a request names is refused, and a set carrying none
    /// is not — however many keys travel with it.
    #[test]
    fn every_key_of_a_set_is_examined() {
        let rows: [(&str, &[&str], bool); 7] = [
            ("no key at all", &[], false),
            ("one key of the customer's own", &["env"], false),
            ("three keys of the customer's own", &["env", "owner", "tier"], false),
            ("a key merely opening with the prefix's letters", &["awsome"], false),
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
        for (case, keys, refused) in rows {
            let refusal = reserved_tag_key_refusal(
                RESERVED_TAG_KEY_REMOVE_MESSAGE,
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

    /// Both sentences name the namespace they are refused for and nothing of the request,
    /// and they differ only in the thing the call asked of it.
    #[test]
    fn the_two_sentences_name_the_prefix_and_no_value_of_the_request() {
        for message in [
            RESERVED_TAG_KEY_SET_MESSAGE,
            RESERVED_TAG_KEY_REMOVE_MESSAGE,
        ] {
            assert!(
                message.contains(RESERVED_TAG_KEY_PREFIX),
                "expected the sentence to name the prefix it is refused for, got {message:?}"
            );
        }
        assert_ne!(
            RESERVED_TAG_KEY_SET_MESSAGE, RESERVED_TAG_KEY_REMOVE_MESSAGE,
            "expected the write and the removal to say which was asked of the namespace"
        );
    }
}
