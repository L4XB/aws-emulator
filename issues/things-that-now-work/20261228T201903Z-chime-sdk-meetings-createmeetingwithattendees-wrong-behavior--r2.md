Issue-Severity: LOW
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.chimesdkmeetings#ChimeMeetingsSDKService
Issue-Commit: 073a12ac6dd4dd142d66c4efdf58e9560f0baf0a

# MAX_MEETINGS' own doc names only CreateMeeting as growing the meetings map, contradicting the bound table in the same file and both create handlers

_Filed: 2026-12-28T20:19:03Z_
_Operation: CreateMeetingWithAttendees | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `073a12ac6dd4dd142d66c4efdf58e9560f0baf0a`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`state.rs` carries two censuses of WHICH operations grow the `meetings` map against the store ceiling, and they disagree.

The bound table in the module header names BOTH creates. The doc comment on `MAX_MEETINGS` itself — the constant that table links to — names only `CreateMeeting`, so the sentence that justifies the number understates which calls the number bounds. The code is unambiguous: `CreateMeetingWithAttendees` reaches the very same `crate::state::create_meeting`, which is the only place `store.meetings.insert(..)` is written, and it reads the same `meeting_capacity_refusal` before minting.

The consequence is the usual one this crate documents for a census that drifts (`attendee_admission.rs:35-38`: "exactly what each copy's comment promised the other two also followed — a promise nothing enforced"): a reader of the `MAX_MEETINGS` doc is told the second create does not count against the ceiling, which is the opposite of what the handler and the crate's own test assert. It is the same class of defect as the already-open "bound table in state.rs names only CreateAttendee as refused by the per-meeting attendee ceiling", on the OTHER row of the same table — that issue is about the `StoredMeeting::attendees` row, this one about the `MAX_MEETINGS` doc the `meetings` row links to.

## Evidence

Census A — `services/.../src/state.rs:25` (module header bound table) names both creates:
```
//! | [`ComAmazonawsChimesdkmeetingsChimemeetingssdkserviceState::meetings`] | [`MAX_MEETINGS`] | `DeleteMeeting`, or either create — `CreateMeeting` and `CreateMeetingWithAttendees` — is refused ([`meeting_capacity_refusal`]) |
```

Census B — `services/.../src/state.rs:169-170` (the doc of the very constant census A links to) names only one:
```
/// `meetings` grows by one record per `CreateMeeting` with a fresh `ClientRequestToken`
/// and shrinks only on `DeleteMeeting`, so without a ceiling its size is set by how many
/// requests a caller makes.
```

The code sides with census A:
- `services/.../src/ops/create_meeting.rs:271` — `let meeting_id = crate::state::create_meeting(`
- `services/.../src/ops/create_meeting_with_attendees.rs:351` — `let meeting_id = crate::state::create_meeting(`
- `services/.../src/state/meeting_creation.rs:183` — `store.meetings.insert(` (the only insert into the map)
- `services/.../src/state/meeting_creation.rs:6` — "`CreateMeeting` and `CreateMeetingWithAttendees` mint the same resource"
- `services/.../src/ops/create_meeting_with_attendees.rs:311` — `if let Some(refusal) = crate::state::meeting_capacity_refusal(&store)`

Test coverage that pins the code behaviour census B denies: `services/.../tests/all/meeting_ceiling_one_verdict.rs:7` ("every operation that mints a meeting — `CreateMeeting` and `CreateMeetingWithAttendees`") and `:268` `async fn both_creates_are_refused_and_admitted_by_the_one_store_verdict`, with `:216`/`:269` reading `state::MAX_MEETINGS`.

## Steps to Reproduce

1. Open `services/service-com-amazonaws-chimesdkmeetings-chimemeetingssdkservice/src/state.rs` and read line 25: the `meetings` row of the bound table says the store is released by `DeleteMeeting` and that "either create — `CreateMeeting` and `CreateMeetingWithAttendees`" is refused at `MAX_MEETINGS`.
2. Read lines 169-170 of the same file, the doc of `MAX_MEETINGS`: it says `meetings` "grows by one record per `CreateMeeting` with a fresh `ClientRequestToken`", naming one create only.
3. Follow `crate::state::create_meeting` to `src/state/meeting_creation.rs:183` — the single `store.meetings.insert(..)` — and grep its callers: `src/ops/create_meeting.rs:271` AND `src/ops/create_meeting_with_attendees.rs:351`.
4. Confirm with `tests/all/meeting_ceiling_one_verdict.rs::both_creates_are_refused_and_admitted_by_the_one_store_verdict`, which drives both routes to `state::MAX_MEETINGS` and asserts each is refused there — so the map grows on both creates, not on `CreateMeeting` alone.
