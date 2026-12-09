Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: rds__s3.cfn-deploy-rds-cluster-missing-iam-trust-negative
Issue-Key: rds__s3.cfn-deploy-rds-cluster-missing-iam-trust-negative|_assert_add_role_never_accepted#13|Timeout|assert code == "InvalidParameterValue", f"expected InvalidParameterValue for a mistrusted role, got {code}: {exc}"
Issue-Commit: 2e7e466d433060585e16a01326de041d1f31e661

# rds__s3: the CFN-deployed RDS cluster missing-IAM-trust check never completes — the emulator does not reach the recorded state inside the check's 60 s budget

> _Note: this issue was identified against the code base at commit `2e7e466d433060585e16a01326de041d1f31e661`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateStack

## Description
One net-new root cause (Cause 1 of 1). Failing check: rds__s3.cfn-deploy-rds-cluster-missing-iam-trust-negative.

Cause 1 of 1: the trajectory 'CloudFormation stack deploying an RDS cluster whose S3 role lacks the rds.amazonaws.com trust' never converges against the emulator; the check consumed its entire 60 s budget without reaching the point it asserts on, so no answer was ever graded.

AWS:      recorded behavior only (the harness recorded this trajectory inside the same budget against AWS; CloudFormation resource types are not Smithy shapes, and the wire operations are CreateStack/DescribeStacks/DescribeStackEvents plus RDS AddRoleToDBCluster). The recording deploys the stack and expects the association of a role that cannot be assumed by RDS to be refused, with the stack reaching a terminal state inside the budget.
Emulator: the check produced no assertion at all — the replay reports only 'Error: Check timed out after 60.0s'. Either a stack resource never reaches a terminal status (the stack sits IN_PROGRESS), or an RDS wait loop in the check never satisfies its condition, so the check is killed before it can grade anything.
Why:      a client deploying an RDS cluster through CloudFormation gets a stack that does not settle, and the specific refusal this check exists for — an S3-import/export role whose trust policy omits rds.amazonaws.com being rejected — is never reported. All other failures in this service heading are already owned by other issues, so this non-convergence would otherwise go unrecorded.
Fix:      the CloudFormation resource handlers for the RDS resources in this template (their create/stabilization path, i.e. whatever keeps the stack from reaching a terminal status) and/or the RDS role-association validation that must refuse a role RDS cannot assume. A fixer should first establish WHERE the trajectory stalls — the replay output carries no further diagnosis than the timeout.
Note:     this issue is grounded in a timeout, not in an observed wrong value: the divergence is that the emulator does not reach the recorded state within the budget AWS satisfied. It is filed rather than dropped so the non-convergence is not lost.
Traces:   rds__s3.cfn-deploy-rds-cluster-missing-iam-trust-negative.

## Evidence
Check rds__s3.cfn-deploy-rds-cluster-missing-iam-trust-negative, verdict mismatch, from the replay of simparity-behavioral-aws-v1 against the emulator built from this checkout (3065/3434 passed, 89.3%; bootstrap_signal false).

Actual (emulator):
  Error: Check timed out after 60.0s
(no assertion was reached; this is the whole detail the replay reports for this check.)

Expected (AWS): the check completes inside its budget — the stack reaches a terminal status and associating the S3 role whose trust policy does not name rds.amazonaws.com is refused, leaving the cluster without that role. Stack names, cluster identifiers, role names and bucket names are per-run values.

## Steps to Reproduce
1. Clone the repo, boot the emulator built from that checkout, and replay simparity-behavioral-aws-v1.
2. CreateStack with this check's template: an S3 bucket, an IAM role whose trust policy does NOT name rds.amazonaws.com, and the RDS cluster resources that reference it.
3. Poll DescribeStacks/DescribeStackEvents for a terminal stack status and then attempt the role association.
4. Observe the check never finishes: it is killed at its 60 s budget with nothing graded; note which resource is still *_IN_PROGRESS.
5. Expected: the stack settles inside the budget and the association of the untrusted role is refused.
6. Re-replay rds__s3.cfn-deploy-rds-cluster-missing-iam-trust-negative to confirm the fix.
