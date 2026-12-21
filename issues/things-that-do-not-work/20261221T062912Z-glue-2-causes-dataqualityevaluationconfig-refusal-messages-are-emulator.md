Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: glue.create-data-quality-evaluation-config-repeated-client-token-has-no-second-effect glue.deleted-data-quality-evaluation-config-is-not-found-and-name-reusable
Issue-Shape-Id: com.amazonaws.glue#AWSGlue
Issue-Key: glue.create-data-quality-evaluation-config-repeated-client-token-has-no-second-effect|run#34|AssertionError|assert (message.startswith("Data quality evaluation configuration ")
Issue-Key: glue.deleted-data-quality-evaluation-config-is-not-found-and-name-reusable|run#19|AssertionError|assert (code, _account_masked(message)) == gone, (
Issue-Finder-Service: com.amazonaws.glue#AWSGlue
Issue-Trace-Services: com.amazonaws.glue#AWSGlue
Issue-Commit: 94b85f328a492d75ad73508963f1cd29ddec3a52

# glue: 2 causes — DataQualityEvaluationConfig refusal messages are emulator-authored (IdempotentParameterMismatchException on create, EntityNotFoundException on get/delete)

> _Note: this issue was identified against the code base at commit `94b85f328a492d75ad73508963f1cd29ddec3a52`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateDataQualityEvaluationConfig

## Description
Two net-new causes on Glue's DataQualityEvaluationConfig surface. Both are refusal-message defects: the HTTP status and the error code are right, the sentence the emulator serves is not AWS's. Both must be closed before this issue is submitted.

Cause 1 of 2 — CreateDataQualityEvaluationConfig's idempotency-mismatch refusal is re-worded.
  AWS: Smithy (services/service-com-amazonaws-glue-awsglue/smithy-model/com-amazonaws-glue-awsglue.json) — CreateDataQualityEvaluationConfig models IdempotentParameterMismatchException (client, HTTP 400); ClientToken is @idempotencyToken, ClientTokenString, @length 1-64, @pattern ^[a-zA-Z0-9_-]+$. Message text is recorded behavior only: AWS refuses a ClientToken replayed with different parameters with the sentence 'Data quality evaluation configuration <Name> was created with client token <ClientToken> and different parameters'. Fixed text: 'Data quality evaluation configuration ' / ' was created with client token ' / ' and different parameters'; the only variable parts are the configuration name from the request's Name and the token from the request's ClientToken.
  Emulator: the error class and status are correct (IdempotentParameterMismatchException), but the message is the emulator's own fixed sentence 'Data quality evaluation configuration already submitted with different configuration.' — different fixed text, and it names neither the configuration nor the token.
  Why: a client that surfaces or matches AWS's refusal text, or that parses the token/name out of it to report which replay collided, sees wording AWS never emits and cannot identify the offending request.
  Fix: the idempotency-mismatch branch of CreateDataQualityEvaluationConfig's handler in the glue service crate — format AWS's sentence from the stored configuration's Name and the ClientToken the request carried.
  Traces: glue.create-data-quality-evaluation-config-repeated-client-token-has-no-second-effect.

Cause 2 of 2 — the not-found refusal of GetDataQualityEvaluationConfig and DeleteDataQualityEvaluationConfig substitutes a title-cased API noun for AWS's prose.
  AWS: Smithy — both operations model EntityNotFoundException (client, HTTP 400). Message text is recorded behavior only: 'Cannot find data quality evaluation configuration in account <accountId> with name <Name>'. Fixed text: 'Cannot find data quality evaluation configuration in account ' / ' with name '; variable parts: the caller's account id and the request's Name. The check masks the account id, so no account-specific value is graded.
  Emulator: HTTP 400 EntityNotFoundException with 'Cannot find Data Quality Evaluation Config in account <accountId> with name <Name>' — the title-cased API noun 'Data Quality Evaluation Config' in place of 'data quality evaluation configuration'.
  Why: a client matching or displaying AWS's refusal text diverges even though status and class are right; it is the same sentence on the read and the delete path, so message-keyed handling of a deleted configuration misfires.
  Fix: the not-found branch of GetDataQualityEvaluationConfig and DeleteDataQualityEvaluationConfig in the glue crate — one shared message formatter taking the account id and the requested Name.
  Traces: glue.deleted-data-quality-evaluation-config-is-not-found-and-name-reusable.

Related but not covering: open issue 20261221T052254Z-glue-data-quality-evaluation-config-refused-updates-are.md (a wire-corpus issue) reports the same wording divergence in its Cause 7/Cause 8 for UpdateDataQualityEvaluationConfig and GetDataQualityEvaluationConfig. It does not carry these behavioral checks' replay keys and says nothing about the Delete path or about Cause 1, so the fix for this issue should share the formatter it introduces. No open issue owns either check (neither failure was reported as OWNED or ALREADY FILED by the suite).

## Evidence
Replay of simparity-behavioral-aws-v1 against the emulator built from this checkout (767/1018 passed, bootstrap_signal false). Both failures are verdict 'mismatch', service heading '### glue', and neither is marked ALREADY FILED or OWNED.

Cause 1: glue.create-data-quality-evaluation-config-repeated-client-token-has-no-second-effect — after a successful create, replaying the identical request with the same ClientToken answered as the first did and left one configuration (those assertions passed); replaying the token with ScheduleExpression changed was refused with code IdempotentParameterMismatchException (correct) but AssertionError: "the token reused with another schedule was refused with the message 'Data quality evaluation configuration already submitted with different configuration.'". Expected a message that startswith 'Data quality evaluation configuration ', contains ' was created with client token ' and endswith ' and different parameters'.

Cause 2: glue.deleted-data-quality-evaluation-config-is-not-found-and-name-reusable — AssertionError: "reading the deleted configuration answered 'EntityNotFoundException': 'Cannot find Data Quality Evaluation Config in account 000000000000 with name sim2real-dqec-c3871ac64669'". Expected ('EntityNotFoundException', 'Cannot find data quality evaluation configuration in account <account> with name <name>'). The account id and configuration name shown are this run's values filling the template; only the fixed text is the requirement.

Model consulted: smithy_query query=operation operation=CreateDataQualityEvaluationConfig,GetDataQualityEvaluationConfig,DeleteDataQualityEvaluationConfig on services/service-com-amazonaws-glue-awsglue/smithy-model/com-amazonaws-glue-awsglue.json — CreateDataQualityEvaluationConfig errors include IdempotentParameterMismatchException (client, 400) and EntityNotFoundException (client, 400); ClientToken @idempotencyToken, length 1-64, pattern ^[a-zA-Z0-9_-]+$; Get/DeleteDataQualityEvaluationConfig both model EntityNotFoundException (client, 400) and take a @required Name (NameString, length 1-255).

## Steps to Reproduce
1. Build and boot the emulator from this checkout.
2. Cause 1: create a Glue database and table and a role trusting glue.amazonaws.com, then call CreateDataQualityEvaluationConfig(Name=N, Level='TABLE', DataSource={'GlueTables': {...}}, ManagedRulesetName='SIMPLE', Triggers=['SCHEDULE'], ScheduleExpression='cron(15 3 1 1 ? *)', Role=<roleArn>, NumberOfWorkers=2, Timeout=30, ClientToken=T). Repeat the call with the same ClientToken T but a different ScheduleExpression: the emulator answers 400 IdempotentParameterMismatchException with Message 'Data quality evaluation configuration already submitted with different configuration.'; AWS answers 'Data quality evaluation configuration N was created with client token T and different parameters'.
3. Cause 2: DeleteDataQualityEvaluationConfig(Name=N), then call GetDataQualityEvaluationConfig(Name=N) and DeleteDataQualityEvaluationConfig(Name=N) again. Both answer 400 EntityNotFoundException with 'Cannot find Data Quality Evaluation Config in account <account> with name N'; AWS answers 'Cannot find data quality evaluation configuration in account <account> with name N'.
4. Equivalent replay: run the behavioral suite and inspect the two checks in trace_ids.
