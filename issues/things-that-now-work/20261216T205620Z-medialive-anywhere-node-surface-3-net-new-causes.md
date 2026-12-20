Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: medialive.create-node-on-an-empty-cluster-lists-one-disconnected-node medialive.delete-node-deregisters-it-and-a-later-update-is-refused-as-already-deleted medialive.list-nodes-of-a-cluster-never-created-answers-an-empty-page
Issue-Shape-Id: com.amazonaws.medialive#MediaLive
Issue-Key: medialive.create-node-on-an-empty-cluster-lists-one-disconnected-node|run#14|KeyError|created["InstanceArn"], created["ChannelPlacementGroups"])
Issue-Key: medialive.delete-node-deregisters-it-and-a-later-update-is-refused-as-already-deleted|run#17|AssertionError|assert (gone["Id"], gone["NodeInterfaceMappings"]) == (node_id, []), (
Issue-Key: medialive|ListNodes|BadRequestException
Issue-Finder-Service: com.amazonaws.medialive#MediaLive
Issue-Trace-Services: com.amazonaws.medialive#MediaLive
Issue-Commit: 3c64131a688d48aab3d37526ee6d246f9cf01a72

# MediaLive Anywhere node surface: 3 net-new causes — CreateNode omits InstanceArn, a deregistered node keeps its interface mappings, and ListNodes of an unknown cluster is refused 400

> _Note: this issue was identified against the code base at commit `3c64131a688d48aab3d37526ee6d246f9cf01a72`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateNode

## Description
Three independent defects in the MediaLive Anywhere cluster/node surface, all grounded in replayed behavioral checks. None is covered by an open issue (the closest, 20261213T222904Z-medialive-updatecluster-accepts-an-on-premises-cluster-update-that.md, is about UpdateCluster network mappings and does not cover any of these).

Cause 1 of 3: CreateNode's response omits InstanceArn (and, for a node bound to no hardware, the ChannelPlacementGroups list).
AWS: Smithy: CreateNode output (CreateNodeResponse) declares InstanceArn (jsonName instanceArn, __string) and ChannelPlacementGroups (jsonName channelPlacementGroups, list of __string) alongside Arn/ClusterId/Name/Role/ConnectionState/Id/State/NodeInterfaceMappings; HTTP 201 on POST /prod/clusters/{ClusterId}/nodes. Recorded behavior: a node created on an ON_PREMISES cluster with no hardware attached is returned with InstanceArn as the empty string and ChannelPlacementGroups as the empty list — the members are PRESENT and empty, not absent — together with ConnectionState DISCONNECTED. DescribeNode of that same node likewise carries InstanceArn as "".
Emulator: the CreateNode response body has no instanceArn member at all, so the SDK's parsed response has no 'InstanceArn' key and the check dies with KeyError: 'InstanceArn' while reading (ClusterId, Name, Role, ConnectionState, InstanceArn, ChannelPlacementGroups). ChannelPlacementGroups could not be checked because the read of InstanceArn raised first; the serializer must emit both.
Why: a client that reads node['InstanceArn'] to learn whether a node has claimed hardware (the documented way to tell a registered node from a placeholder) gets a KeyError/absent field rather than the empty string AWS returns, so every Anywhere onboarding flow that branches on it breaks against the emulator and nowhere else.
Fix: the CreateNode handler's response serializer (and the shared node-to-response projection used by DescribeNode/ListNodes), which must always emit instanceArn and channelPlacementGroups for a node, defaulting them to "" and [] when the node holds no instance and belongs to no placement group.
Traces: medialive.create-node-on-an-empty-cluster-lists-one-disconnected-node.

Cause 2 of 3: a node that has been deregistered by DeleteNode still reports its NodeInterfaceMappings.
AWS: Smithy: DeleteNode/DescribeNode operate on the same node resource; DescribeNode output carries NodeInterfaceMappings (jsonName nodeInterfaceMappings, list of NodeInterfaceMapping) and State (NodeState). Recorded behavior: after DeleteNode is accepted (HTTP 202, State DEREGISTERING/DEREGISTERED) and the node settles in State DEREGISTERED, DescribeNode returns the node's Id unchanged with NodeInterfaceMappings as the EMPTY list — deregistration releases the node's logical-to-physical interface bindings — and the node no longer appears in ListNodes.
Emulator: once the node reaches DEREGISTERED, DescribeNode still returns the mappings the node was created with. Observed: the deregistered node reads Id/NodeInterfaceMappings as ('<node id>', [{'LogicalInterfaceName': 'uplink0', 'NetworkInterfaceMode': 'NAT', 'PhysicalInterfaceName': 'ens5'}]) where [] was required (the interface names here are the request's values filling the template, not part of the requirement).
Why: a client that polls DescribeNode after DeleteNode to confirm the node has given up its network bindings before re-registering different hardware on the same physical interface sees bindings that AWS has already released, and so either waits forever or re-registers onto an interface it believes is still taken.
Fix: the DeleteNode handler's state transition for the node record (the part that moves the node to DEREGISTERED), which must clear the node's interface mappings as part of deregistration so every later read projects them as [].
Traces: medialive.delete-node-deregisters-it-and-a-later-update-is-refused-as-already-deleted.

Cause 3 of 3: ListNodes of a cluster id that was never created is refused instead of answering an empty page.
AWS: Smithy: ListNodes (GET /prod/clusters/{ClusterId}/nodes, http code 200, paginated items=Nodes) models BadGateway/BadRequest/Forbidden/GatewayTimeout/InternalServerError/TooManyRequests — notably NO NotFoundException, unlike DescribeNode and CreateNode which both model NotFoundException (404). Recorded behavior matches the model: ListNodes with an unknown ClusterId answers HTTP 200 with Nodes = [] and no NextToken, while DescribeCluster and CreateNode on that same id are refused 404 NotFoundException with the message "Cluster <cluster ARN> not found" (fixed text "Cluster " ... " not found" around the cluster ARN built from the request's cluster id).
Emulator: ListNodes with an unknown ClusterId is refused with HTTP 400 and error code BadRequestException, message "Cluster arn:aws:medialive:<region>:<account>:cluster:<cluster id> not found" (the ARN here is the request's id in the emulator's partition, not a fixed value). The call never reaches the empty-page answer, so the check's later DescribeCluster/CreateNode 404 assertions were not even reached.
Why: a client that enumerates nodes across cluster ids it holds — including ids already torn down — treats a 4xx as a hard failure rather than "no nodes", so inventory and cleanup loops abort on the emulator where AWS hands back an empty page; and the chosen code (BadRequestException) is not even the not-found code AWS uses for the sibling operations.
Fix: the ListNodes handler's cluster lookup, which must not refuse on an unresolved cluster id but return 200 with an empty Nodes list (leaving the 404 NotFoundException refusal to DescribeCluster/CreateNode/DeleteNode).
Traces: medialive.list-nodes-of-a-cluster-never-created-answers-an-empty-page.

## Evidence
Cause 1 — medialive.create-node-on-an-empty-cluster-lists-one-disconnected-node
  Expected (AWS/Smithy CreateNodeResponse): (ClusterId, Name, Role, ConnectionState, InstanceArn, ChannelPlacementGroups) == (<cluster id>, <requested name>, 'ACTIVE', 'DISCONNECTED', '', [])
  Actual (emulator): KeyError: 'InstanceArn' — the response carries no instanceArn member.

Cause 2 — medialive.delete-node-deregisters-it-and-a-later-update-is-refused-as-already-deleted
  Expected (AWS): after the node settles DEREGISTERED, DescribeNode -> (Id, NodeInterfaceMappings) == (<node id>, [])
  Actual (emulator): AssertionError: the deregistered node reads Id/NodeInterfaceMappings ('9000000', [{'LogicalInterfaceName': 'uplink0', 'NetworkInterfaceMode': 'NAT', 'PhysicalInterfaceName': 'ens5'}])

Cause 3 — medialive.list-nodes-of-a-cluster-never-created-answers-an-empty-page
  Expected (AWS): ListNodes(ClusterId=<never-created id>) -> HTTP 200, Nodes == [], no NextToken (ListNodes models no NotFoundException)
  Actual (emulator): botocore.errorfactory.BadRequestException: An error occurred (BadRequestException) when calling the ListNodes operation: Cluster arn:aws:medialive:us-west-2:000000000000:cluster:0000000 not found (HTTP 400)

## Steps to Reproduce
1. Create an IAM role MediaLive can assume, a MediaLive network (CreateNetwork with one IpPool) and an ON_PREMISES cluster (CreateCluster with NetworkSettings binding logical interface 'uplink0' to that network); wait for the cluster to reach ACTIVE.
2. Cause 1: CreateNode(ClusterId=<cluster>, Name=<name>, Role='ACTIVE', NodeInterfaceMappings=[{LogicalInterfaceName:'uplink0', NetworkInterfaceMode:'NAT', PhysicalInterfaceName:'ens5'}], RequestId=<uuid>). Read InstanceArn and ChannelPlacementGroups from the response — AWS returns '' and []; the emulator omits instanceArn entirely.
3. Cause 2: DeleteNode(ClusterId=<cluster>, NodeId=<node>), poll DescribeNode until State == 'DEREGISTERED', then read NodeInterfaceMappings — AWS returns []; the emulator still returns the creation mappings.
4. Cause 3: ListNodes(ClusterId='0000000') for a cluster id never created — AWS answers HTTP 200 with Nodes == []; the emulator raises BadRequestException (HTTP 400) 'Cluster <arn> not found'. (DescribeCluster and CreateNode on that same id are the calls that must 404 NotFoundException 'Cluster <arn> not found'.)
