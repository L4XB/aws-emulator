Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudtrail__ec2.network-activity-selector-naming-an-error-code-other-than-vpce-access-denied-rejected cloudtrail__ec2.network-activity-selector-with-a-negated-error-code-rejected
Issue-Key: cloudtrail__ec2.network-activity-selector-naming-an-error-code-other-than-vpce-access-denied-rejected|_refusal#15|AssertionError|raise AssertionError(f"the call was expected to be refused but returned {answer!r}")
Issue-Key: cloudtrail__ec2.network-activity-selector-with-a-negated-error-code-rejected|_refusal#15|AssertionError|raise AssertionError(f"the call was expected to be refused but returned {answer!r}")
Issue-Finder-Service: com.amazonaws.cloudtrail#CloudTrail_20131101
Issue-Trace-Services: com.amazonaws.cloudtrail#CloudTrail_20131101 com.amazonaws.ec2#AmazonEC2
Issue-Commit: db62a63a29ba7078a650bae01b9dc7103edd4af0

# PutEventSelectors accepts NetworkActivity errorCode field selectors AWS refuses (2 causes)

> _Note: this issue was identified against the code base at commit `db62a63a29ba7078a650bae01b9dc7103edd4af0`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
PutEventSelectors

## Description
Two net-new root causes, both in the advanced-event-selector validation of the NetworkActivity errorCode field. Each must be closed before submitting.

Cause 1 of 2: an errorCode field selector naming a value other than VpceAccessDenied is accepted.
AWS: in a NetworkActivity advanced event selector the errorCode field accepts only VpceAccessDenied; any other value is refused with InvalidEventSelectorsException (Smithy: PutEventSelectors errors include InvalidEventSelectorsException, client, HTTP 400) and the fixed message "The errorCode field value is not valid.", leaving the trail's selectors unchanged.
Emulator: the selector naming errorCode Equals ['AccessDenied'] is served with 200 and stored (the response echoes the full FieldSelectors list).
Why: a client builds a network-activity selector that AWS would reject, and reads back a trail configuration that cannot exist; the filter silently never matches.
Fix: the PutEventSelectors advanced-selector validation — restrict the errorCode field's values for eventCategory NetworkActivity.
Traces: cloudtrail__ec2.network-activity-selector-naming-an-error-code-other-than-vpce-access-denied-rejected.

Cause 2 of 2: an errorCode field selector using NotEquals is accepted.
AWS: only the Equals operator is valid with the errorCode field; NotEquals is refused with InvalidEventSelectorsException and the fixed message "Only the following operators are valid with the errorCode field: [Equals].", leaving the selectors unchanged.
Emulator: the selector with errorCode NotEquals ['VpceAccessDenied'] is served with 200 and stored.
Why: same as cause 1 — an impossible selector is accepted, and the negation semantics a client expects are never applied.
Fix: the PutEventSelectors advanced-selector validation — restrict the operators permitted on the errorCode field.
Traces: cloudtrail__ec2.network-activity-selector-with-a-negated-error-code-rejected.

## Evidence
Cause 1 — expected ('InvalidEventSelectorsException','The errorCode field value is not valid.'); actual 200 echoing AdvancedEventSelectors with {'Field': 'errorCode', 'Equals': ['AccessDenied']}.
Cause 2 — expected ('InvalidEventSelectorsException','Only the following operators are valid with the errorCode field: [Equals].'); actual 200 echoing AdvancedEventSelectors with {'Field': 'errorCode', 'NotEquals': ['VpceAccessDenied']}.

## Steps to Reproduce
1. Create a trail and a VPC endpoint.
2. PutEventSelectors with an AdvancedEventSelector whose FieldSelectors are eventCategory=NetworkActivity, eventSource=s3.amazonaws.com, vpcEndpointId=<vpce id> and (a) errorCode Equals ['AccessDenied'], then (b) errorCode NotEquals ['VpceAccessDenied'].
3. Observe both are accepted with 200.
