Issue-Source: trace-sweep-divergence
Issue-Trace: codebuild-report-group-policy-length-bound
Issue-Step: task#2
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: codebuild-report-group-policy-length-bound build-batch-allowed-compute-type-member-length codebuild-start-build-batch-fleets-allowed-member-min-length codebuild-batch-get-build-batches-id-count-bounds codebuild-report-group-update-invalid-input
Issue-Shape-Id: com.amazonaws.codebuild#CodeBuild_20161006
Issue-Key: codebuild|PutResourcePolicy|4xx->4xx|$.message
Issue-Key: codebuild|StartBuildBatch|4xx->4xx|$.message
Issue-Key: codebuild|BatchGetBuildBatches|4xx->4xx|$.message
Issue-Key: codebuild|UpdateReportGroup|4xx->4xx|$.message
Issue-Commit: 5580c611ba45c8f94725b728563a29fb29c380e6

# CodeBuild validation messages interpolate the rejected value and report constraints at the wrong level

> _Note: this issue was identified against the code base at commit `5580c611ba45c8f94725b728563a29fb29c380e6`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
PutResourcePolicy

## Description
Four CodeBuild refusals use the right status (400) and error code (InvalidInputException) and the right constraint-report frame, but render the frame differently from AWS: AWS omits the rejected value for large/sensitive members and reports a list-size violation against the list, while the emulator always interpolates the value and sometimes attributes the failure to an individual element. The frame's fixed text is "1 validation error detected: Value <value-clause> at '<member-path>' failed to satisfy constraint: <constraint-phrase>"; the member path and constraint phrase are the requirement, and whether a value clause appears is itself part of AWS's rule.

Cause 1 of 4 — PutResourcePolicy echoes the rejected policy document.
AWS: Smithy: PutResourcePolicy.policy is required and targets NonEmptyString (@length min 1); modeled error InvalidInputException. Recorded behavior: AWS omits the value clause for this member — "1 validation error detected: Value at 'policy' failed to satisfy constraint: Member must have length greater than or equal to 1".
Emulator: "1 validation error detected: Value '' at 'policy' failed to satisfy constraint: Member must have length greater than or equal to 1" — it inserts the value.
Why: AWS deliberately does not echo policy documents back in error text; a client (or a test) comparing the message sees a mismatch, and for a non-empty rejected policy the emulator would echo the whole document into an error string and a log.
Fix: PutResourcePolicy's validation / the constraint-message renderer — suppress the value clause for this member.
Traces: codebuild-report-group-policy-length-bound#task#2 (cluster also covers #task#7).

Cause 2 of 4 — UpdateReportGroup echoes the over-long tag key.
AWS: Smithy: UpdateReportGroup.tags targets TagList (@length min 0, max 50) of Tag, whose key is length-bounded at 127. Recorded behavior: AWS omits the value clause — "1 validation error detected: Value at 'tags.1.member.key' failed to satisfy constraint: Member must have length less than or equal to 127". The member path (with the offending element's index) and the limit are fixed by the model; the value is not reproduced.
Emulator: the same sentence with the entire 128-character key interpolated as "Value '<key>' at 'tags.1.member.key' ...".
Why: as cause 1 — the message does not match AWS's, and an over-long value is reflected back into the error.
Fix: UpdateReportGroup's validation / the same constraint-message renderer.
Traces: codebuild-report-group-update-invalid-input#task#2.

Cause 3 of 4 — StartBuildBatch reports an empty computeTypesAllowed list as an element violation.
AWS: Smithy: StartBuildBatch.buildBatchConfigOverride -> ProjectBuildBatchConfig.restrictions -> BatchRestrictions.computeTypesAllowed targets ComputeTypesAllowed (list of NonEmptyString @length min 1). Recorded behavior: AWS attributes the failure to the list member itself and nests the element rule — "1 validation error detected: Value '[]' at 'buildBatchConfigOverride.restrictions.computeTypesAllowed' failed to satisfy constraint: Member must satisfy constraint: [Member must have length greater than or equal to 1]" — i.e. the member path is the list, the value clause is the list's rendering, and the element constraint appears bracketed.
Emulator: it reports an element path instead — "Value '' at 'buildBatchConfigOverride.restrictions.computeTypesAllowed.1.member' failed to satisfy constraint: Member must have length greater than or equal to 1" — naming element 1 of a list that has no elements.
Why: the message points a client at a non-existent element rather than at the empty list, so the field it is told to fix is not the field at fault.
Fix: StartBuildBatch's validation / the constraint-message renderer — a list-level failure must be reported against the list path with the nested element rule.
Traces: build-batch-allowed-compute-type-member-length#task#4 (cluster also covers codebuild-start-build-batch-fleets-allowed-member-min-length#task#2).

Cause 4 of 4 — BatchGetBuildBatches renders the over-long ids list differently.
AWS: Smithy: BatchGetBuildBatches.ids targets BuildBatchIds (@length min 0, max 100). Recorded behavior: the refusal is the constraint-report frame whose value clause is the full comma-separated rendering of the submitted id list, reported at the 'ids' member with the max-100 constraint phrase.
Emulator: its message does not match that rendering.
Why: a client comparing the documented refusal text for an over-sized batch does not match it; the status and error code are right, so only the text is wrong.
Fix: BatchGetBuildBatches' validation / the constraint-message renderer — report the list-size violation at 'ids' with the list's value clause as AWS renders it.
Traces: codebuild-batch-get-build-batches-id-count-bounds#task#3 (cluster also covers #task#4).

## Evidence
Cluster 29: expected $.message "1 validation error detected: Value at 'policy' failed to satisfy constraint: Member must have length greater than or equal to 1", got "... Value '' at 'policy' ...". Cluster 33: expected "Value at 'tags.1.member.key' failed to satisfy constraint: Member must have length less than or equal to 127", got the same with the 128-char 'kkkk...' key interpolated. Cluster 1: expected "Value '[]' at 'buildBatchConfigOverride.restrictions.computeTypesAllowed' failed to satisfy constraint: Member must satisfy constraint: [Member must have length greater than or equal to 1]", got "Value '' at 'buildBatchConfigOverride.restrictions.computeTypesAllowed.1.member' failed to satisfy constraint: Member must have length greater than or equal to 1". Cluster 12: expected the constraint report whose value clause enumerates the whole submitted ids list at 'ids'; the emulator's $.message diverges from it. All four are expected_status 400 / actual_status 400 with $.message the only diverging key.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the wire corpus (trace set simparity-wire-aws-v1).
2. PutResourcePolicy with policy="" (codebuild-report-group-policy-length-bound#task#2) — the message must omit the value clause.
3. UpdateReportGroup with a tag key of 128 characters (codebuild-report-group-update-invalid-input#task#2) — the message must omit the key.
4. StartBuildBatch with buildBatchConfigOverride.restrictions.computeTypesAllowed=[] (build-batch-allowed-compute-type-member-length#task#4) — the message must name the list path, not element 1.
5. BatchGetBuildBatches with more than 100 ids (codebuild-batch-get-build-batches-id-count-bounds#task#3) — compare $.message to the recorded list-size constraint report.
