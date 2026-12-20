Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: athena__kms__logs.spark-session-driver-logs-reach-cmk-encrypted-log-group athena__kms__logs.workgroup-logging-update-not-delivered-to-running-session
Issue-Key: athena__kms__logs.spark-session-driver-logs-reach-cmk-encrypted-log-group|run#22|AssertionError|assert re.fullmatch(r"s-[0-9a-z]{16}", session_id), f"StartSession minted {session_id!r}"
Issue-Key: athena__kms__logs.workgroup-logging-update-not-delivered-to-running-session|_start#19|AssertionError|assert re.fullmatch(r"s-[0-9a-z]{16}", session_id), f"StartSession minted {session_id!r}"
Issue-Finder-Service: com.amazonaws.athena#AmazonAthena
Issue-Trace-Services: com.amazonaws.athena#AmazonAthena com.amazonaws.cloudwatchlogs#Logs_20140328 com.amazonaws.kms#TrentService
Issue-Commit: cb2cb644624ce3019c8f7e040d04c430faaf701d

# athena__kms__logs: StartSession mints a SessionId in the wrong format, so every Spark-session flow stops at its first call (1 cause)

> _Note: this issue was identified against the code base at commit `cb2cb644624ce3019c8f7e040d04c430faaf701d`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StartSession

## Description
Cause 1 of 1: the SessionId StartSession returns is not an Athena session identifier.
AWS: StartSession returns a SessionId of the form 's-' followed by 16 lowercase alphanumeric characters (recorded behavior only — Smithy constrains SessionId only as @length min 1 max 256, with no pattern, so the shape is what the recordings show). The identifier shape, not any one value, is the requirement.
Emulator: StartSession returns 's-' followed by 32 hexadecimal characters ('s-74c08d144a434ef593c3d5af50118ba3', 's-d6afbf3851e34b62877ce2d6f699f3da'), and the minting is not even self-consistent across the service — StartSession in another check answered a bare UUID with no 's-' prefix ('f2020d92-8fb3-402c-be99-ebcec15e1b2d').
Why: clients and tooling that parse or validate the session id (log-group and S3 log prefixes are named after it, and SDK/notebook integrations pattern-match it) reject the emulator's id; both Spark-session checks here fail at their first call, leaving the CMK-encrypted driver-log delivery and the workgroup-logging-update behaviour behind it untested.
Fix: the SessionId generator in the StartSession handler (one generator, 's-' + 16 lowercase alphanumeric characters).
Traces: athena__kms__logs.spark-session-driver-logs-reach-cmk-encrypted-log-group, athena__kms__logs.workgroup-logging-update-not-delivered-to-running-session

## Evidence
Expected: SessionId matching s-[0-9a-z]{16}.
Actual: "StartSession minted 's-74c08d144a434ef593c3d5af50118ba3'" and "StartSession minted 's-d6afbf3851e34b62877ce2d6f699f3da'" (32 hex characters); a second StartSession path in the same service returned 'f2020d92-8fb3-402c-be99-ebcec15e1b2d' with no prefix at all. (The literal ids are this run's values; the divergence is the format.)

## Steps to Reproduce
1. CreateWorkGroup with EngineVersion 'Apache Spark version 3.5' and an execution role.
2. StartSession(WorkGroup=<that workgroup>, EngineConfiguration={...}) and inspect SessionId: it is 's-' + 32 hex characters instead of 's-' + 16 lowercase alphanumerics.
