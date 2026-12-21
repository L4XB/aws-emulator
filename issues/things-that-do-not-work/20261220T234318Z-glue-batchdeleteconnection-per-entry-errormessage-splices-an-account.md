Issue-Source: trace-sweep-divergence
Issue-Trace: glue-batch-delete-connection-list-and-catalog-id-edges
Issue-Step: task#2
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: glue-batch-delete-connection-list-and-catalog-id-edges
Issue-Shape-Id: com.amazonaws.glue#AWSGlue
Issue-Key: glue|BatchDeleteConnection|2xx->2xx|$.Errors.sim2real-probe-glue-gone-ace06697-01.ErrorMessage
Issue-Key: glue|BatchDeleteConnection|2xx->2xx|$.Errors.sim2real-probe-glue-gone-ace06697-02.ErrorMessage
Issue-Key: glue|BatchDeleteConnection|2xx->2xx|$.Errors.sim2real-probe-glue-gone-ace06697-03.ErrorMessage
Issue-Key: glue|BatchDeleteConnection|2xx->2xx|$.Errors.sim2real-probe-glue-gone-ace06697-04.ErrorMessage
Issue-Key: glue|BatchDeleteConnection|2xx->2xx|$.Errors.sim2real-probe-glue-gone-ace06697-05.ErrorMessage
Issue-Key: glue|BatchDeleteConnection|2xx->2xx|$.Errors.sim2real-probe-glue-gone-ace06697-06.ErrorMessage
Issue-Key: glue|BatchDeleteConnection|2xx->2xx|$.Errors.sim2real-probe-glue-gone-ace06697-07.ErrorMessage
Issue-Key: glue|BatchDeleteConnection|2xx->2xx|$.Errors.sim2real-probe-glue-gone-ace06697-08.ErrorMessage
Issue-Key: glue|BatchDeleteConnection|2xx->2xx|$.Errors.sim2real-probe-glue-gone-ace06697-09.ErrorMessage
Issue-Key: glue|BatchDeleteConnection|2xx->2xx|$.Errors.sim2real-probe-glue-gone-ace06697-10.ErrorMessage
Issue-Key: glue|BatchDeleteConnection|2xx->2xx|$.Errors.sim2real-probe-glue-gone-ace06697-11.ErrorMessage
Issue-Key: glue|BatchDeleteConnection|2xx->2xx|$.Errors.sim2real-probe-glue-gone-ace06697-12.ErrorMessage
Issue-Key: glue|BatchDeleteConnection|2xx->2xx|$.Errors.sim2real-probe-glue-gone-ace06697-13.ErrorMessage
Issue-Key: glue|BatchDeleteConnection|2xx->2xx|$.Errors.sim2real-probe-glue-gone-ace06697-14.ErrorMessage
Issue-Key: glue|BatchDeleteConnection|2xx->2xx|$.Errors.sim2real-probe-glue-gone-ace06697-15.ErrorMessage
Issue-Key: glue|BatchDeleteConnection|2xx->2xx|$.Errors.sim2real-probe-glue-gone-ace06697-16.ErrorMessage
Issue-Key: glue|BatchDeleteConnection|2xx->2xx|$.Errors.sim2real-probe-glue-gone-ace06697-17.ErrorMessage
Issue-Key: glue|BatchDeleteConnection|2xx->2xx|$.Errors.sim2real-probe-glue-gone-ace06697-18.ErrorMessage
Issue-Key: glue|BatchDeleteConnection|2xx->2xx|$.Errors.sim2real-probe-glue-gone-ace06697-19.ErrorMessage
Issue-Key: glue|BatchDeleteConnection|2xx->2xx|$.Errors.sim2real-probe-glue-gone-ace06697-20.ErrorMessage
Issue-Key: glue|BatchDeleteConnection|2xx->2xx|$.Errors.sim2real-probe-glue-gone-ace06697-21.ErrorMessage
Issue-Key: glue|BatchDeleteConnection|2xx->2xx|$.Errors.sim2real-probe-glue-gone-ace06697-22.ErrorMessage
Issue-Key: glue|BatchDeleteConnection|2xx->2xx|$.Errors.sim2real-probe-glue-gone-ace06697-23.ErrorMessage
Issue-Key: glue|BatchDeleteConnection|2xx->2xx|$.Errors.sim2real-probe-glue-gone-ace06697-24.ErrorMessage
Issue-Key: glue|BatchDeleteConnection|2xx->2xx|$.Errors.sim2real-probe-glue-gone-ace06697-25.ErrorMessage
Issue-Finder-Service: com.amazonaws.glue#AWSGlue
Issue-Trace-Services: com.amazonaws.glue#AWSGlue
Issue-Commit: 88057c3d61c5112200b5aa45ae690213a4982cc3

# Glue BatchDeleteConnection per-entry ErrorMessage splices an account id into re-worded not-found text

> _Note: this issue was identified against the code base at commit `88057c3d61c5112200b5aa45ae690213a4982cc3`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
BatchDeleteConnection

## Description
One net-new BatchDeleteConnection cluster, expected 200 / actual 200, diverging on every $.Errors.<name>.ErrorMessage entry of the per-name error map (25 keys in this cluster).

Cause 1 of 1 - glue-batch-delete-connection-list-and-catalog-id-edges#task#2: a BatchDeleteConnection whose ConnectionNameList names connections that do not exist in the catalog. The status, the Errors map shape and the set of names reported under it are all right; only the message text diverges.

AWS: Smithy - BatchDeleteConnection takes an optional CatalogId (CatalogIdString, @length 1..255) and a @required ConnectionNameList (DeleteConnectionNameList, @length 0..25), and returns Succeeded plus Errors, an ErrorByName map of connection name -> ErrorDetail {ErrorCode, ErrorMessage}; its only modeled errors are InternalServiceException and OperationTimeoutException, so an absent connection is NOT an operation-level failure - AWS answers HTTP 200 and reports the name under Errors. The message text is recorded behavior only: the recording shows ErrorMessage as the fixed text 'Connection not found ' followed by the connection name taken verbatim from the request. The connection name is the only variable part; there is no account id and no 'in account' clause.

Emulator: HTTP 200 with the correct names under Errors, but each ErrorMessage reads 'Connection with name <name> in account <accountId> is not found' - a different fixed text that additionally splices in the emulator's account id. (ErrorCode matched, so only the wording diverges.)

Why: a client that surfaces or matches the per-name ErrorMessage - an operator report explaining why a delete was skipped, log scraping, or classification logic keyed on the message - sees text AWS never emits and an account id AWS does not put in this message. Assertions pinned to AWS's wording fail even though the status and ErrorCode are correct.

Fix: the glue service crate's BatchDeleteConnection handler, in the branch that builds the per-name ErrorDetail for an absent connection - format 'Connection not found <connectionName>' from the requested name alone instead of the account-qualified sentence.

Traces: glue-batch-delete-connection-list-and-catalog-id-edges#task#2 (owned_by empty, stub_path empty, so no open issue carries this replay key). Open issues describing the same BatchDeleteConnection wording fault from earlier runs - 20261220T130758Z-glue-batchdeleteconnection-errormessage-for-a-missing-connection-is.md, 20261218T100139Z-glue-batchdeleteconnection-not-found-entries-carry-emulator-authored.md and 20261219T233208Z-glue-5-net-new-wire-causes-valid-length.md - do not own this key, so it is filed here as net-new.

## Evidence
Replay of simparity-wire-aws-v1 against the emulator built from this checkout. One cluster, verdict mismatch, expected HTTP 200 / actual HTTP 200, divergence_key service=glue|BatchDeleteConnection|status=200->200|keys=$.Errors.<name>.ErrorMessage (25 keys, one per requested name). Representative diff, repeated for every name in the request:

- $.Errors.<connection-name>.ErrorMessage: value_mismatch (expected 'Connection not found <connection-name>', got 'Connection with name <connection-name> in account <account-id> is not found').

Fixed text: AWS writes 'Connection not found ' and nothing else. Variable part: the connection name, taken from the request's ConnectionNameList. The concrete names and the account id in the recording are per-run values filling the template, not requirements; the account clause itself is the defect.

## Steps to Reproduce
1. Build and boot the emulator from this checkout.
2. Call glue BatchDeleteConnection with a ConnectionNameList naming connections that do not exist in the catalog (up to the modeled 25).
3. The response is HTTP 200 and every absent name appears under Errors with ErrorCode EntityNotFoundException, but ErrorMessage reads 'Connection with name <name> in account <account> is not found' instead of AWS's 'Connection not found <name>'.
4. Equivalent replay: replay_wire_corpus and inspect glue-batch-delete-connection-list-and-catalog-id-edges#task#2.
