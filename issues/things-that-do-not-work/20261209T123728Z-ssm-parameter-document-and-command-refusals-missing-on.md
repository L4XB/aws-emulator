Issue-Source: trace-sweep-divergence
Issue-Trace: ssm-describe-parameters-filter-value-refusals
Issue-Step: task#5
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: ssm-describe-parameters-filter-value-refusals ssm-document-display-name-character-grammar ssm-list-commands-filter-value-and-combination-refusals ssm-put-parameter-create-tags-50-boundary ssm-update-document-content-refusals ssm-update-document-default-version-schema-1-2-refusals
Issue-Shape-Id: com.amazonaws.ssm#AmazonSSM
Issue-Key: ssm|DescribeParameters|4xx->2xx|$.Message
Issue-Key: ssm|DescribeParameters|4xx->2xx|$.__type
Issue-Key: ssm|DescribeParameters|4xx->2xx|status
Issue-Key: ssm|UpdateDocument|4xx->2xx|$.__type
Issue-Key: ssm|UpdateDocument|4xx->2xx|$.message
Issue-Key: ssm|UpdateDocument|4xx->2xx|status
Issue-Key: ssm|ListCommands|4xx->2xx|$.__type
Issue-Key: ssm|ListCommands|4xx->2xx|$.message
Issue-Key: ssm|ListCommands|4xx->2xx|status
Issue-Key: ssm|PutParameter|4xx->2xx|$.__type
Issue-Key: ssm|PutParameter|4xx->2xx|$.message
Issue-Key: ssm|PutParameter|4xx->2xx|status
Issue-Key: ssm|GetParameters|2xx->2xx|$.InvalidParameters[*]
Issue-Key: ssm|GetParameters|2xx->2xx|$.Parameters[*]
Issue-Key: ssm|UpdateDocument|4xx->2xx|$.Message
Issue-Key: ssm|UpdateDocumentDefaultVersion|4xx->2xx|$.Message
Issue-Key: ssm|UpdateDocumentDefaultVersion|4xx->2xx|$.__type
Issue-Key: ssm|UpdateDocumentDefaultVersion|4xx->2xx|status
Issue-Commit: bded7c6a3c1575fa4ffa2c2a45a6aecfea1e7445

# SSM parameter, document and command refusals missing on the second group of validations

> _Note: this issue was identified against the code base at commit `bded7c6a3c1575fa4ffa2c2a45a6aecfea1e7445`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
PutParameter

## Description
Seven net-new causes of the same family as the association/document bundle: a request AWS refuses with 400 is served 200, here on DescribeParameters, UpdateDocument, ListCommands, PutParameter and UpdateDocumentDefaultVersion.

Cause 1 of 7: DescribeParameters accepts an invalid ParameterFilters value.
AWS: Smithy: DescribeParameters models InvalidFilterValue, InvalidFilterOption, InvalidFilterKey (client, httpError 400). Recorded: HTTP 400, "__type": "InvalidFilterValue", Message 'The following filter value is not valid: number.' - fixed text 'The following filter value is not valid: ' + the offending value + '.' (the recording's value is 'number', submitted for the Type filter).
Emulator: HTTP 200 with a parameter page, no __type/Message.
Why: a client filtering on a value outside the filter's vocabulary gets a silently unfiltered or mis-filtered page instead of the refusal.
Fix: DescribeParameters filter validation (value vocabulary per filter key).
Traces: ssm-describe-parameters-filter-value-refusals#task#5

Cause 2 of 7: UpdateDocument accepts a DisplayName outside the modeled pattern.
AWS: Smithy: UpdateDocument.DisplayName has @pattern ^[\w\.\-\:\/ ]*$ (length 0-1024); a value containing a character outside that class is refused HTTP 400 with "__type": "ValidationException" and message "1 validation error detected: Value at 'displayName' failed to satisfy constraint: Member must satisfy regular expression pattern: ^[\w\.\-\:\/ ]*$" - fixed text with the member name and the modeled pattern as its variable parts.
Emulator: HTTP 200, the out-of-grammar display name is stored.
Why: a name AWS rejects is accepted and then read back, so clients relying on the display-name grammar (and anything that renders it) diverge.
Fix: UpdateDocument input validation (apply the DisplayName @pattern).
Traces: ssm-document-display-name-character-grammar#task#6

Cause 3 of 7: ListCommands accepts an InvokedAfter/InvokedBefore window that is inverted.
AWS: recorded HTTP 400, "__type": "ValidationException", message 'InvokeAfter 2030-01-01T00:00Z should be before InvokeBefore 2029-01-01T00:00Z' - fixed text 'InvokeAfter ' + the InvokedAfter filter value + ' should be before InvokeBefore ' + the InvokedBefore filter value, both taken from the request.
Emulator: HTTP 200 with a command list.
Why: an impossible time window returns results instead of the refusal, hiding client bugs in time-range queries.
Fix: ListCommands filter validation (cross-filter ordering check).
Traces: ssm-list-commands-filter-value-and-combination-refusals#task#4

Cause 4 of 7: PutParameter does not enforce the 50-tag-per-parameter limit.
AWS: Smithy: PutParameter.Tags is a TagList (modeled length 0-1000) but the service limit for a parameter is 50 tags; recorded HTTP 400, "__type": "ValidationException", message 'The parameter includes too many tags. A parameter can have a maximum of 50 tags.' (entirely fixed text; the 50 is the documented per-parameter tag limit).
Emulator: HTTP 200, the parameter is created with 51 tags.
Why: a client can exceed a quota AWS enforces, so tag-limit handling is never exercised and the parameter exists where AWS has none.
Fix: PutParameter validation (per-parameter tag-count limit).
Traces: ssm-put-parameter-create-tags-50-boundary#task#3

Cause 5 of 7: a parameter PutParameter should have refused is readable through GetParameters.
AWS: recorded behavior only - because the over-tagged PutParameter is refused, GetParameters reports the name under InvalidParameters and returns no Parameters entry.
Emulator: HTTP 200 with the parameter fully populated under Parameters and an empty InvalidParameters.
Why: the missing limit check leaves state AWS never has; a client reading back the name sees a live parameter instead of an invalid-name report.
Fix: parameter state - PutParameter must not persist a request its validation rejects (read path verifies Cause 4's fix).
Traces: ssm-put-parameter-create-tags-50-boundary#task#4

Cause 6 of 7: UpdateDocument accepts content with a malformed step.
AWS: Smithy: UpdateDocument models InvalidDocumentContent (client, httpError 400). Recorded: HTTP 400, "__type": "InvalidDocumentContent", Message 'Missing "action" in step detail. at Line: 1, Column: 127' - fixed text 'Missing "action" in step detail. at Line: <line>, Column: <column>' with the position taken from the submitted content.
Emulator: HTTP 200 and a new document version is created from the invalid content.
Why: invalid document bodies become live versions (see also the version-numbering bundle, where these accepted updates shift LatestVersion).
Fix: UpdateDocument content validation (schema/step validation for the declared schemaVersion before a version is minted).
Traces: ssm-update-document-content-refusals#task#3 (cluster also covers that fixture's task#5 and ssm-update-document-default-version-schema-1-2-refusals#task#5)

Cause 7 of 7: UpdateDocumentDefaultVersion accepts a schema-1.2 Command document.
AWS: Smithy: UpdateDocumentDefaultVersion models InvalidDocumentSchemaVersion (client, httpError 400). Recorded: HTTP 400, "__type": "InvalidDocumentSchemaVersion", Message 'Update is not allowed for documentType: Command, schemaVersion: 1.2' - fixed text 'Update is not allowed for documentType: ' + the document's type + ', schemaVersion: ' + its schema version.
Emulator: HTTP 200, the default version is moved.
Why: the legacy-schema restriction is unenforced, so a client can retarget the default version of a document AWS freezes.
Fix: UpdateDocumentDefaultVersion validation (documentType/schemaVersion precondition).
Traces: ssm-update-document-default-version-schema-1-2-refusals#task#3

## Evidence
Replay of simparity-wire-aws-v1. Per cause (expected -> actual):
1. DescribeParameters: 400 / InvalidFilterValue / 'The following filter value is not valid: number.' -> 200, members missing.
2. UpdateDocument: 400 / ValidationException / "1 validation error detected: Value at 'displayName' failed to satisfy constraint: Member must satisfy regular expression pattern: ^[\w\.\-\:\/ ]*$" -> 200.
3. ListCommands: 400 / ValidationException / 'InvokeAfter 2030-01-01T00:00Z should be before InvokeBefore 2029-01-01T00:00Z' -> 200.
4. PutParameter: 400 / ValidationException / 'The parameter includes too many tags. A parameter can have a maximum of 50 tags.' -> 200.
5. GetParameters: expected InvalidParameters[0]='<name>' and no Parameters entry -> 200 with the parameter present (Version 1, Type String).
6. UpdateDocument: 400 / InvalidDocumentContent / 'Missing "action" in step detail. at Line: 1, Column: 127' -> 200 (3 steps in cluster).
7. UpdateDocumentDefaultVersion: 400 / InvalidDocumentSchemaVersion / 'Update is not allowed for documentType: Command, schemaVersion: 1.2' -> 200.

## Steps to Reproduce
Replay the corpus and inspect ssm-describe-parameters-filter-value-refusals#task#5, ssm-document-display-name-character-grammar#task#6, ssm-list-commands-filter-value-and-combination-refusals#task#4, ssm-put-parameter-create-tags-50-boundary#task#3 and #task#4, ssm-update-document-content-refusals#task#3, ssm-update-document-default-version-schema-1-2-refusals#task#3.
