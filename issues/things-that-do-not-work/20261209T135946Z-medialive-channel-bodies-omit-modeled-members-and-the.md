Issue-Source: trace-sweep-divergence
Issue-Trace: medialive-channel-alerts-on-an-idle-channel
Issue-Step: task#5
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: medialive-channel-alerts-on-an-idle-channel medialive-channel-class-upgrade-to-standard medialive-idle-channel-stop-is-accepted-and-stays-idle medialive-cmc-traj-attached-input-conflicts-and-delete-order medialive-cmc-traj-role-mistakes-and-idempotent-retry
Issue-Shape-Id: com.amazonaws.medialive#MediaLive
Issue-Key: medialive|CreateChannel|2xx->2xx|$.channel.inputAttachments[*].inputSettings.captionSelectors
Issue-Key: medialive|CreateChannel|2xx->2xx|$.channel.inputSpecification.sliceMode
Issue-Key: medialive|CreateChannel|2xx->2xx|$.channel.maintenanceWindow
Issue-Key: medialive|DescribeChannel|2xx->2xx|$.inputAttachments[*].inputSettings.captionSelectors
Issue-Key: medialive|DescribeChannel|2xx->2xx|$.inputSpecification.sliceMode
Issue-Key: medialive|DescribeChannel|2xx->2xx|$.maintenanceWindow
Issue-Key: medialive|DeleteChannel|2xx->2xx|$.inputAttachments[*].inputSettings.captionSelectors
Issue-Key: medialive|DeleteChannel|2xx->2xx|$.inputSpecification.sliceMode
Issue-Key: medialive|DeleteChannel|2xx->2xx|$.maintenanceWindow
Issue-Key: medialive|ListAlerts|2xx->4xx|$.alerts
Issue-Key: medialive|ListAlerts|2xx->4xx|status
Issue-Key: medialive|ListAlerts|4xx->4xx|$.message
Issue-Key: medialive|UpdateChannelClass|4xx->2xx|$.message
Issue-Key: medialive|UpdateChannelClass|4xx->2xx|$headers.x-amzn-errortype
Issue-Key: medialive|UpdateChannelClass|4xx->2xx|status
Issue-Key: medialive|DescribeChannel|2xx->2xx|$.channelClass
Issue-Key: medialive|DescribeChannel|2xx->2xx|$.egressEndpoints[*]
Issue-Key: medialive|DescribeChannel|2xx->2xx|$.state
Issue-Key: medialive|UpdateChannelClass|2xx->4xx|$.channel
Issue-Key: medialive|UpdateChannelClass|2xx->4xx|status
Issue-Key: medialive|DescribeChannel|2xx->2xx|$.destinations[*].settings[*]
Issue-Key: medialive|DeleteChannel|2xx->2xx|$.destinations[*].settings[*]
Issue-Key: medialive|StopChannel|2xx->4xx|$.arn
Issue-Key: medialive|StopChannel|2xx->4xx|$.channelClass
Issue-Key: medialive|StopChannel|2xx->4xx|$.channelSecurityGroups
Issue-Key: medialive|StopChannel|2xx->4xx|$.destinations
Issue-Key: medialive|StopChannel|2xx->4xx|$.egressEndpoints
Issue-Key: medialive|StopChannel|2xx->4xx|$.encoderSettings
Issue-Key: medialive|StopChannel|2xx->4xx|$.id
Issue-Key: medialive|StopChannel|2xx->4xx|$.inputAttachments
Issue-Key: medialive|StopChannel|2xx->4xx|$.inputSpecification
Issue-Key: medialive|StopChannel|2xx->4xx|$.logLevel
Issue-Key: medialive|StopChannel|2xx->4xx|$.maintenance
Issue-Key: medialive|StopChannel|2xx->4xx|$.maintenanceStatus
Issue-Key: medialive|StopChannel|2xx->4xx|$.maintenanceWindow
Issue-Key: medialive|StopChannel|2xx->4xx|$.name
Issue-Key: medialive|StopChannel|2xx->4xx|$.pipelineDetails
Issue-Key: medialive|StopChannel|2xx->4xx|$.pipelinesRunningCount
Issue-Key: medialive|StopChannel|2xx->4xx|$.roleArn
Issue-Key: medialive|StopChannel|2xx->4xx|$.state
Issue-Key: medialive|StopChannel|2xx->4xx|$.tags
Issue-Key: medialive|StopChannel|2xx->4xx|status
Issue-Commit: 8ad954f83f7a6e7b84f5b4efdbb201c5ca060a2c

# medialive channel bodies omit modeled members and the channel-class, alert and stop paths diverge

> _Note: this issue was identified against the code base at commit `8ad954f83f7a6e7b84f5b4efdbb201c5ca060a2c`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateChannel

## Description
MediaLive channel projections drop two members AWS always serves and serve a third in a shape AWS never emits, the channel alert listing 404s on a live channel, UpdateChannelClass neither validates nor applies the class change correctly, and StopChannel refuses an IDLE channel. This bundle has 9 causes; all nine must be closed before submitting.

Cause 1 of 9 — inputAttachments[].inputSettings.captionSelectors is omitted where AWS serves an empty list.
AWS: CreateChannel (Smithy: POST /prod/channels, code 201, output Channel), DescribeChannel (GET /prod/channels/{ChannelId}, code 200) and DeleteChannel always serve InputSettings.CaptionSelectors (Smithy: InputSettings member CaptionSelectors -> __listOfCaptionSelector, jsonName captionSelectors) as a present, empty list for an attachment created without caption selectors — the member is `[]`, not absent.
Emulator: `captionSelectors` is absent (null) from every input attachment on all three operations.
Why: a client iterating the caption selectors of each attachment has to special-case null where AWS guarantees a list; strict deserializers and schema round-trips reject the body, and code that compares a round-tripped channel against the one it submitted reports a spurious drift.
Fix: the channel projection's InputSettings serializer — emit captionSelectors as an empty list rather than omitting it.
Traces: medialive-channel-alerts-on-an-idle-channel#task#5 (CreateChannel), #task#6 (DescribeChannel), #task#11 (DeleteChannel).

Cause 2 of 9 — inputSpecification.sliceMode is omitted.
AWS: the channel's InputSpecification on CreateChannel/DescribeChannel/DeleteChannel carries a `sliceMode` member alongside codec, resolution and maximumBitrate, with the value "MULTI_SLICE" for the channels in these recordings. Recorded behavior only, and the model understates the wire: the Smithy InputSpecification structure declares only Codec, MaximumBitrate and Resolution and has no SliceMode member.
Emulator: `sliceMode` is absent from inputSpecification on every channel response.
Why: sliceMode is part of how a channel's input is described; a client that reads it back to decide encoder behaviour, or that diffs a described channel against a desired spec, sees a member AWS always provides go missing and either crashes or concludes the channel differs from what it asked for.
Fix: the channel InputSpecification serializer / state — carry and emit sliceMode.
Traces: medialive-idle-channel-stop-is-accepted-and-stays-idle#setup#5 (CreateChannel), #task#6 (DescribeChannel), #task#9 (DeleteChannel), and the same member on medialive-channel-alerts-on-an-idle-channel#task#5/#task#6/#task#11.

Cause 3 of 9 — maintenanceWindow is served as a space-separated "DAY HH:MM" string instead of AWS's DAY_HHMM token.
AWS: the channel's maintenanceWindow is a single token of the form "<DAY>_<HHMM>" — the maintenance day name, an underscore, and the 24-hour start time with no colon (e.g. "TUESDAY_0700" for a Tuesday 07:00 window). The day and the time both come from the channel's own maintenance settings (Smithy: MaintenanceStatus {MaintenanceDay -> MaintenanceDay, MaintenanceStartTime, MaintenanceDeadline, MaintenanceScheduledDate}); the recordings assert the token's shape, and one asserts the exact value for a channel created with a 07:00 Tuesday window.
Emulator: "TUESDAY 07:00" where AWS serves "TUESDAY_0700", and "TUESDAY 16:00" on channels whose maintenance window the caller did not pin — a value whose shape is not AWS's token at all.
Why: the window is machine-read: schedulers parse it to avoid starting work inside the maintenance window. A space-and-colon rendering fails every parser written for AWS's token, and the second form additionally reports a window the channel's own maintenance settings do not describe. (Two resolved issues — 20261125T002126Z-medialive-channel-responses-carry-a-hardcoded-maintenancewindow-instead.md and 20261204T053921Z-medialive-channel-responses-serve-a-constant-maintenancewindow-string.md — addressed the constant value; the format divergence is still present and neither covers these fixture steps.)
Fix: the channel projection's maintenanceWindow serializer — render "<MaintenanceDay>_<HHMM>" from the channel's stored maintenance settings.
Traces: medialive-cmc-traj-attached-input-conflicts-and-delete-order#task#7 (DescribeChannel), #task#11 (DeleteChannel), medialive-cmc-traj-role-mistakes-and-idempotent-retry#task#9 (CreateChannel), medialive-idle-channel-stop-is-accepted-and-stays-idle#setup#5/#task#6/#task#9 (exact 'TUESDAY_0700').

Cause 4 of 9 — ListAlerts answers 404 for a channel that exists.
AWS: ListAlerts (Smithy: GET /prod/channels/{ChannelId}/alerts, code 200, output Alerts -> __listOfChannelAlert, paginated on NextToken; NotFoundException httpError 404 is modeled for an unknown channel) answers 200 with `alerts: []` for an existing IDLE channel that has raised no alert.
Emulator: 404, with no alerts member at all.
Why: a monitoring client reads this listing on a loop; a 404 for a channel it just created reads as "the channel is gone", so the caller tears down or alarms on a healthy channel. Treating "no alerts" as "no channel" inverts the meaning of the only status code that matters here.
Fix: the ListAlerts handler — resolve the channel and answer 200 with an empty alerts list when it holds no alerts, reserving 404 for an unknown channel.
Traces: medialive-channel-alerts-on-an-idle-channel#task#9.

Cause 5 of 9 — ListAlerts' stateFilter refusal is worded by the emulator.
AWS: ListAlerts refuses an unsupported `stateFilter` query value with 400 BadRequestException (modeled: BadRequestException httpError 400) and the message "Invalid desired alert state" — entirely fixed text; neither the rejected value nor the allowed set appears in it.
Emulator: 400 BadRequestException (status and code match) with "stateFilter must be one of SET, CLEARED, ALL, got PENDING" — an emulator-authored sentence that enumerates the allowed values and echoes the request's.
Why: the message is part of the error contract; a client matching AWS's fixed sentence to distinguish a bad filter from other 400s does not recognise the emulator's text. (The resolved maintainability issue 20261028T150846Z-medialive-listalerts-maintainability.md concerned where this rule lives, not its wording.)
Fix: the stateFilter validation shared by the alert listings — emit AWS's fixed sentence.
Traces: medialive-channel-alerts-on-an-idle-channel#task#10.

Cause 6 of 9 — UpdateChannelClass does not refuse a STANDARD upgrade whose destination has only one settings entry.
AWS: UpdateChannelClass (Smithy: PUT /prod/channels/{ChannelId}/channelClass, code 200, input ChannelClass required + Destinations -> __listOfOutputDestination, errors include BadRequestException httpError 400) refuses an upgrade to STANDARD in which a destination is given fewer than two settings entries, with 400 BadRequestException and the message "Exactly 2 destinations settings required for destination <destination id>" — fixed text "Exactly 2 destinations settings required for destination " with the destination's own id from the request appended. A STANDARD channel runs two pipelines, so each destination needs one URL per pipeline. No change is made.
Emulator: 200 — the request is accepted and the class change is performed.
Why: the caller gets no signal that its destination list cannot support two pipelines, so the misconfiguration is only discovered when the channel starts; and validation tests of the caller's own input handling pass here and fail against AWS.
Fix: UpdateChannelClass's validation, ahead of any mutation — require two settings entries per destination for a STANDARD target and refuse with AWS's message.
Traces: medialive-channel-class-upgrade-to-standard#task#7.

Cause 7 of 9 — the refused class change is committed anyway, leaving the channel in STANDARD/UPDATING with an extra egress endpoint.
AWS: after the refusal in cause 6, DescribeChannel still reports the channel's prior ChannelClass "SINGLE_PIPELINE", State "IDLE" and a single egressEndpoints entry — nothing about the channel changed.
Emulator: DescribeChannel reports channelClass "STANDARD", state "UPDATING" and a second egressEndpoints entry, i.e. the refused upgrade was applied and the channel was left in a transitional state.
Why: the client's view of the channel diverges permanently from AWS's: it believes it has a two-pipeline channel AWS never created, and the channel sits in UPDATING so every state-gated call (start, delete, further updates) takes the wrong branch.
Fix: UpdateChannelClass's handler — validate before mutating state, and roll nothing forward on the refusal path.
Traces: medialive-channel-class-upgrade-to-standard#task#8.

Cause 8 of 9 — the legitimate STANDARD upgrade is refused with 409, and the destination's second settings entry is never stored.
AWS: UpdateChannelClass with ChannelClass STANDARD and a destination carrying two settings entries answers 200 with the updated Channel (output member Channel -> Channel), and the channel afterwards reports both destination settings entries (the primary and the secondary URL) through DescribeChannel and DeleteChannel.
Emulator: 409 ConflictException with no channel body at all, and the subsequent DescribeChannel/DeleteChannel show `destinations[0].settings[1]` absent — the second URL was never stored.
Why: the upgrade AWS performs is impossible against the emulator, and even where the channel is read back the destination is missing the pipeline-1 URL, so a STANDARD channel has nowhere to send its second pipeline. Any client that upgrades a channel class is blocked outright.
Fix: UpdateChannelClass's handler and the destination writer behind it — accept the two-settings destination, persist both entries and answer 200 with the updated channel.
Traces: medialive-channel-class-upgrade-to-standard#task#9 (the 409), #task#10 (DescribeChannel missing settings[1]), #task#11 (DeleteChannel missing settings[1]).

Cause 9 of 9 — StopChannel on an IDLE channel answers 409 instead of 200.
AWS: StopChannel (Smithy: POST /prod/channels/{ChannelId}/stop, code 200, output the full channel projection) accepts a stop of a channel that is already IDLE and answers 200 with the channel's projection, State "IDLE" and PipelinesRunningCount 0 — the call is idempotent, so stopping a stopped channel is not a conflict.
Emulator: 409 with no channel body.
Why: stop-then-delete is the standard teardown; a 409 on an already-IDLE channel makes every idempotent retry and every "ensure stopped" pre-step fail, so teardown scripts abort on a channel that is already in the state they wanted.
Fix: StopChannel's state guard — treat IDLE as an accepted no-op and answer 200 with the channel's projection.
Traces: medialive-idle-channel-stop-is-accepted-and-stays-idle#task#7.

## Evidence
Replay of simparity-wire-aws-v1 against this checkout; every entry is a mismatch cluster with service medialive. Channel/input ids, generated names and role ARNs below are per-run fillers, not requirements.

1. Cause 1 — CreateChannel medialive-channel-alerts-on-an-idle-channel#task#5 (2 steps clustered), 201 both sides: `$.channel.inputAttachments[0].inputSettings.captionSelectors: missing (expected [], got None)`. DescribeChannel #task#6 (3 steps) and DeleteChannel #task#11: same at `$.inputAttachments[0].inputSettings.captionSelectors`.
2. Cause 2 — CreateChannel medialive-idle-channel-stop-is-accepted-and-stays-idle#setup#5: `$.channel.inputSpecification.sliceMode: missing (expected 'MULTI_SLICE', got None)`; DescribeChannel #task#6 (3 steps) and DeleteChannel #task#9: same at `$.inputSpecification.sliceMode`. Also present on medialive-channel-alerts-on-an-idle-channel#task#5/#task#6/#task#11.
3. Cause 3 — CreateChannel medialive-idle-channel-stop-is-accepted-and-stays-idle#setup#5: `$.channel.maintenanceWindow: value_mismatch (expected 'TUESDAY_0700', got 'TUESDAY 07:00')`. DescribeChannel medialive-cmc-traj-attached-input-conflicts-and-delete-order#task#7 (5 steps): `$.maintenanceWindow: value_mismatch (expected '<shaped-not-asserted>', got 'TUESDAY 16:00')` — the shaped assertion rejects the value's form. Same on DeleteChannel #task#11 (2 steps) and CreateChannel medialive-cmc-traj-role-mistakes-and-idempotent-retry#task#9 (2 steps).
4. Cause 4 — ListAlerts medialive-channel-alerts-on-an-idle-channel#task#9: `status: expected 200, got 404`; `$.alerts: missing (expected [], got None)`.
5. Cause 5 — ListAlerts #task#10, 400 both sides: expected `$.message` 'Invalid desired alert state'; got 'stateFilter must be one of SET, CLEARED, ALL, got PENDING'.
6. Cause 6 — UpdateChannelClass medialive-channel-class-upgrade-to-standard#task#7: `status: expected 400, got 200`; expected `$.message` 'Exactly 2 destinations settings required for destination vault' and an x-amzn-errortype header, got a 200 body with neither.
7. Cause 7 — DescribeChannel #task#8, 200 both sides: `$.channelClass: value_mismatch (expected 'SINGLE_PIPELINE', got 'STANDARD')`, `$.state: value_mismatch (expected 'IDLE', got 'UPDATING')`, `$.egressEndpoints[1]: extra (expected None, got {'sourceIp': '198.18.0.1'})`.
8. Cause 8 — UpdateChannelClass #task#9: `status: expected 200, got 409`; the whole `$.channel` object expected and absent. DescribeChannel #task#10 (2 steps) and DeleteChannel #task#11, 200 both sides: `$.destinations[0].settings[1]: missing (expected {'url': 's3://sim2real-probe-ml-out-0a90c418/secondary/out'}, got None)`.
9. Cause 9 — StopChannel medialive-idle-channel-stop-is-accepted-and-stays-idle#task#7: `status: expected 200, got 409`; the entire channel projection (name, id, arn, inputAttachments, state 'IDLE', pipelinesRunningCount 0, destinations, egressEndpoints, encoderSettings, roleArn, inputSpecification, logLevel, tags, channelClass, pipelineDetails, maintenance...) expected and absent.

Model references used (services/service-com-amazonaws-medialive-medialive/smithy-model): InputSettings member CaptionSelectors -> __listOfCaptionSelector (jsonName captionSelectors); InputSpecification structure {Codec, MaximumBitrate, Resolution} — no SliceMode member, so the model understates the recorded wire; MaintenanceStatus {MaintenanceDay -> MaintenanceDay, MaintenanceDeadline, MaintenanceScheduledDate, MaintenanceStartTime}; ListAlerts GET /prod/channels/{ChannelId}/alerts code 200, paginated {inputToken: NextToken, outputToken: NextToken, items: Alerts}, errors BadRequestException 400 and NotFoundException 404; UpdateChannelClass PUT /prod/channels/{ChannelId}/channelClass code 200 with required input ChannelClass -> ChannelClass and Destinations -> __listOfOutputDestination, errors BadRequestException 400, ConflictException 409, NotFoundException 404, UnprocessableEntityException 422, output Channel -> Channel; StopChannel POST /prod/channels/{ChannelId}/stop code 200 with the full channel projection and ConflictException 409 / NotFoundException 404.

## Steps to Reproduce
1. Clone this checkout, boot the emulator and replay the wire corpus simparity-wire-aws-v1. Every step below is one recorded fixture step.
2. Cause 1: POST /prod/channels with an inputAttachment whose inputSettings names only audioSelectors (medialive-channel-alerts-on-an-idle-channel#task#5) -> expect the 201 body's inputAttachments[0].inputSettings.captionSelectors to be []; observe it absent. Confirm on GET /prod/channels/{id} (#task#6) and DELETE /prod/channels/{id} (#task#11).
3. Cause 2: POST /prod/channels (medialive-idle-channel-stop-is-accepted-and-stays-idle#setup#5) -> expect inputSpecification.sliceMode 'MULTI_SLICE'; observe it absent. Confirm on GET (#task#6) and DELETE (#task#9).
4. Cause 3: read maintenanceWindow from the same create/describe/delete bodies -> expect the 'TUESDAY_0700' token form; observe 'TUESDAY 07:00'. On a channel with no pinned window (medialive-cmc-traj-attached-input-conflicts-and-delete-order#task#7) observe 'TUESDAY 16:00', which is not AWS's token shape at all.
5. Cause 4: GET /prod/channels/{id}/alerts on a freshly created IDLE channel (medialive-channel-alerts-on-an-idle-channel#task#9) -> expect 200 with alerts []; observe 404.
6. Cause 5: GET /prod/channels/{id}/alerts?stateFilter=PENDING (#task#10) -> expect 400 BadRequestException 'Invalid desired alert state'; observe 'stateFilter must be one of SET, CLEARED, ALL, got PENDING'.
7. Cause 6 + 7: PUT /prod/channels/{id}/channelClass with channelClass=STANDARD and a destination carrying one settings entry (medialive-channel-class-upgrade-to-standard#task#7) -> expect 400 BadRequestException 'Exactly 2 destinations settings required for destination <destId>' and no change; observe 200, then GET /prod/channels/{id} (#task#8) and observe channelClass STANDARD, state UPDATING and a second egressEndpoints entry.
8. Cause 8: PUT /prod/channels/{id}/channelClass with channelClass=STANDARD and the destination carrying two settings entries (#task#9) -> expect 200 with the updated channel; observe 409. Then GET (#task#10) and DELETE (#task#11) and observe destinations[0].settings[1] absent.
9. Cause 9: POST /prod/channels/{id}/stop on a channel already in IDLE (medialive-idle-channel-stop-is-accepted-and-stays-idle#task#7) -> expect 200 with the channel projection, state IDLE, pipelinesRunningCount 0; observe 409 with no body.
