// SPDX-License-Identifier: CC0-1.0

//! The RESOLUTION this service's timestamps are written at, read off the wire itself.
//!
//! RULE: every timestamp this service puts on the wire — `SynthesisTask$CreationTime`,
//! `LexiconAttributes$LastModified` and `Voice$CreationTime`, each of them a bare
//! `timestamp` shape that restJson1 writes as an epoch-seconds NUMBER — carries nothing
//! finer than a MILLISECOND: the number a client reads has at most three fractional
//! digits, whatever resolution the host clock the instant was taken off reads.
//!
//! The rule is checked on the SERIALIZED text rather than on a parsed number, because the
//! serialized form is what a client's deserializer sees, and over a TABLE whose rows differ
//! along what the rule generalises over: the member and the operation that reports it, an
//! instant the service minted off its own clock as against one a case fixed, and sub-second
//! remainders of every magnitude — nanoseconds, microseconds, a whole millisecond, none at
//! all.
//!
//! The harness and the readers come from `crate::lexicons_and_speech`, the task fixtures
//! from `crate::support` and the listing reader from `crate::synthesis_tasks`. The suite
//! sits beside the task-creation suite that declares it, because this crate's one test
//! target is rooted at the hand-declared `tests/all.rs`, which a fix may not edit.

use std::time::{Duration, SystemTime};

use bytes::Bytes;

use crate::lexicons_and_speech::{json, pls, Polly};
use crate::support::{fixture_task_id, get_task, seed_task, stored_task};
use crate::synthesis_tasks::list;

/// The most fractional digits a timestamp this service writes may carry: a millisecond is
/// the finest resolution it reports an instant at.
const MAX_FRACTIONAL_DIGITS: usize = 3;

/// The body of `response` as the text a client receives, which is what carries the FORM of
/// every number in it — `serde_json` would already have parsed that form away.
fn body_text(response: &http::Response<Bytes>) -> String {
    String::from_utf8(response.body().to_vec()).expect("a JSON body is UTF-8 text")
}

/// Every value written under `member` in `body`, as the raw token text.
///
/// The scan is deliberately textual: it answers what the bytes of the response say, which
/// is the question this suite asks.
fn wire_values(body: &str, member: &str) -> Vec<String> {
    let key = format!("\"{member}\":");
    let mut values = Vec::new();
    let mut rest = body;
    while let Some(at) = rest.find(&key) {
        let after = &rest[at + key.len()..];
        let value: String = after
            .chars()
            .take_while(|character| !matches!(character, ',' | '}' | ']'))
            .collect();
        values.push(value.trim().to_string());
        rest = after;
    }
    values
}

/// Assert that `value` is written as an epoch-seconds number carrying nothing finer than a
/// millisecond.
fn assert_epoch_seconds_form(case: &str, member: &str, value: &str) {
    assert!(
        !value.is_empty()
            && value.chars().all(|character| {
                character.is_ascii_digit() || character == '.' || character == '-'
            }),
        "case {case:?}: {member} must be a plain epoch-seconds number, got {value:?}"
    );
    assert!(
        value.parse::<f64>().is_ok(),
        "case {case:?}: {member} must parse as a number, got {value:?}"
    );
    let fraction = value.split_once('.').map_or("", |(_, fraction)| fraction);
    assert!(
        fraction.len() <= MAX_FRACTIONAL_DIGITS,
        "case {case:?}: {member} carries {} fractional digits, which is finer than a \
         millisecond, got {value:?}",
        fraction.len()
    );
}

/// The whole milliseconds `value` names, rounded from the number as written.
fn wire_millis(case: &str, member: &str, value: &str) -> i64 {
    let seconds: f64 = value.parse().unwrap_or_else(|_| {
        panic!("case {case:?}: {member} must parse as a number, got {value:?}")
    });
    (seconds * 1_000.0).round() as i64
}

/// The one timestamp written under `member` in `response`, checked for its form and
/// answered as whole milliseconds.
fn only_timestamp(case: &str, member: &str, response: &http::Response<Bytes>) -> i64 {
    assert_eq!(
        response.status(),
        200,
        "case {case:?}: the call must succeed, body {:?}",
        json(response)
    );
    let body = body_text(response);
    let values = wire_values(&body, member);
    assert_eq!(
        values.len(),
        1,
        "case {case:?}: expected exactly one {member} in the body, got {values:?} from \
         {body:?}"
    );
    let value = &values[0];
    assert_epoch_seconds_form(case, member, value);
    wire_millis(case, member, value)
}

/// `at` in whole milliseconds since the epoch — the value the rule says the wire carries
/// for a stored instant.
fn stored_millis(at: SystemTime) -> i64 {
    i64::try_from(
        at.duration_since(SystemTime::UNIX_EPOCH)
            .expect("the fixtures are after the epoch")
            .as_millis(),
    )
    .expect("a fixture instant fits in milliseconds")
}

/// RULE: a task's `CreationTime` is reported at millisecond resolution, by every operation
/// that reports a task, for a creation instant carrying a sub-second remainder of any
/// magnitude.
#[tokio::test]
async fn a_tasks_creation_time_is_written_at_millisecond_resolution() {
    // The remainders the rows fix, from finer than the reported resolution to none at all.
    // Every row shares the whole second, so the cases differ only along the remainder the
    // rule generalises over.
    let remainders: [(&str, u32); 6] = [
        ("one nanosecond", 1),
        ("the host clock's microsecond tail", 274_051_000),
        ("one nanosecond short of a millisecond", 999_999),
        ("a whole millisecond", 651_000_000),
        ("a whole millisecond and a nanosecond tail", 651_000_123),
        ("no remainder at all", 0),
    ];
    let polly = Polly::new();
    // Well inside the retention window, so every row's task is reportable.
    let base = SystemTime::now() - Duration::from_secs(60);
    let whole_second = SystemTime::UNIX_EPOCH
        + Duration::from_secs(
            base.duration_since(SystemTime::UNIX_EPOCH)
                .expect("the test clock is after the epoch")
                .as_secs(),
        );

    for (case, nanos) in remainders {
        let created = whole_second + Duration::from_nanos(u64::from(nanos));
        let task_id = fixture_task_id(&format!("reported-instant-{nanos}"));
        seed_task(&polly, &stored_task(&task_id, created));

        let expected = stored_millis(created);
        let reported = only_timestamp(case, "CreationTime", &get_task(&polly, &task_id).await);
        assert_eq!(
            reported, expected,
            "case {case:?}: GetSpeechSynthesisTask must report the millisecond the task was \
             created in, expected {expected}, got {reported}"
        );
    }

    // The same tasks through the LISTING, which reports them all in one body: every
    // timestamp in it is written in the same form.
    let listed = list(&polly, "").await;
    assert_eq!(
        listed.status(),
        200,
        "the listing must succeed, body {:?}",
        json(&listed)
    );
    let body = body_text(&listed);
    let values = wire_values(&body, "CreationTime");
    assert_eq!(
        values.len(),
        remainders.len(),
        "the listing must report every seeded task, got {values:?}"
    );
    for value in &values {
        assert_epoch_seconds_form("the listing", "CreationTime", value);
    }
}

/// RULE: the same holds for a creation time the SERVICE minted off its own clock — the
/// task-creation response, and every read of the task it created, carry it at millisecond
/// resolution.
#[tokio::test]
async fn a_started_tasks_creation_time_is_written_at_millisecond_resolution() {
    let polly = Polly::new();
    let request = serde_json::json!({
        "Text": "A task started to check the form its creation time is written in.",
        "VoiceId": "Joanna",
        "OutputFormat": "mp3",
        "OutputS3BucketName": "polly-output",
    });
    let started = polly
        .call("POST", "/v1/synthesisTasks", &request.to_string())
        .await;
    let created = only_timestamp("the start call", "CreationTime", &started);
    let task_id = json(&started)["SynthesisTask"]["TaskId"]
        .as_str()
        .unwrap_or_else(|| panic!("no TaskId in {:?}", json(&started)))
        .to_string();

    // The task reads report the same instant in the same form: the cut is the service's one
    // projection of a stored instant, not something the create response does alone.
    let read = only_timestamp(
        "the task read",
        "CreationTime",
        &get_task(&polly, &task_id).await,
    );
    assert_eq!(
        read, created,
        "the task read must report the creation time the start call did, expected {created}, \
         got {read}"
    );
    let listed = only_timestamp("the listing", "CreationTime", &list(&polly, "").await);
    assert_eq!(
        listed, created,
        "the listing must report the creation time the start call did, expected {created}, \
         got {listed}"
    );
}

/// RULE: a lexicon's `LastModified` — the service's other timestamp shape — is written at
/// millisecond resolution too, by both operations that report lexicon attributes.
#[tokio::test]
async fn a_lexicons_last_modified_is_written_at_millisecond_resolution() {
    let polly = Polly::new();
    let stored = polly
        .put_lexicon("ReportedInstant", &pls("ipa", "en-US", 2))
        .await;
    assert_eq!(
        stored.status(),
        200,
        "the lexicon must be stored, body {:?}",
        json(&stored)
    );

    let read = only_timestamp(
        "GetLexicon",
        "LastModified",
        &polly.get_lexicon("ReportedInstant").await,
    );
    let listed = only_timestamp(
        "ListLexicons",
        "LastModified",
        &polly.list_lexicons("").await,
    );
    assert_eq!(
        listed, read,
        "both reports of one lexicon must carry the same instant, expected {read}, got \
         {listed}"
    );
}

/// RULE: a custom voice's `CreationTime` is written at millisecond resolution, by the
/// create call and by both reads of the voice it made.
#[tokio::test]
async fn a_custom_voices_creation_time_is_written_at_millisecond_resolution() {
    let polly = Polly::new();
    let request = serde_json::json!({
        "Name": "ReportedInstant",
        "LanguageCode": "en-US",
        "TermsAccepted": true,
        "VoiceCreationData": {
            "Recordings": [
                { "Format": "wav", "Data": { "S3Url": "s3://polly-recordings/voice.wav" } },
            ],
        },
    });
    let created = polly.call("POST", "/v1/voices", &request.to_string()).await;
    let minted = only_timestamp("CreateVoice", "CreationTime", &created);
    let voice_id = json(&created)["Voice"]["Id"]
        .as_str()
        .unwrap_or_else(|| panic!("no voice Id in {:?}", json(&created)))
        .to_string();

    let read = only_timestamp(
        "GetVoice",
        "CreationTime",
        &polly
            .call("GET", &format!("/v1/voices/{voice_id}"), "")
            .await,
    );
    assert_eq!(
        read, minted,
        "GetVoice must report the creation time CreateVoice did, expected {minted}, got {read}"
    );

    // `DescribeVoices` reports the provided catalog beside the custom voice, and a voice
    // Amazon Polly provides carries no creation time, so the body holds exactly this
    // voice's.
    let described = only_timestamp(
        "DescribeVoices",
        "CreationTime",
        &polly.call("GET", "/v1/voices", "").await,
    );
    assert_eq!(
        described, minted,
        "DescribeVoices must report the creation time CreateVoice did, expected {minted}, got \
         {described}"
    );
}
