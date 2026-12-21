Issue-Source: trace-sweep-divergence
Issue-Trace: glue-batch-delete-connection-list-and-catalog-id-edges
Issue-Step: task#2
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: glue-batch-delete-connection-list-and-catalog-id-edges
Issue-Shape-Id: com.amazonaws.glue#AWSGlue
Issue-Key: glue|BatchDeleteConnection|2xx->2xx|$.Errors.sim2real-probe-glue-gone-5f97a6f3-01.ErrorMessage
Issue-Key: glue|BatchDeleteConnection|2xx->2xx|$.Errors.sim2real-probe-glue-gone-5f97a6f3-02.ErrorMessage
Issue-Key: glue|BatchDeleteConnection|2xx->2xx|$.Errors.sim2real-probe-glue-gone-5f97a6f3-03.ErrorMessage
Issue-Key: glue|BatchDeleteConnection|2xx->2xx|$.Errors.sim2real-probe-glue-gone-5f97a6f3-04.ErrorMessage
Issue-Key: glue|BatchDeleteConnection|2xx->2xx|$.Errors.sim2real-probe-glue-gone-5f97a6f3-05.ErrorMessage
Issue-Key: glue|BatchDeleteConnection|2xx->2xx|$.Errors.sim2real-probe-glue-gone-5f97a6f3-06.ErrorMessage
Issue-Key: glue|BatchDeleteConnection|2xx->2xx|$.Errors.sim2real-probe-glue-gone-5f97a6f3-07.ErrorMessage
Issue-Key: glue|BatchDeleteConnection|2xx->2xx|$.Errors.sim2real-probe-glue-gone-5f97a6f3-08.ErrorMessage
Issue-Key: glue|BatchDeleteConnection|2xx->2xx|$.Errors.sim2real-probe-glue-gone-5f97a6f3-09.ErrorMessage
Issue-Key: glue|BatchDeleteConnection|2xx->2xx|$.Errors.sim2real-probe-glue-gone-5f97a6f3-10.ErrorMessage
Issue-Key: glue|BatchDeleteConnection|2xx->2xx|$.Errors.sim2real-probe-glue-gone-5f97a6f3-11.ErrorMessage
Issue-Key: glue|BatchDeleteConnection|2xx->2xx|$.Errors.sim2real-probe-glue-gone-5f97a6f3-12.ErrorMessage
Issue-Key: glue|BatchDeleteConnection|2xx->2xx|$.Errors.sim2real-probe-glue-gone-5f97a6f3-13.ErrorMessage
Issue-Key: glue|BatchDeleteConnection|2xx->2xx|$.Errors.sim2real-probe-glue-gone-5f97a6f3-14.ErrorMessage
Issue-Key: glue|BatchDeleteConnection|2xx->2xx|$.Errors.sim2real-probe-glue-gone-5f97a6f3-15.ErrorMessage
Issue-Key: glue|BatchDeleteConnection|2xx->2xx|$.Errors.sim2real-probe-glue-gone-5f97a6f3-16.ErrorMessage
Issue-Key: glue|BatchDeleteConnection|2xx->2xx|$.Errors.sim2real-probe-glue-gone-5f97a6f3-17.ErrorMessage
Issue-Key: glue|BatchDeleteConnection|2xx->2xx|$.Errors.sim2real-probe-glue-gone-5f97a6f3-18.ErrorMessage
Issue-Key: glue|BatchDeleteConnection|2xx->2xx|$.Errors.sim2real-probe-glue-gone-5f97a6f3-19.ErrorMessage
Issue-Key: glue|BatchDeleteConnection|2xx->2xx|$.Errors.sim2real-probe-glue-gone-5f97a6f3-20.ErrorMessage
Issue-Key: glue|BatchDeleteConnection|2xx->2xx|$.Errors.sim2real-probe-glue-gone-5f97a6f3-21.ErrorMessage
Issue-Key: glue|BatchDeleteConnection|2xx->2xx|$.Errors.sim2real-probe-glue-gone-5f97a6f3-22.ErrorMessage
Issue-Key: glue|BatchDeleteConnection|2xx->2xx|$.Errors.sim2real-probe-glue-gone-5f97a6f3-23.ErrorMessage
Issue-Key: glue|BatchDeleteConnection|2xx->2xx|$.Errors.sim2real-probe-glue-gone-5f97a6f3-24.ErrorMessage
Issue-Key: glue|BatchDeleteConnection|2xx->2xx|$.Errors.sim2real-probe-glue-gone-5f97a6f3-25.ErrorMessage
Issue-Finder-Service: com.amazonaws.glue#AWSGlue
Issue-Trace-Services: com.amazonaws.glue#AWSGlue
Issue-Commit: c3a31017b217d8161f28ce7a82da2218563e1cd3

# Glue BatchDeleteConnection Errors map ErrorMessage is rewritten with account-qualified text

> _Note: this issue was identified against the code base at commit `c3a31017b217d8161f28ce7a82da2218563e1cd3`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
BatchDeleteConnection

## Description
One cause.

Cause 1 of 1: the per-entry ErrorDetail.ErrorMessage BatchDeleteConnection reports for a connection name that does not exist is emulator-authored instead of AWS's sentence.

AWS: BatchDeleteConnection answers HTTP 200 even when some names cannot be deleted; the names that failed appear in the Errors map (Smithy: BatchDeleteConnection output Errors -> ErrorByName, a map<NameString, ErrorDetail>, ErrorDetail = {ErrorCode: NameString, ErrorMessage: DescriptionString}). For a name with no connection behind it, the recorded response carries the fixed text 'Connection not found ' followed by one variable part taken from the request — the requested connection name — i.e. 'Connection not found <ConnectionNameList entry>'. The status (200) and the ErrorCode matched on replay; only the message text is wrong. The message wording itself is recorded behavior only (the Smithy model documents ErrorMessage merely as 'A message describing the error').

Emulator: for the same absent names it serves, at the same 200 status and under the same Errors keys, 'Connection with name <name> in account <account-id> is not found'. Two defects in one sentence: the fixed text is different wording with a different shape ('Connection with name ... is not found' vs 'Connection not found ...'), and it splices a value AWS does not put in this message at all — the caller's account id, which is state the emulator holds, not part of the template. Every requested absent name in the batch is reported this way (the replay reports the same substitution for all 25 names in the cluster's step).

Why: a client that keys off the per-entry message — matching the 'Connection not found <name>' sentence to tell an already-absent connection from a real failure, or surfacing it to an operator — sees text that never matches, and sees an account id leak into a per-entry message AWS never qualifies by account. Idempotent 'delete if present' flows that treat an unmatched message as an unexpected error break against the emulator only.

Fix: the BatchDeleteConnection handler's per-entry error construction for the not-found branch — it must emit the service's fixed text with the requested name substituted and nothing else, instead of composing its own account-qualified sentence.

Related open issues that look similar but do NOT carry this replay key (the replay reports owned_by empty for this step, so none of them covers it): 20261218T100139Z-glue-batchdeleteconnection-not-found-entries-carry-emulator-authored.md, 20261220T130758Z-glue-batchdeleteconnection-errormessage-for-a-missing-connection-is.md, 20261220T234318Z-glue-batchdeleteconnection-per-entry-errormessage-splices-an-account.md, 20261221T052254Z-glue-batchdeleteconnection-absent-name-errormessage-replaces-aws-s.md.

Traces: glue-batch-delete-connection-list-and-catalog-id-edges#task#2.

## Evidence
Step glue-batch-delete-connection-list-and-catalog-id-edges#task#2, BatchDeleteConnection, expected 200 / actual 200, verdict mismatch.

$.Errors.<name>.ErrorMessage: value_mismatch
  expected: 'Connection not found <name>'
  actual:   'Connection with name <name> in account <account-id> is not found'

Reported for every absent name in the batch (the cluster lists the same substitution under 25 distinct Errors keys). Fixed text expected: 'Connection not found ' + the requested connection name. Variable part: the connection name from the request's ConnectionNameList. The emulator's extra '<account-id>' is a value from emulator state and is not part of AWS's template.

## Steps to Reproduce
1. Replay fixture glue-batch-delete-connection-list-and-catalog-id-edges against the emulator and stop at step task#2.
2. Call BatchDeleteConnection with a ConnectionNameList of names for which no connection exists.
3. Read the 200 response's Errors map and compare each entry's ErrorMessage with the recorded 'Connection not found <name>' sentence.
