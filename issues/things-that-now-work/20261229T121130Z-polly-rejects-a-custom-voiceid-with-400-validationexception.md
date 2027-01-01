Issue-Source: trace-sweep-divergence
Issue-Trace: polly-custom-voice-id-absent-synthesis-refused
Issue-Step: task#2
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: polly-custom-voice-id-absent-synthesis-refused polly-synthesis-task-custom-voice-id-absent-refused
Issue-Shape-Id: com.amazonaws.polly#Parrot_v1
Issue-Key: polly|SynthesizeSpeech|4xx->4xx|$.message
Issue-Key: polly|SynthesizeSpeech|4xx->4xx|$.resourceId
Issue-Key: polly|SynthesizeSpeech|4xx->4xx|$.resourceType
Issue-Key: polly|SynthesizeSpeech|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: polly|SynthesizeSpeech|4xx->4xx|status
Issue-Key: polly|StartSpeechSynthesisTask|4xx->4xx|$.message
Issue-Key: polly|StartSpeechSynthesisTask|4xx->4xx|$.resourceId
Issue-Key: polly|StartSpeechSynthesisTask|4xx->4xx|$.resourceType
Issue-Key: polly|StartSpeechSynthesisTask|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: polly|StartSpeechSynthesisTask|4xx->4xx|status
Issue-Finder-Service: com.amazonaws.polly#Parrot_v1
Issue-Trace-Services: com.amazonaws.polly#Parrot_v1
Issue-Commit: 11eb4330505ddafaeacd628ac7e03e71e076e4e6

# Polly rejects a custom VoiceId with 400 ValidationException instead of 404 ResourceNotFoundException on the synthesis paths

> _Note: this issue was identified against the code base at commit `11eb4330505ddafaeacd628ac7e03e71e076e4e6`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
SynthesizeSpeech

## Description
Both synthesis entry points enforce the modelled `VoiceId` enum as a request-validation constraint, so a voice id that is NOT one of Amazon Polly's provided voices — i.e. a custom (brand) voice id, the `vc-<hex>` form `CreateVoice` mints — is refused as a malformed parameter before any voice lookup happens. AWS treats `VoiceId` on these operations as an open identifier: it accepts the custom-voice id and resolves it against the account's voices, answering `ResourceNotFoundException` (404) when no such voice exists. 2 causes, both the same root cause on the two operations that take a `VoiceId`.

Cause 1 of 2: SynthesizeSpeech with an absent custom voice id (fixture polly-custom-voice-id-absent-synthesis-refused, step task#2).
  AWS:      POST /v1/speech with a `VoiceId` naming a custom voice that does not exist answers HTTP 404 `ResourceNotFoundException`. Smithy (services/service-com-amazonaws-polly-parrot-v1/smithy-model/com-amazonaws-polly-parrot-v1.json): SynthesizeSpeech errors include `ResourceNotFoundException` @httpError 404 — "Amazon Polly can't find the specified resource. Verify that the resource exists in the Amazon Web Services account and Region of the request and that its ARN or ID is spelled correctly" — whose members `message`, `resourceId` and `resourceType` are ALL @required, with `resourceType` an enum and documented as "The type of the resource that wasn't found". The recorded response body carries `message` = "Voice <voiceId> does not exist", `resourceId` = the requested voice id, `resourceType` = "voice". Message template: the fixed text is "Voice " and " does not exist"; the single variable part is the `VoiceId` exactly as the request spelled it (the recording shows 'vc-fc8e9a6c9a', which is that run's value, not part of the template). `resourceId` is likewise the request's `VoiceId` and `resourceType` is the fixed token "voice". The error-type header is the error shape's name, `ResourceNotFoundException`.
  Emulator: answers HTTP 400 with `x-amzn-errortype: ValidationException` and the generic constraint message "1 validation error detected: Value '<voiceId>' at 'voiceId' failed to satisfy constraint: Member must satisfy enum value set: [Aditi, Amy, ... Tereixa]". `resourceId` and `resourceType` are absent from the body entirely. So the voice is never looked up: the modelled enum is applied as a hard request constraint.
  Why:      A client that creates a custom voice and then synthesizes with it cannot distinguish "this voice does not exist / is not ready yet" from "you sent a malformed request". Every SDK maps 404 `ResourceNotFoundException` to a typed, retriable-after-create exception and 400 `ValidationException` to a non-retriable client bug, so custom-voice workflows abort instead of polling or re-creating; and code that reads `resourceId`/`resourceType` to report WHICH resource was missing gets nothing. Worse, a custom voice that DOES exist is refused identically, so the entire custom-voice synthesis path is unreachable.
  Fix:      The request validation for `SynthesizeSpeech` in the polly service crate: `VoiceId` must not be rejected against the provided-voice enum, so the handler's voice resolution (the custom-voice store read) decides, and the not-found path must raise the modelled `ResourceNotFoundException` populated with all three required members rather than falling through to the generic enum-constraint validator.
  Traces:   polly-custom-voice-id-absent-synthesis-refused#task#2.

Cause 2 of 2: StartSpeechSynthesisTask with an absent custom voice id (fixture polly-synthesis-task-custom-voice-id-absent-refused, step task#2).
  AWS:      POST /v1/synthesisTasks with a `VoiceId` naming a custom voice that does not exist answers HTTP 404 `ResourceNotFoundException`, with the same required `message`/`resourceId`/`resourceType` members. Smithy: StartSpeechSynthesisTask errors include `ResourceNotFoundException` @httpError 404. Recorded body: `message` = "Voice <voiceId> does not exist" (fixed text "Voice " / " does not exist" around the request's `VoiceId`), `resourceId` = the request's `VoiceId`, `resourceType` = "voice". No task is created.
  Emulator: answers HTTP 400 with `x-amzn-errortype: ValidationException` and the same enum-value-set message, omitting `resourceId` and `resourceType`.
  Why:      Identical consequence on the asynchronous path: a caller batching long-form synthesis under a custom voice gets a non-retriable validation error, and cannot tell a missing/pending voice from a bad request. Note the asynchronous path otherwise works (it returns 200 elsewhere in this corpus), so the open issue 20261022T175007Z-polly-startspeechsynthesistask-stub.md ("unimplemented scaffold stub") does not describe or cover this; nor does 20261030T071447Z-polly-synthesizespeech-output-stream-diverges-from-the-rendered.md, which is about the success-path audio/speech-mark payload.
  Fix:      The same validation seam for `StartSpeechSynthesisTask` in the polly service crate — both operations share the voice-resolution helper, so the enum constraint must be lifted and the not-found error raised in that shared resolution rather than per handler.
  Traces:   polly-synthesis-task-custom-voice-id-absent-refused#task#2.

## Evidence
Cause 1 — fixture polly-custom-voice-id-absent-synthesis-refused, step task#2, operation SynthesizeSpeech:
  expected status 404, actual status 400
  $.message: expected 'Voice vc-fc8e9a6c9a does not exist', got "1 validation error detected: Value 'vc-fc8e9a6c9a' at 'voiceId' failed to satisfy constraint: Member must satisfy enum value set: [Aditi, Amy, Astrid, ... Spencer, Tereixa]"
  $.resourceId: missing (expected 'vc-fc8e9a6c9a', got None)
  $.resourceType: missing (expected 'voice', got None)
  $headers.x-amzn-errortype: shape_mismatch (expected the modelled error shape, got 'ValidationException')

Cause 2 — fixture polly-synthesis-task-custom-voice-id-absent-refused, step task#2, operation StartSpeechSynthesisTask:
  expected status 404, actual status 400
  $.message: expected 'Voice vc-11625ba498 does not exist', got "1 validation error detected: Value 'vc-11625ba498' at 'voiceId' failed to satisfy constraint: Member must satisfy enum value set: [Aditi, Amy, Astrid, ... Spencer, Tereixa]"
  $.resourceId: missing (expected 'vc-11625ba498', got None)
  $.resourceType: missing (expected 'voice', got None)
  $headers.x-amzn-errortype: shape_mismatch (expected the modelled error shape, got 'ValidationException')

Model evidence: ResourceNotFoundException is bound to BOTH operations with @httpError 404 and requires message + resourceId + resourceType (resourceType an enum); VoiceId is modelled as an enum of the PROVIDED voices only, which is why a custom-voice id trips the generic enum validator.

## Steps to Reproduce
1. Replay the wire corpus: replay_wire_corpus().
2. Cause 1: POST /v1/speech (SynthesizeSpeech) with OutputFormat=mp3, Text set, and VoiceId set to a custom-voice id that was never created (the `vc-<hex>` form), as fixture polly-custom-voice-id-absent-synthesis-refused step task#2 does. Observe HTTP 400 ValidationException with the enum-value-set message instead of HTTP 404 ResourceNotFoundException carrying message "Voice <voiceId> does not exist", resourceId=<voiceId>, resourceType="voice".
3. Cause 2: POST /v1/synthesisTasks (StartSpeechSynthesisTask) with OutputS3BucketName set and the same kind of absent custom VoiceId, as fixture polly-synthesis-task-custom-voice-id-absent-refused step task#2 does. Observe the same 400 ValidationException instead of 404 ResourceNotFoundException, and no task created.
4. Compare each response's status, x-amzn-errortype header and body members against the recorded step.
