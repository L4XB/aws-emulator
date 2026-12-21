Issue-Source: trace-sweep-divergence
Issue-Trace: sts-assume-role-policy-arn-length-bounds
Issue-Step: task#6
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: sts-assume-role-policy-arn-length-bounds sts-assume-role-policy-arns-arn-character-pattern
Issue-Shape-Id: com.amazonaws.sts#AWSSecurityTokenServiceV20110615
Issue-Key: sts|AssumeRole|4xx->4xx|$.ErrorResponse.Error.Message
Issue-Finder-Service: com.amazonaws.sts#AWSSecurityTokenServiceV20110615
Issue-Trace-Services: com.amazonaws.sts#AWSSecurityTokenServiceV20110615
Issue-Commit: 281e27da7215eb5cfdf4801d8486b14a79a71adc

# sts AssumeRole PolicyArns length/pattern refusal does not render the rejected policy descriptor the way AWS words it

> _Note: this issue was identified against the code base at commit `281e27da7215eb5cfdf4801d8486b14a79a71adc`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
AssumeRole

## Description
Cause 1 of 1: when AssumeRole is refused because a PolicyArns list member violates its modelled ARN constraint, the emulator classifies the refusal correctly (HTTP 400, same Error.Code as the recording) but writes an Error.Message that is not the sentence AWS words for this class.

AWS: Smithy (services/service-com-amazonaws-sts-awssecuritytokenservicev20110615/smithy-model/com-amazonaws-sts-awssecuritytokenservicev20110615.json) — AssumeRole.PolicyArns targets policyDescriptorListType, whose member is a PolicyDescriptorType carrying a bounded `arn` (arnType-style @length max 2048, with the arn character @pattern). A member that breaks the bound or the pattern is a single constraint violation answered HTTP 400. The message text is not in the model, so it is recorded behavior only: AWS renders the offending LIST MEMBER inside the standard '1 validation error detected: Value ... failed to satisfy constraint: ...' frame using its PolicyDescriptorType(arn=<arn>) form — the recorded expectation for this step begins 'PolicyDescriptorType(arn=arn:aws:iam::000000000000:policy/sim2real/xxxx…'. Fixed text for the class: the validation-error frame plus the literal 'PolicyDescriptorType(arn=' ... ')' rendering; variable parts: the rejected ARN exactly as sent in the request, the member path and the limit from the model.
Emulator: status 400 and Error.Code match, but $.ErrorResponse.Error.Message is a different string — it does not render a rejected policyArns member in AWS's PolicyDescriptorType(arn=...) form inside the validation sentence, so the message diverges on every over-long or pattern-violating PolicyArns member, not only on the recorded one.
Why: the message is the only place the offending session-policy ARN is named. A client (or an SDK/CLI test) that parses the validation text to report which managed policy ARN was rejected cannot locate it, and any message-equality assertion against AWS fails; an operator sees a refusal that does not identify the bad list member.
Fix: AssumeRole's input validation / validation-error serializer in the STS service crate (services/service-com-amazonaws-sts-awssecuritytokenservicev20110615/src/ops/assume_role.rs and the shared validation-message rendering it uses) — render a rejected policyDescriptorListType member as PolicyDescriptorType(arn=<arn>) inside the standard single-validation-error sentence.
Note: open issue 20261219T024218Z-sts-refusal-messages-diverge-validation-error-text-and.md describes this same cause as its 'Cause 2 of 4', but its replay pointer does not carry this fixture step's key (the replay reports owned_by empty for this cluster), so the cause is re-filed here with the binding a fixer needs to re-replay it. Closing it there without this key would leave the step unrun.
Traces: sts-assume-role-policy-arn-length-bounds#task#6 (same cluster: sts-assume-role-policy-arns-arn-character-pattern#task#5).

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator built from this checkout: 76 fixtures, 300 steps, 251 passed, 49 mismatched, score 83.7%.

Cluster: fixture sts-assume-role-policy-arn-length-bounds, step task#6, service sts, operation AssumeRole, expected status 400, actual status 400, owned_by: none, affected_count 2 (sts-assume-role-policy-arn-length-bounds#task#6, sts-assume-role-policy-arns-arn-character-pattern#task#5).
  $.ErrorResponse.Error.Message: value_mismatch — expected text renders the rejected list member as 'PolicyDescriptorType(arn=arn:aws:iam::000000000000:policy/sim2real/xxxxxxxx…)' (an ARN padded past the modelled 2048-character bound); the emulator's message for the same refusal is a different string that does not carry that rendering.
  Status and Error.Code agree on both sides; the message is the only diverging field.
  The account id, policy path and the padding characters in the recorded ARN are that recording's values — they fill the template; the requirement is the PolicyDescriptorType(arn=...) rendering inside AWS's single-validation-error sentence, with the ARN taken verbatim from the request.

Model grounding: smithy_query query=operation AssumeRole on services/service-com-amazonaws-sts-awssecuritytokenservicev20110615/smithy-model/com-amazonaws-sts-awssecuritytokenservicev20110615.json — PolicyArns -> policyDescriptorListType; modelled errors for AssumeRole (MalformedPolicyDocument/PackedPolicyTooLarge/... all client, httpError 400).

## Steps to Reproduce
1. git clone the repo and build/boot the emulator from this checkout.
2. Replay the wire corpus (trace set simparity-wire-aws-v1).
3. Replay fixture sts-assume-role-policy-arn-length-bounds, step task#6 — sts.assume_role(RoleArn=<role>, RoleSessionName=<name>, PolicyArns=[{"arn": <ARN longer than the modelled bound>}]).
4. Observe HTTP 400 with the recorded Error.Code, then compare $.ErrorResponse.Error.Message with the recorded sentence that renders the rejected member as PolicyDescriptorType(arn=<the ARN sent>); the emulator's message does not use that rendering.
5. The same divergence reproduces at sts-assume-role-policy-arns-arn-character-pattern#task#5 with a member ARN that breaks the character pattern instead of the length bound.
