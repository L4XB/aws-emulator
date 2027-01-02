Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: dms.modify-subnet-group-rejects-a-deleted-subnet
Issue-Shape-Id: com.amazonaws.databasemigrationservice#AmazonDMSv20160101
Issue-Key: dms.modify-subnet-group-rejects-a-deleted-subnet|run#21|AssertionError|assert listed, f"a deleted subnet was refused with message {message!r}"
Issue-Finder-Service: com.amazonaws.databasemigrationservice#AmazonDMSv20160101
Issue-Trace-Services: com.amazonaws.databasemigrationservice#AmazonDMSv20160101
Issue-Commit: 535d8cf60f46cf7000daa140545728e6b626967c

# dms ModifyReplicationSubnetGroup refuses a deleted subnet with an emulator-authored message instead of AWS's 'Some of the subnet id(s) are invalid: [...]' text with the relayed EC2 InvalidSubnetID.NotFound trailer

> _Note: this issue was identified against the code base at commit `535d8cf60f46cf7000daa140545728e6b626967c`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ModifyReplicationSubnetGroup

## Description
Cause 1 of 1: ModifyReplicationSubnetGroup's refusal message for a subnet list that names a deleted (nonexistent) subnet does not match AWS's wording, and omits the EC2 error AWS relays inside it.

Failing check ids: dms.modify-subnet-group-rejects-a-deleted-subnet

AWS: Smithy (com-amazonaws-databasemigrationservice-amazondmsv20160101): ModifyReplicationSubnetGroup takes required ReplicationSubnetGroupIdentifier + SubnetIds (SubnetIdentifierList) and models ResourceNotFoundFault, InvalidSubnet, SubnetAlreadyInUse, ReplicationSubnetGroupDoesNotCoverEnoughAZs, AccessDeniedFault, ResourceQuotaExceededFault, all client errors at HTTP 400. The model does not state the message text, so for the message this is recorded behavior only: DMS resolves the requested subnets through EC2 DescribeSubnets and, when one of them no longer exists, refuses with HTTP 400, error code ResourceNotFoundFault and a message built as two joined parts — first the fixed text `Some of the subnet id(s) are invalid: [` followed by the subnet ids the request sent, comma-separated and in no fixed order, then `]`; then immediately `:` and the EC2 error relayed verbatim: `The subnet ID '<missing subnet id>' does not exist (Service: AmazonEC2; Status Code: 400; Error Code: InvalidSubnetID.NotFound; Request ID: <ec2 request id>; Proxy: null), rid=<request id>`. Fixed text in that template: `Some of the subnet id(s) are invalid: [`, `]:The subnet ID '`, `' does not exist (Service: AmazonEC2; Status Code: 400; Error Code: InvalidSubnetID.NotFound; Request ID: `, `; Proxy: null), rid=`. Variable parts taken from the request and from EC2's answer: the bracketed list of every SubnetIds value sent, the id of the subnet that does not exist, and the two request ids (per-run values, not part of the requirement). The refusal must leave the group's subnet membership unchanged, and a live subnet in the same availability zone must still be accepted by a subsequent modify.

Emulator: the refusal message is emulator-authored and structurally different: `Some input subnets in :[subnet-0000002cf331fe2d3, subnet-0000002cf32da6805] are invalid.` It uses the phrase `Some input subnets in :[...] are invalid.` (note the stray space before the colon and the trailing period), and it carries no relayed EC2 clause at all — no `The subnet ID '<id>' does not exist`, no `(Service: AmazonEC2; Status Code: 400; Error Code: InvalidSubnetID.NotFound; Request ID: ...; Proxy: null)` trailer and no `rid=` suffix. The check's message match (`Some of the subnet id\(s\) are invalid: \[([^\]]*)\]`) therefore fails before the error code and the relayed clause are even compared, so only the message divergence is directly observed; the list of ids the emulator names (both subnets the request sent) does match AWS's bracketed list.

Why: a client that parses this refusal to learn WHICH subnet is gone gets nothing usable. AWS embeds the EC2 error code InvalidSubnetID.NotFound and names the single missing subnet id, which is what callers, CloudFormation resource handlers and retry/repair logic key on to drop or re-create just that subnet; the emulator's text names only the whole requested set with no per-subnet cause and no EC2 error code, so such a caller either fails to match the refusal class or cannot identify the offending subnet, and any test or tooling asserting on AWS's documented phrasing diverges.

Fix: the ModifyReplicationSubnetGroup handler's subnet-resolution/validation path in the DMS service crate — the place that resolves SubnetIds through EC2 state and raises the not-found refusal. It must (a) raise ResourceNotFoundFault at HTTP 400, (b) compose the message from the fixed template above with the sent subnet ids in the bracketed list, and (c) append the relayed EC2 InvalidSubnetID.NotFound clause naming the subnet that does not exist, rather than substituting its own sentence.

Traces: dms.modify-subnet-group-rejects-a-deleted-subnet (the check creates a VPC with four subnets, deletes one, creates a replication subnet group over two live ones, then calls ModifyReplicationSubnetGroup with the deleted subnet plus a live one).

## Evidence
Check: dms.modify-subnet-group-rejects-a-deleted-subnet ([mismatch])

Assertion that fired (check_dms_modify_subnet_group_rejects_a_deleted_subnet.py:179):
  assert listed, f"a deleted subnet was refused with message {message!r}"
  AssertionError: a deleted subnet was refused with message 'Some input subnets in :[subnet-0000002cf331fe2d3, subnet-0000002cf32da6805] are invalid.'

Expected (AWS, per the check's own assertions):
  code    = "ResourceNotFoundFault"
  message = "Some of the subnet id(s) are invalid: [<every SubnetIds value sent, comma-separated, any order>]"
            + ":The subnet ID '<deleted subnet id>' does not exist (Service: AmazonEC2; Status Code: 400; "
            + "Error Code: InvalidSubnetID.NotFound; Request ID: <rid>; Proxy: null), rid=<rid>"
  (request ids are per-run values and are masked by the check)

Actual (emulator):
  message = "Some input subnets in :[<sent subnet ids>] are invalid."
  — different fixed text, no relayed EC2 clause, no InvalidSubnetID.NotFound error code, no rid= suffix.
  The error code itself was never reached by the comparison because the message match failed first.

Smithy: ModifyReplicationSubnetGroup errors include ResourceNotFoundFault (client, httpError 400) and InvalidSubnet (client, 400); required input members ReplicationSubnetGroupIdentifier and SubnetIds.

## Steps to Reproduce
1. Create a VPC and four subnets in it: two in zone A, one more in zone A, one in zone B (the check uses 10.94.0.0/16 with /24s).
2. Delete one of the zone-A subnets and poll ec2 DescribeSubnets filtered on its id until it returns an empty list.
3. Create a DMS replication subnet group over two of the remaining live subnets (one per zone) with dms CreateReplicationSubnetGroup.
4. Call dms ModifyReplicationSubnetGroup with ReplicationSubnetGroupIdentifier=<that group> and SubnetIds=[<the deleted subnet id>, <a live subnet id>].
5. Observe the error code and message. AWS answers HTTP 400 ResourceNotFoundFault with "Some of the subnet id(s) are invalid: [<sent ids>]:The subnet ID '<deleted id>' does not exist (Service: AmazonEC2; Status Code: 400; Error Code: InvalidSubnetID.NotFound; Request ID: <rid>; Proxy: null), rid=<rid>"; the emulator answers "Some input subnets in :[<sent ids>] are invalid."
6. Confirm the group still holds its original two subnets, then modify it to [<the other live zone-A subnet>, <the zone-B subnet>] and confirm that succeeds (both of these hold in the emulator; only the refusal message diverges).
