Issue-Severity: LOW
Issue-Gap-Class: error-response
Issue-Commit: 7b8c47f0c31ec5d8cc6fe62cc11367b516e5fb2a

# The cross-account ARN census claims to cover "every reader of this service that takes a resource ARN" but omits the EC2 and ECS projected-metrics readers

_Filed: 2026-12-08T01:24:39Z_
_Operation: GetECSServiceRecommendationProjectedMetrics | Class: error-response_

> _Note: this issue was identified against the code base at commit `7b8c47f0c31ec5d8cc6fe62cc11367b516e5fb2a`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

The crate words the cross-account refusal ONCE (`crate::state::CROSS_ACCOUNT_MESSAGE`) and pins that single wording with a census suite, `tests/all/cross_account_resource_arns.rs`, whose table `ARN_MEMBERS` is documented as "Every reader of this service that takes a resource ARN, in each ARN form its member documents" and whose stated purpose is "so no reader can answer what another refuses".

The table has 12 rows and omits two readers that take a resource ARN and that each implement the very refusal the census governs:

* `GetECSServiceRecommendationProjectedMetrics$serviceArn` — `src/ops/get_ecs_service_recommendation_projected_metrics.rs:250-257`
* `GetEC2RecommendationProjectedMetrics$instanceArn` — `src/ops/get_ec2_recommendation_projected_metrics.rs:238-245`

The omission is not a judgement that projected-metrics readers are out of scope: the third member of the same family, `GetRDSDatabaseRecommendationProjectedMetrics$resourceArn`, IS a row (`tests/all/cross_account_resource_arns.rs:214-220`), with a `projection_window()` helper added precisely so a projected-metrics reader can be driven from this table. So the table already carries the machinery for the two it leaves out.

The consequence is exactly the drift the census exists to prevent. The test `a_resource_arn_of_another_account_is_refused_by_every_reader` asserts the exact `message` equals `CROSS_ACCOUNT_MESSAGE` for each row; the two omitted readers' own suites assert only the HTTP status and the error CODE for their "another account's ..." rows, never the message. Either handler could therefore be changed to answer a locally-authored sentence — or to stop refusing a well-formed ARN of another account at all and answer the empty projection instead — and the whole suite would still pass, while the crate's own statement that the refusal is "worded once for the whole crate ... so no two readers differ" would be false.

## Evidence

The census's completeness claim — services/service-com-amazonaws-computeoptimizer-computeoptimizerservice/tests/all/cross_account_resource_arns.rs:3-4:
```
//! What the ACCOUNT FIELD of a resource ARN may name, over the wire, for every reader of
//! this service that takes one.
```
and :20-25:
```
//! The rows below are the CLASS of ARN-valued members (one ARN member per reader, in each
//! ARN form that member documents) crossed with the class of account fields (the caller's
//! own account, and well-formed 12-digit ids naming another account), so no reader can
//! answer what another refuses.
```
and the table's own doc — tests/all/cross_account_resource_arns.rs:134-136:
```
/// Every reader of this service that takes a resource ARN, in each ARN form its member
/// documents.
const ARN_MEMBERS: [ArnMember; 12] = [
```
Its twelve rows (:136-221) are GetEffectiveRecommendationPreferences (instance ARN), GetEC2InstanceRecommendations, GetEffectiveRecommendationPreferences (group ARN), GetAutoScalingGroupRecommendations, GetEBSVolumeRecommendations, GetLambdaFunctionRecommendations, GetECSServiceRecommendations, GetIdleRecommendations, GetLicenseRecommendations, GetRDSDatabaseRecommendations (db ARN), GetRDSDatabaseRecommendations (cluster ARN), and — :214-220 —
```
    ArnMember {
        operation: "GetRDSDatabaseRecommendationProjectedMetrics",
        member: "resourceArn",
        arn_of: db_arn_of,
        list: false,
        other_members: projection_window,
    },
```
Neither `GetEC2RecommendationProjectedMetrics` nor `GetECSServiceRecommendationProjectedMetrics` appears, although both take a resource ARN and both apply the refusal the census governs — src/ops/get_ecs_service_recommendation_projected_metrics.rs:250-257:
```
        if crate::state::arn_names_other_account(
            &reference.account_id,
            ::engine::emulator_account_id(),
        ) {
            return Err(invalid_parameter(
                crate::state::CROSS_ACCOUNT_MESSAGE.to_string(),
            ));
        }
```
and src/ops/get_ec2_recommendation_projected_metrics.rs:238-245:
```
        if crate::state::arn_names_other_account(
            parsed.account_id,
            ::engine::emulator_account_id(),
        ) {
            return Err(invalid_parameter(
                crate::state::CROSS_ACCOUNT_MESSAGE.to_string(),
            ));
        }
```
What the census asserts for a row — tests/all/cross_account_resource_arns.rs:289-298:
```
            assert_eq!(
                error_code(&body),
                "InvalidParameterValueException",
                "case {case:?}: expected InvalidParameterValueException, got {body}"
            );
            assert_eq!(
                body["message"].as_str().unwrap_or_default(),
                CROSS_ACCOUNT_MESSAGE,
                "case {case:?}: expected the cross-account refusal, got {body}"
            );
```
Test coverage of the two omitted readers, which pins status and code but NOT the message — tests/all/ecs_service_recommendation_projected_metrics.rs:519-526:
```
        (
            "another account's service",
            with_arn(format!(
                "arn:aws:ecs:{REGION}:210987654321:service/{CLUSTER}/{analysed}"
            )),
            400,
            "InvalidParameterValueException",
        ),
```
and the loop that consumes those rows — tests/all/ecs_service_recommendation_projected_metrics.rs:529-545 — asserts only `status` and `error_code(&response)`. The EC2 projected-metrics suite does the same for its "another account's instance" row (tests/all/ec2_recommendation_projected_metrics.rs:771-808, which asserts `status` and `error_code` only).

The crate's own statement of the rule the census is supposed to protect — src/ops/get_ecs_service_recommendations.rs:526-528:
```
/// field names an account other than the one the request is about, is refused. The
/// refusal is worded once for the whole crate ([`crate::state::CROSS_ACCOUNT_MESSAGE`]) so
/// no two readers differ.
```

## Steps to Reproduce

1. Open services/service-com-amazonaws-computeoptimizer-computeoptimizerservice/tests/all/cross_account_resource_arns.rs and read the doc on `ARN_MEMBERS` at :134-136: "Every reader of this service that takes a resource ARN, in each ARN form its member documents."
2. Enumerate the twelve rows at :136-221. Note that `GetRDSDatabaseRecommendationProjectedMetrics$resourceArn` is present (:214-220) but `GetEC2RecommendationProjectedMetrics$instanceArn` and `GetECSServiceRecommendationProjectedMetrics$serviceArn` are not.
3. Confirm both omitted operations take a resource ARN and apply the census's refusal: src/ops/get_ec2_recommendation_projected_metrics.rs:238-245 and src/ops/get_ecs_service_recommendation_projected_metrics.rs:250-257, both returning `crate::state::CROSS_ACCOUNT_MESSAGE`.
4. Confirm nothing else pins that message for either operation: the "another account's service" row at tests/all/ecs_service_recommendation_projected_metrics.rs:519-526 and the "another account's instance" row at tests/all/ec2_recommendation_projected_metrics.rs:771-789 are consumed by loops that assert only the HTTP status and `error_code`.
5. Edit either handler to answer any other sentence for that branch (or to drop the branch and answer the successful empty `recommendedOptionProjectedMetrics` list instead) and run the crate's tests: `a_resource_arn_of_another_account_is_refused_by_every_reader` still passes, because the operation is not a row of the census that claims to cover it.
