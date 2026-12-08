// SPDX-License-Identifier: CC0-1.0

//! WHICH Region a voice event's publication addresses an event destination's client in.
//!
//! RULE: a Region a request supplies reaches the AUTHORITY of the endpoint URL the
//! publication's client is built from, which is the one place a Region is not just data, so
//! every value that can become one — the destination ARN's own Region field and the Region the
//! send was signed for alike — is read as a Region LABEL first (non-empty, at most
//! `service_common::arn::MAX_REGION_LENGTH` characters, only `[a-z0-9-]`), and a value outside
//! that grammar addresses the publication in this service's own default Region instead of at a
//! host the request's text chose.
//!
//! The rows span what the rule generalises over: which of the two values the Region comes from
//! (an ARN that names one, an ARN that names none, a value that is no ARN, an ARN of another
//! vendor), the destination KIND the ARN belongs to (all three), and the FORM of the value —
//! a well-formed label, each character class an authority is delimited by (`/`, `@`, `:`, `?`,
//! `#`, `.`, a space), upper case, the empty string, and both sides of the published length
//! bound.

use service_com_amazonaws_pinpointsmsvoice_pinpointsmsvoice::state::{
    voice_events, DEFAULT_REGION,
};

/// The Region label a well-formed request of this suite is signed for.
const SIGNED_LABEL: &str = "eu-west-1";

/// The account every ARN below names, which is the account this emulator serves.
fn account() -> &'static str {
    engine::emulator_account_id()
}

/// Every value this suite signs a send for that is NOT a Region label, so every one of them
/// has to be read as naming no Region at all.
///
/// The forms come from the grammar `service_common::arn::region_label` states — non-empty, at
/// most `service_common::arn::MAX_REGION_LENGTH` characters, only `[a-z0-9-]` — one row per way
/// a value can leave it, including every character that would re-point or truncate an endpoint
/// URL's authority.
fn regions_that_are_no_label() -> Vec<String> {
    let mut forms: Vec<String> = [
        "a:b",
        "us-east-1:9297",
        "us-east-1/../sms-voice",
        "host@elsewhere",
        "us-east-1?x=1",
        "us-east-1#fragment",
        "us.east.1",
        "us east 1",
        "US-EAST-1",
        "Us-East-1",
        "us_east_1",
        "",
    ]
    .iter()
    .map(|form| (*form).to_string())
    .collect();
    // One character past the longest Region label any AWS endpoint has; the bound itself is
    // asserted to be a label in `the_length_bound_of_a_region_label_is_read_from_both_sides`.
    forms.push("a".repeat(service_common::arn::MAX_REGION_LENGTH + 1));
    forms
}

/// One destination kind: the ARN vendor the publication reads its Region with, and how an ARN
/// of that kind is written.
struct Kind {
    case: &'static str,
    vendor: &'static str,
    /// An ARN of this kind whose Region field is `region`.
    arn: fn(&str, &str) -> String,
}

/// All three kinds a stored event destination can name, each written as that service writes its
/// own resource ARNs.
const KINDS: &[Kind] = &[
    Kind {
        case: "an Amazon SNS topic",
        vendor: voice_events::SNS_VENDOR,
        arn: |region, account| format!("arn:aws:sns:{region}:{account}:voice-events"),
    },
    Kind {
        case: "an Amazon Data Firehose delivery stream",
        vendor: voice_events::FIREHOSE_VENDOR,
        arn: |region, account| {
            format!("arn:aws:firehose:{region}:{account}:deliverystream/voice-events")
        },
    },
    Kind {
        case: "a CloudWatch Logs log group",
        vendor: voice_events::LOGS_VENDOR,
        arn: |region, account| {
            format!("arn:aws:logs:{region}:{account}:log-group:/aws/voice-events")
        },
    },
];

/// RULE: an ARN that names a Region LABEL is reached in that Region, whatever the send was
/// signed for — the destination's own ARN is what says where its target lives.
#[test]
fn a_destination_arn_that_names_a_region_is_reached_in_it() {
    let account = account();
    for kind in KINDS {
        for named in ["us-east-1", "ap-southeast-4", "us-gov-west-1"] {
            let arn = (kind.arn)(named, account);
            for signed_for in std::iter::once(SIGNED_LABEL.to_string())
                .chain(regions_that_are_no_label())
            {
                let addressed = voice_events::endpoint_region(&arn, kind.vendor, &signed_for);
                assert_eq!(
                    addressed, named,
                    "case {:?} in {named:?} signed for {signed_for:?}: expected the ARN's own \
                     Region, got {addressed:?}",
                    kind.case
                );
            }
        }
    }
}

/// RULE: where the ARN names no Region of that vendor, the Region the send was signed for is
/// used — as a LABEL, so a well-formed one is used as signed.
#[test]
fn an_arn_naming_no_region_is_reached_in_the_region_the_send_was_signed_for() {
    let account = account();
    for kind in KINDS {
        // Every way an ARN can name no Region of this kind: a partition-global ARN whose
        // Region field is empty, a Region field outside the label grammar, an ARN of another
        // vendor, and a value that is no ARN at all.
        for (case, arn) in [
            ("a partition-global ARN", (kind.arn)("", account)),
            ("an ARN whose Region field is no label", (kind.arn)("US-EAST-1", account)),
            (
                "an ARN of another vendor",
                format!("arn:aws:states:us-east-1:{account}:stateMachine:voice-events"),
            ),
            ("a value that is no ARN", "voice-events".to_string()),
            ("the empty value", String::new()),
        ] {
            let addressed = voice_events::endpoint_region(&arn, kind.vendor, SIGNED_LABEL);
            assert_eq!(
                addressed, SIGNED_LABEL,
                "case {:?} with {case}: expected the Region the send was signed for, got \
                 {addressed:?}",
                kind.case
            );
        }
    }
}

/// RULE: a Region the send was signed for that is no label names no Region any endpoint has, so
/// the publication is addressed in this service's own default Region — never at the value the
/// request carried.
#[test]
fn a_signing_region_outside_the_label_grammar_falls_back_to_the_default_region() {
    let account = account();
    for kind in KINDS {
        for arn in [
            (kind.arn)("", account),
            (kind.arn)("US-EAST-1", account),
            "voice-events".to_string(),
        ] {
            for signed_for in regions_that_are_no_label() {
                let addressed = voice_events::endpoint_region(&arn, kind.vendor, &signed_for);
                assert_eq!(
                    addressed, DEFAULT_REGION,
                    "case {:?} with {arn:?} signed for {signed_for:?}: expected the default \
                     Region {DEFAULT_REGION:?}, got {addressed:?}",
                    kind.case
                );
            }
        }
    }
}

/// RULE (the invariant the endpoint depends on): whatever a request carries, the value this
/// reading answers is always a Region LABEL, so nothing in it can re-point or truncate the
/// authority of the endpoint URL the client is built from.
#[test]
fn the_region_a_publication_is_addressed_in_is_always_a_region_label() {
    let account = account();
    let mut arns: Vec<String> = Vec::new();
    for kind in KINDS {
        for region in std::iter::once(String::new())
            .chain(std::iter::once("us-east-1".to_string()))
            .chain(regions_that_are_no_label())
        {
            arns.push((kind.arn)(&region, account));
        }
    }
    arns.push("voice-events".to_string());
    arns.push(String::new());
    arns.push("arn:aws:sns".to_string());
    arns.push(format!("arn:aws:sns:us-east-1:{account}"));

    for kind in KINDS {
        for arn in &arns {
            for signed_for in std::iter::once(SIGNED_LABEL.to_string())
                .chain(regions_that_are_no_label())
            {
                let addressed = voice_events::endpoint_region(arn, kind.vendor, &signed_for);
                assert!(
                    service_common::arn::region_label(addressed).is_some(),
                    "case {:?} with {arn:?} signed for {signed_for:?}: every addressed Region \
                     is a Region label, got {addressed:?}",
                    kind.case
                );
            }
        }
    }
}

/// RULE at the published bound: a label of `MAX_REGION_LENGTH` characters is a Region, and one
/// character more is not — read on both the ARN's field and the signing Region.
#[test]
fn the_length_bound_of_a_region_label_is_read_from_both_sides() {
    let account = account();
    let longest = "a".repeat(service_common::arn::MAX_REGION_LENGTH);
    let too_long = "a".repeat(service_common::arn::MAX_REGION_LENGTH + 1);
    for kind in KINDS {
        let at_bound = (kind.arn)(&longest, account);
        let addressed = voice_events::endpoint_region(&at_bound, kind.vendor, SIGNED_LABEL);
        assert_eq!(
            addressed, longest,
            "case {:?}: a Region field of {} characters is a label, got {addressed:?}",
            kind.case,
            service_common::arn::MAX_REGION_LENGTH
        );

        let past_bound = (kind.arn)(&too_long, account);
        let addressed = voice_events::endpoint_region(&past_bound, kind.vendor, SIGNED_LABEL);
        assert_eq!(
            addressed, SIGNED_LABEL,
            "case {:?}: a Region field one character past the bound names no Region, got \
             {addressed:?}",
            kind.case
        );

        let no_region = (kind.arn)("", account);
        let addressed = voice_events::endpoint_region(&no_region, kind.vendor, &longest);
        assert_eq!(
            addressed, longest,
            "case {:?}: a signing Region of {} characters is a label, got {addressed:?}",
            kind.case,
            service_common::arn::MAX_REGION_LENGTH
        );

        let addressed = voice_events::endpoint_region(&no_region, kind.vendor, &too_long);
        assert_eq!(
            addressed, DEFAULT_REGION,
            "case {:?}: a signing Region one character past the bound falls back to \
             {DEFAULT_REGION:?}, got {addressed:?}",
            kind.case
        );
    }
}
