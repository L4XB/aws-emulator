Issue-Severity: MEDIUM
Issue-Gap-Class: validation
Issue-Commit: 1d9ca4db560513fce13197f0fca92127619d19f0

# Accept Video.MaxResolution:FHD / Content.MaxResolution:UHD without the MeetingFeatures:Attendee:MaxCount the model requires beside them

_Filed: 2026-12-09T00:37:03Z_
_Operation: CreateMeeting | Class: validation_

> _Note: this issue was identified against the code base at commit `1d9ca4db560513fce13197f0fca92127619d19f0`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

The model documents a co-requirement on `MeetingFeatures`: asking for the TOP resolution of either axis is only legal when the request also names `MeetingFeatures:Attendee:MaxCount`. `VideoFeatures$MaxResolution` says it for `FHD` and `ContentFeatures$MaxResolution` says it for `UHD`.

Neither create applies that rule. `CreateMeeting` (and `CreateMeetingWithAttendees`, which shares the same two pre-mint checks) refuses only the two OTHER prose rules of the same request — the `ExternalMeetingId` character pattern / reserved prefix (`external_identifier_refusal`) and the closed list of Regions on `MediaRegion` (`media_region_refusal`) — and then mints the meeting. A request naming `MeetingFeatures.Video.MaxResolution = "FHD"` with no `Attendee.MaxCount` is stored and answered 200; `attendee_ceiling` silently substitutes 25 for it instead of the call being refused.

This is the same CLASS of rule the crate already states it enforces by hand. `src/state/media_region.rs:10-14` sets out the practice explicitly: the shape "carries neither an enum nor a `@pattern` … so the boundary validator admits any 2..64 byte string and this module is what applies the documented list — exactly as `super::external_identifier_refusal` applies the documented rules of the caller-supplied external identifiers of the same request." `VideoResolution`/`ContentResolution` are enums, so the boundary validator admits `FHD`/`UHD`, and nothing in the crate applies the co-requirement that the documentation attaches to them.

The crate's own test suite states the rule as a MUST and then always satisfies it, so the gap is never exercised there — while a different test file creates exactly the combination the documentation forbids and depends on it succeeding.

## Evidence

MODEL (smithy_query(query="shape",shape="VideoFeatures")), `VideoFeatures$MaxResolution` doc:
  "Defaults to `HD`. To use `FHD`, you must also provide a `MeetingFeatures:Attendee:MaxCount` value and override the default size limit of 250 attendees."

MODEL (smithy_query(query="shape",shape="ContentFeatures")), `ContentFeatures$MaxResolution` doc:
  "Defaults to `FHD`. To use `UHD`, you must also provide a `MeetingFeatures:Attendee:MaxCount` value and override the default size limit of 250 attendees."

HANDLER — the only two prose rules `CreateMeeting` applies before minting, src/ops/create_meeting.rs:216-232:
```
        // The documented rules on `ExternalMeetingId` — its character pattern and the
        // reserved prefix — applied before anything is resolved, minted or stored.
        if let Some(refusal) = crate::state::external_identifier_refusal(
...
        if let Some(refusal) = crate::state::media_region_refusal(
            crate::state::MEDIA_REGION_MEMBER,
            &input.media_region,
        ) {
            return Err(CreateMeetingErrorModeled::BadRequestException(refusal).into());
        }
```
Nothing between that and `crate::state::create_meeting(...)` at src/ops/create_meeting.rs:263 looks at `input.meeting_features`. `CreateMeetingWithAttendees` has the identical pair at src/ops/create_meeting_with_attendees.rs:226-243 and the same omission.

WHAT THE CRATE DOES INSTEAD, src/state.rs:961-977:
```
pub fn attendee_ceiling(features: Option<&MeetingFeaturesConfiguration>) -> usize {
    let max_count = features ... .and_then(|attendee| attendee.max_count);
    if let Some(max_count) = max_count { ... }
    if video_max_resolution(features) == VIDEO_RESOLUTION_FHD
        || content_max_resolution(features) == CONTENT_RESOLUTION_UHD
    { REDUCED_MAX_ATTENDEES } else { DEFAULT_MAX_ATTENDEES }
}
```
so `FHD`-without-`MaxCount` is treated as a VALID meeting with a 25 ceiling rather than a refused request.

THE CRATE'S OWN STATEMENT OF THE RULE, tests/all/capability_resolution_catalog.rs:38-42:
```
/// The `MeetingFeatures.Attendee.MaxCount` a meeting must also name to ask for the top
/// resolution of an axis: `VideoFeatures$MaxResolution` ("To use `FHD`, you must also
/// provide a `MeetingFeatures:Attendee:MaxCount` value and override the default size limit
/// of 250 attendees") and `ContentFeatures$MaxResolution` (the same for `UHD`).
const OVERRIDDEN_ATTENDEE_MAX_COUNT: i64 = 250;
```
and tests/all/capability_resolution_catalog.rs:61-63 always supplies it, so no test there ever sends the forbidden combination:
```
    if video_resolution == "FHD" || content_resolution == "UHD" {
        config["Attendee"] = json!({ "MaxCount": OVERRIDDEN_ATTENDEE_MAX_COUNT });
    }
```

THE SAME CRATE RELYING ON THE GAP, tests/all/batch_create_attendee.rs:1075-1082 — an `FHD` video meeting created with NO `Attendee.MaxCount`:
```
        CapacityCase {
            name: "the reduced ceiling an FHD video meeting carries, a hundred items",
            token: "tok-cap-reduced",
            features: Some(json!({ "Video": { "MaxResolution": "FHD" } })),
            ceiling: REDUCED_ATTENDEE_CEILING,
```
That row's stated reason (tests/all/batch_create_attendee.rs:979-988) cites only the `AttendeeFeatures` note about the ceiling CHANGING; it does not address the `VideoFeatures$MaxResolution` sentence that makes the create itself inadmissible.

TEST COVERAGE for the refusal being asked for: none — no test in tests/all/ sends `Video.MaxResolution: FHD` or `Content.MaxResolution: UHD` without `Attendee.MaxCount` and asserts a refusal.

## Steps to Reproduce

1. POST /meetings with body {"ClientRequestToken":"tok-fhd","MediaRegion":"us-east-1","ExternalMeetingId":"ext-fhd","MeetingFeatures":{"Video":{"MaxResolution":"FHD"}}} — no MeetingFeatures.Attendee.MaxCount.
2. Observe HTTP 200 and a minted Meeting: the documented co-requirement "To use FHD, you must also provide a MeetingFeatures:Attendee:MaxCount value" was not enforced.
3. Repeat with {"MeetingFeatures":{"Content":{"MaxResolution":"UHD"}}} and no Attendee.MaxCount — also HTTP 200.
4. GET /meetings/{MeetingId} and note the meeting is live; BatchCreateAttendee against it is capped at 25 attendees (src/state.rs:970-976) rather than the create having been refused.
5. Compare with the sibling prose rules: POST /meetings with MediaRegion "xx-nowhere-1" is refused 400 BadRequestException by crate::state::media_region_refusal (src/ops/create_meeting.rs:227-232), showing the crate does enforce documented-but-unmodelled rules on this same request.
