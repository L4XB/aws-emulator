// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for WHAT A SYNTHESIS REQUEST'S `VoiceId` NAMES.
//!
//! RULE: on every synthesis path, `VoiceId` identifies a voice of the account and Region
//! the request was signed for — one Amazon Polly provides or one `CreateVoice` made, whose
//! id is outside any published list of voice names — so it is RESOLVED against that state
//! rather than matched against a set of spellings: an id no voice of the Region answers to
//! is `ResourceNotFoundException` (404) naming the voice that was looked for, a custom
//! voice outside the status synthesis requires is `ConflictException` (409) naming it, and
//! a voice that is there is synthesized with.
//!
//! Each test checks that rule over a TABLE that spans the class: every synthesis entry
//! point, and ids that differ in form, in length and in WHY no voice answers to them —
//! never created, created elsewhere, created and deleted, or no custom id at all. The
//! `vc-` id an issue happens to quote is one row.
//!
//! It lives in a file of its own under `tests/all/voice_catalog/` and is declared by
//! `tests/all/voice_catalog.rs`, for the reason that suite's sibling records: this crate
//! still roots its one test target at the hand-declared `tests/all.rs`, which the merge
//! gate refuses any fix to edit, so a new suite is declared by the suite whose subject it
//! extends.

use std::time::{Duration, SystemTime};

use bytes::Bytes;
use serde_json::{json, Value};

use service_com_amazonaws_polly_parrot_v1::ops::start_speech_synthesis_stream::STREAMING_ENGINE;
use service_com_amazonaws_polly_parrot_v1::service::validation::refused_voice_id;
use service_com_amazonaws_polly_parrot_v1::state::{
    service_state, PendingVoiceStatus, VOICE_STATUS_ACTIVE, VOICE_STATUS_PENDING,
};

use crate::lexicons_and_speech::{error_code, header, json as body_of, Polly};

/// The Region the suite signs for unless a case is about another one.
const REGION: &str = "us-east-1";

/// Another Region, for the rows about a voice that exists somewhere else.
const OTHER_REGION: &str = "eu-west-1";

/// The error namespace this service qualifies an error-type header with.
const ERROR_NAMESPACE: &str = "http://polly.amazonaws.com/doc/v1";

/// The `ResourceType` a voice lookup names (`smithy_query(query="shape",
/// shape="ResourceType")` declares `lexicon | voice`).
const VOICE_RESOURCE_TYPE: &str = "voice";

/// The bucket the asynchronous rows write their output to.
const OUTPUT_BUCKET: &str = "polly-output";

/// How long a case waits for a created voice to reach `active`, and how often it looks.
///
/// Driven off what has HAPPENED rather than off one fixed wait, so a slow machine delays a
/// case instead of breaking it; the deadline is far longer than the activation span the
/// service stores.
const ACTIVE_WAIT: Duration = Duration::from_secs(60);
const LOOK_INTERVAL: Duration = Duration::from_millis(25);

/// How far out the activation of a voice a case needs to STAY pending is held: past any
/// lifetime this suite's cases have, so nothing the clock owes that voice falls due while
/// they run.
const HELD_PENDING: Duration = Duration::from_secs(3600);

/// The three entry points that take a `VoiceId`, as the model binds them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Path {
    /// `SynthesizeSpeech` — `POST /v1/speech`.
    Speech,
    /// `StartSpeechSynthesisTask` — `POST /v1/synthesisTasks`.
    Task,
    /// `StartSpeechSynthesisStream` — `POST /v1/synthesisStream`, whose members are
    /// header-bound.
    Stream,
}

impl Path {
    /// The operation's name, for the case label.
    fn operation(self) -> &'static str {
        match self {
            Path::Speech => "SynthesizeSpeech",
            Path::Task => "StartSpeechSynthesisTask",
            Path::Stream => "StartSpeechSynthesisStream",
        }
    }
}

/// Drive `voice_id` through one entry point, signed for `region`, with every other member
/// of the request valid.
///
/// The streamed call carries no action event: its `VoiceId` is resolved before the input
/// stream is read, which is what lets one table cover all three paths.
async fn synthesis_with(
    polly: &Polly,
    region: &str,
    path: Path,
    voice_id: &str,
    engine: &str,
) -> http::Response<Bytes> {
    match path {
        Path::Speech => {
            let body = json!({
                "Text": "hello world",
                "VoiceId": voice_id,
                "OutputFormat": "pcm",
                "Engine": engine,
            });
            polly
                .call_in_region(region, "POST", "/v1/speech", &body.to_string())
                .await
        }
        Path::Task => {
            let body = json!({
                "Text": "hello world",
                "VoiceId": voice_id,
                "OutputFormat": "pcm",
                "Engine": engine,
                "OutputS3BucketName": OUTPUT_BUCKET,
            });
            polly
                .call_in_region(region, "POST", "/v1/synthesisTasks", &body.to_string())
                .await
        }
        Path::Stream => {
            polly
                .call_bytes_in_region(
                    region,
                    "POST",
                    "/v1/synthesisStream",
                    &[
                        ("content-type", "application/vnd.amazon.eventstream"),
                        ("x-amzn-Engine", STREAMING_ENGINE),
                        ("x-amzn-OutputFormat", "pcm"),
                        ("x-amzn-VoiceId", voice_id),
                    ],
                    Vec::new(),
                )
                .await
        }
    }
}

/// `CreateVoice` in `region`, answering the id it minted.
async fn create_voice(polly: &Polly, region: &str, name: &str) -> String {
    let body = json!({
        "Name": name,
        "LanguageCode": "en-US",
        "TermsAccepted": true,
        "VoiceCreationData": {
            "Recordings": [{ "Format": "wav", "Data": { "S3Url": "s3://recordings/one.wav" } }],
        },
    });
    let response = polly
        .call_in_region(region, "POST", "/v1/voices", &body.to_string())
        .await;
    assert_eq!(
        response.status(),
        200,
        "CreateVoice {name:?} must answer, body {:?}",
        body_of(&response)
    );
    body_of(&response)["Voice"]["Id"]
        .as_str()
        .unwrap_or_else(|| panic!("CreateVoice {name:?} must mint an id"))
        .to_string()
}

/// `GetVoice` in `region`.
async fn get_voice(polly: &Polly, region: &str, voice_id: &str) -> http::Response<Bytes> {
    polly
        .call_in_region(region, "GET", &format!("/v1/voices/{voice_id}"), "")
        .await
}

/// Push the activation the clock owes `voice_id` past this case's own lifetime, so a row
/// about the `pending` status cannot race the activation span the service stores.
///
/// The store is reached through the shared engine, the way the task suites seed a record of
/// their own: the voice itself is the one `CreateVoice` made, and only WHEN its owed
/// transition falls due is moved.
fn hold_pending(polly: &Polly, voice_id: &str) {
    let state = service_state(&**polly.engine()).expect("the in-memory engine carries the state");
    let mut store = state.lock();
    let voice = store
        .custom_voice_mut(REGION, voice_id)
        .unwrap_or_else(|| panic!("the created voice {voice_id:?} must be in the store"));
    voice.pending_status = Some(PendingVoiceStatus {
        due_at: SystemTime::now() + HELD_PENDING,
        status: VOICE_STATUS_ACTIVE.to_string(),
        reason: None,
    });
}

/// Poll `GetVoice` until the voice is `active`, looking again rather than waiting a fixed
/// time.
async fn awaited_active(polly: &Polly, region: &str, voice_id: &str) {
    let looks = ACTIVE_WAIT.as_millis() / LOOK_INTERVAL.as_millis();
    let mut reported = Value::Null;
    for _ in 0..looks {
        let response = get_voice(polly, region, voice_id).await;
        assert_eq!(
            response.status(),
            200,
            "the created voice {voice_id:?} must read back, body {:?}",
            body_of(&response)
        );
        reported = body_of(&response)["Voice"].clone();
        if reported["Status"].as_str() == Some(VOICE_STATUS_ACTIVE) {
            return;
        }
        tokio::time::sleep(LOOK_INTERVAL).await;
    }
    panic!("the voice {voice_id:?} never became active, last report {reported}")
}

/// How many synthesis tasks this emulator holds — what tells a refused start call from one
/// that recorded something.
async fn task_count(polly: &Polly) -> usize {
    let response = polly.call("GET", "/v1/synthesisTasks", "").await;
    assert_eq!(
        response.status(),
        200,
        "ListSpeechSynthesisTasks must answer, body {:?}",
        body_of(&response)
    );
    body_of(&response)["SynthesisTasks"]
        .as_array()
        .map_or(0, Vec::len)
}

/// Assert that `response` is the modelled refusal `code` with `status`, naming the voice
/// the request asked for in all three of the shape's required members.
fn refusal_names_the_voice(
    case: &str,
    response: &http::Response<Bytes>,
    status: u16,
    code: &str,
    voice_id: &str,
    message: &str,
) {
    let document = body_of(response);
    assert_eq!(
        response.status(),
        status,
        "case {case:?}: expected HTTP {status}, body {document:?}"
    );
    assert_eq!(
        error_code(response),
        code,
        "case {case:?}: wrong error code, body {document:?}"
    );
    assert_eq!(
        header(response, "x-amzn-errortype"),
        format!("{code}:{ERROR_NAMESPACE}"),
        "case {case:?}: the error-type header must name the modelled shape"
    );
    assert_eq!(
        document["message"].as_str(),
        Some(message),
        "case {case:?}: wrong message, body {document:?}"
    );
    assert_eq!(
        (
            document["resourceId"].as_str(),
            document["resourceType"].as_str()
        ),
        (Some(voice_id), Some(VOICE_RESOURCE_TYPE)),
        "case {case:?}: the refusal must name the voice it looked for, body {document:?}"
    );
}

/// RULE: a `VoiceId` in the accepted domain that names no voice of this account and Region
/// is `ResourceNotFoundException` (404) on every synthesis path, carrying the voice that
/// was looked for in `message`, `resourceId` and `resourceType` — never a request-shape
/// refusal of the value itself.
///
/// The rows differ along the FORM and LENGTH of the id (both bounds of the modelled
/// custom-voice pattern) and along WHY no voice answers to it (never created, created in
/// another Region, created here and deleted), each driven through all three entry points.
#[tokio::test]
async fn a_voice_id_naming_no_voice_is_not_found_on_every_synthesis_path() {
    let polly = Polly::new();

    // A voice that exists in ANOTHER Region, and one created here and then deleted: both
    // are ids this Region holds no voice under, by two different histories.
    let elsewhere = create_voice(&polly, OTHER_REGION, "Elsewhere").await;
    let deleted = create_voice(&polly, REGION, "Deleted").await;
    awaited_active(&polly, REGION, &deleted).await;
    let removed = polly
        .call_in_region(REGION, "DELETE", &format!("/v1/voices/{deleted}"), "")
        .await;
    assert_eq!(
        removed.status(),
        200,
        "the voice must delete, body {:?}",
        body_of(&removed)
    );

    // (case, the id the request names)
    let absent: Vec<(String, String)> = vec![
        // The shortest id the model's `CustomVoiceId` pattern admits, and one at its
        // 32-character maximum.
        ("the shortest custom id".to_string(), "vc-0".to_string()),
        (
            "a custom id at the modelled maximum".to_string(),
            // 32 characters, the maximum `CustomVoiceId` admits: `vc-` and 29 hexadecimal
            // characters.
            "vc-abcdef0123456789abcdef0123456".to_string(),
        ),
        (
            "a custom id nothing was created under".to_string(),
            "vc-fc8e9a6c9a".to_string(),
        ),
        ("a voice of another Region".to_string(), elsewhere.clone()),
        ("a voice that was deleted".to_string(), deleted.clone()),
    ];

    let before = task_count(&polly).await;
    for (label, voice_id) in &absent {
        for path in [Path::Speech, Path::Task, Path::Stream] {
            let case = format!("{} with {label}: {voice_id}", path.operation());
            let response = synthesis_with(&polly, REGION, path, voice_id, STREAMING_ENGINE).await;
            refusal_names_the_voice(
                &case,
                &response,
                404,
                "ResourceNotFoundException",
                voice_id,
                &format!("Voice {voice_id} does not exist"),
            );
        }
    }
    assert_eq!(
        task_count(&polly).await,
        before,
        "a refused start call must record no task"
    );
}

/// RULE: the voices a `VoiceId` may name are the ones Amazon Polly PROVIDES, whose ids the
/// model enumerates, together with the CUSTOM voices of the account, whose ids carry the
/// form the model gives one — so a value in NEITHER domain names no voice the service has
/// and is refused as the value it is: the request-shape `ValidationException` (400) stating
/// the enum's accepted values, rather than a lookup that found nothing.
///
/// The rows are values just outside each half of that domain: a name no provided voice
/// carries, one in the wrong case, and ids that miss the custom-voice form by their prefix,
/// their alphabet, their case or one character past its published maximum.
#[tokio::test]
async fn a_voice_id_outside_the_accepted_domain_is_refused_as_a_value() {
    let polly = Polly::new();

    // (case, the value the request names) — checked against the crate's own statement of
    // the accepted domain, which is what the boundary would have refused them with.
    let outside: [(&str, &str); 7] = [
        ("a name no provided voice carries", "Nobody"),
        ("a provided voice in the wrong case", "joanna"),
        ("the custom prefix with no hexadecimal", "vc-"),
        ("a non-hexadecimal character in a custom id", "vc-0123g"),
        ("upper-case hexadecimal", "vc-ABCDEF"),
        ("the wrong prefix", "v-0123456789"),
        (
            "one character past the modelled maximum",
            "vc-abcdef0123456789abcdef01234567",
        ),
    ];

    let before = task_count(&polly).await;
    for (label, voice_id) in outside {
        let expected = refused_voice_id(voice_id)
            .unwrap_or_else(|| panic!("case {label:?}: {voice_id:?} must be outside the domain"));
        for path in [Path::Speech, Path::Task, Path::Stream] {
            let case = format!("{} with {label}: {voice_id}", path.operation());
            let response = synthesis_with(&polly, REGION, path, voice_id, STREAMING_ENGINE).await;
            let document = body_of(&response);
            assert_eq!(
                response.status(),
                400,
                "case {case:?}: a value outside the domain is a request-shape refusal, \
                 body {document:?}"
            );
            assert_eq!(
                error_code(&response),
                "ValidationException",
                "case {case:?}: wrong error code, body {document:?}"
            );
            assert_eq!(
                document["message"].as_str(),
                Some(expected.as_str()),
                "case {case:?}: wrong message, body {document:?}"
            );
            assert!(
                document.get("resourceId").is_none(),
                "case {case:?}: nothing was looked for, so no resource is named, \
                 body {document:?}"
            );
        }
    }
    assert_eq!(
        task_count(&polly).await,
        before,
        "a refused start call must record no task"
    );
}

/// RULE: a custom voice that is not in the status synthesis requires is
/// `ConflictException` (409) naming it — the voice exists, so the request is a conflict
/// with its state rather than a lookup that found nothing.
#[tokio::test]
async fn a_custom_voice_that_is_not_ready_conflicts_on_every_synthesis_path() {
    let polly = Polly::new();
    let voice_id = create_voice(&polly, REGION, "Pending").await;
    // The create answers with a voice in `pending`, and the clock owes it `active`. The
    // instant it falls due is pushed past this case's own lifetime, so the voice cannot
    // settle between the rows however slowly the host runs them: what the rows are about is
    // the status, not the wait.
    hold_pending(&polly, &voice_id);
    let reported = body_of(&get_voice(&polly, REGION, &voice_id).await)["Voice"].clone();
    assert_eq!(
        reported["Status"].as_str(),
        Some(VOICE_STATUS_PENDING),
        "a voice whose activation is not yet due is still pending, got {reported}"
    );

    let before = task_count(&polly).await;
    for path in [Path::Speech, Path::Task, Path::Stream] {
        let case = format!("{} with a pending voice", path.operation());
        let response = synthesis_with(&polly, REGION, path, &voice_id, STREAMING_ENGINE).await;
        refusal_names_the_voice(
            &case,
            &response,
            409,
            "ConflictException",
            &voice_id,
            "The request conflicts with the current state of the resource. For a custom voice, \
             the voice isn't in the status that the operation requires. Check the status with \
             GetVoice, and then try again.",
        );
    }
    assert_eq!(
        task_count(&polly).await,
        before,
        "a refused start call must record no task"
    );
}

/// RULE: a voice that IS there is synthesized with, whoever created it — the same two
/// entry points serve a custom voice of this Region and a voice Amazon Polly provides.
///
/// The asynchronous row is read back through `GetSpeechSynthesisTask`, so the voice the
/// task records is the voice the request named.
#[tokio::test]
async fn a_voice_of_this_region_is_synthesized_with_whoever_created_it() {
    let polly = Polly::new();
    let custom = create_voice(&polly, REGION, "Narrator").await;
    awaited_active(&polly, REGION, &custom).await;

    // (case, the id, the engine that voice is offered on)
    let rows: [(&str, &str, &str); 2] = [
        ("a custom voice of this Region", custom.as_str(), STREAMING_ENGINE),
        ("a voice Amazon Polly provides", "Joanna", "standard"),
    ];
    for (case, voice_id, engine) in rows {
        let spoken = synthesis_with(&polly, REGION, Path::Speech, voice_id, engine).await;
        assert_eq!(
            spoken.status(),
            200,
            "case {case:?}: SynthesizeSpeech must serve the voice, body {:?}",
            String::from_utf8_lossy(spoken.body())
        );
        assert!(
            !spoken.body().is_empty(),
            "case {case:?}: the answer must carry audio, got {} bytes",
            spoken.body().len()
        );
        assert_eq!(
            header(&spoken, "content-type"),
            "audio/pcm",
            "case {case:?}: wrong content type"
        );

        let started = synthesis_with(&polly, REGION, Path::Task, voice_id, engine).await;
        assert_eq!(
            started.status(),
            200,
            "case {case:?}: StartSpeechSynthesisTask must accept the voice, body {:?}",
            body_of(&started)
        );
        let task = body_of(&started)["SynthesisTask"].clone();
        let task_id = task["TaskId"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: the started task must carry an id"))
            .to_string();
        let read_back = polly
            .call_in_region(REGION, "GET", &format!("/v1/synthesisTasks/{task_id}"), "")
            .await;
        assert_eq!(
            read_back.status(),
            200,
            "case {case:?}: the started task must read back, body {:?}",
            body_of(&read_back)
        );
        assert_eq!(
            body_of(&read_back)["SynthesisTask"]["VoiceId"].as_str(),
            Some(voice_id),
            "case {case:?}: the task must record the voice the request named, body {:?}",
            body_of(&read_back)
        );
    }
}
