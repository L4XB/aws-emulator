Issue-Severity: LOW
Issue-Gap-Class: maintainability
Issue-Commit: 7d0260587a02c6a9e6674cc59cf5a1d07cc170dc

# State the per-account meeting ceiling verdict once instead of inlining it in both create handlers

_Filed: 2026-12-07T11:24:07Z_
_Operation: CreateMeeting | Class: maintainability_

> _Note: this issue was identified against the code base at commit `7d0260587a02c6a9e6674cc59cf5a1d07cc170dc`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

The verdict "this store already holds the maximum number of meetings, so a create is refused with the modelled LimitExceededException" is written inline, identically, in BOTH handlers that mint a meeting — `CreateMeeting` and `CreateMeetingWithAttendees` — while the exactly parallel rule for the per-meeting ATTENDEE ceiling is stated once in `crate::state::attendee_capacity_refusal` precisely so the creation routes cannot drift apart. The two copies of the meeting-ceiling branch can drift: a change to the comparison (`>=` vs `>`), to the counted collection, or to the refusal payload has to be made twice, and nothing makes the second copy follow the first — which is the same failure mode the attendee helper's own doc comment says it exists to rule out. The crate's state header compounds it by documenting the release rule for `meetings` as if only one operation were refused by the bound. The fix is to move the branch behind one `state` helper (as `attendee_capacity_refusal` already is) and have each handler lift the returned payload into its own modelled error enum; every response byte and every existing test stays as it is, because both copies already build the same payload via `crate::state::meeting_limit_reached()`.

## Evidence

Copy 1 — services/service-com-amazonaws-chimesdkmeetings-chimemeetingssdkservice/src/ops/create_meeting.rs:236-243:
```
        // The ceiling is checked BEFORE anything is minted or stored, so a refused create
        // leaves the store exactly as it was.
        if store.meetings.len() >= crate::state::MAX_MEETINGS {
            return Err(CreateMeetingErrorModeled::LimitExceededException(
                crate::state::meeting_limit_reached(),
            )
            .into());
        }
```
Copy 2 — .../src/ops/create_meeting_with_attendees.rs:288-295 (same branch, same constant, same payload constructor, different error enum):
```
        // The ceiling is checked BEFORE anything is minted or stored, so a refused create
        // leaves the store exactly as it was.
        if store.meetings.len() >= crate::state::MAX_MEETINGS {
            return Err(CreateMeetingWithAttendeesErrorModeled::LimitExceededException(
                crate::state::meeting_limit_reached(),
            )
            .into());
        }
```
The rule this crate states for the parallel ceiling — .../src/state.rs:519-533:
```
/// The ceiling is a limit on the MEETING, so a call is judged as a whole and BEFORE
/// anything is minted: ... Every operation that adds attendees to a meeting — one at a time or in a
/// batch — reads this one verdict, so none of them can admit what another would refuse.
pub fn attendee_capacity_refusal(
    held: usize,
    incoming: usize,
    ceiling: usize,
) -> Option<LimitExceededException> {
```
and the store header that names only one of the two creates as the refused caller — .../src/state.rs:25:
```
//! | [`ComAmazonawsChimesdkmeetingsChimemeetingssdkserviceState::meetings`] | [`MAX_MEETINGS`] | `DeleteMeeting`, or `CreateMeeting` is refused |
```
Existing test coverage that must stay unchanged: `tests/all/meeting_creation_one_record.rs:3-13` drives BOTH create routes over the wire and asserts they mint the same record ("`CreateMeeting` and `CreateMeetingWithAttendees` mint the SAME resource"), and `tests/all/not_found_message.rs:969-998` asserts the shared payload: `("meeting_limit_reached", state::meeting_limit_reached().request_id)`.

## Steps to Reproduce

1. Open services/service-com-amazonaws-chimesdkmeetings-chimemeetingssdkservice/src/ops/create_meeting.rs and read lines 236-243: the meeting-ceiling branch is written inline in the handler.
2. Open .../src/ops/create_meeting_with_attendees.rs and read lines 288-295: the identical branch, constant and payload constructor appear a second time.
3. Compare with .../src/state.rs:519-533, where the parallel per-meeting attendee ceiling verdict is stated ONCE as `attendee_capacity_refusal`, with a doc comment saying every operation reads that one verdict "so none of them can admit what another would refuse".
4. Change one copy (for example the comparison operator or the counted map) and observe that nothing in the crate forces the other create route to follow, so the two creates can disagree about when a create is refused.
