Issue-Source: trace-sweep-divergence
Issue-Trace: chime-sdk-meetings-create-meeting-media-placement-network-type-enum
Issue-Step: task#1
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: chime-sdk-meetings-create-meeting-media-placement-network-type-enum chime-sdk-meetings-create-meeting-sns-topic-arn-pattern chime-sdk-meetings-create-meeting-tag-count-fifty-kept-fifty-one-refused chime-sdk-meetings-create-meeting-tag-key-pattern-and-charset-rule
Issue-Shape-Id: com.amazonaws.chimesdkmeetings#ChimeMeetingsSDKService
Issue-Key: chime-sdk-meetings|CreateMeeting|4xx->4xx|$.message
Issue-Finder-Service: com.amazonaws.chimesdkmeetings#ChimeMeetingsSDKService
Issue-Trace-Services: com.amazonaws.chimesdkmeetings#ChimeMeetingsSDKService
Issue-Commit: efbcb03cd20c1310656c1ac0eb73090632352e7d

# CreateMeeting enum-constraint message lists MediaPlacementNetworkType values in the wrong order

> _Note: this issue was identified against the code base at commit `efbcb03cd20c1310656c1ac0eb73090632352e7d`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateMeeting

## Description
One cause.

Cause 1 of 1: CreateMeeting refuses an out-of-set MediaPlacementNetworkType with the right status and the right error class, but renders the permitted value set in the wrong order inside the constraint message.

AWS: Smithy: CreateMeeting.MediaPlacementNetworkType targets the enum MediaPlacementNetworkType, whose values are Ipv4Only and DualStack; CreateMeeting's modeled errors include BadRequestException (httpError 400). The model does not state the wording of the framework constraint message, so this is recorded behavior only: a value outside the set is refused with HTTP 400 and the message "1 validation error detected: Value '<value>' at '<memberName>' failed to satisfy constraint: Member must satisfy enum value set: [DualStack, Ipv4Only]". Fixed text: "1 validation error detected: Value '", "' at '", "' failed to satisfy constraint: Member must satisfy enum value set: [DualStack, Ipv4Only]". Variable parts: the rejected value and the member name, both taken from the request; the bracketed set is fixed per member and AWS emits it in the order DualStack, Ipv4Only -- i.e. NOT the model's declaration order.

Emulator: same status (400) and same message template, but the bracketed set is emitted as "[Ipv4Only, DualStack]" -- the model's declaration order. Replay reports $.message value_mismatch: expected "... enum value set: [DualStack, Ipv4Only]", got "... enum value set: [Ipv4Only, DualStack]". Nothing else about the refusal diverges.

Why: the validation message is part of the contract. A client, test fixture or log-assertion that matches the refusal sentence for this member (string equality or a substring match on the permitted-value list) does not match the emulator's sentence, so a case that AWS reports as a clean, recognisable 400 reads as an unexpected message. The same emitter serves every enum member of this service, so the ordering defect is not confined to MediaPlacementNetworkType.

Fix: the shared input-validation / constraint-message emitter that renders enum value sets for chime-sdk-meetings CreateMeeting -- the permitted-value list must be rendered in the order AWS emits for that member rather than re-using the model's declaration order.

Traces: chime-sdk-meetings-create-meeting-media-placement-network-type-enum#task#1 (representative). The same cluster also covers chime-sdk-meetings-create-meeting-media-placement-network-type-enum#task#2, chime-sdk-meetings-create-meeting-sns-topic-arn-pattern#task#2, chime-sdk-meetings-create-meeting-tag-count-fifty-kept-fifty-one-refused#task#1 and chime-sdk-meetings-create-meeting-tag-key-pattern-and-charset-rule#task#1 -- 5 steps across 4 fixtures, all the same emitter.

No open issue covers this: the nearest chime-sdk-meetings issues (20261228T083639Z-chime-sdk-meetings-createmeeting-wrong-behavior--r5 and 20261227T162028Z-chime-sdk-meetings-getmeeting-wrong-behavior on MediaPlacement composition, 20261229T160907Z-chime-sdk-meetings-3-net-new-causes-primary on delete cascade / tag ceiling / PrimaryMeetingId) concern other behavior.

## Evidence
Fixture chime-sdk-meetings-create-meeting-media-placement-network-type-enum, step task#1, operation CreateMeeting.
Status: expected 400, got 400 (agrees).
$.message:
  Expected: "1 validation error detected: Value 'Ipv6Only' at 'mediaPlacementNetworkType' failed to satisfy constraint: Member must satisfy enum value set: [DualStack, Ipv4Only]"
  Actual:   "1 validation error detected: Value 'Ipv6Only' at 'mediaPlacementNetworkType' failed to satisfy constraint: Member must satisfy enum value set: [Ipv4Only, DualStack]"
The only difference is the order of the two permitted values inside the brackets. 'Ipv6Only' and 'mediaPlacementNetworkType' are this step's request values filling the template, not requirements; the bracketed set and the surrounding sentence are the fixed text.
Cluster affected_count 5: chime-sdk-meetings-create-meeting-media-placement-network-type-enum#task#1, #task#2, chime-sdk-meetings-create-meeting-sns-topic-arn-pattern#task#2, chime-sdk-meetings-create-meeting-tag-count-fifty-kept-fifty-one-refused#task#1, chime-sdk-meetings-create-meeting-tag-key-pattern-and-charset-rule#task#1.
Smithy cited: enum MediaPlacementNetworkType values [Ipv4Only, DualStack]; CreateMeeting error BadRequestException httpError 400.

## Steps to Reproduce
1. POST /meetings (CreateMeeting) with a valid ClientRequestToken, MediaRegion and ExternalMeetingId, and MediaPlacementNetworkType set to a value outside the enum (e.g. "Ipv6Only").
2. Observe HTTP 400 (correct today).
3. Compare the body's message to AWS's: it must read "1 validation error detected: Value 'Ipv6Only' at 'mediaPlacementNetworkType' failed to satisfy constraint: Member must satisfy enum value set: [DualStack, Ipv4Only]"; the emulator renders the bracketed set as [Ipv4Only, DualStack].
4. Replay chime-sdk-meetings-create-meeting-media-placement-network-type-enum step task#1 to confirm.
