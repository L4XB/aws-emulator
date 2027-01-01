// SPDX-License-Identifier: CC0-1.0

//! End-to-end HTTP coverage of the ORDER a constraint refusal of this service lists an
//! enumerated type's admissible values in.
//!
//! Every case drives the real wire path — `MultiServiceRouter::dispatch` over a restJson1
//! request signed for the `chime` signing name — so what is asserted is the body an AWS SDK
//! client parses, not an internal return value. Each refusal here is decided BEFORE any
//! handler runs, by the framework's own deserialize-then-validate walk, which is the layer
//! whose wording this suite pins.
//!
//! The rule under test: a refusal of a value outside an enumerated type names the values that
//! type admits — `Member must satisfy enum value set: [ … ]` — and lists them in LEXICOGRAPHIC
//! order of the values' own text, not in the order the model declares them. The set is
//! re-ordered and never changed: every declared value is listed exactly once, so a type the
//! model already declares sorted is listed exactly as declared. A client, test fixture or log
//! assertion that matches the refusal sentence for a member reads that order.
//!
//! The table spans the class the rule generalises over rather than the one member the issue
//! recorded: which operation refuses (a meeting writer, an attendee writer, a transcription
//! starter), how DEEP the offending member sits (a top-level body member, one nested one
//! structure down, one nested two down), how WIDE the value set is (two values, three, four,
//! six, thirteen), whether the declared order already is the listed one (`MeetingFeatureStatus`
//! is declared sorted, `MediaPlacementNetworkType` is declared the other way round), and how
//! many clauses one refusal carries. Two rows carry no enumerated-type violation at all, so
//! what this service re-orders and what it leaves to the framework are both pinned.

use std::sync::Arc;

use serde_json::{json, Value};
use service_com_amazonaws_chimesdkmeetings_chimemeetingssdkservice::EmulatedService;
use smithy_server_runtime::MultiServiceRouter;

/// A SigV4 `Authorization` header whose credential scope names the `chime` signing name this
/// service publishes (`OPERATIONS.md`, `## Wire protocol`). The scope is how the router picks
/// the claiming service; the signature itself is never checked here, since the harness turns
/// request authentication off.
const SIGNED_FOR_CHIME: &str = "AWS4-HMAC-SHA256 \
     Credential=AKIDTESTCHIME/20260101/us-east-1/chime/aws4_request, \
     SignedHeaders=host;x-amz-date, Signature=0000";

/// The wire error code AWS answers a constraint refusal with on a JSON protocol, which is also
/// the one the framework's own pre-dispatch renderer picks: re-ordering a value set changes
/// the MESSAGE and nothing a client branches on.
const CONSTRAINT_REFUSAL_CODE: &str = "ValidationException";

/// A well-formed `GuidString` for the rows whose offending member is not the id in the URI.
const WELL_FORMED_GUID: &str = "0c1d2e3f-4a5b-4c6d-8e9f-0a1b2c3d4e5f";

// The enumerated types this suite drives, each written as the MODEL declares it — the order a
// clause would list them in if it re-used the declaration order. Source:
// `smithy_query(query="shape",shape="MediaPlacementNetworkType,MeetingFeatureStatus,
// VideoResolution,ContentResolution,MediaCapabilities,TranscribeVocabularyFilterMethod,
// TranscribeMedicalSpecialty,TranscribeRegion",
// model_path="services/service-com-amazonaws-chimesdkmeetings-chimemeetingssdkservice/\
// smithy-model/com-amazonaws-chimesdkmeetings-chimemeetingssdkservice.json")`. The listed
// order is DERIVED from each of these below rather than written out, so a row states the rule
// and not one spelling of its result.

/// `MediaPlacementNetworkType` as declared: the network family a meeting's media placement is
/// published for, and the type the recorded refusal this suite exists for names.
const MEDIA_PLACEMENT_NETWORK_TYPE_DECLARED: &[&str] = &["Ipv4Only", "DualStack"];

/// `MeetingFeatureStatus` as declared — a type the model happens to declare in the order a
/// clause lists it, so the row pins that re-ordering changes nothing there.
const MEETING_FEATURE_STATUS_DECLARED: &[&str] = &["AVAILABLE", "UNAVAILABLE"];

/// `VideoResolution` as declared.
const VIDEO_RESOLUTION_DECLARED: &[&str] = &["None", "HD", "FHD"];

/// `ContentResolution` as declared.
const CONTENT_RESOLUTION_DECLARED: &[&str] = &["None", "FHD", "UHD"];

/// `MediaCapabilities` as declared — the type every attendee capability targets.
const MEDIA_CAPABILITIES_DECLARED: &[&str] = &["SendReceive", "Send", "Receive", "None"];

/// `TranscribeVocabularyFilterMethod` as declared.
const TRANSCRIBE_VOCABULARY_FILTER_METHOD_DECLARED: &[&str] = &["remove", "mask", "tag"];

/// `TranscribeMedicalSpecialty` as declared.
const TRANSCRIBE_MEDICAL_SPECIALTY_DECLARED: &[&str] = &[
    "PRIMARYCARE",
    "CARDIOLOGY",
    "NEUROLOGY",
    "ONCOLOGY",
    "RADIOLOGY",
    "UROLOGY",
];

/// `TranscribeRegion` as declared — the widest value set this model carries, and one whose
/// declaration order is a release order rather than any sort.
const TRANSCRIBE_REGION_DECLARED: &[&str] = &[
    "us-east-2",
    "us-east-1",
    "us-west-2",
    "ap-northeast-2",
    "ap-southeast-2",
    "ap-northeast-1",
    "ca-central-1",
    "eu-central-1",
    "eu-west-1",
    "eu-west-2",
    "sa-east-1",
    "auto",
    "us-gov-west-1",
];

/// The emulator under test: ONE shared engine with this service mounted on it, reached the way
/// the production router reaches it.
struct Emulator {
    router: MultiServiceRouter,
}

impl Emulator {
    fn new() -> Self {
        let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::new();
        router.set_request_authentication(false);
        router.register_service(EmulatedService::new(engine));
        Self { router }
    }

    /// Dispatch one request and return its status, its wire error code and its message.
    async fn call(&self, method: &str, path: &str, body: Option<&Value>) -> Reply {
        let payload = body.map_or_else(Vec::new, |value| {
            serde_json::to_vec(value).expect("a request body serializes")
        });
        let request = http::Request::builder()
            .method(method)
            .uri(format!("https://meetings-chime.us-east-1.amazonaws.com{path}"))
            .header("authorization", SIGNED_FOR_CHIME)
            .header("content-type", "application/json")
            .body(bytes::Bytes::from(payload))
            .expect("a well-formed request");

        let response = self.router.dispatch(request).await;
        let status = response.status().as_u16();
        let header_code = response
            .headers()
            .get("x-amzn-errortype")
            .and_then(|value| value.to_str().ok())
            .map(str::to_string);
        let bytes = response.into_body();
        let body: Value = if bytes.is_empty() {
            Value::Null
        } else {
            serde_json::from_slice(&bytes).unwrap_or(Value::Null)
        };
        // restJson1 carries the wire error code in `x-amzn-errortype`; fall back to the body's
        // `__type` so a missing header never reads as "no error code".
        let error_code = header_code.or_else(|| {
            body.get("__type")
                .and_then(Value::as_str)
                .map(|wire| wire.rsplit('#').next().unwrap_or(wire).to_string())
        });
        // The framework's pre-handler refusal carries its sentence in `message`; a handler's
        // own refusal of this service carries it in `Message`. Either is read, so a row cannot
        // pass by answering in the wrong envelope.
        let message = ["message", "Message"]
            .iter()
            .find_map(|member| body.get(*member).and_then(Value::as_str))
            .map(str::to_string);
        Reply {
            status,
            error_code,
            message,
        }
    }
}

/// One response, reduced to what a client branches on.
#[derive(Debug)]
struct Reply {
    status: u16,
    error_code: Option<String>,
    message: Option<String>,
}

/// The order a clause lists `declared` in: the values' own text in lexicographic order.
fn listed(declared: &[&str]) -> Vec<String> {
    let mut values: Vec<String> = declared.iter().map(|value| (*value).to_string()).collect();
    values.sort_unstable();
    values
}

/// The requirement half of a clause about a value outside an enumerated type, over the values
/// that type admits.
fn enum_requirement(declared: &[&str]) -> String {
    format!(
        "Member must satisfy enum value set: [{}]",
        listed(declared).join(", ")
    )
}

/// The clause a refusal states for a member whose submitted value it quotes.
fn clause(value: &str, member: &str, requirement: &str) -> String {
    format!("Value '{value}' at '{member}' failed to satisfy constraint: {requirement}")
}

/// The envelope the clauses of one refusal are joined into: the count, then the clauses.
fn envelope(clauses: &[String]) -> String {
    if clauses.len() == 1 {
        format!("1 validation error detected: {}", clauses[0])
    } else {
        format!(
            "{} validation errors detected: {}",
            clauses.len(),
            clauses.join("; ")
        )
    }
}

/// One wire call and what its refusal must say.
struct Case {
    /// What this row is about, named in every assertion.
    name: &'static str,
    method: &'static str,
    path: String,
    body: Option<Value>,
    /// Every clause the refusal must carry, each in full.
    clauses: Vec<String>,
    /// Text the message must NOT carry — above all a value set listed in the model's
    /// declaration order.
    withheld: Vec<String>,
}

/// Drive one case and assert its refusal.
async fn assert_refused(emulator: &Emulator, case: &Case) {
    let reply = emulator
        .call(case.method, &case.path, case.body.as_ref())
        .await;
    let name = case.name;
    assert_eq!(
        reply.status, 400,
        "case {name:?}: expected HTTP 400, got {} with {:?}",
        reply.status, reply.message
    );
    assert_eq!(
        reply.error_code.as_deref(),
        Some(CONSTRAINT_REFUSAL_CODE),
        "case {name:?}: expected the wire error code {CONSTRAINT_REFUSAL_CODE:?}, got {:?} with \
         {:?}",
        reply.error_code,
        reply.message
    );
    let message = reply.message.clone().unwrap_or_else(|| {
        panic!(
            "case {name:?}: the refusal carried no message, code {:?}",
            reply.error_code
        )
    });
    if case.clauses.len() == 1 {
        let expected = envelope(&case.clauses);
        assert_eq!(
            message, expected,
            "case {name:?}: expected {expected:?}, got {message:?}"
        );
    } else {
        // Several clauses: the ORDER they are joined in is the framework's walk order, which
        // this service does not choose, so the count prefix and every clause are asserted
        // rather than one spelling of their order.
        let prefix = format!("{} validation errors detected: ", case.clauses.len());
        assert!(
            message.starts_with(&prefix),
            "case {name:?}: expected the envelope {prefix:?}, got {message:?}"
        );
        for clause in &case.clauses {
            assert!(
                message.contains(clause),
                "case {name:?}: expected the clause {clause:?}, got {message:?}"
            );
        }
    }
    for withheld in &case.withheld {
        assert!(
            !message.contains(withheld.as_str()),
            "case {name:?}: expected the message to state no {withheld:?}, got {message:?}"
        );
    }
}

/// The listing a clause must NOT carry: the value set in the order the model declares it,
/// which differs from the listed order only for a type the model declares unsorted.
fn declaration_order_listing(declared: &[&str]) -> Vec<String> {
    let declared_listing = format!(
        "enum value set: [{}]",
        declared
            .iter()
            .map(|value| (*value).to_string())
            .collect::<Vec<String>>()
            .join(", ")
    );
    if declared_listing == format!("enum value set: [{}]", listed(declared).join(", ")) {
        // The model declares this type in the listed order, so there is no second spelling to
        // withhold.
        Vec::new()
    } else {
        vec![declared_listing]
    }
}

/// A `CreateMeeting` body whose every other member is well formed, so the member a row breaks
/// is the only one the walk reports.
fn create_meeting_body(extra: Value) -> Value {
    let mut body = json!({
        "ClientRequestToken": "enum-value-set-order-suite",
        "MediaRegion": "us-east-1",
        "ExternalMeetingId": "enum-value-set-order-suite",
    });
    let (Value::Object(target), Value::Object(members)) = (&mut body, extra) else {
        panic!("a CreateMeeting body and its extra members are both JSON objects");
    };
    for (name, value) in members {
        target.insert(name, value);
    }
    body
}

/// RULE: a refusal of a value outside an enumerated type lists the values that type admits in
/// lexicographic order of their own text, whichever operation refused, however deep the
/// member sits and however wide the set is — never in the order the model declares them.
#[tokio::test]
async fn an_enum_value_set_is_listed_in_lexicographic_order() {
    let emulator = Emulator::new();
    let cases = vec![
        Case {
            name: "CreateMeeting: a top-level network family outside its type",
            method: "POST",
            path: "/meetings".to_string(),
            body: Some(create_meeting_body(
                json!({ "MediaPlacementNetworkType": "Ipv6Only" }),
            )),
            clauses: vec![clause(
                "Ipv6Only",
                "mediaPlacementNetworkType",
                &enum_requirement(MEDIA_PLACEMENT_NETWORK_TYPE_DECLARED),
            )],
            withheld: declaration_order_listing(MEDIA_PLACEMENT_NETWORK_TYPE_DECLARED),
        },
        Case {
            name: "CreateMeeting: a feature status one structure down, declared sorted",
            method: "POST",
            path: "/meetings".to_string(),
            body: Some(create_meeting_body(json!({
                "MeetingFeatures": { "Audio": { "EchoReduction": "MAYBE" } },
            }))),
            clauses: vec![clause(
                "MAYBE",
                "meetingFeatures.audio.echoReduction",
                &enum_requirement(MEETING_FEATURE_STATUS_DECLARED),
            )],
            withheld: declaration_order_listing(MEETING_FEATURE_STATUS_DECLARED),
        },
        Case {
            name: "CreateMeeting: a video resolution one structure down",
            method: "POST",
            path: "/meetings".to_string(),
            body: Some(create_meeting_body(json!({
                "MeetingFeatures": { "Video": { "MaxResolution": "8K" } },
            }))),
            clauses: vec![clause(
                "8K",
                "meetingFeatures.video.maxResolution",
                &enum_requirement(VIDEO_RESOLUTION_DECLARED),
            )],
            withheld: declaration_order_listing(VIDEO_RESOLUTION_DECLARED),
        },
        Case {
            name: "CreateMeeting: two enumerated types broken by one request",
            method: "POST",
            path: "/meetings".to_string(),
            body: Some(create_meeting_body(json!({
                "MediaPlacementNetworkType": "Ipv6Only",
                "MeetingFeatures": { "Content": { "MaxResolution": "QHD" } },
            }))),
            clauses: vec![
                clause(
                    "Ipv6Only",
                    "mediaPlacementNetworkType",
                    &enum_requirement(MEDIA_PLACEMENT_NETWORK_TYPE_DECLARED),
                ),
                clause(
                    "QHD",
                    "meetingFeatures.content.maxResolution",
                    &enum_requirement(CONTENT_RESOLUTION_DECLARED),
                ),
            ],
            withheld: [
                declaration_order_listing(MEDIA_PLACEMENT_NETWORK_TYPE_DECLARED),
                declaration_order_listing(CONTENT_RESOLUTION_DECLARED),
            ]
            .concat(),
        },
        Case {
            name: "CreateAttendee: a media capability one structure down",
            method: "POST",
            path: format!("/meetings/{WELL_FORMED_GUID}/attendees"),
            body: Some(json!({
                "ExternalUserId": "enum-value-set-order-suite",
                "Capabilities": {
                    "Audio": "Duplex",
                    "Video": "SendReceive",
                    "Content": "SendReceive",
                },
            })),
            clauses: vec![clause(
                "Duplex",
                "capabilities.audio",
                &enum_requirement(MEDIA_CAPABILITIES_DECLARED),
            )],
            withheld: declaration_order_listing(MEDIA_CAPABILITIES_DECLARED),
        },
        Case {
            name: "StartMeetingTranscription: a filter method two structures down",
            method: "POST",
            path: format!("/meetings/{WELL_FORMED_GUID}/transcription?operation=start"),
            body: Some(json!({
                "TranscriptionConfiguration": {
                    "EngineTranscribeSettings": {
                        "LanguageCode": "en-US",
                        "VocabularyFilterMethod": "delete",
                    },
                },
            })),
            clauses: vec![clause(
                "delete",
                "transcriptionConfiguration.engineTranscribeSettings.vocabularyFilterMethod",
                &enum_requirement(TRANSCRIBE_VOCABULARY_FILTER_METHOD_DECLARED),
            )],
            withheld: declaration_order_listing(TRANSCRIBE_VOCABULARY_FILTER_METHOD_DECLARED),
        },
        Case {
            name: "StartMeetingTranscription: the widest value set this model carries",
            method: "POST",
            path: format!("/meetings/{WELL_FORMED_GUID}/transcription?operation=start"),
            body: Some(json!({
                "TranscriptionConfiguration": {
                    "EngineTranscribeSettings": {
                        "LanguageCode": "en-US",
                        "Region": "mars-central-1",
                    },
                },
            })),
            clauses: vec![clause(
                "mars-central-1",
                "transcriptionConfiguration.engineTranscribeSettings.region",
                &enum_requirement(TRANSCRIBE_REGION_DECLARED),
            )],
            withheld: declaration_order_listing(TRANSCRIBE_REGION_DECLARED),
        },
        Case {
            name: "StartMeetingTranscription: a medical specialty two structures down",
            method: "POST",
            path: format!("/meetings/{WELL_FORMED_GUID}/transcription?operation=start"),
            body: Some(json!({
                "TranscriptionConfiguration": {
                    "EngineTranscribeMedicalSettings": {
                        "LanguageCode": "en-US",
                        "Specialty": "DERMATOLOGY",
                        "Type": "CONVERSATION",
                    },
                },
            })),
            clauses: vec![clause(
                "DERMATOLOGY",
                "transcriptionConfiguration.engineTranscribeMedicalSettings.specialty",
                &enum_requirement(TRANSCRIBE_MEDICAL_SPECIALTY_DECLARED),
            )],
            withheld: declaration_order_listing(TRANSCRIBE_MEDICAL_SPECIALTY_DECLARED),
        },
    ];
    for case in &cases {
        assert_refused(&emulator, case).await;
    }
}

/// RULE (the other half): re-ordering a value set touches the value SET and nothing else. A
/// refusal that breaks another constraint class states no value set at all and keeps the
/// framework's own wording, and a refusal that breaks one class BESIDE an enumerated type
/// keeps it for that clause.
#[tokio::test]
async fn every_other_constraint_class_keeps_its_own_wording() {
    let emulator = Emulator::new();
    let cases = vec![
        Case {
            name: "CreateMeeting: a body member below its length minimum",
            method: "POST",
            path: "/meetings".to_string(),
            body: Some(json!({
                "ClientRequestToken": "enum-value-set-order-suite",
                "MediaRegion": "x",
                "ExternalMeetingId": "enum-value-set-order-suite",
            })),
            clauses: vec![clause(
                "x",
                "mediaRegion",
                "Member must have length greater than or equal to 2",
            )],
            withheld: vec!["enum value set".to_string()],
        },
        Case {
            name: "CreateMeeting: a length violation beside an enumerated-type violation",
            method: "POST",
            path: "/meetings".to_string(),
            body: Some(json!({
                "ClientRequestToken": "enum-value-set-order-suite",
                "MediaRegion": "x",
                "ExternalMeetingId": "enum-value-set-order-suite",
                "MediaPlacementNetworkType": "Ipv6Only",
            })),
            clauses: vec![
                clause(
                    "x",
                    "mediaRegion",
                    "Member must have length greater than or equal to 2",
                ),
                clause(
                    "Ipv6Only",
                    "mediaPlacementNetworkType",
                    &enum_requirement(MEDIA_PLACEMENT_NETWORK_TYPE_DECLARED),
                ),
            ],
            withheld: declaration_order_listing(MEDIA_PLACEMENT_NETWORK_TYPE_DECLARED),
        },
    ];
    for case in &cases {
        assert_refused(&emulator, case).await;
    }
}

/// The listing a clause states is the DECLARED set re-ordered: every declared value appears
/// exactly once, nothing is added and nothing is dropped.
///
/// Bookkeeping of this file's own helper rather than a check of the service — what the SERVICE
/// renders is asserted by the wire rows above, which compare the listing against the clause
/// the real walk builds from the model's own enum trait.
#[test]
fn a_listed_set_is_the_declared_set_re_ordered() {
    for declared in [
        MEDIA_PLACEMENT_NETWORK_TYPE_DECLARED,
        MEETING_FEATURE_STATUS_DECLARED,
        VIDEO_RESOLUTION_DECLARED,
        CONTENT_RESOLUTION_DECLARED,
        MEDIA_CAPABILITIES_DECLARED,
        TRANSCRIBE_VOCABULARY_FILTER_METHOD_DECLARED,
        TRANSCRIBE_MEDICAL_SPECIALTY_DECLARED,
        TRANSCRIBE_REGION_DECLARED,
    ] {
        let got = listed(declared);
        let mut expected: Vec<String> =
            declared.iter().map(|value| (*value).to_string()).collect();
        expected.sort_unstable();
        assert_eq!(
            got, expected,
            "case {declared:?}: the listed set is the declared one re-ordered, got {got:?}"
        );
    }
}
