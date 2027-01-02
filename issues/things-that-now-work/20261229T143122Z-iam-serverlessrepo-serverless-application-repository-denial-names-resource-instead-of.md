Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: iam__serverlessrepo.sar-role-without-policy-denied-granted-twin-allowed
Issue-Key: iam__serverlessrepo.sar-role-without-policy-denied-granted-twin-allowed|run#17|AssertionError|assert message == want, f"the {action} denial said {message!r}, expected {want!r}"
Issue-Finder-Service: com.amazonaws.iam#AWSIdentityManagementV20100508
Issue-Trace-Services: com.amazonaws.iam#AWSIdentityManagementV20100508 com.amazonaws.serverlessapplicationrepository#ServerlessApplicationRepository
Issue-Commit: 5d88a9efd25df46410906272f24209c8504087bd

# Serverless Application Repository denial names resource '*' instead of the applications ARN

> _Note: this issue was identified against the code base at commit `5d88a9efd25df46410906272f24209c8504087bd`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListApplications

## Description
Cause 1 of 1: the AccessDenied message for serverlessrepo:ListApplications names '*' where AWS names the applications resource ARN.

AWS: recorded behavior only for the message text. The refusal reads 'User: <caller-arn> is not authorized to perform: serverlessrepo:ListApplications on resource: arn:aws:serverlessrepo:<region>:<account>:applications/* because no identity-based policy allows the serverlessrepo:ListApplications action' — the fixed frame with the caller ARN from the request and the applications collection ARN built from the request's region and account.

Emulator: the same denial names 'on resource: *'.

Why: a caller parsing the denial to learn what was refused, or comparing it against AWS's wording, sees a wildcard instead of the resource that was evaluated; the status and the AccessDenied code are right.

Fix: the resource ARN the serverlessrepo handlers put into the authorization request for ListApplications, and hence into the denial message.

Traces: iam__serverlessrepo.sar-role-without-policy-denied-granted-twin-allowed.

## Evidence
Got '... is not authorized to perform: serverlessrepo:ListApplications on resource: * because no identity-based policy allows the serverlessrepo:ListApplications action'; expected '... on resource: arn:aws:serverlessrepo:us-west-2:<account>:applications/* ...'.

## Steps to Reproduce
1. Assume a role with no serverlessrepo permissions.
2. Call ListApplications and read the AccessDenied message — it names '*'.
