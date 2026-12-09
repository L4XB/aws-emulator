Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudtrail.event-configuration-malformed-trail-arn-rejected cloudtrail.put-event-configuration-outside-home-region-rejected cloudtrail.put-event-selectors-outside-home-region-rejected
Issue-Shape-Id: com.amazonaws.cloudtrail#CloudTrail_20131101
Issue-Key: cloudtrail.event-configuration-malformed-trail-arn-rejected|run#19|AssertionError|assert untouched.get("AggregationConfigurations") == [], (
Issue-Key: cloudtrail.put-event-configuration-outside-home-region-rejected|run#16|KeyError|assert before["AggregationConfigurations"] == [], (
Issue-Key: cloudtrail.put-event-selectors-outside-home-region-rejected|run#24|AssertionError|assert (code, template) == ("InvalidHomeRegionException", _HOME_REFUSAL), (
Issue-Commit: 4c33dee789369a40ec1c19bb8c043f1932ede345

# cloudtrail: GetEventConfiguration omits an empty AggregationConfigurations, and PutEventSelectors' InvalidHomeRegionException is reworded (2 causes)

> _Note: this issue was identified against the code base at commit `4c33dee789369a40ec1c19bb8c043f1932ede345`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetEventConfiguration

## Description
Two net-new root causes in the CloudTrail event-configuration read path and the PutEventSelectors home-Region refusal, found by replaying simparity-behavioral-aws-v1 against the emulator built from this checkout. Every cause below must be closed before this issue is submitted.

Cause 1 of 2: GetEventConfiguration drops AggregationConfigurations instead of reporting it as an empty list.
AWS: GetEventConfiguration's output models AggregationConfigurations (a list of AggregationConfiguration) alongside TrailARN (Smithy: GetEventConfiguration output, member AggregationConfigurations). For a trail that has never had an aggregation configuration put on it, the 200 response carries the member as an EMPTY LIST (`"AggregationConfigurations": []`), not as an absent member; this is the same empty-list reporting the two behavioral checks assert both before any PutEventConfiguration and after a refused one.
Emulator: the member is omitted from the JSON body entirely, so botocore surfaces no key at all. The handler builds it as `aggregation_configurations: (!record.aggregation_configurations.is_empty()).then(|| ...)`, i.e. `None` whenever the list is empty, and the event-data-store branch hard-codes `None`.
Why: a client that reads `response["AggregationConfigurations"]` raises KeyError (the behavioral check errors with exactly `KeyError: 'AggregationConfigurations'`), and one that reads it defensively sees null/undefined where AWS gives `[]`, so it cannot distinguish "configured with nothing" from "not reported" and any loop over the value breaks. It also makes the no-op guarantee of a refused PutEventConfiguration unverifiable: the "nothing changed" read back answers nothing instead of `[]`.
Why it is net-new here: the open wire issue 20261209T100636Z-cloudtrail-event-configuration-and-trail-status-responses-omit.md describes the same serializer omission from the wire corpus, but it does not carry these behavioral check keys; this entry records the two behavioral checks that must be re-replayed.
Fix: the GetEventConfiguration handler/serializer where the output is built - always emit the modeled list member, empty when nothing is configured (both the trail branch and the event-data-store branch).
Traces: cloudtrail.put-event-configuration-outside-home-region-rejected (hard KeyError on the first read of a brand-new trail) and cloudtrail.event-configuration-malformed-trail-arn-rejected (the read after a refused malformed-ARN PutEventConfiguration reads `None`, expected `[]`); code: services/service-com-amazonaws-cloudtrail-cloudtrail-20131101/src/ops/get_event_configuration.rs lines 251-258 and 296-303.

Cause 2 of 2: PutEventSelectors' InvalidHomeRegionException carries an emulator-authored sentence instead of CloudTrail's wording.
AWS: PutEventSelectors models InvalidHomeRegionException (HTTP 400) - "thrown when an operation is called on a trail from a Region other than the Region in which the trail was created" (Smithy: PutEventSelectors errors). Recorded behavior for that refusal is 400 with the fixed sentence `This operation is not supported in <called-region>. Try the operation again in your home region, <home-region>.` Its fixed text is "This operation is not supported in ", ". Try the operation again in your home region, " and the trailing "."; the only variable parts are the two Region names - the Region the request was made in, and the trail's home Region. No trail name appears in it. The HTTP status (400) and the error code already match.
Emulator: the same refusal answers `Trail <trailName> was addressed in <home-region>, but this request was made in <called-region>: event selectors are configured from the Region the trail was created in` - an emulator-authored sentence that adds the trail name, inverts the order of the two Regions and drops the "Try the operation again in your home region" instruction. A sibling branch in the same handler emits a second invented variant, `Trail <trailName> was created in <home-region>, not in <called-region>: event selectors are configured from the Region the trail was created in`; both branches must render AWS's sentence.
Why: clients, SDK-level tests and operator runbooks that match CloudTrail's documented message (a widely asserted string) see text AWS never emits, and a caller is not told which Region to retry in.
Fix: the PutEventSelectors handler's InvalidHomeRegionException construction (both the addressed-in-another-Region and homed-in-another-Region branches), rendering the message AWS words for this error class with the called Region and the trail's home Region interpolated.
Traces: cloudtrail.put-event-selectors-outside-home-region-rejected; code: services/service-com-amazonaws-cloudtrail-cloudtrail-20131101/src/ops/put_event_selectors.rs lines 301-325.

## Evidence
Replay of simparity-behavioral-aws-v1 against the emulator built from this checkout (168/192 passed; service heading `### cloudtrail`, 106/112):

Cause 1:
- [error] cloudtrail.put-event-configuration-outside-home-region-rejected - `check_cloudtrail_put_event_configuration_outside_home_region_rejected.py line 136: assert before["AggregationConfigurations"] == []` -> `KeyError: 'AggregationConfigurations'`. The call is GetEventConfiguration(TrailName=<trail ARN>) on a freshly created single-Region trail; AWS answers 200 with `"AggregationConfigurations": []`.
- [mismatch] cloudtrail.event-configuration-malformed-trail-arn-rejected - `line 162: AssertionError: after the refused ARN with resource type 'trails' the trail holds aggregation None`. The refusal itself (400 / CloudTrailARNInvalidException / "The ARN <arn> is invalid.") matched; only the read-back of the unchanged trail diverged: expected `[]`, got an absent member (None).

Cause 2:
- [mismatch] cloudtrail.put-event-selectors-outside-home-region-rejected - `line 132: AssertionError: PutEventSelectors sent to us-east-1 for a trail homed in us-west-2 answered ('InvalidHomeRegionException', 'Trail <trailName> was addressed in us-west-2, but this request was made in us-east-1: event selectors are configured from the Region the trail was created in')`. Expected code InvalidHomeRegionException (matches) with the message template `This operation is not supported in <region>. Try the operation again in your home region, <region>.` The Region names and trail name in the quoted line are this run's values filling the template, not part of the requirement.

Neither failure is marked ALREADY FILED or OWNED in the suite report. The open wire issue 20261209T100636Z-cloudtrail-event-configuration-and-trail-status-responses-omit.md describes the cause-1 omission from the wire corpus but carries no behavioral check key for it; no open issue mentions the PutEventSelectors home-Region wording.

## Steps to Reproduce
1. Clone the repo, build and boot the emulator from this checkout.
2. Run the behavioral suite (simparity-behavioral-aws-v1) and read the `### cloudtrail` section for the three checks in `trace_ids`.
3. By hand against the emulator, for cause 1: create an S3 bucket with a CloudTrail delivery policy, CreateTrail(Name=<t>, S3BucketName=<b>, IsMultiRegionTrail=false), then GetEventConfiguration(TrailName=<the trail ARN>). Expect a 200 body containing `"AggregationConfigurations": []`; observe the member absent. Repeat the read after a PutEventConfiguration that was refused (e.g. TrailName with resource type `trails/` instead of `trail/`) - the unchanged trail must still read `[]`.
4. For cause 2: with the same single-Region trail homed in <home>, call PutEventSelectors(TrailName=<the trail ARN>, EventSelectors=[{"ReadWriteType":"ReadOnly","IncludeManagementEvents":true}]) against a different Region's endpoint <away>. Expect 400 / InvalidHomeRegionException / `This operation is not supported in <away>. Try the operation again in your home region, <home>.`; observe `Trail <name> was addressed in <home>, but this request was made in <away>: event selectors are configured from the Region the trail was created in`.
