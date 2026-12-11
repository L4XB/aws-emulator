Issue-Severity: MEDIUM
Issue-Gap-Class: parameter-ignored
Issue-Finder-Service: com.amazonaws.pinpointsmsvoice#PinpointSMSVoice
Issue-Commit: bef77ba9ada774055edc0905660ea11c9ec1a49c

# An accepted send's CallerId reaches no published voice-call event record, though the record's stated variable parts are "the numbers the request named"

_Filed: 2026-12-11T04:59:59Z_
_Operation: SendVoiceMessage | Class: parameter-ignored_

> _Note: this issue was identified against the code base at commit `bef77ba9ada774055edc0905660ea11c9ec1a49c`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`SendVoiceMessage` accepts `CallerId`, stores it on the send record (`SentVoiceMessage::caller_id`) and then never reads it again anywhere in the crate. The one observable thing an accepted call produces besides its `MessageId` is the JSON event record published to the configuration set's event destinations (`crate::state::voice_events`), and that record is built from a `VoiceEvent` that declares no field for the caller id: `record()` writes `destinationPhoneNumber` and `originationPhoneNumber` but nothing for `CallerId`.

That contradicts the rule the publishing module states for itself: the record's variable parts are "the numbers the request named". The request names three numbers (`CallerId`, `DestinationPhoneNumber`, `OriginationPhoneNumber`), the stored send holds all three, and the record publishes two of them — dropping precisely the one the model documents as the number the recipient sees. `CallerId` therefore reaches no response member and no published record, so no caller of the emulator can observe that it was sent at all; `caller_id` is the only field of `SentVoiceMessage` that no non-test code in the crate ever reads.

The gap is unpinned: every row of the publication suite constructs its send with `caller_id: None`, so the record's behaviour for a send that DID name a caller id is never exercised.

## Evidence

The rule the publication states for the record it writes — services/service-com-amazonaws-pinpointsmsvoice-pinpointsmsvoice/src/state/voice_events.rs:26-28:
```
//! * WHAT is written ([`VoiceEvent::record`]): one JSON document per event, whose fixed parts
//!   are the record envelope (`eventType`, `eventVersion`, `eventTimestamp`, `isFinal`) and
//!   whose variable parts — the `MessageId` the send was answered with, the numbers the
//!   request named, the country the destination number belongs to and the account this
//!   emulator serves — come from that send and from this emulator's own state.
```

What is actually written — src/state/voice_events.rs:117-141 (`record()`), the complete member list:
`eventType`, `eventVersion`, `eventTimestamp`, `isFinal`, `messageId`, `destinationPhoneNumber`, `originationPhoneNumber` (when present), `isoCountryCode` (when present), `awsAccountId`. No caller id. And `VoiceEvent` itself declares no such field — src/state/voice_events.rs:96-99:
```
    /// The `DestinationPhoneNumber` the send named.
    pub destination_phone_number: String,
    /// The `OriginationPhoneNumber` the send named, where it named one.
    pub origination_phone_number: Option<String>,
```

The value IS taken off the request and stored — src/ops/send_voice_message.rs:306: `caller_id: input.caller_id,` into src/state.rs:295: `pub caller_id: Option<String>,` — and nothing in `src/` reads it back (grep for `caller_id` in `src/` matches only those two lines plus the input struct at src/ops/types/send_voice_message_types.rs:17).

The model distinguishes the two numbers and says which one the recipient sees — `smithy_query(query="doc", shape="SendVoiceMessageRequest", member="CallerId")`: "The phone number that appears on recipients' devices when they receive the message." and `member="OriginationPhoneNumber"`: "The phone number that Amazon Pinpoint should use to send the voice message. This isn't necessarily the phone number that appears on recipients' devices when they receive the message, because you can specify a CallerId parameter in the request." So the member the record DOES publish is, by the model's own sentence, not the number the recipient sees, while the one it drops is.

Test coverage: the storing half is pinned — tests/all/configuration_set_lifecycle.rs:970 sends `"CallerId": "+12065550111"` and line 1026 asserts `first.caller_id.as_deref()` is `Some("+12065550111")`. The publishing half is NOT pinned: tests/all/voice_event_publication.rs:57 builds every row's send with `caller_id: None,`, so no row observes a record for a send that named a caller id, and the suite's own stated rule (tests/all/voice_event_publication.rs:9-11, "as one JSON record naming the `MessageId` the send was answered with, the numbers the request carried and the country the destination number belongs to") is asserted only for the two numbers the code happens to write.

## Steps to Reproduce

1. Boot the emulator with the Pinpoint SMS Voice (V1) service mounted and grant the account the legacy-surface entitlement the resource-scoped actions need (`ComAmazonawsPinpointsmsvoicePinpointsmsvoiceState::legacy_surface_entitled = true`), as every suite in the crate does.
2. POST /v1/sms-voice/configuration-sets with {"ConfigurationSetName": "caller-id-set"}.
3. POST /v1/sms-voice/configuration-sets/caller-id-set/event-destinations with {"EventDestinationName": "d", "EventDestination": {"Enabled": true, "MatchingEventTypes": ["INITIATED_CALL", "RINGING", "ANSWERED", "COMPLETED_CALL"], "CloudWatchLogsDestination": {"LogGroupArn": "<ARN of a log group the account holds>"}}}.
4. POST /v1/sms-voice/voice/message with {"ConfigurationSetName": "caller-id-set", "DestinationPhoneNumber": "+12065550100", "OriginationPhoneNumber": "+12065550199", "CallerId": "+12065550111", "Content": {"PlainTextMessage": {"Text": "hello"}}} — answered 200 with a MessageId.
5. Read the four published records (the log group's stream `caller-id-set/d`, or the SNS/Firehose target for the equivalent destination kind). Each document carries `destinationPhoneNumber` and `originationPhoneNumber` and no member for the `CallerId` the send named, so the number the model says appears on the recipient's device is observable nowhere in the emulator's output.
