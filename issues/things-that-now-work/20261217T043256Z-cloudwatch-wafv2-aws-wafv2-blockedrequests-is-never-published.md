Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudwatch__wafv2.web-acl-metrics-name-allows-by-the-acl-metric-name-and-blocks-by-the-rule
Issue-Key: cloudwatch__wafv2.web-acl-metrics-name-allows-by-the-acl-metric-name-and-blocks-by-the-rule|run#23|AssertionError|assert time.monotonic() < deadline, (
Issue-Finder-Service: com.amazonaws.wafv2#AWSWAF_20190729
Issue-Trace-Services: com.amazonaws.cloudwatch#GraniteServiceVersion20100801 com.amazonaws.wafv2#AWSWAF_20190729
Issue-Commit: e35d31dd1af54e4bb84b0d2c968d4d6806306a1e

# cloudwatch__wafv2: AWS/WAFV2 BlockedRequests is never published with the Rule="ALL" aggregate dimension

> _Note: this issue was identified against the code base at commit `e35d31dd1af54e4bb84b0d2c968d4d6806306a1e`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetMetricStatistics

## Description
Cause 1 of 1: the AWS/WAFV2 metric series keyed Rule="ALL" is not published, so the per-web-ACL aggregate of blocked requests does not exist.
AWS: for every web ACL with CloudWatchMetricsEnabled, WAF publishes AWS/WAFV2 counters under the dimension triple (WebACL, Rule, Region). Besides the per-rule series (Rule = the rule's MetricName) and the default-action series (Rule = "Default_Action"), WAF publishes an aggregate series keyed Rule = "ALL" that counts every request the web ACL acted on, so the Sum of BlockedRequests with Rule="ALL" equals the number of blocks the ACL performed (here, the same count as the terminating rule's own series). The WebACL dimension carries the web ACL's NAME, not its VisibilityConfig MetricName — which the emulator already gets right. Recorded behavior only for the dimension value itself; docs: waf-metrics.
Emulator: BlockedRequests with Dimensions [(WebACL, <acl name>), (Rule, 'ALL'), (Region, <region>)] returns no datapoints at all — GetMetricStatistics reports an empty Datapoints list indefinitely, while the sibling series for the same traffic are correct (blocked_by_rule 3.0 and allowed_by_acl_metric 2.0 both settle at the expected sums).
Why: Rule="ALL" is the series every WAF dashboard, alarm and runbook keys its web-ACL-level block rate on, because it does not have to enumerate rule names. A client alarming on it sees a permanent INSUFFICIENT_DATA and never learns that the ACL is blocking traffic.
Fix: the wafv2 data-plane metric emission — publish the (WebACL, Rule=ALL, Region) aggregate series alongside the per-rule and Default_Action series when a rule action settles a request.
Traces: cloudwatch__wafv2.web-acl-metrics-name-allows-by-the-acl-metric-name-and-blocks-by-the-rule.

## Evidence
check cloudwatch__wafv2.web-acl-metrics-name-allows-by-the-acl-metric-name-and-blocks-by-the-rule, verdict [mismatch]:
  AssertionError: AWS/WAFV2 never reached {'blocked_by_rule': 3.0, 'allowed_by_acl_metric': 2.0, 'blocked_rule_all': 3.0, 'allowed_default_action': None, 'allowed_under_metric_as_webacl': None} for 3 block(s) and 2 allow(s); last read {'blocked_by_rule': 3.0, 'allowed_by_acl_metric': 2.0, 'blocked_rule_all': None, 'allowed_default_action': None, 'allowed_under_metric_as_webacl': None}
Expected: GetMetricStatistics(Namespace='AWS/WAFV2', MetricName='BlockedRequests', Dimensions=[WebACL=<acl name>, Rule='ALL', Region=<region>], Statistics=['Sum']) sums to the number of blocked requests (3 here; the count is the traffic the run sent, not a constant).
Actual: that series has no datapoints (None), while the per-rule BlockedRequests and the AllowedRequests series keyed on the ACL's metric name are both correct.

## Steps to Reproduce
1. Create a REGIONAL web ACL with CloudWatchMetricsEnabled=true, a Block rule with its own MetricName, and Allow as the default action; associate it with an API Gateway stage.
2. Send N requests the rule blocks and M it allows.
3. GetMetricStatistics in AWS/WAFV2 for BlockedRequests with Dimensions [WebACL=<acl name>, Rule='ALL', Region=<region>], Period 60, Statistics ['Sum'] over the run window.
4. No datapoints are ever returned, although the same call with Rule=<the rule's MetricName> sums to N.
5. Or replay check cloudwatch__wafv2.web-acl-metrics-name-allows-by-the-acl-metric-name-and-blocks-by-the-rule.
