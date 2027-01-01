Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: iam__iot__sts.detach-thing-principal-from-missing-thing-not-found-inside-thing-arn-grant-denied-outside iam__iot__sts.republish-topic-rule-denied-without-pass-role-on-its-action-role
Issue-Key: iam__iot__sts.detach-thing-principal-from-missing-thing-not-found-inside-thing-arn-grant-denied-outside|run#32|AssertionError|assert code == "ResourceNotFoundException", (
Issue-Key: iam__iot__sts.republish-topic-rule-denied-without-pass-role-on-its-action-role|_refusal#20|AssertionError|raise AssertionError(f"expected a refusal, but the call succeeded: {result!r}")
Issue-Finder-Service: com.amazonaws.sts#AWSSecurityTokenServiceV20110615
Issue-Trace-Services: com.amazonaws.iam#AWSIdentityManagementV20100508 com.amazonaws.iot#AWSIotService com.amazonaws.sts#AWSSecurityTokenServiceV20110615
Issue-Commit: 978edf67db42a95c75accdb9cdd6561e4a5029c2

# iot: iot:thingArn condition key is not populated, and CreateTopicRule skips iam:PassRole on a republish action role

> _Note: this issue was identified against the code base at commit `978edf67db42a95c75accdb9cdd6561e4a5029c2`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DetachThingPrincipal

## Description
2 causes.

Cause 1 of 2: the iot:thingArn request condition key is not supplied for DetachThingPrincipal, so a grant conditioned on it never matches and a request the grant covers is refused.
AWS: a grant of iot:DetachThingPrincipal on a certificate ARN with Condition StringLike iot:thingArn = arn:<partition>:iot:<region>:<account>:thing/<prefix>-* covers every thing name under that prefix. Detaching from a thing under the prefix that does NOT exist is refused with HTTP 404 ResourceNotFoundException and the message "Failed to detach the principal <certificate-arn> from thing <thingName> because the thing does not exist in your account"; detaching from a name OUTSIDE the prefix is refused with AccessDeniedException "User: <session-arn> is not authorized to perform: iot:DetachThingPrincipal on resource: <certificate-arn> because no identity-based policy allows the iot:DetachThingPrincipal action". Fixed text as quoted; the thing name, certificate ARN and session ARN come from the request. Reference: https://docs.aws.amazon.com/service-authorization/latest/reference/list_iot.html.
Emulator: the covered-but-missing thing is refused with AccessDeniedException, i.e. the same answer as a name outside the grant — the condition key iot:thingArn is not placed in the request context, so no thing name ever satisfies the condition.
Why: a caller scoping IoT permissions per thing-name prefix finds every call denied; it cannot tell a genuine authorization failure from a missing thing, and the documented not-found message is unreachable.
Fix: the DetachThingPrincipal handler's authorization step in the iot service — populate iot:thingArn from the request before evaluating the policy, and order the thing-existence check after the authorization decision.
Traces: iam__iot__sts.detach-thing-principal-from-missing-thing-not-found-inside-thing-arn-grant-denied-outside

Cause 2 of 2: CreateTopicRule does not authorize iam:PassRole on the roleArn of a republish action.
AWS: a rule whose action is republish names a roleArn that IoT will assume, so the caller must hold iam:PassRole on it. A caller allowed iot:CreateTopicRule on the rule ARN but not iam:PassRole is refused with HTTP 403 AccessDeniedException: "User: <session-arn> is not authorized to perform: iam:PassRole on resource: <role-arn> because no identity-based policy allows the iam:PassRole action" (fixed text as quoted; session ARN and the action's roleArn from the request), and the rule is not created — reading it back gives UnauthorizedException "Access to topic rule '<ruleName>' was denied".
Emulator: the create succeeds with HTTP 200 and an empty body, so the rule exists with a role the caller cannot pass.
Why: the PassRole guard that stops privilege escalation through an IoT rule's action role is absent, and a least-privilege caller creates rules AWS would refuse.
Fix: the CreateTopicRule handler's authorization step in the iot service (check iam:PassRole for every action role in topicRulePayload).
Traces: iam__iot__sts.republish-topic-rule-denied-without-pass-role-on-its-action-role

## Evidence
DetachThingPrincipal on a missing thing INSIDE the iot:thingArn grant — expected ('ResourceNotFoundException', 'Failed to detach the principal <cert-arn> from thing <thing> because the thing does not exist in your account'); got code 'AccessDeniedException'.
CreateTopicRule with a republish action and no iam:PassRole — expected ('AccessDeniedException', 'User: <session-arn> is not authorized to perform: iam:PassRole on resource: <role-arn> because no identity-based policy allows the iam:PassRole action'); got HTTP 200 with an empty body.

## Steps to Reproduce
Cause 1: create a thing <prefix>-dev and a certificate, attach the certificate; create a role granted iot:DetachThingPrincipal on the certificate ARN with Condition StringLike iot:thingArn = arn:<partition>:iot:<region>:<account>:thing/<prefix>-*; AssumeRole and DetachThingPrincipal(thingName='<prefix>-absent', principal=cert) -> expect ResourceNotFoundException, observe AccessDeniedException.
Cause 2: create a role allowed iot:CreateTopicRule+iot:TagResource on one rule ARN and NOT iam:PassRole; AssumeRole and CreateTopicRule with an action {'republish': {'roleArn': <role>, 'topic': ..., 'qos': 0}} -> expect AccessDeniedException naming iam:PassRole, observe HTTP 200.
