Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: apigateway__iam.resource-policy-grant-denies-a-role-recreated-under-the-same-name-rejected apigateway__iam.rest-api-tag-inherited-by-its-resources-triggers-a-tag-conditioned-deny-denied apigateway__iam.usage-plan-key-inherits-its-plan-tag-for-abac-untagged-plan-denied apigateway__iam.usage-plan-tag-inherited-by-its-keys-scopes-a-tag-conditioned-delete-denied
Issue-Key: apigateway__iam.resource-policy-grant-denies-a-role-recreated-under-the-same-name-rejected|_settle#26|AssertionError|raise AssertionError(f"{what} did not happen within {budget_s:.0f}s; last read {value!r:.300}")
Issue-Key: apigateway__iam.rest-api-tag-inherited-by-its-resources-triggers-a-tag-conditioned-deny-denied|_until_allowed#17|Timeout|time.sleep(delay)
Issue-Key: apigateway__iam.usage-plan-key-inherits-its-plan-tag-for-abac-untagged-plan-denied|_until_allowed#20|Timeout|time.sleep(delay)
Issue-Key: apigateway__iam.usage-plan-tag-inherited-by-its-keys-scopes-a-tag-conditioned-delete-denied|_until_allowed#6|Timeout|time.sleep(delay)
Issue-Commit: 705d5fe561c2f06521cffa74ee4daa096a6ecf9b

# apigateway__iam: 2 causes — a resource policy's deleted-role principal is never rewritten to the role's unique id, and tag-conditioned (ABAC) calls on API Gateway resources never settle

> _Note: this issue was identified against the code base at commit `705d5fe561c2f06521cffa74ee4daa096a6ecf9b`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UpdateRestApi

## Description
TWO net-new causes where API Gateway's IAM-facing behaviour diverges. Both must be closed before this issue is submitted.

Cause 1 of 2: a resource policy that names an IAM role by ARN is not rewritten when that role is deleted, so a role recreated under the same name silently inherits the old grant.
AWS: when a policy (here a REST API resource policy) names a role principal and that role is DELETED, the saved policy document is rewritten to the role's unique id (the AROA... RoleId it was bound to) — the ARN no longer appears. Because a role recreated with the same name gets a NEW unique id, the stored grant no longer matches it and the recreated role is denied. Reading the API's policy back after the delete shows the unique id, not the ARN.
Emulator: the saved principal stays the role ARN for the whole 50 s settle budget (last read 'arn:aws:iam::<account>:role/<name>'), so the policy still names the name and a recreated role would be admitted.
Why: this is the mechanism that stops a deleted principal's permissions from being inherited by a same-named successor. Keeping the ARN turns a deleted-and-recreated role into a privilege escalation path, and the negative test that proves the recreated role is denied cannot run.
Fix: the role-deletion propagation path (IAM delete hook) and the apigateway resource-policy store — on DeleteRole, rewrite stored policy documents that name the role's ARN to its unique RoleId so later evaluation cannot match a new role of the same name.
Traces: apigateway__iam.resource-policy-grant-denies-a-role-recreated-under-the-same-name-rejected.

Cause 2 of 2: tag-conditioned authorization on API Gateway resources never reaches a verdict — the scoped calls neither succeed nor produce AWS's AccessDeniedException inside the check budget.
AWS: API Gateway resources expose their tags to aws:ResourceTag conditions, and a REST API's tag is inherited by its resources while a usage plan's tag is inherited by its keys. A caller whose identity policy allows an action only under StringEquals aws:ResourceTag/<key> is admitted for the matching resource and refused for a non-matching one with AccessDeniedException whose message is 'User: <principal> is not authorized to perform: <action> on resource: <resource ARN> because no identity-based policy allows the <action> action' (fixed text with the principal, action and resource ARN taken from the request and the policy); retagging the resource to match then admits the call.
Emulator: all three checks are killed at the 60 s budget — the ABAC-scoped calls (apigateway:GET on a tagged REST API's resources, apigateway:DELETE on a usage plan key, apigateway:DELETE on a usage plan's keys) never settle into either the admitted or the refused state, so tag inheritance is entirely unobservable.
Why: ABAC on API Gateway is how teams scope access by tag; a call that hangs instead of being allowed or denied makes every such policy untestable, and a client waiting on the call blocks.
Fix: the apigateway authorization path's aws:ResourceTag resolution — resolve the target resource's (and its parent's, for inherited tags) tags when evaluating identity policies, and answer promptly: the action, or AccessDeniedException with the message above.
Traces: apigateway__iam.rest-api-tag-inherited-by-its-resources-triggers-a-tag-conditioned-deny-denied, apigateway__iam.usage-plan-key-inherits-its-plan-tag-for-abac-untagged-plan-denied, apigateway__iam.usage-plan-tag-inherited-by-its-keys-scopes-a-tag-conditioned-delete-denied.

## Evidence
Behavioral suite: '### apigateway__iam' 25/29 (86%), 4 failed; none 'ALREADY FILED' or 'OWNED by'.

Cause 1: [mismatch] apigateway__iam.resource-policy-grant-denies-a-role-recreated-under-the-same-name-rejected — AssertionError: 'rewrite of the saved principal did not happen within 50s; last read \'arn:aws:iam::000000000000:role/sim2real-xsvc-rp-<id>\''. The check first confirms GetRole on the deleted role answers NoSuchEntity 'The role with name <name> cannot be found.', then expects the stored principal to equal the deleted role's RoleId (AROA...).

Cause 2: [mismatch] rest-api-tag-inherited-by-its-resources-triggers-a-tag-conditioned-deny-denied, [mismatch] usage-plan-key-inherits-its-plan-tag-for-abac-untagged-plan-denied, [mismatch] usage-plan-tag-inherited-by-its-keys-scopes-a-tag-conditioned-delete-denied — all 'Check timed out after 60.0s'. Their asserted refusal is ('AccessDeniedException', 'User: arn:aws:sts::<account>:assumed-role/<role>/<session> is not authorized to perform: apigateway:DELETE on resource: arn:aws:apigateway:<region>::/usageplans/<plan>/keys/<key> because no identity-based policy allows the apigateway:DELETE action').

Account ids, role/session names, plan and key ids are per-run values.

## Steps to Reproduce
1. git_clone(), then run_behavioral_suite().
2. Cause 1: create a role, put a REST API resource policy whose principal is that role's ARN, delete the role, then GetRestApi and read the stored policy. Expect the principal to have been rewritten to the role's unique id (AROA...); actual it is still the ARN after 50 s. Recreate the role under the same name and confirm it is denied.
3. Cause 2: tag a REST API (and a usage plan), assume a role whose policy allows apigateway:GET/DELETE only under StringEquals aws:ResourceTag/<key>=<granted>, then make the scoped call against a matching and a non-matching resource. Expect the matching call to be admitted and the non-matching one refused with AccessDeniedException; actual neither answer arrives inside the check budget.
