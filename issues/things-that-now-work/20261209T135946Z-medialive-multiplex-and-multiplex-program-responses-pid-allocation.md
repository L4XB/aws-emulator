Issue-Source: trace-sweep-divergence
Issue-Trace: medialive-multiplex-program-lifecycle
Issue-Step: task#1
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: medialive-multiplex-program-lifecycle multiplex-update-settings-and-alerts medialive-stop-multiplex-that-never-started
Issue-Shape-Id: com.amazonaws.medialive#MediaLive
Issue-Key: medialive|CreateMultiplex|2xx->2xx|$.multiplex.destinations
Issue-Key: medialive|CreateMultiplex|2xx->2xx|$.multiplex.passthroughInterfaces
Issue-Key: medialive|DescribeMultiplex|2xx->2xx|$.destinations
Issue-Key: medialive|DescribeMultiplex|2xx->2xx|$.passthroughInterfaces
Issue-Key: medialive|StopMultiplex|2xx->2xx|$.destinations
Issue-Key: medialive|StopMultiplex|2xx->2xx|$.passthroughInterfaces
Issue-Key: medialive|DeleteMultiplex|2xx->2xx|$.destinations
Issue-Key: medialive|DeleteMultiplex|2xx->2xx|$.passthroughInterfaces
Issue-Key: medialive|UpdateMultiplex|2xx->2xx|$.multiplex.destinations
Issue-Key: medialive|UpdateMultiplex|2xx->2xx|$.multiplex.passthroughInterfaces
Issue-Key: medialive|CreateMultiplexProgram|2xx->2xx|$.multiplexProgram.channelId
Issue-Key: medialive|CreateMultiplexProgram|2xx->2xx|$.multiplexProgram.packetIdentifiersMap.aribCaptionsPid
Issue-Key: medialive|CreateMultiplexProgram|2xx->2xx|$.multiplexProgram.packetIdentifiersMap.audioPids[*]
Issue-Key: medialive|CreateMultiplexProgram|2xx->2xx|$.multiplexProgram.packetIdentifiersMap.dvbSubPids[*]
Issue-Key: medialive|CreateMultiplexProgram|2xx->2xx|$.multiplexProgram.packetIdentifiersMap.dvbTeletextPids[*]
Issue-Key: medialive|CreateMultiplexProgram|2xx->2xx|$.multiplexProgram.packetIdentifiersMap.ecmPid
Issue-Key: medialive|CreateMultiplexProgram|2xx->2xx|$.multiplexProgram.packetIdentifiersMap.etvPlatformPid
Issue-Key: medialive|CreateMultiplexProgram|2xx->2xx|$.multiplexProgram.packetIdentifiersMap.etvSignalPid
Issue-Key: medialive|CreateMultiplexProgram|2xx->2xx|$.multiplexProgram.packetIdentifiersMap.klvDataPids[*]
Issue-Key: medialive|CreateMultiplexProgram|2xx->2xx|$.multiplexProgram.packetIdentifiersMap.privateMetadataPid
Issue-Key: medialive|CreateMultiplexProgram|2xx->2xx|$.multiplexProgram.packetIdentifiersMap.scte27Pids[*]
Issue-Key: medialive|CreateMultiplexProgram|2xx->2xx|$.multiplexProgram.packetIdentifiersMap.scte35Pid
Issue-Key: medialive|CreateMultiplexProgram|2xx->2xx|$.multiplexProgram.packetIdentifiersMap.smpte2038Pid
Issue-Key: medialive|CreateMultiplexProgram|2xx->2xx|$.multiplexProgram.packetIdentifiersMap.timedMetadataPid
Issue-Key: medialive|CreateMultiplexProgram|2xx->2xx|$.multiplexProgram.pipelineDetails
Issue-Key: medialive|DescribeMultiplexProgram|2xx->2xx|$.channelId
Issue-Key: medialive|DescribeMultiplexProgram|2xx->2xx|$.packetIdentifiersMap.aribCaptionsPid
Issue-Key: medialive|DescribeMultiplexProgram|2xx->2xx|$.packetIdentifiersMap.audioPids[*]
Issue-Key: medialive|DescribeMultiplexProgram|2xx->2xx|$.packetIdentifiersMap.dvbSubPids[*]
Issue-Key: medialive|DescribeMultiplexProgram|2xx->2xx|$.packetIdentifiersMap.dvbTeletextPids[*]
Issue-Key: medialive|DescribeMultiplexProgram|2xx->2xx|$.packetIdentifiersMap.ecmPid
Issue-Key: medialive|DescribeMultiplexProgram|2xx->2xx|$.packetIdentifiersMap.etvPlatformPid
Issue-Key: medialive|DescribeMultiplexProgram|2xx->2xx|$.packetIdentifiersMap.etvSignalPid
Issue-Key: medialive|DescribeMultiplexProgram|2xx->2xx|$.packetIdentifiersMap.klvDataPids[*]
Issue-Key: medialive|DescribeMultiplexProgram|2xx->2xx|$.packetIdentifiersMap.privateMetadataPid
Issue-Key: medialive|DescribeMultiplexProgram|2xx->2xx|$.packetIdentifiersMap.scte27Pids[*]
Issue-Key: medialive|DescribeMultiplexProgram|2xx->2xx|$.packetIdentifiersMap.scte35Pid
Issue-Key: medialive|DescribeMultiplexProgram|2xx->2xx|$.packetIdentifiersMap.smpte2038Pid
Issue-Key: medialive|DescribeMultiplexProgram|2xx->2xx|$.packetIdentifiersMap.timedMetadataPid
Issue-Key: medialive|DescribeMultiplexProgram|2xx->2xx|$.pipelineDetails
Issue-Key: medialive|ListMultiplexPrograms|2xx->2xx|$.multiplexPrograms[*].channelId
Issue-Key: medialive|CreateMultiplexProgram|4xx->4xx|$.message
Issue-Key: medialive|CreateMultiplexProgram|4xx->4xx|$.validationErrors
Issue-Key: medialive|CreateMultiplexProgram|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: medialive|CreateMultiplexProgram|4xx->4xx|status
Issue-Key: medialive|UpdateMultiplexProgram|2xx->2xx|$.multiplexProgram.channelId
Issue-Key: medialive|UpdateMultiplexProgram|2xx->2xx|$.multiplexProgram.multiplexProgramSettings.programNumber
Issue-Key: medialive|UpdateMultiplexProgram|2xx->2xx|$.multiplexProgram.multiplexProgramSettings.serviceDescriptor.serviceName
Issue-Key: medialive|UpdateMultiplexProgram|2xx->2xx|$.multiplexProgram.multiplexProgramSettings.videoSettings.constantBitrate
Issue-Key: medialive|UpdateMultiplexProgram|2xx->2xx|$.multiplexProgram.packetIdentifiersMap.aribCaptionsPid
Issue-Key: medialive|UpdateMultiplexProgram|2xx->2xx|$.multiplexProgram.packetIdentifiersMap.audioPids[*]
Issue-Key: medialive|UpdateMultiplexProgram|2xx->2xx|$.multiplexProgram.packetIdentifiersMap.dvbSubPids[*]
Issue-Key: medialive|UpdateMultiplexProgram|2xx->2xx|$.multiplexProgram.packetIdentifiersMap.dvbTeletextPids[*]
Issue-Key: medialive|UpdateMultiplexProgram|2xx->2xx|$.multiplexProgram.packetIdentifiersMap.ecmPid
Issue-Key: medialive|UpdateMultiplexProgram|2xx->2xx|$.multiplexProgram.packetIdentifiersMap.etvPlatformPid
Issue-Key: medialive|UpdateMultiplexProgram|2xx->2xx|$.multiplexProgram.packetIdentifiersMap.etvSignalPid
Issue-Key: medialive|UpdateMultiplexProgram|2xx->2xx|$.multiplexProgram.packetIdentifiersMap.klvDataPids[*]
Issue-Key: medialive|UpdateMultiplexProgram|2xx->2xx|$.multiplexProgram.packetIdentifiersMap.privateMetadataPid
Issue-Key: medialive|UpdateMultiplexProgram|2xx->2xx|$.multiplexProgram.packetIdentifiersMap.scte27Pids[*]
Issue-Key: medialive|UpdateMultiplexProgram|2xx->2xx|$.multiplexProgram.packetIdentifiersMap.scte35Pid
Issue-Key: medialive|UpdateMultiplexProgram|2xx->2xx|$.multiplexProgram.packetIdentifiersMap.smpte2038Pid
Issue-Key: medialive|UpdateMultiplexProgram|2xx->2xx|$.multiplexProgram.packetIdentifiersMap.timedMetadataPid
Issue-Key: medialive|UpdateMultiplexProgram|2xx->2xx|$.multiplexProgram.pipelineDetails
Issue-Key: medialive|DeleteMultiplexProgram|2xx->2xx|$.channelId
Issue-Key: medialive|DeleteMultiplexProgram|2xx->2xx|$.packetIdentifiersMap.aribCaptionsPid
Issue-Key: medialive|DeleteMultiplexProgram|2xx->2xx|$.packetIdentifiersMap.audioPids[*]
Issue-Key: medialive|DeleteMultiplexProgram|2xx->2xx|$.packetIdentifiersMap.dvbSubPids[*]
Issue-Key: medialive|DeleteMultiplexProgram|2xx->2xx|$.packetIdentifiersMap.dvbTeletextPids[*]
Issue-Key: medialive|DeleteMultiplexProgram|2xx->2xx|$.packetIdentifiersMap.ecmPid
Issue-Key: medialive|DeleteMultiplexProgram|2xx->2xx|$.packetIdentifiersMap.etvPlatformPid
Issue-Key: medialive|DeleteMultiplexProgram|2xx->2xx|$.packetIdentifiersMap.etvSignalPid
Issue-Key: medialive|DeleteMultiplexProgram|2xx->2xx|$.packetIdentifiersMap.klvDataPids[*]
Issue-Key: medialive|DeleteMultiplexProgram|2xx->2xx|$.packetIdentifiersMap.privateMetadataPid
Issue-Key: medialive|DeleteMultiplexProgram|2xx->2xx|$.packetIdentifiersMap.scte27Pids[*]
Issue-Key: medialive|DeleteMultiplexProgram|2xx->2xx|$.packetIdentifiersMap.scte35Pid
Issue-Key: medialive|DeleteMultiplexProgram|2xx->2xx|$.packetIdentifiersMap.smpte2038Pid
Issue-Key: medialive|DeleteMultiplexProgram|2xx->2xx|$.packetIdentifiersMap.timedMetadataPid
Issue-Key: medialive|DeleteMultiplexProgram|2xx->2xx|$.pipelineDetails
Issue-Key: medialive|DeleteMultiplexProgram|2xx->2xx|status
Issue-Key: medialive|UpdateMultiplex|4xx->4xx|$.message
Issue-Key: medialive|UpdateMultiplex|4xx->4xx|$.validationErrors
Issue-Key: medialive|UpdateMultiplex|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: medialive|UpdateMultiplex|4xx->4xx|status
Issue-Key: medialive|ListMultiplexAlerts|2xx->4xx|$.alerts
Issue-Key: medialive|ListMultiplexAlerts|2xx->4xx|status
Issue-Commit: 8ad954f83f7a6e7b84f5b4efdbb201c5ca060a2c

# medialive multiplex and multiplex-program responses, PID allocation, updates and refusals diverge from AWS

> _Note: this issue was identified against the code base at commit `8ad954f83f7a6e7b84f5b4efdbb201c5ca060a2c`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateMultiplex

## Description
The MediaLive multiplex surface drops two members from every multiplex projection, serves a packet-identifier map that is not AWS's allocation, omits channelId from program projections, misclassifies two refusals, loses an update and reports the wrong status on a delete. This bundle has 8 causes; all eight must be closed before submitting.

Cause 1 of 8 — every multiplex projection omits destinations and passthroughInterfaces.
AWS: CreateMultiplex (Smithy: output Multiplex -> Multiplex, code 201), DescribeMultiplex, UpdateMultiplex (PUT /prod/multiplexes/{MultiplexId}, code 200, output Multiplex), StopMultiplex and DeleteMultiplex all serve the multiplex's `destinations` list (Smithy: Multiplex member Destinations -> __listOfMultiplexOutputDestination) and a `passthroughInterfaces` list. A multiplex that has been created but has no programs serves destinations as `[]`; once it has programs, destinations carries one MediaConnect entry per pipeline, each `{mediaConnectSettings: {entitlementArn: <arn>}}` with the entitlement ARN AWS minted for "Multiplex-<multiplex id>-pipeline-<n>". passthroughInterfaces is `[]` throughout. Recorded behavior for passthroughInterfaces: the modeled Multiplex structure declares Arn, AvailabilityZones, Destinations, Id, MultiplexSettings, Name, PipelinesRunningCount, ProgramCount, State and Tags and has NO PassthroughInterfaces member, so the model understates the wire.
Emulator: both members are absent (null) from all five responses.
Why: destinations is the only place a client learns the MediaConnect entitlement ARNs its multiplex outputs to — without them a downstream flow cannot be subscribed at all, so the multiplex is unusable end to end. The missing empty passthroughInterfaces breaks strict deserializers and channel-vs-desired diffs the same way.
Fix: the Multiplex response projection — emit destinations (populated from the per-pipeline MediaConnect entitlements the multiplex holds) and passthroughInterfaces on create, describe, update, stop and delete alike.
Traces: medialive-multiplex-program-lifecycle#task#1 (CreateMultiplex), #task#2 (DescribeMultiplex), medialive-stop-multiplex-that-never-started#task#3 (StopMultiplex), #task#5 (DeleteMultiplex), multiplex-update-settings-and-alerts#task#3 (UpdateMultiplex).

Cause 2 of 8 — a multiplex program's packetIdentifiersMap is not AWS's PID allocation.
AWS: CreateMultiplexProgram (Smithy: POST /prod/multiplexes/{MultiplexId}/programs, code 201, output MultiplexProgram whose PacketIdentifiersMap -> MultiplexProgramPacketIdentifiersMap), DescribeMultiplexProgram, UpdateMultiplexProgram and DeleteMultiplexProgram serve a fully populated packet-identifier map that AWS allocates for the program: audioPids is a run of 16 consecutive PIDs beginning at 42, dvbSubPids a run of 20 beginning at 58, and klvDataPids, scte27Pids, dvbTeletextPids and the scalar members (aribCaptionsPid, ecmPid, etvPlatformPid, etvSignalPid, privateMetadataPid, scte35Pid, smpte2038Pid, timedMetadataPid) are each present with their allocated values. The structure's members are modeled; the allocation itself is recorded behavior.
Emulator: the map is served but is a different, much shorter allocation — audioPids has a single entry 34 instead of 16 entries from 42, dvbSubPids a single entry 41 instead of 20 from 58, and the klv/scte27/teletext lists and the scalar PIDs are absent.
Why: these PIDs are what the downstream packager and the encoder are configured with. A client that reads audioPids to map its audio tracks onto transport-stream PIDs gets one PID where AWS gives sixteen, so multi-audio programs cannot be wired up; and every absent scalar PID is a stream the client cannot address.
Fix: the multiplex-program PID allocator and the MultiplexProgram projection — allocate and emit the full map (16 audio PIDs from 42, 20 DVB-sub PIDs from 58, and the remaining lists and scalars) on create, describe, update and delete.
Traces: medialive-multiplex-program-lifecycle#task#3 (CreateMultiplexProgram), #task#5 (DescribeMultiplexProgram), #task#8 (UpdateMultiplexProgram), #task#10 (DeleteMultiplexProgram).

Cause 3 of 8 — channelId is omitted from program projections where AWS serves an empty string.
AWS: MultiplexProgram's ChannelId (Smithy: MultiplexProgram member ChannelId -> __string, jsonName channelId, "The MediaLive channel associated with the program") is served as the empty string "" for a program with no channel attached — present and empty, not absent — on CreateMultiplexProgram, DescribeMultiplexProgram, ListMultiplexPrograms (whose summaries carry it too), UpdateMultiplexProgram and DeleteMultiplexProgram.
Emulator: `channelId` is absent (null) in all of them.
Why: a client reading channelId to decide whether a program is already bound to a channel has to special-case null against AWS's ""; the distinction between "unbound" and "the field was not served" is exactly what the member exists to express.
Fix: the MultiplexProgram / MultiplexProgramSummary serializer — emit channelId as "" when no channel is attached.
Traces: medialive-multiplex-program-lifecycle#task#6 (ListMultiplexPrograms), and the same member on #task#3, #task#5, #task#8 and #task#10.

Cause 4 of 8 — a duplicate ProgramName is refused 409 ConflictException instead of 422 with ValidationErrors.
AWS: CreateMultiplexProgram refuses a ProgramName already in use by a program of that multiplex with 422 UnprocessableEntityException (Smithy: UnprocessableEntityException httpError 422, modeled on CreateMultiplexProgram) carrying both a message and a ValidationErrors list. The message is "ProgramName The name you provided is already in use by a Multiplex program. Choose a name that isn't already used for channel programs, passthrough programs, or passthrough PIDs." — the offending member path "ProgramName", a space, then that fixed sentence — and ValidationErrors holds one entry `{elementPath: "ProgramName", errorMessage: "<the same fixed sentence>"}`. Neither half carries the name, the multiplex id or any other request value.
Emulator: 409 ConflictException with "Multiplex <multiplex id> already has a program named <program name>" and no validationErrors member.
Why: 422-with-ValidationErrors is how AWS reports a per-member validation failure; a client that reads validationErrors to point the user at the offending field gets nothing, and a client branching on 409-vs-422 (retry a conflict, surface a validation error) takes the wrong path.
Fix: CreateMultiplexProgram's name-uniqueness check — raise UnprocessableEntityException (422) with AWS's "<elementPath> <sentence>" message and the matching ValidationErrors entry.
Traces: medialive-multiplex-program-lifecycle#task#4.

Cause 5 of 8 — UpdateMultiplexProgram overwrites members AWS preserves and drops videoSettings.constantBitrate.
AWS: UpdateMultiplexProgram (Smithy: PUT /prod/multiplexes/{MultiplexId}/programs/{ProgramName}, code 200, input MultiplexProgramSettings -> MultiplexProgramSettings, output MultiplexProgram) answers with the program still reporting the ProgramNumber and ServiceDescriptor.ServiceName it was created with, and reports MultiplexProgramSettings.VideoSettings.ConstantBitrate. Recorded behavior only: the model types the input as a whole MultiplexProgramSettings and documents no per-member update rule, but the recording shows these identity members unchanged by the update and constantBitrate present in the answer.
Emulator: the response reports the replacement programNumber and serviceName the request carried, and omits videoSettings.constantBitrate entirely.
Why: ProgramNumber is the program's identity inside the transport stream — a client that reads it back after an update to configure its packager picks up a number AWS would not have changed, so the packager is pointed at the wrong program; and the absent constantBitrate leaves the caller unable to read back the video bitrate it just set.
Fix: UpdateMultiplexProgram's handler/state merge — preserve the program's programNumber and serviceDescriptor across an update, and carry videoSettings.constantBitrate into the response.
Traces: medialive-multiplex-program-lifecycle#task#8.

Cause 6 of 8 — DeleteMultiplexProgram answers 200 instead of 202.
AWS: DeleteMultiplexProgram answers HTTP 202 for an accepted program delete. Recorded behavior only, and the model understates it: the Smithy http trait on DeleteMultiplexProgram declares code 200 while the recording shows 202 — the delete is asynchronous, so AWS reports "accepted".
Emulator: 200.
Why: the status is how a client tells a completed delete from an accepted-and-settling one; a 200 makes the caller assume the program is gone and skip the confirming read, so a follow-on create that reuses the name races the still-settling delete.
Fix: DeleteMultiplexProgram's handler/response mapping — answer 202.
Traces: medialive-multiplex-program-lifecycle#task#10.

Cause 7 of 8 — UpdateMultiplex's transport-stream-bitrate refusal has the wrong status, bound, wording and no ValidationErrors.
AWS: UpdateMultiplex refuses a MultiplexSettings.TransportStreamBitrate outside its range with 422 UnprocessableEntityException (Smithy: UnprocessableEntityException httpError 422, modeled on UpdateMultiplex) and the message "multiplexSettings.transportStreamBitrate Valid transport stream bitrate range is 1000000 - 125000000" — the member path, a space, then the fixed sentence naming the bounds — plus ValidationErrors holding `{elementPath: "multiplexSettings.transportStreamBitrate", errorMessage: "Valid transport stream bitrate range is 1000000 - 125000000"}`. The rejected value does not appear in the message. The upper bound AWS states is 125000000; the model understates it — Smithy types the member as __integerMin1000000Max100000000.
Emulator: 400 BadRequestException with "multiplexSettings.transportStreamBitrate must be between 1000000 and 100000000, got 999999" and no validationErrors — wrong status, wrong error code, the model's narrower bound, an emulator-authored sentence and the request's value echoed back.
Why: a client branching on 409/422-vs-400 or reading validationErrors to point at the bad member gets neither; and because the emulator enforces 100000000 rather than 125000000, a bitrate between those two bounds that AWS accepts is refused here, so a valid configuration cannot be applied at all.
Fix: UpdateMultiplex's MultiplexSettings validation — use the 1000000–125000000 range, and refuse with UnprocessableEntityException (422), AWS's message template and the matching ValidationErrors entry.
Traces: multiplex-update-settings-and-alerts#task#4.

Cause 8 of 8 — ListMultiplexAlerts answers 404 for a multiplex that exists.
AWS: ListMultiplexAlerts (Smithy: GET /prod/multiplexes/{MultiplexId}/alerts, code 200, output Alerts -> __listOfMultiplexAlert, paginated on NextToken; NotFoundException httpError 404 is modeled for an unknown multiplex) answers 200 with `alerts: []` for an existing multiplex that has raised no alert.
Emulator: 404, with no alerts member at all.
Why: a monitoring loop reads this listing; a 404 for a multiplex the caller just created and updated reads as "the multiplex is gone", so the caller alarms on or tears down a healthy multiplex. 404 must mean "no such multiplex", not "no alerts".
Fix: the ListMultiplexAlerts handler — resolve the multiplex and answer 200 with an empty alerts list when it holds none.
Traces: multiplex-update-settings-and-alerts#task#8.

## Evidence
Replay of simparity-wire-aws-v1 against this checkout; every entry is a mismatch cluster with service medialive. Multiplex/program ids, generated names, entitlement ARNs and the rejected bitrate value below are per-run fillers, not requirements.

1. Cause 1 — CreateMultiplex medialive-multiplex-program-lifecycle#task#1 (2 steps clustered), 201 both sides: `$.multiplex.destinations: missing (expected [], got None)`, `$.multiplex.passthroughInterfaces: missing (expected [], got None)`. DescribeMultiplex #task#2 (7 steps), 200 both sides: `$.destinations: missing (expected [{'mediaConnectSettings': {'entitlementArn': '<shaped-not-asserted>'}}, {'mediaConnectSettings': {'entitlementArn': '<shaped-not-asserted>'}}], got None)` and the same for passthroughInterfaces. StopMultiplex medialive-stop-multiplex-that-never-started#task#3 and DeleteMultiplex #task#5 (2 steps), 202 both sides: destinations expected with entitlement ARNs of the form 'arn:aws:mediaconnect:us-west-2:000000000000:entitlement:<token>:Multiplex-6000000-pipeline-0/-1', got None. UpdateMultiplex multiplex-update-settings-and-alerts#task#3, 200 both sides: same two members absent.
2. Cause 2 — CreateMultiplexProgram medialive-multiplex-program-lifecycle#task#3, 201 both sides: `$.multiplexProgram.packetIdentifiersMap.audioPids[0]: value_mismatch (expected 42, got 34)`, `audioPids[1..15]: missing (expected 43..57, got None)`, `dvbSubPids[0]: value_mismatch (expected 58, got 41)`, `dvbSubPids[1..19]: missing (expected 59.., got None)`, plus aribCaptionsPid, ecmPid, etvPlatformPid, etvSignalPid, klvDataPids[0..15], privateMetadataPid, scte27Pids[0..9], scte35Pid, smpte2038Pid, timedMetadataPid, dvbTeletextPids[0] and pipelineDetails in the cluster's key list. Identical at `$.packetIdentifiersMap.*` on DescribeMultiplexProgram #task#5 (2 steps), `$.multiplexProgram.packetIdentifiersMap.*` on UpdateMultiplexProgram #task#8 and `$.packetIdentifiersMap.*` on DeleteMultiplexProgram #task#10.
3. Cause 3 — ListMultiplexPrograms medialive-multiplex-program-lifecycle#task#6, 200 both sides: `$.multiplexPrograms[0].channelId: missing (expected '', got None)`. Same as `$.channelId` / `$.multiplexProgram.channelId` on #task#3, #task#5, #task#8 and #task#10.
4. Cause 4 — CreateMultiplexProgram #task#4: `status: expected 422, got 409`; expected `$.message` "ProgramName The name you provided is already in use by a Multiplex program. Choose a name that isn't already used for channel programs, passthrough programs, or passthrough PIDs.", got 'Multiplex 6000000 already has a program named sim2real_probe_prog_ed0917a6'; `$.validationErrors: missing (expected [{'errorMessage': "The name you provided is already in use by a Multiplex program. Choose a name that isn't already used for channel programs, passthrough programs, or passthrough PIDs.", 'elementPath': 'ProgramName'}], got None)`; `$headers.x-amzn-errortype: shape_mismatch (got 'ConflictException')`.
5. Cause 5 — UpdateMultiplexProgram #task#8, 200 both sides: `$.multiplexProgram.multiplexProgramSettings.programNumber: value_mismatch (expected 1, got 2)`, `...serviceDescriptor.serviceName: value_mismatch (expected 'ExampleService', got 'ExampleServiceTwo')`, `...videoSettings.constantBitrate: missing (expected 2000000, got None)`.
6. Cause 6 — DeleteMultiplexProgram #task#10: `status: expected 202, got 200`.
7. Cause 7 — UpdateMultiplex multiplex-update-settings-and-alerts#task#4: `status: expected 422, got 400`; expected `$.message` 'multiplexSettings.transportStreamBitrate Valid transport stream bitrate range is 1000000 - 125000000', got 'multiplexSettings.transportStreamBitrate must be between 1000000 and 100000000, got 999999'; `$.validationErrors: missing (expected [{'errorMessage': 'Valid transport stream bitrate range is 1000000 - 125000000', 'elementPath': 'multiplexSettings.transportStreamBitrate'}], got None)`; `$headers.x-amzn-errortype: shape_mismatch (got 'BadRequestException')`.
8. Cause 8 — ListMultiplexAlerts multiplex-update-settings-and-alerts#task#8: `status: expected 200, got 404`; `$.alerts: missing (expected [], got None)`.

Model references used (services/service-com-amazonaws-medialive-medialive/smithy-model): Multiplex structure {Arn, AvailabilityZones, Destinations -> __listOfMultiplexOutputDestination, Id, MultiplexSettings, Name, PipelinesRunningCount, ProgramCount, State, Tags} — no PassthroughInterfaces member, so the model understates the recorded wire; MultiplexProgram {ChannelId -> __string (jsonName channelId), MultiplexProgramSettings, PacketIdentifiersMap -> MultiplexProgramPacketIdentifiersMap, PipelineDetails, ProgramName}; MultiplexProgramPacketIdentifiersMap {AudioPids, DvbSubPids, DvbTeletextPid(s), EtvPlatformPid, EtvSignalPid, KlvDataPids, PcrPid, PmtPid, PrivateMetadataPid, Scte27Pids, Scte35Pid, TimedMetadataPid, VideoPid, AribCaptionsPid, EcmPid, Smpte2038Pid}; CreateMultiplexProgram POST /prod/multiplexes/{MultiplexId}/programs code 201 with UnprocessableEntityException 422 and ConflictException 409; UpdateMultiplexProgram PUT .../programs/{ProgramName} code 200; DeleteMultiplexProgram DELETE .../programs/{ProgramName} declared code 200 (recording shows 202); UpdateMultiplex PUT /prod/multiplexes/{MultiplexId} code 200 with UnprocessableEntityException 422 / BadRequestException 400 and MultiplexSettings.TransportStreamBitrate -> __integerMin1000000Max100000000 (AWS's stated upper bound is 125000000, so the model understates it); ListMultiplexAlerts GET /prod/multiplexes/{MultiplexId}/alerts code 200 paginated with NotFoundException 404.

## Steps to Reproduce
1. Clone this checkout, boot the emulator and replay the wire corpus simparity-wire-aws-v1. Every step below is one recorded fixture step.
2. Cause 1: POST /prod/multiplexes (medialive-multiplex-program-lifecycle#task#1) -> expect the 201 body's multiplex.destinations [] and multiplex.passthroughInterfaces []; observe both absent. Confirm on GET /prod/multiplexes/{id} (#task#2, destinations carrying one mediaConnectSettings.entitlementArn per pipeline), POST /prod/multiplexes/{id}/stop (medialive-stop-multiplex-that-never-started#task#3), DELETE /prod/multiplexes/{id} (#task#5) and PUT /prod/multiplexes/{id} (multiplex-update-settings-and-alerts#task#3).
3. Cause 2 + 3: POST /prod/multiplexes/{id}/programs (medialive-multiplex-program-lifecycle#task#3) -> expect packetIdentifiersMap.audioPids to be 16 PIDs starting at 42, dvbSubPids 20 starting at 58, the klv/scte27/teletext lists and the scalar PIDs present, and channelId ''; observe audioPids [34], dvbSubPids [41], the rest absent and channelId absent. Confirm on GET .../programs/{name} (#task#5), GET .../programs (#task#6), PUT (#task#8) and DELETE (#task#10).
4. Cause 4: POST /prod/multiplexes/{id}/programs reusing a programName that multiplex already holds (#task#4) -> expect 422 UnprocessableEntityException with the 'ProgramName The name you provided is already in use...' message and a validationErrors entry for elementPath 'ProgramName'; observe 409 ConflictException 'Multiplex <id> already has a program named <name>' and no validationErrors.
5. Cause 5: PUT /prod/multiplexes/{id}/programs/{name} changing programNumber and serviceDescriptor.serviceName and setting videoSettings.constantBitrate (#task#8) -> expect the answer to report the program's original programNumber and serviceName and to carry videoSettings.constantBitrate; observe the replacements reported and constantBitrate absent.
6. Cause 6: DELETE /prod/multiplexes/{id}/programs/{name} (#task#10) -> expect HTTP 202; observe 200.
7. Cause 7: PUT /prod/multiplexes/{id} with multiplexSettings.transportStreamBitrate=999999 (multiplex-update-settings-and-alerts#task#4) -> expect 422 UnprocessableEntityException 'multiplexSettings.transportStreamBitrate Valid transport stream bitrate range is 1000000 - 125000000' plus the matching validationErrors entry; observe 400 BadRequestException with the emulator's 'must be between 1000000 and 100000000, got 999999'. Also PUT a bitrate between 100000001 and 125000000 and confirm AWS accepts it while the emulator refuses it.
8. Cause 8: GET /prod/multiplexes/{id}/alerts on the existing multiplex (multiplex-update-settings-and-alerts#task#8) -> expect 200 with alerts []; observe 404.
