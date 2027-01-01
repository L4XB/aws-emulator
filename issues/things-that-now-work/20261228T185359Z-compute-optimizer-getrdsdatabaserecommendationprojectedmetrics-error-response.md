Issue-Severity: MEDIUM
Issue-Gap-Class: error-response
Issue-Finder-Service: com.amazonaws.computeoptimizer#ComputeOptimizerService
Issue-Commit: 4e0169dbcbac84ac0342c23f1c71c097d03aa6bd

# The projected-metrics readers of a database and of an ECS service refuse their resource ARN with the generic parameter template, echoing the caller's value back

_Filed: 2026-12-28T18:53:59Z_
_Operation: GetRDSDatabaseRecommendationProjectedMetrics | Class: error-response_

> _Note: this issue was identified against the code base at commit `4e0169dbcbac84ac0342c23f1c71c097d03aa6bd`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

The three projected-metrics readers of this service are built on one shared rule (each says so verbatim: "turning `period`, `startTime` and `endTime` into a series is the rule EVERY projected-metrics operation of this service applies"), and each of them first judges the resource ARN its request names. The EC2 reader refuses that value with the crate's one constant sentence and explains why in its own comment: the sentence "names neither the member the value arrived on nor the value itself, so no caller-supplied input is reflected back into the error body". Its two siblings do the opposite: `GetRDSDatabaseRecommendationProjectedMetrics` builds `"The value supplied for parameter resourceArn is not valid: {resourceArn} is not an Amazon Resource Name (ARN)."` and `GetECSServiceRecommendationProjectedMetrics` builds `"The value supplied for parameter serviceArn is not valid: {serviceArn} is not the Amazon Resource Name (ARN) of an Amazon ECS service, ..."` — both name the member the value arrived on AND interpolate the caller's value into the response body. That exact prefix is the wording the crate's own refusal-wording suites declare the service must never answer, and both suites assert its absence on the classes they drive. So one and the same class of bad input (a value that is not the resource ARN this projected-metrics reader needs) is answered with a constant, input-free sentence at one reader and with a value-echoing parameter template at the other two, and a client cannot know which to expect.

## Evidence

The two sides, in this crate:

1. The rule the crate states for this refusal class — `tests/all/client_refusal_wording.rs:5-9`: "Every refusal of a request this API will not accept carries the service's OWN constant sentence for that refusal class: one text for every request in the class, naming the input member or the rejected value only where that sentence itself does. So no refusal reflects caller-supplied input back into the error body"; and `tests/all/client_refusal_wording.rs:36-39` (identically at `tests/all/instance_arn_refusal_wording.rs:34-37`): "/// The generic wording this service must never answer: a refusal built from a member name and\n/// the value the request carried.\nconst GENERIC_PARAMETER_PREFIX: &str = \"The value supplied for parameter\";"

2. The sibling that follows it — `src/ops/get_ec2_recommendation_projected_metrics.rs:226-235`: "// The refusal is the crate's one sentence for the condition\n// ([`crate::state::INVALID_INSTANCE_ARN_MESSAGE`]), the same text the reader of this\n// instance's recommendation answers the same class of value: it names neither the member\n// the value arrived on nor the value itself, so no caller-supplied input is reflected back\n// into the error body." followed by `return Err(invalid_parameter(crate::state::INVALID_INSTANCE_ARN_MESSAGE.to_string()));`

3. The two that break it — `src/ops/get_rds_database_recommendation_projected_metrics.rs:224-230`:
"let Some(parsed) = crate::state::parse_arn(&input.resource_arn) else {\n    return Err(invalid_parameter(format!(\n        \"The value supplied for parameter resourceArn is not valid: {} is not an \\\n         Amazon Resource Name (ARN).\",\n        input.resource_arn\n    )));"
and `src/ops/get_ecs_service_recommendation_projected_metrics.rs:238-245`:
"let Some(reference) = crate::state::parse_ecs_service_arn(&input.service_arn) else {\n    return Err(invalid_parameter(format!(\n        \"The value supplied for parameter serviceArn is not valid: {} is not the \\\n         Amazon Resource Name (ARN) of an Amazon ECS service, which has the form \\\n         arn:aws:ecs:region:aws_account_id:service/cluster-name/service-name.\",\n        input.service_arn\n    )));"

Reachability: neither member is constrained by the model — `smithy_query(query="shape", shape="ResourceArn,ServiceArn")` returns plain `{"type": "string"}` for both, so the handler branch is what answers a malformed value.

Test coverage: no test pins either wording — a grep of `tests/` for `not valid|not the Amazon Resource Name` returns no row for `resourceArn`/`serviceArn` on these two operations, while `tests/all/instance_arn_refusal_wording.rs:144-220` (`both_readers_of_an_instances_analysis_answer_one_instance_arn_sentence`) pins the EC2 side byte for byte, asserting at lines 197-211 that the message contains neither `GENERIC_PARAMETER_PREFIX`, nor the member name, nor the rejected value.

## Steps to Reproduce

1. Opt the account in (UpdateEnrollmentStatus status=Active).
2. POST / with X-Amz-Target: ComputeOptimizerService.GetEC2RecommendationProjectedMetrics and body {"instanceArn":"arn:aws:s3:::a-bucket","stat":"Maximum","period":3600,"startTime":1761000000,"endTime":1761003600} — observe 400 InvalidParameterValueException with the constant sentence "Invalid instance arn.", which names no member and echoes no value.
3. POST / with X-Amz-Target: ComputeOptimizerService.GetRDSDatabaseRecommendationProjectedMetrics and body {"resourceArn":"arn:aws:s3:::a-bucket","stat":"Maximum","period":3600,"startTime":1761000000,"endTime":1761003600} — observe 400 with the message "The value supplied for parameter resourceArn is not valid: arn:aws:s3:::a-bucket is not an Amazon Resource Name (ARN).", which names the member and echoes the value the request carried.
4. POST / with X-Amz-Target: ComputeOptimizerService.GetECSServiceRecommendationProjectedMetrics and body {"serviceArn":"arn:aws:s3:::a-bucket","stat":"Maximum","period":3600,"startTime":1761000000,"endTime":1761003600} — observe the same generic template, again echoing the caller's value.
