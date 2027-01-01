Issue-Source: trace-sweep-divergence
Issue-Trace: resiliencehubv2-create-input-source-eks-cluster-arn-refusals
Issue-Step: task#3
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: resiliencehubv2-create-input-source-eks-cluster-arn-refusals resiliencehubv2-create-policy-kms-key-id-length-bound resiliencehubv2-create-service-function-description-length-bound resiliencehubv2-create-service-user-journey-id-length-bound resiliencehubv2-service-report-bucket-path-grammar resiliencehubv2-create-test-parameter-key-length-bound resiliencehubv2-create-test-parameter-key-pattern resiliencehubv2-test-parameter-value-length-limit resiliencehubv2-failure-mode-findings-severity-filter resiliencehubv2-list-assertions-source-filter-values
Issue-Shape-Id: com.amazonaws.resiliencehubv2#NGRHServiceCore
Issue-Key: resiliencehubv2|CreateInputSource|4xx->4xx|$.message
Issue-Key: resiliencehubv2|CreatePolicy|4xx->4xx|$.message
Issue-Key: resiliencehubv2|CreateServiceFunction|4xx->4xx|$.message
Issue-Key: resiliencehubv2|CreateService|4xx->4xx|$.message
Issue-Key: resiliencehubv2|CreateTest|4xx->4xx|$.message
Issue-Key: resiliencehubv2|ListFailureModeFindings|4xx->4xx|$.message
Issue-Key: resiliencehubv2|ListAssertions|4xx->4xx|$.message
Issue-Finder-Service: com.amazonaws.resiliencehubv2#NGRHServiceCore
Issue-Trace-Services: com.amazonaws.resiliencehubv2#NGRHServiceCore
Issue-Commit: d40ae71eda3c1f7ccaa5a4ce82c886c6bf6b6351

# resiliencehubv2 ValidationException messages emit raw JSON-schema text instead of AWS wording

> _Note: this issue was identified against the code base at commit `d40ae71eda3c1f7ccaa5a4ce82c886c6bf6b6351`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateInputSource

## Description
The emulator rejects constraint-violating resiliencehubv2 input with the correct HTTP 400 / ValidationException, but the `message` member carries the raw output of its generic JSON-schema validator rather than the message AWS words for that error class. Seven distinct causes, all MEDIUM, all in the same component.

Cause 1 of 7: CreateInputSource — union member constraints leaked instead of the union-level failure.
  AWS: recorded behavior only. For a `resourceConfiguration` whose selected member fails its own constraints, AWS reports the union as a whole and returns 400 ValidationException with message `[instance failed to match exactly one schema (matched 0 out of 7)]`. The entire string is fixed text except the matched/total counts, which AWS derives from its own rendering of the ResourceConfiguration union (the recording shows 7; the on-disk model declares 5 members: resourceTags, cfnStackArn, tfStateFileUrl, eks, designFileS3Url — Smithy: ResourceConfiguration is a union, doc "Provide exactly one field"). AWS does NOT disclose which member-level constraint failed.
  Emulator: returns 400 but with the member-level detail instead — `[string "<value>" is too short (length: <n>, required minimum: 31), ECMA 262 regex "<Arn pattern>" does not match input string "<value>"]` (Smithy: Arn @length min 31, @pattern ^arn:(aws|aws-cn|...)$).
  Why: a client that matches on the union-level text to distinguish "wrong shape of resourceConfiguration" from other validation failures never sees it, and an emulator-only client is instead trained on member paths AWS never emits.
  Fix: the CreateInputSource handler's input validation — the union branch must surface a union-level schema verdict, not the chosen member's constraint diagnostics.
  Traces: resiliencehubv2-create-input-source-eks-cluster-arn-refusals#task#3.

Cause 2 of 7: CreatePolicy — generic body-level message replaced by schema text.
  AWS: recorded behavior only. A `kmsKeyId` below its minimum length yields 400 ValidationException with message `The request body has one or more fields that are not valid. Check the field formats in the API reference.` That message is entirely fixed text — it names no field, no length and no value (Smithy: CreatePolicy.kmsKeyId -> KmsKeyId @length min 1 max 2048; error ValidationException httpError 400).
  Emulator: returns 400 with `[string "" is too short (length: 0, required minimum: 1)]`.
  Why: clients and SDK tests that assert on AWS's fixed body-level sentence fail, and anything parsing the emulator's bracketed form gets a format AWS never produces.
  Fix: the CreatePolicy handler's validation / the shared validation-error renderer.
  Traces: resiliencehubv2-create-policy-kms-key-id-length-bound#task#2 (cluster also covers task#3).

Cause 3 of 7: CreateServiceFunction — the over-long value is truncated before it is measured, so the reported length is wrong.
  AWS: recorded behavior only. A `description` longer than its maximum yields 400 ValidationException whose message quotes the OFFENDING VALUE IN FULL and reports its true length: `[string "<the full request value>" is too long (length: <actual length of the request value>, maximum allowed: 500)]`. Fixed text is `[string "` / `" is too long (length: ` / `, maximum allowed: ` / `)]`; the quoted string and the length come from the request, the maximum from the model (Smithy: CreateServiceFunction.description -> EntityDescription @length max 500).
  Emulator: returns 400, but truncates the quoted value to a prefix plus a `... [<n> bytes]` marker and then measures THAT rendering, reporting `is too long (length: 271, maximum allowed: 500)` for a 501-character request value — a length that is both wrong and, being under the stated maximum, self-contradictory.
  Why: a client that reads the reported length to decide how much to trim gets a number smaller than the limit it just exceeded and loops or trims nothing; the truncated echo also hides which part of the value was rejected.
  Fix: the shared validation-error renderer — measure the request value, not the display form, and do not elide the echoed value.
  Traces: resiliencehubv2-create-service-function-description-length-bound#task#3.

Cause 4 of 7: CreateService — same generic body-level message replaced by schema text.
  AWS: recorded behavior only. An empty user-journey id / report bucket path in the CreateService body yields 400 ValidationException with the same all-fixed-text sentence `The request body has one or more fields that are not valid. Check the field formats in the API reference.` (Smithy: UserJourneyId @length min 1 max 255 @pattern ^\S{1,255}$; CreateService.reportConfiguration -> ServiceReportConfiguration).
  Emulator: returns 400 with `[string "" is too short (length: 0, required minimum: 1), ECMA 262 regex "^\S{1,255}$" does not match input string ""]`.
  Why: as cause 2 — the documented body-level sentence is unobtainable, and the emulator discloses internal schema details AWS withholds.
  Fix: the CreateService handler's validation / the shared validation-error renderer.
  Traces: resiliencehubv2-create-service-user-journey-id-length-bound#task#4 (cluster also covers that fixture's task#5 and resiliencehubv2-service-report-bucket-path-grammar task#4/task#5).

Cause 5 of 7: CreateTest — a bad map KEY is misreported as an unknown template parameter.
  AWS: recorded behavior only. A `parameters` map key that violates the key constraints yields 400 ValidationException with the standard Coral constraint message `1 validation error detected: Value at 'parameters' failed to satisfy constraint: Map keys must satisfy constraint: [Member must have length less than or equal to 256, Member must have length greater than or equal to 1, Member must satisfy regular expression pattern: [\w.-]+]`. Fixed text: `<count> validation error(s) detected: Value at '<member>' failed to satisfy constraint: Map keys must satisfy constraint: [...]`; the variable parts are the error count, the input member name (`parameters`) and the bounds/pattern, which come from the model (Smithy: CreateTest.parameters -> TestParameters, key ParameterKey @length min 1 max 256 @pattern ^[\w.-]+$).
  Emulator: returns 400 but with `Unknown parameter provided. Valid parameters for this template: dependencies, duration, region.` — i.e. it skips the modeled key constraint entirely and falls through to the template's parameter-allow-list check in `crate::state::created_parameter_rejection`.
  Why: a malformed key is reported as a semantic "this template does not accept that parameter" problem, so a client cannot tell a typo'd key from a key that breaks the API's own syntax, and the modeled constraint appears unenforced.
  Fix: the CreateTest handler's input validation must run the modeled TestParameters key constraints BEFORE the template allow-list in state.
  Traces: resiliencehubv2-create-test-parameter-key-length-bound#task#3 (cluster also covers resiliencehubv2-create-test-parameter-key-pattern task#3/task#4 and resiliencehubv2-test-parameter-value-length-limit task#3).

Cause 6 of 7: ListFailureModeFindings — enum rejection uses schema text, not the Coral enum message.
  AWS: recorded behavior only. An out-of-set `severity` query parameter yields 400 ValidationException with `1 validation error detected: Value at 'severity' failed to satisfy constraint: Member must satisfy enum value set: [HIGH, LOW, MEDIUM]`. Fixed text: `<count> validation error(s) detected: Value at '<member>' failed to satisfy constraint: Member must satisfy enum value set: [<values>]`; `severity` is the input member name and the value list is the modeled enum set, rendered in AWS's own order (recorded: HIGH, LOW, MEDIUM — note this is NOT the model's declaration order). Smithy: ListFailureModeFindings.severity -> FindingSeverity enum values [LOW, MEDIUM, HIGH], httpQuery "severity".
  Emulator: returns 400 with `[instance value ("CRITICAL") not found in enum (possible values: ["LOW","MEDIUM","HIGH"])]` — wrong sentence, wrong quoting, and it does not name the member that failed.
  Why: the member name is how a client maps the error back to the parameter it sent; the emulator's form names only the rejected value, so multi-parameter requests become ambiguous.
  Fix: the shared validation-error renderer / ListFailureModeFindings query-parameter validation.
  Traces: resiliencehubv2-failure-mode-findings-severity-filter#task#3 (cluster also covers task#4).

Cause 7 of 7: ListAssertions — same enum rejection defect on a second operation.
  AWS: recorded behavior only. An out-of-set `source` query parameter yields 400 ValidationException with `1 validation error detected: Value at 'source' failed to satisfy constraint: Member must satisfy enum value set: [USER, AI_GENERATED]` — same template as cause 6, with `source` as the member name and the modeled enum set in AWS's rendering order. Smithy: ListAssertions.source -> AssertionSource enum values [AI_GENERATED, USER], httpQuery "source".
  Emulator: returns 400 with `[instance value ("user") not found in enum (possible values: ["AI_GENERATED","USER"])]`.
  Why: as cause 6; additionally a case-only mismatch (`user` vs `USER`) is reported in a form that gives no hint the value set is case-sensitive in the way AWS's message does.
  Fix: the shared validation-error renderer / ListAssertions query-parameter validation.
  Traces: resiliencehubv2-list-assertions-source-filter-values#task#4 (cluster also covers task#5).

The one open resiliencehubv2 issue (resiliencehubv2 TagResource empty response omits the Content-Length header) concerns response framing on TagResource and does not cover any of these.

## Evidence
Replay of trace set simparity-wire-aws-v1, 12 divergence clusters on resiliencehubv2; the 7 below are message-wording causes (status matched, $.message diverged).

Cause 1 — resiliencehubv2-create-input-source-eks-cluster-arn-refusals#task#3, CreateInputSource, expected 400 / actual 400:
  $.message expected: '[instance failed to match exactly one schema (matched 0 out of 7)]'
  $.message actual:   '[string "arn:aws:e:aa-a-1:000000000000:" is too short (length: 30, required minimum: 31), ECMA 262 regex "^arn:(aws|aws-cn|aws-iso|aws-iso-[a-z]{1}|aws-us-gov):[A-Za-z0-9][A-Za-z0-9_/.-]{0,62}:([a-z]{2}-((iso[a-z]{0,1}-)|(gov-)){0,1}[a-z]+-[0-9]):[0-9]{12}:[A-Za-z0-9/][A-Za-z0-9:_/+.-]{0,1023}$" does not match input string "arn:aws:e:aa-a-1:000000000000:"]'

Cause 2 — resiliencehubv2-create-policy-kms-key-id-length-bound#task#2 (and task#3), CreatePolicy, expected 400 / actual 400:
  expected: 'The request body has one or more fields that are not valid. Check the field formats in the API reference.'
  actual:   '[string "" is too short (length: 0, required minimum: 1)]'

Cause 3 — resiliencehubv2-create-service-function-description-length-bound#task#3, CreateServiceFunction, expected 400 / actual 400:
  expected: '[string "<501-character description, quoted in full>" is too long (length: 501, maximum allowed: 500)]'
  actual:   '[string "<same description truncated>... [501 bytes]" is too long (length: 271, maximum allowed: 500)]'
  -> the emulator measured its own truncated rendering (271) instead of the 501-character request value.

Cause 4 — resiliencehubv2-create-service-user-journey-id-length-bound#task#4 (cluster: task#5, resiliencehubv2-service-report-bucket-path-grammar#task#4, #task#5), CreateService, expected 400 / actual 400:
  expected: 'The request body has one or more fields that are not valid. Check the field formats in the API reference.'
  actual:   '[string "" is too short (length: 0, required minimum: 1), ECMA 262 regex "^\\S{1,255}$" does not match input string ""]'

Cause 5 — resiliencehubv2-create-test-parameter-key-length-bound#task#3 (cluster: resiliencehubv2-create-test-parameter-key-pattern#task#3, #task#4, resiliencehubv2-test-parameter-value-length-limit#task#3), CreateTest, expected 400 / actual 400:
  expected: "1 validation error detected: Value at 'parameters' failed to satisfy constraint: Map keys must satisfy constraint: [Member must have length less than or equal to 256, Member must have length greater than or equal to 1, Member must satisfy regular expression pattern: [\\w.-]+]"
  actual:   'Unknown parameter provided. Valid parameters for this template: dependencies, duration, region.'

Cause 6 — resiliencehubv2-failure-mode-findings-severity-filter#task#3 (and task#4), ListFailureModeFindings, expected 400 / actual 400:
  expected: "1 validation error detected: Value at 'severity' failed to satisfy constraint: Member must satisfy enum value set: [HIGH, LOW, MEDIUM]"
  actual:   '[instance value ("CRITICAL") not found in enum (possible values: ["LOW","MEDIUM","HIGH"])]'

Cause 7 — resiliencehubv2-list-assertions-source-filter-values#task#4 (and task#5), ListAssertions, expected 400 / actual 400:
  expected: "1 validation error detected: Value at 'source' failed to satisfy constraint: Member must satisfy enum value set: [USER, AI_GENERATED]"
  actual:   '[instance value ("user") not found in enum (possible values: ["AI_GENERATED","USER"])]'

Model references used: services/service-com-amazonaws-resiliencehubv2-ngrhservicecore/smithy-model/com-amazonaws-resiliencehubv2-ngrhservicecore.json (ResourceConfiguration union; KmsKeyId @length 1..2048; EntityDescription @length ..500; UserJourneyId @length 1..255 @pattern ^\\S{1,255}$; TestParameters key ParameterKey @length 1..256 @pattern ^[\\w.-]+$; FindingSeverity [LOW,MEDIUM,HIGH]; AssertionSource [AI_GENERATED,USER]; ValidationException httpError 400).
Handler locations: services/service-com-amazonaws-resiliencehubv2-ngrhservicecore/src/ops/ (per-operation handlers, e.g. create_test.rs) and src/state.rs (created_parameter_rejection, referenced at create_test.rs:17).

## Steps to Reproduce
1. git_clone, then replay_wire_corpus() against trace set simparity-wire-aws-v1.
2. Cause 1: replay fixture resiliencehubv2-create-input-source-eks-cluster-arn-refusals, step task#3 — POST /v2/create-input-source with resourceConfiguration.eks.clusterArn set to a 30-character string ('arn:aws:e:aa-a-1:000000000000:'). Compare $.message against the union-level text.
3. Cause 2: replay resiliencehubv2-create-policy-kms-key-id-length-bound, step task#2 — POST /v2/create-policy with kmsKeyId set to the empty string.
4. Cause 3: replay resiliencehubv2-create-service-function-description-length-bound, step task#3 — POST /v2/create-service-function with a 501-character description; check that the reported length equals the request value's length and that the value is echoed in full.
5. Cause 4: replay resiliencehubv2-create-service-user-journey-id-length-bound, step task#4 (and resiliencehubv2-service-report-bucket-path-grammar, step task#4) — POST /v2/create-service with an empty user-journey id / report bucket path.
6. Cause 5: replay resiliencehubv2-create-test-parameter-key-length-bound, step task#3 — POST /v2/create-test with a parameters map key that violates ^[\\w.-]+$ or the 1..256 length bound.
7. Cause 6: replay resiliencehubv2-failure-mode-findings-severity-filter, step task#3 — GET /v2/list-failure-mode-findings?severity=CRITICAL.
8. Cause 7: replay resiliencehubv2-list-assertions-source-filter-values, step task#4 — GET /v2/list-assertions?source=user.
In every case the HTTP status is already correct; only $.message diverges.
