Issue-Source: trace-sweep-divergence
Issue-Trace: health-tags-and-lifecycle-reads-input-validation
Issue-Step: task#1
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: health-tags-and-lifecycle-reads-input-validation
Issue-Shape-Id: com.amazonaws.health#AWSHealth_20160804
Issue-Key: health|DescribeTags|4xx->4xx|$.__type
Issue-Key: health|DescribeTags|4xx->4xx|$.message
Issue-Key: health|DescribeServiceLifecycle|4xx->4xx|$.__type
Issue-Key: health|DescribeServiceLifecycle|4xx->4xx|$.message
Issue-Finder-Service: com.amazonaws.health#AWSHealth_20160804
Issue-Trace-Services: com.amazonaws.health#AWSHealth_20160804
Issue-Commit: 138ddd8cba22faca337dae9e1d28bf7095887a3f

# health maxResults range constraints are never validated: a subscription gate answers SubscriptionRequiredException instead of ValidationException

> _Note: this issue was identified against the code base at commit `138ddd8cba22faca337dae9e1d28bf7095887a3f`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeTags

## Description
The AWS Health emulator never applies the modelled @range constraint on the `maxResults` pagination member of its read operations. Every request carrying an out-of-range `maxResults` is short-circuited by a support-plan/subscription gate, so the caller is told it lacks an AWS Support plan rather than that its input is invalid. Two operations are affected; both are the same defect in the same place (request validation runs after, or not at all relative to, the subscription check).

Cause 1 of 2: DescribeTags with maxResults below the minimum.
  AWS: Smithy: DescribeTags.maxResults targets `maxResultsLowerRange` with @range min 1, max 100. A value below the minimum is a client-side constraint violation, refused with HTTP 400 and the AWS JSON protocol error type `ValidationException` (recorded behavior only for the envelope choice: DescribeTags models only InvalidPaginationToken, and the recorded response shows `__type` = `ValidationException`). The message is AWS's standard constraint-violation template: the fixed text "<n> validation error detected: Value '<value>' at '<memberName>' failed to satisfy constraint: Member must have value greater than or equal to <min>", where the error count, `<value>` (the rejected number from the request), `<memberName>` (`maxResults`) and `<min>` (the member's modelled @range min, 1) are the variable parts taken from the request and the model. For the recorded step that renders as "1 validation error detected: Value '0' at 'maxResults' failed to satisfy constraint: Member must have value greater than or equal to 1" — the `0` and the `1` there are that request's value and the modelled bound, not literals of the requirement.
  Emulator: HTTP 400 with `__type` = `SubscriptionRequiredException` and message "You must have a Business, Enterprise On-Ramp, or Enterprise Support plan from Amazon Web Services Support to use the Health API." The status matches but both the error code and the message diverge; the out-of-range `maxResults` is never mentioned.
  Why: a client that validates its paging parameters by catching ValidationException sees an entitlement error instead, so a plain off-by-one in a page size is reported to operators as "upgrade your support plan". SDK retry/err-handling trees branch on `__type`, so the bad request is classified as a non-retryable account problem and the real cause (a member outside its range) is invisible. Conversely, code that genuinely probes for subscription entitlement gets a false positive from any malformed request.
  Fix: DescribeTags' input validation — enforce the `maxResults` @range bound and emit the ValidationException envelope before the Health subscription/entitlement gate runs.
  Traces: health-tags-and-lifecycle-reads-input-validation#task#1 (also task#2, task#3).

Cause 2 of 2: DescribeServiceLifecycle with maxResults above the maximum.
  AWS: Smithy: DescribeServiceLifecycle.maxResults targets `LifecycleMaxResults` with @range min 1, max 20. A value above the maximum is refused with HTTP 400 and `__type` = `ValidationException` (recorded behavior only for the envelope: the operation models only InvalidPaginationToken). The message is the same AWS constraint template in its upper-bound form: fixed text "<n> validation error detected: Value '<value>' at '<memberName>' failed to satisfy constraint: Member must have value less than or equal to <max>", with the count, the rejected request value, the member name `maxResults` and the modelled @range max (20) as the variable parts. The recorded step renders it as "1 validation error detected: Value '21' at 'maxResults' failed to satisfy constraint: Member must have value less than or equal to 20"; `21` is that request's value.
  Emulator: HTTP 400 with `__type` = `SubscriptionRequiredException` and the same message "You must have a Business, Enterprise On-Ramp, or Enterprise Support plan from Amazon Web Services Support to use the Health API."
  Why: identical to cause 1 — the per-operation page-size ceiling (20 here, distinct from DescribeTags' 100) is unobservable, so a client cannot discover or respect the operation's real paging limit and any request it sends is mislabelled as an entitlement failure.
  Fix: DescribeServiceLifecycle's input validation — enforce the `maxResults` @range bound and serialize ValidationException ahead of the subscription gate. Because both operations fail the same way, the ordering fix belongs in the shared Health request pipeline rather than being duplicated per handler.
  Traces: health-tags-and-lifecycle-reads-input-validation#task#4 (also task#5).

No open issue covers AWS Health `maxResults` validation; the open issues matching "health" concern ELBv2/Route53 health checks, HealthLake, HealthImaging and ConnectHealth, none of which is the `health` service token.

## Evidence
Replay of fixture health-tags-and-lifecycle-reads-input-validation (5 steps, 5 mismatched, 0 passed).

Cause 1 — step task#1 (DescribeTags, cluster also covering task#2, task#3):
  expected status 400, actual status 400
  $.__type: expected 'ValidationException', actual 'SubscriptionRequiredException'
  $.message: expected "1 validation error detected: Value '0' at 'maxResults' failed to satisfy constraint: Member must have value greater than or equal to 1"
                actual 'You must have a Business, Enterprise On-Ramp, or Enterprise Support plan from Amazon Web Services Support to use the Health API.'
  Model: DescribeTags.maxResults -> maxResultsLowerRange, @range {min: 1, max: 100}.

Cause 2 — step task#4 (DescribeServiceLifecycle, cluster also covering task#5):
  expected status 400, actual status 400
  $.__type: expected 'ValidationException', actual 'SubscriptionRequiredException'
  $.message: expected "1 validation error detected: Value '21' at 'maxResults' failed to satisfy constraint: Member must have value less than or equal to 20"
                actual 'You must have a Business, Enterprise On-Ramp, or Enterprise Support plan from Amazon Web Services Support to use the Health API.'
  Model: DescribeServiceLifecycle.maxResults -> LifecycleMaxResults, @range {min: 1, max: 20}.

In both clusters the HTTP status is correct and only the error type and message diverge, which shows the request is rejected — but by the subscription gate, not by range validation.

## Steps to Reproduce
1. git_clone() and boot the emulator built from the checkout.
2. Replay fixture `health-tags-and-lifecycle-reads-input-validation`.
3. Cause 1 — step `task#1`: call Health DescribeTags with `maxResults` = 0 (below the modelled min of 1). Expect HTTP 400 / `__type` `ValidationException` with the "...failed to satisfy constraint: Member must have value greater than or equal to 1" message; observe HTTP 400 / `SubscriptionRequiredException` with the support-plan message. Steps `task#2` and `task#3` are the same cluster.
4. Cause 2 — step `task#4`: call Health DescribeServiceLifecycle with `maxResults` = 21 (above the modelled max of 20). Expect HTTP 400 / `ValidationException` with the "...less than or equal to 20" message; observe the same `SubscriptionRequiredException`. Step `task#5` is the same cluster.
5. Re-replay the fixture after the fix: all 5 steps must pass.
