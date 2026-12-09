Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: glue.integration-table-properties-update-before-create-rejected
Issue-Shape-Id: com.amazonaws.glue#AWSGlue
Issue-Key: glue.integration-table-properties-update-before-create-rejected|_assert_not_found#11|AssertionError|assert code == "EntityNotFoundException", f"{what} gave code {code!r}, expected 'EntityNotFoundException'"
Issue-Commit: 3ffd32581848534cb82f356bcc33d7ce72e4d316

# glue UpdateIntegrationTableProperties answers 501 NotImplemented instead of refusing an un-created table-properties override with EntityNotFoundException

> _Note: this issue was identified against the code base at commit `3ffd32581848534cb82f356bcc33d7ce72e4d316`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UpdateIntegrationTableProperties

## Description
1 net-new cause.

Cause 1 of 1: UpdateIntegrationTableProperties never refuses an override that was never created — it answers the scaffold's 501 `NotImplemented` for every call, so the zero-ETL table-properties update/read contract cannot be exercised at all. Failing check: glue.integration-table-properties-update-before-create-rejected.

NOTE — relation to an already-open issue: `20261209T082855Z-glue-updateintegrationtableproperties-stub.md` ("Implement glue UpdateIntegrationTableProperties: unimplemented scaffold stub") covers the bare fact that the handler is a stub, and the replay report attributes a DIFFERENT check (glue.integration-table-properties-update-keeps-omitted-partition-spec) to it. The check filed here was NOT marked ALREADY FILED or OWNED by the report, and it pins down a behavioural requirement that the stub issue does not state: the REFUSAL contract on the not-yet-created path, including the exact error code and message template. It is recorded here so a fixer implementing the stub has the refusal contract and the replay key for this check; closing the stub issue without this behaviour will leave this check failing.

AWS: Smithy (services/service-com-amazonaws-glue-awsglue/smithy-model/com-amazonaws-glue-awsglue.json) models UpdateIntegrationTableProperties with required `ResourceArn` (String512, len 1..512) and `TableName` (String128, len 1..128), optional `SourceTableConfig`/`TargetTableConfig`, an EMPTY output shape, and among its errors `EntityNotFoundException` (client, HTTP 400, documented "A specified entity does not exist"). Recorded behaviour: when the named table has no integration-table-properties override yet under the target database ARN, AWS refuses the update with code `EntityNotFoundException` and the message template `The target resource <ResourceArn> is not found.` — the fixed text is `The target resource ` ... ` is not found.`, and the only variable part is the ARN taken verbatim from the request's `ResourceArn` member (shape `arn:aws:glue:<region>:<account-id>:database/<database-name>`; the region, account id and database name come from the request, never from any one recording). The refused update must create nothing: a following GetIntegrationTableProperties for the same (ResourceArn, TableName) is refused with the same code and the same message template. After CreateIntegrationTableProperties, the identical update succeeds (empty 200 body) and GetIntegrationTableProperties then reports the updated `TargetTableConfig` (`UnnestSpec` and `TargetTableName` as last written).

Emulator: every UpdateIntegrationTableProperties call is refused with error code `NotImplemented` (HTTP 501) from the scaffold error channel — `Err(crate::scaffolded::Scaffolded::not_implemented("UpdateIntegrationTableProperties"))`. The check's assertion reads `updating properties that were never created gave code 'NotImplemented', expected 'EntityNotFoundException'`. No state is consulted, so neither the not-found refusal nor the post-create success path exists, and the message template is absent entirely.

Why: a client that distinguishes "this override does not exist yet" (EntityNotFoundException → call CreateIntegrationTableProperties) from a hard failure cannot do so. A 501 is not a modelled Glue error, so SDK retry/error-classification logic treats it as a server fault and most clients retry or abort the zero-ETL setup instead of taking the create branch. Code that greps the refusal message for the target ARN to report which database/table is missing gets nothing to parse.

Fix: the operation's handler, services/service-com-amazonaws-glue-awsglue/src/ops/update_integration_table_properties.rs — replace the scaffold `not_implemented` return with a lookup of the integration-table-properties entry keyed by (ResourceArn, TableName) in the service state, returning `EntityNotFoundExceptionModeled` with the not-found message template when absent, and merging the supplied SourceTableConfig/TargetTableConfig into the stored entry (returning the empty output) when present. The SCAFFOLDED marker line at the top of that file must be deleted once implemented.

Traces: glue.integration-table-properties-update-before-create-rejected (the failing check; its later legs additionally cover CreateIntegrationTableProperties + GetIntegrationTableProperties read-back of UnnestSpec/TargetTableName).

## Evidence
Failing check glue.integration-table-properties-update-before-create-rejected [mismatch]:

  File "check_glue_integration_table_properties_update_before_create_rejected.py", line 77, in run
    _assert_not_found(refused, "updating properties that were never created")
  File "check_glue_integration_table_properties_update_before_create_rejected.py", line 36, in _assert_not_found
    assert code == "EntityNotFoundException", f"{what} gave code {code!r}, expected 'EntityNotFoundException'"
  AssertionError: updating properties that were never created gave code 'NotImplemented', expected 'EntityNotFoundException'

Expected (AWS): HTTP 400, Error.Code = "EntityNotFoundException", Error.Message = "The target resource arn:aws:glue:<region>:<account-id>:database/<database-name> is not found." — fixed text "The target resource " + " is not found.", variable part = the request's ResourceArn. Then GetIntegrationTableProperties for the same pair refused identically; after CreateIntegrationTableProperties the same update succeeds and the read-back reports TargetTableConfig.UnnestSpec = the last written value and TargetTableConfig.TargetTableName = the last written value.

Actual (emulator): HTTP 501, Error.Code = "NotImplemented" for every UpdateIntegrationTableProperties call. Confirmed in the checkout: services/service-com-amazonaws-glue-awsglue/src/ops/update_integration_table_properties.rs line 4 ("SCAFFOLDED, NOT IMPLEMENTED: this operation answers HTTP 501 NotImplemented") and line 169 (`Err(crate::scaffolded::Scaffolded::not_implemented("UpdateIntegrationTableProperties"))`).

Model evidence: the same model file declares EntityNotFoundException (httpError 400) among this operation's errors, so the refusal is modelled and not an invention of the recording.

## Steps to Reproduce
1. Boot the emulator and point a Glue client at it.
2. glue.create_database(DatabaseInput={"Name": <db>}) and build db_arn = arn:aws:glue:<region>:<account>:database/<db>.
3. Call glue.update_integration_table_properties(ResourceArn=db_arn, TableName=<table-never-created>, TargetTableConfig={"UnnestSpec": "NOUNNEST", "TargetTableName": "<table>_out"}).
   Observed: HTTP 501 with Error.Code "NotImplemented".
   Expected: HTTP 400 EntityNotFoundException, message "The target resource <db_arn> is not found."
4. Call glue.get_integration_table_properties(ResourceArn=db_arn, TableName=<table>) — must be refused with the same code and message template (nothing was created by the refused update).
5. Call glue.create_integration_table_properties(ResourceArn=db_arn, TableName=<table>, TargetTableConfig={"UnnestSpec": "TOPLEVEL"}), then repeat step 3 — it must now succeed, and glue.get_integration_table_properties must report TargetTableConfig.UnnestSpec == "NOUNNEST" and TargetTableConfig.TargetTableName == "<table>_out".
6. Replay: glue.integration-table-properties-update-before-create-rejected
