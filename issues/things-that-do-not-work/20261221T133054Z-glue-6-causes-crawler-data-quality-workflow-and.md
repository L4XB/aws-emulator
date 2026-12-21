Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: glue.create-crawler-new-folders-only-with-table-updates-rejected glue.create-data-quality-ruleset-rejects-unencrypted-security-configuration glue.create-workflow-rejects-max-concurrent-runs-below-one glue.update-workflow-rejects-zero-max-concurrent-runs-and-keeps-the-stored-definition glue.ml-transform-get-returns-created-members-and-table-schema glue.ml-transform-task-run-security-configuration-without-kms-key-rejected glue.update-ml-transform-merges-find-matches-parameters
Issue-Shape-Id: com.amazonaws.glue#AWSGlue
Issue-Key: glue.create-crawler-new-folders-only-with-table-updates-rejected|run#19|AssertionError|assert got == expected, (
Issue-Key: glue.create-data-quality-ruleset-rejects-unencrypted-security-configuration|run#15|AssertionError|assert (code, message) == (
Issue-Key: glue.create-workflow-rejects-max-concurrent-runs-below-one|run#9|AssertionError|assert got == (
Issue-Key: glue.update-workflow-rejects-zero-max-concurrent-runs-and-keeps-the-stored-definition|run#9|AssertionError|assert got == (
Issue-Key: glue.ml-transform-get-returns-created-members-and-table-schema|run#31|AssertionError|assert "MaxCapacity" not in got, (
Issue-Key: glue.ml-transform-task-run-security-configuration-without-kms-key-rejected|run#50|AssertionError|assert (code, msg) == (
Issue-Key: glue.update-ml-transform-merges-find-matches-parameters|run#11|AssertionError|assert merged == {"TransformType": "FIND_MATCHES", "FindMatchesParameters": {
Issue-Finder-Service: com.amazonaws.glue#AWSGlue
Issue-Trace-Services: com.amazonaws.glue#AWSGlue
Issue-Commit: 5db253167561c46acd3cbe5622864d02cbec5197

# glue: 6 causes — crawler, data-quality, workflow and ML-transform refusals are emulator-worded, and the ML-transform read/merge semantics diverge

> _Note: this issue was identified against the code base at commit `5db253167561c46acd3cbe5622864d02cbec5197`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateMLTransform

## Description
REOPENS 20261216T225108Z-glue-mints-malformed-mltransform-ids-and-skips-validation.md: its fix left the call refused. That issue carried every check id below and claimed to add the missing refusals; the refusals are now raised with the right error CODE but emulator-authored MESSAGES, and two ML-transform read/merge behaviours it touched are still wrong. These are residuals of that fix, not new defects. Six causes, all in the Glue service.

Cause 1 of 6 — CreateCrawler's incompatible-recrawl refusal message.
AWS: Smithy: CreateCrawler takes RecrawlPolicy and SchemaChangePolicy and models InvalidInputException (HTTP 400). A crawler combining RecrawlPolicy.RecrawlBehavior CRAWL_NEW_FOLDERS_ONLY with a SchemaChangePolicy whose UpdateBehavior or DeleteBehavior is anything other than LOG is refused 400 InvalidInputException with the message 'The SchemaChangePolicy for "Crawl new folders only" Amazon S3 target can have only LOG DeleteBehavior value and LOG UpdateBehavior value.' — that whole sentence is FIXED text with no variable part (see https://docs.aws.amazon.com/glue/latest/dg/incremental-crawls.html).
Emulator: refuses 400 InvalidInputException (correct class) with 'Cannot set RecrawlBehavior CRAWL_NEW_FOLDERS_ONLY and SchemaChangePolicy UpdateBehavior UPDATE_IN_DATABASE at the same time' — a different sentence that additionally echoes the rejected UpdateBehavior value, which AWS's text does not contain.
Why: a client matching the documented sentence (or a test asserting it) does not recognise the refusal, so an incremental-crawl misconfiguration is reported as an unknown validation error.
Fix: the CreateCrawler handler's RecrawlPolicy/SchemaChangePolicy validation message.
Traces: glue.create-crawler-new-folders-only-with-table-updates-rejected.

Cause 2 of 6 — CreateDataQualityRuleset's unencrypted-security-configuration refusal message.
AWS: Smithy: CreateDataQualityRuleset.DataQualitySecurityConfiguration (NameString, @length 1..255) and modeled InvalidInputException (HTTP 400). A ruleset naming a security configuration whose EncryptionConfiguration.DataQualityEncryption.DataQualityEncryptionMode is DISABLED is refused 400 InvalidInputException 'Security configuration with name <name> has encryption mode disabled' — fixed text 'Security configuration with name ' + the configuration name from the request + ' has encryption mode disabled'. No ruleset is stored (the following GetDataQualityRuleset answers EntityNotFoundException 'Cannot find Data Quality Ruleset in account <account> with name <ruleset>').
Emulator: refuses 400 InvalidInputException (correct class) with 'Security configuration <name> is not enabled for data quality encryption' — a differently worded template.
Fix: the CreateDataQualityRuleset handler's security-configuration validation message.
Traces: glue.create-data-quality-ruleset-rejects-unencrypted-security-configuration.

Cause 3 of 6 — the MaxConcurrentRuns floor refusal message on CreateWorkflow and UpdateWorkflow.
AWS: Smithy: CreateWorkflow.MaxConcurrentRuns and UpdateWorkflow.MaxConcurrentRuns are NullableInteger with NO modeled range, and both model InvalidInputException (HTTP 400), so the floor is recorded behavior: MaxConcurrentRuns 1 is accepted, 0 is refused 400 InvalidInputException with the message 'MaxConcurrentRuns should be greater than or equal to 1 if present.' — entirely fixed text, including the trailing period, with no variable part. The refused CreateWorkflow leaves no workflow under the name (GetWorkflow then answers EntityNotFoundException 'Entity not found') and the refused UpdateWorkflow leaves the stored Description, DefaultRunProperties and MaxConcurrentRuns untouched.
Emulator: refuses 400 InvalidInputException (correct class) on both operations with 'MaxConcurrentRuns should be greater than 0' — a shorter sentence that states the bound as an exclusive 0 rather than AWS's inclusive-1 wording and drops the 'if present.' clause.
Fix: the shared MaxConcurrentRuns validation message used by the CreateWorkflow and UpdateWorkflow handlers.
Traces: glue.create-workflow-rejects-max-concurrent-runs-below-one, glue.update-workflow-rejects-zero-max-concurrent-runs-and-keeps-the-stored-definition.

Cause 4 of 6 — GetMLTransform reports MaxCapacity for a worker-sized transform.
AWS: Smithy: GetMLTransformResponse models both MaxCapacity (NullableDouble) and WorkerType/NumberOfWorkers, and the two sizing styles are mutually exclusive; recorded behavior is that a transform created with WorkerType/NumberOfWorkers reads back WITHOUT the MaxCapacity member at all — the response omits it rather than deriving a DPU figure from the workers.
Emulator: a transform created with WorkerType G.1X and NumberOfWorkers 3 reads back with MaxCapacity 3.0 alongside its worker members.
Why: MaxCapacity and WorkerType are the two mutually exclusive sizing forms; a client that round-trips GetMLTransform into UpdateMLTransform (or into an IaC template) now sends both and is refused by AWS, and a client that branches on 'is this transform DPU-sized or worker-sized?' reads the wrong answer.
Fix: the GetMLTransform response projection (omit MaxCapacity when the transform is worker-sized) in the ML-transform state/serializer.
Traces: glue.ml-transform-get-returns-created-members-and-table-schema.

Cause 5 of 6 — CreateMLTransform's keyless-security-configuration refusal message.
AWS: Smithy: CreateMLTransform.TransformEncryption (TransformEncryption, carrying TaskRunSecurityConfigurationName) and modeled InvalidInputException (HTTP 400). A TransformEncryption naming a security configuration none of whose S3Encryption entries carries a KmsKeyArn is refused 400 InvalidInputException 'SecurityConfiguration does not have a valid key in any S3Encryption' — entirely fixed text, with no configuration name and no other variable part — and no transform is created under the refused name.
Emulator: refuses 400 InvalidInputException (correct class) with 'Security configuration <name> does not specify a KMS key' — a different sentence that also interpolates the configuration name AWS's message does not carry.
Fix: the CreateMLTransform handler's TransformEncryption validation message.
Traces: glue.ml-transform-task-run-security-configuration-without-kms-key-rejected.

Cause 6 of 6 — UpdateMLTransform replaces FindMatchesParameters instead of merging them.
AWS: Smithy: UpdateMLTransform.Parameters is TransformParameters (TransformType + FindMatchesParameters); recorded behavior (https://docs.aws.amazon.com/glue/latest/webapi/API_UpdateMLTransform.html) is that the sent FindMatchesParameters are MERGED into the stored ones — members the request omits, PrimaryKeyColumnName among them, keep their stored values — and an update sending Parameters with no FindMatchesParameters at all changes nothing. A later update naming a DIFFERENT PrimaryKeyColumnName is refused 400 InvalidInputException 'Cannot change primary key column name' (fixed text) and leaves the stored parameters as they were.
Emulator: the first update, which sends only PrecisionRecallTradeoff and AccuracyCostTradeoff, leaves the transform storing {'TransformType': 'FIND_MATCHES', 'FindMatchesParameters': {'PrecisionRecallTradeoff': 0.75, 'AccuracyCostTradeoff': 0.5}} — the stored PrimaryKeyColumnName set at create time is dropped, so the member the service treats as immutable is silently cleared by a partial update.
Why: a client that tunes one tradeoff with a partial UpdateMLTransform destroys the transform's primary key, which it is not even allowed to change; the transform becomes untrainable and the immutability refusal in the same surface can never fire.
Fix: the UpdateMLTransform handler's Parameters merge (merge FindMatchesParameters member-wise into the stored structure rather than replacing it).
Traces: glue.update-ml-transform-merges-find-matches-parameters.

## Evidence
Cause 1 — glue.create-crawler-new-folders-only-with-table-updates-rejected: got ('InvalidInputException', 'Cannot set RecrawlBehavior CRAWL_NEW_FOLDERS_ONLY and SchemaChangePolicy UpdateBehavior UPDATE_IN_DATABASE at the same time'); expected ('InvalidInputException', 'The SchemaChangePolicy for "Crawl new folders only" Amazon S3 target can have only LOG DeleteBehavior value and LOG UpdateBehavior value.').

Cause 2 — glue.create-data-quality-ruleset-rejects-unencrypted-security-configuration: got ('InvalidInputException', 'Security configuration <cfg> is not enabled for data quality encryption'); expected ('InvalidInputException', 'Security configuration with name <cfg> has encryption mode disabled').

Cause 3 — glue.create-workflow-rejects-max-concurrent-runs-below-one and glue.update-workflow-rejects-zero-max-concurrent-runs-and-keeps-the-stored-definition: both got ('InvalidInputException', 'MaxConcurrentRuns should be greater than 0'); both expected ('InvalidInputException', 'MaxConcurrentRuns should be greater than or equal to 1 if present.'). The preceding assertions (MaxConcurrentRuns 1 accepted and read back as 1; the created workflow reading back its Description/DefaultRunProperties/MaxConcurrentRuns) passed.

Cause 4 — glue.ml-transform-get-returns-created-members-and-table-schema, assertion `assert "MaxCapacity" not in got`: 'a transform sized by 3 G.1X workers also reports MaxCapacity 3.0'. The TransformId shape, Name, Description, Role, GlueVersion, WorkerType, NumberOfWorkers, Timeout, MaxRetries, TransformEncryption, Status and LabelCount assertions before it passed.

Cause 5 — glue.ml-transform-task-run-security-configuration-without-kms-key-rejected: got ('InvalidInputException', 'Security configuration <cfg> does not specify a KMS key'); expected ('InvalidInputException', 'SecurityConfiguration does not have a valid key in any S3Encryption').

Cause 6 — glue.update-ml-transform-merges-find-matches-parameters: after an UpdateMLTransform sending FindMatchesParameters={'PrecisionRecallTradeoff': 0.75, 'AccuracyCostTradeoff': 0.5} onto a transform created with {'PrimaryKeyColumnName': 'visit_id', 'AccuracyCostTradeoff': 0.25}, GetMLTransform reports {'TransformType': 'FIND_MATCHES', 'FindMatchesParameters': {'PrecisionRecallTradeoff': 0.75, 'AccuracyCostTradeoff': 0.5}}; AWS reports {'TransformType': 'FIND_MATCHES', 'FindMatchesParameters': {'PrimaryKeyColumnName': 'visit_id', 'PrecisionRecallTradeoff': 0.75, 'AccuracyCostTradeoff': 0.5}}.

## Steps to Reproduce
Replay the checks in trace_ids. Minimal repros:
1. Cause 1: glue.create_crawler(Name=..., Role=..., DatabaseName=..., Targets={'S3Targets': [{'Path': 's3://<b>/events/'}]}, RecrawlPolicy={'RecrawlBehavior': 'CRAWL_NEW_FOLDERS_ONLY'}, SchemaChangePolicy={'UpdateBehavior': 'UPDATE_IN_DATABASE', 'DeleteBehavior': 'LOG'}) and compare the InvalidInputException message.
2. Cause 2: create a security configuration with DataQualityEncryption.DataQualityEncryptionMode DISABLED, then glue.create_data_quality_ruleset(Name=..., Ruleset='Rules = [ ColumnCount = 3 ]', DataQualitySecurityConfiguration=<that name>) and compare the message.
3. Cause 3: glue.create_workflow(Name='w', MaxConcurrentRuns=0) and glue.update_workflow(Name=<existing>, MaxConcurrentRuns=0) and compare both messages.
4. Cause 4: glue.create_ml_transform(... WorkerType='G.1X', NumberOfWorkers=3 ...) then glue.get_ml_transform(TransformId=...) — the response must not contain MaxCapacity.
5. Cause 5: create a security configuration whose S3Encryption is [{'S3EncryptionMode': 'DISABLED'}], then glue.create_ml_transform(..., TransformEncryption={'MlUserDataEncryption': {'MlUserDataEncryptionMode': 'DISABLED'}, 'TaskRunSecurityConfigurationName': <that name>}) and compare the message.
6. Cause 6: create a FIND_MATCHES transform with FindMatchesParameters={'PrimaryKeyColumnName': 'visit_id', 'AccuracyCostTradeoff': 0.25}; call glue.update_ml_transform(TransformId=..., Parameters={'TransformType': 'FIND_MATCHES', 'FindMatchesParameters': {'PrecisionRecallTradeoff': 0.75, 'AccuracyCostTradeoff': 0.5}}); read back GetMLTransform — PrimaryKeyColumnName must still be 'visit_id'.
