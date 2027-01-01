Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ec2.droute-longest-prefix-match-decides-between-overlapping-route-targets ec2.nfwr-workload-instance-default-route-resolves-dmz-attachment ec2.run-instances-enclave-options-rejected-on-unsupported-type ec2.tgwc-attachment-second-route-table-association-rejected ec2.tgwc-attachments-associate-propagate-and-route-both-vpcs ec2.tgwc-unpropagated-route-table-blocked-from-return-route ec2.transit-gateway-connect-fifth-peer-rejected
Issue-Shape-Id: com.amazonaws.ec2#AmazonEC2
Issue-Key: ec2.droute-longest-prefix-match-decides-between-overlapping-route-targets|<lambda>#5|Timeout|sent = _call_with_retry(lambda: ssm.send_command(
Issue-Finder-Service: com.amazonaws.ec2#AmazonEC2
Issue-Trace-Services: com.amazonaws.ec2#AmazonEC2
Issue-Commit: b038ce979634d338b50673141d245512f70379ac

# 2 net-new causes: a TGW attachment/route chain and an overlapping-route guest data plane never settle, so both checks are killed at their run budget

> _Note: this issue was identified against the code base at commit `b038ce979634d338b50673141d245512f70379ac`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeTransitGatewayAttachments

## Description
Two net-new root causes in the ec2 service. Both surface as a check whose process is killed at its 60 s run budget without ever reaching an assertion: every wait inside these checks is a poll against a multi-minute AWS deadline, so a state the emulator never settles on spins until the process is killed. Neither check is covered by an open issue; the closest open issues are 20261218T185735Z-ec2-10-causes-transit-gateway-attachment-route-table.md (cause 2) and 20261115T003554Z-ec2-guests-observe-nothing-in-guest-commands-exit.md (cause 1), and neither carries either replay key. Both causes must be closed before submitting.

=== Cause 1 of 2: the transit-gateway attachment/route chain never resolves (check: ec2.nfwr-workload-instance-default-route-resolves-dmz-attachment) ===

AWS: this cause is control-plane only; it touches no guest and no SSM. Smithy (com.amazonaws.ec2): TransitGatewayAttachmentAssociation.State targets TransitGatewayAssociationState, an enum whose values are exactly associating | associated | disassociating | disassociated; a transit-gateway route's State targets TransitGatewayRouteState, an enum whose values are exactly pending | active | blackhole | deleting | deleted. After AssociateTransitGatewayRouteTable(TransitGatewayRouteTableId, TransitGatewayAttachmentId) the attachment reported by DescribeTransitGatewayAttachments must leave `associating` and settle on `associated`, with Association.TransitGatewayRouteTableId naming the table it was associated with; after CreateTransitGatewayRoute(DestinationCidrBlock, TransitGatewayRouteTableId, TransitGatewayAttachmentId) the route reported by SearchTransitGatewayRoutes under filter route-search.exact-match must leave `pending` and settle on `active` with its TransitGatewayAttachments naming that attachment. DescribeInstances is eventually consistent right after RunInstances (InvalidInstanceID.NotFound for a few seconds) and must then return the instance with its SubnetId and VpcId. These are terminal states AWS reaches in seconds to a few minutes; they are not optional.

Emulator: the check is killed at its run budget before any of its hop assertions is reached — 'Error: the check timed out: its process outlived its 60s budget and was killed'. The check derives each hop from the previous answer and polls three conditions against a 600 s deadline: (a) the instance becoming visible to DescribeInstances, (b) DescribeTransitGatewayAttachments filtered by transit-gateway-id + resource-id returning exactly one attachment whose Association.State is `associated`, and (c) SearchTransitGatewayRoutes route-search.exact-match on 0.0.0.0/0 returning exactly {("0.0.0.0/0", "active", <dmz attachment>)}. At least one of those three never becomes true in the emulator, so the poll spins to the process kill. No response was ever graded, so the emulator is not merely answering a wrong field — it never leaves the non-terminal state.

Why: a client that provisions a transit gateway and waits for its attachment association or its route to go `associated`/`active` — which is what the AWS SDK waiters, the CLI `wait` verbs, CloudFormation and every CDK transit-gateway construct do — blocks forever instead of proceeding. A client cannot resolve a workload subnet's default route to the attachment behind it, so no egress-derivation or firewall-inspection topology can be read back.

Fix: the transit-gateway attachment and transit-gateway route state machines — the AssociateTransitGatewayRouteTable / CreateTransitGatewayRoute handlers and the state they write, plus the DescribeTransitGatewayAttachments and SearchTransitGatewayRoutes serializers that read Association.State and the route State back out. The RunInstances/DescribeInstances visibility path is on the same chain and must be ruled in or out first, since it is the check's first poll.

Traces: ec2.nfwr-workload-instance-default-route-resolves-dmz-attachment.

=== Cause 2 of 2: the overlapping-route guest data plane never reaches a runnable estate (check: ec2.droute-longest-prefix-match-decides-between-overlapping-route-targets) ===

AWS: recorded behavior only for the delivery itself — the model says nothing about packet forwarding. What the model does state: CreateRoute takes a DestinationCidrBlock together with one target (VpcPeeringConnectionId or GatewayId), and a route read back through DescribeRouteTables carries a State. AcceptVpcPeeringConnection moves the connection from `pending-acceptance` to `active`. The recorded behavior this check asserts is that when one route table holds both an active /16 and an active /24 covering a destination with different targets, the /24 decides where the packet goes — both when the target drops it (curl exit 28, operation timeout) and when it delivers (curl exit 0) — as observed by curl from inside a guest, with the return path in the peer VPC's table untouched by any leg.

Emulator: the check is killed at its run budget with no leg ever run — 'Error: Check timed out after 60.0s'. The check cannot reach its first leg: it polls the peering connection reaching `pending-acceptance` (180 s) and then `active` (180 s), then each of the three launched guests' SSM agent reaching PingStatus `Online` via DescribeInstanceInformation (600 s), then a barrier requiring each server guest to answer its own listener on 127.0.0.1 with its nonce (300 s). One of those preconditions never becomes true, so the process is killed before a single curl leg or any longest-prefix-match assertion executes.

Why: a client cannot observe which of two overlapping routes wins. Worse, the estate never becomes usable at all: a caller that launches an instance and waits for it to register and serve hangs, so no guest-observable routing behaviour — peering, blackhole, longest-prefix-match — can be relied on.

Fix: whichever precondition stalls, in order of the check's own sequence — the VPC peering connection state machine (CreateVpcPeeringConnection/AcceptVpcPeeringConnection and the state DescribeVpcPeeringConnections reports), then the instance-to-managed-node registration the SSM DescribeInstanceInformation view is built from, then the guest's user-data execution and loopback listener in the EC2 guest data plane.

Traces: ec2.droute-longest-prefix-match-decides-between-overlapping-route-targets.

## Evidence
Behavioral suite replay (simparity-behavioral-aws-v1), service heading `### ec2`.

Cause 1 — check id ec2.nfwr-workload-instance-default-route-resolves-dmz-attachment, verdict [mismatch]:
  Expected: each hop answers in turn — DescribeInstances returns the instance in the workload subnet/VPC with no PublicIpAddress; DescribeRouteTables filtered by association.subnet-id returns the workload table with exactly one 0.0.0.0/0 route targeting the transit gateway; DescribeTransitGatewayAttachments filtered by transit-gateway-id + resource-id returns exactly one attachment with Association.State == "associated" and Association.TransitGatewayRouteTableId == the associated table; SearchTransitGatewayRoutes with route-search.exact-match on "0.0.0.0/0" returns exactly that one route with State == "active" and the DMZ attachment; DescribeVpcs on that attachment's ResourceId returns CidrBlock 10.2.0.0/16.
  Actual: 'Error: the check timed out: its process outlived its 60s budget and was killed' — no hop assertion was reached; a poll on a non-terminal state (instance visibility, Association.State != "associated", or route State != "active") ran to the process kill.

Cause 2 — check id ec2.droute-longest-prefix-match-decides-between-overlapping-route-targets, verdict [mismatch]:
  Expected: the peering connection reaches "pending-acceptance" then "active"; all three guests' SSM agents reach PingStatus "Online"; each server guest answers its own nonce on 127.0.0.1; then each leg runs and the active /24 — not the covering /16 — decides whether curl from the client guest exits 0 (delivered) or 28 (silently dropped).
  Actual: 'Error: Check timed out after 60.0s' — no leg ran and no longest-prefix-match assertion was evaluated; one of the preconditions above never became true.

Smithy citations used: TransitGatewayAttachmentAssociation.State -> TransitGatewayAssociationState enum [associating, associated, disassociating, disassociated]; transit-gateway route State -> TransitGatewayRouteState enum [pending, active, blackhole, deleting, deleted]; TransitGatewayAttachmentAssociation.TransitGatewayRouteTableId ("The ID of the route table for the transit gateway").

No status code, error code or error message diverged here: in both causes the emulator returned no refusal at all — it simply never left the non-terminal state, so there is no response to compare. Nothing in this issue depends on a per-run value (ids, names, timestamps, request ids) or on a live account; the 10.1.0.0/16, 10.2.0.0/16, 10.140.0.0/16, 10.141.0.0/16 blocks and the t3.micro type are the checks' fixed inputs, not requirements.

## Steps to Reproduce
Clone the repo and run the behavioral suite (run_behavioral_suite), then re-replay exactly the two check ids in trace_ids.

Cause 1 (ec2.nfwr-workload-instance-default-route-resolves-dmz-attachment):
1. Create two VPCs (10.1.0.0/16 workload, 10.2.0.0/16 DMZ) and one subnet in each, in one AZ.
2. Create a route table for the workload VPC and associate it with the workload subnet.
3. CreateTransitGateway; CreateTransitGatewayRouteTable; CreateTransitGatewayVpcAttachment for each VPC with its subnet.
4. AssociateTransitGatewayRouteTable for both attachments against that route table.
5. CreateTransitGatewayRoute for 0.0.0.0/0 -> DMZ attachment, 10.1.0.0/16 -> workload attachment, 10.2.0.0/16 -> DMZ attachment.
6. CreateRoute on the workload table: 0.0.0.0/0 -> the transit gateway.
7. RunInstances one t3.micro from an Amazon-owned AL2023 x86_64 image into the workload subnet.
8. Poll DescribeInstances until the instance is visible. Then poll DescribeTransitGatewayAttachments filtered by transit-gateway-id + resource-id=<workload VPC> until exactly one attachment has Association.State == "associated". Then poll SearchTransitGatewayRoutes on the TGW route table with filter route-search.exact-match = ["0.0.0.0/0"] until the single returned route has State == "active" and names the DMZ attachment.
   Observed: one of these polls never converges and the check is killed at its run budget.

Cause 2 (ec2.droute-longest-prefix-match-decides-between-overlapping-route-targets):
1. Create a client VPC (10.140.0.0/16, subnet 10.140.1.0/24) and a peer VPC (10.141.0.0/16, subnets 10.141.1.0/24 and 10.141.2.0/24), each with an internet gateway, in one AZ.
2. CreateVpcPeeringConnection between them; poll DescribeVpcPeeringConnections until "pending-acceptance"; AcceptVpcPeeringConnection; poll until "active".
3. CreateRoute in the peer table for the client VPC CIDR via the peering connection (the return path).
4. RunInstances three t3.micro guests from the AL2023 image — two servers at fixed private IPs 10.141.1.10 and 10.141.2.10 with user data that starts a listener on port 8080 echoing a per-server nonce, and one client in the client subnet — with an instance profile carrying AmazonSSMManagedInstanceCore.
5. Poll ssm DescribeInstanceInformation until all three report PingStatus "Online"; then SendCommand AWS-RunShellScript on each server to curl its own listener on 127.0.0.1 and confirm it returns its nonce.
   Observed: the run is killed at its 60 s budget before any of this converges, so no leg runs.
6. (Unreached) Add 10.141.0.0/16 -> peering to the client table, then add the more specific 10.141.1.0/24 pointing at a different target, and curl both servers from the client guest: the /24's target, not the /16's, must decide delivery (exit 0) versus silent drop (exit 28).
