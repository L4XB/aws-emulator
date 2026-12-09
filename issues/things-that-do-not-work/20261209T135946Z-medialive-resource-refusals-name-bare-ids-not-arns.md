Issue-Source: trace-sweep-divergence
Issue-Trace: medialive-anywhere-cluster-without-nodes-refusals
Issue-Step: task#7
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: medialive-anywhere-cluster-without-nodes-refusals medialive-cluster-alerts-on-a-node-less-cluster medialive-cluster-lifecycle-on-own-network medialive-network-rename-reroute-and-delete medialive-channel-placement-group-lifecycle
Issue-Shape-Id: com.amazonaws.medialive#MediaLive
Issue-Key: medialive|UpdateNodeState|4xx->4xx|$.message
Issue-Key: medialive|ListClusterAlerts|4xx->4xx|$.message
Issue-Key: medialive|DescribeCluster|4xx->4xx|$.message
Issue-Key: medialive|DescribeNetwork|4xx->4xx|$.message
Issue-Key: medialive|DescribeChannelPlacementGroup|4xx->4xx|$.message
Issue-Key: medialive|UpdateChannelPlacementGroup|4xx->4xx|$.message
Issue-Key: medialive|CreateChannelPlacementGroup|2xx->2xx|$.arn
Issue-Key: medialive|CreateChannelPlacementGroup|2xx->2xx|$.tags
Issue-Key: medialive|DescribeChannelPlacementGroup|2xx->2xx|$.arn
Issue-Key: medialive|DescribeChannelPlacementGroup|2xx->2xx|$.tags
Issue-Key: medialive|ListChannelPlacementGroups|2xx->2xx|$.channelPlacementGroups[*]
Issue-Key: medialive|ListChannelPlacementGroups|2xx->2xx|$.nextToken
Issue-Key: medialive|UpdateChannelPlacementGroup|2xx->2xx|$.arn
Issue-Key: medialive|UpdateChannelPlacementGroup|2xx->2xx|$.tags
Issue-Key: medialive|DeleteChannelPlacementGroup|2xx->2xx|$.arn
Issue-Key: medialive|DeleteChannelPlacementGroup|2xx->2xx|$.tags
Issue-Key: medialive|UpdateChannelPlacementGroup|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: medialive|UpdateChannelPlacementGroup|4xx->4xx|status
Issue-Key: medialive|ListNodes|2xx->2xx|$.nextToken
Issue-Key: medialive|ListClusterAlerts|2xx->2xx|$.nextToken
Issue-Key: medialive|ListClusterAlerts|4xx->2xx|$.message
Issue-Key: medialive|ListClusterAlerts|4xx->2xx|$headers.x-amzn-errortype
Issue-Key: medialive|ListClusterAlerts|4xx->2xx|status
Issue-Commit: 8ad954f83f7a6e7b84f5b4efdbb201c5ca060a2c

# medialive resource refusals name bare ids not ARNs, placement-group ARNs omit the cluster, and listings drop the empty nextToken

> _Note: this issue was identified against the code base at commit `8ad954f83f7a6e7b84f5b4efdbb201c5ca060a2c`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UpdateNodeState

## Description
MediaLive identifies resources by bare id where AWS uses an ARN — in refusal messages and in the channel-placement-group ARN itself — misclassifies one refusal, omits another, and drops the empty continuation token from three paginated listings. This bundle has 6 causes; all six must be closed before submitting.

Cause 1 of 6 — not-found refusals carry a bare resource id where AWS carries the resource ARN.
AWS: the not-found refusal of a MediaLive Anywhere resource is 404 NotFoundException (Smithy: NotFoundException, httpError 404, modeled on DescribeNetwork, DescribeCluster and ListClusterAlerts) whose message is "<ResourceType> <resource arn> not found" — fixed text being the type word and " not found", and the variable part being the resource's full ARN, arn:<partition>:medialive:<region>:<account>:<type>:<id> for a cluster or network and arn:<partition>:medialive:<region>:<account>:node:<cluster id>/<node id> for a node. The id alone never appears.
Emulator: the same 404 NotFoundException with the same type word, but the variable slot is filled with the bare id — "Node 1796824023 not found", "Cluster 0000000 not found", "Cluster 999999999 not found", "Network 9999999 not found".
Why: the ARN is the identity a client logs, feeds to IAM, and matches against the ARN it asked about. A message carrying only the id cannot be correlated back to a partition/region/account-qualified resource, so cross-region and cross-account diagnosis loses the only identifier AWS supplies, and a caller that parses the ARN out of the message gets nothing. (The fixed issue 20261029T201850Z-medialive-not-found-refusals-carry-emulator-authored-resource.md covered a different set of these labels; it is resolved and does not cover these steps.)
Fix: the shared not-found rendering used by the Anywhere handlers (UpdateNodeState, DescribeCluster, ListClusterAlerts, DescribeNetwork) — build the resource ARN for the message instead of interpolating the path id.
Traces: medialive-anywhere-cluster-without-nodes-refusals#task#7 (UpdateNodeState, node ARN), medialive-cluster-alerts-on-a-node-less-cluster#task#8 (ListClusterAlerts, cluster ARN), medialive-cluster-lifecycle-on-own-network#task#14 (DescribeCluster), medialive-network-rename-reroute-and-delete#task#5 (DescribeNetwork).

Cause 2 of 6 — the channel-placement-group refusals name the wrong resource type and a bare id.
AWS: DescribeChannelPlacementGroup and UpdateChannelPlacementGroup (Smithy: PUT /prod/clusters/{ClusterId}/channelplacementgroups/{ChannelPlacementGroupId}, code 200) refuse an unknown group with 404 and the message "ChannelGroup <arn> not found", and a group whose delete has completed with "ChannelGroup <arn> already deleted" — fixed text "ChannelGroup " plus " not found" / " already deleted", with the group's ARN (resource part channelPlacementGroup:<cluster id>/<group id>) in between. AWS words these with "ChannelGroup", not "ChannelPlacementGroup".
Emulator: "ChannelPlacementGroup 1234567 not found" and "ChannelPlacementGroup 9000000 already deleted" — a different type word and a bare id.
Why: the message text is part of the error contract; a client that matches on AWS's sentence to classify the refusal does not recognise either variant, and again gets no ARN.
Fix: the placement-group not-found/tombstone paths — use AWS's "ChannelGroup" wording with the group's ARN.
Traces: medialive-channel-placement-group-lifecycle#task#11 (Describe, not found), #task#16 (Update, already deleted).

Cause 3 of 6 — a channel placement group's ARN omits the cluster id.
AWS: CreateChannelPlacementGroup (Smithy: POST /prod/clusters/{ClusterId}/channelplacementgroups, code 201, output Arn/Id/ClusterId/Name/Nodes/Channels/State), DescribeChannelPlacementGroup, UpdateChannelPlacementGroup, DeleteChannelPlacementGroup and ListChannelPlacementGroups all answer an ARN whose resource part is "channelPlacementGroup:<cluster id>/<group id>" — a placement group is scoped to its cluster, so both ids appear, the cluster's first. Partition, region and account are the caller's. Recorded behavior only: the model types Arn as a plain string.
Emulator: the resource part is "channelPlacementGroup:<group id>" — the cluster segment is dropped on all five operations.
Why: the ARN is the identity a client stores and hands to IAM policies, tagging and cross-service references. An ARN missing its cluster segment does not resolve back to the group, and a policy written against the real ARN form never matches.
Fix: the ARN builder shared by the placement-group handlers (create, describe, update, delete and the cluster listing) — emit the cluster id ahead of the group id. (Cause 5 of the open behavioral issue 20261209T084240Z-medialive-8-net-new-causes-in-use-network.md describes the same ARN shape from the behavioral suite; it carries no wire replay key for these steps.)
Traces: medialive-channel-placement-group-lifecycle#task#5 (Create), #task#6 (Describe), #task#7 (List), #task#8 (Update), #task#12 (Delete).

Cause 4 of 6 — naming a node the cluster does not hold is refused 422 instead of 404.
AWS: UpdateChannelPlacementGroup refuses a Nodes entry that is not a node of the cluster with 404 NotFoundException and the message "Node <node arn> not found", the ARN being arn:<partition>:medialive:<region>:<account>:node:<cluster id>/<node id> built from the request's cluster and node ids; the group is left unchanged. Recorded behavior for the classification: the model binds BadRequestException 400, ConflictException 409 and UnprocessableEntityException 422 to this operation and NOT NotFoundException, so the model understates the error set.
Emulator: 422 UnprocessableEntityException with "Nodes names <node id>, which is not a Node of Cluster <cluster id> that a ChannelPlacementGroup can be associated with" — wrong status, wrong error code, emulator-authored message.
Why: 404-vs-422 is the difference between "that node does not exist" and "the request was understood but cannot be processed"; SDK error handling and every `except NotFoundException` branch take the wrong path, and the message never yields the node ARN AWS reports.
Fix: the node-resolution step behind UpdateChannelPlacementGroup — raise NotFoundException (404) with the "Node <arn> not found" message. (Cause 6 of 20261209T084240Z-medialive-8-net-new-causes-in-use-network.md is the behavioral-suite twin of this; it carries no replay key for this step.)
Traces: medialive-channel-placement-group-lifecycle#task#10.

Cause 5 of 6 — paginated listings omit the empty nextToken on the last page.
AWS: ListNodes (Smithy: GET /prod/clusters/{ClusterId}/nodes, code 200, paginated inputToken/outputToken NextToken, items Nodes), ListClusterAlerts (GET /prod/clusters/{ClusterId}/alerts, paginated on NextToken, items Alerts) and ListChannelPlacementGroups all return the `nextToken` member as the empty string when the page just served is the last one — the member is present and empty, not absent.
Emulator: `nextToken` is absent (null) in that case.
Why: a client that treats "nextToken present" as "there is more" is unaffected, but one that reads the member unconditionally — or that round-trips the response through a strict schema — sees a shape AWS does not serve. The presence/absence of the member is observable and differs from AWS on every terminal page of these three listings.
Fix: the paginated-listing response builder shared by these handlers — emit nextToken as "" on the terminal page rather than omitting it.
Traces: medialive-anywhere-cluster-without-nodes-refusals#task#5 (ListNodes), medialive-cluster-alerts-on-a-node-less-cluster#task#6 (ListClusterAlerts), medialive-channel-placement-group-lifecycle#task#7 (ListChannelPlacementGroups).

Cause 6 of 6 — ListClusterAlerts on a deleted cluster answers 200 instead of 404.
AWS: ListClusterAlerts on a cluster whose delete has been accepted answers 404 NotFoundException (modeled: NotFoundException httpError 404) with the message "Cluster <cluster arn> already deleted" — fixed text "Cluster " and " already deleted" with the cluster's ARN between them.
Emulator: 200 with an alert list, so the tombstone is invisible on this read path.
Why: a monitoring client that lists alerts in a loop never learns the cluster is gone; it keeps polling a resource AWS reports as deleted, and the loop that should terminate on 404 runs forever. It also contradicts the emulator's own tombstone handling on the sibling cluster operations.
Fix: ListClusterAlerts' handler — apply the same deleted-cluster guard the other cluster reads apply, raising NotFoundException with the ARN-bearing message.
Traces: medialive-cluster-alerts-on-a-node-less-cluster#task#12.

## Evidence
Replay of simparity-wire-aws-v1 against this checkout; every entry is a mismatch cluster with service medialive. Ids and generated names below are per-run fillers, not requirements.

1. Cause 1 — UpdateNodeState medialive-anywhere-cluster-without-nodes-refusals#task#7, 404 on both sides: `$.message: value_mismatch (expected 'Node arn:aws:medialive:us-west-2:000000000000:node:8000000/1796824023 not found', got 'Node 1796824023 not found')`. ListClusterAlerts medialive-cluster-alerts-on-a-node-less-cluster#task#8: expected 'Cluster arn:aws:medialive:us-west-2:000000000000:cluster:0000000 not found', got 'Cluster 0000000 not found'. DescribeCluster medialive-cluster-lifecycle-on-own-network#task#14: expected 'Cluster arn:...:cluster:999999999 not found', got 'Cluster 999999999 not found'. DescribeNetwork medialive-network-rename-reroute-and-delete#task#5: expected 'Network arn:...:network:9999999 not found', got 'Network 9999999 not found'.
2. Cause 2 — DescribeChannelPlacementGroup medialive-channel-placement-group-lifecycle#task#11, 404 both sides: expected 'ChannelGroup arn:aws:medialive:us-west-2:000000000000:channelGroup:8000000/1234567 not found', got 'ChannelPlacementGroup 1234567 not found'. UpdateChannelPlacementGroup #task#16, 404 both sides: expected 'ChannelGroup arn:aws:medialive:us-west-2:000000000000:channelPlacementGroup:8000000/9000000 already deleted', got 'ChannelPlacementGroup 9000000 already deleted'.
3. Cause 3 — CreateChannelPlacementGroup #task#5, 201 both sides: `$.arn: value_mismatch (expected 'arn:aws:medialive:us-west-2:000000000000:channelPlacementGroup:8000000/{{group_id}}', got 'arn:aws:medialive:us-west-2:000000000000:channelPlacementGroup:9000000')`. Same `$.arn` divergence on Describe (#task#6, 3 steps), List (#task#7, 2 steps), Update (#task#8) and Delete (#task#12, 2 steps).
4. Cause 4 — UpdateChannelPlacementGroup #task#10: `status: expected 404, got 422`; expected `$.message` 'Node arn:aws:medialive:us-west-2:000000000000:node:8000000/1234567 not found', got 'Nodes names 1234567, which is not a Node of Cluster 8000000 that a ChannelPlacementGroup can be associated with'; `$headers.x-amzn-errortype: shape_mismatch (got 'UnprocessableEntityException')`.
5. Cause 5 — ListNodes medialive-anywhere-cluster-without-nodes-refusals#task#5, 200 both sides: `$.nextToken: missing (expected '', got None)`. ListClusterAlerts medialive-cluster-alerts-on-a-node-less-cluster#task#6 (2 steps): same. ListChannelPlacementGroups medialive-channel-placement-group-lifecycle#task#7 (2 steps): same.
6. Cause 6 — ListClusterAlerts medialive-cluster-alerts-on-a-node-less-cluster#task#12: `status: expected 404, got 200`; expected `$.message` 'Cluster arn:aws:medialive:us-west-2:000000000000:cluster:8000000 already deleted' and an x-amzn-errortype header, got a 200 body with neither.

Model references used (services/service-com-amazonaws-medialive-medialive/smithy-model): UpdateNodeState PUT /prod/clusters/{ClusterId}/nodes/{NodeId}/state code 201 with BadRequestException 400 / ConflictException 409 / UnprocessableEntityException 422; DescribeCluster GET /prod/clusters/{ClusterId} code 200 and DescribeNetwork GET /prod/networks/{NetworkId} code 200, both with NotFoundException 404; ListNodes GET /prod/clusters/{ClusterId}/nodes code 200 paginated {inputToken: NextToken, outputToken: NextToken, items: Nodes, pageSize: MaxResults}; ListClusterAlerts GET /prod/clusters/{ClusterId}/alerts code 200 paginated with NotFoundException 404; CreateChannelPlacementGroup POST /prod/clusters/{ClusterId}/channelplacementgroups code 201 and UpdateChannelPlacementGroup PUT .../{ChannelPlacementGroupId} code 200 — both model BadRequestException 400, ConflictException 409 and UnprocessableEntityException 422 and NOT NotFoundException, and type Arn as a plain string.

## Steps to Reproduce
1. Clone this checkout, boot the emulator and replay the wire corpus simparity-wire-aws-v1. Every step below is one recorded fixture step.
2. Cause 1: PUT /prod/clusters/{clusterId}/nodes/{unknownNodeId}/state (medialive-anywhere-cluster-without-nodes-refusals#task#7) -> expect 404 'Node arn:aws:medialive:<region>:<account>:node:<clusterId>/<nodeId> not found'; observe 'Node <nodeId> not found'. Repeat with GET /prod/clusters/{unknown}/alerts (medialive-cluster-alerts-on-a-node-less-cluster#task#8), GET /prod/clusters/{unknown} (medialive-cluster-lifecycle-on-own-network#task#14) and GET /prod/networks/{unknown} (medialive-network-rename-reroute-and-delete#task#5).
3. Cause 2: GET /prod/clusters/{clusterId}/channelplacementgroups/{unknownGroupId} (medialive-channel-placement-group-lifecycle#task#11) -> expect 'ChannelGroup <arn> not found'. Then delete a group and PUT it again (#task#16) -> expect 'ChannelGroup <arn> already deleted'; observe the 'ChannelPlacementGroup <id> ...' wording both times.
4. Cause 3: POST /prod/clusters/{clusterId}/channelplacementgroups (#task#5) -> expect arn resource part 'channelPlacementGroup:<clusterId>/<groupId>'; observe 'channelPlacementGroup:<groupId>'. Confirm the same on GET (#task#6), GET .../channelplacementgroups (#task#7), PUT (#task#8) and DELETE (#task#12).
5. Cause 4: PUT /prod/clusters/{clusterId}/channelplacementgroups/{groupId} with nodes=['1234567'] where the cluster holds no such node (#task#10) -> expect 404 NotFoundException 'Node <node arn> not found' and the group unchanged; observe 422 UnprocessableEntityException with the 'Nodes names ...' message.
6. Cause 5: GET /prod/clusters/{clusterId}/nodes on an empty cluster (medialive-anywhere-cluster-without-nodes-refusals#task#5) -> expect nextToken '' present in the body; observe it absent. Same for GET /prod/clusters/{clusterId}/alerts (medialive-cluster-alerts-on-a-node-less-cluster#task#6) and GET /prod/clusters/{clusterId}/channelplacementgroups (medialive-channel-placement-group-lifecycle#task#7).
7. Cause 6: DELETE /prod/clusters/{clusterId}, then GET /prod/clusters/{clusterId}/alerts (medialive-cluster-alerts-on-a-node-less-cluster#task#12) -> expect 404 NotFoundException 'Cluster <arn> already deleted'; observe 200 with an alerts list.
