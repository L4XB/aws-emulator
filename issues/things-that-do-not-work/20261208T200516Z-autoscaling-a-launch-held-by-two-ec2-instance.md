Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: autoscaling.complete-lifecycle-action-reused-on-a-consumed-action-rejected-and-the-instance-stays-waiting
Issue-Shape-Id: com.amazonaws.autoscaling#AutoScaling_2011_01_01
Issue-Key: autoscaling.complete-lifecycle-action-reused-on-a-consumed-action-rejected-and-the-instance-stays-waiting|_holds_for#18|Timeout|val = fn()
Issue-Commit: 9145146c978f5383dc32b31e7188a9936b67d152

# autoscaling: a launch held by TWO EC2_INSTANCE_LAUNCHING hooks is never observably at Pending:Wait, so the consumed-action CompleteLifecycleAction refusal and the second hook's admission are never reached

> _Note: this issue was identified against the code base at commit `9145146c978f5383dc32b31e7188a9936b67d152`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CompleteLifecycleAction

## Description
One net-new cause under the `autoscaling` heading, grounded in the failing check listed in trace_ids. The replay report did not mark it "ALREADY FILED" and did not mark it "OWNED by" any open issue (the two other autoscaling failures in this run ARE marked OWNED by 20261205T095925Z-autoscaling-3-net-new-causes-the-two-launching.md and are skipped here). That open issue names this check in its own trace ids, but the replay's ownership match on this run's replay key did not bind it, so the cause is re-grounded on the failure actually observed in this run; a fixer should treat the two as the same area of the crate. The failure is a budget cut-off, not a refusal, so this is not opened as a REOPENS.

Cause 1 of 1: a SetDesiredCapacity-driven launch on a group carrying two EC2_INSTANCE_LAUNCHING lifecycle hooks never becomes observable at LifecycleState "Pending:Wait", so none of the three graded properties (a per-hook callback releases only its own hook, a replayed callback on an already-consumed action is refused and releases nothing, the last callback admits the instance) produces a verdict. Failing check id: autoscaling.complete-lifecycle-action-reused-on-a-consumed-action-rejected-and-the-instance-stays-waiting.

AWS: Smithy (com.amazonaws.autoscaling#AutoScaling_2011_01_01) models PutLifecycleHook (PutLifecycleHookType: LifecycleHookName @required AsciiStringMaxLen255 length 1..255 pattern ^[A-Za-z0-9\-_\/]+$, AutoScalingGroupName @required XmlStringMaxLen255, LifecycleTransition, HeartbeatTimeout, DefaultResult LifecycleActionResult; errors LimitExceededFault 400 / ResourceContentionFault 500) and CompleteLifecycleAction (CompleteLifecycleActionType: LifecycleHookName @required, AutoScalingGroupName @required, LifecycleActionResult @required, optional LifecycleActionToken length 36..36 and InstanceId XmlStringMaxLen19; the ONLY modeled error is ResourceContentionFault, httpError 500, awsQueryError ResourceContention; output CompleteLifecycleActionAnswer is empty). Documented/recorded behavior for the rest: with two launching hooks installed (HeartbeatTimeout=3600, DefaultResult=CONTINUE), the launch triggered by SetDesiredCapacity(DesiredCapacity=1, HonorCooldown=false) parks the new instance so DescribeAutoScalingGroups reports Instances[].LifecycleState == "Pending:Wait", and keeps it there until EVERY outstanding launching action is resolved. CompleteLifecycleAction addressed by InstanceId answers HTTP 200 with an empty body and satisfies ONLY the named hook's action, so the instance stays "Pending:Wait" while the second hook's action is outstanding. Repeating the identical call on the action it already consumed is REFUSED (recorded behavior only — ValidationError is the service's common query-protocol client refusal and is not modeled on this operation): HTTP 400, Error Code "ValidationError", Message "No active Lifecycle Action found with instance ID <InstanceId> and HookName <LifecycleHookName>". The fixed text of that message is "No active Lifecycle Action found with instance ID " … " and HookName " …; its two variable parts are the request's own InstanceId and LifecycleHookName members — never values lifted from one recording. The refusal is inert: the instance must still read "Pending:Wait" afterwards, and the SECOND hook's own CompleteLifecycleAction(CONTINUE) on the SAME instance id must then admit it to "InService", with ec2 DescribeInstances reporting that id State.Name == "running".

Emulator: none of that is observable. The check is killed at the replay's 60 s cap — "Error: Check timed out after 60.0s" — with no assertion verdict and no response body: there is no Pending:Wait observation, no 200 for hook A's callback, no ValidationError refusal, and no InService admission in the output. Hypothesis: the launch path does not park the instance at "Pending:Wait" while one or more EC2_INSTANCE_LAUNCHING hooks are outstanding (or does not keep it parked for a second outstanding action), so the scenario's first poll for exactly one instance in "Pending:Wait" never satisfies and consumes the whole window before any refusal is exercised.

Why: launching lifecycle hooks are the supported way to bootstrap an instance before it serves traffic, and clients depend on exactly this contract — the instance is visibly held while its hooks run, each callback releases only its own hook, a duplicated or replayed callback (routine under at-least-once delivery of the hook notification) is cleanly refused as ValidationError instead of silently advancing the instance, and the last callback admits that same instance into service. Against the emulator a client that waits for "Pending:Wait", or for "InService", blocks indefinitely, and duplicate-callback handling cannot be validated at all: a correct refusal is indistinguishable from a group that stopped reconciling.

Fix: the autoscaling crate's lifecycle-hook hold machinery and its group capacity-reconciliation pass — the launch path that must place a new instance at "Pending:Wait" while launching hooks are outstanding, the per-action bookkeeping that CompleteLifecycleAction consumes (so a consumed action is refused with the exact sentence above, with HTTP 400 / Code ValidationError, and releases nothing), and the settle step that admits the instance to "InService" once the LAST outstanding action resolves. Each move must be readable by the next DescribeAutoScalingGroups, on the same span the crate's other instance moves use (the crate's own lifecycle/launch transition spans are zero, so nothing here is waiting on a provisioning clock).

Traces: autoscaling.complete-lifecycle-action-reused-on-a-consumed-action-rejected-and-the-instance-stays-waiting. Related but NOT covering (the replay bound neither to this run's key): open issues 20261205T095925Z-autoscaling-3-net-new-causes-the-two-launching.md and 20261201T221632Z-autoscaling-the-two-launching-hook-completelifecycleaction-reuse-scenario.md.

## Evidence
Behavioral replay of simparity-behavioral-aws-v1 against the emulator built from this checkout: 475/486 checks passed (97.7%), 10 mismatched + 1 errored; the emulator is up and answering (autoscaling 279/282, autoscaling__ec2 35/35), so this is a fidelity gap and not a bootstrap failure.

Failing check: [mismatch] autoscaling.complete-lifecycle-action-reused-on-a-consumed-action-rejected-and-the-instance-stays-waiting
Reported detail: "Error: Check timed out after 60.0s" — no assertion verdict, no response body. Check-internal budgets are far larger than the replay cap (600 s for the Pending:Wait poll, 120 s for the absence window after the refusal), so the run never got past its first observation.

Expected (AWS):
1. PutLifecycleHook twice (hook A, hook B), LifecycleTransition="autoscaling:EC2_INSTANCE_LAUNCHING", HeartbeatTimeout=3600, DefaultResult="CONTINUE"; DescribeLifecycleHooks lists both.
2. SetDesiredCapacity(DesiredCapacity=1, HonorCooldown=false) -> DescribeAutoScalingGroups reports exactly one instance with LifecycleState "Pending:Wait".
3. CompleteLifecycleAction(LifecycleHookName=hook A, LifecycleActionResult="CONTINUE", InstanceId=<that id>) -> HTTP 200, empty body; the instance is STILL "Pending:Wait".
4. The identical call repeated -> HTTP 400, Error Code "ValidationError", Message "No active Lifecycle Action found with instance ID <InstanceId> and HookName <LifecycleHookName>" (fixed text exactly as quoted; the InstanceId and HookName parts are the request's own member values), and the instance STAYS "Pending:Wait" for the whole absence window.
5. CompleteLifecycleAction(hook B, "CONTINUE", same InstanceId) -> that SAME id reaches "InService" and ec2 DescribeInstances reports it State.Name == "running".

Actual (emulator): the replay is cut off at the 60 s cap. No "Pending:Wait" observation, no 200 for the first callback, no ValidationError refusal (neither its status, its code nor its message can be compared), and no "InService" admission appears in the output.

## Steps to Reproduce
1. Build and boot the emulator.
2. ssm get-parameter /aws/service/ami-amazon-linux-latest/al2023-ami-kernel-default-x86_64 for the AMI id; ec2 create-launch-template with that ImageId and InstanceType t3.micro; pick two available subnets of the shared network for VPCZoneIdentifier.
3. autoscaling create-auto-scaling-group: MinSize=0, MaxSize=1, DesiredCapacity=0, LaunchTemplate=<that template>, VPCZoneIdentifier=<two subnets>, HealthCheckGracePeriod=0.
4. autoscaling put-lifecycle-hook twice (hook A, hook B) with --lifecycle-transition autoscaling:EC2_INSTANCE_LAUNCHING --heartbeat-timeout 3600 --default-result CONTINUE; autoscaling describe-lifecycle-hooks must list both.
5. autoscaling set-desired-capacity --desired-capacity 1 --no-honor-cooldown, then poll autoscaling describe-auto-scaling-groups until exactly one instance reports LifecycleState "Pending:Wait". Observe whether that state is ever reported.
6. autoscaling complete-lifecycle-action --lifecycle-hook-name <hook A> --lifecycle-action-result CONTINUE --instance-id <that id> -> expect HTTP 200 with an empty body; re-read the group: the instance must still be "Pending:Wait".
7. Repeat the identical call -> expect HTTP 400, Code "ValidationError", Message "No active Lifecycle Action found with instance ID <id> and HookName <hook A>"; re-read repeatedly: the instance must STAY "Pending:Wait".
8. autoscaling complete-lifecycle-action --lifecycle-hook-name <hook B> --lifecycle-action-result CONTINUE --instance-id <same id>, then poll until that same id is "InService" and ec2 describe-instances reports it "running".
Against the emulator the run reaches no verdict and is killed at the 60 s replay cap.
