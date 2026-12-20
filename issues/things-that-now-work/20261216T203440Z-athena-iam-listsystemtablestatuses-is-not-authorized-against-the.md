Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: athena__iam.list-system-table-statuses-scoped-to-table-all-denied
Issue-Key: athena__iam.list-system-table-statuses-scoped-to-table-all-denied|_settle#14|Timeout|time.sleep(min(2 ** attempt, 15))
Issue-Finder-Service: com.amazonaws.athena#AmazonAthena
Issue-Trace-Services: com.amazonaws.athena#AmazonAthena com.amazonaws.iam#AWSIdentityManagementV20100508
Issue-Commit: cb2cb644624ce3019c8f7e040d04c430faaf701d

# athena__iam: ListSystemTableStatuses is not authorized against the system-table resource ARN, so a narrowed grant is never denied (1 cause)

> _Note: this issue was identified against the code base at commit `cb2cb644624ce3019c8f7e040d04c430faaf701d`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListSystemTableStatuses

## Description
Cause 1 of 1: resource-level authorization for athena:ListSystemTableStatuses is not enforced.
AWS: ListSystemTableStatuses authorizes on the system-table resource. A role whose inline policy allows the action on arn:aws:athena:<region>:<account>:system-table/* can list the statuses; the same grant narrowed to arn:aws:athena:<region>:<account>:system-table/ALL no longer covers the listing and a fresh role session is refused HTTP 400 AccessDeniedException 'You are not authorized to perform: athena:ListSystemTableStatuses on the resource. After your AWS administrator or you have updated your permissions, please try again.' (entirely fixed text apart from the action name); widening the grant back to /* restores the listing.
Emulator: the narrowed grant keeps answering a full listing. The check re-lists on fresh assumed-role sessions until the narrowing takes effect (up to 10 attempts with backoff) and never sees a refusal, so it exhausts the 60s check budget — reported as 'Error: Check timed out after 60.0s'. The timeout is the emulator's: every attempt returned a successful listing where AWS denies.
Why: a least-privilege principal reads account-wide system-table state it was explicitly scoped out of, and an authorization regression in a policy is undetectable.
Fix: the ListSystemTableStatuses handler's IAM resource-ARN evaluation (the action must be authorized against system-table/<name>, not treated as unconditionally allowed).
Traces: athena__iam.list-system-table-statuses-scoped-to-table-all-denied

## Evidence
Expected, after re-granting athena:ListSystemTableStatuses on only arn:aws:athena:<region>:<account>:system-table/ALL: ('AccessDeniedException', 'You are not authorized to perform: athena:ListSystemTableStatuses on the resource. After your AWS administrator or you have updated your permissions, please try again.').
Actual: every fresh role session still returned ('ok', <the full status list>); the check consumed its whole wall budget retrying and ended 'Check timed out after 60.0s'.

## Steps to Reproduce
1. iam:CreateRole with a trust policy for the account root; iam:PutRolePolicy allowing athena:ListSystemTableStatuses on arn:aws:athena:<region>:<account>:system-table/*.
2. sts:AssumeRole and call ListSystemTableStatuses — it lists.
3. iam:PutRolePolicy again with Resource narrowed to .../system-table/ALL; assume a NEW role session and call ListSystemTableStatuses: it still lists instead of being refused AccessDeniedException.
