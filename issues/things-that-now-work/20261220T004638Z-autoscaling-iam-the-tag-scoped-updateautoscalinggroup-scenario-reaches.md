Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: autoscaling__iam.tag-scoped-update-of-a-group-tagged-outside-the-scope-rejected
Issue-Key: autoscaling__iam.tag-scoped-update-of-a-group-tagged-outside-the-scope-rejected|_while_denied#13|Timeout|time.sleep(pause)
Issue-Finder-Service: com.amazonaws.autoscaling#AutoScaling_2011_01_01
Issue-Trace-Services: com.amazonaws.autoscaling#AutoScaling_2011_01_01 com.amazonaws.iam#AWSIdentityManagementV20100508
Issue-Commit: df510440962414168d89ca632a0c60c21a84b7a3

# autoscaling__iam: the tag-scoped UpdateAutoScalingGroup scenario reaches no verdict — neither the in-scope update nor the out-of-scope AccessDenied is observable

> _Note: this issue was identified against the code base at commit `df510440962414168d89ca632a0c60c21a84b7a3`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UpdateAutoScalingGroup

## Description
Cause 1 of 1 — an identity policy that allows autoscaling:UpdateAutoScalingGroup only where the group carries a matching resource tag is never shown to allow the in-scope group's update, nor to refuse the out-of-scope group's.

AWS: UpdateAutoScalingGroup is authorized against the group's resource tags via the autoscaling:ResourceTag/<key> condition key. A principal whose only grant is UpdateAutoScalingGroup with Condition StringEquals autoscaling:ResourceTag/<key> = <value> may update a group tagged <key>=<value> (the named size member changes, the unnamed size members are left alone), and the same call against a group tagged <key>=<other> is refused with error code AccessDenied. The message is fixed text with values taken from the request and from state: "User: " + the caller's assumed-role session ARN + " is not authorized to perform: autoscaling:UpdateAutoScalingGroup on resource: " + the target group's AutoScalingGroupARN + " because no identity-based policy allows the autoscaling:UpdateAutoScalingGroup action". Fixed text: "User: ", " is not authorized to perform: ", " on resource: ", " because no identity-based policy allows the ", " action". Variable parts: the session ARN (from the signing credentials), the action (the operation being authorized) and the resource ARN (the group named in the request). A refused update leaves MinSize/MaxSize/DesiredCapacity exactly as they were. Once CreateOrUpdateTags brings the second group's tag into scope (and DescribeTags filtered by auto-scaling-group + key reports the new value), the previously refused update succeeds and only MaxSize moves. Recorded behavior only for the per-member size outcome; the AccessDenied wording is AWS's documented implicit-deny message for this condition-key class.

Emulator: the check never reaches any of those assertions — it is killed at its budget with "Check timed out after 60.0s" and produces no verdict. Neither the allowed in-scope update, the out-of-scope AccessDenied refusal, the unchanged size of the refused group, nor the post-retag success is observable.

Why: a client that scopes autoscaling:UpdateAutoScalingGroup by resource tag cannot confirm that the grant takes effect or that an out-of-scope group is denied with AWS's AccessDenied code and wording; a caller that polls for the grant to settle, or that retries past AccessDenied during IAM propagation, never returns and hangs on this operation.

Hypothesis (neither the model nor the recording states the mechanism): the tag condition is not evaluated for UpdateAutoScalingGroup, so the in-scope update stays denied and the scenario's AccessDenied-retry ladder burns the whole budget; alternatively one of the calls in the sequence never settles.

Fix: the UpdateAutoScalingGroup authorization path in the autoscaling service — evaluation of the autoscaling:ResourceTag/<key> condition key against the group's stored tags (including re-evaluation after CreateOrUpdateTags changes a tag), and the AccessDenied error code and message it emits on an implicit deny — plus whichever call in the sequence does not settle.

This is not covered by the open issue 20261216T235215Z-application-autoscaling-iam-the-scalable-target-arn-scoped.md, which is the analogous no-verdict finding for a different service (application-autoscaling TagResource, scoped by scalable-target ARN rather than by resource tag).

Traces: the failing check below.

## Evidence
Check: autoscaling__iam.tag-scoped-update-of-a-group-tagged-outside-the-scope-rejected
Actual: "Error: Check timed out after 60.0s" — the check is killed at its budget and reaches no verdict; no assertion in the scenario is evaluated.
Expected (from the check's assertions):
  1. update_auto_scaling_group(AutoScalingGroupName=<in-scope group>, MaxSize=1) under the scoped role succeeds; the group then reads MaxSize == 1 with DesiredCapacity still 0.
  2. the same call on the group tagged outside the scope is refused with (Code, Message) == ("AccessDenied", "User: <assumed-role session ARN> is not authorized to perform: autoscaling:UpdateAutoScalingGroup on resource: <that group's AutoScalingGroupARN> because no identity-based policy allows the autoscaling:UpdateAutoScalingGroup action").
  3. after that refusal the out-of-scope group still reads (MinSize, MaxSize, DesiredCapacity) == (0, 0, 0).
  4. after CreateOrUpdateTags sets access-scope=granted on it (DescribeTags filtered by auto-scaling-group + key reads ["granted"]), the same scoped update succeeds and the group reads MaxSize == 1 with MinSize and DesiredCapacity still 0.
Note: the session ARN, group ARNs and generated group/role/template names above are per-run values that fill the message template; only the fixed text and the request/state-derived parts are the requirement.

## Steps to Reproduce
Replay check autoscaling__iam.tag-scoped-update-of-a-group-tagged-outside-the-scope-rejected: create a VPC with one subnet in a zone offering t3.micro and an EC2 launch template; create two Auto Scaling groups at MinSize/MaxSize/DesiredCapacity 0 on that template, one tagged access-scope=granted and one tagged access-scope=withheld; mint an IAM role whose only policy allows autoscaling:UpdateAutoScalingGroup on Resource "*" with Condition StringEquals autoscaling:ResourceTag/access-scope = "granted", assume it via sts:AssumeRole, and with those credentials call UpdateAutoScalingGroup(MaxSize=1) on the granted group, then on the withheld group, then call CreateOrUpdateTags to set access-scope=granted on the withheld group and repeat its update.
