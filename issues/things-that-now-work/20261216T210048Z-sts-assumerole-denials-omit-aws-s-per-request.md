Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: sts.assume-role-mfa-session-role-mfa-gated-permission-denied sts.token-issue-time-deny-reaches-recursively-scoped-credentials-minted-after-its-cutoff
Issue-Shape-Id: com.amazonaws.sts#AWSSecurityTokenServiceV20110615
Issue-Key: sts.assume-role-mfa-session-role-mfa-gated-permission-denied|run#29|AssertionError|assert (code, message) == ("AccessDenied", _denial(head, message)), (
Issue-Related: 20261216T210048Z-cognito-identity-iam-sts-cognito-identity-sessions-iam-policy-variables-are-not.md
Issue-Finder-Service: com.amazonaws.sts#AWSSecurityTokenServiceV20110615
Issue-Trace-Services: com.amazonaws.sts#AWSSecurityTokenServiceV20110615
Issue-Commit: 0bf892f1aa53404cc8d82ace6c0633f2710ec14d

# sts AssumeRole denials omit AWS's per-request authorization-details pointer, and a token-issue-time Deny also refuses a session issued after its cutoff (2 causes)

> _Note: this issue was identified against the code base at commit `0bf892f1aa53404cc8d82ace6c0633f2710ec14d`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
AssumeRole

## Description
Cause 1 of 2 — the AssumeRole denial message stops at the refusal sentence.
AWS: an authorization denial ends with the per-request authorization-details pointer ". Go to https://<region>.console.aws.amazon.com/iam/home?region=<region>#/authorization-details/<id> for complete details, or call the GetRequestAuthorizationDetails API with the following authorization id: <id>", where the console Region and the id are per-request values and the SAME id appears in the link and after "authorization id:". The refusal head itself is "User: <principal arn> is not authorized to perform: sts:AssumeRole on resource: <role arn>". The emulator already emits this suffix on IAM denials (see the GetRole refusals in sts.token-issue-time-deny...), so the text exists in the build; the STS path does not use it.
Emulator: for an AssumeRole without MFA against a trust policy that requires MFA the message is exactly 'User: arn:aws:iam::<account>:user/<user> is not authorized to perform: sts:AssumeRole on resource: arn:aws:iam::<account>:role/<role>' and nothing more.
Why: the denial text differs from AWS's for the same refusal class and a client that follows the pointer (or asserts that the link and trailing id name the same authorization id) has nothing to follow.
Fix: the sts AssumeRole denial serializer — append the authorization-details pointer the IAM denial path already builds.
Traces: sts.assume-role-mfa-session-role-mfa-gated-permission-denied

Cause 2 of 2 — a Deny conditioned on DateLessThan aws:TokenIssueTime also refuses a session issued after the cutoff.
AWS: aws:TokenIssueTime is the instant the calling session was issued (scoped credentials inherit their parent session's), so a Deny of iam:GetRole conditioned on DateLessThan aws:TokenIssueTime <cutoff> refuses the pre-cutoff session and every layer scoped from it, while a FRESH session of the same role issued after the cutoff is still served.
Emulator: the fresh session, minted after the cutoff, is also refused — GetRole answers AccessDenied, "User: <session arn> is not authorized to perform: iam:GetRole on resource: role <role> with an explicit deny in an identity-based policy. Go to ... authorization id: <id>" — so the condition matches a session whose issue time is past the cutoff and the key is not bound to the session's own issue instant.
Why: the documented credential-revocation idiom revokes too much: re-authenticating (a new session after the cutoff) does not restore access, so a client has no way to recover a principal after a revoke-older-sessions policy is attached.
Fix: STS session issuance and the IAM request-context builder — bind aws:TokenIssueTime to the calling session's issue instant (inherited by GetScopedCredentials layers) and evaluate date conditions against it.
Traces: sts.token-issue-time-deny-reaches-recursively-scoped-credentials-minted-after-its-cutoff

## Evidence
- sts.assume-role-mfa-session-role-mfa-gated-permission-denied: AssertionError: AssumeRole without MFA on a trust policy requiring MFA was not refused: ('AccessDenied', 'User: arn:aws:iam::<account>:user/<user> is not authorized to perform: sts:AssumeRole on resource: arn:aws:iam::<account>:role/<role>') — the check builds the expected text as that head plus the pointer the message itself carries, and falls back to '<authorization details pointer naming one id twice>' when the message has none, which is what happened.
- sts.token-issue-time-deny-reaches-recursively-scoped-credentials-minted-after-its-cutoff: ClientError (AccessDenied) when calling GetRole: 'User: arn:aws:sts::<account>:assumed-role/<role>/<session> is not authorized to perform: iam:GetRole on resource: role <role> with an explicit deny in an identity-based policy. Go to https://us-east-1.console.aws.amazon.com/iam/home?region=us-east-1#/authorization-details/<id> for complete details, or call the GetRequestAuthorizationDetails API with the following authorization id: <id>' — raised on the fresh session, which the earlier assertions confirmed was minted at an instant >= the cutoff.

## Steps to Reproduce
Cause 1: create a user and a role whose trust requires aws:MultiFactorAuthPresent; call AssumeRole with the user's long-term key and no MFA — read the denial message, which carries no ". Go to ... authorization id: <id>" suffix.
Cause 2: create a role trusting the account with an inline Allow of iam:GetRole and sts:GetScopedCredentials; AssumeRole (parent), note its issue instant, set cutoff = issue+2s, wait past it, scope down twice, AssumeRole again for a FRESH session, then attach a Deny of iam:GetRole with Condition DateLessThan aws:TokenIssueTime=<cutoff>; call GetRole with the fresh session — observe the explicit-deny AccessDenied instead of the role.
