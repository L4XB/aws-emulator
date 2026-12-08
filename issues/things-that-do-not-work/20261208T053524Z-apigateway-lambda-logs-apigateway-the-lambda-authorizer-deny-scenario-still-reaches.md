Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: apigateway__lambda__logs.apigw-lambda-authorizer-deny-blocks-backend-invocation
Issue-Key: apigateway__lambda__logs.apigw-lambda-authorizer-deny-blocks-backend-invocation|_stays_absent#22|Timeout|time.sleep(interval_s)
Issue-Commit: 6a759531f1ce5cc19e9f5ef4c8ad69a8475f9492

# apigateway: the Lambda-authorizer deny scenario still reaches no verdict (check killed at the 60 s budget)

> _Note: this issue was identified against the code base at commit `6a759531f1ce5cc19e9f5ef4c8ad69a8475f9492`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
execute-api:Invoke

## Description
Cause 1 of 1: the deny path of a REST Lambda TOKEN authorizer, together with the CloudWatch Logs evidence that the backend was not invoked, never materialises.
AWS: recorded behavior only — in the recording the deployed stage refuses a request whose token is not 'allow-me' (the authorizer returns Effect: Deny) with a 403 AccessDeniedException at the gateway, the backend function is never invoked, and that absence is observable in the function's CloudWatch Logs stream; the positive control with token 'allow-me' is served 200. All of this completes inside the budget.
Emulator: 'Check timed out after 60.0s' — the scenario never converges, so neither the refusal nor the 'backend never ran' evidence is produced.
Why: a client sees a hang instead of AWS's refusal, and the security-relevant guarantee (a denied request never reaches the integration) cannot be observed at all.
Fix: the execute-api front door's TOKEN-authorizer deny path on a deployed stage and the log-delivery observability the check reads. The replay output gives no narrower diagnosis than 'no verdict within the budget'.
Traces: apigateway__lambda__logs.apigw-lambda-authorizer-deny-blocks-backend-invocation. Open issue 20261107T191316Z-apigateway-lambda-logs-the-lambda-authorizer-deny-check.md describes the same scenario hanging but was not credited with this check's replay key by the suite, so this issue carries it.

## Evidence
Replay output for the check: 'Error: Check timed out after 60.0s' (check group 'overly-permissive', SERVICES = apigateway, lambda, logs). No assertion was reached: the emulator produced neither the 403 deny nor the CloudWatch Logs evidence the recording shows.

## Steps to Reproduce
1. Deploy a REST API stage with an AWS_PROXY Lambda integration behind a Lambda TOKEN authorizer that Allows only the token 'allow-me'.
2. GET the method with a non-matching token and then inspect the function's log group for any invocation record.
3. The scenario does not complete within 60 s — no refusal and no log evidence are ever available.
