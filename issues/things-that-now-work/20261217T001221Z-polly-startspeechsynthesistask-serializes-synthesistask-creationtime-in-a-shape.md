Issue-Source: trace-sweep-divergence
Issue-Trace: transcribe-sync-transcribe-audio-speech
Issue-Step: setup#2
Issue-Severity: LOW
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: transcribe-sync-transcribe-audio-speech
Issue-Shape-Id: com.amazonaws.transcribe#Transcribe
Issue-Key: polly|StartSpeechSynthesisTask|2xx->2xx|$.SynthesisTask.CreationTime
Issue-Finder-Service: com.amazonaws.transcribe#Transcribe
Issue-Trace-Services: com.amazonaws.transcribe#Transcribe
Issue-Commit: 5fe00ab4708bd52ae7e90c479cd5ca5b9f7fb51c

# polly StartSpeechSynthesisTask serializes SynthesisTask.CreationTime in a shape the recorded response never uses

> _Note: this issue was identified against the code base at commit `5fe00ab4708bd52ae7e90c479cd5ca5b9f7fb51c`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StartSpeechSynthesisTask

## Description
AWS: Smithy: StartSpeechSynthesisTask (restJson1, POST /v1/synthesisTasks, success 200) returns SynthesisTask, whose CreationTime member targets com.amazonaws.polly#DateTime, a timestamp documented as "Timestamp for the time the synthesis task was started." The shape carries no @timestampFormat, so the restJson1 default (epoch-seconds) applies. Beyond that the model states nothing about its precision, so: recorded behavior only - the recording does not assert the instant (it is a per-run clock value, held as a shaped placeholder) but it does assert the shape the field is serialized in, and the emulator's value does not conform to it.
Emulator: serializes $.SynthesisTask.CreationTime as the bare fractional number 1797466160.274051 - an epoch value carrying sub-second (microsecond) precision - which the comparator rejects against the recorded shape (replay: `$.SynthesisTask.CreationTime: value_mismatch (expected '<shaped-not-asserted>', got 1797466160.274051)`). Note that the wall-clock instant is NOT what diverges here; the recording deliberately does not assert it. What diverges is the form the timestamp is written in.
Why: a client deserializing SynthesisTask.CreationTime against the shape AWS emits mis-parses or rejects the emulator's value, so a successful StartSpeechSynthesisTask call can fail client-side in the SDK's deserializer, or yield a creation time that does not round-trip - and any consumer comparing or ordering task creation times across a mixed real/emulated environment compares values written in two different forms.
Fix: the StartSpeechSynthesisTask response serializer's timestamp handling for the DateTime shape (the restJson1 epoch-seconds encoding of SynthesisTask.CreationTime), not the handler's clock source.
Traces: transcribe-sync-transcribe-audio-speech#setup#2.

Note: open issue 20261022T175007Z-polly-startspeechsynthesistask-stub.md records StartSpeechSynthesisTask as an unimplemented scaffold stub; the operation now answers 200 and the replay reported no stub_path and no owning issue for this cluster, so this serialization divergence is net-new and not covered by it.

## Evidence
Replay of trace set simparity-wire-aws-v1, fixture transcribe-sync-transcribe-audio-speech, step setup#2, operation StartSpeechSynthesisTask, expected status 200 / actual 200:
  $.SynthesisTask.CreationTime: value_mismatch (expected '<shaped-not-asserted>', got 1797466160.274051)

'<shaped-not-asserted>' is the corpus's placeholder for a field whose per-run value is not compared but whose serialized shape is; the comparator reports a mismatch, so the emulator's fractional epoch number does not match the shape the recorded response used. The specific number above is this run's clock and is not a requirement. All other members of SynthesisTask in this step matched.

This cluster reported stub_path "" and owned_by [], so it is not covered by an already-filed issue.

## Steps to Reproduce
1. Clone the repo and boot the emulator built from it.
2. Replay the wire corpus (trace set simparity-wire-aws-v1).
3. Replay fixture transcribe-sync-transcribe-audio-speech step setup#2: POST /v1/synthesisTasks (polly StartSpeechSynthesisTask) with OutputFormat, OutputS3BucketName, Text and VoiceId.
4. Inspect $.SynthesisTask.CreationTime in the 200 response: it is emitted as a fractional epoch number with microsecond precision, which does not match the shape the recorded response serializes this timestamp in.
