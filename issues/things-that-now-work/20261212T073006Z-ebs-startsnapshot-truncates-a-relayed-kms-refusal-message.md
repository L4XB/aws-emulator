Issue-Source: trace-sweep-divergence
Issue-Trace: ebs-start-snapshot-invalid-inputs
Issue-Step: task#4
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: ebs-start-snapshot-invalid-inputs
Issue-Shape-Id: com.amazonaws.ebs#Ebs
Issue-Key: ebs|StartSnapshot|4xx->4xx|$.Message
Issue-Finder-Service: com.amazonaws.ebs#Ebs
Issue-Trace-Services: com.amazonaws.ebs#Ebs
Issue-Commit: 24fc62582fa041ef311e57793708327bb9e53ddb

# EBS StartSnapshot truncates a relayed KMS refusal message instead of relaying the dependent service's whole sentence

> _Note: this issue was identified against the code base at commit `24fc62582fa041ef311e57793708327bb9e53ddb`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StartSnapshot

## Description
One cause.

Cause 1 of 1: a StartSnapshot whose KmsKeyArn names a key KMS does not hold is refused with the right status and the right error class, but the Message is cut short and replaced with an elision marker, so the relayed KMS sentence a caller reads is not the one AWS words. Fixture ebs-start-snapshot-invalid-inputs, step task#4.

AWS: StartSnapshot refuses a key reference the dependent service rejects with HTTP 400 and a client error whose Message RELAYS the KMS answer whole, in one sentence of this fixed shape: the opening `Invalid parameters for a dependent service: `, then the relayed exception class `com.amazonaws.services.kms.model.<ErrorCode>: `, then KMS's own sentence verbatim (for a key KMS does not hold: `Key '<KmsKeyArn as the request supplied it>' does not exist`), then a space and the clause `(Service: AWSKMS; Status Code: <status>; Error Code: <ErrorCode>; Request ID: <id of the KMS answer>; Proxy: null)`. Fixed text in that template: `Invalid parameters for a dependent service: `, `com.amazonaws.services.kms.model.`, `: `, `Key '`, `' does not exist`, `(Service: AWSKMS; Status Code: `, `; Error Code: `, `; Request ID: `, `; Proxy: null)`. Variable parts, taken from the request and from the dependency's answer: the key ARN echoed from KmsKeyArn, the exception class, the status, and the KMS request id. Smithy (services/service-com-amazonaws-ebs-ebs/smithy-model/com-amazonaws-ebs-ebs.json): StartSnapshot errors include ValidationException (httpError 400) whose Message targets com.amazonaws.ebs#ErrorMessage with @length 0..256, and ValidationExceptionReason declares INVALID_DEPENDENCY_REQUEST. The recording shows that AWS does NOT hold this particular Message to that modelled 256-character maximum: the recorded Message is ~322 characters and carries the relayed KMS sentence in full. So for a relayed dependency refusal the modelled @length is not the requirement — the whole relayed sentence is.

Emulator: it answers the same status (400) and the same error class, but it first holds the relayed KMS sentence to whatever its own 256-character message budget leaves and marks the cut with the tree's elision convention, so the sentence it emits reads `... Key 'arn:aws:kms... [96 bytes] (Service: AWSKMS; Status Code: 400; Error Code: NotFoundException; Request ID: <id>; Proxy: null)` — a prefix of KMS's sentence plus `... [<byte count of the whole sentence> bytes]` — where AWS emits `Key '<key arn>' does not exist`. The replay reports the step as a mismatch on $.Message only.

Why: a client that reads the refusal to find out WHICH key was rejected gets a truncated ARN (`arn:aws:kms` and nothing more) plus a byte count, so it cannot report or log the offending key, cannot match the KMS sentence it expects (`does not exist`, `Key is pending deletion`, `Invalid arn ...`), and cannot distinguish a missing key from a disabled one by message. Anything parsing the relayed envelope for the dependency's own reason sees an emulator-invented `... [N bytes]` token that never appears in an AWS answer.

Fix: the relayed-refusal wording for this dependency reference — the message assembly in the EBS crate's KMS-reference resolution (the `relayed_message` path that calls the crate's `fitted_echo` holding before handing the sentence to the shared caught-exception rendering), i.e. the operation's error-wording/validation layer, not its serializer. The relayed sentence must be passed through unheld, so the emitted Message carries KMS's full sentence and its full clause.

Traces: ebs-start-snapshot-invalid-inputs#task#4 (StartSnapshot with a KmsKeyArn KMS does not hold; expected and actual status both 400, $.Message diverges).

Note: the recorded and replayed messages also differ in the relayed KMS Request ID, which is a per-run value and is NOT part of this finding; the finding is the truncation of the relayed sentence. No open issue covers it — the only other open ebs StartSnapshot issues are 20261209T110446Z-ebs-startsnapshot-starttime-is-serialized-at-raw-host.md (StartTime precision) and 20261208T000652Z-ebs-startsnapshot-wrong-behavior--r3.md (ParentSnapshotId authorization), neither of which touches the dependency-refusal message.

## Evidence
Fixture ebs-start-snapshot-invalid-inputs, step task#4, operation StartSnapshot, service ebs. Status matches (expected 400, actual 400); $.Message diverges.

Expected (recorded AWS answer), ~322 characters:
  "Invalid parameters for a dependent service: com.amazonaws.services.kms.model.NotFoundException: Key 'arn:aws:kms:us-west-2:<account>:key/<key-id>' does not exist (Service: AWSKMS; Status Code: 400; Error Code: NotFoundException; Request ID: <kms-request-id>; Proxy: null)"

Actual (emulator):
  "Invalid parameters for a dependent service: com.amazonaws.services.kms.model.NotFoundException: Key 'arn:aws:kms... [96 bytes] (Service: AWSKMS; Status Code: 400; Error Code: NotFoundException; Request ID: <kms-request-id>; Proxy: null)"

The emulator keeps only a `Key 'arn:aws:kms` prefix of the relayed KMS sentence and appends `... [96 bytes]`, where 96 is the byte length of the whole sentence `Key '<key arn>' does not exist`. Source of the holding: services/service-com-amazonaws-ebs-ebs/src/state/kms_reference.rs lines 162-179 (`relayed_message` calls `crate::state::fitted_echo(envelope.len() + 1, said)` before rendering the envelope) and services/service-com-amazonaws-ebs-ebs/src/state.rs lines 886 and 965-970 (`ERROR_MESSAGE_MAX_LENGTH = 256`, `fitted_echo`). Model: ErrorMessage @length 0..256 — a bound the recorded AWS answer for a relayed dependency refusal exceeds, so holding to it is what causes the divergence.

## Steps to Reproduce
1. Boot the emulator from this checkout with both the ebs and kms services mounted.
2. Replay fixture ebs-start-snapshot-invalid-inputs, step task#4: call ebs StartSnapshot with a valid VolumeSize and a KmsKeyArn of the modelled form (^arn:aws[a-z\-]*:kms:.*:[0-9]{12}:key/) naming a key that does not exist in the signed Region.
3. Read the 400 response body's Message. Observed: the relayed KMS sentence is cut after `Key 'arn:aws:kms` and replaced with `... [96 bytes]`. Expected: the full relayed sentence `Key '<the KmsKeyArn supplied>' does not exist` followed by the `(Service: AWSKMS; ...; Proxy: null)` clause.
