Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudtrail.data-category-insights-rejected-on-trail-without-data-events cloudtrail.data-event-insights-rejected-until-the-trail-logs-data-events cloudtrail.data-insights-on-trail-without-data-events-rejected cloudtrail.event-selectors-data-resources-over-250-rejected cloudtrail.list-insights-metric-data-empty-time-window-rejected cloudtrail.list-insights-metric-data-minute-period-beyond-fifteen-days-rejected cloudtrail.list-insights-metric-data-next-token-replayed-with-another-event-name-rejected cloudtrail.removing-data-events-under-data-insights-rejected cloudtrail.tag-requests-repeating-a-key-or-empty-rejected-atomically cloudtrail.trail-event-aggregation-survives-selector-changes-but-not-trail-recreation cloudtrail.get-insight-selectors-outside-home-region-rejected-by-name-and-arn cloudtrail.stop-logging-outside-home-region-rejected
Issue-Shape-Id: com.amazonaws.cloudtrail#CloudTrail_20131101
Issue-Key: cloudtrail.data-category-insights-rejected-on-trail-without-data-events|_refusal#10|AssertionError|raise AssertionError(f"the request was accepted, expected a refusal: {answer!r}")
Issue-Key: cloudtrail.data-event-insights-rejected-until-the-trail-logs-data-events|_refusal#13|AssertionError|raise AssertionError(f"the call was expected to be refused but returned {result!r}")
Issue-Key: cloudtrail.data-insights-on-trail-without-data-events-rejected|_refused#13|AssertionError|raise AssertionError(f"expected the call to be refused, but it succeeded: {result!r}")
Issue-Key: cloudtrail.event-selectors-data-resources-over-250-rejected|_refusal#10|AssertionError|raise AssertionError(f"the request was expected to be refused, but it succeeded: {result!r}")
Issue-Key: cloudtrail.list-insights-metric-data-empty-time-window-rejected|_refused#8|AssertionError|raise AssertionError(f"a window whose StartTime equals its EndTime was served: {answer!r}")
Issue-Key: cloudtrail.list-insights-metric-data-minute-period-beyond-fifteen-days-rejected|_refused#8|AssertionError|raise AssertionError(f"one-minute datapoints older than 15 days were served: {answer!r}")
Issue-Key: cloudtrail.list-insights-metric-data-next-token-replayed-with-another-event-name-rejected|_refused#11|AssertionError|raise AssertionError(f"a cursor carried to another EventName was accepted: {answer!r}")
Issue-Key: cloudtrail.removing-data-events-under-data-insights-rejected|_refusal#15|AssertionError|raise AssertionError(f"the request was accepted, expected a refusal: {answer!r}")
Issue-Key: cloudtrail.tag-requests-repeating-a-key-or-empty-rejected-atomically|_refused#12|AssertionError|raise AssertionError(f"the tag request was accepted and returned {result!r}")
Issue-Key: cloudtrail.trail-event-aggregation-survives-selector-changes-but-not-trail-recreation|run#11|AssertionError|assert put["AggregationConfigurations"] == stored, (
Issue-Key: cloudtrail.get-insight-selectors-outside-home-region-rejected-by-name-and-arn|_refusal#14|AssertionError|raise AssertionError(f"expected the call to be refused, but it returned {result!r}")
Issue-Key: cloudtrail.stop-logging-outside-home-region-rejected|run#22|AssertionError|assert refusal == expected, f"StopLogging from {away} answered {refusal!r}; expected {expected!r}"
Issue-Finder-Service: com.amazonaws.cloudtrail#CloudTrail_20131101
Issue-Trace-Services: com.amazonaws.cloudtrail#CloudTrail_20131101
Issue-Commit: db62a63a29ba7078a650bae01b9dc7103edd4af0

# CloudTrail accepts seven classes of request AWS refuses (insight selectors, selector limits, metric-data windows, tags, aggregation templates, cross-Region trail reads)

> _Note: this issue was identified against the code base at commit `db62a63a29ba7078a650bae01b9dc7103edd4af0`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
PutInsightSelectors

## Description
Seven net-new root causes, all of the same kind: a request AWS refuses is served with 200. Each must be closed before submitting.

Cause 1 of 7: PutInsightSelectors accepts Data-category insight selectors on a trail that logs no data events.
AWS: Insights for data events require the trail to log data events; otherwise the call is refused with InvalidParameterException (Smithy: PutInsightSelectors errors include InvalidParameterException, client, HTTP 400) and the message "Insights for data events can only be enabled for trails that log data events." — entirely fixed text. The same holds whether the request names ApiCallRateInsight, ApiErrorRateInsight or both with EventCategories ['Data'].
Emulator: 200 with the selectors echoed back (TrailARN + InsightSelectors), and the insight is stored.
Why: a client believes data Insights is active on a trail that can never produce it.
Fix: PutInsightSelectors' validation — reject Data-category insight selectors unless the trail's event selectors log data events.
Traces: cloudtrail.data-category-insights-rejected-on-trail-without-data-events, cloudtrail.data-event-insights-rejected-until-the-trail-logs-data-events, cloudtrail.data-insights-on-trail-without-data-events-rejected.

Cause 2 of 7: PutEventSelectors accepts more than 250 DataResources values.
AWS: the total number of DataResources.Values across all basic event selectors is capped at 250; 251 is refused with InvalidEventSelectorsException and the message "Specify a valid number of DataResources.Values (0 to 250) for all your selectors" (fixed text; 0 and 250 are the documented bounds), leaving the stored selectors untouched.
Emulator: the 251-value request is served with 200 and the oversized selector set is stored.
Why: a client exceeds a hard service quota without noticing, and the trail configuration it reads back could not exist in AWS.
Fix: PutEventSelectors' validation of the aggregate DataResources.Values count.
Traces: cloudtrail.event-selectors-data-resources-over-250-rejected.

Cause 3 of 7: ListInsightsMetricData validates nothing — three rules are missing.
AWS (Smithy: ListInsightsMetricData errors include InvalidParameterException, client, HTTP 400; Period range 60..3600):
  (a) StartTime equal to EndTime is refused: "The start time must be before the end time."
  (b) Period 60 for a window starting more than 15 days back is refused: "The Period 60 is not available for this time range. Please specify a later StartTime to use this Period." — fixed text with <Period> taken from the request.
  (c) a NextToken issued for one EventName and replayed with another is refused: "NextToken is not valid."
Emulator: all three are served with 200 — empty Timestamps/Values for (a) and (b), and for (c) a page of data for the OTHER event name plus a fresh NextToken.
Why: a paginating client silently crosses series, and callers get empty results instead of being told their window or period is invalid.
Fix: ListInsightsMetricData's request validation (time window, Period-vs-age, token binding to EventSource/EventName/InsightType).
Traces: cloudtrail.list-insights-metric-data-empty-time-window-rejected, cloudtrail.list-insights-metric-data-minute-period-beyond-fifteen-days-rejected, cloudtrail.list-insights-metric-data-next-token-replayed-with-another-event-name-rejected.

Cause 4 of 7: PutEventSelectors accepts a selector set that drops every data selector while data Insights is enabled.
AWS: refused with InvalidEventSelectorsException and the message "Data event selectors cannot be removed because Insights for data events is enabled for this trail." (fixed text), leaving the selectors as they were.
Emulator: 200 with the management-only AdvancedEventSelectors echoed and stored, silently disabling the data events the running Insights depends on.
Why: a client can put the trail into a state AWS forbids, and the configuration it reads back disagrees with the Insights it still believes is running.
Fix: PutEventSelectors' validation — reject removal of the last data selector while data Insights is configured.
Traces: cloudtrail.removing-data-events-under-data-insights-rejected.

Cause 5 of 7: AddTags accepts an empty TagsList.
AWS: refused with InvalidTagParameterException (Smithy: AddTags errors include InvalidTagParameterException, client, HTTP 400; TagsList length min 0 means the rule is enforced at runtime, not by the length trait) and the fixed message "Please provide at least one tag.", leaving the resource's tags unchanged.
Emulator: 200 with an empty body.
Why: a client that relies on the refusal to catch an empty tag batch gets a false success.
Fix: AddTags' validation.
Traces: cloudtrail.tag-requests-repeating-a-key-or-empty-rejected-atomically.

Cause 6 of 7: PutEventConfiguration stores a duplicated aggregation template twice.
AWS: a template named twice in one AggregationConfigurations entry is stored once — the response and GetEventConfiguration read back Templates with the name appearing a single time (Smithy: AggregationConfigurations length max 1 entry; the de-duplication inside Templates is recorded behavior).
Emulator: the put answers [{'Templates': ['USER_ACTIONS', 'USER_ACTIONS'], 'EventCategory': 'Data'}] — the duplicate is kept.
Why: a client reads back a configuration AWS would never store and cannot compare its desired state to the service's.
Fix: PutEventConfiguration's handling/normalisation of Templates.
Traces: cloudtrail.trail-event-aggregation-survives-selector-changes-but-not-trail-recreation.

Cause 7 of 7: a single-Region trail is reachable from another Region.
AWS: a single-Region trail exists only in its home Region. From any other Region, both by name and by ARN, the trail is unknown: TrailNotFoundException (Smithy: GetInsightSelectors and StopLogging both model TrailNotFoundException, client, HTTP 404) with the message "Unknown trail: <trail name or ARN as sent> for the user: <account id>" — fixed text with the identifier taken from the request and the account from the caller.
Emulator: GetInsightSelectors from the foreign Region is SERVED (200 with the home trail's TrailARN and InsightSelectors), and StopLogging from the foreign Region is refused with the wrong error — InvalidHomeRegionException "This operation is not supported in us-east-1. Try the operation again in your home region, us-west-2." instead of TrailNotFoundException.
Why: a client cannot rely on Region isolation; a cross-Region read returns configuration that should not be visible, and error handling branching on TrailNotFoundException never fires.
Fix: the trail lookup/state used by the regional handlers — a trail must not resolve outside its home Region, and the not-found refusal must be TrailNotFoundException with the message above.
Traces: cloudtrail.get-insight-selectors-outside-home-region-rejected-by-name-and-arn, cloudtrail.stop-logging-outside-home-region-rejected.

## Evidence
Cause 1 — expected ('InvalidParameterException', 'Insights for data events can only be enabled for trails that log data events.'); actual 200 {'TrailARN': 'arn:aws:cloudtrail:...:trail/<name>', 'InsightSelectors': [{'InsightType': 'ApiErrorRateInsight', 'EventCategories': ['Data']}]}.
Cause 2 — expected ('InvalidEventSelectorsException', 'Specify a valid number of DataResources.Values (0 to 250) for all your selectors'); actual 200 echoing the 251-value selector set.
Cause 3 — expected ('InvalidParameterException','The start time must be before the end time.') / ('InvalidParameterException','The Period 60 is not available for this time range. Please specify a later StartTime to use this Period.') / ('InvalidParameterException','NextToken is not valid.'); actual 200 in all three, the third returning EventName 'GetTrailStatus' data plus NextToken '1797450900'.
Cause 4 — expected ('InvalidEventSelectorsException','Data event selectors cannot be removed because Insights for data events is enabled for this trail.'); actual 200 storing only the management selector.
Cause 5 — expected ('InvalidTagParameterException','Please provide at least one tag.'); actual 200 empty body.
Cause 6 — expected Templates stored once; actual [{'Templates': ['USER_ACTIONS','USER_ACTIONS'], 'EventCategory': 'Data'}].
Cause 7 — expected ('TrailNotFoundException','Unknown trail: <trail> for the user: <account>') from the foreign Region; actual GetInsightSelectors returned 200 with the trail's selectors, and StopLogging answered ('InvalidHomeRegionException','This operation is not supported in us-east-1. Try the operation again in your home region, us-west-2.').

## Steps to Reproduce
Cause 1: CreateTrail with management-only selectors, then PutInsightSelectors with EventCategories ['Data'].
Cause 2: PutEventSelectors with 251 DataResources values spread over two basic selectors.
Cause 3: ListInsightsMetricData with StartTime == EndTime; with Period 60 and a StartTime 16 days back; and with a NextToken from one EventName replayed with another EventName.
Cause 4: configure management + data advanced selectors, PutInsightSelectors with EventCategories ['Data'], then PutEventSelectors with the management selector alone.
Cause 5: AddTags(ResourceId=<trail ARN>, TagsList=[]).
Cause 6: PutEventConfiguration with AggregationConfigurations=[{'Templates': ['USER_ACTIONS','USER_ACTIONS'], 'EventCategory': 'Data'}] and read it back.
Cause 7: create a single-Region trail, then from another Region call GetInsightSelectors and StopLogging by name and by ARN.
