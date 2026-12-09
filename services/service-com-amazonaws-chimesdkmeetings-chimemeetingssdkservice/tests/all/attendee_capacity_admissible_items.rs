// SPDX-License-Identifier: CC0-1.0

//! End-to-end HTTP coverage of WHAT the attendees-per-meeting ceiling is weighed against
//! when a request carries a LIST of attendee items.
//!
//! The rule under test: the places such a request needs in the meeting are the places its
//! ADMISSIBLE items need — an item the meeting is going to refuse on the item's own grounds
//! (a capability set the meeting's features forbid, or any set at all when the meeting
//! replicates another meeting's media) mints nobody, and an item naming an identity the
//! meeting already holds an attendee for mints nobody either — so a request whose
//! admissible items fit under the ceiling is SERVED, with those refusals reported per item
//! in the modelled `Errors` list, while a request whose admissible items would carry the
//! meeting past the ceiling is still refused as a whole with the modelled
//! `LimitExceededException` and creates nobody.
//!
//! The rows span what the rule generalises over: both routes that carry a list of items
//! (`BatchCreateAttendee` into a stored meeting and `CreateMeetingWithAttendees` into the
//! meeting of the same call), where the ceiling sits (the lowest value `AttendeeMax` admits
//! and above it), how many attendees the meeting already holds, how many items the request
//! carries and how many of them the meeting refuses, WHICH of the documented refusals each
//! refused item earns (both `MaxResolution:None` axes, content reception without video
//! reception, and a replica meeting's attendees' capabilities), where the refused items sit
//! in the list (first, last, interleaved), and whether the admissible items fit exactly or
//! overshoot the places that are left.
//!
//! Every case drives the real wire path — `MultiServiceRouter::dispatch` over restJson1
//! requests signed for the `chime` signing name — so what is asserted is what an AWS SDK
//! client would see, not an internal return value. The harness and the capability sentences
//! are the sibling suites', so the expected wording lives in exactly one place.

use std::collections::BTreeSet;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::capability_refusal_message::{
    call, capability_set, expected_refusal, new_attendee, new_meeting, router, Reply,
};

/// The sentence this service serves for a call that would set a replica meeting's attendee
/// capabilities, as the sibling suites match on it.
const REPLICA_REFUSAL: &str = "Cannot set capabilities for replica meeting attendees";

/// The `Code` every `BadRequestException` of this service carries, which a per-item `Errors`
/// entry reports as `ErrorCode`.
const BAD_REQUEST_CODE: &str = "BadRequest";

/// The published bounds of `MeetingFeatures.Attendee.MaxCount`, the member a meeting names
/// its own attendee ceiling with (`smithy_query(query="shape",shape="AttendeeMax",
/// model_path="services/service-com-amazonaws-chimesdkmeetings-chimemeetingssdkservice/smithy-model/com-amazonaws-chimesdkmeetings-chimemeetingssdkservice.json")`
/// -> `@range(min: 1, max: 250)`).
const ATTENDEE_MAX_COUNT_BOUNDS: (usize, usize) = (1, 250);

/// The refusal AWS words for a call that would take a meeting past its attendee ceiling:
/// fixed text apart from the ceiling it names.
fn capacity_refusal_message(ceiling: usize) -> String {
    format!("Exceeded maximum number of attendees ({ceiling}) in a meeting")
}

/// A route that carries a LIST of attendee items, which is where a whole request is judged
/// against the meeting's ceiling before anything is minted.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Route {
    /// `POST /meetings/{MeetingId}/attendees?operation=batch-create`: items into a meeting
    /// this service already holds, so the attendees it holds count against the ceiling.
    BatchCreateAttendee,
    /// `POST /meetings?operation=create-attendees`: items into the meeting the same call
    /// mints, which holds nobody yet.
    CreateMeetingWithAttendees,
}

impl Route {
    fn name(self) -> &'static str {
        match self {
            Route::BatchCreateAttendee => "BatchCreateAttendee",
            Route::CreateMeetingWithAttendees => "CreateMeetingWithAttendees",
        }
    }
}

/// One request item as the wire carries it; `None` capabilities is an item that asks for no
/// capability write and takes the meeting's documented defaults.
fn item(external_user_id: &str, capabilities: Option<Value>) -> Value {
    let mut item = json!({ "ExternalUserId": external_user_id });
    if let Some(capabilities) = capabilities {
        item["Capabilities"] = capabilities;
    }
    item
}

/// A named member of a JSON record, as a string.
fn string_member(record: &Value, member: &str) -> String {
    record
        .get(member)
        .and_then(Value::as_str)
        .unwrap_or_else(|| panic!("member `{member}` is not a string in {record:?}"))
        .to_string()
}

/// A named member read as a list.
fn list_member(reply: &Reply, name: &str) -> Vec<Value> {
    match reply.body.get(name) {
        Some(Value::Array(items)) => items.clone(),
        other => panic!("member `{name}` is not a list in {other:?}"),
    }
}

/// The `ExternalUserId`s of a list of `Attendee` / `CreateAttendeeError` records, in the
/// order the response carries them.
fn external_user_ids(records: &[Value]) -> Vec<String> {
    records
        .iter()
        .map(|record| string_member(record, "ExternalUserId"))
        .collect()
}

/// One row: the meeting the items land in, and the items.
struct Case {
    name: &'static str,
    token: &'static str,
    route: Route,
    /// The meeting's `Attendee.MaxCount`, which IS its ceiling.
    ceiling: usize,
    /// The meeting's effective `Video.MaxResolution` and `Content.MaxResolution`, named on
    /// every row so the expected per-item verdict never depends on a default.
    video_resolution: &'static str,
    content_resolution: &'static str,
    /// Whether the meeting the items land in replicates another meeting's media.
    replica: bool,
    /// Identities created one at a time through `CreateAttendee` BEFORE the request, so the
    /// request is seen to extend a meeting that already holds attendees. Only the route
    /// that adds to a stored meeting can have any.
    held: Vec<&'static str>,
    /// The request items, in request order.
    items: Vec<Value>,
}

/// The sentence the meeting refuses one item with, or `None` when it admits it — restated
/// from the model's documentation through the sibling suite's [`expected_refusal`], so the
/// table's expectation is independent of the handler.
///
/// An item carrying NO capability set asks for no capability write, so every meeting admits
/// it. Whether the set may be written at all is settled before its value is judged, which
/// is why a replica refuses every set whatever the meeting's features admit.
fn refusal_for(case: &Case, item: &Value) -> Option<String> {
    let capabilities = item.get("Capabilities")?;
    if case.replica {
        return Some(REPLICA_REFUSAL.to_string());
    }
    expected_refusal(
        &string_member(capabilities, "Video"),
        &string_member(capabilities, "Content"),
        case.video_resolution,
        case.content_resolution,
    )
    .map(str::to_string)
}

/// The `MeetingFeatures` a row's meeting is created with: its ceiling and both maximum
/// resolutions, all named rather than defaulted.
fn features_of(case: &Case) -> Value {
    json!({
        "Attendee": { "MaxCount": case.ceiling },
        "Video": { "MaxResolution": case.video_resolution },
        "Content": { "MaxResolution": case.content_resolution },
    })
}

/// Create the meeting a row's items land in and seed the attendees it already holds,
/// answering its `MeetingId`. Only for the route that adds to a STORED meeting.
async fn stored_meeting(router: &MultiServiceRouter, case: &Case, primary: &str) -> String {
    let mut request = json!({
        "ClientRequestToken": case.token,
        "MediaRegion": "us-east-1",
        "ExternalMeetingId": format!("ext-{}", case.token),
        "MeetingFeatures": features_of(case),
    });
    if case.replica {
        request["PrimaryMeetingId"] = json!(primary);
    }
    let reply = call(router, "POST", "/meetings", Some(&request)).await;
    assert_eq!(
        reply.status, 200,
        "case {:?}: CreateMeeting expected 200, got {} with {:?}",
        case.name, reply.status, reply.body
    );
    let meeting_id = string_member(
        reply
            .body
            .get("Meeting")
            .unwrap_or_else(|| panic!("case {:?}: CreateMeeting returned no Meeting", case.name)),
        "MeetingId",
    );
    for held in &case.held {
        new_attendee(router, &meeting_id, held).await;
    }
    meeting_id
}

/// Send a row's items through its route and answer the reply, together with the `MeetingId`
/// the items landed in when the call left a meeting behind.
async fn send(
    router: &MultiServiceRouter,
    case: &Case,
    primary: &str,
) -> (Option<String>, Reply) {
    match case.route {
        Route::BatchCreateAttendee => {
            let meeting_id = stored_meeting(router, case, primary).await;
            let reply = call(
                router,
                "POST",
                &format!("/meetings/{meeting_id}/attendees?operation=batch-create"),
                Some(&json!({ "Attendees": case.items })),
            )
            .await;
            (Some(meeting_id), reply)
        }
        Route::CreateMeetingWithAttendees => {
            assert!(
                case.held.is_empty(),
                "case {:?}: the meeting {} mints holds nobody before the call",
                case.name,
                case.route.name()
            );
            let mut request = json!({
                "ClientRequestToken": case.token,
                "MediaRegion": "us-east-1",
                "ExternalMeetingId": format!("ext-{}", case.token),
                "MeetingFeatures": features_of(case),
                "Attendees": case.items,
            });
            if case.replica {
                request["PrimaryMeetingId"] = json!(primary);
            }
            let reply = call(
                router,
                "POST",
                "/meetings?operation=create-attendees",
                Some(&request),
            )
            .await;
            let meeting_id = reply
                .body
                .get("Meeting")
                .map(|meeting| string_member(meeting, "MeetingId"));
            (meeting_id, reply)
        }
    }
}

/// Every `ExternalUserId` a meeting holds, read back through `ListAttendees`.
async fn held_identities(
    router: &MultiServiceRouter,
    meeting_id: &str,
    case: &str,
) -> BTreeSet<String> {
    let reply = call(
        router,
        "GET",
        &format!("/meetings/{meeting_id}/attendees?max-results=100"),
        None,
    )
    .await;
    assert_eq!(
        reply.status, 200,
        "case {case:?}: ListAttendees expected 200, got {} with {:?}",
        reply.status, reply.body
    );
    external_user_ids(&list_member(&reply, "Attendees"))
        .into_iter()
        .collect()
}

/// RULE: the places a list of attendee items needs in a meeting are the places its
/// ADMISSIBLE items need, so an item the meeting is going to refuse — and an item naming an
/// identity it already holds — never carries the request past the attendees-per-meeting
/// ceiling; a request whose admissible items fit is served with those refusals reported per
/// item, and only one whose admissible items do not fit is refused as a whole.
#[tokio::test]
async fn the_attendee_ceiling_counts_only_the_items_a_meeting_would_admit() {
    let send_receive = capability_set("SendReceive", "SendReceive", "SendReceive");
    let content_without_video = capability_set("SendReceive", "None", "SendReceive");

    let cases: Vec<Case> = vec![
        Case {
            name: "the lowest ceiling AttendeeMax admits, one admissible item beside a \
                   content-forbidden one",
            token: "tok-mix-content",
            route: Route::BatchCreateAttendee,
            ceiling: ATTENDEE_MAX_COUNT_BOUNDS.0,
            video_resolution: "HD",
            content_resolution: "None",
            replica: false,
            held: Vec::new(),
            items: vec![
                item("user-ok", None),
                item("user-bad", Some(send_receive.clone())),
            ],
        },
        Case {
            name: "the same pair with the refused item FIRST, on the video axis",
            token: "tok-mix-video",
            route: Route::BatchCreateAttendee,
            ceiling: ATTENDEE_MAX_COUNT_BOUNDS.0,
            video_resolution: "None",
            content_resolution: "None",
            replica: false,
            held: Vec::new(),
            items: vec![
                item("user-bad", Some(send_receive.clone())),
                item("user-ok", None),
            ],
        },
        Case {
            name: "content reception without video reception, interleaved with admissible \
                   items that exactly fill the places left",
            token: "tok-mix-needs-video",
            route: Route::BatchCreateAttendee,
            ceiling: 3,
            video_resolution: "FHD",
            content_resolution: "FHD",
            replica: false,
            held: vec!["user-held"],
            items: vec![
                item("user-one", None),
                item("user-bad-a", Some(content_without_video.clone())),
                item("user-two", Some(send_receive.clone())),
                item("user-bad-b", Some(content_without_video.clone())),
            ],
        },
        Case {
            name: "a replica meeting refuses every set, so only the items carrying none take \
                   a place",
            token: "tok-mix-replica",
            route: Route::BatchCreateAttendee,
            ceiling: 2,
            video_resolution: "HD",
            content_resolution: "FHD",
            replica: true,
            held: Vec::new(),
            items: vec![
                item("user-plain-a", None),
                item("user-caps-a", Some(send_receive.clone())),
                item("user-caps-b", Some(content_without_video.clone())),
                item("user-plain-b", None),
            ],
        },
        Case {
            name: "an identity the meeting already holds takes no further place beside a \
                   refused item",
            token: "tok-mix-idempotent",
            route: Route::BatchCreateAttendee,
            ceiling: 2,
            video_resolution: "HD",
            content_resolution: "None",
            replica: false,
            held: vec!["user-held-a", "user-held-b"],
            items: vec![
                item("user-held-a", None),
                item("user-bad", Some(send_receive.clone())),
            ],
        },
        Case {
            name: "the admissible items alone overshoot the places left by one, so the whole \
                   request is refused",
            token: "tok-over-by-one",
            route: Route::BatchCreateAttendee,
            ceiling: 3,
            video_resolution: "HD",
            content_resolution: "None",
            replica: false,
            held: vec!["user-held"],
            items: vec![
                item("user-one", None),
                item("user-two", None),
                item("user-three", None),
                item("user-bad", Some(send_receive.clone())),
            ],
        },
        Case {
            name: "a meeting already at its ceiling still refuses a request whose admissible \
                   item would not fit",
            token: "tok-over-full",
            route: Route::BatchCreateAttendee,
            ceiling: 1,
            video_resolution: "None",
            content_resolution: "None",
            replica: false,
            held: vec!["user-held"],
            items: vec![
                item("user-bad", Some(send_receive.clone())),
                item("user-new", None),
            ],
        },
        Case {
            name: "the meeting a create mints: one admissible item beside a refused one under \
                   the lowest ceiling",
            token: "tok-create-mix",
            route: Route::CreateMeetingWithAttendees,
            ceiling: ATTENDEE_MAX_COUNT_BOUNDS.0,
            video_resolution: "HD",
            content_resolution: "None",
            replica: false,
            held: Vec::new(),
            items: vec![
                item("user-ok", None),
                item("user-bad", Some(send_receive.clone())),
            ],
        },
        Case {
            name: "the meeting a create mints as a REPLICA: the sets it refuses take no place",
            token: "tok-create-replica",
            route: Route::CreateMeetingWithAttendees,
            ceiling: 2,
            video_resolution: "HD",
            content_resolution: "FHD",
            replica: true,
            held: Vec::new(),
            items: vec![
                item("user-caps", Some(send_receive.clone())),
                item("user-plain-a", None),
                item("user-plain-b", None),
            ],
        },
        Case {
            name: "the meeting a create mints: more admissible items than it would admit",
            token: "tok-create-over",
            route: Route::CreateMeetingWithAttendees,
            ceiling: 2,
            video_resolution: "HD",
            content_resolution: "None",
            replica: false,
            held: Vec::new(),
            items: vec![
                item("user-one", None),
                item("user-bad", Some(send_receive.clone())),
                item("user-two", None),
                item("user-three", None),
            ],
        },
    ];

    let router = router();
    // A meeting for the replica rows to replicate, created once and never added to.
    let primary = new_meeting(&router, "tok-primary", None).await;

    let mut served_rows = 0usize;
    let mut refused_rows = 0usize;
    let mut rows_only_the_refusals_would_have_sunk = 0usize;

    for case in &cases {
        let name = case.name;
        // What the rule says this request needs and gets, computed from the row alone.
        let refusals: Vec<Option<String>> = case.items.iter().map(|it| refusal_for(case, it)).collect();
        let admitted: Vec<String> = case
            .items
            .iter()
            .zip(&refusals)
            .filter(|(_, refusal)| refusal.is_none())
            .map(|(it, _)| string_member(it, "ExternalUserId"))
            .collect();
        let refused: Vec<(String, String)> = case
            .items
            .iter()
            .zip(&refusals)
            .filter_map(|(it, refusal)| {
                refusal
                    .clone()
                    .map(|message| (string_member(it, "ExternalUserId"), message))
            })
            .collect();
        let held: BTreeSet<String> = case.held.iter().map(|user| (*user).to_string()).collect();
        let places: BTreeSet<&String> = admitted.iter().filter(|user| !held.contains(*user)).collect();
        let fits = held.len() + places.len() <= case.ceiling;
        let every_item_counted: BTreeSet<String> = case
            .items
            .iter()
            .map(|it| string_member(it, "ExternalUserId"))
            .filter(|user| !held.contains(user))
            .collect();
        if fits {
            served_rows += 1;
            if held.len() + every_item_counted.len() > case.ceiling {
                rows_only_the_refusals_would_have_sunk += 1;
            }
        } else {
            refused_rows += 1;
        }
        assert!(
            !refused.is_empty(),
            "case {name:?}: every row of this table carries at least one item the meeting \
             refuses"
        );

        let (meeting_id, reply) = send(&router, case, &primary).await;

        if fits {
            assert_eq!(
                (reply.status, reply.error_code.as_deref()),
                (200, None),
                "case {name:?} ({}): a request whose admissible items fit must be served, got \
                 {} {:?} with {:?}",
                case.route.name(),
                reply.status,
                reply.error_code,
                reply.body
            );
            assert_eq!(
                external_user_ids(&list_member(&reply, "Attendees")),
                admitted,
                "case {name:?} ({}): expected exactly the admissible items created, in request \
                 order, got {:?}",
                case.route.name(),
                reply.body.get("Attendees")
            );
            let reported: Vec<(String, String)> = list_member(&reply, "Errors")
                .iter()
                .map(|entry| {
                    assert_eq!(
                        string_member(entry, "ErrorCode"),
                        BAD_REQUEST_CODE,
                        "case {name:?} ({}): an Errors entry must carry the refusal's code, got \
                         {entry:?}",
                        case.route.name()
                    );
                    (
                        string_member(entry, "ExternalUserId"),
                        string_member(entry, "ErrorMessage"),
                    )
                })
                .collect();
            assert_eq!(
                reported,
                refused,
                "case {name:?} ({}): expected the refused items reported per item, got {:?}",
                case.route.name(),
                reply.body.get("Errors")
            );

            // Round trip: the meeting holds the identities it already held plus exactly the
            // admissible ones — a refused item left no trace.
            let meeting_id = meeting_id.unwrap_or_else(|| {
                panic!("case {name:?}: a served request must leave a meeting behind")
            });
            let listed = held_identities(&router, &meeting_id, name).await;
            let expected: BTreeSet<String> = held.iter().cloned().chain(admitted).collect();
            assert_eq!(
                listed, expected,
                "case {name:?} ({}): expected the meeting to hold {expected:?}, got {listed:?}",
                case.route.name()
            );
        } else {
            assert_eq!(
                (reply.status, reply.error_code.as_deref()),
                (400, Some("LimitExceededException")),
                "case {name:?} ({}): expected the modelled 400 LimitExceededException, got {} \
                 {:?} with {:?}",
                case.route.name(),
                reply.status,
                reply.error_code,
                reply.body
            );
            assert_eq!(
                reply.message().as_deref(),
                Some(capacity_refusal_message(case.ceiling).as_str()),
                "case {name:?} ({}): unexpected refusal message in {:?}",
                case.route.name(),
                reply.body
            );
            match &meeting_id {
                // The batch route refused: the meeting holds exactly what it held before,
                // not even the items that would have fitted.
                Some(meeting_id) => {
                    let listed = held_identities(&router, meeting_id, name).await;
                    assert_eq!(
                        listed, held,
                        "case {name:?} ({}): a refused request adds nobody, expected \
                         {held:?}, got {listed:?}",
                        case.route.name()
                    );
                }
                // The create route refused: no meeting was stored at all, so the answer
                // carries none.
                None => assert_eq!(
                    case.route,
                    Route::CreateMeetingWithAttendees,
                    "case {name:?}: only the create route can answer without a meeting"
                ),
            }
        }
    }

    assert!(
        served_rows > 0 && refused_rows > 0,
        "the table must both serve and refuse requests, got {served_rows} served and \
         {refused_rows} refused"
    );
    assert!(
        rows_only_the_refusals_would_have_sunk > 0,
        "the table must carry a row that fits only because the items the meeting refuses \
         take no place, got {rows_only_the_refusals_would_have_sunk}"
    );
}
