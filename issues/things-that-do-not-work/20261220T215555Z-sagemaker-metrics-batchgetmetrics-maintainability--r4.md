Issue-Severity: LOW
Issue-Gap-Class: maintainability
Issue-Finder-Service: com.amazonaws.sagemakermetrics#SageMakerMetricsService
Issue-Commit: f35c25bdca6e48b77357c891f1e59d2ac248aa67

# The "does this modelled @pattern admit this value" rule is implemented twice in this crate — once through service-common, once hand-rolled in batch_get_metrics

_Filed: 2026-12-20T21:55:55Z_
_Operation: BatchGetMetrics | Class: maintainability_

> _Note: this issue was identified against the code base at commit `f35c25bdca6e48b77357c891f1e59d2ac248aa67`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

Both of this service's handlers hold a request value to a modelled `@pattern` that `skip_validation` took off the request boundary, and each asks that one question its own way.

`BatchPutMetrics` asks it through the workspace helper and says so in the function's own doc: `admitted_by` calls `service_common::unapplied_patterns::modelled_pattern_admits`, which its comment calls "the workspace's one statement of that question".

`BatchGetMetrics` re-implements the same rule locally: a private `LazyLock<regex::Regex>` compiled from `SAGEMAKER_RESOURCE_ARN_PATTERN` plus `is_match`, with its own comment restating the same semantics ("A Smithy `@pattern` is a PARTIAL match ... which is what `Regex::is_match` performs"). The shared module this crate already calls states the opposite expectation in its own header: "Nothing new should inline the rule again — call this module."

The two copies answer identically today — `modelled_pattern_admits` delegates to `reading(pattern).boundary`, which is exactly `::regex::Regex::new(pattern)`, and calls `is_match` on it — so replacing `SAGEMAKER_RESOURCE_ARN.is_match(resource_arn)` with `modelled_pattern_admits(SAGEMAKER_RESOURCE_ARN_PATTERN, resource_arn)` changes no status, no code, no sentence and no test. What the duplicate buys is drift: the shared helper is where this tree states how a `@pattern` is evaluated (which engine, what happens to an expression no engine compiles, the backtrack budget), and the local copy follows none of that — an expression this crate's local `regex::Regex::new(...)` cannot compile would `expect`-panic at first use where the shared reading leaves it satisfied. The local copy is also the crate's only use of its direct `regex` dependency (`Cargo.toml:14`), so collapsing it removes a dependency this crate does not otherwise need.

## Evidence

COPY 1 — the shared statement, called "the workspace's one statement of that question": services/service-com-amazonaws-sagemakermetrics-sagemakermetricsservice/src/ops/batch_put_metrics.rs:221-229:
```
/// Both halves are read the way the framework's own constraint walk reads them, so a value
/// this admits is one that walk would have admitted while the traits were on the member: a
/// `@length` over a string counts CHARACTERS, and a `@pattern` is a FIND over the value,
/// judged by the workspace's one statement of that question
/// (`service_common::unapplied_patterns::modelled_pattern_admits`).
fn admitted_by(value: &str, max_length: usize, pattern: &'static str) -> bool {
    value.chars().count() <= max_length
        && ::service_common::unapplied_patterns::modelled_pattern_admits(pattern, value)
}
```

COPY 2 — the same rule hand-rolled in the sibling handler: services/service-com-amazonaws-sagemakermetrics-sagemakermetricsservice/src/ops/batch_get_metrics.rs:137-145:
```
/// [`SAGEMAKER_RESOURCE_ARN_PATTERN`], compiled once for the life of the process.
///
/// A Smithy `@pattern` is a PARTIAL match — the expression anchors itself where it means to
/// — which is what `Regex::is_match` performs, so this judges a reference exactly as the
/// framework's own constraint walk judged it while the trait was on the member.
static SAGEMAKER_RESOURCE_ARN: LazyLock<regex::Regex> = LazyLock::new(|| {
    regex::Regex::new(SAGEMAKER_RESOURCE_ARN_PATTERN)
        .expect("the modelled SageMakerResourceArn pattern is a valid expression")
});
```
and its only call site, batch_get_metrics.rs:460-463:
```
fn names_a_sagemaker_resource(resource_arn: &str) -> bool {
    crate::service::member_text::states_no_value(resource_arn)
        || SAGEMAKER_RESOURCE_ARN.is_match(resource_arn)
}
```

WHY THE TWO ANSWER IDENTICALLY (so the collapse changes no response) — services/common/src/unapplied_patterns.rs:444-449:
```
pub fn modelled_pattern_admits(pattern: &'static str, value: &str) -> bool {
    match &reading(pattern).boundary {
        Some(compiled) => compiled.is_match(value),
        None => satisfies(pattern, value) != Some(false),
    }
}
```
with `boundary` built at services/common/src/unapplied_patterns.rs:562 as `boundary: ::regex::Regex::new(pattern).ok().map(Arc::new)` — the same crate, the same compile and the same `is_match` the local static performs, and `^arn:aws[a-z\-]*:sagemaker:[a-z0-9\-]*:[0-9]{12}:[a-z\-].*/` carries no look-around, so the `regex` crate compiles it and the `Some` arm is the one taken.

THE SHARED MODULE ASKS NOT TO BE RE-INLINED — services/common/src/unapplied_patterns.rs:44-45: "Nothing new should inline the rule again — call this module."

DEPENDENCY THE LOCAL COPY EXISTS FOR — services/service-com-amazonaws-sagemakermetrics-sagemakermetricsservice/Cargo.toml:14: `regex = "1.12"`; `grep -rn 'regex' src/` reports hits only at batch_get_metrics.rs:142-143 (the static above).

TEST COVERAGE THAT MUST STAY UNCHANGED: tests/all/resource_arn_refusal.rs pins the wire outcome of this check through the PATTERN CONSTANT rather than the static — `malformed_arns()` (lines 214-248: `not-an-arn-at-all`, `no-resource-separator`, `another-services-arn`, `account-not-twelve-digits`, `resource-type-not-lowercase`, `uppercase-arn-scheme`, `no-resource-type`, `partition-separator-missing`, `long-but-not-an-arn`) and `well_formed_arns()` (lines 252+), asserted by `assert_refused_as_invalid_arn` (lines 161-207), which imports `SAGEMAKER_RESOURCE_ARN_PATTERN` only to assert the sentence does not quote it (line 199). The put-side copy is pinned by tests/all/metric_name_as_sent.rs and tests/all/modelled_input_constraints.rs.

## Steps to Reproduce

1. Read services/service-com-amazonaws-sagemakermetrics-sagemakermetricsservice/src/ops/batch_put_metrics.rs:221-229 — the crate asks whether a modelled `@pattern` admits a value through `service_common::unapplied_patterns::modelled_pattern_admits`, documented there as "the workspace's one statement of that question".
2. Read src/ops/batch_get_metrics.rs:137-145 and 460-463 — the sibling handler asks the same question with its own `LazyLock<regex::Regex>` + `is_match`, restating the same `@pattern`-is-a-find rationale.
3. Read services/common/src/unapplied_patterns.rs:444-449 and :562 — `modelled_pattern_admits` compiles with `::regex::Regex::new(pattern)` and calls `is_match`, i.e. precisely the local copy, so the two cannot disagree for `SAGEMAKER_RESOURCE_ARN_PATTERN`.
4. Read services/common/src/unapplied_patterns.rs:44-45 — "Nothing new should inline the rule again — call this module."
5. Replace `SAGEMAKER_RESOURCE_ARN.is_match(resource_arn)` with `::service_common::unapplied_patterns::modelled_pattern_admits(SAGEMAKER_RESOURCE_ARN_PATTERN, resource_arn)`, delete the static and the `regex` dependency, and run `cargo test -p service-com-amazonaws-sagemakermetrics-sagemakermetricsservice` — tests/all/resource_arn_refusal.rs and every other suite pass unchanged.
