// SPDX-License-Identifier: CC0-1.0

//! The username rules themselves, as functions: which usernames a phone number can adopt,
//! which usernames a business name reserves, and when the approval an adopted username
//! waits on falls due.
//!
//! What the three operations ANSWER over the wire is pinned end to end in
//! `tests/all/meta_resource_lookups.rs`, through the real router dispatch.

use std::time::{Duration, SystemTime};

use super::*;
use crate::state::INVALID_PARAMETERS_MESSAGE;

/// RULE: a username is adoptable only when it satisfies every rule the member documents —
/// the modelled length and alphabet, at least one letter, no leading, trailing or doubled
/// period, no `www` lead, and no trailing domain suffix — and its case is not one of them.
///
/// The rows span the class: a value per rule, on both sides of each one, at both published
/// length bounds and one past each.
#[test]
fn an_adoptable_username_satisfies_every_documented_rule() {
    let longest = "a".repeat(MAX_USERNAME_LENGTH);
    let too_long = "a".repeat(MAX_USERNAME_LENGTH + 1);
    let cases: [(&str, &str, bool); 20] = [
        ("letters only", "acme", true),
        ("periods inside", "acme.corp.eu", true),
        ("underscores inside", "acme_corp_eu", true),
        ("digits beside a letter", "a1b2", true),
        // "Usernames are compared without regard to case", and the modelled pattern
        // `^[a-zA-Z0-9._]+$` admits capitals, so a username in capitals is adoptable.
        ("capitals", "AcmeCorp", true),
        ("the shortest the model allows", "ac1", true),
        ("one shorter than the model allows", "ab", false),
        ("the longest the model allows", longest.as_str(), true),
        ("one longer than the model allows", too_long.as_str(), false),
        ("empty", "", false),
        // "It must contain at least one letter".
        ("digits only", "123456", false),
        ("punctuation and digits only", "1._2", false),
        // "can't start or end with a period or contain two consecutive periods".
        ("a leading period", ".acme", false),
        ("a trailing period", "acme.", false),
        ("two consecutive periods", "ac..me", false),
        // "can't start with www".
        ("the www lead", "wwwacme", false),
        ("the www lead with a period", "www.acme", false),
        ("WWW in capitals", "WWW.acme", false),
        // "can't end with a domain suffix such as .com" — and the other generic suffixes
        // that example stands for.
        ("the .com suffix", "acme.com", false),
        ("another domain suffix", "acme.org", false),
    ];
    for (case, value, expected) in cases {
        let actual = is_adoptable_username(value);
        assert_eq!(
            actual, expected,
            "case {case} ({value:?}): expected adoptable={expected}, got {actual}"
        );
        let refused = require_adoptable_username(value);
        assert_eq!(
            refused.is_ok(),
            expected,
            "case {case} ({value:?}): expected the refusal to agree with the rule, got \
             {refused:?}"
        );
        if let Err(refusal) = refused {
            assert_eq!(
                refusal.message.as_deref(),
                Some(INVALID_PARAMETERS_MESSAGE),
                "case {case} ({value:?}): expected the service's parameter refusal, got {:?}",
                refusal.message
            );
        }
    }
}

/// RULE: the transfer action a request names is one of the two the member documents, and a
/// request naming none asks for the default.
#[test]
fn the_transfer_action_is_one_of_the_two_the_member_documents() {
    let cases: [(&str, Option<&str>, Option<TransferAction>); 6] = [
        ("absent", None, Some(TransferAction::Refuse)),
        (
            "the documented default",
            Some(TRANSFER_ACTION_NONE),
            Some(TransferAction::Refuse),
        ),
        (
            "the documented transfer",
            Some(TRANSFER_ACTION_FORCE_TRANSFER),
            Some(TransferAction::Force),
        ),
        ("in capitals", Some("FORCE_TRANSFER"), None),
        ("another word", Some("transfer"), None),
        ("empty", Some(""), None),
    ];
    for (case, value, expected) in cases {
        let actual = transfer_action(value).ok();
        assert_eq!(
            actual, expected,
            "case {case} ({value:?}): expected {expected:?}, got {actual:?}"
        );
    }
}

/// RULE: the usernames reserved for a business portfolio are derived from its business
/// name — its words joined by period, by underscore, and run together — and only the
/// derivations a phone number could adopt are offered, so a name that yields none is
/// reported as the empty list.
///
/// The rows differ along the shape of the name: one word, several, the separators between
/// them, capitals, digits, and a name too long to yield an adoptable username.
#[test]
fn the_reserved_usernames_are_derived_from_the_business_name() {
    let long_name = "waba-01234567890123456789012345678901";
    let cases: [(&str, &str, &[&str]); 7] = [
        ("one word", "Acme", &["acme"]),
        (
            "two words",
            "Acme Corp",
            &["acme.corp", "acme_corp", "acmecorp"],
        ),
        (
            "hyphenated",
            "acme-corp",
            &["acme.corp", "acme_corp", "acmecorp"],
        ),
        (
            "digits in a word",
            "Acme 24",
            &["acme.24", "acme_24", "acme24"],
        ),
        ("no letter at all", "12 34", &[]),
        ("no word at all", "---", &[]),
        // Every derivation of a name this long is past the modelled 35 characters.
        ("too long to derive from", long_name, &[]),
    ];
    for (case, business_name, expected) in cases {
        let actual = username_suggestions(business_name);
        assert_eq!(
            actual, expected,
            "case {case} ({business_name:?}): expected {expected:?}, got {actual:?}"
        );
        for suggestion in &actual {
            assert!(
                is_adoptable_username(suggestion),
                "case {case} ({business_name:?}): every suggestion must be adoptable, got \
                 {suggestion:?}"
            );
        }
    }
}

/// RULE: an adopted username is held for the number — reserved — until the approval it is
/// waiting on falls due on the clock, and approved from that instant on, so no read moves
/// it and every reader sees the same status at the same instant.
#[test]
fn an_adopted_username_is_reserved_until_its_approval_falls_due() {
    let adopted_at = SystemTime::UNIX_EPOCH + Duration::from_secs(1_700_000_000);
    let record = UsernameRecord::adopted("acme.corp".to_string(), adopted_at);
    assert_eq!(
        record.approval_due_at,
        adopted_at + USERNAME_APPROVAL_SPAN,
        "expected the approval to fall due one span after the adoption, got {:?}",
        record.approval_due_at
    );
    let cases: [(&str, SystemTime, &str); 5] = [
        ("at the adoption", adopted_at, USERNAME_STATUS_RESERVED),
        (
            "a moment before the approval falls due",
            record.approval_due_at - Duration::from_millis(1),
            USERNAME_STATUS_RESERVED,
        ),
        (
            "the instant it falls due",
            record.approval_due_at,
            USERNAME_STATUS_APPROVED,
        ),
        (
            "a moment after",
            record.approval_due_at + Duration::from_millis(1),
            USERNAME_STATUS_APPROVED,
        ),
        (
            "long after",
            record.approval_due_at + Duration::from_secs(86_400),
            USERNAME_STATUS_APPROVED,
        ),
    ];
    for (case, now, expected) in cases {
        let actual = record.status_at(now);
        assert_eq!(
            actual, expected,
            "case {case}: expected {expected:?}, got {actual:?}"
        );
    }
}

/// RULE: a username is compared without regard to case, so one username is the same
/// username whatever casing it is written in.
#[test]
fn a_username_is_compared_without_regard_to_case() {
    let cases: [(&str, &str, &str, bool); 5] = [
        ("the same text", "acme.corp", "acme.corp", true),
        ("another casing", "acme.corp", "ACME.Corp", true),
        ("mixed casing", "AcMe_corp", "aCmE_CORP", true),
        ("another username", "acme.corp", "acme_corp", false),
        ("a longer username", "acme", "acmecorp", false),
    ];
    for (case, left, right, expected) in cases {
        let actual = username_key(left) == username_key(right);
        assert_eq!(
            actual, expected,
            "case {case} ({left:?} against {right:?}): expected same={expected}, got {actual}"
        );
    }
}
