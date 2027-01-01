Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudwatch.metric-data-high-resolution-period
Issue-Shape-Id: com.amazonaws.cloudwatch#GraniteServiceVersion20100801
Issue-Key: cloudwatch.metric-data-high-resolution-period|run#12|AssertionError|assert std_datapoints == [], (
Issue-Finder-Service: com.amazonaws.cloudwatch#GraniteServiceVersion20100801
Issue-Trace-Services: com.amazonaws.cloudwatch#GraniteServiceVersion20100801
Issue-Commit: b44c53de6ead32460e663b72ffbbb927dc5a23ed

# REOPENS: a standard-resolution datum is still readable at a sub-minute Period — GetMetricStatistics ignores the datum's StorageResolution

> _Note: this issue was identified against the code base at commit `b44c53de6ead32460e663b72ffbbb927dc5a23ed`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetMetricStatistics

## Description
REOPENS 20261125T060021Z-cloudwatch-a-standard-resolution-datum-is-readable-at.md (status: fixed): its fix left the standard-resolution datum still readable at Period=1, with the identical assertion failing on the identical check. The behavior is re-reported here rather than described as a new defect. The replay marked this check neither ALREADY FILED nor OWNED (a fixed issue never owns a failure), so it survives to be filed. It is the only failure the suite lists under `### cloudwatch` that is not OWNED by an open issue.

One net-new root cause (Cause 1 of 1). Failing check: cloudwatch.metric-data-high-resolution-period.

Cause 1 of 1: the storage resolution a datum was published with has no effect on retrieval granularity — a datum stored at standard (60 s) resolution is returned for a sub-minute query period, so high-resolution and regular-resolution metrics are indistinguishable.

AWS:      Smithy: PutMetricData MetricDatum.StorageResolution — "Valid values are 1 and 60. Setting this to 1 specifies this metric as a high-resolution metric, so that CloudWatch stores the metric with sub-minute resolution down to one second. Setting this to 60 specifies this metric as a regular-resolution metric, which CloudWatch stores at 1-minute resolution. ... This field is optional, if you do not specify it the default of 60 is used." Smithy: GetMetricStatisticsInput.Period — "The granularity, in seconds, of the returned data points. For metrics with regular resolution, a period can be as short as one minute (60 seconds) and must be a multiple of 60. For high-resolution metrics that are collected at intervals of less than one minute, the period can be 1, 5, 10, 20, 30, 60, or any multiple of 60. High-resolution metrics are those metrics stored by a PutMetricData call that includes a StorageResolution of 1 second." So a datum published WITHOUT StorageResolution (or with 60) is stored at 1-minute resolution: a Period=1 query over its window answers HTTP 200 with an EMPTY Datapoints list, while the same datum is returned at its native Period=60. Only a datum published with StorageResolution=1 yields a Period=1 datapoint. Neither read is an error — there is no error code or non-2xx status anywhere in this cause; the sub-minute read of a regular-resolution metric simply has no datapoints.
Emulator: both twins behave as high resolution. In ONE PutMetricData call two datums share a namespace, a timestamp and a value — one carries StorageResolution=1, the other omits it. GetMetricStatistics at Period=1 over a ±30 s window returns a datapoint for the high-resolution metric (correct) AND one for the standard-resolution twin: `AssertionError: a standard-resolution (60s) datum must not produce a sub-minute (Period=1) datapoint the way the high-resolution twin did, got [{'Timestamp': ..., 'Sum': 42.0, 'Unit': 'Count'}]`. The expected result for that second read is `Datapoints: []`. The timestamp and the value 42.0 in that detail are the check's own inputs for one run and are NOT part of the requirement; the requirement is the empty list for any regular-resolution datum read at a sub-minute period.
Why:      a client cannot tell a high-resolution metric from a regular one, so the storage class it opted into is meaningless. Code that probes sub-minute readability to decide whether a series supports high-resolution alarms or 1-second dashboards gets a false positive on EVERY regular metric, then builds Period=1/10/30 alarms and widgets over series real AWS answers empty — which behave differently there (INSUFFICIENT_DATA, empty graphs). Conversely no client can verify that publishing with StorageResolution=1 changed anything at all.
Fix:      the metric-store/state component that ingests PutMetricData must persist each datum's effective StorageResolution (defaulting an omitted value to 60), and the GetMetricStatistics aggregation path (and GetMetricData, which shares it) must exclude regular-resolution datums from sub-minute periods, returning them only at periods that are multiples of 60, while high-resolution datums stay readable at 1, 5, 10, 20, 30, 60 and multiples of 60.
Traces:   cloudwatch.metric-data-high-resolution-period.

## Evidence
Replay of simparity-behavioral-aws-v1 against the emulator built from this checkout: 1394/1497 passed (93.1%), bootstrap_signal false. Under `### cloudwatch`: 777/780 (100%), 3 failed; two are OWNED by open issues and this one is not.

  [mismatch] cloudwatch.metric-data-high-resolution-period
    File "check_cloudwatch_metric_data_high_resolution_period.py", line 72, in run
      assert std_datapoints == [], (
    AssertionError: a standard-resolution (60s) datum must not produce a sub-minute (Period=1) datapoint the way the high-resolution twin did, got [{'Timestamp': datetime.datetime(2027, 1, 1, 4, 58, tzinfo=tzlocal()), 'Sum': 42.0, 'Unit': 'Count'}]

Request shape (one PutMetricData, one fresh namespace, one instant T):
  - MetricName=HighResMetric, Timestamp=T, Value=42.0, Unit=Count, StorageResolution=1
  - MetricName=StdResMetric,  Timestamp=T, Value=42.0, Unit=Count   (StorageResolution omitted -> defaults to 60)
Reads:
  - GetMetricStatistics(HighResMetric, StartTime=T-30s, EndTime=T+30s, Period=1, Statistics=[Sum]) -> expected 1 datapoint, Sum 42.0. Emulator: correct.
  - GetMetricStatistics(StdResMetric,  StartTime=T-30s, EndTime=T+30s, Period=1, Statistics=[Sum]) -> expected HTTP 200 with Datapoints: []. Emulator: HTTP 200 with 1 datapoint, Sum 42.0.  <-- the divergence
  - GetMetricStatistics(StdResMetric,  StartTime=T-90s, EndTime=T+90s, Period=60, Statistics=[Sum]) -> expected 1 datapoint, Sum 42.0 (must keep working).

No error code, error message or non-2xx status is involved: every call is 200. The divergence is purely that the sub-minute read of a regular-resolution metric returns a datapoint where AWS returns none. The timestamp (2027-01-01T04:58Z) and the value 42.0 are this run's inputs, not requirements.

Prior filing: 20261125T060021Z-cloudwatch-a-standard-resolution-datum-is-readable-at.md recorded the identical assertion for the identical check id and is marked fixed; its Issue-Key is cloudwatch.metric-data-high-resolution-period|run#12|AssertionError|assert std_datapoints == [], (.

## Steps to Reproduce
1. Clone the repo, boot the emulator built from that checkout, and replay simparity-behavioral-aws-v1.
2. PutMetricData into a fresh namespace with two datums at the same timestamp T and the same value: one with StorageResolution=1 (MetricName=HighResMetric), one with StorageResolution omitted (MetricName=StdResMetric).
3. GetMetricStatistics for the high-resolution metric with StartTime=T-30s, EndTime=T+30s, Period=1, Statistics=['Sum'] — one datapoint is expected and returned.
4. GetMetricStatistics for the standard-resolution metric with the identical window and Period=1. Observed: HTTP 200 with one datapoint (Sum 42.0). Expected: HTTP 200 with Datapoints empty, because a datum stored at 60 s resolution is not readable at a sub-minute period.
5. GetMetricStatistics for the standard-resolution metric with StartTime=T-90s, EndTime=T+90s, Period=60 — the datum must still be returned here.
6. Re-replay cloudwatch.metric-data-high-resolution-period to confirm the fix.
