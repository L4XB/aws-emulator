Issue-Source: trace-sweep-divergence
Issue-Trace: chime-sdk-voice-voice-connector-group-member-lifecycle
Issue-Step: task#4
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: chime-sdk-voice-voice-connector-group-member-lifecycle chime-sdk-voice-voice-connector-group-update-membership-then-delete
Issue-Shape-Id: com.amazonaws.chimesdkvoice#ChimeSDKTelephonyService
Issue-Key: chime-sdk-voice|GetVoiceConnectorGroup|2xx->2xx|$.VoiceConnectorGroup.VoiceConnectorGroupArn
Issue-Key: chime-sdk-voice|CreateVoiceConnectorGroup|2xx->2xx|$.VoiceConnectorGroup.VoiceConnectorGroupArn
Issue-Key: chime-sdk-voice|UpdateVoiceConnectorGroup|2xx->2xx|$.VoiceConnectorGroup.VoiceConnectorGroupArn
Issue-Key: chime-sdk-voice|UpdateVoiceConnectorGroup|4xx->2xx|$.Code
Issue-Key: chime-sdk-voice|UpdateVoiceConnectorGroup|4xx->2xx|$.Message
Issue-Key: chime-sdk-voice|UpdateVoiceConnectorGroup|4xx->2xx|$.RequestId
Issue-Key: chime-sdk-voice|UpdateVoiceConnectorGroup|4xx->2xx|$headers.x-amzn-errortype
Issue-Key: chime-sdk-voice|UpdateVoiceConnectorGroup|4xx->2xx|status
Issue-Key: chime-sdk-voice|GetVoiceConnectorGroup|2xx->2xx|$.VoiceConnectorGroup.CallDistributionType
Issue-Key: chime-sdk-voice|GetVoiceConnectorGroup|2xx->2xx|$.VoiceConnectorGroup.Name
Issue-Key: chime-sdk-voice|GetVoiceConnectorGroup|2xx->2xx|$.VoiceConnectorGroup.VoiceConnectorItems[*].Priority
Issue-Key: chime-sdk-voice|UpdateVoiceConnectorGroup|2xx->2xx|$.VoiceConnectorGroup.CallDistributionType
Issue-Commit: dc88739b64736e2bdccc32f4085b65cdca4fb9de

# chime-sdk-voice Voice Connector group writes mint a Region-bearing ARN and mishandle CallDistributionType

> _Note: this issue was identified against the code base at commit `dc88739b64736e2bdccc32f4085b65cdca4fb9de`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetVoiceConnectorGroup

## Description
Three independent root causes on the Voice Connector GROUP surface. They are numbered; each must be closed before this issue is submitted.

=== Cause 1 of 3: the Voice Connector group ARN carries a Region ===
AWS: Smithy: VoiceConnectorGroup$VoiceConnectorGroupArn is only NonEmptyString (pattern \S), so the ARN's form is recorded behavior only; the shape's own documentation states "You can include Voice Connectors from different AWS Regions in a group", so a group is not pinned to a Region and its ARN's Region field is EMPTY: arn:aws<partition-suffix>:chime::<account-id>:vcg/<VoiceConnectorGroupId>. The recording shows exactly that form on every projection of a group (create 201, get 200, update 202). A per-Region Voice Connector's ARN (vc/<id>), by contrast, does carry its Region.
Emulator: the ARN is minted WITH the Region and read back as arn:aws:chime:<region>:<account-id>:vcg/<id> -- six non-empty fields where AWS has an empty Region. src/state.rs VoiceConnectorGroupRecord::new() (lines 564-585) calls ::engine::emulator_arn(ARN_NAMESPACE, DEFAULT_AWS_REGION, "vcg/<id>"), and because every projection goes through to_shape(), the create, the get and the update all report the same wrong string.
Why: a client that parses or matches the group ARN -- IAM resource matching, a tagging call keyed on the ARN, cross-Region fallback tooling, or an equality check against an ARN it built itself from account id + group id -- fails against the emulator, and the ARN wrongly implies the group lives in one Region.
Fix: the group record's ARN derivation in the service's state module (the record constructor, which must use the Region-less form for the vcg resource type while the vc resource type keeps its Region).
Traces: chime-sdk-voice-voice-connector-group-member-lifecycle#task#4 (representative; cluster of 5 reads across two fixtures), #task#3 (CreateVoiceConnectorGroup 201) and #task#8 (UpdateVoiceConnectorGroup 202).

=== Cause 2 of 3: UpdateVoiceConnectorGroup accepts item priorities together with LoadBalancedDistribution ===
AWS: Smithy: UpdateVoiceConnectorGroup (PUT /voice-connector-groups/{VoiceConnectorGroupId}, modelled success 202) takes @required Name, @required VoiceConnectorItems: VoiceConnectorItemList and CallDistributionType: CallDistributionType (values PriorityWeightedDistribution, LoadBalancedDistribution), and models BadRequestException @httpError 400 with Code + Message. The mutual exclusion is not expressible in the model, so it is recorded behavior only: a load-balanced group distributes calls evenly, so per-item priorities are meaningless for it and an update that names CallDistributionType = LoadBalancedDistribution while its VoiceConnectorItems carry a Priority is refused with HTTP 400, Code "BadRequest" and Message "VoiceConnectorItems can not include priorities for a Load Balanced Call Distribution Type" -- that whole sentence is fixed text with no variable part -- plus a RequestId and the x-amzn-errortype header every 400 of this service carries. The refusal is atomic: the group's stored Name, items/priorities and distribution type are left exactly as they were.
Emulator: the update is ACCEPTED -- it answers the modelled 202 with the updated group and no error members -- and it COMMITS the write, so the group's stored name, its item priority and its distribution type all change. src/ops/update_voice_connector_group.rs (lines 178-243) checks only that the group exists, that every referenced connector exists and that the item COUNT is within the per-group ceiling; no rule relates CallDistributionType to the items' priorities.
Why: a client relying on AWS to reject a contradictory routing configuration gets a success and persists a group whose priorities AWS would never store, so its call-distribution model and the emulator's disagree; the error path never runs. The accepted write is then visible on every later read of that group (quoted below), so the divergence outlives the one call.
Fix: validation in the UpdateVoiceConnectorGroup handler (and the same rule on the create path, which writes the same record through the same projection), with the sentence built by one shared constructor beside the service's other BadRequestException constructors in the state module.
Traces: chime-sdk-voice-voice-connector-group-member-lifecycle#task#6 (the refusal that did not happen) and #task#7 (the read-back: the emulator reports the updated Name, Priority 1 instead of the retained 3, and a CallDistributionType that AWS's store never took).

=== Cause 3 of 3: UpdateVoiceConnectorGroup drops the group's CallDistributionType when the request does not restate it ===
AWS: Smithy: CallDistributionType is an OPTIONAL member of UpdateVoiceConnectorGroupRequest (unlike Name and VoiceConnectorItems, which are @required), and VoiceConnectorGroup$CallDistributionType is reported on reads. The model does not state the update's semantics for the omitted member, so this is recorded behavior only: a group that has a CallDistributionType KEEPS it across an update that does not name one -- the recording shows the update's own 202 answer and the following GetVoiceConnectorGroup both still reporting LoadBalancedDistribution.
Emulator: the member is CLEARED. src/ops/update_voice_connector_group.rs line 242 assigns record.call_distribution_type = input.call_distribution_type unconditionally, so an absent member overwrites the stored value with none, and both the update's answer and the following read omit CallDistributionType altogether.
Why: a client that updates only a group's membership or name silently loses the group's call-distribution mode, and the group falls back to the service's default distribution behavior -- a routing change the caller never asked for, reported as a successful update. Code that reads CallDistributionType back to confirm the mode sees an absent member.
Fix: the member-merge logic of the UpdateVoiceConnectorGroup handler: treat an absent CallDistributionType as "leave the stored value" rather than "replace with none" (the required Name and VoiceConnectorItems keep their replace semantics).
Traces: chime-sdk-voice-voice-connector-group-member-lifecycle#task#11 (the update's 202 answer) and #task#12 (the read-back).

Related but NOT covering these: the open behavioral issue "Voice Connector group/termination writes skip three refusals and mint a Region-bearing vcg ARN" (20261209T141432Z-chime-sdk-voice-voice-connector-group-termination-writes-skip-three-refusals.md) describes the same Region-bearing ARN as its Cause 3, but it is a BEHAVIORAL issue grounded in simparity-behavioral-aws-v1 check ids and carries none of the wire replay keys above, so none of these steps is exercised by its fix gate; its other two causes (a Priority above the per-group bound, a malformed CidrAllowedList) are different rules from Cause 2 and Cause 3 here. The open "GetVoiceConnectorGroup NotFoundException message uses wrong id phrase" issue covers only that operation's 404 sentence.

## Evidence
Cause 1 -- chime-sdk-voice-voice-connector-group-member-lifecycle#task#4 [mismatch, 200 -> 200, affected_count 5: member-lifecycle task#4/task#9 and update-membership-then-delete task#4/task#6/task#8]
  detail: $.VoiceConnectorGroup.VoiceConnectorGroupArn: value_mismatch
    expected 'arn:aws:chime::000000000000:vcg/1618cab408c3ae9a54afa'
    got      'arn:aws:chime:us-east-1:000000000000:vcg/1618cab408c3ae9a54afa'
  Also #task#3 (CreateVoiceConnectorGroup 201, shape_mismatch on the same member, cluster of 2) and #task#8 (UpdateVoiceConnectorGroup 202, cluster of 3).
  (account id, Region and group id are this run's; the requirement is the EMPTY Region field.)

Cause 2 -- chime-sdk-voice-voice-connector-group-member-lifecycle#task#6 [mismatch, expected 400 / actual 202]
  detail: status: expected 400, got 202
          $.Code: missing (expected 'BadRequest', got None)
          $.Message: missing (expected 'VoiceConnectorItems can not include priorities for a Load Balanced Call Distribution Type', got None)
          $.RequestId: missing; $headers.x-amzn-errortype: missing
  Consequence -- #task#7 [mismatch, 200 -> 200]:
          $.VoiceConnectorGroup.Name: value_mismatch (expected 'sim2real-probe-cvcgrp-6fbb8efd', got 'sim2real-probe-cvcgrp-6fbb8efd-b')
          $.VoiceConnectorGroup.VoiceConnectorItems[0].Priority: value_mismatch (expected 3, got 1)
          $.VoiceConnectorGroup.CallDistributionType: unexpected_present (expected None, got 'LoadBalancedDistribution')
  i.e. AWS's store is untouched by the refused update while the emulator's carries the whole write.

Cause 3 -- chime-sdk-voice-voice-connector-group-member-lifecycle#task#11 [mismatch, 202 -> 202]
  detail: $.VoiceConnectorGroup.CallDistributionType: missing (expected 'LoadBalancedDistribution', got None)
  Same on #task#12 [mismatch, 200 -> 200] (GetVoiceConnectorGroup read-back).

Code: services/service-com-amazonaws-chimesdkvoice-chimesdktelephonyservice/src/state.rs lines 564-585 (ARN minted with DEFAULT_AWS_REGION) and src/ops/update_voice_connector_group.rs lines 178-243 (no priority/distribution-type rule; line 242 overwrites call_distribution_type unconditionally).

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the simparity-wire-aws-v1 corpus.
2. Cause 1: fixture chime-sdk-voice-voice-connector-group-member-lifecycle -- CreateVoiceConnector, then CreateVoiceConnectorGroup (step task#3) and GetVoiceConnectorGroup (step task#4). Read VoiceConnectorGroup.VoiceConnectorGroupArn: the emulator's has a populated Region field, AWS's is arn:aws:chime::<account-id>:vcg/<group-id>. Also visible on UpdateVoiceConnectorGroup (step task#8).
3. Cause 2: same fixture, step task#6 -- PUT /voice-connector-groups/<gid> with CallDistributionType=LoadBalancedDistribution and VoiceConnectorItems=[{VoiceConnectorId:<id>, Priority:<n>}]. AWS: 400 Code "BadRequest", "VoiceConnectorItems can not include priorities for a Load Balanced Call Distribution Type", group unchanged. Emulator: 202 and the write is committed -- confirm with GetVoiceConnectorGroup (step task#7), which reports the new Name, the new Priority and the new CallDistributionType.
4. Cause 3: same fixture -- set the group's CallDistributionType to LoadBalancedDistribution, then PUT the group again with only Name and VoiceConnectorItems (step task#11) and read it back (step task#12). AWS keeps reporting LoadBalancedDistribution; the emulator omits CallDistributionType from both answers.
