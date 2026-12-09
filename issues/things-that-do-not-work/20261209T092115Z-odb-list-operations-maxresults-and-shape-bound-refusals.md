Issue-Source: trace-sweep-divergence
Issue-Trace: odb-list-autonomous-database-peers-unknown-database
Issue-Step: task#3
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: odb-list-autonomous-database-peers-unknown-database odb-list-autonomous-databases-paging-bounds odb-list-db-nodes-unknown-parent odb-list-exadb-vm-clusters-max-results-below-minimum odb-list-exascale-storage-vaults-max-results-above-maximum odb-list-flex-components-input-bounds odb-list-gi-versions-input-bounds odb-list-operations-reject-out-of-range-paging
Issue-Shape-Id: com.amazonaws.odb#Odb
Issue-Key: odb|ListAutonomousDatabasePeers|4xx->4xx|$.message
Issue-Key: odb|ListAutonomousDatabases|4xx->4xx|$.message
Issue-Key: odb|ListDbNodes|4xx->4xx|$.message
Issue-Key: odb|ListExadbVmClusters|4xx->4xx|$.message
Issue-Key: odb|ListExascaleDbStorageVaults|4xx->4xx|$.message
Issue-Key: odb|ListFlexComponents|4xx->4xx|$.message
Issue-Key: odb|ListGiVersions|4xx->4xx|$.message
Issue-Key: odb|ListCloudExadataInfrastructures|4xx->4xx|$.message
Issue-Key: odb|ListOdbNetworks|4xx->4xx|$.message
Issue-Commit: 2e7e466d433060585e16a01326de041d1f31e661

# odb list operations: maxResults and shape bound refusals also echo the rejected value (nine further operations)

> _Note: this issue was identified against the code base at commit `2e7e466d433060585e16a01326de041d1f31e661`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListAutonomousDatabasePeers

## Description
9 causes. Same renderer defect as the bundle titled "odb paging and identifier bound refusals echo the rejected value into the clause AWS leaves out", on nine further odb operations that that bundle's ten-cause cap could not carry; both must be closed. odb refuses an out-of-bounds `maxResults` (or an over-long `shape`) with the right class and status (HTTP 400 / ValidationException) but renders the clause with the rejected value interpolated and the preamble's noun inflected.

AWS: Smithy com.amazonaws.odb#ValidationException (errorKind client, httpError 400). Constraints from the model: `maxResults` @range min 1 max 1000 on the paginated list operations (cited: ListAutonomousDatabases.maxResults range {min:1,max:1000}, ListAutonomousDatabaseBackups.maxResults range {min:1,max:1000}); ListGiVersions.shape @length max 255. Recorded AWS message templates:
  range min: "<N> validation error(s) detected: Value at '<member>' failed to satisfy constraint: Member must have value greater than or equal to <min>"
  range max: "<N> validation error(s) detected: Value at '<member>' failed to satisfy constraint: Member must have value less than or equal to <max>"
  length max: "<N> validation error(s) detected: Value at '<member>' failed to satisfy constraint: Member must have length less than or equal to <max>"
Fixed text: "validation error(s) detected: ", "Value at '", "' failed to satisfy constraint: Member must have value/length greater/less than or equal to ". Variable parts: <N> (clause count), <member> (member name from the request), <min>/<max> (the bound from the model). The rejected value is not in the template. Recorded status 400, error ValidationException.
Emulator: emits "<N> validation error detected: Value '<rejected value>' at '<member>' failed to satisfy constraint: ..." — one wrong preamble and one inserted value fragment per clause.
Why: every paginated odb list surface returns a refusal whose text does not match AWS's, so a client that keys on AWS's wording when it trims a page size (or an over-long shape filter) treats a well-understood 400 as an unknown failure; and the emulator's body contains caller input AWS's body never carries.
Fix: the shared Smithy constraint-validation message renderer the odb crate's generated input validation dispatches into — the same single renderer serves all nine operations below, so one correction covers them. Restrict value interpolation to the null-required clause and emit the literal "validation error(s) detected".

Cause 1 of 9: ListAutonomousDatabasePeers, maxResults 1001 > @range max 1000. Fixture odb-list-autonomous-database-peers-unknown-database, step task#3.
Cause 2 of 9: ListAutonomousDatabases, maxResults 0 < @range min 1. Fixture odb-list-autonomous-databases-paging-bounds, step task#1.
Cause 3 of 9: ListDbNodes, maxResults 0 < @range min 1. Fixture odb-list-db-nodes-unknown-parent, step task#4.
Cause 4 of 9: ListExadbVmClusters, maxResults 0 < @range min 1. Fixture odb-list-exadb-vm-clusters-max-results-below-minimum, step task#1.
Cause 5 of 9: ListExascaleDbStorageVaults, maxResults 1001 > @range max 1000. Fixture odb-list-exascale-storage-vaults-max-results-above-maximum, step task#1.
Cause 6 of 9: ListFlexComponents, maxResults 0 < @range min 1. Fixture odb-list-flex-components-input-bounds, step task#1.
Cause 7 of 9: ListGiVersions, shape above @length max 255. Fixture odb-list-gi-versions-input-bounds, step task#1.
Cause 8 of 9: ListCloudExadataInfrastructures, maxResults 0 < @range min 1. Fixture odb-list-operations-reject-out-of-range-paging, step task#1.
Cause 9 of 9: ListOdbNetworks, maxResults 0 < @range min 1. Fixture odb-list-operations-reject-out-of-range-paging, step task#5.

## Evidence
All nine: expected status 400, actual status 400; divergence confined to $.message.

Representative (ListAutonomousDatabasePeers, odb-list-autonomous-database-peers-unknown-database#task#3):
  expected: "1 validation error(s) detected: Value at 'maxResults' failed to satisfy constraint: Member must have value less than or equal to 1000"
  actual:   "1 validation error detected: Value '1001' at 'maxResults' failed to satisfy constraint: Member must have value less than or equal to 1000"

Length example (ListGiVersions, odb-list-gi-versions-input-bounds#task#1):
  expected: "1 validation error(s) detected: Value at 'shape' failed to satisfy constraint: Member must have length less than or equal to 255"
  actual:   "1 validation error detected: Value 'YYYY...Y' at 'shape' failed to satisfy constraint: Member must have length less than or equal to 255"

The bound and member name are correct in all nine; the diff is always the inflected preamble plus the inserted "'<value>' " fragment. Smithy citation: ListAutonomousDatabases.maxResults range {min:1,max:1000}; ValidationException httpError 400.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the odb wire corpus.
2. Call ListAutonomousDatabasePeers with maxResults=1001 (or any of the eight other operations under Traces with maxResults=0/1001, or ListGiVersions with a `shape` longer than 255 characters).
3. Observe the HTTP 400 ValidationException message carries "validation error detected" and a "Value '<rejected value>' at" prefix, where AWS returns "validation error(s) detected" and a bare "Value at" prefix.
