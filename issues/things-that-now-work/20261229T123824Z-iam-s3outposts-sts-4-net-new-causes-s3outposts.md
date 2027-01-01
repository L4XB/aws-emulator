Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: iam__s3outposts__sts.list-endpoints-explicit-deny-overrides-allow-rejected iam__s3outposts__sts.list-endpoints-outside-permissions-boundary-rejected iam__s3outposts__sts.list-endpoints-outside-session-policy-rejected iam__s3outposts__sts.list-outposts-with-s3-principal-tag-condition-mismatch-rejected
Issue-Key: iam__s3outposts__sts.list-endpoints-explicit-deny-overrides-allow-rejected|_refusal#15|AssertionError|raise AssertionError(f"expected a refusal, but the call succeeded: {result!r}")
Issue-Key: iam__s3outposts__sts.list-endpoints-outside-permissions-boundary-rejected|_refusal#20|AssertionError|raise AssertionError(f"expected a refusal, but the call succeeded: {result!r}")
Issue-Key: iam__s3outposts__sts.list-endpoints-outside-session-policy-rejected|_refusal#13|AssertionError|raise AssertionError(f"expected a refusal, but the call succeeded: {result!r}")
Issue-Key: iam__s3outposts__sts.list-outposts-with-s3-principal-tag-condition-mismatch-rejected|_refusal#10|AssertionError|raise AssertionError(f"expected a refusal, but the call succeeded: {result!r}")
Issue-Finder-Service: com.amazonaws.s3outposts#S3Outposts
Issue-Trace-Services: com.amazonaws.iam#AWSIdentityManagementV20100508 com.amazonaws.s3outposts#S3Outposts com.amazonaws.sts#AWSSecurityTokenServiceV20110615
Issue-Commit: ad06bd777a4b36a63018d4fbd947fd9ebaa969f2

# iam__s3outposts__sts: 4 net-new causes — S3Outposts serves calls that IAM must refuse (explicit deny, permissions boundary, session policy, principal-tag condition all ignored)

> _Note: this issue was identified against the code base at commit `ad06bd777a4b36a63018d4fbd947fd9ebaa969f2`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListEndpoints

## Description
Four net-new root causes, all replayed against S3 on Outposts under STS-assumed-role credentials whose IAM authorization should refuse the call. In every case the emulator answered HTTP 200 with an empty result set instead of refusing. They are listed separately because each exercises a different arm of IAM policy evaluation and each must be closed; if one authorization layer fixes several, the fixer must still re-replay every check id listed.

Common AWS grounding: S3Outposts declares AccessDeniedException among its service-common errors (Smithy: S3Outposts common_errors = [AccessDeniedException, InternalServerException, ThrottlingException, ValidationException]; protocols [restJson1]; authSchemes [sigv4]). A refused call answers with that error code. The message is AWS's standard authorization-failure text, whose fixed parts are literal and whose variable parts come from the request and from the caller's own policies:
  - for an explicit deny in an identity-based policy: 'User: <session-arn> is not authorized to perform: <action> on resource: <resource-arn> with an explicit deny in an identity-based policy' — fixed text: 'User: ', ' is not authorized to perform: ', ' on resource: ', ' with an explicit deny in an identity-based policy'; variable: the assumed-role session ARN (arn:<partition>:sts::<account>:assumed-role/<role-name>/<session-name>), the action (e.g. s3-outposts:ListEndpoints) and the resource ARN the operation authorizes against (arn:<partition>:s3-outposts:<region>:<account>:outpost/*/endpoint/*).
  - for an implicit deny (no matching Allow after a boundary, a session policy or a failing condition): 'User: <session-arn> is not authorized to perform this operation' — fixed text: 'User: ' and ' is not authorized to perform this operation'; variable: the session ARN only.
Never treat one run's generated role name, session name or account as part of the template.

Cause 1 of 4: an explicit Deny beside an Allow does not refuse the call.
AWS: a role whose inline policy holds Allow s3-outposts:ListEndpoints, Allow s3-outposts:ListOutpostsWithS3 and Deny s3-outposts:ListEndpoints (all Resource '*') is refused on ListEndpoints with AccessDeniedException and the explicit-deny message above, while ListOutpostsWithS3 in the same session is served — deny always overrides allow.
Emulator: ListEndpoints under that session returned HTTP 200 {'Endpoints': []}.
Traces: iam__s3outposts__sts.list-endpoints-explicit-deny-overrides-allow-rejected.

Cause 2 of 4: a permissions boundary does not cap the role's effective permissions.
AWS: a role whose identity policy allows both actions but whose permissions boundary allows only s3-outposts:ListOutpostsWithS3 is refused on ListEndpoints with AccessDeniedException and 'User: <session-arn> is not authorized to perform this operation' (an implicit deny — the boundary grants no Allow for it), while ListOutpostsWithS3 is served.
Emulator: ListEndpoints under that session returned HTTP 200 {'Endpoints': []}.
Traces: iam__s3outposts__sts.list-endpoints-outside-permissions-boundary-rejected.

Cause 3 of 4: an AssumeRole session policy does not narrow the session.
AWS: AssumeRole called with Policy=<document allowing only s3-outposts:ListOutpostsWithS3> yields credentials that are refused on ListEndpoints with AccessDeniedException and 'User: <session-arn> is not authorized to perform this operation', even though the role itself allows it; the same role assumed WITHOUT a session policy still lists endpoints.
Emulator: ListEndpoints under the scoped session returned HTTP 200 {'Endpoints': []}.
Traces: iam__s3outposts__sts.list-endpoints-outside-session-policy-rejected.

Cause 4 of 4: a condition key on a session tag (aws:PrincipalTag) is not evaluated.
AWS: a role whose Allow on s3-outposts:ListOutpostsWithS3 is conditioned on a session tag value serves the session assumed with the matching tag and refuses the session assumed with a non-matching tag value, with AccessDeniedException and 'User: <session-arn> is not authorized to perform this operation'.
Emulator: ListOutpostsWithS3 under the non-matching session returned HTTP 200 {'Outposts': []}.
Traces: iam__s3outposts__sts.list-outposts-with-s3-principal-tag-condition-mismatch-rejected.

Why (all four): the emulator authorizes nothing on S3Outposts — it serves any syntactically valid request regardless of the identity policy, permissions boundary, session policy or condition keys attached to the credentials presented. A client exercising least-privilege, testing a guardrail, or asserting that a deny/boundary/session-scope works gets a false pass: code that must observe AccessDeniedException observes an empty 200 instead, so negative authorization tests cannot be written against the emulator and a policy regression is indistinguishable from a correct policy.
Fix: the authorization step in front of the S3Outposts operation handlers — the request pipeline must evaluate the caller's IAM identity policies, permissions boundary, STS session policy and condition keys (including aws:PrincipalTag from AssumeRole Tags) before dispatching, and refuse with AccessDeniedException plus the message templates above, distinguishing the explicit-deny wording from the implicit-deny wording.

## Evidence
Expected in each case: ClientError with Error.Code 'AccessDeniedException' and Error.Message as templated above (explicit-deny wording for cause 1, 'User: <session-arn> is not authorized to perform this operation' for causes 2-4).
Actual (cause 1): AssertionError: expected a refusal, but the call succeeded: {'ResponseMetadata': {'HTTPStatusCode': 200, 'HTTPHeaders': {'content-type': 'application/json', 'content-length': '16', 'date': '...'}, 'RetryAttempts': 0}, 'Endpoints': []}
Actual (cause 2): same 200 {'Endpoints': []}.
Actual (cause 3): same 200 {'Endpoints': []}.
Actual (cause 4): 200 {'Outposts': []} (content-length 15).
In all four the control call that SHOULD be served (ListOutpostsWithS3, or the matching-tag session) was served, so the divergence is confined to the calls IAM must refuse.

## Steps to Reproduce
1. Boot the emulator. 2. Cause 1: iam.CreateRole with a trust policy for arn:<partition>:iam::<account>:root, PutRolePolicy holding [Allow s3-outposts:ListEndpoints, Allow s3-outposts:ListOutpostsWithS3, Deny s3-outposts:ListEndpoints] on Resource '*'; sts.AssumeRole it; call s3outposts ListEndpoints with those credentials -> 200 instead of AccessDeniedException. 3. Cause 2: same role but identity policy allowing both actions and a permissions boundary allowing only s3-outposts:ListOutpostsWithS3; assume and call ListEndpoints -> 200. 4. Cause 3: role allowing both actions; sts.AssumeRole with Policy allowing only s3-outposts:ListOutpostsWithS3; call ListEndpoints -> 200. 5. Cause 4: role whose Allow on s3-outposts:ListOutpostsWithS3 is conditioned on a session tag value; sts.AssumeRole with Tags carrying a different value; call ListOutpostsWithS3 -> 200.
