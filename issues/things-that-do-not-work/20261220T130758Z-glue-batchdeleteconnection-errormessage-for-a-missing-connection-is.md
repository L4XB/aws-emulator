Issue-Source: trace-sweep-divergence
Issue-Trace: glue-batch-delete-connection-list-and-catalog-id-edges
Issue-Step: task#2
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: glue-batch-delete-connection-list-and-catalog-id-edges
Issue-Shape-Id: com.amazonaws.glue#AWSGlue
Issue-Key: glue|BatchDeleteConnection|2xx->2xx|$.Errors.sim2real-probe-glue-gone-feae70ea-01.ErrorMessage
Issue-Key: glue|BatchDeleteConnection|2xx->2xx|$.Errors.sim2real-probe-glue-gone-feae70ea-02.ErrorMessage
Issue-Key: glue|BatchDeleteConnection|2xx->2xx|$.Errors.sim2real-probe-glue-gone-feae70ea-03.ErrorMessage
Issue-Key: glue|BatchDeleteConnection|2xx->2xx|$.Errors.sim2real-probe-glue-gone-feae70ea-04.ErrorMessage
Issue-Key: glue|BatchDeleteConnection|2xx->2xx|$.Errors.sim2real-probe-glue-gone-feae70ea-05.ErrorMessage
Issue-Key: glue|BatchDeleteConnection|2xx->2xx|$.Errors.sim2real-probe-glue-gone-feae70ea-06.ErrorMessage
Issue-Key: glue|BatchDeleteConnection|2xx->2xx|$.Errors.sim2real-probe-glue-gone-feae70ea-07.ErrorMessage
Issue-Key: glue|BatchDeleteConnection|2xx->2xx|$.Errors.sim2real-probe-glue-gone-feae70ea-08.ErrorMessage
Issue-Key: glue|BatchDeleteConnection|2xx->2xx|$.Errors.sim2real-probe-glue-gone-feae70ea-09.ErrorMessage
Issue-Key: glue|BatchDeleteConnection|2xx->2xx|$.Errors.sim2real-probe-glue-gone-feae70ea-10.ErrorMessage
Issue-Key: glue|BatchDeleteConnection|2xx->2xx|$.Errors.sim2real-probe-glue-gone-feae70ea-11.ErrorMessage
Issue-Key: glue|BatchDeleteConnection|2xx->2xx|$.Errors.sim2real-probe-glue-gone-feae70ea-12.ErrorMessage
Issue-Key: glue|BatchDeleteConnection|2xx->2xx|$.Errors.sim2real-probe-glue-gone-feae70ea-13.ErrorMessage
Issue-Key: glue|BatchDeleteConnection|2xx->2xx|$.Errors.sim2real-probe-glue-gone-feae70ea-14.ErrorMessage
Issue-Key: glue|BatchDeleteConnection|2xx->2xx|$.Errors.sim2real-probe-glue-gone-feae70ea-15.ErrorMessage
Issue-Key: glue|BatchDeleteConnection|2xx->2xx|$.Errors.sim2real-probe-glue-gone-feae70ea-16.ErrorMessage
Issue-Key: glue|BatchDeleteConnection|2xx->2xx|$.Errors.sim2real-probe-glue-gone-feae70ea-17.ErrorMessage
Issue-Key: glue|BatchDeleteConnection|2xx->2xx|$.Errors.sim2real-probe-glue-gone-feae70ea-18.ErrorMessage
Issue-Key: glue|BatchDeleteConnection|2xx->2xx|$.Errors.sim2real-probe-glue-gone-feae70ea-19.ErrorMessage
Issue-Key: glue|BatchDeleteConnection|2xx->2xx|$.Errors.sim2real-probe-glue-gone-feae70ea-20.ErrorMessage
Issue-Key: glue|BatchDeleteConnection|2xx->2xx|$.Errors.sim2real-probe-glue-gone-feae70ea-21.ErrorMessage
Issue-Key: glue|BatchDeleteConnection|2xx->2xx|$.Errors.sim2real-probe-glue-gone-feae70ea-22.ErrorMessage
Issue-Key: glue|BatchDeleteConnection|2xx->2xx|$.Errors.sim2real-probe-glue-gone-feae70ea-23.ErrorMessage
Issue-Key: glue|BatchDeleteConnection|2xx->2xx|$.Errors.sim2real-probe-glue-gone-feae70ea-24.ErrorMessage
Issue-Key: glue|BatchDeleteConnection|2xx->2xx|$.Errors.sim2real-probe-glue-gone-feae70ea-25.ErrorMessage
Issue-Finder-Service: com.amazonaws.glue#AWSGlue
Issue-Trace-Services: com.amazonaws.glue#AWSGlue
Issue-Commit: 00fb711f8664a0cc5a8656bee508ae5a3e42624a

# Glue BatchDeleteConnection ErrorMessage for a missing connection is not AWS's wording

> _Note: this issue was identified against the code base at commit `00fb711f8664a0cc5a8656bee508ae5a3e42624a`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
BatchDeleteConnection

## Description
One net-new BatchDeleteConnection cluster, expected 200 / actual 200, body diverging on every $.Errors.<name>.ErrorMessage entry of the per-name error map.

Cause 1 of 1 - glue-batch-delete-connection-list-and-catalog-id-edges#task#2: a BatchDeleteConnection whose ConnectionNameList names 25 connections that do not exist. The emulator reports each one with its own invented message text instead of AWS's.

AWS: Smithy - BatchDeleteConnection takes an optional CatalogId (CatalogIdString, @length 1..255) and a @required ConnectionNameList (DeleteConnectionNameList, @length 0..25) and returns Succeeded plus Errors, an ErrorByName map of connection name -> ErrorDetail {ErrorCode, ErrorMessage}. The operation itself does not fail when a named connection is absent: it answers 200 and reports the name under Errors. The message text for the not-found case is recorded behavior only; the recording shows AWS fills ErrorMessage with the fixed text 'Connection not found ' followed by the connection name taken from the request (ErrorCode EntityNotFoundException). The only variable part is that name; there is no account id and no 'in account' clause in AWS's text.

Emulator: HTTP 200 and the right set of names under Errors - the status, the map shape and the membership are right - but every ErrorMessage reads 'Connection with name <name> in account <accountId> is not found', i.e. a differently worded template that also splices in the emulator's account id. Fixed text diverges ('Connection with name ... in account ... is not found' vs 'Connection not found ...'); the only legitimate variable part is the requested connection name.

Why: a client that matches or surfaces the per-name ErrorMessage (log scraping, retry classification, or simply showing the operator why a delete was skipped) sees text AWS never emits, and sees an account id AWS does not put in this message. Tests pinned to AWS's wording fail against the emulator even though the status and ErrorCode are right.

Fix: the BatchDeleteConnection handler in the glue service crate, where the per-name ErrorDetail is built - the not-found branch must format 'Connection not found <connectionName>' from the requested name alone rather than the account-qualified sentence.

Traces: glue-batch-delete-connection-list-and-catalog-id-edges#task#2 (owned_by empty, stub_path empty, so no open issue carries this replay key). Open issues that touch Glue not-found wording for other operations - 20261217T143916Z-glue-rewrites-not-found-and-invalid-path-refusals.md - do not own this key.

## Evidence
Replay of simparity-wire-aws-v1 against the emulator built from this checkout. One cluster, verdict mismatch, expected 200 / actual 200, 25 diverging keys ($.Errors.<name>.ErrorMessage for each requested name). Representative diffs:

- $.Errors.<connection-name>.ErrorMessage: value_mismatch (expected 'Connection not found <connection-name>', got 'Connection with name <connection-name> in account <account-id> is not found') - repeated for all 25 names in the request.

The concrete connection names and the account id in the recording are per-run values that fill the template; the requirement is the fixed text 'Connection not found ' plus the name from the request, with no account clause.

## Steps to Reproduce
1. Build and boot the emulator from this checkout.
2. Call glue BatchDeleteConnection with a ConnectionNameList naming connections that do not exist in the catalog.
3. The response is HTTP 200 and each absent name appears under Errors, but ErrorMessage reads 'Connection with name <name> in account <account> is not found' instead of AWS's 'Connection not found <name>'.
4. Equivalent replay: replay_wire_corpus and inspect glue-batch-delete-connection-list-and-catalog-id-edges#task#2.
