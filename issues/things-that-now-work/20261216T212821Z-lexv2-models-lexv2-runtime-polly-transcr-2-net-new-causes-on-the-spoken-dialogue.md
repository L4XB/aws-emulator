Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: lexv2-models__lexv2-runtime__polly__transcribe-streaming.spoken-shake-order-with-an-unsupported-reply-format-is-rejected
Issue-Key: lexv2-models__lexv2-runtime__polly__transcribe-streaming.spoken-shake-order-with-an-unsupported-reply-format-is-rejected|_refusal#7|AssertionError|raise AssertionError("the call succeeded, expected a refusal")
Issue-Finder-Service: com.amazonaws.lexruntimev2#AWSDeepSenseRunTimeServiceApi2_0
Issue-Trace-Services: com.amazonaws.lexmodelsv2#LexModelBuildingServiceV2 com.amazonaws.lexruntimev2#AWSDeepSenseRunTimeServiceApi2_0 com.amazonaws.polly#Parrot_v1 com.amazonaws.transcribestreaming#Transcribe
Issue-Commit: c9be3d780b9df37e3d8a472c0456aca8079a49f4

# RecognizeUtterance accepted a responseContentType it cannot serve instead of refusing it (SERVED)

> _Filed as a two-cause bundle. Cause 2 — the `responseContentType` refusal, below — is now
> served, and is what this record covers. Cause 1 of that bundle, the Transcribe streaming
> WebSocket upgrade, is NOT served: it is the emulator front door's missing protocol-upgrade
> seam, which no service crate can build, and it was transferred — with its trace id and its
> replay key — to the report that owns that capability gap,
> `issues/things-that-do-not-work/20261029T184349Z-transcribe-streaming-the-whole-startstreamtranscription-websocket-data-plane-is-unserved.md`,
> where it is still open. Nothing of that cause is recorded as working here._

## Operation
RecognizeUtterance

## Description
AWS: `RecognizeUtterance` takes `responseContentType` as the `Response-Content-Type` header
(Smithy: lexv2-runtime `RecognizeUtterance.responseContentType` -> `NonEmptyString`, httpHeader
"Response-Content-Type", @length min 1; modeled errors include `ValidationException` at HTTP 400).
The member enumerates the values it accepts — "audio/mpeg, audio/ogg, audio/pcm (16 KHz), audio/*
(defaults to mpeg), text/plain; charset=utf-8"
(`smithy_query(query="doc",shape="RecognizeUtteranceRequest",member="responseContentType")`, and
the same closed list on `ConfigurationEvent$responseContentType`) — and a value naming a reply
format Amazon Lex V2 cannot synthesize is refused rather than answered: the recording shows HTTP
400 with error code `ValidationException` and the message "Unsupported accept header audio/flac"
(fixed text "Unsupported accept header " plus the requested value, copied verbatim from the
request header). The refusal also starts no session, so a later `GetSession` answers
`ResourceNotFoundException` with "The session for user <sessionId> doesn't exist or has expired."

Emulator (before the fix): the call succeeded. `crate::state::response_format` read the response
side as the `audio/` PREFIX alone, so any `audio/<subtype>` — `audio/flac` among them — resolved
to speech, the synthesis silently substituted MPEG, the turn was answered 200 and a session was
left behind for a turn AWS never accepted. The sentence a value outside the list WAS refused with
was emulator-authored prose rather than the wording above.

Now: the audio half of the rule is the member's own closed list of subtypes (`mpeg`, `ogg`, `pcm`,
`*`), so a subtype the list does not name is refused with the modelled `ValidationException` (HTTP
400) and the sentence "Unsupported accept header <value>", before any session state is written.
The rule is resolved in one place (`crate::state::resolve_response_content_type`), so all three
operations that take the member — `RecognizeUtterance`, `PutSession` and `StartConversation`'s
`ConfigurationEvent` — answer the same way for the same value.

## Evidence
What holds the behaviour in this checkout
(`services/service-com-amazonaws-lexruntimev2-awsdeepsenseruntimeserviceapi2-0`):

* `src/state.rs`, `only_the_values_the_member_enumerates_ask_for_an_answer_this_service_serves` —
  a table over the member's accepted-values catalog: every listed value, the spellings a media
  type is compared across, audio subtypes the list does not name (`audio/flac`, `audio/wav`,
  `audio/l16`, the request-only `audio/lpcm`), other types and subtypes, and a value that is no
  media type at all, each asserted against the resolved format and, for a refused value, the exact
  sentence with the value verbatim.
* `tests/all/response_content_type_values.rs` and `tests/all/response_content_type_rule.rs` — the
  same classes driven end to end through BOTH operations that take the member as a request value,
  with the refused rows asserting that `GetSession` still reports the session absent.
* `tests/all/request_content_type.rs`,
  `only_the_audio_response_content_types_the_member_lists_ask_for_speech` — the listed audio values
  owe the voiceless-locale refusal, the unlisted ones owe the unsupported-accept-header refusal,
  and neither starts a session.

Replay: the unit `…spoken-shake-order-with-an-unsupported-reply-format-is-rejected` no longer
fails on this issue's key (`_refusal#7`, "the call succeeded, expected a refusal"); it now gets
past it and fails later, at the check's own `run#20` assertion that spoken audio of a word the bot
declares nowhere ("pickle") fills no slot. That is a different behaviour: the runtime's recogniser
(`src/state/speech/recognition.rs`) is a closed-vocabulary matcher over the addressed bot's own
vocabulary, so out-of-vocabulary speech is heard as its nearest vocabulary entry; hearing a word
the bot does not declare needs open-vocabulary transcription, which this emulator has no engine
for. It is not one of the two causes this report was filed for.

## Steps to Reproduce
1. lexv2-models: CreateBot, CreateBotLocale `en_US` with voiceSettings, CreateSlotType ShakeFlavor
   (chocolate/vanilla/strawberry), CreateIntent OrderShake with a Required Flavor slot and a
   closing response, BuildBotLocale, wait for "Built"; take the DRAFT test alias.
2. lexv2-runtime: `RecognizeUtterance` against that bot/alias with a fresh sessionId,
   `requestContentType` "audio/lpcm; sample-rate=8000; sample-size-bits=16; channel-count=1;
   is-big-endian=false", `responseContentType` "audio/flac", and any 8 kHz 16-bit PCM inputStream.
3. The call answers HTTP 400, `ValidationException`, "Unsupported accept header audio/flac".
4. `GetSession` for the same botId/botAliasId/localeId/sessionId answers
   `ResourceNotFoundException` — the refused turn started no session.
