Issue-Source: trace-sweep-divergence
Issue-Trace: chime-sdk-meetings-create-meeting-media-placement-network-type-enum
Issue-Step: task#3
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: chime-sdk-meetings-create-meeting-media-placement-network-type-enum chime-sdk-meetings-create-meeting-sns-topic-arn-pattern chime-sdk-meetings-create-meeting-tag-count-fifty-kept-fifty-one-refused chime-sdk-meetings-create-meeting-tag-key-pattern-and-charset-rule
Issue-Shape-Id: com.amazonaws.chimesdkmeetings#ChimeMeetingsSDKService
Issue-Key: chime-sdk-meetings|CreateMeeting|2xx->2xx|$.Meeting.MediaPlacement.AudioFallbackUrl
Issue-Key: chime-sdk-meetings|CreateMeeting|2xx->2xx|$.Meeting.MediaPlacement.EventIngestionUrl
Issue-Key: chime-sdk-meetings|CreateMeeting|2xx->2xx|$.Meeting.MediaPlacement.ScreenDataUrl
Issue-Key: chime-sdk-meetings|CreateMeeting|2xx->2xx|$.Meeting.MediaPlacement.ScreenSharingUrl
Issue-Key: chime-sdk-meetings|CreateMeeting|2xx->2xx|$.Meeting.MediaPlacement.ScreenViewingUrl
Issue-Key: chime-sdk-meetings|CreateMeeting|2xx->2xx|$.Meeting.MediaPlacement.SignalingUrl
Issue-Key: chime-sdk-meetings|CreateMeeting|2xx->2xx|$.Meeting.MediaPlacement.TurnControlUrl
Issue-Key: chime-sdk-meetings|GetMeeting|2xx->2xx|$.Meeting.MediaPlacement.AudioFallbackUrl
Issue-Key: chime-sdk-meetings|GetMeeting|2xx->2xx|$.Meeting.MediaPlacement.EventIngestionUrl
Issue-Key: chime-sdk-meetings|GetMeeting|2xx->2xx|$.Meeting.MediaPlacement.ScreenDataUrl
Issue-Key: chime-sdk-meetings|GetMeeting|2xx->2xx|$.Meeting.MediaPlacement.ScreenSharingUrl
Issue-Key: chime-sdk-meetings|GetMeeting|2xx->2xx|$.Meeting.MediaPlacement.ScreenViewingUrl
Issue-Key: chime-sdk-meetings|GetMeeting|2xx->2xx|$.Meeting.MediaPlacement.SignalingUrl
Issue-Key: chime-sdk-meetings|GetMeeting|2xx->2xx|$.Meeting.MediaPlacement.TurnControlUrl
Issue-Finder-Service: com.amazonaws.chimesdkmeetings#ChimeMeetingsSDKService
Issue-Trace-Services: com.amazonaws.chimesdkmeetings#ChimeMeetingsSDKService
Issue-Commit: af02df7e9e1f7e6eba58031a1bd9b0fdc43f6551

# MediaPlacement endpoints are announced on an authority the emulator is not served at

> _Note: this issue was identified against the code base at commit `af02df7e9e1f7e6eba58031a1bd9b0fdc43f6551`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateMeeting

## Description
Every operation that projects a `Meeting` composes its `MediaPlacement` through one place — `crate::state::media_placement` on `crate::state::announced_authority` (services/service-com-amazonaws-chimesdkmeetings-chimemeetingssdkservice/src/state/media_endpoints.rs) — and that one authority is NOT an address this emulator answers on. Two replayed steps diverge on it, one per projecting operation; they are two expressions of the same single fault, so both must be closed.

Cause 1 of 2: CreateMeeting's announced MediaPlacement (fixture chime-sdk-meetings-create-meeting-media-placement-network-type-enum, step task#3).
AWS: recorded behavior only. The model says nothing about the form of these members — `MediaPlacement$SignalingUrl`, `$AudioFallbackUrl`, `$ScreenDataUrl`, `$ScreenSharingUrl`, `$ScreenViewingUrl`, `$TurnControlUrl`, `$EventIngestionUrl` are each `String` with `@length(min: 0, max: 4096)` and a one-line doc ("The signaling URL.", "The audio fallback URL.", …) (Smithy: shape MediaPlacement in services/service-com-amazonaws-chimesdkmeetings-chimemeetingssdkservice/smithy-model/com-amazonaws-chimesdkmeetings-chimemeetingssdkservice.json). The recording therefore asserts each member by SHAPE and not by literal value — the corpus reports the expected side as `<shaped-not-asserted>` — because the real service's hosts are per-region media-service names. What the shape requires is the invariant the structure's own doc states ("A set of endpoints used by clients to connect to the media service group for an Amazon Chime SDK meeting"): the authority in each member is an address the announcing deployment SERVES that session at, with the scheme (`wss` for signaling/audio-fallback/screen, `https` for TURN-control and event ingestion) and the endpoint's own path and query (`/control/<MeetingId>`, `/calls/<MeetingId>`, `/v2/screen/<MeetingId>`, `/ws/connect?passcode=null&viewer_uuid=null&X-BitHub-Call-Id=<MeetingId>`, `/v2/turn_sessions`, `/v1/client-events`) unchanged. The fixed text of each value is its scheme, path and query; the only per-run part is the authority and the `MeetingId`.
Emulator: all seven members are composed on one authority that the emulator is not reached at. In this replay CreateMeeting answered 200 with `SignalingUrl` = `wss://127.0.0.1:34759/control/<MeetingId>`, `AudioFallbackUrl` = `wss://127.0.0.1:34759/calls/<MeetingId>`, `ScreenDataUrl` and `ScreenSharingUrl` = `wss://127.0.0.1:34759/v2/screen/<MeetingId>`, `ScreenViewingUrl` = `wss://127.0.0.1:34759/ws/connect?passcode=null&viewer_uuid=null&X-BitHub-Call-Id=<MeetingId>`, `TurnControlUrl` = `https://127.0.0.1:34759/v2/turn_sessions` and `EventIngestionUrl` = `https://127.0.0.1:34759/v1/client-events`, while the run's data listener — the one the replay drove these very requests through, and the one `crate::service::media_plane` is mounted on — accepts on a different port (:38363 for this run). The schemes, paths and queries are right; the authority is an address nothing on this process listens on. The port numbers are per-run values and are not themselves the requirement: the requirement is that the announced authority EQUAL the authority the data plane is served at, whichever one a run assigns.
Why: a client does exactly what these values are for — it dials them. `MediaPlacement` is the entire usable product of CreateMeeting, so a client handed an authority the emulator does not answer on gets a connection failure on signaling, audio fallback, screen and event ingestion, and can never join the meeting it just created. It is also the one failure mode this crate's own media plane exists to prevent: media_plane.rs states that an address this service publishes "therefore arrives HERE", and media_endpoints.rs states that "every address it composes is one of this process's own inbound addresses, so no value it reports leads off this machine" — the replay shows a published address that arrives nowhere.
Fix: the authority source behind the projection — `announced_authority` in src/state/media_endpoints.rs and the `::service_common::data_plane_addressing::emulator_endpoint_authority` reading it hands on (services/common/src/data_plane_addressing.rs), which takes the authority from `ctx.endpoint()`. That published base is reporting a port the front door is not served at, so the projection publishes an undialable address; the composition in `media_placement` (scheme, path, query) needs no change.
Traces: chime-sdk-meetings-create-meeting-media-placement-network-type-enum#task#3, with the same divergence in chime-sdk-meetings-create-meeting-sns-topic-arn-pattern#task#3, chime-sdk-meetings-create-meeting-tag-count-fifty-kept-fifty-one-refused#task#2 and chime-sdk-meetings-create-meeting-tag-key-pattern-and-charset-rule#task#3.

Cause 2 of 2: GetMeeting reads the same unreachable set back (fixture chime-sdk-meetings-create-meeting-media-placement-network-type-enum, step task#4).
AWS: recorded behavior only, same shape as Cause 1 — GetMeeting reports the meeting's endpoints, which are addresses the deployment serves that meeting's sessions at.
Emulator: GetMeeting answered 200 with the identical seven members on the same unreachable authority (`wss://127.0.0.1:34759/control/<MeetingId>` and the rest), because it projects through the same `StoredMeeting::announced_meeting`.
Why: the read-back path is how a second client obtains the endpoints for a meeting whose id was handed to it, so the defect is not confined to the creating client — every participant of every meeting is told to dial an address the emulator does not answer on.
Fix: the same one authority source; no separate change in src/ops/get_meeting.rs, which only calls `stored.announced_meeting(ctx)`.
Traces: chime-sdk-meetings-create-meeting-media-placement-network-type-enum#task#4, with the same divergence in chime-sdk-meetings-create-meeting-sns-topic-arn-pattern#task#4.

Scope against what is already open: two LOW issues touch this code but neither covers this divergence, because both state in as many words that no response changes — they are internal-documentation contradictions about WHERE the authority comes from: `20261227T162028Z-chime-sdk-meetings-getmeeting-wrong-behavior` (get_meeting.rs's comment) and `20261228T083639Z-chime-sdk-meetings-createmeeting-wrong-behavior--r5` (meeting_creation.rs's comment). This issue is the wire fault: whichever address the crate decides to publish, the one it does publish is not served. The crate's suite `tests/all/meeting_projection.rs::every_announced_media_endpoint_names_an_address_this_emulator_answers_on` asserts the invariant the replay falsifies, so it is passing against a composed authority rather than against the listener's.

## Evidence
Replay summary: trace_set_id simparity-wire-aws-v1, emulator_up true, 124 steps, 109 passed, 15 mismatched, score 87.9%. emulator_detail: "/__admin/health answered 200 and the :38363 data listener accepts".

Cause 1 — divergence key `service=chime-sdk-meetings|CreateMeeting|status=200->200|keys=$.Meeting.MediaPlacement.AudioFallbackUrl,$.Meeting.MediaPlacement.EventIngestionUrl,$.Meeting.MediaPlacement.ScreenDataUrl,$.Meeting.MediaPlacement.ScreenSharingUrl,$.Meeting.MediaPlacement.ScreenViewingUrl,$.Meeting.MediaPlacement.SignalingUrl,$.Meeting.MediaPlacement.TurnControlUrl`; fixture chime-sdk-meetings-create-meeting-media-placement-network-type-enum step task#3; expected 200, actual 200; 4 affected steps. Reported detail (one line per member):
  $.Meeting.MediaPlacement.AudioFallbackUrl: expected '<shaped-not-asserted>', got 'wss://127.0.0.1:34759/calls/f1b0178d-fb92-4c2c-a1c3-ca6142b408b6'
  $.Meeting.MediaPlacement.EventIngestionUrl: expected '<shaped-not-asserted>', got 'https://127.0.0.1:34759/v1/client-events'
  $.Meeting.MediaPlacement.ScreenDataUrl: expected '<shaped-not-asserted>', got 'wss://127.0.0.1:34759/v2/screen/f1b0178d-fb92-4c2c-a1c3-ca6142b408b6'
  $.Meeting.MediaPlacement.ScreenSharingUrl: expected '<shaped-not-asserted>', got 'wss://127.0.0.1:34759/v2/screen/f1b0178d-fb92-4c2c-a1c3-ca6142b408b6'
  $.Meeting.MediaPlacement.ScreenViewingUrl: expected '<shaped-not-asserted>', got 'wss://127.0.0.1:34759/ws/connect?passcode=null&viewer_uuid=null&X-BitHub-Call-Id=f1b0178d-fb92-4c2c-a1c3-ca6142b408b6'
  $.Meeting.MediaPlacement.SignalingUrl: expected '<shaped-not-asserted>', got 'wss://127.0.0.1:34759/control/f1b0178d-fb92-4c2c-a1c3-ca6142b408b6'
  $.Meeting.MediaPlacement.TurnControlUrl: expected '<shaped-not-asserted>', got 'https://127.0.0.1:34759/v2/turn_sessions'
(the meeting id above is a per-run value; the authority 127.0.0.1:34759 is the announced one, and :38363 is what this run's data listener accepts.)

Cause 2 — divergence key `service=chime-sdk-meetings|GetMeeting|status=200->200|keys=$.Meeting.MediaPlacement.AudioFallbackUrl,…,$.Meeting.MediaPlacement.TurnControlUrl`; fixture chime-sdk-meetings-create-meeting-media-placement-network-type-enum step task#4; expected 200, actual 200; 2 affected steps; byte-identical member values to Cause 1, as expected from the shared projection.

Note: `MediaPlacement$AudioHostUrl` is not among the diverging keys — only the seven members that carry a scheme and a path are asserted — so the divergence is exactly the set of members a client opens a session on plus the two deployment-wide HTTPS endpoints.

Code that composes them (one place for all projections): src/state/media_endpoints.rs:127-154 `media_placement(authority, meeting_id)`, called from `StoredMeeting::announced_meeting` at lines 90-101 with `announced_authority(ctx)` (lines 244-246), which returns `::service_common::data_plane_addressing::emulator_endpoint_authority(ctx)` = `url_authority(ctx.endpoint())` (services/common/src/data_plane_addressing.rs:462-466). The plane those addresses are supposed to reach is mounted on the SAME front door, not on a listener of its own: src/service.rs:48-51 and src/service/media_plane.rs:56-61 ("WHERE it is answered is the endpoint this emulator serves its whole surface at — the one the published address names"). Module invariant the replay falsifies: src/state/media_endpoints.rs:32-34 ("every address it composes is one of this process's own inbound addresses, so no value it reports leads off this machine").

## Steps to Reproduce
1. Replay fixture chime-sdk-meetings-create-meeting-media-placement-network-type-enum against the emulator and stop at step task#3 (CreateMeeting, 200).
2. Read `$.Meeting.MediaPlacement` out of that response and note the authority every member is composed on (this run: 127.0.0.1:34759).
3. Compare it with the authority the emulator's data plane actually accepts on — the listener the replay just drove this request through (this run: :38363), and the one src/service/media_plane.rs is mounted on. They differ, so the authority announced is not one this process answers at.
4. Dial any announced member at that authority — e.g. open a WebSocket handshake to the `SignalingUrl` value, or GET the `EventIngestionUrl` value. Nothing answers; the media plane that is supposed to serve those paths is listening on the other authority.
5. Continue to step task#4 (GetMeeting) of the same fixture and confirm the read-back reports the identical seven members on the identical unreachable authority — both operations project through `StoredMeeting::announced_meeting`.
6. Repeat with fixtures chime-sdk-meetings-create-meeting-sns-topic-arn-pattern (task#3, task#4), chime-sdk-meetings-create-meeting-tag-count-fifty-kept-fifty-one-refused (task#2) and chime-sdk-meetings-create-meeting-tag-key-pattern-and-charset-rule (task#3) to confirm the divergence is in the shared projection and not in one fixture's inputs.
7. After the fix, every member of a projected `MediaPlacement` must carry the authority the data listener accepts on, with its scheme, path and query unchanged, and a dial of each session member must reach `crate::service::media_plane` instead of failing to connect.
