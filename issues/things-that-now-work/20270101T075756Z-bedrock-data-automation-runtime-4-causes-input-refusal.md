Issue-Source: trace-sweep-divergence
Issue-Trace: bedrock-data-automation-runtime-get-status-invocation-arn-length-bounds
Issue-Step: task#1
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: bedrock-data-automation-runtime-get-status-invocation-arn-length-bounds bedrock-data-automation-runtime-invoke-sync-kms-encryption-context-pattern bedrock-data-automation-runtime-untag-resource-tag-key-length-bounds bedrock-data-automation-runtime-untag-resource-tag-key-pattern
Issue-Shape-Id: com.amazonaws.bedrockdataautomationruntime#AmazonBedrockKeystoneRuntimeService
Issue-Key: bedrock-data-automation-runtime|GetDataAutomationStatus|4xx->4xx|$.__type
Issue-Key: bedrock-data-automation-runtime|GetDataAutomationStatus|4xx->4xx|$.message
Issue-Key: bedrock-data-automation-runtime|InvokeDataAutomation|4xx->4xx|$.message
Issue-Key: bedrock-data-automation-runtime|UntagResource|4xx->4xx|$.message
Issue-Finder-Service: com.amazonaws.bedrockdataautomationruntime#AmazonBedrockKeystoneRuntimeService
Issue-Trace-Services: com.amazonaws.bedrockdataautomationruntime#AmazonBedrockKeystoneRuntimeService
Issue-Commit: fab85612ca9c90684859394b59d3ec37d18f426e

# bedrock-data-automation-runtime: 4 causes — input-refusal error class and constraint-violation message rendering diverge from AWS

> _Note: this issue was identified against the code base at commit `fab85612ca9c90684859394b59d3ec37d18f426e`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetDataAutomationStatus

## Description
Four net-new divergences in how this service refuses malformed input. One picks the wrong error class for a syntactically well-formed but non-servable ARN; the other three render the standard "N validation error(s) detected" body differently from AWS — wrong ordering of the per-member errors, and collection members reported at the wrong input path with only the violated constraint instead of AWS's aggregated member-constraint list. All four are 400 responses whose __type and/or message text diverge, so every one of them is a client-visible contract break. None is covered by an existing open issue: the open stub issue "Implement bedrock-data-automation-runtime InvokeDataAutomation: unimplemented scaffold stub" (20261024T024752Z-bedrock-data-automation-runtime-invokedataautomation-stub.md) concerns the unimplemented operation body, not the request-validation layer exercised in Cause 3, and the replay reports no stub_path/owner for any of these steps; the open TagResource quota issue (20261231T094754Z-...-tagresource-refuses-an-over-quota-resultant-tag-set.md) is about the tag-quota ceiling, not about validation-message rendering.

Cause 1 of 4: GetDataAutomationStatus answers ResourceNotFoundException for an invocationArn that cannot belong to the serving region.
  AWS: Smithy: GetDataAutomationStatus.invocationArn is @required, @length(min 1, max 128), @pattern ^arn:aws(|-cn|-iso|-iso-[a-z]|-us-gov):bedrock:[a-zA-Z0-9-]*:[0-9]{12}:data-automation-invocation/[a-zA-Z0-9-_]+$; modeled errors include ValidationException (httpError 400) and ResourceNotFoundException (httpError 404). For an ARN that satisfies the pattern but whose region field is not the region being called, the recorded response is HTTP 400 with __type ValidationException and the fixed message text "The provided ARN is invalid for the service region" — a message with no variable parts. That is, AWS classifies a cross-region/unservable ARN as an input-validation fault, not a lookup miss: it never reaches the job store.
  Emulator: HTTP 400 with __type "ResourceNotFoundException" and message "Data Automation Invocation ARN not found." — i.e. the ARN is taken as well-formed, handed to the invocation store, and refused as an absent resource.
  Why: a client branching on the error class gets the wrong answer twice over. Code that retries or re-resolves on ResourceNotFoundException (plausible for a job that may not be visible yet) will retry an ARN that can never resolve, and code that treats ValidationException as a permanent caller fault never fires. The wrong __type is also inconsistent with the modeled httpError for ResourceNotFoundException (404), so a client keying on status-plus-type sees a combination AWS never emits.
  Fix: GetDataAutomationStatus's input validation — the region/partition admissibility check on invocationArn must run in the validation stage and raise ValidationException before the handler performs the store lookup that currently produces the not-found refusal.
  Traces: bedrock-data-automation-runtime-get-status-invocation-arn-length-bounds#task#1.

Cause 2 of 4: the multi-error ValidationException for one member lists its constraint violations in the wrong order.
  AWS: Smithy: GetDataAutomationStatus.invocationArn carries both @length(1..128) and the @pattern above, so a value violating both yields two validation errors. The recorded message is "2 validation errors detected: Value at 'invocationArn' failed to satisfy constraint: Member must satisfy regular expression pattern: arn:aws(|-cn|-iso|-iso-[a-z]|-us-gov):bedrock:[a-zA-Z0-9-]*:[0-9]{12}:data-automation-invocation/[a-zA-Z0-9-_]+; Value at 'invocationArn' failed to satisfy constraint: Member must have length greater than or equal to 1" — the pattern clause first, the length clause second. Fixed text: the "N validation errors detected: " prefix, "Value at '<path>' failed to satisfy constraint: Member must satisfy regular expression pattern: <pattern>", "Member must have length greater than or equal to <min>", and the "; " joiner. Variable parts: the count N, the member path, the pattern source and the bound, all taken from the request's offending member and the model.
  Emulator: same status (400), same type, same two clauses, but emitted length-before-pattern: "... Member must have length greater than or equal to 1; ... Member must satisfy regular expression pattern: ...".
  Why: the validation message is part of the response contract; clients and test suites that assert on the refusal text (or that parse the first clause to report the primary fault to a user) see a different message than AWS produces for the identical request.
  Fix: the shared request-validation walk's error collection for this service — the per-member ordering of accumulated constraint violations must place the pattern violation ahead of the length violation, matching AWS's emission order.
  Traces: bedrock-data-automation-runtime-get-status-invocation-arn-length-bounds#task#3.

Cause 3 of 4: a kmsEncryptionContext entry violating the map's value constraints is reported at the individual key's path with only the violated constraint, instead of at the map member with AWS's aggregated value-constraint list.
  AWS: Smithy: InvokeDataAutomation.encryptionConfiguration targets EncryptionConfiguration, whose kmsEncryptionContext targets EncryptionContextMap (@length 1..10) with value EncryptionContextValue @length(1..2000) @pattern ^.*\S.*$. The recorded refusal is 400 ValidationException with "1 validation error detected: Value at 'encryptionConfiguration.kmsEncryptionContext' failed to satisfy constraint: Map value must satisfy constraint: [Member must have length less than or equal to 2000, Member must have length greater than or equal to 1, Member must satisfy regular expression pattern: .*\S.*]". Fixed text: the prefix, the member path of the MAP itself (not of the offending entry), the literal "Map value must satisfy constraint: ", and the bracketed list naming ALL of the value shape's constraints in max-length, min-length, pattern order. Variable parts: the count, the map's member path, and the bounds/pattern taken from the model.
  Emulator: 400 ValidationException with "1 validation error detected: Value at 'encryptionConfiguration.kmsEncryptionContext.sim2real-purpose' failed to satisfy constraint: Member must satisfy regular expression pattern: .*\S.*" — the path is extended with the request's own map KEY and only the single violated constraint is listed.
  Why: the emulator leaks a request-supplied map key into the error path, which AWS never does for a constrained map value, and it drops the other two constraints AWS always enumerates. A client that matches the refusal text, or that uses the path to point a user at the failing field, sees a path AWS does not emit and an incomplete statement of the rule.
  Fix: the request-validation walk's rendering of constrained map values — aggregate to the map member's path and emit the full bracketed "Map value must satisfy constraint: [...]" list rather than per-entry, single-constraint messages.
  Traces: bedrock-data-automation-runtime-invoke-sync-kms-encryption-context-pattern#task#1 (cluster also covers task#2).

Cause 4 of 4: an offending tagKeys element is reported at a '<member>.<index>.member' path with only the violated constraint, instead of at the list member with AWS's aggregated member-constraint list.
  AWS: Smithy: UntagResource.tagKeys is @required, targets TagKeyList (@length 0..200) whose member TagKey is @length(1..128) @pattern ^(?!aws:)[\p{L}\p{Z}\p{N}_.:/=+\-@]*$. The recorded refusal is 400 ValidationException with "1 validation error detected: Value at 'tagKeys' failed to satisfy constraint: Member must satisfy constraint: [Member must have length less than or equal to 128, Member must have length greater than or equal to 1, Member must satisfy regular expression pattern: (?!aws:)[\p{L}\p{Z}\p{N}_.:/=+\-@]*]". Fixed text: the prefix, the path of the LIST member only, the literal "Member must satisfy constraint: ", and the bracketed enumeration of every member constraint in max-length, min-length, pattern order. Variable parts: the count, the list's member path, and the bounds/pattern from the model. The element index never appears.
  Emulator: 400 ValidationException with "1 validation error detected: Value at 'tagKeys.1.member' failed to satisfy constraint: Member must have length less than or equal to 128" — an indexed element path, and only the one constraint that happened to fail. The same rendering is produced for a key that fails the pattern instead of the length (see the untag-resource-tag-key-pattern fixture in this cluster), so the defect is in the renderer, not in one recording's value.
  Why: clients asserting on UntagResource's refusal text get a different message and a different field path than AWS returns; the indexed ".N.member" suffix is emulator-invented, and the single-constraint form understates the rule AWS states in full.
  Fix: the request-validation walk's rendering of constrained list members — collapse to the list member's own path and emit the full bracketed "Member must satisfy constraint: [...]" enumeration.
  Traces: bedrock-data-automation-runtime-untag-resource-tag-key-length-bounds#task#2 (cluster also covers that fixture's task#3 and bedrock-data-automation-runtime-untag-resource-tag-key-pattern#task#1).

## Evidence
Replay of trace set simparity-wire-aws-v1 (23 fixtures, 73 steps, 66 passed, 7 mismatched, score 90.4%). All four clusters are verdict=mismatch with stub_path empty and owned_by empty.

Cause 1 — fixture bedrock-data-automation-runtime-get-status-invocation-arn-length-bounds, step task#1, GetDataAutomationStatus, expected 400 / actual 400:
  $.__type: expected 'ValidationException', got 'ResourceNotFoundException'
  $.message: expected 'The provided ARN is invalid for the service region', got 'Data Automation Invocation ARN not found.'

Cause 2 — same fixture, step task#3, GetDataAutomationStatus, expected 400 / actual 400:
  $.message expected: "2 validation errors detected: Value at 'invocationArn' failed to satisfy constraint: Member must satisfy regular expression pattern: arn:aws(|-cn|-iso|-iso-[a-z]|-us-gov):bedrock:[a-zA-Z0-9-]*:[0-9]{12}:data-automation-invocation/[a-zA-Z0-9-_]+; Value at 'invocationArn' failed to satisfy constraint: Member must have length greater than or equal to 1"
  $.message actual:   "2 validation errors detected: Value at 'invocationArn' failed to satisfy constraint: Member must have length greater than or equal to 1; Value at 'invocationArn' failed to satisfy constraint: Member must satisfy regular expression pattern: arn:aws(|-cn|-iso|-iso-[a-z]|-us-gov):bedrock:[a-zA-Z0-9-]*:[0-9]{12}:data-automation-invocation/[a-zA-Z0-9-_]+"

Cause 3 — fixture bedrock-data-automation-runtime-invoke-sync-kms-encryption-context-pattern, steps task#1 and task#2, InvokeDataAutomation, expected 400 / actual 400:
  $.message expected: "1 validation error detected: Value at 'encryptionConfiguration.kmsEncryptionContext' failed to satisfy constraint: Map value must satisfy constraint: [Member must have length less than or equal to 2000, Member must have length greater than or equal to 1, Member must satisfy regular expression pattern: .*\\S.*]"
  $.message actual:   "1 validation error detected: Value at 'encryptionConfiguration.kmsEncryptionContext.sim2real-purpose' failed to satisfy constraint: Member must satisfy regular expression pattern: .*\\S.*"

Cause 4 — fixture bedrock-data-automation-runtime-untag-resource-tag-key-length-bounds, steps task#2 and task#3, plus bedrock-data-automation-runtime-untag-resource-tag-key-pattern step task#1, UntagResource, expected 400 / actual 400:
  $.message expected: "1 validation error detected: Value at 'tagKeys' failed to satisfy constraint: Member must satisfy constraint: [Member must have length less than or equal to 128, Member must have length greater than or equal to 1, Member must satisfy regular expression pattern: (?!aws:)[\\p{L}\\p{Z}\\p{N}_.:/=+\\-@]*]"
  $.message actual:   "1 validation error detected: Value at 'tagKeys.1.member' failed to satisfy constraint: Member must have length less than or equal to 128"

Model grounding (services/service-com-amazonaws-bedrockdataautomationruntime-amazonbedrockkeystoneruntimeservice/smithy-model/com-amazonaws-bedrockdataautomationruntime-amazonbedrockkeystoneruntimeservice.json): GetDataAutomationStatus.invocationArn @required @length(1..128) @pattern(arn:...data-automation-invocation/...), errors {ValidationException 400, ResourceNotFoundException 404}; EncryptionContextMap @length(1..10) with value EncryptionContextValue @length(1..2000) @pattern(^.*\S.*$); TagKeyList @length(0..200) with member TagKey @length(1..128) @pattern(^(?!aws:)[\p{L}\p{Z}\p{N}_.:/=+\-@]*$).

## Steps to Reproduce
1. git clone the repo and boot the emulator built from it.
2. Replay trace set simparity-wire-aws-v1.
3. Cause 1: call GetDataAutomationStatus with an invocationArn that satisfies the modeled pattern but whose region segment is not the region being served (fixture bedrock-data-automation-runtime-get-status-invocation-arn-length-bounds, step task#1). Observe 400 ResourceNotFoundException / "Data Automation Invocation ARN not found." where AWS returns 400 ValidationException / "The provided ARN is invalid for the service region".
4. Cause 2: call GetDataAutomationStatus with an empty invocationArn, violating both @length min 1 and the @pattern (same fixture, step task#3). Observe the two validation clauses emitted length-first instead of pattern-first.
5. Cause 3: call InvokeDataAutomation with encryptionConfiguration.kmsEncryptionContext containing an entry whose VALUE is whitespace-only, violating EncryptionContextValue's @pattern ^.*\S.*$ (fixture bedrock-data-automation-runtime-invoke-sync-kms-encryption-context-pattern, steps task#1/task#2). Observe the message path extended with the request's map key and only one constraint listed, instead of the map member path with the full bracketed "Map value must satisfy constraint: [...]" list.
6. Cause 4: call UntagResource with a tagKeys list whose second element exceeds TagKey's 128-character maximum (fixture bedrock-data-automation-runtime-untag-resource-tag-key-length-bounds, steps task#2/task#3), and again with an element that violates TagKey's pattern (fixture bedrock-data-automation-runtime-untag-resource-tag-key-pattern, step task#1). Observe the indexed 'tagKeys.1.member' path and the single-constraint clause, instead of the 'tagKeys' path with the full bracketed "Member must satisfy constraint: [...]" list.
