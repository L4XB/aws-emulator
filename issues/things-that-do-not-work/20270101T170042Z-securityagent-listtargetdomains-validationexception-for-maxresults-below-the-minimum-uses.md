Issue-Source: trace-sweep-divergence
Issue-Trace: securityagent-list-target-domains-max-results-bounds
Issue-Step: task#3
Issue-Severity: LOW
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: securityagent-list-target-domains-max-results-bounds
Issue-Shape-Id: com.amazonaws.securityagent#SecurityAgent
Issue-Key: securityagent|ListTargetDomains|4xx->4xx|$.message
Issue-Finder-Service: com.amazonaws.securityagent#SecurityAgent
Issue-Trace-Services: com.amazonaws.securityagent#SecurityAgent
Issue-Commit: 63f1fe8684441aa67e6d292985d4991bfa8c9bc3

# ListTargetDomains ValidationException for maxResults below the minimum uses the wrong message

> _Note: this issue was identified against the code base at commit `63f1fe8684441aa67e6d292985d4991bfa8c9bc3`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListTargetDomains

## Description
Cause 1 of 1: the ValidationException message securityagent states when ListTargetDomains is asked for a page size below the smallest page it serves is worded differently from the real service.

AWS: recorded behavior only. Smithy says nothing about this bound — ListTargetDomains declares no errors of its own (com.amazonaws.securityagent#ListTargetDomains, errors: []) and its `maxResults` member targets com.amazonaws.securityagent#MaxResults, a plain integer with no @range, no @default and no enum, so nothing in the model pins either the bound or the refusal. The recording is the only statement of it: a ListTargetDomains call carrying a `maxResults` below the service's minimum page size is refused with HTTP 400 / ValidationException and the message "Limit must be at least 1". Fixed text: "Limit must be at least ". Variable part: the minimum page size the service serves (the trailing integer), which is the service's own bound, not a value from the request — the request's rejected `maxResults` does not appear in the sentence at all, and neither does the member name (the refusal carries no fieldList, because it states a service page-size limit rather than a constraint clause on a member).

Emulator: answers the right status and the right error shape — HTTP 400, ValidationException, no fieldList — but a different sentence: "Limit cannot be less than 1". The emulator's own source admits the wording was invented rather than observed: services/service-com-amazonaws-securityagent-securityagent/src/state.rs documents page_size_below_minimum() as "CHOSEN, not recorded: the corpus carries no listing asked for a page size below one, so this sentence is this emulator's, worded like the recorded limit sentence above". It was modelled on the sibling over-the-ceiling sentence ("Limit cannot exceed 100", which IS recorded) instead of on the real below-minimum sentence, which the corpus now supplies. Note the two bounds do NOT share a phrasing pattern in the real service: the upper bound says "Limit cannot exceed <max>" and the lower bound says "Limit must be at least <min>", so deriving one from the other is precisely what produced the divergence.

Why: a client that asserts on, logs, or surfaces the validation message for an out-of-range page size — a paginator wrapper, a test that pins the refusal text, or an operator reading the emulator's 400 — sees prose the real service never emits. The failure is silent in the sense that status and error code both match, so nothing else in the response signals that the text is wrong, and a test written against the emulator will pass locally and fail against AWS (or vice versa).

Fix: the ListTargetDomains validation path's message source — crate::state::page_size_below_minimum(), the helper that crate::ops::list_target_domains::page_size_refusal() selects when `requested < crate::state::MIN_PAGE_SIZE`. It should emit the recorded below-minimum sentence with MIN_PAGE_SIZE as its only interpolated part, rather than a sentence patterned after the over-the-ceiling helper. The over-the-ceiling helper page_size_limit_exceeded() is recorded-correct and should not be changed. Any other listing in this service that routes a below-minimum page size through the same helper inherits the fix.

Traces: securityagent-list-target-domains-max-results-bounds#task#3 (the only step in the corpus that exercises the below-minimum bound; the same fixture's over-the-ceiling steps pass). Source of the wrong sentence: services/service-com-amazonaws-securityagent-securityagent/src/state.rs lines 199-212 (page_size_below_minimum / MIN_PAGE_SIZE); selection site: services/service-com-amazonaws-securityagent-securityagent/src/ops/list_target_domains.rs lines 120-131 (page_size_refusal) and lines 195-205 (the range check that calls it).

## Evidence
Fixture securityagent-list-target-domains-max-results-bounds, step task#3, operation ListTargetDomains.

Expected (recorded AWS response): HTTP 400, ValidationException, $.message = 'Limit must be at least 1'
Actual (emulator):               HTTP 400, ValidationException, $.message = 'Limit cannot be less than 1'

Replay verdict: mismatch. Diverging key: $.message (value_mismatch). Status and error code agree; only the message text differs. affected_count = 1, owned_by = [] (no open issue carries this replay key), stub_path = "" (the operation is implemented).

Corroborating source, services/service-com-amazonaws-securityagent-securityagent/src/state.rs:
  206  pub fn page_size_below_minimum() -> String {
  207      format!("Limit cannot be less than {MIN_PAGE_SIZE}")
  208  }
with the doc comment above it stating "CHOSEN, not recorded: the corpus carries no listing asked for a page size below one, so this sentence is this emulator's". The corpus now does carry such a listing, and it contradicts the chosen wording.

No existing open securityagent issue covers this step: the open issues are VerifyTargetDomain stays PENDING ... (20261108T133019Z), ListSecurityRequirements returns rewritten descriptions (20261228T004458Z), ImportSecurityRequirements enum ValidationException lists format values in wrong order (20261229T192045Z), UpdatePentest is an unimplemented scaffold stub (20261229T145018Z), and a CloudFormation resource-type issue — none of them touch ListTargetDomains or the page-size refusal text.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay fixture securityagent-list-target-domains-max-results-bounds.
2. At step task#3 the fixture calls POST /ListTargetDomains against the securityagent endpoint with a `maxResults` below the service's minimum page size (below 1).
3. Observe the response: HTTP 400 with an X-Amzn-ErrorType of ValidationException and a JSON body whose $.message is 'Limit cannot be less than 1'.
4. Compare with the recorded response for the same step, whose $.message is 'Limit must be at least 1'. Status, error code and the absence of fieldList all agree; only the message text diverges.
5. Equivalent minimal call: securityagent ListTargetDomains with maxResults=0 (or any value < 1).
