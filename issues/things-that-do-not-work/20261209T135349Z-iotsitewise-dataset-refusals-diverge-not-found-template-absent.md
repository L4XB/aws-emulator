Issue-Source: trace-sweep-divergence
Issue-Trace: iotsitewise-delete-dataset-unknown-id-and-short-client-token
Issue-Step: task#1
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: iotsitewise-delete-dataset-unknown-id-and-short-client-token iotsitewise-describe-dataset-unknown-id-and-version-pattern iotsitewise-update-dataset-unknown-id-and-id-pattern iotsitewise-create-dataset-kendra-source-detail-and-id-pattern
Issue-Shape-Id: com.amazonaws.iotsitewise#AWSIoTSiteWise
Issue-Key: iotsitewise|DeleteDataset|4xx->4xx|$.message
Issue-Key: iotsitewise|DescribeDataset|4xx->4xx|$.message
Issue-Key: iotsitewise|UpdateDataset|4xx->4xx|$.message
Issue-Key: iotsitewise|DescribeDataset|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: iotsitewise|DescribeDataset|4xx->4xx|status
Issue-Key: iotsitewise|UpdateDataset|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: iotsitewise|UpdateDataset|4xx->4xx|status
Issue-Key: iotsitewise|CreateDataset|4xx->2xx|$.message
Issue-Key: iotsitewise|CreateDataset|4xx->2xx|$headers.x-amzn-errortype
Issue-Key: iotsitewise|CreateDataset|4xx->2xx|status
Issue-Commit: 8ed3386dcf9d7de720509f71daaead22573dd44f

# iotsitewise dataset refusals diverge: not-found template, absent id-pattern and Kendra-source validation, constraint-report ordering

> _Note: this issue was identified against the code base at commit `8ed3386dcf9d7de720509f71daaead22573dd44f`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DeleteDataset

## Description
Four distinct root causes on the iotsitewise dataset operations, found by replaying the wire fixture corpus (7 diverging clusters). Each must be closed before this issue is submitted.

Cause 1 of 4: the dataset not-found refusal uses the crate's generic resource template instead of the service's message.
AWS: Smithy — DescribeDataset (GET /datasets/{datasetId}), UpdateDataset (PUT /datasets/{datasetId}) and DeleteDataset (DELETE /datasets/{datasetId}) all model ResourceNotFoundException (HTTP 404). Recorded behavior: a datasetId that is well-formed but names no dataset is refused 404 with the message template 'Dataset not found, datasetId=<datasetId>' — the fixed text is 'Dataset not found, datasetId=' and the only variable part is the datasetId taken from the request path.
Emulator: same status and error class, but the message is 'Dataset with ID <datasetId> not found' — the crate's generic '<Resource> with ID <id> not found' wording.
Why: clients, log scrapers and error-classification rules that match the service's refusal text do not recognise the refusal, and the emulator's wording is indistinguishable from every other resource kind the crate refuses.
Fix: the dataset not-found path shared by the DescribeDataset / UpdateDataset / DeleteDataset handlers must raise ResourceNotFoundException with that message template.
Traces: iotsitewise-delete-dataset-unknown-id-and-short-client-token#task#1, iotsitewise-describe-dataset-unknown-id-and-version-pattern#task#1, iotsitewise-update-dataset-unknown-id-and-id-pattern#task#1.

Cause 2 of 4: the all-zero datasetId reaches resource lookup instead of being refused by the member's pattern.
AWS: Smithy — datasetId targets ID with @length 36 and @pattern ^(?!00000000-0000-0000-0000-000000000000)[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$, i.e. the nil UUID is explicitly excluded by the pattern. Recorded behavior: DescribeDataset/UpdateDataset on the nil UUID are refused HTTP 400 with "1 validation error detected: Value at 'datasetId' failed to satisfy constraint: Member must satisfy regular expression pattern: ^(?!00000000-0000-0000-0000-000000000000)[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$" — fixed text apart from the violation count, the member name 'datasetId' and the modeled pattern; the rejected value is NOT quoted for this member.
Emulator: HTTP 404 with x-amzn-errortype ResourceNotFoundException and 'Dataset with ID 00000000-0000-0000-0000-000000000000 not found' — input validation never runs, so the request is answered as a missing resource.
Why: a client gets a retryable-looking 404 for a request that can never succeed, and a validation-driven SDK/test that expects the modeled constraint report sees a resource error instead.
Fix: datasetId constraint validation must run in the DescribeDataset/UpdateDataset input-validation stage, before resource resolution.
Traces: iotsitewise-describe-dataset-unknown-id-and-version-pattern#task#2, iotsitewise-update-dataset-unknown-id-and-id-pattern#task#2.

Cause 3 of 4: CreateDataset accepts a Kendra dataset source carrying no sourceDetail.
AWS: Smithy — CreateDataset (POST /datasets, success 202) takes a required datasetSource (DatasetSource{sourceType, sourceFormat required, sourceDetail}); SourceDetail.kendra targets KendraSourceDetail whose knowledgeBaseArn and roleArn are both required. CreateDataset models InvalidRequestException (HTTP 400). Recorded behavior: a create whose datasetSource names the Kendra source type but omits sourceDetail is refused 400 with x-amzn-errortype naming the modeled error and the message, fixed text in full, 'SourceDetail is required for Kendra source' (no variable parts).
Emulator: HTTP 202 with datasetId, datasetArn and datasetStatus — the dataset is created, with no message and no x-amzn-errortype.
Why: a dataset is created whose source resolves to nothing, so every later read, enrichment or export against it misbehaves far from the call that was actually wrong, and the client never learns its request was incomplete.
Fix: CreateDataset validation must refuse with InvalidRequestException and that message when the source type is Kendra and sourceDetail (or sourceDetail.kendra) is absent, before any dataset is written to state.
Traces: iotsitewise-create-dataset-kendra-source-detail-and-id-pattern#task#1.

Cause 4 of 4: the multi-violation constraint report for clientToken is ordered wrongly and echoes the pattern with its anchors.
AWS: Smithy — DeleteDataset.clientToken targets ClientToken with @length min 36 max 64 and @pattern ^\S{36,64}$. Recorded behavior: a clientToken shorter than 36 characters is refused 400 with "2 validation errors detected: Value at 'clientToken' failed to satisfy constraint: Member must have length greater than or equal to 36; Value at 'clientToken' failed to satisfy constraint: Member must satisfy regular expression pattern: \S{36,64}" — the length violation is reported FIRST, the pattern violation second, and the pattern is rendered WITHOUT the leading ^ and trailing $; the variable parts are the violation count, the member name and the limit/pattern from the model.
Emulator: the same two violations in the opposite order (pattern first, length second) and with the anchors retained: "… pattern: ^\S{36,64}$; … Member must have length greater than or equal to 36".
Why: the report text is the contract clients and suites match on; both the ordering and the anchored pattern make the emulator's report a different string for the same rejected input.
Fix: the constraint-violation report serializer must emit length violations before pattern violations for a member and must strip the anchors when echoing a modeled pattern.
Traces: iotsitewise-delete-dataset-unknown-id-and-short-client-token#task#2.

## Evidence
Cause 1 — DeleteDataset: expected $.message 'Dataset not found, datasetId=5c2e1f30-8b4d-4f6e-a071-82bbc38a82b9'; got 'Dataset with ID 5c2e1f30-8b4d-4f6e-a071-82bbc38a82b9 not found' (status 404 both sides). Identical divergence on DescribeDataset (datasetId …82bcc08d2541) and UpdateDataset (datasetId …82b95de76f4d). The ids are per-run values filling the template.

Cause 2 — DescribeDataset/UpdateDataset with datasetId=00000000-0000-0000-0000-000000000000: expected status 400 with "1 validation error detected: Value at 'datasetId' failed to satisfy constraint: Member must satisfy regular expression pattern: ^(?!00000000-0000-0000-0000-000000000000)[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$"; got status 404, x-amzn-errortype 'ResourceNotFoundException', message 'Dataset with ID 00000000-0000-0000-0000-000000000000 not found'.

Cause 3 — CreateDataset with a Kendra source and no sourceDetail: expected status 400, $.message 'SourceDetail is required for Kendra source', x-amzn-errortype present; got status 202 with both members missing.

Cause 4 — DeleteDataset with a 10-character clientToken: expected "2 validation errors detected: Value at 'clientToken' failed to satisfy constraint: Member must have length greater than or equal to 36; Value at 'clientToken' failed to satisfy constraint: Member must satisfy regular expression pattern: \S{36,64}"; got "2 validation errors detected: Value at 'clientToken' failed to satisfy constraint: Member must satisfy regular expression pattern: ^\S{36,64}$; Value at 'clientToken' failed to satisfy constraint: Member must have length greater than or equal to 36" (status 400 both sides).

## Steps to Reproduce
1. DescribeDataset / UpdateDataset / DeleteDataset with a well-formed datasetId that names no dataset — message is 'Dataset with ID <id> not found' instead of 'Dataset not found, datasetId=<id>'.
2. DescribeDataset / UpdateDataset with datasetId=00000000-0000-0000-0000-000000000000 — answered 404 ResourceNotFoundException instead of the 400 pattern-constraint report.
3. CreateDataset(datasetName=<any>, datasetSource={sourceType: KENDRA, sourceFormat: <any>}) with sourceDetail omitted — answered 202 and the dataset is created, instead of 400 'SourceDetail is required for Kendra source'.
4. DeleteDataset(datasetId=<any valid id>, clientToken='short-token') — the two-violation report is pattern-first and anchored instead of length-first with the bare pattern.
