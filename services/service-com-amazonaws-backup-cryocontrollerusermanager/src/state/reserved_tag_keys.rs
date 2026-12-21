// SPDX-License-Identifier: CC0-1.0

//! The tag keys this service may not store, and the sentences a write that
//! states one is refused with.
//!
//! # The rule this module implements
//!
//! A tag key in the `aws:` namespace is ASSIGNED BY AWS: the prefix is reserved
//! for the tags AWS itself writes, so a caller may not state one, and a request
//! that asks this service to store one is refused before anything is stored
//! rather than persisted into a tag set real AWS would never hold. The model
//! types every tag map of this service as a plain string map
//! (`smithy_query(query="shape", shape="Tags")` and `stringMap`, neither of which
//! declares a key pattern), so the framework's boundary validator admits any key
//! and the rule is stated here instead — ONE reading of which keys are refused,
//! shared by every operation that stores caller-stated tags, so no two of them
//! can disagree about it.
//!
//! The refusal is the parameter-value class those operations declare, and AWS
//! words it in one of two ways, by WHO validated the tags:
//!
//! * the tag-key rule itself, stated over the reserved prefix and nothing of the
//!   request ([`reserved_tag_key_message`]) — the refusal every tag a caller
//!   states for a resource of AWS Backup itself earns;
//! * the AUDIT framework's own tag validation, which states instead which
//!   framework's tags were refused, the account the call was made in, and where
//!   the tagging rules are published ([`invalid_tags_message`]) — the create of
//!   an audit framework is validated by Backup Audit Manager rather than by the
//!   tag-key rule above.
//!
//! The rule binds a CALLER: the namespace is reserved for the tags AWS applies
//! from inside itself, so a request another emulated service made in-process
//! while provisioning a resource on a caller's behalf may carry one
//! ([`TagKeyOrigin`]) — that is how the records a provisioning service keeps
//! about a resource it created reach that resource's tag set.

use super::InvalidParameterValueException;

/// The tag-key namespace AWS reserves for the tags it assigns itself.
pub const RESERVED_TAG_KEY_PREFIX: &str = "aws:";

/// Where the tagging rules a refused tag set breaks are published, which the
/// audit framework's refusal points the caller at.
pub const TAGGING_RULES_URL: &str = "https://docs.aws.amazon.com/general/latest/gr/aws_tagging.html";

/// Whether `key` is in the namespace AWS reserves for itself
/// ([`RESERVED_TAG_KEY_PREFIX`]).
///
/// The prefix is matched however it is CASED: the namespace is AWS's whichever
/// way a caller spells it, so `AWS:` names it exactly as `aws:` does and neither
/// may be stated by a caller. Compared by BYTES rather than by characters, so a
/// key whose first bytes are a multi-byte character is simply not reserved
/// instead of splitting a character. A key that merely CONTAINS the prefix later
/// on is not in the namespace: the reservation is on the prefix.
#[must_use]
pub fn is_reserved_tag_key(key: &str) -> bool {
    key.get(..RESERVED_TAG_KEY_PREFIX.len())
        .is_some_and(|prefix| prefix.eq_ignore_ascii_case(RESERVED_TAG_KEY_PREFIX))
}

/// Who named the tag keys one request carries, which is what decides whether a
/// key in the namespace [`RESERVED_TAG_KEY_PREFIX`] reserves may be stored.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TagKeyOrigin {
    /// A request a CLIENT made. The prefix is reserved for the tags AWS applies
    /// itself, so a key in that namespace is refused.
    Caller,
    /// A request another emulated service made in-process while provisioning a
    /// resource on a caller's behalf — the path the tags AWS applies from inside
    /// itself arrive on, such as the stack-provenance tags CloudFormation
    /// records on every resource it provisions. A key in the reserved namespace
    /// travels on it.
    Service,
}

/// Where the tag keys this request names came from.
///
/// The two are told apart by where the request CAME FROM and by nothing in it:
/// the framework stamps a request a handler sent through its in-process callback
/// with that chain's depth
/// ([`::smithy_server_runtime::CallbackRecursionDepth`], the same stamp
/// [`::service_common::api_call_events::is_plumbing_read`] reads), and a request
/// that arrived from a client carries none. The stamp is a typed request
/// extension of this process, so nothing a client can send — on any socket,
/// signed with any credential — sets it.
///
/// The allowance is on the PATH, not on which key is named: this service cannot
/// tell which service is calling, so a service that takes tags from its own
/// caller and forwards them has to drop the reserved ones itself.
#[must_use]
pub fn tag_key_origin(ctx: &::smithy_server_runtime::OperationContext<'_>) -> TagKeyOrigin {
    if ctx
        .parts()
        .extensions
        .get::<::smithy_server_runtime::CallbackRecursionDepth>()
        .is_some()
    {
        TagKeyOrigin::Service
    } else {
        TagKeyOrigin::Caller
    }
}

/// Whether `keys` holds a key `origin` may not state: one in the reserved
/// namespace stated by a CALLER.
fn states_a_reserved_key<'a, I>(origin: TagKeyOrigin, keys: I) -> bool
where
    I: IntoIterator<Item = &'a str>,
{
    origin == TagKeyOrigin::Caller && keys.into_iter().any(is_reserved_tag_key)
}

/// The sentence AWS states for "a key this call states is one AWS assigns
/// itself" — FIXED text: it states the RULE and the prefix it is about, and
/// nothing of the request, so neither the key it refused nor the resource the
/// tags were for appears in it.
#[must_use]
pub fn reserved_tag_key_message() -> String {
    format!("Invalid tag key, tag keys must not contain reserved prefix \"{RESERVED_TAG_KEY_PREFIX}\"")
}

/// The modelled refusal for a tag set carrying a key a caller may not state, or
/// `None` when every key in it is one this service stores.
///
/// The refusal every operation of this service that stores caller-stated tags
/// answers, APART from the audit framework's create, which is validated by Backup
/// Audit Manager and answers [`rejected_framework_tag_keys`] instead. The caller
/// resolves it BEFORE minting anything, so a refused request leaves the account
/// holding no resource under the name it asked for and no tag in AWS's own
/// namespace.
#[must_use]
pub fn rejected_tag_keys<'a, I>(
    origin: TagKeyOrigin,
    keys: I,
) -> Option<InvalidParameterValueException>
where
    I: IntoIterator<Item = &'a str>,
{
    states_a_reserved_key(origin, keys).then(|| InvalidParameterValueException {
        message: Some(reserved_tag_key_message()),
        ..Default::default()
    })
}

/// The sentence Backup Audit Manager states for "the tags this create states are
/// not tags it will store": fixed text around the framework the tags were for and
/// the account the call was made in, ending in where the rules they break are
/// published.
///
/// `name` is the `FrameworkName` the request carried, so a client that surfaces
/// the refusal can tell WHICH create it belongs to; the account is the one this
/// emulator presents.
#[must_use]
pub fn invalid_tags_message(name: &str) -> String {
    format!(
        "Invalid tags for framework {name} on account {}. Learn more ({TAGGING_RULES_URL}).",
        ::engine::emulator_account_id()
    )
}

/// The modelled refusal for an audit framework create whose tags carry a key a
/// caller may not state, or `None` when every key in it is one this service
/// stores — see [`invalid_tags_message`] for why this one is worded differently
/// from every other operation's.
#[must_use]
pub fn rejected_framework_tag_keys<'a, I>(
    origin: TagKeyOrigin,
    name: &str,
    keys: I,
) -> Option<InvalidParameterValueException>
where
    I: IntoIterator<Item = &'a str>,
{
    states_a_reserved_key(origin, keys).then(|| InvalidParameterValueException {
        message: Some(invalid_tags_message(name)),
        ..Default::default()
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: a key is refused exactly when it OPENS with the namespace AWS
    /// reserves, however that prefix is cased; a key that only contains it later,
    /// or names something merely similar, is a caller's own key.
    #[test]
    fn only_a_key_opening_with_the_reserved_namespace_is_refused() {
        // (case, key, is it reserved?)
        let cases: [(&str, &str, bool); 12] = [
            ("the namespace itself", "aws:", true),
            ("an AWS-assigned key", "aws:cloudformation:stack-name", true),
            ("the upper-case spelling", "AWS:team", true),
            ("a mixed-case spelling", "Aws:Team", true),
            ("a caller's own key", "sim2real", false),
            ("a key naming aws without the colon", "awsteam", false),
            ("the prefix later in the key", "team:aws:owner", false),
            ("a key the prefix is a suffix of", "my-aws:", false),
            ("an empty key", "", false),
            ("a key shorter than the prefix", "aw", false),
            ("a key whose first bytes are multi-byte", "日本:aws", false),
            ("a key that is the prefix with a space", " aws:team", false),
        ];
        for (case, key, reserved) in cases {
            let got = is_reserved_tag_key(key);
            assert_eq!(
                got, reserved,
                "case {case:?}: expected is_reserved_tag_key({key:?}) to be {reserved}, got {got}"
            );
        }
    }

    /// RULE: a set holding any reserved key is refused wherever in the set it
    /// sits, with the sentence that states the rule and nothing of the request.
    #[test]
    fn a_set_holding_a_reserved_key_states_the_rule_and_nothing_of_the_request() {
        // (case, keys, is the set refused?)
        let cases: Vec<(&str, Vec<&str>, bool)> = vec![
            ("no tags at all", vec![], false),
            ("one legal key", vec!["sim2real"], false),
            ("several legal keys", vec!["team", "owner", "stage"], false),
            ("the reserved key alone", vec!["aws:team"], true),
            ("a reserved key after a legal one", vec!["sim2real", "aws:team"], true),
            ("a reserved key before a legal one", vec!["aws:team", "sim2real"], true),
            (
                "a reserved key among several",
                vec!["team", "owner", "AWS:assigned", "stage"],
                true,
            ),
        ];
        for (case, keys, refused) in cases {
            let answered = rejected_tag_keys(TagKeyOrigin::Caller, keys.clone());
            assert_eq!(
                answered.is_some(),
                refused,
                "case {case:?}: expected refused={refused} for {keys:?}, got {answered:?}"
            );
            assert!(
                rejected_tag_keys(TagKeyOrigin::Service, keys.clone()).is_none(),
                "case {case:?}: the namespace is reserved for the tags AWS applies itself, so an \
                 in-process request may state {keys:?}"
            );
            if let Some(refusal) = answered {
                let message = refusal.message.unwrap_or_default();
                assert_eq!(
                    message,
                    "Invalid tag key, tag keys must not contain reserved prefix \"aws:\"",
                    "case {case:?}: expected AWS's tag-key sentence"
                );
                for key in keys {
                    assert!(
                        key == "aws:" || !message.contains(key),
                        "case {case:?}: the sentence echoes no key it refused, got {message:?}"
                    );
                }
            }
        }
    }

    /// RULE: the audit framework's create states instead which framework's tags
    /// were refused and the account the call was made in.
    #[test]
    fn the_framework_create_names_the_framework_and_the_account() {
        let account = ::engine::emulator_account_id();
        for name in ["Audited", "F", "Framework_With_A_Longer_Name_0123456789"] {
            let refusal = rejected_framework_tag_keys(TagKeyOrigin::Caller, name, ["aws:team"])
                .unwrap_or_else(|| panic!("case {name:?}: a reserved key must be refused"));
            assert_eq!(
                refusal.message.as_deref(),
                Some(
                    format!(
                        "Invalid tags for framework {name} on account {account}. Learn more \
                         (https://docs.aws.amazon.com/general/latest/gr/aws_tagging.html)."
                    )
                    .as_str()
                ),
                "case {name:?}: expected Backup Audit Manager's invalid-tags sentence"
            );
            assert!(
                rejected_framework_tag_keys(TagKeyOrigin::Caller, name, ["sim2real"]).is_none(),
                "case {name:?}: a key of the caller's own is stored"
            );
            assert!(
                rejected_framework_tag_keys(TagKeyOrigin::Service, name, ["aws:team"]).is_none(),
                "case {name:?}: an in-process request may state the reserved namespace"
            );
        }
    }
}
