Issue-Source: trace-sweep-divergence
Issue-Trace: rtbfabric-create-requester-gateway-vpc-id-length-bounds
Issue-Step: task#1
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: rtbfabric-create-requester-gateway-vpc-id-length-bounds rtbfabric-update-link-module-flow-depends-on-length-bounds
Issue-Shape-Id: com.amazonaws.rtbfabric#RTBFabric
Issue-Key: rtbfabric|CreateRequesterGateway|4xx->4xx|$.message
Issue-Key: rtbfabric|UpdateLinkModuleFlow|4xx->4xx|$.message
Issue-Commit: e1a7eeb88bd8dde6ae97876240aa4b601f8ad9f2

# ValidationException message does not aggregate list-member constraint failures the way AWS does

> _Note: this issue was identified against the code base at commit `e1a7eeb88bd8dde6ae97876240aa4b601f8ad9f2`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateRequesterGateway

## Description
Two fixtures show the same fault in how the emulator words a ValidationException when a LIST MEMBER breaks its constraints: AWS reports ONE error entry for the offending member, keyed on the member path WITHOUT the list index, carrying the member's whole constraint set in brackets; the emulator reports one entry PER broken constraint, keyed on an indexed path, and orders them differently — which also makes its "N validation errors detected" count wrong. Both causes below must be closed before this issue is submitted.

Cause 1 of 2: CreateRequesterGateway with a bad `subnetIds` member and a bad `description`.
AWS: Smithy: CreateRequesterGatewayRequest.subnetIds -> SubnetIdList, member SubnetId @length 15..24 and @pattern ^subnet-\\w{8,17}$; .description -> String @length 0..255 and @pattern ^([\\p{L}\\p{Z}\\p{N}_.:/=+\\-@]*)$; error ValidationException (HTTP 400, required `message`). Recorded response: HTTP 400, message "2 validation errors detected: Value at 'description' failed to satisfy constraint: Member must satisfy regular expression pattern: ([\\p{L}\\p{Z}\\p{N}_.:/=+\\-@]*); Value at 'subnetIds' failed to satisfy constraint: Member must satisfy constraint: [Member must have length less than or equal to 24, Member must have length greater than or equal to 15, Member must satisfy regular expression pattern: subnet-\\w{8,17}]". Fixed text: "<count> validation errors detected: ", the per-entry template "Value at '<path>' failed to satisfy constraint: ", the clause forms "Member must have length less than or equal to <max>" / "... greater than or equal to <min>" / "Member must satisfy regular expression pattern: <pattern>", the collection form "Member must satisfy constraint: [<clauses, comma-separated>]", and "; " between entries. Variable parts: the count, the member paths, and the bounds/patterns, all from the request and the model. Hypothesis: entries are ordered by member path (here 'description' before 'subnetIds'); the recording is the only evidence of the order.
Emulator: HTTP 400 with "3 validation errors detected: Value at 'subnetIds.1.member' failed to satisfy constraint: Member must have length greater than or equal to 15; Value at 'subnetIds.1.member' failed to satisfy constraint: Member must satisfy regular expression pattern: ([...]); Value at 'description' failed to satisfy constraint: ..." — it (a) emits one entry per violated constraint instead of one bracketed entry per member, (b) appends the list index and `.member` to the path, (c) reports a count of 3, and (d) puts 'subnetIds' before 'description'.
Why: the status (400) and the error shape match, but clients and tests that parse the message — counting entries, extracting the failing member name to map it back to a request field, or matching the documented AWS wording — read the wrong member path and the wrong number of failures, so a retry is built against a field name AWS never names ('subnetIds.1.member').
Fix: the shared constraint-violation message builder the request walk uses for @length/@pattern on list members (the validation stage, not this operation's handler) must collapse all clauses for one member into a single bracketed entry keyed on the list's member path, order entries as AWS does, and derive the count from the collapsed entries.
Traces: rtbfabric-create-requester-gateway-vpc-id-length-bounds#task#1 (cluster also covers #task#2, #task#3, #task#4).

Cause 2 of 2: UpdateLinkModuleFlow with a too-long `dependsOn` entry.
AWS: Smithy: UpdateLinkModuleFlowRequest.modules -> ModuleConfigurationList of ModuleConfiguration; ModuleConfiguration.dependsOn -> FlowModuleNameList, member FlowModuleName @length 0..255 and @pattern ^[A-Za-z0-9 -]+$; error ValidationException (HTTP 400). Recorded response: HTTP 400, message "1 validation error detected: Value at 'modules.1.member.dependsOn' failed to satisfy constraint: Member must satisfy constraint: [Member must have length less than or equal to 255, Member must have length greater than or equal to 0, Member must satisfy regular expression pattern: [A-Za-z0-9 -]+]" — the same collection form, keyed at the `dependsOn` member of the indexed module, with the member's full constraint set in brackets (singular "1 validation error detected").
Emulator: HTTP 400, "1 validation error detected: Value at 'modules.1.member.dependsOn.1.member' failed to satisfy constraint: Member must have length less than or equal to 255" — it descends one level further into the inner list and states only the single clause that failed instead of the bracketed constraint set.
Why: same as Cause 1 — the member path a client would surface or map back to its request body names an index into the inner list that AWS never names, and the message omits the constraint set AWS reports.
Fix: same component as Cause 1; the collection form must apply to the innermost LIST member path once, however deeply the list is nested.
Traces: rtbfabric-update-link-module-flow-depends-on-length-bounds#task#2 (cluster also covers #task#3).

## Evidence
Replay of trace set simparity-wire-aws-v1:

Cause 1 — fixture rtbfabric-create-requester-gateway-vpc-id-length-bounds, step task#1 (cluster: task#1..task#4), CreateRequesterGateway, expected/actual HTTP 400, divergence on `$.message`:
  expected: "2 validation errors detected: Value at 'description' failed to satisfy constraint: Member must satisfy regular expression pattern: ([\\p{L}\\p{Z}\\p{N}_.:/=+\\-@]*); Value at 'subnetIds' failed to satisfy constraint: Member must satisfy constraint: [Member must have length less than or equal to 24, Member must have length greater than or equal to 15, Member must satisfy regular expression pattern: subnet-\\w{8,17}]"
  actual:   "3 validation errors detected: Value at 'subnetIds.1.member' failed to satisfy constraint: Member must have length greater than or equal to 15; Value at 'subnetIds.1.member' failed to satisfy constraint: Member must satisfy regular expression pattern: subnet-\\w{8,17}; Value at 'description' failed to satisfy constraint: Member must satisfy regular expression pattern: ([\\p{L}\\p{Z}\\p{N}_.:/=+\\-@]*)"

Cause 2 — fixture rtbfabric-update-link-module-flow-depends-on-length-bounds, step task#2 (cluster: task#2, task#3), UpdateLinkModuleFlow, expected/actual HTTP 400, divergence on `$.message`:
  expected: "1 validation error detected: Value at 'modules.1.member.dependsOn' failed to satisfy constraint: Member must satisfy constraint: [Member must have length less than or equal to 255, Member must have length greater than or equal to 0, Member must satisfy regular expression pattern: [A-Za-z0-9 -]+]"
  actual:   "1 validation error detected: Value at 'modules.1.member.dependsOn.1.member' failed to satisfy constraint: Member must have length less than or equal to 255"

Model backing the expected clauses: SubnetIdList member SubnetId @length 15..24 / @pattern ^subnet-\\w{8,17}$; CreateRequesterGatewayRequest.description @length 0..255 / @pattern ^([\\p{L}\\p{Z}\\p{N}_.:/=+\\-@]*)$; FlowModuleNameList member FlowModuleName @length 0..255 / @pattern ^[A-Za-z0-9 -]+$.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay fixtures `rtbfabric-create-requester-gateway-vpc-id-length-bounds` and `rtbfabric-update-link-module-flow-depends-on-length-bounds` from trace set simparity-wire-aws-v1.
2. POST /requester-gateway with a `subnetIds` entry shorter than 15 chars that also fails ^subnet-\\w{8,17}$ AND a `description` that fails its pattern (step task#1). Observe HTTP 400 whose message declares 3 errors, keys them at 'subnetIds.1.member' with one entry per constraint, and lists subnetIds before description — instead of 2 errors with 'description' first and one bracketed 'subnetIds' entry.
3. POST /gateway/{gatewayId}/link/{linkId}/module-flow with the second module's `dependsOn` carrying an entry longer than 255 chars (step task#2). Observe the message keyed at 'modules.1.member.dependsOn.1.member' with the single max-length clause, instead of 'modules.1.member.dependsOn' with the bracketed constraint set.
