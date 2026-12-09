Issue-Source: trace-sweep-divergence
Issue-Trace: cancel-pending-step-behind-running-step
Issue-Step: teardown#32
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: cancel-pending-step-behind-running-step
Issue-Shape-Id: com.amazonaws.emr#ElasticMapReduce
Issue-Key: ec2|RevokeSecurityGroupEgress|2xx->4xx|status
Issue-Commit: a13a75f09820eb6ccd8cb7fc3559c3b9fcad6955

# EC2 RevokeSecurityGroupEgress answers 400 on a revoke AWS accepts with 200

> _Note: this issue was identified against the code base at commit `a13a75f09820eb6ccd8cb7fc3559c3b9fcad6955`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
RevokeSecurityGroupEgress

## Description
Cause 1 of 1: RevokeSecurityGroupEgress fails a request the recording shows succeeding.
AWS: Smithy (com.amazonaws.ec2#AmazonEC2) RevokeSecurityGroupEgress(GroupId required; SecurityGroupRuleIds, IpPermissions, IpProtocol/FromPort/ToPort/CidrIp, SourceSecurityGroupName/OwnerId, DryRun) -> output {Return: Boolean, UnknownIpPermissions: IpPermissionList, RevokedSecurityGroupRules}; the operation models NO errors at all. That is the contract the output shape encodes: permissions the service could not match are reported back under `UnknownIpPermissions` with `Return` true, rather than failing the call. Recorded behavior confirms it — the teardown revoke answers HTTP 200.
Emulator: HTTP 2xx is never reached; it answers HTTP 400 for the same request. Hypothesis: the emulator refuses a revoke whose `IpPermissions`/rule selector does not exactly match a stored egress rule (for example the default allow-all egress rule, or a rule already removed) instead of returning 200 and listing the unmatched permission under `UnknownIpPermissions`.
Why: revoke is the idempotent teardown primitive — scripts, CloudFormation-style cleanups and test harnesses call it unconditionally and rely on it not failing when the rule is already gone or specified loosely. A 400 aborts the teardown, leaving the security group (and whatever depends on it) undeletable, and a caller written against AWS has no modeled error to catch here, so the failure surfaces as an unexpected exception.
Fix: the RevokeSecurityGroupEgress handler in the EC2 crate — match the request's rule selectors against the group's egress rules, remove those that match, and answer HTTP 200 with `Return` true plus any unmatched permissions under `UnknownIpPermissions`, instead of refusing the request.
Traces: cancel-pending-step-behind-running-step#teardown#32.

## Evidence
Replay of wire corpus simparity-wire-aws-v1 against the booted emulator (759 steps, 705 passed, 53 mismatched, score 92.9%, emulator_up true, bootstrap_signal false). The cluster is net-new: empty `stub_path`, empty `owned_by`, `service` = `ec2`.

cancel-pending-step-behind-running-step#teardown#32 RevokeSecurityGroupEgress, expected 200 / actual 400: `status: expected 200, got 400`; divergence_key service=ec2|RevokeSecurityGroupEgress|status=200->400|keys=status. The status is the whole of the divergence — the recorded 200 body was not asserted beyond its status, so the requirement here is that the call succeeds.

## Steps to Reproduce
Boot the emulator and replay step `teardown#32` of fixture `cancel-pending-step-behind-running-step` from wire trace set simparity-wire-aws-v1 (service token `ec2`): after the EMR cluster teardown, call RevokeSecurityGroupEgress for the scenario's security group with the same selectors the fixture sends. Assert HTTP 200 with `Return` true (any permission the emulator cannot match must be reported under `UnknownIpPermissions`, not as a 400).
