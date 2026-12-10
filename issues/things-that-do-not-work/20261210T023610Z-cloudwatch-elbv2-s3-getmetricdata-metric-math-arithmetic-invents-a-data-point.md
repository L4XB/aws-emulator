Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudwatch__elbv2__s3.metric-math-5xx-rate-derives-from-alb-target-counts
Issue-Key: cloudwatch__elbv2__s3.metric-math-5xx-rate-derives-from-alb-target-counts|run#21|AssertionError|assert sorted(got["rate"]) == both, (
Issue-Finder-Service: com.amazonaws.s3#AmazonS3
Issue-Trace-Services: com.amazonaws.cloudwatch#GraniteServiceVersion20100801 com.amazonaws.elasticloadbalancingv2#ElasticLoadBalancing_v10 com.amazonaws.s3#AmazonS3
Issue-Commit: 9338a03907f0fe19ba5078a36f05276667c8bcda

# GetMetricData metric-math arithmetic invents a data point at a timestamp only one operand series has

> _Note: this issue was identified against the code base at commit `9338a03907f0fe19ba5078a36f05276667c8bcda`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetMetricData

## Description
Cause 1 of 1: a GetMetricData MetricDataQuery that carries an `Expression` performing arithmetic on two metric series returns a result data point at timestamps where only ONE of the two operand series has a data point.

AWS: Smithy models `MetricDataQuery.Expression` as "a metric math expression to be performed on the returned data ... can use the Id of the other metrics or queries to refer to those metrics" (com-amazonaws-cloudwatch-graniteserviceversion20100801, MetricDataQuery$Expression); the model states no timestamp-alignment rule, so this is the documented metric-math rule plus recorded behavior. CloudWatch metric math matches the two operand time series up by timestamp and evaluates element-wise: a timestamp present in one operand but absent in the other yields NO data point in the result, so the result's Timestamps are exactly the intersection of the operands' Timestamps (Metric Math Syntax and Functions, https://docs.aws.amazon.com/AmazonCloudWatch/latest/monitoring/using-metric-math.html#metric-math-syntax). The call itself succeeds (HTTP 200, no error code); the divergence is in the returned MetricDataResult for the expression id.

Emulator: for `100 * m1 / m2` over AWS/ApplicationELB HTTPCode_Target_5XX_Count (dimension LoadBalancer) as m1 and RequestCount (dimensions LoadBalancer+TargetGroup) as m2, Period 60, Stat Sum, the expression's MetricDataResult carries one Timestamp MORE than the operands share: two minute-timestamps where m1 and m2 overlap in only one. The emulator is evidently substituting a value for the absent operand (treating a missing data point as zero, or carrying the present series through) instead of dropping that timestamp from the result.

Why: a client that derives a rate, ratio or difference in metric math and reads the returned Timestamps/Values pairwise gets a fabricated point for a minute that has no comparable data — here a 5XX rate for a minute in which one of the two counters was never reported. Alarms and dashboards built on `100 * m1 / m2` then show, and can fire on, a ratio the underlying metrics do not support, and client code that trusts the result's Timestamps to be the intersection mis-aligns the series it zips them with.

Fix: the GetMetricData handler's metric-math expression evaluator — the binary-arithmetic/series-alignment step must intersect the operand series' timestamps and emit no value where either operand is missing, rather than defaulting the missing operand.

Traces: check cloudwatch__elbv2__s3.metric-math-5xx-rate-derives-from-alb-target-counts.

No open issue covers this: the nearest, 20261209T095639Z-cloudwatch-lambda-cloudwatch-metric-math-lambda-expression-delivers-boolean-arguments.md, is about argument typing for the LAMBDA() data-source function, not timestamp alignment of arithmetic operands.

## Evidence
Failing check: [mismatch] cloudwatch__elbv2__s3.metric-math-5xx-rate-derives-from-alb-target-counts

Assertion (check_cloudwatch__elbv2__s3_metric_math_5xx_rate_derives_from_alb_target_counts.py line 87):
    both = sorted(set(got["m1"]) & set(got["m2"]))
    assert sorted(got["rate"]) == both

AssertionError: the expression should yield exactly the minutes both series have:
  actual (expression result timestamps):   [2026-12-10 02:07+00, 2026-12-10 02:08+00]
  expected (intersection of m1 and m2):    [2026-12-10 02:08+00]

Expected: the MetricDataResult for Id "rate" (Expression "100 * m1 / m2") carries exactly the timestamps that both operand results carry — one minute in this run.
Actual: it carries that minute PLUS a minute only one operand reported, i.e. one extra (Timestamp, Value) pair computed from a missing operand.
(The literal clock minutes above are this run's values; the requirement is the set equality Timestamps(rate) == Timestamps(m1) ∩ Timestamps(m2), for any period and any pair of operand series.)

## Steps to Reproduce
1. Create an ALB with a target group and a backend that answers 200 on two routes and 500 otherwise; send 2 requests that answer 200 and 6 that answer 500 through the load balancer so the two AWS/ApplicationELB series are populated over more than one minute (a warm-up request in an earlier minute is enough to make the series' timestamp sets differ).
2. Call cloudwatch GetMetricData with StartTime ten minutes back, EndTime now+1m and MetricDataQueries:
   - {Id: "m1", MetricStat: {Metric: AWS/ApplicationELB HTTPCode_Target_5XX_Count, Dimensions [LoadBalancer], Period 60, Stat Sum}}
   - {Id: "m2", MetricStat: {Metric: AWS/ApplicationELB RequestCount, Dimensions [LoadBalancer, TargetGroup], Period 60, Stat Sum}}
   - {Id: "rate", Expression: "100 * m1 / m2"}
3. Compare the Timestamps of the "rate" MetricDataResult with the intersection of the Timestamps of "m1" and "m2".
   AWS: they are equal. Emulator: "rate" carries additional timestamps that only one operand series reports.
