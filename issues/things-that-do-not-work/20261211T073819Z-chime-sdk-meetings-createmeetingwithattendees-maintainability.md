Issue-Severity: LOW
Issue-Gap-Class: maintainability
Issue-Finder-Service: com.amazonaws.chimesdkmeetings#ChimeMeetingsSDKService
Issue-Commit: 9f9fa3ce30d29b9e276acf1b676562bdaa95411c

# The minted-ids -> AttendeeAdded notification rendering is written out twice in the two batch creation handlers

_Filed: 2026-12-11T07:38:19Z_
_Operation: CreateMeetingWithAttendees | Class: maintainability_

> _Note: this issue was identified against the code base at commit `9f9fa3ce30d29b9e276acf1b676562bdaa95411c`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`crate::state::admit_attendees` already states the per-LIST admission loop once for the two routes that carry a list of attendee items, and hands each handler back `AdmittedAttendees { attendees, minted, errors }`. `AdmittedAttendees::minted` exists for exactly ONE purpose, which its own doc states: it is the set of ids the meeting's notification targets are owed an attendee event for. But the translation of `minted` into those events — resolve each minted `AttendeeId` back to the stored `Attendee` of the meeting, then render it as `MeetingEvent::AttendeeAdded` — is written out verbatim in both handlers that consume `minted`: `src/ops/batch_create_attendee.rs:295-298` and `src/ops/create_meeting_with_attendees.rs:408-411`. The two copies are character-for-character the same iterator chain; they differ only in the binding the stored meeting is reached through (`meeting` vs `stored`).

That is the same class of duplication the crate has already removed twice in this exact code path — first the per-ITEM admission rule (extracted to `admit_attendee`), then the per-LIST loop (extracted to `admit_attendees`) — and it is the last residue of it. It can drift the same way: a change to WHICH minted attendees owe an event, or to how a minted id is resolved to the record the event names (for instance skipping an id whose attendee a concurrent call removed, or naming the attendee by a second member), has to be made twice and nothing makes the second copy follow the first. The crate's own standing rule is that this must not be left to a promise: `src/state/attendee_admission.rs:45-49` says the two list routes "report every outcome the same way, so the loop around the per-item rule is stated once too", and `src/state.rs:12-16` says a second copy of a shared derivation "would let two operations disagree about one meeting".

The fix is to state it once beside `admit_attendees` — a helper answering the `AttendeeAdded` events a given `minted` list owes against a stored meeting — and have both handlers call it (`CreateMeetingWithAttendees` prepending its own `MeetingStarted`, `BatchCreateAttendee` passing them straight to `meeting_notifications`). Every response member, every delivered record and every existing test stay byte-for-byte unchanged: the helper computes the same sequence in the same order.

## Evidence

WHAT THE SHARED RESULT ALREADY DECLARES — `src/state/attendee_admission.rs:300-303`, the doc of the very field both copies consume:
```
    /// The `AttendeeId`s this call MINTED, which is what the meeting's notification targets
    /// are owed an attendee event for: an item that resolved to an attendee the meeting
    /// already held added nobody, so it contributes none.
    pub minted: Vec<String>,
```

AND THE CRATE'S STANDING RULE FOR THIS CODE PATH — `src/state/attendee_admission.rs:45-49`:
```
//! The two routes that carry a LIST of items report every outcome the same way, so the loop
//! around the per-item rule is stated once too ([`admit_attendees`]): it walks the items,
//! collects the attendees as stored, the ids it minted and the refusals as modelled `Errors`
//! entries ([`AdmittedAttendees`]), and leaves each handler only the store failure to lift
//! into its own error enum ([`MeetingAbsentForList`]).
```
and `src/state.rs:12-16`:
```
//! The derivations beside the map — the GUID minting, the `MediaPlacement` endpoints (in
//! [`media_endpoints`]), the ARN, the documented capability defaults and the documented
//! attendee ceiling — live here rather than in a handler because several operation files
//! share them, and a second copy of any of them would let two operations disagree about one
//! meeting.
```

COPY 1 — `src/ops/batch_create_attendee.rs:289-302`:
```
        let notifications = store
            .meetings
            .get(&input.meeting_id)
            .map(|meeting| {
                crate::state::meeting_notifications(
                    meeting,
                    minted
                        .iter()
                        .filter_map(|attendee_id| meeting.attendees.get(attendee_id))
                        .map(crate::state::MeetingEvent::AttendeeAdded),
                    &crate::state::request_region(ctx.parts()),
                )
            })
            .unwrap_or_default();
```

COPY 2 — `src/ops/create_meeting_with_attendees.rs:406-413`, the same three-line chain verbatim:
```
        let mut events = vec![crate::state::MeetingEvent::MeetingStarted];
        events.extend(
            minted
                .iter()
                .filter_map(|attendee_id| stored.attendees.get(attendee_id))
                .map(crate::state::MeetingEvent::AttendeeAdded),
        );
        let notifications = crate::state::meeting_notifications(stored, events, &endpoint_region);
```

Both `minted` values come from the one shared loop, `src/state/attendee_admission.rs:325-348` (`admit_attendees`), reached at `src/ops/batch_create_attendee.rs:272-283` and `src/ops/create_meeting_with_attendees.rs:380-391`.

TEST COVERAGE that must stay green and unchanged: the rendering helper both copies feed is covered by the unit tests in `src/state/meeting_notifications.rs` — `one_record_reports_the_event_and_the_resources_it_is_about` (line 709, whose rows include `MeetingEvent::AttendeeAdded(&one)` at line 726), `a_meeting_with_no_configured_target_is_owed_no_record` (line 849, same event at line 872) and `each_configured_member_names_the_target_its_own_arn_addresses` (line 609). The two batch creation routes themselves are covered end-to-end by `tests/all/batch_create_attendee.rs`, `tests/all/create_meeting_with_attendees.rs`, `tests/all/attendee_list_admission_one_loop.rs` and `tests/all/batch_attendee_request_validation.rs`; none of those asserts on delivered notification records (grep for `NotificationsConfiguration` under `tests/` returns no matches), so collapsing the duplicate chain changes no assertion in the suite.

## Steps to Reproduce

1. Open services/service-com-amazonaws-chimesdkmeetings-chimemeetingssdkservice/src/ops/batch_create_attendee.rs and read lines 289-302: `minted.iter().filter_map(|attendee_id| meeting.attendees.get(attendee_id)).map(crate::state::MeetingEvent::AttendeeAdded)`.
2. Open src/ops/create_meeting_with_attendees.rs and read lines 406-413: the identical chain, `minted.iter().filter_map(|attendee_id| stored.attendees.get(attendee_id)).map(crate::state::MeetingEvent::AttendeeAdded)`.
3. Note both `minted` vectors are produced by the one shared loop `crate::state::admit_attendees` (src/state/attendee_admission.rs:325-348), and that `AdmittedAttendees::minted` (src/state/attendee_admission.rs:300-303) documents itself as existing precisely for this event rendering.
4. Change how a minted id is turned into an event in one copy — e.g. skip an id the meeting no longer holds, or name the attendee by a second member — and observe nothing forces the other route to follow, although src/state/attendee_admission.rs:45-49 states the two list routes report every outcome the same way and src/state.rs:12-16 forbids a second copy of a shared derivation.
5. Confirm no test pins the duplicate: `grep -r NotificationsConfiguration services/service-com-amazonaws-chimesdkmeetings-chimemeetingssdkservice/tests` returns no matches, so stating the chain once beside `admit_attendees` leaves every response and every existing test unchanged.
