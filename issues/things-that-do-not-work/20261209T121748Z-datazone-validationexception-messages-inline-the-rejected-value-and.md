Issue-Source: trace-sweep-divergence
Issue-Trace: datazone-search-types-managed-catalog-in-new-domain
Issue-Step: task#5
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: datazone-search-types-managed-catalog-in-new-domain datazone-lineage-graph-query-upstream-of-run-output datazone-project-data-source-listing
Issue-Shape-Id: com.amazonaws.datazone#DataZone
Issue-Key: datazone|SearchTypes|4xx->4xx|$.message
Issue-Key: datazone|QueryGraph|4xx->4xx|$.message
Issue-Key: datazone|ListDataSources|4xx->4xx|$.message
Issue-Commit: 744953589f5915c04c9653917abcd2087aa01c72

# datazone ValidationException messages inline the rejected value and reorder enum value sets

> _Note: this issue was identified against the code base at commit `744953589f5915c04c9653917abcd2087aa01c72`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
SearchTypes

## Description
datazone's constraint-violation messages are built from a different template than the recorded service uses: the emulator inserts the rejected value and sorts enum value sets. Status (400) and error class (ValidationException) are already correct in all three clusters; only the message text diverges. 3 net-new causes are bundled here.

Cause 1 of 3 — SearchTypes rejects an out-of-range searchScope with the value inlined and the enum set re-ordered.
AWS: the recorded 400 message is "1 validation error detected: Value at 'searchScope' failed to satisfy constraint: Member must satisfy enum value set: [LINEAGE_NODE_TYPE, ASSET_TYPE, FORM_TYPE]". Fixed text: "<N> validation error detected: Value at '<member>' failed to satisfy constraint: Member must satisfy enum value set: [<values>]". Variable parts: the error count, the member name (searchScope) and the enum value list — which the recorded service emits in the model's declaration order (LINEAGE_NODE_TYPE, ASSET_TYPE, FORM_TYPE), not sorted. The rejected value does NOT appear.
Emulator: "1 validation error detected: Value 'TABLE_TYPE' at 'searchScope' failed to satisfy constraint: Member must satisfy enum value set: [ASSET_TYPE, FORM_TYPE, LINEAGE_NODE_TYPE]" — it adds "Value 'TABLE_TYPE' " and alphabetises the set.
Why: clients and conformance suites that match AWS's message text, and users reading the allowed-value list, see a different error than AWS produces.
Fix: the shared ValidationException message formatter (drop the value; emit enum members in model order).
Traces: datazone-search-types-managed-catalog-in-new-domain#task#5 (also #task#6).

Cause 2 of 3 — QueryGraph's length-constraint message inlines a rendered value.
AWS: the recorded 400 message is "1 validation error detected: Value at 'match' failed to satisfy constraint: Member must have length greater than or equal to 2" — fixed text with the member name and the limit from the model; no value.
Emulator: "1 validation error detected: Value '1 items' at 'match' failed to satisfy constraint: Member must have length greater than or equal to 2" — it inserts a synthesised "'1 items'" rendering.
Why: as cause 1; the synthesised rendering is not a form AWS ever emits.
Fix: same formatter (length-constraint branch).
Traces: datazone-lineage-graph-query-upstream-of-run-output#task#9.

Cause 3 of 3 — ListDataSources' range-constraint message inlines the value.
AWS: the recorded 400 message is "1 validation error detected: Value at 'maxResults' failed to satisfy constraint: Member must have value less than or equal to 50" — the member name and the modeled range max (50) are the variable parts; the rejected number does not appear.
Emulator: "1 validation error detected: Value '51' at 'maxResults' failed to satisfy constraint: Member must have value less than or equal to 50".
Why: as cause 1.
Fix: same formatter (range-constraint branch).
Traces: datazone-project-data-source-listing#task#8.

## Evidence
Replay of simparity-wire-aws-v1 — all three clusters match on status 400 and differ only in $.message.
- datazone-search-types-managed-catalog-in-new-domain#task#5 (SearchTypes, 2 affected): expected "...Value at 'searchScope'... enum value set: [LINEAGE_NODE_TYPE, ASSET_TYPE, FORM_TYPE]", got "...Value 'TABLE_TYPE' at 'searchScope'... enum value set: [ASSET_TYPE, FORM_TYPE, LINEAGE_NODE_TYPE]".
- datazone-lineage-graph-query-upstream-of-run-output#task#9 (QueryGraph): expected "Value at 'match' failed to satisfy constraint: Member must have length greater than or equal to 2", got "Value '1 items' at 'match' ...".
- datazone-project-data-source-listing#task#8 (ListDataSources): expected "Value at 'maxResults' failed to satisfy constraint: Member must have value less than or equal to 50", got "Value '51' at 'maxResults' ...". Model: ListDataSources maxResults range {min 1, max 50}.

## Steps to Reproduce
1. POST .../types-search with searchScope TABLE_TYPE and compare $.message with the recorded text (no inlined value; enum set in model order).
2. POST the lineage graph query with a single-element 'match' list and compare $.message.
3. GET .../data-sources?projectIdentifier=...&maxResults=51 and compare $.message.
4. Replay datazone-search-types-managed-catalog-in-new-domain step task#5 and the steps in trace_ids.
