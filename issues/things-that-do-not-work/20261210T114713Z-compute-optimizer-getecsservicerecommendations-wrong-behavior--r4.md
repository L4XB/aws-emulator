Issue-Severity: MEDIUM
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.computeoptimizer#ComputeOptimizerService
Issue-Commit: ac72d129d45d82eb3d614d891b48a2bcf22d1d2a

# An untagged Amazon ECS service reports `tags: []`, bypassing the crate's one tag projection every other surface reports through

_Filed: 2026-12-10T11:47:13Z_
_Operation: GetECSServiceRecommendations | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `ac72d129d45d82eb3d614d891b48a2bcf22d1d2a`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`crate::state::modelled_tags` is the crate's single projection of a resource's tags onto the modelled `Tags` list, and its own doc states that EVERY record of this service reports its tags through it, so that no two readers can word an empty tag set differently: it answers `None` — an ABSENT `tags` member — for a resource that carries no tag.

The Amazon ECS service recommendation builder is the one surface that does not go through it. `ecs_service_recommendation` sets `tags: Some(config.tags.clone())` unconditionally, and `config.tags` is a `Vec<Tag>` built straight from the ECS inventory's own tag list (empty for an untagged service). So an ECS service that carries no tags is answered with `"tags": []` by `GetECSServiceRecommendations`, while an untagged EC2 instance, Amazon EBS volume, Lambda function version, Aurora/RDS database and idle resource all OMIT the member.

That makes the one empty-tag-set wording the helper exists to guarantee differ between this reader and every sibling reader of the same crate, and it is the opposite of the convention the crate's own tests state in words ("reported where it carries any, absent where it does not"). A client that reads `tags` to tell "this resource has no tags" from "tags not reported" gets a different answer per resource type.

## Evidence

The rule, stated once and claimed for every record of this service — `src/state.rs:1934`:

```
/// A resource's tags as the modelled `Tags` list, or `None` where it carries none. Every
/// record of this service reports its tags through this one projection, so no two readers can
/// word an empty tag set differently.
pub fn modelled_tags(tags: &[(String, String)]) -> Option<Vec<Tag>> {
    (!tags.is_empty()).then(|| {
```

The ECS builder, which bypasses it — `src/state/ecs_recommendations.rs:560`:

```
        tags: Some(config.tags.clone()),
```

`config.tags` is the service's own (possibly empty) tag list — `src/state/ecs_analysis.rs:165` `pub tags: Vec<Tag>,` and `src/state/ecs_analysis.rs:218`:

```
        tags: record
            .tags
            .iter()
            .map(|tag| Tag {
                key: tag.key.clone(),
                value: tag.value.clone(),
            })
            .collect(),
```

The siblings that DO omit the member when the set is empty:

* `src/state/volumes.rs:193` — `pub fn tag_list(&self) -> Option<Vec<Tag>> { modelled_tags(&self.tags) }`
* `src/state/instances.rs:296` — `pub fn tag_list(&self) -> Option<Vec<Tag>> { modelled_tags(&self.tags) }` (used at `src/ops/get_ec2_instance_recommendations.rs:636` `tags: instance.tag_list(),`)
* `src/state/idle.rs:197` — `tags: modelled_tags(&self.tags),`
* `src/state/licenses.rs:383` — `tags: self.tag_list(),`
* `src/state/functions.rs:684` — `tags: (!self.tags.is_empty()).then(|| {`
* `src/state.rs:3525` — `tags: (!detail.tags.is_empty()).then_some(detail.tags),`

The convention the crate's own tests state in words — `tests/all/lambda_function_recommendations.rs:870`:

```
    // Tags are the function's own: reported where it carries any, absent where it does not.
...
    assert!(
        optimized["tags"].is_null(),
        "case {ALREADY_RIGHT_SIZED:?}: a function carrying no tag reports none, got {optimized}"
    );
```

and `tests/all/ec2_instance_recommendations.rs:510`:

```
        assert_eq!(
            recommendation["tags"],
            if tags.is_empty() {
                Value::Null
            } else {
                Value::from(tags)
            },
```

No ECS test covers an untagged service: `tests/all/ecs_service_recommendations.rs:353` only asserts the tagged case (`json!([{ "key": "env", "value": "test" }])`), so nothing pins the `[]` this handler emits.

## Steps to Reproduce

1. Opt the account in with `UpdateEnrollmentStatus` (`status: Active`) and let the analysis become due, as `tests/all/ecs_service_recommendations.rs` does.
2. Register an Amazon ECS Fargate service plus task definition in the ECS inventory with NO tags on the service record (every existing ECS fixture tags it `env=test`), and publish the CPU/Memory series the analysis reads.
3. Call `GetECSServiceRecommendations` and read the one entry of `ecsServiceRecommendations`.
4. Observe `"tags": []`.
5. Do the same for an untagged EC2 instance (`GetEC2InstanceRecommendations`) or an untagged Lambda function version (`GetLambdaFunctionRecommendations`): the `tags` member is absent, which is what `crate::state::modelled_tags` claims every record of the service does.
