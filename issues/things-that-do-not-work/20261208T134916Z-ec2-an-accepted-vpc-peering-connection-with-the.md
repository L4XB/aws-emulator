Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ec2.dpeer-bidirectional-traffic-needs-the-peer-route-on-both-sides ec2.dpeer-route-is-blackhole-until-the-peering-is-accepted
Issue-Shape-Id: com.amazonaws.ec2#AmazonEC2
Issue-Key: ec2.dpeer-bidirectional-traffic-needs-the-peer-route-on-both-sides|_both_reachable#5|AssertionError|assert int(after_b["hits"]) > int(before_b["hits"]), (
Issue-Key: ec2.dpeer-route-is-blackhole-until-the-peering-is-accepted|_both_reachable#6|AssertionError|assert int(after_b["hits"]) > int(before_b["hits"]), (
Issue-Commit: 7dd39b28dce22ea5237e5a8c91f33af1cf7f56f9

# ec2: an accepted VPC peering connection with the peer route in BOTH route tables carries no packets — the responder's access log never records the peer's request

> _Note: this issue was identified against the code base at commit `7dd39b28dce22ea5237e5a8c91f33af1cf7f56f9`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
AcceptVpcPeeringConnection

## Description
One net-new root cause surviving the replay report's ALREADY FILED / OWNED markers. The report marks neither of the two failing checks below as ALREADY FILED nor as OWNED by any open issue, so they are filed here.

Cause 1 of 1: an ACTIVE VPC peering connection whose peer route is installed in BOTH VPCs' route tables does not forward TCP between the two VPCs. Failing check ids for this cause: ec2.dpeer-bidirectional-traffic-needs-the-peer-route-on-both-sides, ec2.dpeer-route-is-blackhole-until-the-peering-is-accepted.

  AWS: Smithy (services/service-com-amazonaws-ec2-amazonec2/smithy-model/com-amazonaws-ec2-amazonec2.json): AcceptVpcPeeringConnection(VpcPeeringConnectionId, required) -> VpcPeeringConnection, which drives the connection's Status.Code to `active` as read back by DescribeVpcPeeringConnections; CreateRoute carries member `VpcPeeringConnectionId` alongside `RouteTableId` (required) and `DestinationCidrBlock`, and DescribeRouteTables reports the resulting route under routeTableSet. The forwarding rule itself is AWS's documented behaviour (https://docs.aws.amazon.com/vpc/latest/peering/vpc-peering-routing.html): once a peering connection is `active`, TCP crosses it in a direction exactly while the sending side's route table holds a route for the peer CIDR targeting that peering connection; with the peer route present in BOTH route tables, traffic flows in BOTH directions, so a listener on the peer's fixed private address answers the request and the peer's OWN access log records one new request from the sender's private address. The model states no error for this path — a correctly routed, security-group-permitted peering flow is simply carried, with no refusal and no status code involved.

  Emulator: the two guests are up, their SSM agents register, in-guest commands execute and each guest answers its own listener on 127.0.0.1 — but no packet crosses the peering. Both checks fail on the responder-side assertion that the peer's own access log advanced: `AssertionError: L1 with both route tables holding the peer route: b's own access log must record the request from a (10.61.1.10): '0' -> '0'` and `AssertionError: L2 with the identical routes after the peering was accepted: b's own access log must record the request from a (10.63.1.10): '0' -> '0'`. In both messages the fixed text is the leg description plus "b's own access log must record the request from a"; the bracketed address and the two hit counters are per-run values from the request/state — the requirement is that the counter STRICTLY INCREASES after a probe leg that AWS carries, here it stays at its pre-probe value. No HTTP status, error code or error message is emitted by the emulator for the diverging step: the cross-VPC packet is silently dropped instead of delivered.

  Why: a client cannot use VPC peering as a data path, and cannot validate one either. The control plane reads back correctly (the peering reaches Status.Code `active`, DescribeRouteTables shows the peer routes), so a client that provisions peering and then relies on cross-VPC reachability — a database in one VPC reached from an application in another, a two-sided health probe, any migration cutover gated on peered connectivity — gets a connection that never completes while every API read says the topology is correct. It also makes the route-symmetry guarantee unverifiable: because the both-routes-present leg already carries nothing, the one-route-present leg that AWS also drops is indistinguishable from it, so a real peering misconfiguration and a correct configuration look the same.

  Fix: the VPC packet-forwarding path for peering targets — the route-table lookup/forwarding component that must resolve a route whose target is a VpcPeeringConnectionId and deliver the packet into the peer VPC's subnet when the connection's Status.Code is `active`, together with the peering connection state it consults (set by the AcceptVpcPeeringConnection handler and read by DescribeVpcPeeringConnections) and the CreateRoute handler's recording of the peering target in route-table state.

  Traces: ec2.dpeer-bidirectional-traffic-needs-the-peer-route-on-both-sides (leg L1, both route tables holding the peer route); ec2.dpeer-route-is-blackhole-until-the-peering-is-accepted (leg L2, the identical routes after the peering was accepted).

Related open issues that do NOT own these checks per the replay report: 20261201T195839Z-ec2-the-two-sided-vpc-peering-data-plane.md and 20261207T230701Z-ec2-the-pending-acceptance-vpc-peering-blackhole-check.md both name these same two checks, but each was filed for an EARLIER symptom — the check being killed at the suite time budget with no verdict, before any probe leg ran. Both checks now get past that build phase and reach a graded assertion, so neither issue carries this replay key and neither describes this cause. 20261206T131945Z-ec2-a-peer-route-s-state-never-tracks.md covers the peer route's control-plane State field, which is a different (read-path) defect; 20261115T122414Z-ec2-in-guest-commands-return-no-output-so-vpc-routing-is-unobservable.md and 20261123T215116Z-ec2-2-net-new-causes-an-appliance-guest.md cover neighbouring in-guest observability defects that no longer block these two checks.

## Evidence
Cause 1 — two failing checks, both under service heading `### ec2`.

[mismatch] ec2.dpeer-bidirectional-traffic-needs-the-peer-route-on-both-sides
    File "check_ec2_dpeer_bidirectional_traffic_needs_the_peer_route_on_both_sides.py", line 130, in _legs
    _both_reachable(ssm, st, "L1 with both route tables holding the peer route")
    File "...", line 172, in _both_reachable
    assert int(after_b["hits"]) > int(before_b["hits"]), (
    AssertionError: L1 with both route tables holding the peer route: b's own access log must record the request from a (10.61.1.10): '0' -> '0'

[mismatch] ec2.dpeer-route-is-blackhole-until-the-peering-is-accepted
    File "check_ec2_dpeer_route_is_blackhole_until_the_peering_is_accepted.py", line 147, in _legs
    _both_reachable(ssm, st, "L2 with the identical routes after the peering was accepted")
    File "...", line 179, in _both_reachable
    assert int(after_b["hits"]) > int(before_b["hits"]), (
    AssertionError: L2 with the identical routes after the peering was accepted: b's own access log must record the request from a (10.63.1.10): '0' -> '0'

Expected (AWS): with the peering connection's Status.Code `active` and a route for the peer CIDR targeting that VpcPeeringConnectionId present in BOTH route tables, a TCP request from the guest in VPC A to the fixed private address of the guest in VPC B completes (HTTP 200 carrying B's own payload) and B's own access-log hit counter increases by at least one for that probe; symmetrically for B -> A. Removing the route from one side only must then DROP traffic in both directions (the client times out — curl exit 28, operation timeout, not curl exit 7, connection refused) and neither access-log counter advances; restoring it must restore traffic both ways.

Actual (emulator): the probe produces no delivery at all. B's access-log counter is unchanged across the probe ('0' -> '0'), i.e. the request never reached the peer VPC, even though both guests are reachable in-guest (each answers its own listener on 127.0.0.1), the peering reads back `active`, and both peer routes are present. No status code, error code or error message is returned for the dropped packet. The private addresses (10.61.1.10 / 10.63.1.10), generated vpc/subnet/pcx/instance ids and the absolute counter values are per-run values and are not themselves requirements; the requirement is that the counter advances on the leg AWS carries.

## Steps to Reproduce
1. Create two VPCs with non-overlapping CIDRs (e.g. 10.61.0.0/16 and 10.62.0.0/16), one /24 subnet each in a single availability zone, an internet gateway attached per VPC with a default route, and a route table associated with each subnet.
2. Create a security group per side allowing inbound TCP 8080 from the peer VPC's CIDR.
3. CreateVpcPeeringConnection from VPC A to VPC B, then AcceptVpcPeeringConnection on the returned id. Poll DescribeVpcPeeringConnections until Status.Code is `active`.
4. CreateRoute on A's route table for B's CIDR with VpcPeeringConnectionId set to that connection, and CreateRoute on B's route table for A's CIDR with the same connection. Read both back with DescribeRouteTables and confirm each route is present and `active`.
5. RunInstances one AL2023 t3.micro per side (AMI resolved via ssm:GetParameter /aws/service/ami-amazon-linux-latest/al2023-ami-kernel-default-x86_64) with an instance profile carrying AmazonSSMManagedInstanceCore and a pinned PrivateIpAddress in each subnet (e.g. 10.61.1.10 and 10.62.1.10). Poll ssm:DescribeInstanceInformation until both report PingStatus `Online`.
6. Through ssm:SendCommand AWS-RunShellScript, start on each guest an HTTP listener on port 8080 that serves that side's own nonce and appends one line per request to a local access log. Confirm each guest answers its own listener on 127.0.0.1:8080.
7. Read B's access-log hit count, then from guest A issue an HTTP GET to B's pinned private address on port 8080, then read B's hit count again.

Observed: the GET does not reach B — B's hit count is unchanged ('0' -> '0') and the assertion `b's own access log must record the request from a` fails. Expected: the GET returns B's nonce and B's hit count increases by one. Repeating the same with only one side's peer route present must then show no traffic in either direction (curl exit 28), which cannot currently be distinguished from the both-routes-present case.
