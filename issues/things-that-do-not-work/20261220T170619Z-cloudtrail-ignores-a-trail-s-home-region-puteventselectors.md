Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudtrail.put-event-selectors-outside-home-region-rejected cloudtrail.put-event-configuration-outside-home-region-rejected
Issue-Shape-Id: com.amazonaws.cloudtrail#CloudTrail_20131101
Issue-Key: cloudtrail.put-event-selectors-outside-home-region-rejected|run#24|AssertionError|assert (code, template) == ("InvalidHomeRegionException", _HOME_REFUSAL), (
Issue-Key: cloudtrail.put-event-configuration-outside-home-region-rejected|run#19|AssertionError|assert got == want, f"PutEventConfiguration from {away} answered {got!r}, expected {want!r}"
Issue-Finder-Service: com.amazonaws.cloudtrail#CloudTrail_20131101
Issue-Trace-Services: com.amazonaws.cloudtrail#CloudTrail_20131101
Issue-Commit: c58add9b9bf73808622cefb53d001ca71f5dd949

# CloudTrail ignores a trail's home Region: PutEventSelectors and PutEventConfiguration sent to another Region answer TrailNotFound instead of InvalidHomeRegion (2 causes)

> _Note: this issue was identified against the code base at commit `c58add9b9bf73808622cefb53d001ca71f5dd949`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
PutEventSelectors

## Description
A CloudTrail trail has a home Region. A shadow/management write against that trail sent to any OTHER Region is refused with InvalidHomeRegionException, which tells the caller where to retry. The emulator has no home-Region concept at all for these two writes: it simply looks the trail up in the Region the request was signed for, finds nothing, and answers TrailNotFound. The two causes are two separate handlers and a fix to one does not fix the other.

Cause 1 of 2 — PutEventSelectors outside the trail's home Region.
AWS: Smithy (com-amazonaws-cloudtrail-cloudtrail-20131101) binds InvalidHomeRegionException (client error, httpError 400, awsQueryError code `InvalidHomeRegion`) to PutEventSelectors, alongside TrailNotFoundException (httpError 404). AWS answers 400 / `InvalidHomeRegionException` with the message `This operation is not supported in <calling-region>. Try the operation again in your home region, <home-region>.` — the two sentences are fixed text; `<calling-region>` is the Region the request was signed for and `<home-region>` is the HomeRegion of the trail the request named (both taken from the request and from state, never literal values of one run).
Emulator: answers 400 with Error.Code `TrailNotFoundException` and the message `Unknown trail: <trail-arn-or-name> for the user: <account>` — i.e. it treats a trail homed elsewhere as a trail that does not exist. Observed with a trail homed in us-west-2 and the call made in us-east-1. (Secondary: even on its own terms that refusal is served with HTTP 400 while the model binds TrailNotFoundException to httpError 404 — but the correct answer here is InvalidHomeRegion, not a better-shaped TrailNotFound.)
Why: a client that lands on a non-home endpoint is told the trail was deleted rather than that it must retry in the home Region. Code branching on `InvalidHomeRegionException` to re-point its client never fires, and code branching on `TrailNotFoundException` concludes the trail is gone and may try to recreate it — and the ARN form of TrailName was accepted and resolved to an ARN naming us-west-2, so the service demonstrably knew the home Region and still reported not-found.
Fix: the PutEventSelectors handler's trail-resolution step — resolve the trail by name/ARN across the account rather than only within the calling Region, and refuse with InvalidHomeRegionException when its home Region differs from the request's Region, ordered BEFORE the not-found refusal.
Traces: cloudtrail.put-event-selectors-outside-home-region-rejected.

Cause 2 of 2 — PutEventConfiguration outside the trail's home Region.
AWS: Smithy binds InvalidHomeRegionException (client, httpError 400, awsQueryError `InvalidHomeRegion`) to PutEventConfiguration as well. The recorded refusal is 400 / `InvalidHomeRegionException` with the same two-sentence template, the calling Region in the first sentence and the trail's home Region in the second.
Emulator: answers 400 / `TrailNotFoundException` with `Unknown trail: <trail-name> for the user: <account>` for a trail whose home Region is us-west-2 when the PutEventConfiguration call is made in us-east-1.
Why: same as cause 1 — the aggregation/context-key configuration write reports a non-existent trail instead of a mis-targeted Region, so no client can self-correct.
Fix: the PutEventConfiguration handler's trail-resolution step, same ordering (home-Region refusal before not-found).
Traces: cloudtrail.put-event-configuration-outside-home-region-rejected.

Related but NOT covering: open issue 20261217T074451Z-cloudtrail-answers-the-wrong-refusal-or-none-at.md enumerates eight other request-validation paths; neither home-Region path is among them.

## Evidence
cloudtrail.put-event-configuration-outside-home-region-rejected:
  AssertionError: PutEventConfiguration from us-east-1 answered (400, 'TrailNotFoundException', 'Unknown trail: sim2real-behav-ct-home-<id> for the user: 000000000000'), expected (400, 'InvalidHomeRegionException', 'This operation is not supported in us-east-1. Try the operation again in your home region, us-west-2.')

cloudtrail.put-event-selectors-outside-home-region-rejected:
  AssertionError: PutEventSelectors sent to us-east-1 for a trail homed in us-west-2 answered ('TrailNotFoundException', 'Unknown trail: arn:aws:cloudtrail:us-west-2:000000000000:trail/sim2real-behav-ct-home-<id> for the user: 000000000000'); expected ('InvalidHomeRegionException', 'This operation is not supported in <region>. Try the operation again in your home region, <region>.')

Expected (both): HTTP 400, Error.Code InvalidHomeRegionException, message 'This operation is not supported in <calling-region>. Try the operation again in your home region, <home-region>.'
Actual (both): HTTP 400, Error.Code TrailNotFoundException, message 'Unknown trail: <name-or-arn> for the user: <account>'.
Smithy: PutEventSelectors / PutEventConfiguration both bind InvalidHomeRegionException (client, httpError 400, awsQueryError InvalidHomeRegion) and TrailNotFoundException (httpError 404).

## Steps to Reproduce
1. In us-west-2, create an S3 bucket with a trail-writable policy and CreateTrail a trail named <name> there (home Region us-west-2), then StartLogging.
2. From a CloudTrail client bound to us-east-1, call PutEventSelectors(TrailName='arn:aws:cloudtrail:us-west-2:<account>:trail/<name>', AdvancedEventSelectors=[...]).
   Expected: 400 InvalidHomeRegionException 'This operation is not supported in us-east-1. Try the operation again in your home region, us-west-2.'
   Actual:   400 TrailNotFoundException 'Unknown trail: arn:aws:cloudtrail:us-west-2:<account>:trail/<name> for the user: <account>'.
3. From the same us-east-1 client, call PutEventConfiguration(TrailName=<name>, MaxEventSize=..., AggregationConfigurations=[{'EventCategory':'Data','Templates':['API_ACTIVITY']}]).
   Expected: 400 InvalidHomeRegionException naming us-east-1 and us-west-2.
   Actual:   400 TrailNotFoundException 'Unknown trail: <name> for the user: <account>'.
