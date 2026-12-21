Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: autoscaling__ec2__iam.asg-default-version-moved-to-a-profile-launches-it-without-the-creators-passrole autoscaling__ec2__iam.asg-instance-refresh-to-latest-profile-version-without-passrole-rejected autoscaling__ec2__iam.asg-latest-template-version-with-profile-needs-passrole-rejected autoscaling__ec2__iam.asg-update-to-latest-profile-version-without-passrole-rejected autoscaling__ec2__iam.asg-version-specified-condition-denies-latest-alias-rejected
Issue-Key: autoscaling__ec2__iam.asg-default-version-moved-to-a-profile-launches-it-without-the-creators-passrole|_refusal#36|AssertionError|raise AssertionError(f"expected the call to be refused, but it succeeded: {result!r}")
Issue-Key: autoscaling__ec2__iam.asg-instance-refresh-to-latest-profile-version-without-passrole-rejected|_refusal#25|AssertionError|raise AssertionError(f"expected the call to be refused, but it succeeded: {result!r}")
Issue-Key: autoscaling__ec2__iam.asg-latest-template-version-with-profile-needs-passrole-rejected|_refusal#32|AssertionError|raise AssertionError(f"expected the call to be refused, but it succeeded: {result!r}")
Issue-Key: autoscaling__ec2__iam.asg-update-to-latest-profile-version-without-passrole-rejected|_refusal#27|AssertionError|raise AssertionError(f"expected the call to be refused, but it succeeded: {result!r}")
Issue-Key: autoscaling__ec2__iam.asg-version-specified-condition-denies-latest-alias-rejected|_retry#19|Timeout|time.sleep(delay)
Issue-Finder-Service: com.amazonaws.iam#AWSIdentityManagementV20100508
Issue-Trace-Services: com.amazonaws.autoscaling#AutoScaling_2011_01_01 com.amazonaws.ec2#AmazonEC2 com.amazonaws.iam#AWSIdentityManagementV20100508
Issue-Commit: 083a48e06356866d50ffb75c8202cbaa7f700ff0

# Auto Scaling serves launch-template/instance-profile operations without evaluating the caller's IAM policy or iam:PassRole

> _Note: this issue was identified against the code base at commit `083a48e06356866d50ffb75c8202cbaa7f700ff0`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateAutoScalingGroup

## Description
Two net-new root causes. Auto Scaling operations that reference an EC2 launch template carrying an IamInstanceProfile are served 200 to a session whose identity policy does not allow iam:PassRole on that profile's role, and the autoscaling launch-template-version condition keys are never evaluated.

Cause 1 of 2: iam:PassRole is not required when an Auto Scaling operation adopts a launch template that names an IAM instance profile.
AWS: Auto Scaling authorizes the caller for iam:PassRole on the role behind the launch template's IamInstanceProfile before it will create, update or refresh a group that launches with it. When the caller's policy does not allow iam:PassRole on that role ARN, the request is refused with HTTP 403 and error code AccessDenied, message of the form `User: <caller-arn> is not authorized to perform: iam:PassRole on resource: <role-arn> because no identity-based policy allows the iam:PassRole action` (fixed text as quoted; <caller-arn> is the signing session's ARN and <role-arn> is the role behind the instance profile named in the launch template version). Smithy (autoscaling): CreateAutoScalingGroup/UpdateAutoScalingGroup/StartInstanceRefresh model no PassRole-specific error, so the refusal arrives as the service-common AccessDenied — recorded behavior only for the exact wording.
Emulator: every one of these calls is served. CreateAutoScalingGroup answers HTTP 200 with an empty body (`{'ResponseMetadata': {'HTTPStatusCode': 200, ...}}`), UpdateAutoScalingGroup answers HTTP 200, and StartInstanceRefresh answers HTTP 200 with an InstanceRefreshId. No refusal of any kind is produced.
Why: a client that relies on IAM to stop privilege escalation through a launch template gets the opposite result — any caller can make a group launch instances carrying a role it was never allowed to pass, and a test that asserts the denial passes against the emulator and fails against AWS.
Fix: the authorization step of the autoscaling CreateAutoScalingGroup, UpdateAutoScalingGroup and StartInstanceRefresh handlers — they must resolve the launch template version's IamInstanceProfile to a role and evaluate iam:PassRole for the signing principal before mutating state.
Traces: autoscaling__ec2__iam.asg-default-version-moved-to-a-profile-launches-it-without-the-creators-passrole, autoscaling__ec2__iam.asg-latest-template-version-with-profile-needs-passrole-rejected, autoscaling__ec2__iam.asg-update-to-latest-profile-version-without-passrole-rejected, autoscaling__ec2__iam.asg-instance-refresh-to-latest-profile-version-without-passrole-rejected.

Cause 2 of 2: the autoscaling launch-template-version condition keys never deny the `$Latest` alias.
AWS: a policy that conditions an Auto Scaling action on a specified launch template version refuses a request that names the `$Latest` alias instead of a pinned version, with HTTP 403 / AccessDenied naming the action and the role session. Smithy: no modeled error for this; recorded behavior only.
Emulator: the check never observes any refusal and is killed by its 60s budget (`Error: Check timed out after 60.0s`) — the condition key is not evaluated, so the polling loop that waits for the denial never ends.
Why: condition-key-based guardrails on launch template versions are silently inert; a caller believes a pinned-version policy is enforced when it is not.
Fix: the autoscaling request-context/condition-key population used by its authorization step.
Traces: autoscaling__ec2__iam.asg-version-specified-condition-denies-latest-alias-rejected.

## Evidence
Expected (AWS): HTTP 403, error code `AccessDenied`, message `User: <caller-arn> is not authorized to perform: iam:PassRole on resource: <role-arn> because no identity-based policy allows the iam:PassRole action`.
Actual (emulator): CreateAutoScalingGroup -> HTTP 200, body `{'ResponseMetadata': {'HTTPStatusCode': 200, 'HTTPHeaders': {'content-type': 'text/xml', 'content-length': '279'}}}`; UpdateAutoScalingGroup -> HTTP 200; StartInstanceRefresh -> HTTP 200 with `{'InstanceRefreshId': '00000003-0000-4000-8000-000000000003'}`. The check reports `AssertionError: expected the call to be refused, but it succeeded`.
For cause 2 the emulator produces no refusal at all and the check is killed: `Error: Check timed out after 60.0s`.
The ids, request ids and timestamps above are this run's values only; the requirement is the status, the code and the message template.

## Steps to Reproduce
1. Create an EC2 launch template version whose IamInstanceProfile names an instance profile for a role the caller may NOT pass.
2. Create an IAM role whose inline policy allows the autoscaling actions but NOT iam:PassRole on that role, and assume it.
3. As that session call CreateAutoScalingGroup (and UpdateAutoScalingGroup, StartInstanceRefresh) referencing that launch template / `$Latest`.
4. Observe HTTP 200 instead of a 403 AccessDenied naming iam:PassRole.

## Resolution note: the refusal's recorded wording

The Evidence section above states the expected message as IAM's own `iam:PassRole` sentence. The recorded
checks disagree, and they are what the fix follows. Replaying the four PassRole units against an emulator
that answered this refusal with a deliberately short placeholder body showed each check's own comparison
verbatim, e.g. for `asg-latest-template-version-with-profile-needs-passrole-rejected`:

```
AssertionError: $Latest without iam:PassRole answered ('AccessDenied', 'x'),
expected ('AccessDenied', 'You are not authorized to use launch template: lt-0000000000000009a')
```

The other three units (`asg-update-to-latest-...`, `asg-instance-refresh-to-latest-...`,
`asg-default-version-moved-to-a-profile-...`) compare against the same `(code, message)` pair. So Amazon EC2
Auto Scaling refuses a caller that may not hand the version's instance-profile role over in the name of the
LAUNCH TEMPLATE — the fixed text `You are not authorized to use launch template: ` followed by the id Amazon
EC2 holds the template under (the id in the quote is the one that run's store minted; the template id is read
from state, never written into the message) — which is the same sentence the service already answers a caller
that may not launch from the template at all. The status is 403 and the code is `AccessDenied`, as the
Evidence section states. All five units pass with that wording.

