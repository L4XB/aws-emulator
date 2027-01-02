Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: bcm-data-exports.tag-resource-key-over-128-characters-rejected
Issue-Shape-Id: com.amazonaws.bcmdataexports#AWSBillingAndCostManagementDataExports
Issue-Key: bcm-data-exports.tag-resource-key-over-128-characters-rejected|run#13|AssertionError|assert got == expected, f"a {len(too_long)}-character key gave {got!r}, expected {expected!r}"
Issue-Finder-Service: com.amazonaws.bcmdataexports#AWSBillingAndCostManagementDataExports
Issue-Trace-Services: com.amazonaws.bcmdataexports#AWSBillingAndCostManagementDataExports
Issue-Commit: 9105c86493a434702ed47fd7c44d82fd4efbcb31

# bcm-data-exports TagResource: key-length ValidationException message interpolates the offending tag key, which AWS omits for the resourceTags.<n>.member.key path

> _Note: this issue was identified against the code base at commit `9105c86493a434702ed47fd7c44d82fd4efbcb31`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
TagResource

## Description
Cause 1 of 1: TagResource's length-constraint refusal for an over-long tag key renders the AWS message form with a quoted rejected value inserted, where AWS emits the value-less form for this member path.

AWS: Smithy (com.amazonaws.bcmdataexports) models TagResource input as {ResourceArn required -> Arn @length 20..2048, ResourceTags required -> ResourceTagList @length 0..200} and ResourceTag.Key required -> ResourceTagKey @length min 1 max 128 (ResourceTag.Value @length 0..256); TagResource declares ValidationException with errorKind client / httpError 400 (Message -> GenericString @length 0..1024). The model states the bound and the error but not the message wording, so for the wording this is recorded behavior only: a TagResource whose ResourceTags list carries a key one character over the bound is refused with HTTP 400, error code ValidationException and the message "1 validation error detected: Value at '<path>' failed to satisfy constraint: Member must have length less than or equal to <max>". Its FIXED text is "1 validation error detected: Value at '", "' failed to satisfy constraint: Member must have length less than or equal to "; its VARIABLE parts are the member path, built from the request as resourceTags.<1-based index of the offending entry in ResourceTags>.member.key, and the modeled maximum (128, from the model). For this member AWS does NOT quote the rejected value — there is no "Value '<key>' at ..." segment. The refused request applies none of its tags, and the same request with a key exactly at the bound is accepted.

Emulator: status (400) and error code (ValidationException) are correct, but the message inserts the caller's key verbatim between "Value" and "at": "1 validation error detected: Value '<the over-long key>' at 'resourceTags.2.member.key' failed to satisfy constraint: Member must have length less than or equal to 128". Only the quoted-value segment diverges; count, path and bound match. (The rest of the check passes: the refusal is atomic and the at-bound key is accepted.)

Why: the error message is part of the contract. A client that matches, logs, asserts on or renders the refusal text sees a string AWS never produces, so tag-management code and tests that pass against the emulator diverge against real AWS. Echoing an unvalidated caller-supplied tag key back into the message also reflects request input into logs and can push Message toward its modeled 1024-character bound for keys near the limit.

Note: fixed issue 20261229T155400Z-bcm-data-exports-tagresource-50-tag-per-resource.md claimed to fix exactly this cause (its Cause 2) against the same check; its Cause 1 (the 50-tag ceiling) no longer fails, but this message cause is still present in the current checkout, so it is re-filed here grounded in the current failing check. Open issue 20270101T164701Z-bcm-data-exports-length-constraint-validationexception-message-omits.md describes the OPPOSITE direction for a top-level scalar member (GetExecution.executionId, where AWS DOES quote the value); both must hold at once, so the formatter needs a per-path rule, not a global one.

Fix: the constraint-violation message formatter used by bcm-data-exports' TagResource input validation (the shared validation-message component this service's handlers call) must emit the value-less "Value at '<path>'" form for a collection-member path such as resourceTags.<n>.member.key, interpolating only the member path (from the request's 1-based entry index) and the modeled bound, while leaving the quoted-value form intact where AWS emits it for top-level scalar members.

Traces: behavioral check bcm-data-exports.tag-resource-key-over-128-characters-rejected.

## Evidence
Check bcm-data-exports.tag-resource-key-over-128-characters-rejected, [mismatch].
Request: TagResource(ResourceArn=<export arn>, ResourceTags=[{'Key':'region-team','Value':'west'}, {'Key':'k'*129,'Value':'over'}]).
Expected (code, message, status): ('ValidationException', "1 validation error detected: Value at 'resourceTags.2.member.key' failed to satisfy constraint: Member must have length less than or equal to 128", 400).
Actual (emulator): ('ValidationException', "1 validation error detected: Value 'kkkk…kkk' at 'resourceTags.2.member.key' failed to satisfy constraint: Member must have length less than or equal to 128", 400) — the 129 'k's of the request echoed between "Value " and " at".
Delta: the single-quoted rejected-value segment after "Value" is present where AWS has none. Status, error code, member path and bound all match. The 'kkkk…' run is this run's request value filling the variable slot, not part of the required text; the required text is the value-less form above with the path and bound interpolated.
Smithy support: TagResource.ResourceTags -> ResourceTagList @length 0..200; ResourceTag.Key required @length 1..128; TagResource errors include ValidationException (client, httpError 400).

## Steps to Reproduce
1. Boot the emulator from this checkout and run behavioral check bcm-data-exports.tag-resource-key-over-128-characters-rejected.
2. CreateExport with a valid S3 destination and one ResourceTag, and wait until ListTagsForResource lists it.
3. Call TagResource(ResourceArn=<export arn>, ResourceTags=[{'Key':'region-team','Value':'west'}, {'Key':'k'*129,'Value':'over'}]).
4. Compare the ValidationException Message with "1 validation error detected: Value at 'resourceTags.2.member.key' failed to satisfy constraint: Member must have length less than or equal to 128"; the emulator inserts "'<the 129-character key>' " after "Value".
5. Confirm the neighbours that must keep passing: the refused request applied no tag (ListTagsForResource still lists only the original tag), and the same request with a 128-character key is accepted.
