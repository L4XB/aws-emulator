Issue-Source: trace-sweep-divergence
Issue-Trace: odb-autonomous-database-versions-listing-refusal
Issue-Step: task#1
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: odb-autonomous-database-versions-listing-refusal odb-autonomous-virtual-machines-listing-refusal odb-autonomous-vm-cluster-read-refusal odb-database-and-server-lookups-reject-malformed-ids odb-db-server-read-input-validation odb-get-db-node-unknown-parent odb-list-operations-reject-out-of-range-paging odb-db-system-shapes-list-input-validation odb-get-autonomous-database-backup-unknown-id odb-get-cloud-vm-cluster-unknown-id odb-list-autonomous-database-clones-unknown-database
Issue-Shape-Id: com.amazonaws.odb#Odb
Issue-Key: odb|ListAutonomousDatabaseVersions|4xx->4xx|$.message
Issue-Key: odb|ListAutonomousVirtualMachines|4xx->4xx|$.message
Issue-Key: odb|GetCloudAutonomousVmCluster|4xx->4xx|$.message
Issue-Key: odb|GetDbServer|4xx->4xx|$.message
Issue-Key: odb|GetDbNode|4xx->4xx|$.message
Issue-Key: odb|ListDbServers|4xx->4xx|$.message
Issue-Key: odb|ListDbSystemShapes|4xx->4xx|$.message
Issue-Key: odb|GetAutonomousDatabaseBackup|4xx->4xx|$.message
Issue-Key: odb|GetCloudVmCluster|4xx->4xx|$.message
Issue-Key: odb|ListAutonomousDatabaseClones|4xx->4xx|$.message
Issue-Commit: 2e7e466d433060585e16a01326de041d1f31e661

# odb paging and identifier bound refusals echo the rejected value into the clause AWS leaves out

> _Note: this issue was identified against the code base at commit `2e7e466d433060585e16a01326de041d1f31e661`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListAutonomousDatabaseVersions

## Description
10 causes. For a @range or @length violation odb returns the right class and status (HTTP 400 / ValidationException) but renders a clause shape AWS does not use: it interpolates the rejected value into the clause. AWS's @range/@length clause names only the member, not its value — it is "Value at '<member>' failed to satisfy constraint: ...". The emulator emits "Value '<rejected value>' at '<member>' failed to satisfy constraint: ...". (AWS DOES write "Value null at '<member>'" for a null required member — that is the one case where a value appears — so the renderer is applying the null form's shape to every constraint.) The same clusters also carry the wrong preamble: AWS's literal "validation error(s) detected: " versus the emulator's inflected "validation error detected: ".

AWS: Smithy com.amazonaws.odb#ValidationException (errorKind client, httpError 400). Constraints cited from the model: ListAutonomousDatabaseVersions/ListAutonomousVirtualMachines/ListDbServers/ListDbSystemShapes/ListAutonomousDatabaseClones `maxResults` @range min 1 max 1000 (e.g. ListAutonomousDatabases.maxResults range {min:1,max:1000}); GetCloudAutonomousVmCluster.cloudAutonomousVmClusterId, GetCloudVmCluster.cloudVmClusterId, GetDbNode.cloudVmClusterId @length min 6; GetDbServer.dbServerId and GetAutonomousDatabaseBackup.autonomousDatabaseBackupId @length max 64 (target ResourceId, length {min:6,max:64}). Recorded AWS message templates:
  range min: "<N> validation error(s) detected: Value at '<member>' failed to satisfy constraint: Member must have value greater than or equal to <min>"
  range max: "<N> validation error(s) detected: Value at '<member>' failed to satisfy constraint: Member must have value less than or equal to <max>"
  length min: "<N> validation error(s) detected: Value at '<member>' failed to satisfy constraint: Member must have length greater than or equal to <min>"
  length max: "<N> validation error(s) detected: Value at '<member>' failed to satisfy constraint: Member must have length less than or equal to <max>"
Fixed text: "validation error(s) detected: ", "Value at '", "' failed to satisfy constraint: Member must have value/length greater/less than or equal to ". Variable parts: <N> (clause count), <member> (the member name from the request), <min>/<max> (the bound from the model). The rejected value itself is NOT part of the template. Recorded status 400, error ValidationException.
Emulator: inserts the rejected value — "Value '0' at 'maxResults' failed to satisfy constraint: ...", "Value 'abcde' at 'cloudVmClusterId' failed to satisfy constraint: ..." — and prefixes "<N> validation error detected: " instead of "<N> validation error(s) detected: ".
Why: the message is no longer AWS's; a client matching AWS's refusal text for an out-of-range page size or a short/long identifier does not match, so the refusal looks like an unexpected error. Worse, the emulator's message is request-dependent where AWS's is not, so it echoes caller-supplied input back into an error body AWS keeps value-free — tests and log scrubbers built on AWS's shape see content AWS never emits.
Fix: the shared Smithy constraint-validation message renderer the odb crate's generated input validation dispatches into. The value interpolation must be restricted to the "Member must not be null" clause; @range and @length clauses must render "Value at '<member>'", and the preamble must be the literal "validation error(s) detected".

Cause 1 of 10: ListAutonomousDatabaseVersions, maxResults 1001 > @range max 1000. Fixture odb-autonomous-database-versions-listing-refusal, step task#1.
Cause 2 of 10: ListAutonomousVirtualMachines, maxResults 0 < @range min 1. Fixture odb-autonomous-virtual-machines-listing-refusal, step task#2.
Cause 3 of 10: GetCloudAutonomousVmCluster, cloudAutonomousVmClusterId below @length min 6. Fixture odb-autonomous-vm-cluster-read-refusal, step task#1.
Cause 4 of 10: GetDbServer, dbServerId above @length max 64. Fixture odb-database-and-server-lookups-reject-malformed-ids, step task#3.
Cause 5 of 10: GetDbNode, cloudVmClusterId below @length min 6. Fixture odb-database-and-server-lookups-reject-malformed-ids, step task#5.
Cause 6 of 10: ListDbServers, maxResults 0 < @range min 1. Fixture odb-db-server-read-input-validation, step task#4.
Cause 7 of 10: ListDbSystemShapes, maxResults 0 < @range min 1. Fixture odb-db-system-shapes-list-input-validation, step task#1.
Cause 8 of 10: GetAutonomousDatabaseBackup, autonomousDatabaseBackupId above @length max 64. Fixture odb-get-autonomous-database-backup-unknown-id, step task#3.
Cause 9 of 10: GetCloudVmCluster, cloudVmClusterId below @length min 6. Fixture odb-get-cloud-vm-cluster-unknown-id, step task#1.
Cause 10 of 10: ListAutonomousDatabaseClones, maxResults 1001 > @range max 1000. Fixture odb-list-autonomous-database-clones-unknown-database, step task#3.

## Evidence
All ten: expected status 400, actual status 400; divergence confined to $.message.

Representative (ListAutonomousDatabaseVersions, odb-autonomous-database-versions-listing-refusal#task#1):
  expected: "1 validation error(s) detected: Value at 'maxResults' failed to satisfy constraint: Member must have value less than or equal to 1000"
  actual:   "1 validation error detected: Value '1001' at 'maxResults' failed to satisfy constraint: Member must have value less than or equal to 1000"

Length example (GetDbServer, odb-database-and-server-lookups-reject-malformed-ids#task#3):
  expected: "1 validation error(s) detected: Value at 'dbServerId' failed to satisfy constraint: Member must have length less than or equal to 64"
  actual:   "1 validation error detected: Value 'ssss...s' at 'dbServerId' failed to satisfy constraint: Member must have length less than or equal to 64"

Two independent edits in every cluster: (a) "error(s)" rendered as "error"; (b) a "'<rejected value>' " fragment inserted after "Value " that AWS does not emit. The bound (1000, 1, 6, 64) and the member name match AWS in all ten. Smithy citation: ListAutonomousDatabases.maxResults range {min:1,max:1000}; ResourceId @length {min:6,max:64}; ValidationException httpError 400.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the odb wire corpus.
2. Call ListAutonomousDatabaseVersions with maxResults=1001.
3. Observe HTTP 400 ValidationException whose message is "1 validation error detected: Value '1001' at 'maxResults' failed to satisfy constraint: Member must have value less than or equal to 1000" where AWS returns "1 validation error(s) detected: Value at 'maxResults' failed to satisfy constraint: Member must have value less than or equal to 1000".
4. Repeat for each operation/fixture listed under Traces: a maxResults of 0 or 1001 for the list operations, and an identifier shorter than 6 or longer than 64 characters for the get operations.
