Issue-Source: trace-sweep-divergence
Issue-Trace: glue-batch-delete-connection-list-and-catalog-id-edges
Issue-Step: task#2
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: glue-batch-delete-connection-list-and-catalog-id-edges
Issue-Shape-Id: com.amazonaws.glue#AWSGlue
Issue-Key: glue|BatchDeleteConnection|2xx->2xx|$.Errors.sim2real-probe-glue-gone-2ed6f4c9-01.ErrorMessage
Issue-Key: glue|BatchDeleteConnection|2xx->2xx|$.Errors.sim2real-probe-glue-gone-2ed6f4c9-02.ErrorMessage
Issue-Key: glue|BatchDeleteConnection|2xx->2xx|$.Errors.sim2real-probe-glue-gone-2ed6f4c9-03.ErrorMessage
Issue-Key: glue|BatchDeleteConnection|2xx->2xx|$.Errors.sim2real-probe-glue-gone-2ed6f4c9-04.ErrorMessage
Issue-Key: glue|BatchDeleteConnection|2xx->2xx|$.Errors.sim2real-probe-glue-gone-2ed6f4c9-05.ErrorMessage
Issue-Key: glue|BatchDeleteConnection|2xx->2xx|$.Errors.sim2real-probe-glue-gone-2ed6f4c9-06.ErrorMessage
Issue-Key: glue|BatchDeleteConnection|2xx->2xx|$.Errors.sim2real-probe-glue-gone-2ed6f4c9-07.ErrorMessage
Issue-Key: glue|BatchDeleteConnection|2xx->2xx|$.Errors.sim2real-probe-glue-gone-2ed6f4c9-08.ErrorMessage
Issue-Key: glue|BatchDeleteConnection|2xx->2xx|$.Errors.sim2real-probe-glue-gone-2ed6f4c9-09.ErrorMessage
Issue-Key: glue|BatchDeleteConnection|2xx->2xx|$.Errors.sim2real-probe-glue-gone-2ed6f4c9-10.ErrorMessage
Issue-Key: glue|BatchDeleteConnection|2xx->2xx|$.Errors.sim2real-probe-glue-gone-2ed6f4c9-11.ErrorMessage
Issue-Key: glue|BatchDeleteConnection|2xx->2xx|$.Errors.sim2real-probe-glue-gone-2ed6f4c9-12.ErrorMessage
Issue-Key: glue|BatchDeleteConnection|2xx->2xx|$.Errors.sim2real-probe-glue-gone-2ed6f4c9-13.ErrorMessage
Issue-Key: glue|BatchDeleteConnection|2xx->2xx|$.Errors.sim2real-probe-glue-gone-2ed6f4c9-14.ErrorMessage
Issue-Key: glue|BatchDeleteConnection|2xx->2xx|$.Errors.sim2real-probe-glue-gone-2ed6f4c9-15.ErrorMessage
Issue-Key: glue|BatchDeleteConnection|2xx->2xx|$.Errors.sim2real-probe-glue-gone-2ed6f4c9-16.ErrorMessage
Issue-Key: glue|BatchDeleteConnection|2xx->2xx|$.Errors.sim2real-probe-glue-gone-2ed6f4c9-17.ErrorMessage
Issue-Key: glue|BatchDeleteConnection|2xx->2xx|$.Errors.sim2real-probe-glue-gone-2ed6f4c9-18.ErrorMessage
Issue-Key: glue|BatchDeleteConnection|2xx->2xx|$.Errors.sim2real-probe-glue-gone-2ed6f4c9-19.ErrorMessage
Issue-Key: glue|BatchDeleteConnection|2xx->2xx|$.Errors.sim2real-probe-glue-gone-2ed6f4c9-20.ErrorMessage
Issue-Key: glue|BatchDeleteConnection|2xx->2xx|$.Errors.sim2real-probe-glue-gone-2ed6f4c9-21.ErrorMessage
Issue-Key: glue|BatchDeleteConnection|2xx->2xx|$.Errors.sim2real-probe-glue-gone-2ed6f4c9-22.ErrorMessage
Issue-Key: glue|BatchDeleteConnection|2xx->2xx|$.Errors.sim2real-probe-glue-gone-2ed6f4c9-23.ErrorMessage
Issue-Key: glue|BatchDeleteConnection|2xx->2xx|$.Errors.sim2real-probe-glue-gone-2ed6f4c9-24.ErrorMessage
Issue-Key: glue|BatchDeleteConnection|2xx->2xx|$.Errors.sim2real-probe-glue-gone-2ed6f4c9-25.ErrorMessage
Issue-Finder-Service: com.amazonaws.glue#AWSGlue
Issue-Trace-Services: com.amazonaws.glue#AWSGlue
Issue-Commit: 69d9db06ae0575dfe5327f57bce73d250b912407

# glue BatchDeleteConnection absent-name ErrorMessage replaces AWS's 'Connection not found <name>' sentence

> _Note: this issue was identified against the code base at commit `69d9db06ae0575dfe5327f57bce73d250b912407`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
BatchDeleteConnection

## Description
One net-new BatchDeleteConnection cluster: expected HTTP 200 / actual HTTP 200, diverging on every $.Errors.<name>.ErrorMessage entry of the per-name error map (25 keys in this cluster, one per requested name).

Cause 1 of 1 - glue-batch-delete-connection-list-and-catalog-id-edges#task#2: BatchDeleteConnection with a ConnectionNameList naming connections that are not in the catalog.
  AWS: Smithy - BatchDeleteConnection takes an optional CatalogId (CatalogIdString, @length 1..255) and a @required ConnectionNameList (DeleteConnectionNameList, @length 0..25) and returns Succeeded plus Errors, an ErrorByName map of connection name -> ErrorDetail{ErrorCode, ErrorMessage}. Its only modeled errors are InternalServiceException (server, 500) and OperationTimeoutException (client, 400), so an absent connection is not an operation-level failure: AWS answers HTTP 200 and reports the name under Errors. The message text is recorded behavior only - the recording shows ErrorMessage as the fixed text 'Connection not found ' followed by the connection name taken verbatim from the request. The connection name is the only variable part; there is no account id and no 'in account' clause.
  Emulator: HTTP 200 with the right names and ErrorCode under Errors, but each ErrorMessage reads 'Connection with name <name> in account <accountId> is not found' - different fixed text that additionally splices in the emulator's account id.
  Why: a client that surfaces, logs or classifies on the per-name ErrorMessage - an operator report explaining why a delete was skipped, or matching logic keyed on AWS's sentence - sees text AWS never emits plus an account id AWS does not put in this message, so it mis-classifies a correctly reported not-found entry.
  Fix: the glue crate's BatchDeleteConnection handler, in the branch that builds the per-name ErrorDetail for an absent connection - format 'Connection not found <connectionName>' from the requested name alone instead of the account-qualified sentence.
  Traces: glue-batch-delete-connection-list-and-catalog-id-edges#task#2.

This cluster reports owned_by [] and stub_path "", so no open issue carries its replay key. Open issues describing the same BatchDeleteConnection wording fault from earlier runs - 20261220T234318Z-glue-batchdeleteconnection-per-entry-errormessage-splices-an-account.md, 20261220T130758Z-glue-batchdeleteconnection-errormessage-for-a-missing-connection-is.md and 20261218T100139Z-glue-batchdeleteconnection-not-found-entries-carry-emulator-authored.md - do not own this key, so the divergence is filed here as net-new; a fixer closing this one should check whether those cover the same handler branch.

## Evidence
Replay of simparity-wire-aws-v1 against the emulator built from this checkout. One mismatch cluster, service glue, owned_by [], stub_path "": divergence_key service=glue|BatchDeleteConnection|status=200->200|keys=$.Errors.<name>.ErrorMessage for 25 names. Expected HTTP 200, actual HTTP 200. Representative diff, repeated for every requested name:

- $.Errors.<connection-name>.ErrorMessage: value_mismatch (expected 'Connection not found <connection-name>', got 'Connection with name <connection-name> in account <account-id> is not found').

Fixed text: AWS writes 'Connection not found ' and nothing more. Variable part: the connection name, taken from the request's ConnectionNameList. The concrete names (sim2real-probe-glue-gone-2ed6f4c9-01 .. -25) and the account id in the recording are per-run values filling the template; the account clause and the re-worded sentence are the defect. ErrorCode matched, so only the message text diverges.

Model consulted: smithy_query operation=BatchDeleteConnection on services/service-com-amazonaws-glue-awsglue/smithy-model/com-amazonaws-glue-awsglue.json - ConnectionNameList @required @length 0..25, output {Succeeded, Errors: ErrorByName}, modeled errors only InternalServiceException and OperationTimeoutException.

## Steps to Reproduce
1. Build and boot the emulator from this checkout.
2. Call glue BatchDeleteConnection with a ConnectionNameList naming connections that do not exist in the catalog (up to the modeled 25 names).
3. The response is HTTP 200 and every absent name appears under Errors, but ErrorMessage reads 'Connection with name <name> in account <account> is not found' instead of AWS's 'Connection not found <name>'.
4. Equivalent replay: replay_wire_corpus and inspect glue-batch-delete-connection-list-and-catalog-id-edges#task#2.
