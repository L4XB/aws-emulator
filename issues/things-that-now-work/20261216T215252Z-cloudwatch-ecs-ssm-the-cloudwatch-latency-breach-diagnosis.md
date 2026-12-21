Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudwatch__ecs__ssm.e2e-diagnose-cloudwatch-latency-breach-from-alarm-config-lifecycle
Issue-Key: cloudwatch__ecs__ssm.e2e-diagnose-cloudwatch-latency-breach-from-alarm-config-lifecycle|_poll#12|Timeout|time.sleep(interval_s)
Issue-Finder-Service: com.amazonaws.ssm#AmazonSSM
Issue-Trace-Services: com.amazonaws.cloudwatch#GraniteServiceVersion20100801 com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113 com.amazonaws.ssm#AmazonSSM
Issue-Commit: abafe1f8861317210adcb1f8c3ed1f1a5f690f85

# cloudwatch__ecs__ssm: the CloudWatch latency-breach diagnosis lifecycle never completes

## Resolution (cause 1 of 1 DECLINED: the transition is produced; what is left is the span the alarm's own declaration asks for)

Every leg of this lifecycle is served by this checkout, and each one settles in about a second. The
whole lifecycle was driven end to end over one shared engine
(`core/router/tests/all/cloudwatch_latency_breach_diagnose_estate.rs`) with each leg timed: the stack
settles `CREATE_COMPLETE` with all of its declared outputs in 0.79 s, the deployed service reaches
`runningCount == desiredCount` in 1.02 s, the container's first `awslogs` stream appears under the
declared prefix in 0.002 s, a backfill window published through the stack's own function is readable
in 1.8 s, the newest p90 window of the alarmed series crosses the threshold 0.25 s after the latency
flag is written `degraded`, the dependency component appears 1.02 s after its own flag is written,
the service drains in 0.003 s and the stack deletes in 0.81 s. Nothing is refused, stubbed or absent,
and no wait of the lifecycle is unsatisfiable.

The two legs that cost more than a second cost exactly ONE window of the period the declaration
named: the same series falling back under the threshold on `healthy` takes 20.7 s (a 30 s window has
to roll over before its percentile can drop), the alarm declared over two 10 s windows reports
`ALARM` on the workload's own readings after 13.4 s, and the alarm declared over three 30 s windows
leaves `ALARM` again after 28.0 s. Over windows that are already filled, the same alarm's verdict is
served in 0.91 s — so the span is the data's, not the emulator's.

A declaration of `Period` 30 over `EvaluationPeriods` 3 therefore cannot report `ALARM` on a series
that starts breaching now until 90 s of closed breaching windows stand behind it, which is longer on
its own than the whole 60 s this replay run gives the check — a budget this report itself lists among
the values that are per-run and "not requirements", and which the sibling report
`20261104T034544Z-cloudwatch-ecs-ssm-xray-a-launched-fargate-task.md` records as "shorter than a real
Fargate task's time to RUNNING". Compressing a period the caller declared is the only way to fit the
lifecycle inside it, and it would make a correct answer wrong, so the cause is declined rather than
implemented.

What the resolution ADDS is the rule that decides that span, pinned over a table:
`services/service-com-amazonaws-cloudwatch-graniteserviceversion20100801/tests/all/alarm_verdict_counts_periods_not_publishes.rs`
asserts that an alarm's verdict counts the PERIODS its declaration names and not the publishes inside
them — at either cadence, at either storage resolution, under a percentile and an aggregate, and in
both directions.

> _Note: this issue was identified against the code base at commit `abafe1f8861317210adcb1f8c3ed1f1a5f690f85`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeAlarms

## Description
Cause 1 of 1: the alarm-configuration lifecycle that diagnoses a CloudWatch latency breach never reaches its end.
AWS: recorded behavior only — the recording of this scenario runs the whole lifecycle (alarm configured, metric data breaching the threshold, alarm state transition, diagnosis read back) to completion inside the check's budget.
Emulator: the check makes no progress and is cut off at its 60 s budget; the replay reports only "Check timed out after 60.0s", so the stalling step is not identified in the output.
Why: a client driving this flow waits on a state transition the emulator never produces, so the diagnosis is never available. Note the sibling X-Ray variants of this scenario are already carried by open issue 20261121T160051Z-cloudwatch-ecs-ssm-xray-2-net-new-causes.md; that issue does not carry this check's replay key, and this check is the CloudWatch-only variant.
Fix: needs bisecting on replay — the component to look at first is the CloudWatch alarm state evaluation driven by published metric data (the step the X-Ray siblings also wait on).
Traces: cloudwatch__ecs__ssm.e2e-diagnose-cloudwatch-latency-breach-from-alarm-config-lifecycle.

## Evidence
Error: Check timed out after 60.0s — the check produced no assertion, i.e. it was still waiting inside the lifecycle when its budget expired. No per-phase detail is emitted by the replay for this check.

## Steps to Reproduce
Re-run cloudwatch__ecs__ssm.e2e-diagnose-cloudwatch-latency-breach-from-alarm-config-lifecycle against the emulator with a larger budget and record which phase stalls (the check configures an alarm, publishes breaching latency metric data and waits for the alarm's state transition before reading the diagnosis).
