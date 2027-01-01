Issue-Source: trace-sweep-divergence
Issue-Trace: cancel-pending-step-behind-running-step
Issue-Step: teardown#32
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: cancel-pending-step-behind-running-step
Issue-Shape-Id: com.amazonaws.emr#ElasticMapReduce
Issue-Key: ec2|RevokeSecurityGroupEgress|2xx->4xx|status
Issue-Finder-Service: com.amazonaws.emr#ElasticMapReduce
Issue-Trace-Services: com.amazonaws.emr#ElasticMapReduce
Issue-Commit: 783b18203db32d74abe2b856166ab83770b38df1

# EC2 RevokeSecurityGroupEgress refuses a revoke AWS serves, answering 400 instead of 200

> _Note: this issue was identified against the code base at commit `783b18203db32d74abe2b856166ab83770b38df1`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
RevokeSecurityGroupEgress

## Description
One net-new root cause in the EC2 crate (service token `ec2`): `RevokeSecurityGroupEgress` answers a client error on a revoke that AWS serves, so the named outbound rules are never removed.

Cause 1 of 1: a revoke that names outbound rules of an existing security group is refused with HTTP 400 instead of being served 200.

AWS: Smithy (com.amazonaws.ec2#AmazonEC2) RevokeSecurityGroupEgress — input `GroupId` (SecurityGroupId, @required/clientOptional), `IpPermissions` (IpPermissionList), `SecurityGroupRuleIds` (SecurityGroupRuleIdList), `DryRun`, plus the EC2-Classic flat members (`CidrIp`, `IpProtocol`, `FromPort`, `ToPort`, `SourceSecurityGroupName`, `SourceSecurityGroupOwnerId`) documented as "Not supported"; output `Return`, `RevokedSecurityGroupRules`, `UnknownIpPermissions`; the operation models NO errors (ec2Query), so its refusal codes are recorded behavior only. The operation's own documentation states the success contract: it "removes the specified outbound (egress) rules from the specified security group. You can specify rules using either rule IDs or security group rule properties", and `Return` "returns true if the request succeeds; otherwise, returns an error". A revoke naming rules the group actually holds therefore answers HTTP 200 with `<return>true</return>` and the rules removed. The recording shows exactly that: the teardown revokes egress from a security group created and authorized earlier in the same fixture and AWS answers HTTP 200. That step asserts the status only (the divergence's `keys=status`), so no error code or message for this call is recorded and none is claimed here — the requirement is the 200 and the removal.

Emulator: HTTP 400 for the same request (expected 200, got 400). The handler returns from one of its refusal branches before `store.remove_security_group_rules(&revoked_ids)` runs, so nothing is revoked and the group keeps the outbound rule the caller asked it to drop. Hypothesis: the rules the request names are not matched against the group's stored outbound rules (the all-traffic `-1` default egress rule, or a rule whose destination is a referenced security group), so they are collected into `unknown`; because the group is not in the Region's default VPC, the handler's non-default-VPC branch refuses the WHOLE call with `InvalidPermission.NotFound` ("The specified permission does not exist") instead of removing the rules it did match. The other candidate 400 branches on this path are the either-ids-or-properties combination refusal, the malformed-group-id and group-not-found refusals, and the per-permission "must name a protocol"/"must name a destination" missing-parameter refusals.

Why: a client that cleans up or reconciles a security group's outbound rule set gets a 4xx client error on a call AWS completes. The rule is still attached afterwards, so the follow-on DeleteSecurityGroup (or any dependency teardown) fails, a reconciler loops forever on a rule it believes it removed, and a teardown script that treats 4xx as fatal aborts. Because the operation models no errors, the caller has nothing but the status class to branch on, and a 400 means "your request was wrong" for a request that was not.

Fix: the RevokeSecurityGroupEgress handler in `services/service-com-amazonaws-ec2-amazonec2/src/ops/revoke_security_group_egress.rs` — its request-only refusal block and its group/rule resolution and revoke-plan branch — together with the shared rule matcher it delegates to in `crate::state` (`plan_security_group_revoke`, `require_security_group_rule_in_group`). A revoke naming rules the group holds must reach the removal and answer 200 with `Return=true` and the revoked rules reported, in whichever VPC the group lives.

Traces: cancel-pending-step-behind-running-step#teardown#32.

Related but NOT covering: open issue 20261025T021255Z-ec2-revokesecuritygroupegress-stub.md asks for this operation to be implemented at all (the replay now gets 400, not the stub's 501, and the handler carries an `IMPLEMENTED:` header), and open issue 20261230T224049Z-ec2-ten-request-validation-refusals-answer-the-wrong.md bundles ten other EC2 refusal-text causes. Neither carries this replay key.

## Evidence
Replay of wire corpus simparity-wire-aws-v1 against the booted emulator (summary: 894 steps total, 884 passed, 10 mismatched, score 98.9%, emulator_up true, bootstrap_signal false, 86 fixtures replayed). This cluster is net-new: empty `stub_path` and empty `owned_by`.

Fixture cancel-pending-step-behind-running-step, step teardown#32, operation RevokeSecurityGroupEgress:
  detail: `status: expected 200, got 400`
  expected_status: 200, actual_status: 400
  divergence_key: service=ec2|RevokeSecurityGroupEgress|status=200->400|keys=status
  affected (1): cancel-pending-step-behind-running-step#teardown#32

The step's assertion keys are `status` only, so the recorded evidence is the status class: AWS served this revoke 200, the emulator refuses it 400 and removes nothing. The handler's 400-returning branches are at `services/service-com-amazonaws-ec2-amazonec2/src/ops/revoke_security_group_egress.rs`: the either/both-forms combination refusal (lines 262-267), the malformed-group-id and group-not-found refusals (lines 275-282), the per-permission missing-protocol/missing-destination refusals (lines 349-371) and the non-default-VPC `invalid_permission_not_found()` refusal for permissions that matched no stored rule (lines 405-407), which is the leading candidate because the group in this fixture is created into a fixture-made VPC rather than the Region's default VPC.

## Steps to Reproduce
1. Replay fixture `cancel-pending-step-behind-running-step` from wire trace set simparity-wire-aws-v1 and observe step teardown#32 (RevokeSecurityGroupEgress) answer HTTP 400 where the recording has HTTP 200.
2. Minimal repro: CreateVpc (a non-default VPC), CreateSecurityGroup into it, AuthorizeSecurityGroupEgress with an IpPermissions entry (including the all-traffic `-1` form and a form whose destination is a referenced security group), then call RevokeSecurityGroupEgress with the same GroupId naming those rules — first by rule properties (`IpPermissions`), then in a second run by `SecurityGroupRuleIds`.
3. Assert HTTP 200 with `Return=true` and the revoked rules reported in `RevokedSecurityGroupRules`, and assert via DescribeSecurityGroupRules / DescribeSecurityGroups that the rules are gone. Also assert that the same revoke against the default VPC's group still answers 200 and reports unmatched permissions in `UnknownIpPermissions` rather than refusing.
