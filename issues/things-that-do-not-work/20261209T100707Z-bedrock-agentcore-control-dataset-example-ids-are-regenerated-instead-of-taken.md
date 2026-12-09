Issue-Source: trace-sweep-divergence
Issue-Trace: bedrock-agentcore-control-dataset-draft-examples-add-list-delete
Issue-Step: task#3
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: bedrock-agentcore-control-dataset-draft-examples-add-list-delete bedrock-agentcore-control-dataset-examples-update-in-place bedrock-agentcore-control-dataset-published-versions-newest-first bedrock-agentcore-control-dataset-version-publish-freezes-examples
Issue-Shape-Id: com.amazonaws.bedrockagentcorecontrol#AmazonBedrockAgentCoreControl
Issue-Key: bedrock-agentcore-control|AddDatasetExamples|2xx->2xx|$.exampleIds[*]
Issue-Key: bedrock-agentcore-control|AddDatasetExamples|2xx->2xx|$.updatedAt
Issue-Key: bedrock-agentcore-control|ListDatasetExamples|2xx->2xx|$.examples[*]
Issue-Key: bedrock-agentcore-control|ListDatasetVersions|2xx->2xx|$.versions[*].createdAt
Issue-Key: bedrock-agentcore-control|ListDatasetVersions|2xx->2xx|$.versions[*].datasetVersion
Issue-Key: bedrock-agentcore-control|ListDatasetVersions|2xx->2xx|$.versions[*].exampleCount
Issue-Key: bedrock-agentcore-control|ListDatasetVersions|2xx->2xx|$.versions[*].exampleCountByField.turns
Issue-Commit: 457cf64e1bf9bb740504a580680eecf9f9caff1d

# Dataset example ids are regenerated instead of taken from the source, and versions list oldest-first

> _Note: this issue was identified against the code base at commit `457cf64e1bf9bb740504a580680eecf9f9caff1d`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
AddDatasetExamples

## Description
5 causes on the dataset example/version surface. Four share one root cause — the identity assigned to an added example — and the fifth is the ordering of the versions listing.

Cause 1 of 5: AddDatasetExamples mints a UUID instead of using the example's own id from the source.
AWS: Smithy: AddDatasetExamplesResponse.exampleIds (ExampleIdList) is required; the recording shows AWS returning the SCENARIO IDS carried by the submitted examples (for the recorded request, the two scenario_id values from the source payload) rather than freshly generated identifiers. Recorded behavior only for the derivation rule: the example id is the scenario id supplied in the source when one is present.
Emulator: 202 with $.exampleIds entries as freshly minted UUIDs, unrelated to the submitted scenario ids (and $.updatedAt at microsecond precision).
Why: a client that adds examples keyed by its own scenario ids cannot address, update or delete them afterwards — the ids it holds are not the ids the service recorded, and the returned UUIDs are not stable across environments.
Fix: the AddDatasetExamples handler's example-id assignment (derive from the source example's scenario id) and the dataset example state.
Traces: bedrock-agentcore-control-dataset-draft-examples-add-list-delete#task#3.

Cause 2 of 5: AddDatasetExamples on a published-version dataset, same id substitution.
AWS: as cause 1 — the submitted scenario id becomes the example id.
Emulator: 202 with a UUID in $.exampleIds[0] in place of the submitted scenario id; $.updatedAt at microsecond precision.
Fix: as cause 1.
Traces: bedrock-agentcore-control-dataset-published-versions-newest-first#task#6.

Cause 3 of 5: ListDatasetExamples returns examples whose exampleId and scenario_id disagree.
AWS: the recording shows each listed example carrying exampleId EQUAL to its scenario_id, so the two fields always agree.
Emulator: 200 where, for examples added inline, exampleId is a minted UUID while scenario_id keeps the submitted value — and for the example added at create time the reverse, so the pair never matches the recorded element.
Why: a client that correlates listed examples with the ids AddDatasetExamples returned, or with its own scenario catalogue, matches nothing.
Fix: the dataset example state (store one identity) and the ListDatasetExamples projection.
Traces: bedrock-agentcore-control-dataset-draft-examples-add-list-delete#task#5.

Cause 4 of 5: ListDatasetExamples after a delete, same identity divergence on the surviving examples.
Emulator: 200 with the same exampleId/scenario_id disagreement on the two remaining examples.
Fix: as cause 3.
Traces: bedrock-agentcore-control-dataset-draft-examples-add-list-delete#task#8.

Cause 5 of 5: ListDatasetVersions returns published versions oldest-first.
AWS: Smithy: ListDatasetVersions returns versions: DatasetVersionSummaryList (required), each with datasetVersion, exampleCount, exampleCountByField and createdAt. The recording shows the list ordered NEWEST FIRST — the highest datasetVersion at index 0, with its own exampleCount (the fixture is named for that contract: dataset-published-versions-newest-first).
Emulator: 200 with the versions in ascending order, so $.versions[0] is version 1 and $.versions[1] is version 2, and each element's exampleCount / exampleCountByField travels with the wrong position.
Why: a client that reads $.versions[0] to find the latest published version — the common idiom for a newest-first listing — pins itself to the OLDEST version and evaluates against a stale snapshot.
Fix: the ListDatasetVersions handler's ordering of the versions list (descending by version).
Traces: bedrock-agentcore-control-dataset-published-versions-newest-first#task#10.

## Evidence
Replay of simparity-wire-aws-v1. AddDatasetExamples 202: `$.exampleIds[0]: value_mismatch (expected 'address-change', got '977f8048-dbd0-4bf8-8d39-3aeb6b4f25b3')` and `$.exampleIds[1]: value_mismatch (expected 'statement-copy', got 'a6536304-...')` — the expected values are the scenario ids submitted in the request; likewise `expected 'case-two'` on the published-version fixture. ListDatasetExamples 200: each element diverges as `missing`/`extra` because exampleId and scenario_id disagree, e.g. expected {'exampleId': 'card-freeze', 'scenario_id': 'card-freeze', ...} versus got {'scenario_id': 'card-freeze', 'exampleId': 'f9df8f43-...'}. ListDatasetVersions 200: `$.versions[0].datasetVersion: value_mismatch (expected '2', got '1')`, `$.versions[0].exampleCount: value_mismatch (expected 2, got 1)`, `$.versions[1].datasetVersion: value_mismatch (expected '1', got '2')`, `$.versions[1].exampleCount: value_mismatch (expected 1, got 2)` — the two elements are transposed.

## Steps to Reproduce
1. Boot the emulator from this checkout.
2. Replay bedrock-agentcore-control-dataset-draft-examples-add-list-delete step task#3 — $.exampleIds contains UUIDs rather than the submitted scenario ids.
3. Continue to task#5 and task#8 — each listed example's exampleId disagrees with its scenario_id.
4. Replay bedrock-agentcore-control-dataset-published-versions-newest-first step task#6 — same id substitution; then step task#10 — $.versions[0] is version 1, not the newest version 2.
