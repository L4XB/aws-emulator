Issue-Severity: CRITICAL
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: events__sts.session-policy-without-disable-rule-is-denied-and-describe-rule-keeps-state
Issue-Key: events__sts.session-policy-without-disable-rule-is-denied-and-describe-rule-keeps-state|_refusal#26|AssertionError|raise AssertionError(f"the call was expected to be refused but returned {result!r}")
Issue-Finder-Service: com.amazonaws.eventbridge#AWSEvents
Issue-Trace-Services: com.amazonaws.eventbridge#AWSEvents com.amazonaws.sts#AWSSecurityTokenServiceV20110615
Issue-Commit: cffae02eb28fd1f721e1982a3bb98266b014e477

# events__sts: DisableRule succeeds under a session policy that does not allow it — the session policy is not enforced

> _Note: this issue was identified against the code base at commit `cffae02eb28fd1f721e1982a3bb98266b014e477`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DisableRule

## Description
Cause 1 of 1: an AssumeRole session whose session policy allows only events:DescribeRule and events:EnableRule is still allowed to call DisableRule.

AWS: recorded behavior only for the sentence (the model does not carry it); the effective permission of an assumed-role session is the intersection of the role's identity policy and the session policy, so an action the session policy omits is denied. AWS refuses with AccessDeniedException and a message of the fixed shape 'User: ' + the assumed-role session's ARN + ' is not authorized to perform: events:DisableRule on resource: ' + the rule ARN + ' because no session policy allows the events:DisableRule action' — fixed text as quoted, with the principal ARN, the action and the resource ARN taken from the request and the session.

Emulator: DisableRule returns HTTP 200 and the rule's state actually changes; no refusal at all. The complementary half (the unrestricted session may disable it) is therefore indistinguishable from the restricted one.

Why: a session policy is the standard way to down-scope a delegated session; if it is ignored, a caller that believes it has handed out read-plus-enable rights can disable rules, and any security test that asserts the denial passes vacuously.

Fix: the authorization gate on the events crate's rule-state operations — it must evaluate the session policy of the calling credentials and render AWS's 'because no session policy allows the <action> action' AccessDeniedException.

Traces: the failing check below.

## Evidence
Expected: ('AccessDeniedException', 'User: arn:aws:sts::<account>:assumed-role/<role>/<session> is not authorized to perform: events:DisableRule on resource: <rule arn> because no session policy allows the events:DisableRule action'), with the rule left ENABLED.
Actual: AssertionError: the call was expected to be refused but returned {'ResponseMetadata': {... 'HTTPStatusCode': 200 ...}} — DisableRule succeeded.

## Steps to Reproduce
1. Create a role trusted by the caller with an inline policy allowing events:DescribeRule, events:EnableRule and events:DisableRule on a rule ARN.
2. AssumeRole with a session Policy that allows only events:DescribeRule and events:EnableRule.
3. With those session credentials call DisableRule on the rule — it succeeds instead of being refused AccessDeniedException.
