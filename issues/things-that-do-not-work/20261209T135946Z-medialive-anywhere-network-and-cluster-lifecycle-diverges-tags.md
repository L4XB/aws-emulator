Issue-Source: trace-sweep-divergence
Issue-Trace: medialive-anywhere-cluster-without-nodes-refusals
Issue-Step: setup#2
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: medialive-anywhere-cluster-without-nodes-refusals medialive-anywhere-network-lifecycle medialive-channel-placement-group-lifecycle medialive-cluster-alerts-on-a-node-less-cluster medialive-cluster-lifecycle-on-own-network medialive-network-rename-reroute-and-delete network-create-describe-and-delete
Issue-Shape-Id: com.amazonaws.medialive#MediaLive
Issue-Key: medialive|CreateNetwork|2xx->2xx|$.state
Issue-Key: medialive|CreateNetwork|2xx->2xx|$.tags
Issue-Key: medialive|CreateCluster|2xx->2xx|$.tags
Issue-Key: medialive|DescribeCluster|2xx->2xx|$.tags
Issue-Key: medialive|DeleteCluster|2xx->2xx|$.tags
Issue-Key: medialive|DescribeNetwork|2xx->2xx|$.tags
Issue-Key: medialive|DeleteNetwork|2xx->2xx|$.tags
Issue-Key: medialive|DescribeNetwork|2xx->2xx|$
Issue-Key: medialive|DescribeNetwork|2xx->2xx|$.state
Issue-Key: medialive|UpdateNetwork|2xx->2xx|$.state
Issue-Key: medialive|UpdateNetwork|2xx->2xx|$.tags
Issue-Key: medialive|ListNetworks|2xx->2xx|$.networks[arn="arn:aws:medialive:us-west-2:000000000000:network:8000000"].state
Issue-Key: medialive|DeleteNetwork|2xx->2xx|$.state
Issue-Key: medialive|DescribeNetwork|2xx->2xx|$.associatedClusterIds[*]
Issue-Key: medialive|DeleteNetwork|4xx->4xx|$.message
Issue-Key: medialive|CreateNetwork|4xx->4xx|$.message
Issue-Key: medialive|UpdateCluster|4xx->2xx|$.message
Issue-Key: medialive|UpdateCluster|4xx->2xx|$headers.x-amzn-errortype
Issue-Key: medialive|UpdateCluster|4xx->2xx|status
Issue-Key: medialive|DescribeCluster|2xx->2xx|$.name
Issue-Key: medialive|UpdateCluster|2xx->2xx|$.tags
Issue-Key: medialive|UpdateCluster|2xx->2xx|status
Issue-Key: medialive|UpdateCluster|4xx->4xx|$.message
Issue-Key: medialive|UpdateCluster|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: medialive|UpdateCluster|4xx->4xx|status
Issue-Key: medialive|CreateNodeRegistrationScript|4xx->2xx|$.message
Issue-Key: medialive|CreateNodeRegistrationScript|4xx->2xx|$headers.x-amzn-errortype
Issue-Key: medialive|CreateNodeRegistrationScript|4xx->2xx|status
Issue-Commit: 8ad954f83f7a6e7b84f5b4efdbb201c5ca060a2c

# medialive Anywhere network and cluster lifecycle diverges: tags dropped, states never settle, refusals misworded or missing

> _Note: this issue was identified against the code base at commit `8ad954f83f7a6e7b84f5b4efdbb201c5ca060a2c`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateNetwork

## Description
MediaLive Anywhere's network/cluster surface diverges from AWS on the response body, on the resource state machine and on four refusals. This bundle has 10 causes; all ten must be closed before submitting.

Cause 1 of 10 — every Anywhere resource response drops the tags map.
AWS: CreateNetwork (Smithy: POST /prod/networks, code 201, input member Tags -> Tags map), CreateCluster (POST /prod/clusters, code 201, input Tags), DescribeNetwork (GET /prod/networks/{NetworkId}, code 200), DescribeCluster (GET /prod/clusters/{ClusterId}, code 200), DeleteCluster (code 202) and DeleteNetwork (DELETE /prod/networks/{NetworkId}, code 202) all echo the resource's tag map back in a `tags` member whose contents are exactly the keys and values the create request supplied (and whatever CreateTags/DeleteTags have since changed). Recorded behavior only for the member's presence on the response: the modeled CreateNetworkResponse / DescribeNetworkResponse / CreateClusterResponse / DescribeClusterResponse shapes list only Arn, Id, Name, IpPools/NetworkSettings, Routes, State, AssociatedClusterIds/ChannelIds/ClusterType/InstanceRoleArn and carry NO Tags member at all, so the model understates the wire — the recordings show `tags` present on all six.
Emulator: `tags` is absent (null) from every one of those responses, for a resource that was created with a non-empty Tags map.
Why: tags are the only way a client correlates a MediaLive Anywhere resource back to the stack, cost centre or test run that created it. A client that reads tags from the create/describe response (instead of paying for a separate ListTagsForResource) sees an untagged resource, so tag-driven cleanup sweeps skip it and tag-based ownership checks fail open.
Fix: the network / cluster / placement-group response serializers in the MediaLive crate — project the stored tag map onto the response for create, describe, update and delete alike.
Traces: medialive-anywhere-cluster-without-nodes-refusals#setup#2 (CreateNetwork), #setup#3 (CreateCluster), #task#4 (DescribeCluster), #task#10 (DeleteCluster), #task#13 (DescribeNetwork), medialive-cluster-alerts-on-a-node-less-cluster#task#13 (DeleteNetwork).

Cause 2 of 10 — a network is never observed in state IDLE.
AWS: CreateNetwork answers State "IDLE" for a network with no cluster attached, and DescribeNetwork (code 200), UpdateNetwork (PUT /prod/networks/{NetworkId}, code 200) and ListNetworks keep reading IDLE while nothing holds it (Smithy: State -> NetworkState enum {CREATING, CREATE_FAILED, ACTIVE, DELETING, IDLE, IN_USE, UPDATING, DELETE_FAILED, DELETED}; the enum is modeled, the settling rule is recorded behavior only). IDLE — not ACTIVE, not CREATING, not UPDATING — is the settled state of an unattached MediaLive Anywhere network.
Emulator: CreateNetwork answers "CREATING", DescribeNetwork and ListNetworks answer "ACTIVE", and UpdateNetwork answers "UPDATING"; a poll for IDLE never succeeds (the replay gave up after 37 attempts / 180 s).
Why: IDLE vs IN_USE is the documented signal a client uses to decide whether a network may be deleted or is held by a cluster. A network that permanently reads ACTIVE/CREATING makes every create-then-use and delete-ordering wait hang until its own timeout, and no client can distinguish "free" from "held".
Fix: the network state machine behind CreateNetwork/UpdateNetwork/DescribeNetwork/ListNetworks — settle an unattached network at IDLE and reserve IN_USE for one a cluster maps.
Traces: medialive-anywhere-network-lifecycle#task#2 (DescribeNetwork, poll for IDLE), #task#4 (UpdateNetwork -> UPDATING), #task#6 (ListNetworks -> ACTIVE), medialive-cluster-alerts-on-a-node-less-cluster#task#3, medialive-anywhere-cluster-without-nodes-refusals#setup#2 (CreateNetwork -> CREATING).

Cause 3 of 10 — DeleteNetwork answers State DELETING instead of DELETED.
AWS: DeleteNetwork (Smithy: DELETE /prod/networks/{NetworkId}, code 202, output State -> NetworkState which models both DELETING and DELETED) answers 202 with State "DELETED" for a network that had nothing attached — the delete is already complete at the point the call returns, so the terminal state, not the transitional one, is reported.
Emulator: State "DELETING".
Why: a client that treats DELETING as "still going" polls DescribeNetwork afterwards and, because the network is gone, takes the 404 path as a failure rather than as completion; teardown loops either loop forever or report spurious errors.
Fix: DeleteNetwork's handler/state transition — report DELETED when the delete settles synchronously.
Traces: medialive-anywhere-cluster-without-nodes-refusals#task#12.

Cause 4 of 10 — DescribeNetwork reports an associatedClusterIds entry where AWS reports none.
AWS: DescribeNetwork's AssociatedClusterIds (Smithy: output member associatedClusterIds -> list of string) is empty for the network in this recording even while a cluster exists in the account, and the network reads IDLE alongside it.
Emulator: associatedClusterIds carries the cluster id, and the network reads ACTIVE.
Why: associatedClusterIds is what a client reads to decide whether a network is safe to delete. Reporting an association AWS does not report makes callers refuse a delete AWS would accept, and makes the "detach everything first" loop look unfinishable.
Fix: the network projection's association list — populate it from the same relation DeleteNetwork's in-use check consults, and keep it empty where AWS reports none.
Traces: medialive-anywhere-cluster-without-nodes-refusals#task#8.

Cause 5 of 10 — DeleteNetwork's in-use refusal is worded by the emulator.
AWS: DeleteNetwork refuses a network still referenced by a cluster's NetworkSettings.InterfaceMappings with 409 ConflictException (Smithy: ConflictException, httpError 409, modeled on DeleteNetwork) and the message "network cannot be deleted because it is still in use". That message is entirely fixed text: no id, name or count appears in it, so nothing in it comes from the request or from state (recorded behavior for the wording; the model documents no message).
Emulator: 409 ConflictException (code matches) with a self-composed message of the form "Network <network id> still has <n> associated resource(s) (<cluster id>); a network must have no resources associated with it to be deleted".
Why: the message is part of the error contract. A client matching AWS's fixed sentence to tell "still attached, detach and retry" from other 409s does not recognise the emulator's text, and operators see a sentence AWS never emits.
Fix: the DeleteNetwork handler's in-use rejection path — emit AWS's fixed sentence rather than composing one from the referencing resources. (The open behavioral issue 20261209T084240Z-medialive-8-net-new-causes-in-use-network.md describes the same wording from the behavioral suite; it carries no wire replay key and does not cover this fixture step.)
Traces: medialive-anywhere-cluster-without-nodes-refusals#task#9.

Cause 6 of 10 — CreateNetwork's invalid-IP-pool refusal does not name the offending CIDR.
AWS: CreateNetwork refuses an IpPools entry whose Cidr is not a valid IPv4 CIDR (e.g. a 33-bit prefix) with 400 BadRequestException (Smithy: BadRequestException httpError 400, modeled on CreateNetwork) and the message "The IP Pool CIDR <cidr> needs to be a valid IPv4 CIDR." — fixed text "The IP Pool CIDR " and " needs to be a valid IPv4 CIDR.", with the rejected Cidr string copied verbatim from the request between them.
Emulator: 400 BadRequestException (code and status match) with "Every IP pool needs to have a valid IPv4 CIDR." — a generic sentence naming neither the value nor which entry failed.
Why: with several pools in one request the AWS message is the only thing identifying the rejected entry; error surfacing and automated remediation lose the offending value.
Fix: CreateNetwork's IP-pool validation — raise per entry with AWS's template filled from the request's Cidr. (Same wording defect as cause 4 of the open issue 20261209T084240Z-medialive-8-net-new-causes-in-use-network.md, which covers UpdateNetwork from the behavioral suite and carries no replay key for this step.)
Traces: medialive-anywhere-network-lifecycle#task#3.

Cause 7 of 10 — UpdateCluster accepts an ON_PREMISES cluster update that leaves it with no interface network mapping, and the rename then sticks.
AWS: UpdateCluster (Smithy: PUT /prod/clusters/{ClusterId}, code 200, input NetworkSettings -> ClusterNetworkSettingsUpdateRequest, errors include BadRequestException httpError 400) refuses an update that would leave a cluster of ClusterType ON_PREMISES with an empty InterfaceMappings list, with 400 BadRequestException and the message "Clusters of type ON_PREMISES must have at least one interface network mapping." — entirely fixed text, with no value taken from the request. Nothing in the request is applied, so a Name sent in the same call does not take effect.
Emulator: the request is accepted with 200, and the subsequent DescribeCluster reports the new name ("<name>-renamed"), proving the refused update was committed.
Why: the cluster is left in a configuration AWS does not allow — a cluster with no network mapping cannot host a channel — and the partially-applied rename makes the client's view of the cluster disagree with what AWS would hold. A caller relying on the refusal to validate its own config gets no signal at all.
Fix: UpdateCluster's validation, ahead of any mutation — enforce the "at least one interface network mapping for ON_PREMISES" rule and reject with AWS's fixed sentence, leaving name and mappings untouched.
Traces: medialive-cluster-lifecycle-on-own-network#task#7 (the accepted 200), #task#8 (DescribeCluster showing the committed rename).

Cause 8 of 10 — a successful UpdateCluster answers 200 instead of 202.
AWS: UpdateCluster answers HTTP 202 for an accepted cluster update. Recorded behavior only, and the model understates it: the Smithy http trait on UpdateCluster declares code 200 while the recording shows 202 — the update is asynchronous, so AWS reports "accepted", not "done".
Emulator: 200.
Why: the status code is how a client distinguishes a completed change from an accepted-and-settling one. A 200 tells the caller the cluster is already in its new shape, so it reads NetworkSettings/State straight away instead of polling DescribeCluster, and acts on a pre-update view.
Fix: UpdateCluster's handler/response mapping — answer 202 on the accepted path.
Traces: medialive-cluster-lifecycle-on-own-network#task#9.

Cause 9 of 10 — UpdateCluster on a deleted cluster answers 400 BadRequestException instead of 404 NotFoundException, with a bare id.
AWS: UpdateCluster on a cluster whose delete has completed answers 404 NotFoundException with the message "Cluster <cluster arn> already deleted" — fixed text "Cluster " and " already deleted", with the cluster's full ARN (arn:<partition>:medialive:<region>:<account>:cluster:<cluster id>) between them. Recorded behavior for the classification: NotFoundException is not among UpdateCluster's modeled errors (the model binds BadRequestException 400, ConflictException 409 and TooManyRequestsException 429), so the model understates the error set here.
Emulator: 400 BadRequestException with "Cluster <cluster id> already deleted" — wrong status, wrong error code, and a bare id where AWS puts an ARN.
Why: 404-vs-400 is the difference between "gone" and "your request was malformed". Every `except NotFoundException` / `if status == 404` tombstone branch takes the wrong path and surfaces a client error instead of treating the resource as absent, and the bare id cannot be fed back to IAM or to a cross-service reference.
Fix: UpdateCluster's tombstone path — raise NotFoundException (404) and render the cluster ARN in the message.
Traces: medialive-cluster-lifecycle-on-own-network#task#13.

Cause 10 of 10 — CreateNodeRegistrationScript accepts a request that names no node id.
AWS: CreateNodeRegistrationScript (Smithy: POST /prod/clusters/{ClusterId}/nodeRegistrationScript, code 200, input members Id, Name, NodeInterfaceMappings, Role, RequestId; errors include BadRequestException httpError 400) refuses a request whose Id is absent with 400 BadRequestException and the message "node id not specified" — entirely fixed text, no value from the request — and hands out no script.
Emulator: 200 with a registration script, so a script is minted for a node the caller never identified.
Why: the script is the credential a node uses to join the cluster. Minting one without a node id means a client with a malformed request gets a usable artifact instead of the refusal AWS gives, so the error is only discovered when the node fails to register, and validation tests of the caller's own input handling pass against the emulator and fail against AWS.
Fix: CreateNodeRegistrationScript's input validation — require Id and refuse with AWS's fixed sentence before generating anything.
Traces: medialive-anywhere-cluster-without-nodes-refusals#task#6.

## Evidence
Replay of simparity-wire-aws-v1 against this checkout; every entry is a mismatch cluster with service medialive. Generated ids, network/cluster names and timestamps below are per-run fillers, not requirements.

1. Cause 1 — CreateNetwork, medialive-anywhere-cluster-without-nodes-refusals#setup#2: `$.tags: missing (expected {'sim2real': 'anywhere-cluster-without-nodes-refusals'}, got None)`. Same `$.tags: missing` on CreateCluster (#setup#3, 4 steps clustered), DescribeCluster (#task#4, 8 steps), DeleteCluster (#task#10, 3 steps), DescribeNetwork (#task#13, 6 steps) and DeleteNetwork (medialive-cluster-alerts-on-a-node-less-cluster#task#13, 2 steps).
2. Cause 2 — CreateNetwork #setup#2: `$.state: value_mismatch (expected 'IDLE', got 'CREATING')`. DescribeNetwork medialive-anywhere-network-lifecycle#task#2: `$.state: poll: not in ['IDLE'] after 37 attempt(s) (expected 'IDLE', got 'ACTIVE')`, and `$: poll capped at 180s`. UpdateNetwork #task#4: `$.state: value_mismatch (expected 'IDLE', got 'UPDATING')`. ListNetworks #task#6: `$.networks[arn=...].state: value_mismatch (expected 'IDLE', got 'ACTIVE')`. DescribeNetwork medialive-cluster-alerts-on-a-node-less-cluster#task#3: same, poll gave up after 30 attempts.
3. Cause 3 — DeleteNetwork medialive-anywhere-cluster-without-nodes-refusals#task#12 (4 steps clustered), status 202 on both sides: `$.state: value_mismatch (expected 'DELETED', got 'DELETING')`.
4. Cause 4 — DescribeNetwork #task#8 (2 steps), status 200: `$.associatedClusterIds[0]: extra (expected None, got '8000000')` alongside `$.state: value_mismatch (expected 'IDLE', got 'ACTIVE')`.
5. Cause 5 — DeleteNetwork #task#9, status 409 on both sides: expected `$.message` 'network cannot be deleted because it is still in use'; got 'Network 8000000 still has 1 associated resource(s) (8000000); a network must have no resources associated with it to be deleted'.
6. Cause 6 — CreateNetwork medialive-anywhere-network-lifecycle#task#3, status 400 on both sides: expected 'The IP Pool CIDR 192.0.2.0/33 needs to be a valid IPv4 CIDR.'; got 'Every IP pool needs to have a valid IPv4 CIDR.'
7. Cause 7 — UpdateCluster medialive-cluster-lifecycle-on-own-network#task#7: `status: expected 400, got 200`; expected `$.message` 'Clusters of type ON_PREMISES must have at least one interface network mapping.' and `$headers.x-amzn-errortype` present, got neither. Follow-on DescribeCluster #task#8: `$.name: value_mismatch (expected 'sim2real-probe-mlcl-d80c4d11', got 'sim2real-probe-mlcl-d80c4d11-renamed')`.
8. Cause 8 — UpdateCluster #task#9: `status: expected 202, got 200`.
9. Cause 9 — UpdateCluster #task#13: `status: expected 404, got 400`; expected `$.message` 'Cluster arn:aws:medialive:us-west-2:000000000000:cluster:8000000 already deleted', got 'Cluster 8000000 already deleted'; `$headers.x-amzn-errortype: shape_mismatch (got 'BadRequestException')`.
10. Cause 10 — CreateNodeRegistrationScript #task#6: `status: expected 400, got 200`; expected `$.message` 'node id not specified' and an x-amzn-errortype header, got a 200 body with neither.

Model references used (services/service-com-amazonaws-medialive-medialive/smithy-model): CreateNetwork POST /prod/networks code 201 with input Tags -> Tags and output {Arn, AssociatedClusterIds, Id, IpPools, Name, Routes, State} — no Tags member modeled on the response; DescribeNetwork GET /prod/networks/{NetworkId} code 200; DeleteNetwork DELETE /prod/networks/{NetworkId} code 202 with ConflictException 409, NotFoundException 404, BadRequestException 400; NetworkState enum {CREATING, CREATE_FAILED, ACTIVE, DELETING, IDLE, IN_USE, UPDATING, DELETE_FAILED, DELETED}; CreateCluster POST /prod/clusters code 201 (input Tags, no response Tags) and DescribeCluster GET /prod/clusters/{ClusterId} code 200; UpdateCluster PUT /prod/clusters/{ClusterId} declared code 200 with BadRequestException 400 / ConflictException 409 and NO NotFoundException; CreateNodeRegistrationScript POST /prod/clusters/{ClusterId}/nodeRegistrationScript code 200 with input Id and BadRequestException 400.

## Steps to Reproduce
1. Clone this checkout, boot the emulator and replay the wire corpus simparity-wire-aws-v1. Every step below is one recorded fixture step.
2. Cause 1 + 2: POST /prod/networks with ipPools + routes + tags={'sim2real': ...} (fixture medialive-anywhere-cluster-without-nodes-refusals#setup#2) -> expect 201 with state 'IDLE' and the tags map echoed; observe state 'CREATING' and no tags. Repeat for POST /prod/clusters (#setup#3), GET /prod/clusters/{id} (#task#4), DELETE /prod/clusters/{id} (#task#10), GET /prod/networks/{id} (#task#13) and DELETE /prod/networks/{id} (medialive-cluster-alerts-on-a-node-less-cluster#task#13) — each should echo tags.
3. Cause 2: GET /prod/networks/{id} repeatedly (medialive-anywhere-network-lifecycle#task#2) -> expect state to read 'IDLE'; observe 'ACTIVE' for the whole 180 s poll. PUT /prod/networks/{id} (#task#4) -> expect 'IDLE', observe 'UPDATING'. GET /prod/networks (#task#6) -> expect the summary's state 'IDLE', observe 'ACTIVE'.
4. Cause 3: DELETE /prod/networks/{id} on an unattached network (#task#12) -> expect 202 with state 'DELETED'; observe 'DELETING'.
5. Cause 4: GET /prod/networks/{id} while a cluster exists in the account (#task#8) -> expect associatedClusterIds []; observe ['8000000'].
6. Cause 5: create an ON_PREMISES cluster whose networkSettings.interfaceMappings map the network, then DELETE /prod/networks/{id} (#task#9) -> expect 409 ConflictException 'network cannot be deleted because it is still in use'; observe the emulator's 'Network <id> still has <n> associated resource(s) ...' message.
7. Cause 6: POST /prod/networks with ipPools=[{cidr: '192.0.2.0/33'}] (medialive-anywhere-network-lifecycle#task#3) -> expect 400 BadRequestException 'The IP Pool CIDR 192.0.2.0/33 needs to be a valid IPv4 CIDR.'; observe 'Every IP pool needs to have a valid IPv4 CIDR.'
8. Cause 7: PUT /prod/clusters/{id} on an ON_PREMISES cluster with networkSettings whose interfaceMappings is empty and a new name (medialive-cluster-lifecycle-on-own-network#task#7) -> expect 400 BadRequestException 'Clusters of type ON_PREMISES must have at least one interface network mapping.' and no change; observe 200, then GET /prod/clusters/{id} (#task#8) and observe the rename was committed.
9. Cause 8: PUT /prod/clusters/{id} with a valid update (#task#9) -> expect HTTP 202; observe 200.
10. Cause 9: DELETE /prod/clusters/{id}, wait for the delete to settle, then PUT /prod/clusters/{id} (#task#13) -> expect 404 NotFoundException 'Cluster arn:aws:medialive:<region>:<account>:cluster:<id> already deleted'; observe 400 BadRequestException 'Cluster <id> already deleted'.
11. Cause 10: POST /prod/clusters/{id}/nodeRegistrationScript with no `id` member (#task#6) -> expect 400 BadRequestException 'node id not specified' and no script; observe 200 with a nodeRegistrationScript.
