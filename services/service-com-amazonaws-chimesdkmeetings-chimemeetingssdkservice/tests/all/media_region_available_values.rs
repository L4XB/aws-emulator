// SPDX-License-Identifier: CC0-1.0

//! End-to-end HTTP coverage of the closed list of Regions a meeting may be created in.
//!
//! Every case drives the real wire path — `MultiServiceRouter::dispatch` over a restJson1
//! request signed for the `chime` signing name — so what is asserted is what an AWS SDK
//! client would see, not an internal function's return value.
//!
//! The rule under test: `MediaRegion` is documented with an EXHAUSTIVE list of the Regions
//! a meeting is available in
//! (`smithy_query(query="doc",shape="CreateMeetingRequest",member="MediaRegion",
//! model_path="services/service-com-amazonaws-chimesdkmeetings-chimemeetingssdkservice/smithy-model/com-amazonaws-chimesdkmeetings-chimemeetingssdkservice.json")`,
//! repeated word for word on `CreateMeetingWithAttendeesRequest$MediaRegion`), while the
//! `MediaRegion` SHAPE carries neither an enum nor a `@pattern` (`string, length 2..64`,
//! `smithy_query(query="shape",shape="MediaRegion")`) — so the boundary validator admits
//! any 2..64 byte string and the HANDLER is what applies the list: a Region the
//! documentation names is stored and read back unchanged, and a value outside it is refused
//! with the modelled `BadRequestException` (HTTP 400) naming the input member, with nothing
//! created for it. This is the same class of rule, and the same modelled refusal, as the
//! documented-but-unmodelled rules on `ExternalMeetingId` that the same two requests carry
//! (`tests/all/external_user_id_rules.rs`).
//!
//! The tables span what the rule generalises over: EVERY Region of the documented list
//! (both the commercial values and the two Amazon Web Services GovCloud (US) ones), which
//! operation supplies the member (`CreateMeeting` and `CreateMeetingWithAttendees`), and —
//! for the refused rows — the FORM of the value outside the list: a Region of AWS that the
//! list does not name, a well-formed Region name with an unknown number, a documented value
//! in another casing, one with surrounding whitespace, a prefix of a documented value, a
//! documented value with a suffix, a value at each end of the modelled `@length(2..64)`,
//! and a word that is no Region name at all.

use std::sync::Arc;

use serde_json::{json, Value};
use service_com_amazonaws_chimesdkmeetings_chimemeetingssdkservice::{state, EmulatedService};
use smithy_server_runtime::MultiServiceRouter;

/// A SigV4 `Authorization` header whose credential scope names the `chime` signing name
/// this service publishes (`OPERATIONS.md`, `## Wire protocol`). The scope is how the
/// router picks the claiming service; the signature itself is never checked here, since
/// the harness turns request authentication off.
const SIGNED_FOR_CHIME: &str = "AWS4-HMAC-SHA256 \
     Credential=AKIDTESTCHIME/20260101/us-east-1/chime/aws4_request, \
     SignedHeaders=host;x-amz-date, Signature=0000";

/// The input member the documented list is stated on, which a refusal names.
const MEDIA_REGION_MEMBER: &str = "MediaRegion";

/// The Regions a meeting may be created in, written out from the member's own
/// documentation: the "Available values" of `CreateMeetingRequest$MediaRegion`
/// (`smithy_query(query="doc",shape="CreateMeetingRequest",member="MediaRegion")`), then
/// the Amazon Web Services GovCloud (US) values of the sentence after it. Every entry is
/// exercised below, not only the handful the rest of this suite happens to use.
const DOCUMENTED_MEDIA_REGIONS: &[&str] = &[
    "af-south-1",
    "ap-northeast-1",
    "ap-northeast-2",
    "ap-south-1",
    "ap-southeast-1",
    "ap-southeast-2",
    "ca-central-1",
    "eu-central-1",
    "eu-north-1",
    "eu-south-1",
    "eu-west-1",
    "eu-west-2",
    "eu-west-3",
    "sa-east-1",
    "us-east-1",
    "us-east-2",
    "us-west-1",
    "us-west-2",
    "us-gov-east-1",
    "us-gov-west-1",
];

/// One response, reduced to what a client branches on.
#[derive(Debug)]
struct Reply {
    status: u16,
    error_code: Option<String>,
    body: Value,
}

impl Reply {
    fn text(&self, member: &str) -> Option<&str> {
        self.body.get(member).and_then(Value::as_str)
    }

    /// The `MediaRegion` of the `Meeting` a reply carries.
    fn media_region(&self) -> Option<&str> {
        self.body
            .get("Meeting")
            .and_then(|meeting| meeting.get("MediaRegion"))
            .and_then(Value::as_str)
    }

    /// The `MeetingId` of the `Meeting` a reply carries.
    fn meeting_id(&self) -> String {
        self.body
            .get("Meeting")
            .and_then(|meeting| meeting.get("MeetingId"))
            .and_then(Value::as_str)
            .unwrap_or_else(|| panic!("response carries no Meeting.MeetingId: {self:?}"))
            .to_string()
    }
}

/// Which create minted the meeting: the two operations that take `MediaRegion`.
#[derive(Clone, Copy, Debug)]
enum Create {
    Meeting,
    MeetingWithAttendees,
}

impl Create {
    const ALL: [Create; 2] = [Create::Meeting, Create::MeetingWithAttendees];

    fn name(self) -> &'static str {
        match self {
            Create::Meeting => "CreateMeeting",
            Create::MeetingWithAttendees => "CreateMeetingWithAttendees",
        }
    }

    /// A short tag for this route, used to keep the `ClientRequestToken`s of the two
    /// creates distinct within one row.
    fn slug(self) -> &'static str {
        match self {
            Create::Meeting => "m",
            Create::MeetingWithAttendees => "mwa",
        }
    }

    fn path(self) -> &'static str {
        match self {
            Create::Meeting => "/meetings",
            Create::MeetingWithAttendees => "/meetings?operation=create-attendees",
        }
    }
}

/// The emulator under test: ONE shared engine with this service mounted on it, reached the
/// way the production router reaches it.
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
        let body = if bytes.is_empty() {
            Value::Null
        } else {
            serde_json::from_slice(&bytes).unwrap_or(Value::Null)
        };
        // restJson1 carries the wire error code in `x-amzn-errortype`; fall back to the
        // body's `__type` so a missing header never reads as "no error code".
        let error_code = header_code.or_else(|| {
            body.get("__type")
                .and_then(Value::as_str)
                .map(|wire| wire.rsplit('#').next().unwrap_or(wire).to_string())
        });
        Reply {
            status,
            error_code,
            body,
        }
    }

    /// Mint a meeting through `create` in `media_region`. `CreateMeetingWithAttendees`
    /// carries one attendee, which is the least its model admits.
    async fn create(&self, create: Create, token: &str, media_region: &str) -> Reply {
        let mut request = json!({
            "ClientRequestToken": token,
            "MediaRegion": media_region,
            "ExternalMeetingId": format!("ext-{token}"),
        });
        if matches!(create, Create::MeetingWithAttendees) {
            request["Attendees"] = json!([{ "ExternalUserId": format!("user-{token}") }]);
        }
        self.call("POST", create.path(), Some(&request)).await
    }

    /// Read a meeting back the way a later caller does.
    async fn get_meeting(&self, meeting_id: &str) -> Reply {
        self.call("GET", &format!("/meetings/{meeting_id}"), None)
            .await
    }
}

/// How a request naming a Region outside the documented list is refused, as this service
/// words it: fixed text apart from the input member it names and the documented values it
/// lists, which is the dialect its other documented-but-unmodelled refusals are worded in.
fn media_region_message(member: &str) -> String {
    format!(
        "Validation error for {member}, value must be one of '{}'.",
        DOCUMENTED_MEDIA_REGIONS.join(", ")
    )
}

/// Bookkeeping of this file's own catalog rather than a check of the service: the list the
/// crate publishes and the one written out above from the member's documentation are the
/// same list, in the same order, so a row here cannot pass against a catalog that has
/// quietly drifted from the documented one. What the SERVICE does with the list is asserted
/// by the behavioural tests below.
#[test]
fn the_published_catalog_is_the_documented_list() {
    assert_eq!(
        state::AVAILABLE_MEDIA_REGIONS,
        DOCUMENTED_MEDIA_REGIONS,
        "case \"catalog\": expected the crate's Regions to be the documented list, got {:?}",
        state::AVAILABLE_MEDIA_REGIONS
    );
}

/// RULE (the admitted half): every Region the documentation names is accepted by both
/// creates, stored, and reported unchanged by a later `GetMeeting`.
#[tokio::test]
async fn every_documented_media_region_is_admitted_and_read_back() {
    let emulator = Emulator::new();

    for (index, region) in DOCUMENTED_MEDIA_REGIONS.iter().enumerate() {
        for create in Create::ALL {
            let name = create.name();
            let token = format!("tok-ok-{index}-{}", create.slug());
            let reply = emulator.create(create, &token, region).await;
            assert_eq!(
                (reply.status, reply.error_code.as_deref()),
                (200, None),
                "case {region:?} ({name}): expected 200, got {} {:?} with {:?}",
                reply.status,
                reply.error_code,
                reply.body
            );
            assert_eq!(
                reply.media_region(),
                Some(*region),
                "case {region:?} ({name}): expected the Region as supplied, got {:?}",
                reply.media_region()
            );

            // Read back through the implemented reader, so what is pinned is the STORED
            // Region rather than one create's answer.
            let meeting_id = reply.meeting_id();
            let read = emulator.get_meeting(&meeting_id).await;
            assert_eq!(
                read.status, 200,
                "case {region:?} ({name}): GetMeeting expected 200, got {} with {:?}",
                read.status, read.body
            );
            assert_eq!(
                read.media_region(),
                Some(*region),
                "case {region:?} ({name}): expected GetMeeting to report the Region as \
                 supplied, got {:?}",
                read.media_region()
            );
        }
    }
}

/// Values OUTSIDE the documented list, spanning the forms the rule has to refuse.
///
/// The AWS Region rows are Regions that exist in AWS but that the member's documentation
/// does not name, which is the case the rule is about: the value is a perfectly good Region
/// and still not one a meeting may be created in. The length rows sit at the two ends of
/// the modelled `@length(2..64)`, so the boundary validator passes them and the handler is
/// what refuses them.
fn regions_outside_the_list() -> Vec<(&'static str, String)> {
    vec![
        (
            "an AWS Region the list does not name",
            "ap-northeast-3".to_string(),
        ),
        (
            "another AWS Region the list does not name",
            "me-south-1".to_string(),
        ),
        (
            "a Region in another partition",
            "cn-north-1".to_string(),
        ),
        (
            "a well-formed Region name with an unknown number",
            "us-east-99".to_string(),
        ),
        (
            "a documented value in upper case",
            "US-EAST-1".to_string(),
        ),
        (
            "a documented value in mixed case",
            "Us-East-1".to_string(),
        ),
        (
            "a documented value with leading whitespace",
            " us-east-1".to_string(),
        ),
        (
            "a documented value with trailing whitespace",
            "us-east-1 ".to_string(),
        ),
        ("a prefix of a documented value", "us-east-".to_string()),
        (
            "a documented value with a suffix",
            "us-east-1a".to_string(),
        ),
        ("the modelled minimum length of 2", "xx".to_string()),
        ("the modelled maximum length of 64", "r".repeat(64)),
        ("no Region name at all", "not-a-region".to_string()),
    ]
}

/// RULE (the refused half): a value outside the documented list is refused by both creates
/// with the modelled `BadRequestException` (HTTP 400) naming the input member.
#[tokio::test]
async fn a_media_region_outside_the_documented_list_is_refused() {
    let emulator = Emulator::new();
    let expected = media_region_message(MEDIA_REGION_MEMBER);

    for (index, (case, region)) in regions_outside_the_list().into_iter().enumerate() {
        for create in Create::ALL {
            let name = create.name();
            let token = format!("tok-bad-{index}-{}", create.slug());
            let reply = emulator.create(create, &token, &region).await;
            assert_eq!(
                (
                    reply.status,
                    reply.error_code.as_deref(),
                    reply.text("Message")
                ),
                (400, Some("BadRequestException"), Some(expected.as_str())),
                "case {case:?} ({name}, {region:?}): expected the modelled 400 naming the \
                 member, got {} {:?} with {:?}",
                reply.status,
                reply.error_code,
                reply.body
            );
            assert!(
                reply.body.get("Meeting").is_none(),
                "case {case:?} ({name}, {region:?}): a refused create must announce no \
                 meeting, got {:?}",
                reply.body
            );
        }
    }
}

/// RULE (what a refusal leaves behind): a refused create stores NOTHING — not the meeting,
/// and not the idempotency record of the token it was sent with — so the same token,
/// re-sent with a Region the documentation names, mints a meeting in THAT Region rather
/// than replaying anything the refused call left.
#[tokio::test]
async fn a_refused_media_region_leaves_the_store_untouched() {
    let emulator = Emulator::new();
    // A documented Region that is not the first of the list, so the corrected call cannot
    // pass by answering with a default.
    let corrected = "eu-north-1";

    for (index, (case, region)) in regions_outside_the_list().into_iter().enumerate() {
        for create in Create::ALL {
            let name = create.name();
            let token = format!("tok-retry-{index}-{}", create.slug());
            let refused = emulator.create(create, &token, &region).await;
            assert_eq!(
                refused.status, 400,
                "case {case:?} ({name}, {region:?}): expected the create refused, got {} \
                 with {:?}",
                refused.status, refused.body
            );

            let accepted = emulator.create(create, &token, corrected).await;
            assert_eq!(
                (accepted.status, accepted.error_code.as_deref()),
                (200, None),
                "case {case:?} ({name}): the corrected create expected 200, got {} {:?} \
                 with {:?}",
                accepted.status,
                accepted.error_code,
                accepted.body
            );
            assert_eq!(
                accepted.media_region(),
                Some(corrected),
                "case {case:?} ({name}): expected the corrected Region, got {:?}",
                accepted.media_region()
            );

            let read = emulator.get_meeting(&accepted.meeting_id()).await;
            assert_eq!(
                (read.status, read.media_region()),
                (200, Some(corrected)),
                "case {case:?} ({name}): expected GetMeeting to report the corrected \
                 Region, got {} with {:?}",
                read.status,
                read.body
            );
        }
    }
}

/// RULE (how the refusal reads): the sentence names the input member that was wrong and
/// lists what is available, so a caller can correct the request from the answer alone.
#[tokio::test]
async fn the_refusal_names_the_member_and_lists_the_available_regions() {
    let emulator = Emulator::new();

    for create in Create::ALL {
        let name = create.name();
        let reply = emulator
            .create(create, &format!("tok-words-{}", create.slug()), "not-a-region")
            .await;
        let message = reply.text("Message").unwrap_or_default().to_string();
        assert!(
            message.contains(MEDIA_REGION_MEMBER),
            "case {name:?}: expected the refusal to name the input member, got {message:?}"
        );
        for region in DOCUMENTED_MEDIA_REGIONS {
            assert!(
                message.contains(region),
                "case {name:?}: expected the refusal to list {region:?}, got {message:?}"
            );
        }
    }
}
