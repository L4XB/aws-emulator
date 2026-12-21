Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: iam__ssm__sts.delete-parameters-deletes-a-parameter-whose-delete-parameter-has-an-explicit-deny iam__ssm__sts.delete-parameters-not-authorized-by-delete-parameter-alone-rejected
Issue-Key: iam__ssm__sts.delete-parameters-deletes-a-parameter-whose-delete-parameter-has-an-explicit-deny|_refused#21|AssertionError|raise AssertionError(f"the call was accepted where a refusal was due: {answer!r}")
Issue-Key: iam__ssm__sts.delete-parameters-not-authorized-by-delete-parameter-alone-rejected|_denial#19|AssertionError|raise AssertionError(f"the call should have been refused, but it answered {answer!r}")
Issue-Finder-Service: com.amazonaws.sts#AWSSecurityTokenServiceV20110615
Issue-Trace-Services: com.amazonaws.iam#AWSIdentityManagementV20100508 com.amazonaws.ssm#AmazonSSM com.amazonaws.sts#AWSSecurityTokenServiceV20110615
Issue-Commit: 0bf892f1aa53404cc8d82ace6c0633f2710ec14d

# ssm Parameter Store authorization: an explicit Deny of ssm:DeleteParameter is ignored, and DeleteParameters is authorized by ssm:DeleteParameter instead of its own action (2 causes)

> _Note: this issue was identified against the code base at commit `0bf892f1aa53404cc8d82ace6c0633f2710ec14d`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DeleteParameters

## Description
Cause 1 of 2 — an explicit Deny of ssm:DeleteParameter on a parameter does not refuse DeleteParameter.
AWS: an explicit Deny always wins, so DeleteParameter on the denied parameter is refused with AccessDeniedException, "User: <session arn> is not authorized to perform: ssm:DeleteParameter on resource: <parameter arn> with an explicit deny in an identity-based policy" (fixed text; the session ARN and parameter ARN come from the request), and the parameter survives with its value. Recorded behavior only (authorization is not expressed in the Smithy model).
Emulator: DeleteParameter answers HTTP 200 (empty body) and removes the parameter, although the role's policy carries Allow on ssm:GetParameter/DeleteParameter/DeleteParameters plus a Deny of ssm:DeleteParameter on that exact resource.
Why: the explicit-deny guard — the strongest statement a client can write — does not protect a parameter; a deny-list policy deletes data it was written to protect.
Fix: ssm's DeleteParameter handler / Parameter Store authorization — evaluate Deny statements for the action and resource before mutating.
Traces: iam__ssm__sts.delete-parameters-deletes-a-parameter-whose-delete-parameter-has-an-explicit-deny

Cause 2 of 2 — DeleteParameters is served to a principal that holds only ssm:DeleteParameter.
AWS: the batch API has its own action: a policy allowing ssm:DeleteParameter (but not ssm:DeleteParameters) refuses DeleteParameters with AccessDeniedException, "User: <session arn> is not authorized to perform: ssm:DeleteParameters on resource: arn:aws:ssm:<region>:<account>:parameter<name> because no identity-based policy allows the ssm:DeleteParameters action" — fixed text with the session ARN and the parameter ARN of the request — and the parameter survives; adding ssm:DeleteParameters makes the identical batch call delete it.
Emulator: the batch call answers HTTP 200 with {'DeletedParameters': ['<name>'], 'InvalidParameters': []} under the DeleteParameter-only policy.
Why: the batch operation silently inherits the single-parameter grant, so a policy a client believes forbids bulk deletion permits it.
Fix: ssm's DeleteParameters handler — authorize ssm:DeleteParameters per named parameter (and report the denial with the batch action in the message).
Traces: iam__ssm__sts.delete-parameters-not-authorized-by-delete-parameter-alone-rejected

## Evidence
- delete-parameters-deletes-a-parameter-whose-delete-parameter-has-an-explicit-deny: AssertionError: the call was accepted where a refusal was due: {'ResponseMetadata': {'HTTPStatusCode': 200, 'HTTPHeaders': {'content-length': '2', ...}}} — raised on DeleteParameter under the explicit Deny; the role's GetParameter control read the value first, so the policy was in effect.
- delete-parameters-not-authorized-by-delete-parameter-alone-rejected: AssertionError: the call should have been refused, but it answered {'DeletedParameters': ['/<prefix>/first'], 'InvalidParameters': [], 'ResponseMetadata': {'HTTPStatusCode': 200, ...}}; expected AccessDeniedException naming ssm:DeleteParameters.

## Steps to Reproduce
Cause 1: PutParameter; create a role whose inline policy Allows ssm:GetParameter+DeleteParameter+DeleteParameters on that parameter and Denies ssm:DeleteParameter on it; AssumeRole, GetParameter (succeeds), then DeleteParameter — observe HTTP 200.
Cause 2: PutParameter; role policy Allows only ssm:GetParameter+ssm:DeleteParameter on the parameter; AssumeRole and call DeleteParameters(Names=[<name>]) — observe DeletedParameters instead of AccessDeniedException.
