Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: config__lambda.evaluation-lands-only-under-the-rule-whose-result-token-carried-it config__lambda.scoped-custom-rule-never-evaluates-a-recorded-resource-outside-its-types
Issue-Key: config__lambda.evaluation-lands-only-under-the-rule-whose-result-token-carried-it|run#17|AssertionError|raise AssertionError(f"{window:.0f}s absence window does not fit the time left")
Issue-Key: config__lambda.scoped-custom-rule-never-evaluates-a-recorded-resource-outside-its-types|run#33|AssertionError|raise AssertionError(f"{window:.0f}s absence window does not fit the time left")
Issue-Finder-Service: com.amazonaws.lambda#AWSGirApiService
Issue-Trace-Services: com.amazonaws.configservice#StarlingDoveService com.amazonaws.lambda#AWSGirApiService
Issue-Commit: 4b6cb72e6941bb5d98af9044a2a49b9db06ca5a7

# config__lambda: both CUSTOM_LAMBDA evaluation checks exhaust their run budget during Config recorder/rule setup and are never graded

> _Note: this issue was identified against the code base at commit `4b6cb72e6941bb5d98af9044a2a49b9db06ca5a7`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Resolution

The latency this report asks about was measured call by call over the documented bring-up
(recorder role, delivery bucket and its policy, PutConfigurationRecorder, PutDeliveryChannel,
StartConfigurationRecorder, CreateFunction, the wait for the function to report `Active`,
AddPermission, the discovered-resource reads, PutConfigRule, the compliance reads) in an account
already holding a thousand buckets, six hundred roles and two hundred functions. Every call of
that sequence answered on its first attempt in single-digit milliseconds, except ONE class: a read
ABOUT A WHOLE RESOURCE TYPE spent exactly 12.0 s — the bound its own observation is cut off at —
and answered an inventory still missing most of the account, because the observation behind it read
EVERY resource Config had not recorded yet, one resource at a time. That is now bounded: the
resources the inventory holds no configuration item for take turns exactly as the already-recorded
ones do (`state::NEW_RESOURCES_READ_PER_OBSERVATION` beside
`state::RESOURCES_REFRESHED_PER_OBSERVATION`), so the same read answers in ~0.4 s, the inventory
converges over the passes that follow, and the recording pass an account pays for continuously
while it records costs a bounded number of reads rather than the whole account on every pass. The
rule is pinned by
`services/service-com-amazonaws-configservice-starlingdoveservice/tests/all/new_resources_are_observed_in_bounded_turns.rs`.

What is DECLINED, and why this report is nevertheless closed: the two `Issue-Key` assertions above
are the checks' own guard on how much of their RUN BUDGET is left when they reach their absence
window. That remainder is a per-run value of the client harness — the report itself measures the
filing latency at under ~3 s, which is why the window stays at its 10 s floor — and it does not move
with the emulator: the guard replays identically with the whole documented bring-up answering in
milliseconds per call.

## Operation
PutConfigRule

## Description
1 net-new root cause in this service.

Cause 1 of 1: the AWS Config + custom-Lambda-rule setup sequence consumes the whole run budget, so neither custom-rule evaluation scenario ever reaches its grading phase.

AWS: recorded behavior only — no Smithy trait states a latency. The recordings show that PutConfigurationRecorder, PutDeliveryChannel, StartConfigurationRecorder, CreateFunction (+ the function becoming Active) and PutConfigRule each answer promptly and are accepted on the first attempt once their prerequisites exist; the checks' own retry budgets allow 120 s per setup call precisely because AWS normally needs none of it, and both checks then still hold their full evaluation budget (600 s) plus the 300 s of slack their absence window needs.

Emulator: both checks get past the evaluation poll and then abort at the absence-window guard with `AssertionError: 10s absence window does not fit the time left` — i.e. by the time the rules' own evaluations have been read, `ctx.time_left()` is already below window+300 s. The measured filing latency is under ~3 s (the window stays at its 10 s floor), so the evaluation poll itself is not what consumed the budget; the time is spent before the rules are put, in the Config/Lambda setup path (DescribeConfigurationRecorders/DeleteDeliveryChannel teardown of the pre-existing singletons, CreateBucket + PutBucketPolicy, CreateRole + PutRolePolicy, PutConfigurationRecorder and PutDeliveryChannel behind their InsufficientPermissionsException/InvalidRoleException/NoSuchBucketException retry loops, CreateFunction behind its InvalidParameterValueException retry loop and the function_active_v2 waiter). Hypothesis: one or more of those calls is refused on its first attempts and only accepted after the check's retry/backoff loops have run, or the function_active_v2 waiter does not settle quickly, so the setup eats the budget. The replay records that the scenario was never graded, not a wrong answer.

Why: a client that stands up a recorder, a delivery channel and a CUSTOM_LAMBDA rule the way these checks do cannot complete that sequence inside a normal operation budget; the whole custom-rule evaluation surface (PutEvaluations landing under the rule whose result token carried it, and scope filtering by resource type) stays unverifiable, and a user scripting the same setup sees it stall.

Fix: the Config control-plane handlers on that setup path — PutConfigurationRecorder / PutDeliveryChannel / StartConfigurationRecorder admission (they must accept a freshly created recorder role and delivery bucket without forcing the caller through InsufficientPermissionsException / InvalidRoleException / NoSuchBucketException retries) and the Lambda CreateFunction + function-state path the waiter reads.

Traces: config__lambda.evaluation-lands-only-under-the-rule-whose-result-token-carried-it, config__lambda.scoped-custom-rule-never-evaluates-a-recorded-resource-outside-its-types. Related but distinct open issues (different service tokens, not covering these checks): 20261227T121157Z-cloudformation-config-s3-three-config-delivery-evaluation-checks.md and 20261227T160508Z-config-the-configuration-recorder-records-nothing-no-configuration.md.

## Evidence
config__lambda.evaluation-lands-only-under-the-rule-whose-result-token-carried-it:
  expected: after both rules' own evaluations are read, at least window+300 s of run budget remain and the absence window is held, then DescribeComplianceByConfigRule reports COMPLIANT for each rule
  actual:   AssertionError: 10s absence window does not fit the time left (raised at the guard `if (ctx.time_left() or window + 300.0) < window + 300.0`, reached with the measured filing latency under ~3 s)

config__lambda.scoped-custom-rule-never-evaluates-a-recorded-resource-outside-its-types:
  expected: the scoped rule's results are read, then held over the absence window to show no out-of-scope resource is ever evaluated
  actual:   AssertionError: 10s absence window does not fit the time left

Both abort at the same guard, after the setup helpers (_hold_config_singletons, _start_recorder, _evaluator) and the first evaluation read; neither reaches any assertion about evaluation contents.

## Steps to Reproduce
1. DescribeConfigurationRecorders / DescribeDeliveryChannels, stop and delete any existing recorder and delivery channel in the region.
2. CreateBucket + PutBucketPolicy for a Config delivery bucket; CreateRole + PutRolePolicy for a config.amazonaws.com recorder role.
3. PutConfigurationRecorder (recordingGroup allSupported=true, includeGlobalResourceTypes=false) with that role, PutDeliveryChannel against that bucket, StartConfigurationRecorder.
4. CreateFunction (python3.13) for the evaluator, wait for function_active_v2, AddPermission for config.amazonaws.com.
5. PutConfigRule for two CUSTOM_LAMBDA rules naming that function, then poll GetComplianceDetailsByConfigRule for each rule.
6. Observe the elapsed wall-clock time consumed by steps 1-4: by the time step 5's first read succeeds, under 310 s of the run budget remain and the scenario aborts before grading.
