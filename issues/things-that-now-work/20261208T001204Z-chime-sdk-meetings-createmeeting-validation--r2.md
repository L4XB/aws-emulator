Issue-Severity: MEDIUM
Issue-Gap-Class: validation
Issue-Commit: 1d73fdd6b43cc95fe51bc71bc6e1de0f21813e09

# MediaRegion is stored unchecked, although the member's own documentation states the closed list of available values and nothing in the model enforces it

_Filed: 2026-12-08T00:12:04Z_
_Operation: CreateMeeting | Class: validation_

> _Note: this issue was identified against the code base at commit `1d73fdd6b43cc95fe51bc71bc6e1de0f21813e09`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`CreateMeeting` (and `CreateMeetingWithAttendees`) take the caller's `MediaRegion` and persist it verbatim. No code path in the crate ever compares it against the list of values the member's own documentation states — a `grep` for `media_region` over `src/` finds only the struct field, the store write and the projection/notification reads, never a verdict.

The `MediaRegion` SHAPE carries no `@pattern` and no enum (it is `string, length 2..64`), so the boundary validator admits ANY 2..64 byte string: `MediaRegion: "not-a-region"`, `MediaRegion: "xx"`, `MediaRegion: "us-east-99"` all reach the handler and all become a stored meeting that `GetMeeting` reports back and that a notification record names as its `mediaRegion`.

This is exactly the class of rule the crate already decided it owns for the other caller-supplied member of the same request. `ExternalMeetingId`'s character pattern and reserved prefix are documented in prose and carried by no Smithy trait, and `src/state.rs` says in so many words that this is why the HANDLER has to apply them — then `CreateMeeting` applies them at the top of `handle`, three statements before it hands `MediaRegion` on unchecked. One documented-but-unmodelled rule on this request is enforced; the other, on the member the operation's own summary calls out ("Creates a new Amazon Chime SDK meeting in the specified media Region"), is not.

The modelled refusal for it is the one the operation already declares for every other rule it enforces itself: `BadRequestException` (HTTP 400, "The input parameters don't match the service's restrictions."), worded through `crate::state::bad_request` like the two `ExternalMeetingId` refusals beside it.

## Evidence

The model sentence that states the rule — `smithy_query(query="doc", shape="CreateMeetingRequest", member="MediaRegion")`:
```
The Region in which to create the meeting.
Available values: af-south-1, ap-northeast-1, ap-northeast-2, ap-south-1, ap-southeast-1,
ap-southeast-2, ca-central-1, eu-central-1, eu-north-1, eu-south-1, eu-west-1, eu-west-2,
eu-west-3, sa-east-1, us-east-1, us-east-2, us-west-1, us-west-2.
Available values in Amazon Web Services GovCloud (US) Regions: us-gov-east-1, us-gov-west-1.
```

Nothing in the model enforces it — `smithy_query(query="shape", shape="MediaRegion")`:
```
{"MediaRegion": {"type": "string", "length": {"min": 2, "max": 64}}}
```
No `@pattern`, no enum, so the boundary validator passes any 2..64 byte string.

The handler hands the value straight to the store — `src/ops/create_meeting.rs:249-257`:
```rust
        let meeting_id = crate::state::create_meeting(
            &mut store,
            &mut tags,
            &endpoint_region,
            crate::state::MeetingCreate {
                call: crate::state::MeetingCreateCall::Meeting,
                client_request_token: input.client_request_token,
                external_meeting_id: input.external_meeting_id,
                media_region: input.media_region,
```
and it is persisted as supplied — `src/state/meeting_creation.rs:89-92`:
```rust
        // Caller-owned: stored as supplied, so a reader reports what was asked for.
        meeting_host_id: request.meeting_host_id,
        external_meeting_id: Some(request.external_meeting_id),
        media_region: Some(request.media_region),
```
The sibling rule the SAME handler does enforce, eleven lines earlier — `src/ops/create_meeting.rs:211-218`:
```rust
        // The documented rules on `ExternalMeetingId` — its character pattern and the
        // reserved prefix — applied before anything is resolved, minted or stored.
        if let Some(refusal) = crate::state::external_identifier_refusal(
            crate::state::EXTERNAL_MEETING_ID_MEMBER,
            &input.external_meeting_id,
        ) {
            return Err(CreateMeetingErrorModeled::BadRequestException(refusal).into());
        }
```
and the crate's own statement of WHY a documented-but-unmodelled rule is the handler's to apply — `src/state.rs:271-273`:
```rust
/// NEITHER shape carries a Smithy `@pattern` trait (both are `string, length 2..64,
/// sensitive`), so nothing enforces the pattern before a handler and
/// [`external_identifier_pattern_refusal`] is what applies it.
```
The crate also already reads the documentation as a CLOSED list — `tests/all/meeting_attendee_lifecycle.rs:278-279`:
```rust
    // `MediaRegion`'s own documentation lists the Regions a meeting may be created in;
    // these rows are drawn from it, including a GovCloud one.
```
and `tests/all/meeting_projection.rs:225-226`:
```rust
    // Regions drawn from `MediaRegion`'s own documented list, including a GovCloud one,
    // since the Region is what fills the host's region label.
```

Test coverage: every `MediaRegion` value in the suite is drawn from that documented list — `tests/all/meeting_arn_region.rs:137-158` (`us-east-1`, `eu-west-2`, `ap-southeast-2`, `sa-east-1`, `us-gov-west-1`), `tests/all/meeting_projection.rs:231-254`, `tests/all/meeting_attendee_lifecycle.rs:283-317`. No test anywhere in the crate sends a value outside the list, so nothing pins the current acceptance.

Same unchecked path in the sibling create — `src/ops/create_meeting_with_attendees.rs:335`:
```rust
                media_region: input.media_region,
```
(`src/ops/create_meeting_with_attendees.rs:222-231` applies the `ExternalMeetingId` rules there too, so the asymmetry is identical in both creates.)

## Steps to Reproduce

1. CreateMeeting(ClientRequestToken='tok-bad-region', MediaRegion='not-a-region', ExternalMeetingId='ext-bad-region').
2. Observe HTTP 200 and a minted Meeting whose MediaRegion is reported as 'not-a-region', rather than the modelled 400 BadRequestException the operation declares for input that does not match the service's restrictions.
3. GetMeeting(MeetingId=<the minted id>) — the stored record reports MediaRegion='not-a-region', so the value is persisted and read back.
4. Contrast with the other caller-supplied identifier on the same request, whose documented-but-unmodelled rule IS enforced: CreateMeeting(ClientRequestToken='tok-bad-ext', MediaRegion='us-east-1', ExternalMeetingId='$ext') answers 400 BadRequestException "Validation error for ExternalMeetingId, value must match the pattern ...".
5. Same for the sibling create: CreateMeetingWithAttendees(ClientRequestToken='tok-bad-region-2', MediaRegion='xx', ExternalMeetingId='ext-bad-region-2', Attendees=[{'ExternalUserId': 'user-a'}]) answers 200 with a meeting whose MediaRegion is 'xx'.
