Issue-Source: trace-sweep-divergence
Issue-Trace: appsync-create-data-source-name-length-edge
Issue-Step: task#4
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: appsync-create-data-source-name-length-edge appsync-data-source-name-pattern-get-update appsync-list-types-by-association-format-outside-enum appsync-list-types-by-association-max-results-past-range appsync-list-types-format-enum-edge appsync-update-type-name-definition-mismatch appsync-update-type-format-outside-enum
Issue-Shape-Id: com.amazonaws.appsync#AWSDeepdishControlPlaneService
Issue-Key: appsync|CreateDataSource|4xx->2xx|$.message
Issue-Key: appsync|CreateDataSource|4xx->2xx|$headers.x-amzn-errortype
Issue-Key: appsync|CreateDataSource|4xx->2xx|status
Issue-Key: appsync|ListDataSources|2xx->2xx|$.dataSources[*]
Issue-Key: appsync|UpdateDataSource|4xx->4xx|$.message
Issue-Key: appsync|UpdateDataSource|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: appsync|UpdateDataSource|4xx->4xx|status
Issue-Key: appsync|ListTypesByAssociation|2xx->4xx|$.types
Issue-Key: appsync|ListTypesByAssociation|2xx->4xx|status
Issue-Key: appsync|ListTypes|2xx->4xx|$.types
Issue-Key: appsync|ListTypes|2xx->4xx|status
Issue-Key: appsync|UpdateType|4xx->2xx|$.message
Issue-Key: appsync|UpdateType|4xx->2xx|$headers.x-amzn-errortype
Issue-Key: appsync|UpdateType|4xx->2xx|status
Issue-Key: appsync|GetType|2xx->2xx|$.type.definition
Issue-Finder-Service: com.amazonaws.appsync#AWSDeepdishControlPlaneService
Issue-Trace-Services: com.amazonaws.appsync#AWSDeepdishControlPlaneService
Issue-Commit: 59bd2875552ef850896da693925331eb8409aaad

# AppSync type and data-source operations validate the wrong things: over-strict labels and enums, missing body checks, and an SDL round-trip that gains a blank line

> _Note: this issue was identified against the code base at commit `59bd2875552ef850896da693925331eb8409aaad`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateDataSource

## Description
Five distinct net-new root causes on the AppSync type and data-source surface. Two are MISSING validation (invalid writes are accepted with 200 and then persist), two are OVER-STRICT validation (requests AWS serves are refused 400, or refused with the wrong class), and one is an SDL serialization defect. 5 causes in this issue; all five must be closed before submitting.

Related but NOT covering: 20261108T213015Z-appsync-2-net-new-causes-updatetype-is-an.md and 20261108T213015Z-appsync-listtypesbyassociation-stub.md were filed when UpdateType and ListTypesByAssociation were unimplemented stubs. Both now serve the corpus (the replay reports no stub for them), and neither issue carries the replay keys below.

=== Cause 1 of 5: CreateDataSource does not enforce the description ceiling, and the over-long data source then persists ===
AWS: Smithy (appsync) CreateDataSource — POST /v1/apis/{apiId}/datasources; `description` targets a plain String with NO modeled length constraint, so this is recorded behavior only: AWS refuses a description longer than 2000 characters with 400 and the fixed message 'Description cannot be longer than 2000 characters' — entirely fixed text apart from the ceiling (2000), which is the service's enforced limit; the submitted value is not echoed. The operation models BadRequestException|400 for this class.
Emulator: answers 200 and CREATES the data source, so the over-long description is stored; the subsequent ListDataSources (GET /v1/apis/{apiId}/datasources) then returns an extra element the recording does not contain, carrying the full over-long description.
Why: a ceiling the service enforces is the contract a client codes against — a caller that relies on AWS rejecting the write proceeds as if it had validated input, and every later read of that api returns a data source that could not exist on AWS, so state-comparison and drift-detection tooling diverges permanently after one bad call.
Fix: the description length check belongs in CreateDataSource's input validation (and the same check in UpdateDataSource), raising the modeled BadRequestException before any state mutation; no separate fix is needed for the list divergence, which is this write leaking into state.
Traces: appsync-create-data-source-name-length-edge#task#4 (the accepted write) and #task#6 (the extra element in ListDataSources).

=== Cause 2 of 5: UpdateDataSource enforces the ResourceName pattern on the {name} path label where AWS performs a lookup ===
AWS: Smithy (appsync) UpdateDataSource — POST /v1/apis/{apiId}/datasources/{name}, where `name` is a required httpLabel targeting ResourceName (@length 1-65536, @pattern ^[_A-Za-z][_0-9A-Za-z]*$); models BadRequestException|400, NotFoundException|404, UnauthorizedException|401, ConcurrentModificationException|409, InternalFailureException|500. Recorded behavior for a name that violates that pattern (one beginning with a digit) is NOT a pattern refusal: AWS treats the label as an identifier to resolve and answers 404 NotFoundException with 'Data source <name> not found' — fixed text 'Data source ' + the name taken from the request URI + ' not found'. AWS does not enforce the ResourceName pattern on this label.
Emulator: 400 with x-amzn-errortype 'BadRequestException' and 'The data source name is invalid. Please refer to the documentation for more details.'
Why: both status (404 vs 400) and class (NotFoundException vs BadRequestException) differ, so a client's create-if-absent branch — which keys on NotFoundException — never fires and instead sees a non-retryable input error for a data source it is entitled to create.
Fix: the UpdateDataSource handler must skip ResourceName pattern enforcement on the {name} label and fall through to its data-source lookup, emitting the modeled NotFoundException with AWS's 'Data source <name> not found' template.
Traces: appsync-data-source-name-pattern-get-update#task#5.

=== Cause 3 of 5: ListTypes and ListTypesByAssociation refuse a `format` value outside TypeDefinitionFormat, which AWS accepts and echoes ===
AWS: Smithy (appsync) ListTypes — GET /v1/apis/{apiId}/types — and ListTypesByAssociation — GET /v1/mergedApis/{mergedApiIdentifier}/sourceApiAssociations/{associationId}/types — both take `format` as a REQUIRED httpQuery member targeting the enum TypeDefinitionFormat [SDL, JSON]. Recorded behavior nonetheless is 200: AWS does not validate this query member against the enum, serves the api's type list, and ECHOES the submitted format back in each element's `format` field (each element carrying name, description, arn, definition, format). The variable parts are the type names/arns/definitions from service state and the echoed format from the request.
Emulator: 400 — `$.types` is absent entirely and the whole page is refused.
Why: a caller that passes an unrecognized or newer format value loses the entire listing instead of receiving its types, so pagination/enumeration over an api's types aborts; and the shape contract (200 with a `types` list) is broken for a request AWS answers successfully.
Fix: drop the enum enforcement on the `format` httpQuery member in the ListTypes and ListTypesByAssociation handlers (their input validation) and echo the submitted value into each returned Type's `format`.
Traces: appsync-list-types-format-enum-edge#task#3 (ListTypes), appsync-list-types-by-association-format-outside-enum#task#10 and #task#11, appsync-list-types-by-association-max-results-past-range#task#10 (ListTypesByAssociation).

=== Cause 4 of 5: UpdateType accepts a request with no `definition` instead of refusing it ===
AWS: Smithy (appsync) UpdateType — POST /v1/apis/{apiId}/types/{typeName}; `definition` is an OPTIONAL String member in the model (only apiId, typeName and format are @required), so this is recorded behavior: AWS refuses an UpdateType that omits `definition` with 400 and the fixed message 'Type definition not specified.' — entirely fixed text, no request values. BadRequestException|400 is modeled.
Emulator: answers 200 with no error at all, so a definition-less update is treated as a successful no-op (or writes an empty definition).
Why: the operation's whole purpose is to replace a type definition; silently succeeding tells the caller its schema change was applied when nothing was supplied, and a client never discovers that it dropped the field.
Fix: the UpdateType handler's input validation must require a non-empty `definition` and raise the modeled BadRequestException with AWS's fixed message before mutating the type.
Traces: appsync-update-type-name-definition-mismatch#task#3.

=== Cause 5 of 5: the stored SDL definition gains an extra blank line on round-trip through GetType ===
AWS: Smithy (appsync) GetType — GET /v1/apis/{apiId}/types/{typeName}, returns a Type whose `definition` is the SDL as the service renders it. Recorded behavior: the definition AWS returns after an UpdateType has exactly one blank line separating the type header from the body and one blank line after each field — e.g. the recording's 'type <Name>\n\n{\n<field>\n\n}\n'. The requirement is the rendering rule (one blank line after each field, the closing brace on its own line, trailing newline); the specific type and field names are that recording's values.
Emulator: returns the same definition with ONE EXTRA newline before the closing brace — 'type <Name>\n\n{\n<field>\n\n\n}\n'.
Why: the SDL text is the artifact clients diff, hash and re-submit. An extra blank line makes every byte-comparison of a type definition report a change that was never made, so schema drift detection and idempotent re-apply loops both misfire, and a hash of the retrieved SDL never matches the hash of what was written.
Fix: the SDL renderer used when serializing a Type's `definition` (shared by GetType and the Update/Create type responses) — it emits one newline too many when closing a type block.
Traces: appsync-update-type-format-outside-enum#task#4.

## Evidence
Cause 1 — appsync-create-data-source-name-length-edge#task#4 (CreateDataSource, description of 2001+ characters): status expected 400, got 200; $.message expected 'Description cannot be longer than 2000 characters', got None; x-amzn-errortype expected (shaped), got None. Follow-on at #task#6 (ListDataSources, 200 vs 200): $.dataSources[1] is `extra` — the emulator returns an additional element {dataSourceArn: arn:aws:appsync:...:apis/<apiId>/datasources/<name>, name: <name>, description: '<2000+ d characters>'} that the recording does not contain.
Cause 2 — appsync-data-source-name-pattern-get-update#task#5 (UpdateDataSource, name '7sim2real_probe_src_d48387f4'): status expected 404, got 400; $.message expected 'Data source 7sim2real_probe_src_d48387f4 not found', got 'The data source name is invalid. Please refer to the documentation for more details.'; x-amzn-errortype actual 'BadRequestException'.
Cause 3 — appsync-list-types-format-enum-edge#task#3 (ListTypes, format outside [SDL, JSON]): status expected 200, got 400; $.types expected [{name: 'Ledger', description: None, arn: arn:aws:appsync:...:apis/<apiId>/types/Ledger, definition: 'type Ledger\n\n{\nid: ID!\n\n\ntotal: Int\n\n}\n', format: <the submitted format, echoed>}], got None. Same at appsync-list-types-by-association-format-outside-enum#task#10/#task#11 and appsync-list-types-by-association-max-results-past-range#task#10, where the expected page is two elements (Gadget, Query) each echoing the submitted format.
Cause 4 — appsync-update-type-name-definition-mismatch#task#3 (UpdateType with no definition): status expected 400, got 200; $.message expected 'Type definition not specified.', got None; x-amzn-errortype expected (shaped), got None.
Cause 5 — appsync-update-type-format-outside-enum#task#4 (GetType, 200 vs 200): $.type.definition expected 'type Lamp\n\n{\nid: ID!\n\n}\n', got 'type Lamp\n\n{\nid: ID!\n\n\n}\n' — one extra newline before the closing brace.

## Steps to Reproduce
Replay the bound wire corpus (trace set simparity-wire-aws-v1); the steps named under Traces must all pass.
Cause 1: CreateGraphqlApi, then CreateDataSource(apiId, name=<valid>, type='NONE', description=<2001 characters>) -> 400 BadRequestException 'Description cannot be longer than 2000 characters'; then ListDataSources(apiId) -> the data source must NOT be present.
Cause 2: CreateGraphqlApi, CreateDataSource(name='sim2real_probe_src_<suffix>'), then UpdateDataSource(apiId, name='7sim2real_probe_src_<suffix>', type='NONE') -> 404 NotFoundException 'Data source 7sim2real_probe_src_<suffix> not found'.
Cause 3: CreateGraphqlApi, StartSchemaCreation with a schema declaring a type, then GET /v1/apis/{apiId}/types?format=YAML -> 200 with the `types` list, each element's `format` echoing 'YAML'. Repeat for a merged api: GET /v1/mergedApis/{mergedApiIdentifier}/sourceApiAssociations/{associationId}/types?format=YAML -> 200 with the types list.
Cause 4: CreateGraphqlApi, StartSchemaCreation, then POST /v1/apis/{apiId}/types/{typeName} with format='SDL' and NO `definition` member -> 400 BadRequestException 'Type definition not specified.'
Cause 5: CreateGraphqlApi, UpdateType(apiId, typeName='Lamp', format='SDL', definition='type Lamp { id: ID! }'), then GetType(apiId, typeName='Lamp', format='SDL') -> `definition` must carry exactly one blank line after the last field, with no extra newline before the closing brace.
