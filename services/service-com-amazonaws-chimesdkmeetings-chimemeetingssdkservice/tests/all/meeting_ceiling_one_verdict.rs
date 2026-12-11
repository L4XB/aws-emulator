// SPDX-License-Identifier: CC0-1.0

//! The ONE verdict both creates read about how many meetings this store holds at once.
//!
//! The rule under test: whether another meeting may be minted is a fact about the STORE,
//! read from one place (`state::meeting_capacity_refusal`) before anything is minted, so
//! every operation that mints a meeting — `CreateMeeting` and `CreateMeetingWithAttendees`
//! — admits exactly what the other admits and refuses exactly what the other refuses, with
//! the one modelled `LimitExceededException` payload and with nothing stored by the refused
//! call.
//!
//! Two suites drive it. The first spans the bound itself: the verdict over a store holding
//! none, one, one short of the ceiling, exactly the ceiling and one past it. The second
//! drives the shared verdict end to end through each create route in turn — the route that
//! takes the store to its ceiling, both routes refused there, and both admitting again once
//! a `DeleteMeeting` releases a place.

use std::sync::Arc;

use serde_json::{json, Value};
use service_com_amazonaws_chimesdkmeetings_chimemeetingssdkservice::ops::types::LimitExceededException;
use service_com_amazonaws_chimesdkmeetings_chimemeetingssdkservice::{state, EmulatedService};
use smithy_server_runtime::MultiServiceRouter;

/// A SigV4 `Authorization` header whose credential scope names the `chime` signing name
/// this service publishes (`OPERATIONS.md`, `## Wire protocol`). The scope is how the
/// router picks the claiming service; the signature itself is never checked here, since
/// the harness turns request authentication off.
const SIGNED_FOR_CHIME: &str = "AWS4-HMAC-SHA256 \
     Credential=AKIDTESTCHIME/20260101/us-east-1/chime/aws4_request, \
     SignedHeaders=host;x-amz-date, Signature=0000";

/// An operation that mints a meeting, and the route it is reached at (`OPERATIONS.md`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Create {
    /// `POST /meetings`.
    Meeting,
    /// `POST /meetings?operation=create-attendees`, which carries its `@required`
    /// `Attendees` list.
    MeetingWithAttendees,
}

/// Both creates the one verdict has to govern.
const CREATES: [Create; 2] = [Create::Meeting, Create::MeetingWithAttendees];

impl Create {
    fn name(self) -> &'static str {
        match self {
            Create::Meeting => "CreateMeeting",
            Create::MeetingWithAttendees => "CreateMeetingWithAttendees",
        }
    }

    fn path(self) -> &'static str {
        match self {
            Create::Meeting => "/meetings",
            Create::MeetingWithAttendees => "/meetings?operation=create-attendees",
        }
    }

    /// A well-formed request for this route, carrying only the members it requires.
    fn request(self, token: &str) -> Value {
        let mut request = json!({
            "ClientRequestToken": token,
            "MediaRegion": "us-east-1",
            "ExternalMeetingId": format!("ext-{token}"),
        });
        if self == Create::MeetingWithAttendees {
            request["Attendees"] = json!([{ "ExternalUserId": format!("user-{token}") }]);
        }
        request
    }
}

/// One response, reduced to what a client branches on.
#[derive(Debug)]
struct Reply {
    status: u16,
    error_code: Option<String>,
    body: Value,
}

impl Reply {
    /// A named member of the body, as a string.
    fn text(&self, name: &str) -> Option<String> {
        self.body
            .get(name)
            .and_then(Value::as_str)
            .map(str::to_string)
    }
}

/// The emulator under test: ONE shared engine with this service mounted on it, reached the
/// way the production router reaches it. The engine is kept beside the router so a case can
/// put a store of a given SIZE in front of the handlers without making thousands of calls,
/// and can read back how many meetings a refused create left behind.
struct Emulator {
    router: MultiServiceRouter,
    engine: Arc<engine::InMemoryEngine>,
}

impl Emulator {
    fn new() -> Self {
        let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::new();
        router.set_request_authentication(false);
        router.register_service(EmulatedService::new(Arc::clone(&engine)));
        Self { router, engine }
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
            .map(|wire| wire.rsplit('#').next().unwrap_or(wire).to_string());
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

    /// Send one create and answer the reply.
    async fn create(&self, create: Create, token: &str) -> Reply {
        self.call("POST", create.path(), Some(&create.request(token)))
            .await
    }

    /// Store `count` meetings through the record both creates mint
    /// (`state::create_meeting`), WITHOUT going through a create route: a case about the
    /// store's size needs a store of that size, not a thousand requests.
    fn store_meetings(&self, count: usize) {
        let service = state::service_state(&*self.engine).expect("this service's store");
        let directory = state::chime_tags(&*self.engine).expect("the shared tag directory");
        let (mut store, mut tags) = state::lock_store_and_tag_directory(&service, &directory);
        for seq in 0..count {
            let held = store.meetings.len();
            state::create_meeting(
                &mut store,
                &mut tags,
                "us-east-1",
                state::MeetingCreate {
                    call: state::MeetingCreateCall::Meeting,
                    client_request_token: format!("stored-{held}-{seq}"),
                    external_meeting_id: format!("ext-stored-{held}-{seq}"),
                    media_region: "us-east-1".to_string(),
                    meeting_host_id: None,
                    meeting_features: None,
                    primary_meeting_id: None,
                    tenant_ids: None,
                    notifications_configuration: None,
                    media_placement_network_type: None,
                    tags: None,
                },
            );
        }
    }

    /// How many meetings the store holds.
    fn held(&self) -> usize {
        let service = state::service_state(&*self.engine).expect("this service's store");
        let held = service.lock().meetings.len();
        held
    }

    /// The verdict the shared helper gives for the store as it stands.
    fn capacity_refusal(&self) -> Option<LimitExceededException> {
        let service = state::service_state(&*self.engine).expect("this service's store");
        let refusal = state::meeting_capacity_refusal(&service.lock());
        refusal
    }
}

/// The payload a refused create carries, as the one constructor words it. The `RequestId`
/// names the refused CALL, so only the class and the sentence are compared.
fn expected_refusal() -> (Option<String>, Option<String>) {
    let payload = state::meeting_limit_reached();
    (payload.code, payload.message)
}

/// RULE: the store's meeting ceiling is one verdict, read from the size of the one
/// collection the meetings live in — a store below it admits another meeting, a store at or
/// past it refuses with the modelled `LimitExceededException`.
///
/// The rows span the bound: an empty store, one holding a single meeting, one short of the
/// published ceiling (`state::MAX_MEETINGS`), exactly the ceiling, and one past it.
#[test]
fn the_store_ceiling_is_one_verdict_across_the_whole_bound() {
    let ceiling = state::MAX_MEETINGS;
    // (case, how many meetings the store holds, whether a create is refused)
    let rows: &[(&str, usize, bool)] = &[
        ("an empty store", 0, false),
        ("a store holding one meeting", 1, false),
        ("one short of the ceiling", ceiling - 1, false),
        ("exactly the ceiling", ceiling, true),
        ("one meeting past the ceiling", ceiling + 1, true),
    ];

    let emulator = Emulator::new();
    for (case, held, refused) in rows {
        // The rows are ordered by size, so each one only has to top the store up.
        let present = emulator.held();
        assert!(
            present <= *held,
            "case {case:?}: the store already holds {present} meetings, more than {held}"
        );
        emulator.store_meetings(held - present);
        assert_eq!(
            emulator.held(),
            *held,
            "case {case:?}: the store was not filled to {held}"
        );

        let verdict = emulator.capacity_refusal();
        assert_eq!(
            verdict.is_some(),
            *refused,
            "case {case:?}: with {held} meetings held, expected refused={refused}, got {verdict:?}"
        );
        if let Some(payload) = verdict {
            assert_eq!(
                (payload.code.clone(), payload.message.clone()),
                expected_refusal(),
                "case {case:?}: expected the one modelled refusal payload, got {payload:?}"
            );
            assert!(
                payload.request_id.is_some(),
                "case {case:?}: the refusal must name the refused call, got {payload:?}"
            );
        }
    }
}

/// RULE, end to end: both creates read that one verdict, so at the ceiling each is refused
/// with HTTP 400 and the modelled `LimitExceededException` while the store stays exactly as
/// it was, and a place released by `DeleteMeeting` is admitted by each of them.
///
/// The rows span which route is the one that takes the store to its ceiling and which one
/// later fills the released place: the verdict cannot depend on the operation that reads it.
#[tokio::test]
async fn both_creates_are_refused_and_admitted_by_the_one_store_verdict() {
    let ceiling = state::MAX_MEETINGS;
    let (expected_code, expected_message) = expected_refusal();

    for filling in CREATES {
        let case = format!("the store taken to its ceiling by {}", filling.name());
        let emulator = Emulator::new();
        emulator.store_meetings(ceiling - 1);

        // One place left, taken through the route under test.
        let last = emulator.create(filling, "tok-last-place").await;
        assert_eq!(
            (last.status, last.error_code.as_deref()),
            (200, None),
            "case {case:?}: a create with one place left must be served, got {} {:?} with {:?}",
            last.status,
            last.error_code,
            last.body
        );
        let mut meeting_id = last
            .body
            .get("Meeting")
            .and_then(|meeting| meeting.get("MeetingId"))
            .and_then(Value::as_str)
            .unwrap_or_else(|| panic!("case {case:?}: no MeetingId in {:?}", last.body))
            .to_string();
        assert_eq!(
            emulator.held(),
            ceiling,
            "case {case:?}: the served create must have stored its meeting"
        );

        // At the ceiling, EVERY create route refuses — the same status, class and sentence
        // — and stores nothing.
        for refused in CREATES {
            let reply = emulator
                .create(refused, &format!("tok-over-{}", refused.name()))
                .await;
            assert_eq!(
                (reply.status, reply.error_code.as_deref()),
                (400, Some("LimitExceededException")),
                "case {case:?} ({}): expected the modelled 400 LimitExceededException at the \
                 ceiling, got {} {:?} with {:?}",
                refused.name(),
                reply.status,
                reply.error_code,
                reply.body
            );
            assert_eq!(
                (reply.text("Code"), reply.text("Message")),
                (expected_code.clone(), expected_message.clone()),
                "case {case:?} ({}): expected the one modelled refusal payload, got {:?}",
                refused.name(),
                reply.body
            );
            assert_eq!(
                emulator.held(),
                ceiling,
                "case {case:?} ({}): a refused create must store nothing",
                refused.name()
            );
            // The meeting the last admitted create stored is untouched by the refusals.
            let read_back = emulator
                .call("GET", &format!("/meetings/{meeting_id}"), None)
                .await;
            assert_eq!(
                read_back.status,
                200,
                "case {case:?} ({}): the stored meeting must still read back, got {} with {:?}",
                refused.name(),
                read_back.status,
                read_back.body
            );
        }

        // A released place is admitted by each route in turn: the verdict follows the
        // collection the meetings live in, whichever operation reads it.
        for admitted in CREATES {
            let deleted = emulator
                .call("DELETE", &format!("/meetings/{meeting_id}"), None)
                .await;
            assert_eq!(
                deleted.status,
                204,
                "case {case:?} ({}): DeleteMeeting expected 204, got {} with {:?}",
                admitted.name(),
                deleted.status,
                deleted.body
            );
            assert_eq!(
                emulator.held(),
                ceiling - 1,
                "case {case:?} ({}): the delete must have released a place",
                admitted.name()
            );

            let reply = emulator
                .create(admitted, &format!("tok-released-{}", admitted.name()))
                .await;
            assert_eq!(
                (reply.status, reply.error_code.as_deref()),
                (200, None),
                "case {case:?} ({}): the released place must be admitted, got {} {:?} with {:?}",
                admitted.name(),
                reply.status,
                reply.error_code,
                reply.body
            );
            assert_eq!(
                emulator.held(),
                ceiling,
                "case {case:?} ({}): the admitted create must have stored its meeting",
                admitted.name()
            );
            meeting_id = reply
                .body
                .get("Meeting")
                .and_then(|meeting| meeting.get("MeetingId"))
                .and_then(Value::as_str)
                .unwrap_or_else(|| panic!("case {case:?}: no MeetingId in {:?}", reply.body))
                .to_string();
        }
    }
}
