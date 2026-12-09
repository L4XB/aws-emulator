Issue-Source: trace-sweep-divergence
Issue-Trace: data-quality-result-v2-result-id-bounds
Issue-Step: task#2
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: data-quality-result-v2-result-id-bounds glue-custom-entity-batch-read-name-list-bounds glue-custom-entity-type-regex-and-bound-validation glue-data-quality-batch-result-id-bounds glue-dev-endpoint-update-public-key-bound glue-get-security-configuration-refuses-invalid-name glue-get-security-configurations-refuses-bad-page-input glue-create-script-refuses-malformed-dag
Issue-Shape-Id: com.amazonaws.glue#AWSGlue
Issue-Key: glue|GetDataQualityResultV2|4xx->4xx|$.Message
Issue-Key: glue|GetDataQualityResultV2|4xx->4xx|$.__type
Issue-Key: glue|BatchGetCustomEntityTypes|4xx->4xx|$.message
Issue-Key: glue|CreateCustomEntityType|4xx->4xx|$.message
Issue-Key: glue|BatchGetDataQualityResult|4xx->4xx|$.__type
Issue-Key: glue|BatchGetDataQualityResult|4xx->4xx|$.message
Issue-Key: glue|UpdateDevEndpoint|4xx->4xx|$.Message
Issue-Key: glue|UpdateDevEndpoint|4xx->4xx|$.__type
Issue-Key: glue|GetSecurityConfiguration|4xx->4xx|$.Message
Issue-Key: glue|GetSecurityConfiguration|4xx->4xx|$.__type
Issue-Key: glue|GetSecurityConfigurations|4xx->2xx|$.Message
Issue-Key: glue|GetSecurityConfigurations|4xx->2xx|$.__type
Issue-Key: glue|GetSecurityConfigurations|4xx->2xx|status
Issue-Key: glue|GetSecurityConfigurations|4xx->4xx|$.Message
Issue-Key: glue|GetSecurityConfigurations|4xx->4xx|$.__type
Issue-Key: glue|CreateScript|4xx->4xx|$.message
Issue-Commit: 883cea5e8fbb1385127212fc92704fef00005093

# Glue constraint-bound refusals answer ValidationException and omit the offending value

> _Note: this issue was identified against the code base at commit `883cea5e8fbb1385127212fc92704fef00005093`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetDataQualityResultV2

## Description
Nine causes, all one shared fault: when a request violates a modelled constraint (@length / @range / enum), Glue's shared constraint pre-validator answers HTTP 400 with __type "InvalidInputException" and a capital-M "Message" holding the standard AWS constraint sentence, which QUOTES the offending value. The emulator instead answers __type "ValidationException", frequently with a lowercase "message" key, and when it does emit the sentence it drops the `Value '<v>'` clause; in two cases it does not refuse at all.

AWS (general rule): status 400, __type "InvalidInputException" (Smithy: com.amazonaws.glue#InvalidInputException, errorKind client, httpError 400, member `Message`; it is bound to every operation below). The message template is fixed text with request-derived variables:
  "<N> validation error detected: Value '<the value or list as submitted>' at '<lowerCamel member name>' failed to satisfy constraint: Member must have length less than or equal to <max>"
and its siblings "Member must have length greater than or equal to <min>", "Member must have value less than or equal to <max>", "Member must have value greater than or equal to <min>", "Member must satisfy enum value set: [<values>]". Fixed text = "validation error detected:", "at", "failed to satisfy constraint: Member must ..."; variable = N, the submitted value, the member name, and the bound. Error class and message are requirements; only the submitted value and bound come from the request/model.

Emulator (general): __type "ValidationException" (not a Glue-modelled error at all), and either `Message` absent entirely or a lowercase `message` carrying a value-less abbreviation ("Value at 'names' failed to satisfy ...").

Why: a client that switches on __type never sees InvalidInputException, so AWS SDK error-type handling and retry/branching on Glue's modelled error set breaks; and operators lose the offending value, which is the only part of the message that identifies what to fix.

Fix: the shared Glue constraint-validation layer that renders 400s — it must emit the InvalidInputException shape with capital-M `Message` and interpolate the submitted value, member name and bound; the per-operation input validators must also run for the two operations that answer 200.

Cause 1 of 9: GetDataQualityResultV2 ResultId over @length max 255 (Smithy: GetDataQualityResultV2.ResultId @length min 1 max 255, required). Expected 400 InvalidInputException + "1 validation error detected: Value '<resultId>' at 'resultId' failed to satisfy constraint: Member must have length less than or equal to 255"; emulator answered 400 ValidationException with NO Message. Trace: data-quality-result-v2-result-id-bounds#task#2.
Cause 2 of 9: BatchGetCustomEntityTypes Names over bound 50 — message present but the submitted list is dropped ("Value at 'names' ..." instead of "Value '[unknown-pattern-00, ...]' at 'names' ..."). Trace: glue-custom-entity-batch-read-name-list-bounds#task#2.
Cause 3 of 9: CreateCustomEntityType ContextWords over bound 20 (Smithy: ContextWords @length min 1 max 20) — same dropped-value defect. Trace: glue-custom-entity-type-regex-and-bound-validation#task#3.
Cause 4 of 9: BatchGetDataQualityResult ResultIds over bound 100 — __type ValidationException and the sentence is delivered under lowercase `message` where AWS uses `Message`. Trace: glue-data-quality-batch-result-id-bounds#task#2.
Cause 5 of 9: UpdateDevEndpoint AddPublicKeys over bound 5 — 400 ValidationException with no Message. Trace: glue-dev-endpoint-update-public-key-bound#task#2.
Cause 6 of 9: GetSecurityConfiguration Name below @length min 1 — expected "1 validation error detected: Value '' at 'name' failed to satisfy constraint: Member must have length greater than or equal to 1"; got ValidationException, no Message. Trace: glue-get-security-configuration-refuses-invalid-name#task#3.
Cause 7 of 9: GetSecurityConfigurations MaxResults above the recorded upper bound is NOT refused — expected 400 InvalidInputException "1 validation error detected: Value '201' at 'maxResults' failed to satisfy constraint: Member must have value less than or equal to 200" (recorded behavior; the on-disk model's PageSize @range is min 1 max 1000, so the recording pins AWS's effective bound for this operation), emulator answered 200. Trace: glue-get-security-configurations-refuses-bad-page-input#task#2.
Cause 8 of 9: GetSecurityConfigurations MaxResults=0 — correct 400 but ValidationException and no Message where AWS sends "... Value '0' at 'maxResults' failed to satisfy constraint: Member must have value greater than or equal to 1". Trace: glue-get-security-configurations-refuses-bad-page-input#task#4.
Cause 9 of 9: CreateScript Language enum refusal names the wrong value set — AWS: "1 validation error detected: Value 'RUBY' at 'language' failed to satisfy constraint: Member must satisfy enum value set: [SCALA, SQL, PYTHON]"; emulator renders "[SCALA, PYTHON]" (recorded behavior; the on-disk model's Language enum lists only PYTHON and SCALA, so the recording pins the set AWS actually reports). Trace: glue-create-script-refuses-malformed-dag#task#4.

## Evidence
Cause 1: expected 400 {__type: InvalidInputException, Message: "1 validation error detected: Value 'dqresult-000...0' at 'resultId' failed to satisfy constraint: Member must have length less than or equal to 255"}; actual 400 {__type: ValidationException}, $.Message missing.
Cause 2: $.message expected "1 validation error detected: Value '[unknown-pattern-00, ... unknown-pattern-50]' at 'names' failed to satisfy constraint: Member must have length less than or equal to 50"; actual "1 validation error detected: Value at 'names' failed to satisfy constraint: Member must have length less than or equal to 50".
Cause 3: $.message expected "... Value '[term00, ... term20]' at 'contextWords' ... less than or equal to 20"; actual "... Value at 'contextWords' ...".
Cause 4: $.__type expected InvalidInputException, actual ValidationException; $.message unexpectedly present with "1 validation error detected: Value at 'resultIds' failed to satisfy constraint: Member must have length less than or equal to 100".
Cause 5: $.__type InvalidInputException -> ValidationException; $.Message missing (expected the addPublicKeys length-5 sentence quoting all six keys).
Cause 6: $.__type InvalidInputException -> ValidationException; $.Message missing (expected the 'name' length>=1 sentence).
Cause 7: status expected 400, got 200; $.__type and $.Message both missing.
Cause 8: $.__type InvalidInputException -> ValidationException; $.Message missing (expected the maxResults >=1 sentence).
Cause 9: $.message enum set rendered "[SCALA, PYTHON]" where AWS renders "[SCALA, SQL, PYTHON]".

## Steps to Reproduce
Replay the wire corpus (trace set simparity-wire-aws-v1) against the emulator and inspect these steps: data-quality-result-v2-result-id-bounds#task#2; glue-custom-entity-batch-read-name-list-bounds#task#2; glue-custom-entity-type-regex-and-bound-validation#task#3; glue-data-quality-batch-result-id-bounds#task#2; glue-dev-endpoint-update-public-key-bound#task#2; glue-get-security-configuration-refuses-invalid-name#task#3; glue-get-security-configurations-refuses-bad-page-input#task#2 and #task#4; glue-create-script-refuses-malformed-dag#task#4. Each sends a request that violates one modelled bound and compares the 400 body's __type and Message against the recording.
