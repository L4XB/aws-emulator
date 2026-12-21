// SPDX-License-Identifier: CC0-1.0

//! How a `resourceArns` member is compared: as the SET of resources it names.
//!
//! The member is "the ARNs of the resources to include in the subscription. Specify one or
//! more supported resources"
//! (`smithy_query(query="doc",shape="CreateSubscriptionInput",member="resourceArns")`), so
//! what it says is WHICH resources a request is about: a subscription covers each named
//! resource once, however the list was ordered or however often it repeated an entry. Two
//! lists naming the same resources are therefore the same member, and a request is told
//! apart from another by the resources it names rather than by the wording of its list.
//!
//! That is ONE rule, so it is computed in one place — [`distinct`], with [`owned`] for a
//! caller that keeps the set and [`names_the_same`] for one that only compares two lists —
//! and every `resourceArns` this service weighs is weighed through it: the
//! `CreateSubscription` request a `clientToken` was minted for
//! ([`super::subscription_identity`]) and the request a changing call's token was given to
//! ([`super::mutation_idempotency`]). Whatever "the same set" comes to mean is then one
//! statement, and the create side and the mutation side cannot answer it two ways — they
//! would otherwise disagree about which lists name the same request, and so about which
//! calls are retries.
//!
//! Entries are compared as the RESOURCES they name rather than as the text they are: a
//! resource field writes its type and its id with either separator AWS uses, so the two
//! spellings name one resource, and the stable order below is over that one reading of each
//! entry ([`super::resource_identity`]) — the same reading the set rules on a request's own
//! list and on a stored subscription's set are answered by.

use super::resource_identity::identity;

/// The resources `resources` names, each once, in a stable order.
pub fn distinct(resources: &[String]) -> Vec<String> {
    let mut names: Vec<String> = resources
        .iter()
        .map(|resource| identity(resource).into_owned())
        .collect();
    names.sort_unstable();
    names.dedup();
    names
}

/// The same set, owned — for a store that keeps the resources a request named for as long
/// as it answers for that request.
pub fn owned(resources: &[String]) -> Vec<String> {
    distinct(resources)
}

/// Whether `left` and `right` name the same resources, whatever order either list is in and
/// however often either repeats an entry.
pub fn names_the_same(left: &[String], right: &[String]) -> bool {
    distinct(left) == distinct(right)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The ARN forms the owning services mint, which the rows below name.
    const DISTRIBUTION: &str = "arn:aws:cloudfront::000000000000:distribution/E1EXAMPLE";
    const WEB_ACL: &str =
        "arn:aws:wafv2:us-east-1:000000000000:global/webacl/acl/11111111-2222-3333-4444-555555555555";
    const HOSTED_ZONE: &str = "arn:aws:route53:::hostedzone/Z1EXAMPLE";
    /// The same hosted zone, written with the other separator AWS writes between a resource
    /// type and its id.
    const HOSTED_ZONE_COLON_FORM: &str = "arn:aws:route53:::hostedzone:Z1EXAMPLE";

    /// `entries`, as the member carries them.
    fn list(entries: &[&str]) -> Vec<String> {
        entries.iter().map(|entry| (*entry).to_string()).collect()
    }

    /// RULE: two lists name the same resources exactly when the sets they name are equal —
    /// the rows differ along the order of the entries, how often one repeats, how many
    /// entries each list carries and which resources they are.
    #[test]
    fn two_lists_name_the_same_resources_when_their_sets_are_equal() {
        // (case, the one list, the other, whether they name the same resources)
        let rows: &[(&str, &[&str], &[&str], bool)] = &[
            ("two empty lists", &[], &[], true),
            ("an empty list against one entry", &[], &[DISTRIBUTION], false),
            ("the identical list", &[DISTRIBUTION, WEB_ACL], &[DISTRIBUTION, WEB_ACL], true),
            ("the other order", &[DISTRIBUTION, WEB_ACL], &[WEB_ACL, DISTRIBUTION], true),
            (
                "one entry repeated",
                &[DISTRIBUTION, WEB_ACL],
                &[WEB_ACL, DISTRIBUTION, WEB_ACL],
                true,
            ),
            (
                "every entry repeated",
                &[DISTRIBUTION, DISTRIBUTION, WEB_ACL, WEB_ACL],
                &[WEB_ACL, DISTRIBUTION],
                true,
            ),
            (
                "one resource more",
                &[DISTRIBUTION, WEB_ACL],
                &[DISTRIBUTION, WEB_ACL, HOSTED_ZONE],
                false,
            ),
            (
                "another resource in place of one",
                &[DISTRIBUTION, WEB_ACL],
                &[DISTRIBUTION, HOSTED_ZONE],
                false,
            ),
            (
                "one entry written with the other separator",
                &[DISTRIBUTION, HOSTED_ZONE],
                &[DISTRIBUTION, HOSTED_ZONE_COLON_FORM],
                true,
            ),
            (
                "one resource named in both separators against that resource once",
                &[HOSTED_ZONE, HOSTED_ZONE_COLON_FORM],
                &[HOSTED_ZONE_COLON_FORM],
                true,
            ),
        ];

        for (case, left, right, expected) in rows {
            let (left, right) = (list(left), list(right));
            let actual = names_the_same(&left, &right);
            assert_eq!(
                actual, *expected,
                "case {case:?}: expected the same set == {expected}, got {actual} for \
                 {left:?} against {right:?}"
            );
            assert_eq!(
                owned(&left) == owned(&right),
                *expected,
                "case {case:?}: the kept set must answer the comparison the same way, got \
                 {:?} against {:?}",
                owned(&left),
                owned(&right)
            );
        }
    }

    /// RULE: the set a list names holds each resource once, in a stable order, whatever
    /// order, repetition and separator spelling the list arrived in.
    #[test]
    fn the_set_holds_each_resource_once_in_a_stable_order() {
        // (case, the entries)
        let rows: &[(&str, &[&str])] = &[
            ("no entries at all", &[]),
            ("one entry", &[DISTRIBUTION]),
            ("entries in order", &[DISTRIBUTION, HOSTED_ZONE, WEB_ACL]),
            ("entries out of order", &[WEB_ACL, DISTRIBUTION, HOSTED_ZONE]),
            (
                "entries out of order and repeated",
                &[WEB_ACL, HOSTED_ZONE, WEB_ACL, DISTRIBUTION, WEB_ACL],
            ),
            (
                "one resource repeated in both separators",
                &[HOSTED_ZONE_COLON_FORM, WEB_ACL, HOSTED_ZONE],
            ),
        ];

        for (case, entries) in rows {
            let entries = list(entries);
            let actual = distinct(&entries);
            let mut expected: Vec<String> = entries
                .iter()
                .map(|entry| super::super::resource_identity::identity(entry).into_owned())
                .collect();
            expected.sort_unstable();
            expected.dedup();
            assert_eq!(
                actual, expected,
                "case {case:?}: expected {expected:?}, got {actual:?}"
            );
            assert!(
                actual.windows(2).all(|pair| pair[0] < pair[1]),
                "case {case:?}: each resource once in a stable order, got {actual:?}"
            );
        }
    }
}
