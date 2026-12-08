Issue-Severity: LOW
Issue-Gap-Class: maintainability
Issue-Commit: c161a4b8df3efec2e54bfb22381dd5d126d70008

# The job-category catalog is restated eight times in this crate's test suite, and the copies disagree about the enum they both cite (two values vs seven)

_Filed: 2026-12-08T03:25:34Z_
_Operation: Sample | Class: maintainability_

> _Note: this issue was identified against the code base at commit `c161a4b8df3efec2e54bfb22381dd5d126d70008`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

The rule "which job categories a `JobArn` this endpoint answers for may carry" is applied in production by ONE shared catalog: `src/service/job_arn_scope.rs` asks `service_common::agentic_rft_jobs::is_job_category`, whose `JOB_CATEGORIES` holds seven values. The crate's test suite restates that catalog by hand EIGHT times — once per suite — instead of once in the shared harness that exists for exactly this kind of shared setup, and the copies have drifted into two contradictory contents while citing the SAME source:

* `tests/all/job_arn_is_the_callers_job.rs:62` declares a seven-value copy and its doc says the cited `JobCategory` enum has "these seven values"; its test `a_job_arn_this_endpoint_answers_for_reaches_the_job_resolution` drives all seven and asserts each is accepted by the scope rule.
* Seven other suites (`rollout_operations_resolve_the_job.rs:52`, `reward_resolution_precedes_its_own_checks.rs:53`, `job_resolution.rs:50`, `job_resolution_is_documented_once.rs:52`, `rollout_resolution_is_one_path.rs:52`, `job_identity_keys_the_trajectory.rs:149`, `served_turn_reports_the_job.rs:43`) declare a two-value copy whose doc cites the identical `smithy_query(query="shape",shape="JobCategory", model_path=".../com-amazonaws-sagemaker-sagemaker.json")` source and states it is "— exactly `AgentRFT` and `AgentRFTEvaluation`".

Both statements are about one enum, so one of them is wrong; the seven-value one matches both the cited model and the catalog the handler path actually consults. The consequence of the false copy is visible in the suite that drives the rule: `every_operation_refuses_a_job_arn_naming_an_unknown_job_category` (rollout_operations_resolve_the_job.rs:265-283) introduces its rows as spanning "each modelled value" but covers only two of the seven categories the service recognises, because its own constant claims there are only two.

No behaviour or response changes: stating the catalog ONCE (the suite already shares `tests/all/harness.rs`, documented as "The ONE test harness every suite of this crate shares" and the owner of "how a job comes to EXIST for a test of this crate") leaves every assertion and every served answer exactly as it is, and makes a future change to the control plane's `JobCategory` enum reach one place instead of eight.

## Evidence

The rule the production code applies, `services/service-com-amazonaws-sagemakerjobruntime-agenticrftruntimeservice/src/service/job_arn_scope.rs:105-109`:
```
fn unrecognized_category(job_arn: &str) -> Option<String> {
    let category = ::service_common::agentic_rft_jobs::job_category_of_arn(job_arn)?;
    (!::service_common::agentic_rft_jobs::is_job_category(category))
        .then(|| unrecognized_job_category_message(category, job_arn))
}
```
and the catalog it asks, `services/common/src/agentic_rft_jobs.rs:67-75`:
```
pub const JOB_CATEGORIES: [&str; 7] = [
    "AgentRFT",
    "SyntheticDataGeneration",
    "DataQualityEvaluation",
    "AgentRFTEvaluation",
    "GenAIEvaluation",
    "GapAnalysis",
    "DataTransformation",
];
```

Copy 1 of the catalog in this crate — seven values, `tests/all/job_arn_is_the_callers_job.rs:55-70`:
```
/// The categories the SageMaker control plane creates a job under, which are the only
/// categories a job ARN this endpoint answers for can carry.
///
/// Catalog source: `smithy_query(query="shape",shape="JobCategory",
/// model_path="services/service-com-amazonaws-sagemaker-sagemaker/smithy-model/com-amazonaws-sagemaker-sagemaker.json")`
/// — the control plane's own `JobCategory` enum, these seven values, written out here so
/// the expectation does not come from the code under test.
const JOB_CATEGORIES: [&str; 7] = [
    "AgentRFT",
    ...
];
```

Copy 2 of the SAME catalog, same cited source, two values, `tests/all/rollout_operations_resolve_the_job.rs:47-52` (identical text at `reward_resolution_precedes_its_own_checks.rs:48-53`, `job_resolution.rs:45-50`, `job_resolution_is_documented_once.rs:47-52`, `rollout_resolution_is_one_path.rs:47-52`, `job_identity_keys_the_trajectory.rs:144-149`, `served_turn_reports_the_job.rs:38-43`):
```
/// The `JobCategory` values the SageMaker control plane creates a job under.
///
/// Catalog source: `smithy_query(query="shape",shape="JobCategory",
/// model_path="services/service-com-amazonaws-sagemaker-sagemaker/smithy-model/com-amazonaws-sagemaker-sagemaker.json")`
/// — exactly `AgentRFT` and `AgentRFTEvaluation`.
const JOB_CATEGORIES: [&str; 2] = ["AgentRFT", "AgentRFTEvaluation"];
```

The cited source itself, read through `smithy_query(query="shape", shape="JobCategory", model_path="services/service-com-amazonaws-sagemaker-sagemaker/smithy-model/com-amazonaws-sagemaker-sagemaker.json")`: `"values": ["AgentRFT", "SyntheticDataGeneration", "DataQualityEvaluation", "AgentRFTEvaluation", "GenAIEvaluation", "GapAnalysis", "DataTransformation"]` — seven, so the "exactly ... and ..." claim is false of the source it names.

Where the false copy shrinks the coverage of the rule, `tests/all/rollout_operations_resolve_the_job.rs:265-274`:
```
/// Rows differ along the category segment: each modelled value, a value outside the
/// vocabulary, one differing only in case, and ones using the `_` and `-` characters the
/// `@pattern` admits there.
#[tokio::test]
async fn every_operation_refuses_a_job_arn_naming_an_unknown_job_category() {
    // (case, the category the ARN spells, whether the category is one jobs are created
    // under)
    let rows: [(&str, &str, bool); 6] = [
        ("the training category", JOB_CATEGORIES[0], true),
        ("the evaluation category", JOB_CATEGORIES[1], true),
```

The module that already exists to hold such a statement once, `tests/all/harness.rs:3-19`:
```
//! The ONE test harness every suite of this crate shares.
...
//! * how a job comes to EXIST for a test of this crate — this service's model binds no
//!   operation that creates, lists or deletes a job, so the shared job directory the
//!   SageMaker control plane writes is the only place an ARN can be resolved
```

Test coverage of the rule (unchanged by de-duplicating the catalog): `tests/all/job_arn_is_the_callers_job.rs::a_job_arn_this_endpoint_answers_for_reaches_the_job_resolution` (all seven categories accepted, lines 518-526) and `tests/all/rollout_operations_resolve_the_job.rs::every_operation_refuses_a_job_arn_naming_an_unknown_job_category` (lines 268-322, the refusal sentence for a category outside the catalog). A precedent for this crate's "state it once" rule is the fixed issue 20261027T164652Z-sagemakerjobruntime-sample-maintainability--r2, which is why `tests/all/harness.rs` exists at all.

## Steps to Reproduce

1. Read services/service-com-amazonaws-sagemakerjobruntime-agenticrftruntimeservice/tests/all/job_arn_is_the_callers_job.rs:55-70 — the job-category catalog, cited from the SageMaker control plane's `JobCategory` enum, is written out as "these seven values".
2. Read services/service-com-amazonaws-sagemakerjobruntime-agenticrftruntimeservice/tests/all/rollout_operations_resolve_the_job.rs:47-52 — the same catalog, citing the same `smithy_query` source, is written out as "exactly `AgentRFT` and `AgentRFTEvaluation`"; the identical two-value copy appears in six further suites (reward_resolution_precedes_its_own_checks.rs:53, job_resolution.rs:50, job_resolution_is_documented_once.rs:52, rollout_resolution_is_one_path.rs:52, job_identity_keys_the_trajectory.rs:149, served_turn_reports_the_job.rs:43).
3. Resolve the cited source: smithy_query(query="shape", shape="JobCategory", model_path="services/service-com-amazonaws-sagemaker-sagemaker/smithy-model/com-amazonaws-sagemaker-sagemaker.json") returns seven values, and services/common/src/agentic_rft_jobs.rs:67-75 — the catalog src/service/job_arn_scope.rs:105-109 actually asks — holds the same seven.
4. Observe that the two in-crate statements of one rule disagree, that no single statement of it exists in the shared tests/all/harness.rs, and that rollout_operations_resolve_the_job.rs:265-274 therefore calls two categories "each modelled value" while the service accepts seven.
