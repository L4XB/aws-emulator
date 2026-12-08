// SPDX-License-Identifier: CC0-1.0

//! What a request's member COLLECTION has to hold, beyond the size the model declares for it.
//!
//! A `@length` the model states is judged by the validating walk before any handler runs. Two
//! requirements of a collection are NOT stated as a length at all, so no clause can express
//! them and the service answers each with a FIXED sentence of its own, carrying nothing of the
//! request:
//!
//! * [`repeated_account_identifiers_message`] — a list whose entries each name a SEPARATE thing
//!   to act on holds each of them once, so a repeated entry is refused rather than acted on
//!   twice;
//! * [`missing_tag_keys_message`] — a removal that names WHAT to remove has nothing to do when
//!   it names none, so an empty list is refused rather than answered as a no-op.

/// The sentence a cross-account read naming one account TWICE is refused with.
///
/// FIXED text for the class: it names neither the account that was repeated nor the member it
/// arrived on, so every such read is refused identically.
pub const REPEATED_ACCOUNT_IDENTIFIERS_MESSAGE: &str =
    "Account identifiers provided in request must be unique!";

/// Why a read's `accountIdentifiers` is refused for naming one account more than once, or
/// `None` for a list whose accounts are distinct.
///
/// `accountIdentifiers` is "the list of accounts to search" (`DescribeLogGroups`), so each
/// entry names ONE account the read covers and an account named twice adds nothing to that
/// list: the read is refused rather than answered over a set the request did not state. A
/// request naming no accounts at all states no such set and is nothing to judge.
///
/// Shared by every read that searches the accounts a request names, so a list one of them
/// refuses cannot be answered by another.
pub fn repeated_account_identifiers_message<'a>(
    account_identifiers: impl IntoIterator<Item = &'a String>,
) -> Option<&'static str> {
    let mut seen = ::std::collections::HashSet::new();
    account_identifiers
        .into_iter()
        .any(|account| !seen.insert(account))
        .then_some(REPEATED_ACCOUNT_IDENTIFIERS_MESSAGE)
}

/// The sentence a tag removal that names no tag key is refused with.
///
/// FIXED text for the class: it names neither the resource nor the member the keys arrived on.
pub const NO_TAG_KEYS_MESSAGE: &str = "No tag keys provided.";

/// Why a tag removal is refused for naming no tag key, or `None` for one that names at least
/// one.
///
/// `UntagResource` "removes one or more tags from the specified resource" and its `tagKeys` are
/// "the list of tag keys to remove from the resource": the call acts on the keys it names, so a
/// request naming none asks for no removal at all and is refused as the incorrectly specified
/// parameter it is. The model admits the empty list (`TagKeyList` is `@length(0, 50)`), which is
/// why the walk lets it through to here.
pub fn missing_tag_keys_message(tag_keys: &[String]) -> Option<&'static str> {
    tag_keys.is_empty().then_some(NO_TAG_KEYS_MESSAGE)
}

#[cfg(test)]
mod tests {
    use super::{
        missing_tag_keys_message, repeated_account_identifiers_message, NO_TAG_KEYS_MESSAGE,
        REPEATED_ACCOUNT_IDENTIFIERS_MESSAGE,
    };

    /// A list of accounts is judged on whether it names one of them twice, wherever the
    /// repetition sits and whatever the accounts are.
    #[test]
    fn a_repeated_account_is_the_only_thing_the_uniqueness_rule_refuses() {
        let account = |id: &str| id.to_string();
        let distinct = [
            ("no accounts", Vec::new()),
            ("one account", vec![account("111122223333")]),
            (
                "two accounts",
                vec![account("111122223333"), account("444455556666")],
            ),
        ];
        for (case, accounts) in distinct {
            let actual = repeated_account_identifiers_message(&accounts);
            assert_eq!(
                actual, None,
                "case {case}: expected no refusal, got {actual:?}"
            );
        }
        let repeated = [
            (
                "the same account twice",
                vec![account("111122223333"), account("111122223333")],
            ),
            (
                "a repetition after another account",
                vec![
                    account("111122223333"),
                    account("444455556666"),
                    account("111122223333"),
                ],
            ),
        ];
        for (case, accounts) in repeated {
            let actual = repeated_account_identifiers_message(&accounts);
            assert_eq!(
                actual,
                Some(REPEATED_ACCOUNT_IDENTIFIERS_MESSAGE),
                "case {case}: expected the uniqueness sentence, got {actual:?}"
            );
        }
    }

    /// A tag removal is refused for naming no key, and for nothing else about the keys it
    /// names.
    #[test]
    fn only_a_removal_naming_no_key_is_refused() {
        let actual = missing_tag_keys_message(&[]);
        assert_eq!(
            actual,
            Some(NO_TAG_KEYS_MESSAGE),
            "case no keys: expected the empty-list sentence, got {actual:?}"
        );
        for (case, keys) in [
            ("one key", vec!["env".to_string()]),
            ("several keys", vec!["env".to_string(), "team".to_string()]),
        ] {
            let actual = missing_tag_keys_message(&keys);
            assert_eq!(
                actual, None,
                "case {case}: expected no refusal, got {actual:?}"
            );
        }
    }
}
