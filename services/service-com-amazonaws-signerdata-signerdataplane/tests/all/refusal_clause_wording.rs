// SPDX-License-Identifier: CC0-1.0

//! How this endpoint states a refusal of a value a request carried, end to end over HTTP.
//!
//! Two rules under test:
//!
//! 1. A required member the request supplied NOTHING for is refused by this endpoint's own
//!    validator, in the `Invalid <member>: …` voice it refuses its own rules in — not in
//!    the framework's schema-fact clause, which reports the absence as a constraint on a
//!    `null` value. The one member the model binds a LIST to keeps its own sentence, since
//!    on the query string an absent list and an empty one are the same request — and keeps
//!    it however many other members the request left out beside it, because which sentence
//!    an absent member earns is a fact about that member.
//! 2. A constraint clause QUOTES the value that broke the constraint as the request
//!    carried it, however long that value was — up to the one ceiling every echo is held
//!    to, so no request parameter can make the error body as large as itself. The
//!    framework's own walk renders a long value as a prefix plus `... [<n> bytes]`, which
//!    is wire text AWS never emits.
//!
//! 3. WHICH of those sentences an absent member earns is decided by ONE classification of
//!    the violation — whether the model binds a LIST to the member it names — and every
//!    wording this endpoint has for such a refusal asks that one classification, so the
//!    class a member belongs to cannot depend on how many members the request left out or
//!    on which wording states the refusal.
//!
//! The cases are TABLES. The rows differ along what each rule generalises over: which
//! member supplied nothing and whether it is the list one, how many members supplied
//! nothing at once, and — for the clause — the LENGTH of the refused value walked across
//! the framework's own echo ceiling and the ceiling this endpoint holds an echo to, on both
//! a member the model bounds by LENGTH and one it bounds by PATTERN.

use serde_json::Value;

use crate::revocation_status::{
    base_instant, certificate_hash, job_arn, params, profile_version_arn, timestamp_param,
    Emulator, PLATFORM,
};

/// The framework's own ceiling on the value it renders into a constraint clause
/// (`MAX_ECHOED_VALUE` in `vendor/smithy-schema-server/src/constraints.rs`): past it the
/// walk stores a prefix plus `... [<n> bytes]`, which is what this endpoint restores.
const FRAMEWORK_ECHO_CEILING: usize = 256;

/// The ceiling this endpoint holds ONE restored echo to (`service_common::validation`'s
/// `MAX_RESTORED_ECHO`), written out here so the bytes a client reads are pinned
/// independently of that module's own constant.
const RESTORED_ECHO_CEILING: usize = 16 * 1024;

/// The modelled maximum of an `Arn` member (`smithy_query(query="shape", shape="Arn")`:
/// `@length(min: 20, max: 2048)`), so a value past it is refused by the boundary validator.
const ARN_MAX_LENGTH: usize = 2048;

/// The `message` of a 400 answer.
fn message(body: &Value) -> String {
    body.get("message")
        .and_then(Value::as_str)
        .unwrap_or_else(|| panic!("the refusal must carry a message, got {body}"))
        .to_string()
}

/// A required member the request supplied nothing for is refused in this endpoint's own
/// voice, naming the member.
///
/// One row per required SINGLE-VALUE member, plus the LIST member — which keeps its own
/// sentence — plus the rows where SEVERAL members supplied nothing, which keep the
/// framework's enumerating envelope rather than reading as though one rule applied.
#[tokio::test]
async fn a_member_the_request_supplied_nothing_for_is_refused_in_this_endpoint_voice() {
    let emulator = Emulator::new();
    let profile = profile_version_arn("absent");
    let job = job_arn("absent");
    let hash = certificate_hash("absent");
    let complete = params(
        base_instant(),
        PLATFORM,
        &profile,
        &job,
        std::slice::from_ref(&hash),
    );

    // The model marks all five input members `@required` + `@httpQuery`, and
    // `certificateHashes` is the one it targets at a list
    // (`smithy_query(query="operation", operation="GetRevocationStatus")`).
    let single_value = [
        "signatureTimestamp",
        "platformId",
        "profileVersionArn",
        "jobArn",
    ];
    let list_member = "certificateHashes";

    for omitted in single_value {
        let case = format!("omitted={omitted}");
        let partial: Vec<(&str, String)> = complete
            .iter()
            .filter(|(name, _)| *name != omitted)
            .cloned()
            .collect();
        let (status, body) = emulator.get(&partial).await;
        assert_eq!(
            status, 400,
            "case {case}: expected HTTP 400, got {status} with {body}"
        );
        assert_eq!(
            message(&body),
            format!("Invalid {omitted}: value must not be null"),
            "case {case}: expected this endpoint's absent-member sentence, got {body}"
        );
    }

    // The LIST member keeps the sentence it earns: absent and empty are the same request.
    let without_list: Vec<(&str, String)> = complete
        .iter()
        .filter(|(name, _)| *name != list_member)
        .cloned()
        .collect();
    let (status, body) = emulator.get(&without_list).await;
    assert_eq!(
        status, 400,
        "case omitted={list_member}: expected HTTP 400, got {status} with {body}"
    );
    assert_eq!(
        message(&body),
        format!("{list_member} must not be null or empty"),
        "case omitted={list_member}: expected the list sentence, got {body}"
    );

    // Two members at once, and then every member: a refusal carrying several violations
    // keeps the framework's enumerating envelope, which names each of them.
    for omitted in [
        vec!["signatureTimestamp", "jobArn"],
        single_value.to_vec(),
    ] {
        let case = format!("omitted={omitted:?}");
        let partial: Vec<(&str, String)> = complete
            .iter()
            .filter(|(name, _)| !omitted.contains(name))
            .cloned()
            .collect();
        let (status, body) = emulator.get(&partial).await;
        assert_eq!(
            status, 400,
            "case {case}: expected HTTP 400, got {status} with {body}"
        );
        let stated = message(&body);
        for member in &omitted {
            assert!(
                stated.contains(member),
                "case {case}: expected the envelope to name {member}, got {stated:?}"
            );
        }
        assert!(
            stated.contains("validation error"),
            "case {case}: expected the framework's enumerating envelope, got {stated:?}"
        );
    }
}

/// The LIST member keeps its own sentence when the request left it out ALONGSIDE other
/// required members: which sentence an absent member earns is a fact about THAT member, so a
/// refusal reporting several violations states the list member's own clause inside the
/// framework's enumerating envelope and never claims its value was null.
///
/// The rows span what the rule generalises over: how many members the request left out
/// beside the list one (one, two, four), and WHICH — each of the four single-value members
/// in turn, so no row's answer can be built for one shape.
#[tokio::test]
async fn an_absent_list_member_keeps_its_sentence_beside_other_absent_members() {
    let emulator = Emulator::new();
    let profile = profile_version_arn("mixed");
    let job = job_arn("mixed");
    let hash = certificate_hash("mixed");
    let complete = params(
        base_instant(),
        PLATFORM,
        &profile,
        &job,
        std::slice::from_ref(&hash),
    );

    let list_member = "certificateHashes";
    let rows: Vec<Vec<&str>> = vec![
        vec![list_member, "jobArn"],
        vec![list_member, "signatureTimestamp"],
        vec![list_member, "platformId"],
        vec![list_member, "profileVersionArn"],
        vec![list_member, "signatureTimestamp", "jobArn"],
        vec![
            list_member,
            "signatureTimestamp",
            "platformId",
            "profileVersionArn",
            "jobArn",
        ],
    ];

    for omitted in rows {
        let case = format!("omitted={omitted:?}");
        let partial: Vec<(&str, String)> = complete
            .iter()
            .filter(|(name, _)| !omitted.contains(name))
            .cloned()
            .collect();
        let (status, body) = emulator.get(&partial).await;
        assert_eq!(
            status, 400,
            "case {case}: expected HTTP 400, got {status} with {body}"
        );
        let stated = message(&body);
        assert!(
            stated.contains(&format!("{list_member} must not be null or empty")),
            "case {case}: expected the list member's own sentence, got {stated:?}"
        );
        assert!(
            !stated.contains(&format!("at '{list_member}'")),
            "case {case}: expected no clause asserting the list member carried a value, got \
             {stated:?}"
        );
        assert!(
            stated.starts_with(&format!("{} validation errors detected: ", omitted.len())),
            "case {case}: expected the framework's envelope over {} clauses, got {stated:?}",
            omitted.len()
        );
        // Every OTHER absent member keeps the framework's own clause, which is accurate for
        // it: a single-value member that is absent really was null.
        for member in omitted.iter().filter(|name| **name != list_member) {
            assert!(
                stated.contains(&format!(
                    "Value null at '{member}' failed to satisfy constraint: Member must not be \
                     null"
                )),
                "case {case}: expected the framework's clause for {member}, got {stated:?}"
            );
        }
    }
}

/// A constraint clause quotes the value the request carried AS IT CARRIED IT — no prefix of
/// it — and stops at the one ceiling an echo is held to, so no request parameter can make
/// the error body as large as itself.
///
/// The rows walk the length of the refused value across the framework's own echo ceiling
/// (under it, on it, one byte past it), past the member's modelled maximum, and past the
/// restored-echo ceiling; and they do it on a member the model bounds by LENGTH and on one
/// it bounds by PATTERN, since the clause is the same for both classes.
#[tokio::test]
async fn a_constraint_clause_quotes_the_whole_submitted_value() {
    let emulator = Emulator::new();
    let profile = profile_version_arn("quoted");
    let job = job_arn("quoted");
    let hash = certificate_hash("quoted");

    // (member, the lengths its rows walk, how a value of `length` characters that BREAKS
    // that member's constraint is built). `platformId` targets `PlatformId`, bounded by
    // @pattern ^[a-zA-Z0-9_-]+$ and by no length at all — so a value of ANY length outside
    // that class is a violation, which is what lets its rows walk the echo ceilings
    // themselves. `jobArn` targets `Arn`, bounded by @length(20, 2048) — so only a value
    // past that maximum is a violation, and its rows walk from there.
    type Rows = (&'static str, &'static [usize], fn(usize) -> String);
    let members: [Rows; 2] = [
        (
            "platformId",
            &[
                FRAMEWORK_ECHO_CEILING - 1,
                FRAMEWORK_ECHO_CEILING,
                FRAMEWORK_ECHO_CEILING + 1,
                RESTORED_ECHO_CEILING,
                RESTORED_ECHO_CEILING + 1,
            ],
            |length| format!("{}!", "a".repeat(length.saturating_sub(1))),
        ),
        (
            "jobArn",
            &[
                ARN_MAX_LENGTH + 1,
                ARN_MAX_LENGTH * 2,
                RESTORED_ECHO_CEILING,
                RESTORED_ECHO_CEILING + 1,
            ],
            |length| "x".repeat(length),
        ),
    ];

    for (member, lengths, build) in members {
        for &length in lengths {
            let case = format!("{member} of {length} characters");
            let value = build(length);
            assert_eq!(
                value.len(),
                length,
                "case {case}: the row's value must be {length} characters"
            );
            let request: Vec<(&str, String)> = params(
                base_instant(),
                PLATFORM,
                &profile,
                &job,
                std::slice::from_ref(&hash),
            )
            .into_iter()
            .map(|(name, carried)| {
                if name == member {
                    (name, value.clone())
                } else {
                    (name, carried)
                }
            })
            .collect();

            let (status, body) = emulator.get(&request).await;
            assert_eq!(
                status, 400,
                "case {case}: expected HTTP 400, got {status} with {body}"
            );
            let stated = message(&body);
            assert!(
                stated.contains(member),
                "case {case}: the clause must name the member that carried the value, got \
                 {stated:?}"
            );
            if length <= RESTORED_ECHO_CEILING {
                assert!(
                    stated.contains(&value),
                    "case {case}: the clause must quote the whole value the request carried, \
                     got a message of {} characters",
                    stated.len()
                );
            } else {
                // Past the ceiling the clause states a prefix and the value's size: an
                // error body is never sized by the request.
                assert!(
                    !stated.contains(&value) && stated.len() < value.len(),
                    "case {case}: the clause must be bounded past the echo ceiling, got a \
                     message of {} characters",
                    stated.len()
                );
            }
        }
    }
}

/// The timestamp a request carries is not quoted into a clause by the restoring walk when
/// the request is otherwise valid: a well-formed read still answers 200 with the documented
/// empty list, so the wrapper that restores a clause cannot refuse what the walk accepts.
#[tokio::test]
async fn a_request_that_breaks_no_constraint_is_still_served() {
    let emulator = Emulator::new();
    let profile = profile_version_arn("served");
    let job = job_arn("served");
    let hash = certificate_hash("served");
    let (status, body) = emulator
        .get(&params(
            base_instant(),
            PLATFORM,
            &profile,
            &job,
            std::slice::from_ref(&hash),
        ))
        .await;
    assert_eq!(
        status, 200,
        "a request inside every modelled bound must be served, got {status} with {body}"
    );
    assert_eq!(
        body.get("revokedEntities").and_then(Value::as_array),
        Some(&Vec::new()),
        "nothing named is revoked, so the documented empty list is the answer, got {body}"
    );
}

/// The `signatureTimestamp` of a request whose OTHER member breaks a bound is read first,
/// so the refusal names the member at fault rather than the timestamp — whichever form the
/// timestamp was sent in.
#[tokio::test]
async fn a_timestamp_in_any_form_still_lets_another_member_decide_the_refusal() {
    let emulator = Emulator::new();
    let profile = profile_version_arn("ordering");
    let hash = certificate_hash("ordering");
    let base = timestamp_param(base_instant());
    let epoch_seconds = base_instant()
        .duration_since(std::time::UNIX_EPOCH)
        .expect("the base instant is after the epoch")
        .as_secs()
        .to_string();

    for (case, timestamp) in [
        ("date-time with the Z zone", base.clone()),
        ("epoch seconds", epoch_seconds),
        (
            "date-time with a numeric offset",
            base.replace('Z', "%2B05:30"),
        ),
    ] {
        let request: Vec<(&str, String)> = vec![
            ("signatureTimestamp", timestamp),
            ("platformId", PLATFORM.to_string()),
            ("profileVersionArn", profile.clone()),
            ("jobArn", "short".to_string()),
            ("certificateHashes", hash.clone()),
        ];
        let (status, body) = emulator.get(&request).await;
        assert_eq!(
            status, 400,
            "case {case}: expected HTTP 400, got {status} with {body}"
        );
        assert_eq!(
            message(&body),
            "1 validation error detected: Value 'short' at 'jobArn' failed to satisfy \
             constraint: Member must have length greater than or equal to 20",
            "case {case}: expected the refusal to name the member whose modelled bound the \
             request violated, got {body}"
        );
    }
}

/// The one input member this model targets at a LIST, and the four it targets at a single
/// value: all five are `@required` + `@httpQuery`
/// (`smithy_query(query="operation", operation="GetRevocationStatus")`).
const LIST_MEMBER: &str = "certificateHashes";
const SINGLE_VALUE_MEMBERS: [&str; 4] = [
    "signatureTimestamp",
    "platformId",
    "profileVersionArn",
    "jobArn",
];

/// The sentence a member the model binds a LIST to earns when the request supplied nothing
/// for it: the constraint such a member actually violated, since on the query string an
/// absent list and an empty one are the same request.
fn list_sentence(member: &str) -> String {
    format!("{member} must not be null or empty")
}

/// The framework's own clause for a member whose value really was null — what a
/// single-value member earns inside a refusal reporting several violations.
fn framework_null_clause(member: &str) -> String {
    format!("Value null at '{member}' failed to satisfy constraint: Member must not be null")
}

/// The sentence a SINGLE-VALUE member earns when its absence is the one rule the refusal
/// states: this endpoint's own `Invalid <member>: …` voice.
fn service_absent_sentence(member: &str) -> String {
    format!("Invalid {member}: value must not be null")
}

/// The whole message a refusal carrying ONE absent member states, by that member's class.
fn sentence_alone(member: &str) -> String {
    if member == LIST_MEMBER {
        list_sentence(member)
    } else {
        service_absent_sentence(member)
    }
}

/// The clause an absent member earns INSIDE the framework's enumerating envelope, by that
/// member's class: the list member's own sentence, the framework's clause for a
/// single-value member.
fn clause_beside_others(member: &str) -> String {
    if member == LIST_MEMBER {
        list_sentence(member)
    } else {
        framework_null_clause(member)
    }
}

/// One classification of an absent member — is it a member the model binds a LIST to? —
/// decides the sentence on every wording path this endpoint has for such a refusal.
///
/// The rows span what that classification generalises over, driving each path through the
/// operation: the LIST member omitted on its own (the bare list sentence), each
/// single-value member omitted on its own (the bare `Invalid <member>` sentence), the list
/// member omitted beside one, two and four others (its sentence as one clause of the
/// framework's enumerating envelope), and sets with NO list member among them (the
/// framework's own wording, kept whole). Whatever the row, the classification is a fact
/// about the MEMBER: the list member never earns a clause asserting its value was null,
/// and no single-value member earns the list sentence.
#[tokio::test]
async fn one_classification_of_an_absent_member_decides_every_wording_path() {
    let emulator = Emulator::new();
    let profile = profile_version_arn("classified");
    let job = job_arn("classified");
    let hash = certificate_hash("classified");
    let complete = params(
        base_instant(),
        PLATFORM,
        &profile,
        &job,
        std::slice::from_ref(&hash),
    );

    let mut rows: Vec<Vec<&str>> = vec![vec![LIST_MEMBER]];
    rows.extend(SINGLE_VALUE_MEMBERS.map(|member| vec![member]));
    rows.push(vec![LIST_MEMBER, "jobArn"]);
    rows.push(vec![LIST_MEMBER, "platformId", "signatureTimestamp"]);
    rows.push(vec![
        LIST_MEMBER,
        "signatureTimestamp",
        "platformId",
        "profileVersionArn",
        "jobArn",
    ]);
    rows.push(vec!["platformId", "jobArn"]);
    rows.push(vec![
        "signatureTimestamp",
        "platformId",
        "profileVersionArn",
    ]);

    for omitted in rows {
        let case = format!("omitted={omitted:?}");
        let partial: Vec<(&str, String)> = complete
            .iter()
            .filter(|(name, _)| !omitted.contains(name))
            .cloned()
            .collect();
        let (status, body) = emulator.get(&partial).await;
        assert_eq!(
            status, 400,
            "case {case}: expected HTTP 400, got {status} with {body}"
        );
        let stated = message(&body);
        if let [only] = omitted.as_slice() {
            assert_eq!(
                stated,
                sentence_alone(only),
                "case {case}: expected the sentence {only}'s class earns on its own, got \
                 {stated:?}"
            );
        } else {
            assert!(
                stated.starts_with(&format!("{} validation errors detected: ", omitted.len())),
                "case {case}: expected the framework's envelope over {} clauses, got {stated:?}",
                omitted.len()
            );
            for member in &omitted {
                assert!(
                    stated.contains(&clause_beside_others(member)),
                    "case {case}: expected the clause {member}'s class earns beside others \
                     ({:?}), got {stated:?}",
                    clause_beside_others(member)
                );
            }
        }
        assert!(
            !stated.contains(&framework_null_clause(LIST_MEMBER)),
            "case {case}: expected no clause asserting {LIST_MEMBER} carried a value, got \
             {stated:?}"
        );
        for member in SINGLE_VALUE_MEMBERS {
            assert!(
                !stated.contains(&list_sentence(member)),
                "case {case}: expected the list sentence never stated for the single-value \
                 member {member}, got {stated:?}"
            );
        }
    }
}

/// The clause the model's own constraint on an ENTRY earns for an entry carrying nothing,
/// at the element position `position` (the framework numbers a list's elements from one).
///
/// `CertificateHash` is `@length(min: 1, max: 2048)` in this model
/// (`smithy_query(query="closure", operation="GetRevocationStatus")`), so an entry the
/// request supplied with no characters in it breaks that floor.
fn empty_entry_clause(position: usize) -> String {
    format!(
        "Value '' at '{LIST_MEMBER}.{position}.member' failed to satisfy constraint: Member \
         must have length greater than or equal to 1"
    )
}

/// What a row of [`the_list_member_sentence_is_stated_only_where_the_request_supplied_nothing`]
/// expects of the answer.
enum Answer {
    /// A 400 whose whole `message` is this sentence.
    Refused(String),
    /// A 400 whose `message` carries each of these clauses.
    RefusedWith(Vec<String>),
    /// A 200 answering the documented `revokedEntities` list.
    Served,
}

/// One row of that test: the case it names, the whole query the request carries, and the
/// answer that request earns.
type ListMemberRow = (&'static str, Vec<(&'static str, String)>, Answer);

/// RULE: the `<member> must not be null or empty` sentence belongs to a required
/// query-bound LIST member the request supplied NOTHING for, and that request is the one
/// whose parameter is ABSENT — which matches no route this model publishes, so the
/// sentence is stated by this service's own seam (`src/service.rs`) before any handler
/// runs. A parameter the request DID supply binds at least one element, so it is judged
/// instead by the model's own constraint on an ENTRY and then by this endpoint's rule for
/// what an entry identifies, and never earns that sentence.
///
/// The rows span what the rule generalises over: whether the parameter is on the query
/// string at all, how many members are absent beside it, how many elements a supplied
/// parameter binds, whether an empty element sits beside a well-formed one, and whether a
/// supplied entry breaks the model's floor, this endpoint's identifier band, or nothing at
/// all.
#[tokio::test]
async fn the_list_member_sentence_is_stated_only_where_the_request_supplied_nothing() {
    let emulator = Emulator::new();
    let profile = profile_version_arn("one-copy");
    let job = job_arn("one-copy");
    let hash = certificate_hash("one-copy");
    // Hexadecimal, inside the model's `@length(1, 2048)` on an entry, and outside the
    // band an identifier of a certificate takes — so the entry reaches this endpoint's
    // own rule rather than the boundary walk.
    let short_entry = "ab".repeat(32);
    let complete = params(
        base_instant(),
        PLATFORM,
        &profile,
        &job,
        std::slice::from_ref(&hash),
    );
    let without = |omitted: &[&str]| -> Vec<(&'static str, String)> {
        complete
            .iter()
            .filter(|(name, _)| !omitted.contains(name))
            .cloned()
            .collect()
    };
    let with_entries = |entries: &[String]| -> Vec<(&'static str, String)> {
        params(base_instant(), PLATFORM, &profile, &job, entries)
    };
    let empty = String::new();

    let rows: Vec<ListMemberRow> = vec![
        (
            "the parameter absent",
            without(&[LIST_MEMBER]),
            Answer::Refused(list_sentence(LIST_MEMBER)),
        ),
        (
            "the parameter absent beside a single-value member",
            without(&[LIST_MEMBER, "jobArn"]),
            Answer::RefusedWith(vec![
                list_sentence(LIST_MEMBER),
                framework_null_clause("jobArn"),
            ]),
        ),
        (
            "the parameter supplied with no element in it",
            with_entries(std::slice::from_ref(&empty)),
            Answer::RefusedWith(vec![empty_entry_clause(1)]),
        ),
        (
            "the parameter supplied twice, with no element in either",
            with_entries(&[empty.clone(), empty.clone()]),
            Answer::RefusedWith(vec![empty_entry_clause(1), empty_entry_clause(2)]),
        ),
        (
            "the parameter supplied with an empty element beside a well-formed one",
            with_entries(&[empty.clone(), hash.clone()]),
            Answer::RefusedWith(vec![empty_entry_clause(1)]),
        ),
        (
            "the parameter supplied with an entry outside the identifier band",
            with_entries(std::slice::from_ref(&short_entry)),
            Answer::RefusedWith(vec![format!(
                "Certificate hash {short_entry} must be hexadecimal and between 128 and 256 \
                 bits long"
            )]),
        ),
        (
            "the parameter supplied with a well-formed entry",
            with_entries(std::slice::from_ref(&hash)),
            Answer::Served,
        ),
    ];

    for (case, request, expected) in rows {
        let supplied = request.iter().any(|(name, _)| *name == LIST_MEMBER);
        let (status, body) = emulator.get(&request).await;
        match &expected {
            Answer::Served => {
                assert_eq!(
                    status, 200,
                    "case {case}: expected HTTP 200, got {status} with {body}"
                );
                assert_eq!(
                    body.get("revokedEntities").and_then(Value::as_array),
                    Some(&Vec::new()),
                    "case {case}: nothing named is revoked, so the documented empty list is \
                     the answer, got {body}"
                );
            }
            Answer::Refused(whole) => {
                assert_eq!(
                    status, 400,
                    "case {case}: expected HTTP 400, got {status} with {body}"
                );
                assert_eq!(
                    &message(&body),
                    whole,
                    "case {case}: expected exactly the sentence the absent list member earns, \
                     got {body}"
                );
            }
            Answer::RefusedWith(clauses) => {
                assert_eq!(
                    status, 400,
                    "case {case}: expected HTTP 400, got {status} with {body}"
                );
                let stated = message(&body);
                for clause in clauses {
                    assert!(
                        stated.contains(clause),
                        "case {case}: expected the refusal to carry {clause:?}, got {stated:?}"
                    );
                }
            }
        }
        // The one sentence the rule places: stated for the request that supplied the
        // parameter nothing, and for no request that supplied it.
        let stated = body
            .get("message")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string();
        assert_eq!(
            stated.contains(&list_sentence(LIST_MEMBER)),
            !supplied,
            "case {case}: the sentence {:?} belongs to the request that supplied the \
             parameter nothing (supplied={supplied}), got {stated:?}",
            list_sentence(LIST_MEMBER)
        );
    }
}
