// SPDX-License-Identifier: CC0-1.0

//! HOW MANY records a call adds to or removes from the bounded stored-meeting map.
//!
//! The rule pinned here: the size of that map — the size `state::MAX_MEETINGS` bounds — is
//! changed only by the calls that reach the crate's one insert (`state::create_meeting`) and
//! its one removal. Every operation that MINTS a meeting adds exactly one record for a create
//! carrying a `ClientRequestToken` that operation has not recorded, and adds NONE for a replay
//! of its own token (which is answered with the meeting that token already names, even by a
//! store that is full); `DeleteMeeting` is the only call that releases a record, and it
//! releases exactly one, dropping the idempotency entry with it so the token that created it
//! is fresh again. No census of which calls those are can therefore name fewer operations than
//! reach that insert.
//!
//! The rows span the class the rule generalises over: both operations the model binds to a
//! meeting create, each driven with a token it has not recorded, with its own recorded token,
//! with a token the OTHER create recorded, and with the token of a meeting that has since been
//! deleted — and, over a store held at its ceiling, a replay beside a fresh create.
//!
//! Each row reads the size of the map itself from the shared engine the router hands the
//! service, rather than a field a response reports: what a later caller sees, and what the
//! ceiling is measured against, is the map.

use std::sync::Arc;

use serde_json::{json, Value};
use service_com_amazonaws_chimesdkmeetings_chimemeetingssdkservice::{state, EmulatedService};
use smithy_server_runtime::MultiServiceRouter;

/// A SigV4 `Authorization` header whose credential scope names the `chime` signing name this
/// service publishes (`OPERATIONS.md`, `## Wire protocol`). The scope is how the router picks
/// the claiming service; the signature itself is never checked here, since the harness turns
/// request authentication off.
const SIGNED_FOR_CHIME: &str = "AWS4-HMAC-SHA256 \
     Credential=AKIDTESTCHIME/20260101/us-east-1/chime/aws4_request, \
     SignedHeaders=host;x-amz-date, Signature=0000";

/// An operation that mints a meeting, and the route it is reached at (`OPERATIONS.md`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Create {
    /// `POST /meetings`.
    Meeting,
    /// `POST /meetings?operation=create-attendees`, which carries its `@required` `Attendees`
    /// list.
    MeetingWithAttendees,
}

/// Every operation this model binds that mints a meeting.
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

    /// The OTHER operation that mints a meeting, for the row that sends one create's token to
    /// the other.
    fn other(self) -> Self {
        match self {
            Create::Meeting => Create::MeetingWithAttendees,
            Create::MeetingWithAttendees => Create::Meeting,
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

/// One response, reduced to what this suite reads: the status, the error class and the
/// `MeetingId` the body names.
#[derive(Debug)]
struct Reply {
    status: u16,
    error_code: Option<String>,
    body: Value,
}

impl Reply {
    /// The `MeetingId` of the meeting this reply carries, or `None` when it carries none.
    fn meeting_id(&self) -> Option<String> {
        self.body
            .get("Meeting")
            .and_then(|meeting| meeting.get("MeetingId"))
            .and_then(Value::as_str)
            .map(str::to_string)
    }
}

/// The emulator under test: ONE shared engine with this service mounted on it, reached the way
/// the production router reaches it. The engine is kept beside the router so a row can read
/// how many records the map actually holds before and after its call.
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
        // restJson1 carries the wire error code in `x-amzn-errortype`; fall back to the body's
        // `__type` so a missing header never reads as "no error code".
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

    /// Send one create through `create` with `token` and answer the reply.
    async fn create(&self, create: Create, token: &str) -> Reply {
        self.call("POST", create.path(), Some(&create.request(token)))
            .await
    }

    /// How many records the stored-meeting map holds — the size the store's ceiling bounds.
    fn held(&self) -> usize {
        let service = state::service_state(&*self.engine).expect("this service's store");
        let held = service.lock().meetings.len();
        held
    }
}

/// RULE: each operation that mints a meeting adds exactly ONE record to the map for a create
/// whose `ClientRequestToken` that operation has not recorded, and none for a replay of its
/// own token; `DeleteMeeting` releases exactly one and drops the token record with it.
///
/// The rows span, for each minting route in turn, where the token it carries comes from: one
/// the route has not recorded, its own recorded one, one the OTHER create recorded, and one
/// whose meeting has since been deleted.
#[tokio::test]
async fn a_create_grows_the_store_by_one_record_per_token_it_has_not_recorded() {
    for route in CREATES {
        let case = format!("minted through {}", route.name());
        let emulator = Emulator::new();
        let token = "tok-census";

        // A token this operation has not recorded: one record, and the map grows by one.
        let before = emulator.held();
        let first = emulator.create(route, token).await;
        assert_eq!(
            (first.status, first.error_code.as_deref()),
            (200, None),
            "case {case:?}: a create with a token the operation has not recorded must be \
             served, got {} {:?} with {:?}",
            first.status,
            first.error_code,
            first.body
        );
        let minted = first
            .meeting_id()
            .unwrap_or_else(|| panic!("case {case:?}: no MeetingId in {:?}", first.body));
        assert_eq!(
            emulator.held(),
            before + 1,
            "case {case:?}: expected the map to grow by one record, it holds {} where it held \
             {before}",
            emulator.held()
        );

        // The SAME token through the SAME operation is a replay: the meeting that token names
        // is answered and nothing is minted.
        let replay = emulator.create(route, token).await;
        assert_eq!(
            (replay.status, replay.meeting_id().as_deref()),
            (200, Some(minted.as_str())),
            "case {case:?}: a replay must answer with the meeting its token already names, got \
             {} with {:?}",
            replay.status,
            replay.body
        );
        assert_eq!(
            emulator.held(),
            before + 1,
            "case {case:?}: a replay must grow the map by none, it holds {} where it held {}",
            emulator.held(),
            before + 1
        );

        // The same token sent to the OTHER create is no replay of it — a token is the retry
        // marker of the call it was sent to — so that call mints its own meeting and the map
        // grows by one again.
        let crossed = emulator.create(route.other(), token).await;
        let crossed_id = crossed
            .meeting_id()
            .unwrap_or_else(|| panic!("case {case:?}: no MeetingId in {:?}", crossed.body));
        assert_ne!(
            crossed_id, minted,
            "case {case:?}: {} must mint its own meeting for a token only {} recorded, got \
             {crossed_id:?}",
            route.other().name(),
            route.name()
        );
        assert_eq!(
            emulator.held(),
            before + 2,
            "case {case:?}: the other create must have added a record of its own, the map holds \
             {}",
            emulator.held()
        );

        // `DeleteMeeting` is the only release, and it releases exactly one record.
        let deleted = emulator
            .call("DELETE", &format!("/meetings/{minted}"), None)
            .await;
        assert_eq!(
            deleted.status, 204,
            "case {case:?}: DeleteMeeting expected 204, got {} with {:?}",
            deleted.status, deleted.body
        );
        assert_eq!(
            emulator.held(),
            before + 1,
            "case {case:?}: the delete must release exactly one record, the map holds {}",
            emulator.held()
        );

        // The deleted meeting's idempotency entry went with it, so its token is one this
        // operation has not recorded again: the create mints a NEW meeting and the map grows.
        let after_delete = emulator.create(route, token).await;
        let reminted = after_delete
            .meeting_id()
            .unwrap_or_else(|| panic!("case {case:?}: no MeetingId in {:?}", after_delete.body));
        assert_ne!(
            reminted, minted,
            "case {case:?}: the token of a deleted meeting must mint a new one, got \
             {reminted:?}"
        );
        assert_eq!(
            emulator.held(),
            before + 2,
            "case {case:?}: the re-minted meeting must have added a record, the map holds {}",
            emulator.held()
        );
    }
}

/// RULE, at the bound: because the map grows only for a create carrying a token its operation
/// has not recorded, a store holding as many meetings as it ever holds at once
/// (`state::MAX_MEETINGS`) still serves a REPLAY — which mints nothing — while it refuses a
/// create that would add a record.
///
/// The rows span both minting routes: each fills the store through itself, one record per
/// call, and is then driven with both kinds of token.
#[tokio::test]
async fn a_full_store_serves_a_replay_and_refuses_a_create_that_would_add_a_record() {
    let ceiling = state::MAX_MEETINGS;

    for route in CREATES {
        let case = format!("a store filled through {}", route.name());
        let emulator = Emulator::new();

        // One record per create with a token this operation has not recorded, all the way to
        // the ceiling.
        let mut first_id = String::new();
        for seq in 0..ceiling {
            let reply = emulator.create(route, &format!("tok-fill-{seq}")).await;
            assert_eq!(
                (reply.status, reply.error_code.as_deref()),
                (200, None),
                "case {case:?}: create {seq} below the ceiling must be served, got {} {:?} with \
                 {:?}",
                reply.status,
                reply.error_code,
                reply.body
            );
            if seq == 0 {
                first_id = reply
                    .meeting_id()
                    .unwrap_or_else(|| panic!("case {case:?}: no MeetingId in {:?}", reply.body));
            }
            assert_eq!(
                emulator.held(),
                seq + 1,
                "case {case:?}: after {} creates the map must hold {} records, it holds {}",
                seq + 1,
                seq + 1,
                emulator.held()
            );
        }

        // A token this operation has not recorded would add a record, so the full store
        // refuses it with the modelled `LimitExceededException` and stores nothing.
        let refused = emulator.create(route, "tok-one-too-many").await;
        assert_eq!(
            (refused.status, refused.error_code.as_deref()),
            (400, Some("LimitExceededException")),
            "case {case:?}: a create that would add a record to a full store must be refused, \
             got {} {:?} with {:?}",
            refused.status,
            refused.error_code,
            refused.body
        );
        assert_eq!(
            emulator.held(),
            ceiling,
            "case {case:?}: a refused create must store nothing, the map holds {}",
            emulator.held()
        );

        // A replay adds no record, so the same full store serves it and answers with the
        // meeting its token already names.
        let replay = emulator.create(route, "tok-fill-0").await;
        assert_eq!(
            (replay.status, replay.meeting_id().as_deref()),
            (200, Some(first_id.as_str())),
            "case {case:?}: a full store must still serve a replay, got {} {:?} with {:?}",
            replay.status,
            replay.error_code,
            replay.body
        );
        assert_eq!(
            emulator.held(),
            ceiling,
            "case {case:?}: a replay must add no record, the map holds {}",
            emulator.held()
        );
    }
}
