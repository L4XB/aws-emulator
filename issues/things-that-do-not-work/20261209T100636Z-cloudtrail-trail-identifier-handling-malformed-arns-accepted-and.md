Issue-Source: trace-sweep-divergence
Issue-Trace: cloudtrail-describe-trails-malformed-trail-arn
Issue-Step: task#1
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: cloudtrail-describe-trails-malformed-trail-arn cloudtrail-describe-trails-short-name-refused cloudtrail-update-trail-malformed-arn-refused start-logging-trail-arn-shape-refusals cloudtrail-event-configuration-malformed-trail-arn cloudtrail-get-insight-selectors-trail-arn-forms cloudtrail-put-insight-selectors-malformed-trail-arn-refused cloudtrail-put-insight-selectors-malformed-trail-name-refused cloudtrail-put-insight-selectors-trail-with-event-data-store-refused cloudtrail-update-trail-without-trail-name
Issue-Shape-Id: com.amazonaws.cloudtrail#CloudTrail_20131101
Issue-Key: cloudtrail|DescribeTrails|4xx->2xx|$.Message
Issue-Key: cloudtrail|DescribeTrails|4xx->2xx|$.__type
Issue-Key: cloudtrail|DescribeTrails|4xx->2xx|status
Issue-Key: cloudtrail|UpdateTrail|4xx->4xx|$.Message
Issue-Key: cloudtrail|UpdateTrail|4xx->4xx|$.__type
Issue-Key: cloudtrail|StartLogging|4xx->4xx|$.Message
Issue-Key: cloudtrail|StartLogging|4xx->4xx|$.__type
Issue-Key: cloudtrail|GetEventConfiguration|4xx->4xx|$.Message
Issue-Key: cloudtrail|GetInsightSelectors|4xx->4xx|$.Message
Issue-Key: cloudtrail|PutInsightSelectors|4xx->4xx|$.Message
Issue-Key: cloudtrail|UpdateTrail|4xx->4xx|$.message
Issue-Commit: 87cf5b48a0ab2cca599521c98e3a88cc5d7a3d74

# cloudtrail trail identifier handling: malformed ARNs accepted and refusals misclassified (7 causes)

> _Note: this issue was identified against the code base at commit `87cf5b48a0ab2cca599521c98e3a88cc5d7a3d74`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeTrails

## Description
Seven net-new causes, all in how the emulator turns a caller-supplied trail identifier (bare name, trail ARN, or a non-trail CloudTrail ARN) into either a refusal or a lookup key. Every cause below must be closed before this issue is submitted.

Cause 1 of 7: DescribeTrails accepts an identifier AWS refuses.
AWS: DescribeTrails models CloudTrailARNInvalidException (httpError 400) and InvalidTrailNameException (httpError 400) (Smithy: DescribeTrails errors; CloudTrailARNInvalidException doc gives the valid trail/eventdatastore/dashboard/channel ARN forms; InvalidTrailNameException doc gives the name rules - ASCII letters, digits, '.', '_', '-', 3..128 chars, no adjacent separators, not an IP address). A trailNameList entry that is an ARN with an empty resource part is refused with 400, __type CloudTrailARNInvalidException and Message "The ARN <arn> is invalid." - fixed text "The ARN " ... " is invalid.", with the ARN taken verbatim from the request. The clustered short-name steps (cloudtrail-describe-trails-short-name-refused) are refused the same way for the identifier form they supply; take each step's exact __type and Message from the recorded response.
Emulator: answers 200 with a trailList, no error at all. describe_trails.rs deliberately swallows the rejection: for each requested identifier it does `let Ok(key) = store.addressed_key(identifier, &region) else { continue; }` and its comment asserts "neither CloudTrailARNInvalidException nor InvalidTrailNameException is reachable here".
Why: a client that passes a typo'd or truncated trail ARN is told the trail simply is not there (filtered out of the list) instead of receiving a 400 client error, so it retries forever or reports "trail deleted" rather than "bad identifier".
Fix: DescribeTrails' input validation - an identifier that fails identifier parsing must be refused, not skipped.
Traces: cloudtrail-describe-trails-malformed-trail-arn#task#1 (and #task#2), cloudtrail-describe-trails-short-name-refused#task#2..#task#4; code: services/service-com-amazonaws-cloudtrail-cloudtrail-20131101/src/ops/describe_trails.rs lines 205-223.

Cause 2 of 7: UpdateTrail misclassifies a non-trail CloudTrail ARN.
AWS: UpdateTrail models both InvalidTrailNameException and CloudTrailARNInvalidException. For a Name holding an ARN whose resource type is `eventdatastore`, the recorded answer is 400 with __type InvalidTrailNameException and Message "Trail name or ARN can only contain uppercase letters, lowercase letters, numbers, periods (.), hyphens (-), and underscores (_)." - that sentence is entirely fixed text, with no value from the request in it.
Emulator: 400 with __type CloudTrailARNInvalidException and Message "The ARN <arn> is invalid."
Why: a client branching on __type (InvalidTrailName vs CloudTrailARNInvalid) takes the wrong branch, and the message no longer states the character rule the caller must satisfy.
Fix: the identifier-classification seam in crate::state (addressed_key / IdentifierRejection) and UpdateTrail's mapping of it - a well-formed ARN of the wrong resource type is a trail-name rejection, not an ARN-syntax rejection.
Traces: cloudtrail-update-trail-malformed-arn-refused#task#5.

Cause 3 of 7: StartLogging misclassifies a dashboard ARN and rewords the refusal.
AWS: StartLogging models InvalidTrailNameException and CloudTrailARNInvalidException. For a Name holding a `dashboard/...` CloudTrail ARN the recorded answer is 400, __type InvalidTrailNameException, Message "Trail ARN <arn> format is not valid." - fixed text "Trail ARN " ... " format is not valid." with the ARN copied from the request.
Emulator: 400, __type CloudTrailARNInvalidException, Message "The ARN <arn> is invalid."
Why: same wrong-branch problem as cause 2, on the logging-control path.
Fix: the same identifier-classification seam, as consumed by StartLogging.
Traces: start-logging-trail-arn-shape-refusals#task#3.

Cause 4 of 7: GetEventConfiguration's unknown-trail message echoes the ARN instead of the trail name.
AWS: recorded behavior only - the trail-not-found refusal carries Message "Unknown trail: <trailName> for the user: <accountId>", where the fixed text is "Unknown trail: " ... " for the user: ", <trailName> is the trail's NAME (the ARN's resource part) even when the request addressed the trail by full ARN, and <accountId> is the caller's account id. Status and error class otherwise match.
Emulator: substitutes the whole addressed ARN: "Unknown trail: arn:aws:cloudtrail:<region>:<account>:trail/<name> for the user: <account>".
Why: clients and operators that parse the trail name out of this message (or compare it to the name they asked for) read an ARN instead.
Fix: the shared not-found message builder in crate::state (trail_not_found_arn_message) - render the trail name, not the addressed ARN.
Traces: cloudtrail-event-configuration-malformed-trail-arn#task#3.

Cause 5 of 7: GetInsightSelectors' unknown-trail message has the same ARN-for-name defect.
AWS: as cause 4 - "Unknown trail: <trailName> for the user: <accountId>".
Emulator: "Unknown trail: <full trail ARN> for the user: <accountId>".
Why: as cause 4.
Fix: as cause 4, on the GetInsightSelectors path.
Traces: cloudtrail-get-insight-selectors-trail-arn-forms#task#3.

Cause 6 of 7: PutInsightSelectors' unknown-trail message has the same ARN-for-name defect.
AWS: as cause 4.
Emulator: "Unknown trail: <full trail ARN> for the user: <accountId>".
Why: as cause 4, on the write path.
Fix: as cause 4, on the PutInsightSelectors path.
Traces: cloudtrail-put-insight-selectors-malformed-trail-arn-refused#task#1, and the clustered steps cloudtrail-put-insight-selectors-malformed-trail-name-refused#task#1, cloudtrail-put-insight-selectors-trail-with-event-data-store-refused#task#4..#task#5.

Cause 7 of 7: the missing-required-member validation sentence inserts the null value.
AWS: UpdateTrail with no Name is refused 400 with `message` "1 validation error detected: Value at 'name' failed to satisfy constraint: Member must not be null" - fixed text, whose only variable part is the member path ('name'); AWS names no value when there is none.
Emulator: "1 validation error detected: Value null at 'name' failed to satisfy constraint: Member must not be null" - it renders the literal token "null" where AWS renders nothing.
Why: clients and test suites that match AWS's standard validation sentence (a very widely asserted string) see a message AWS never emits.
Fix: the shared required-member constraint-validation message renderer used by this service's request walk - omit the value token when the member is absent/null.
Traces: cloudtrail-update-trail-without-trail-name#task#4.

## Evidence
Replay of simparity-wire-aws-v1 against the emulator built from this checkout (score 92.4%, 35 mismatched steps):
- cloudtrail-describe-trails-malformed-trail-arn#task#1 (cluster of 5 steps): expected 400 / __type CloudTrailARNInvalidException / Message "The ARN arn:aws:cloudtrail:us-west-2:000000000000:trail/ is invalid."; actual 200 with no error members at all.
- cloudtrail-update-trail-malformed-arn-refused#task#5: expected __type InvalidTrailNameException, Message "Trail name or ARN can only contain uppercase letters, lowercase letters, numbers, periods (.), hyphens (-), and underscores (_)."; actual __type CloudTrailARNInvalidException, Message "The ARN arn:aws:cloudtrail:us-west-2:000000000000:eventdatastore/<id> is invalid."
- start-logging-trail-arn-shape-refusals#task#3: expected __type InvalidTrailNameException, Message "Trail ARN <dashboard arn> format is not valid."; actual __type CloudTrailARNInvalidException, Message "The ARN <dashboard arn> is invalid."
- cloudtrail-event-configuration-malformed-trail-arn#task#3 / cloudtrail-get-insight-selectors-trail-arn-forms#task#3 / cloudtrail-put-insight-selectors-malformed-trail-arn-refused#task#1 (cluster of 4): expected Message "Unknown trail: <trailName> for the user: 000000000000"; actual "Unknown trail: arn:aws:cloudtrail:us-west-2:000000000000:trail/<trailName> for the user: 000000000000".
- cloudtrail-update-trail-without-trail-name#task#4: expected message "1 validation error detected: Value at 'name' failed to satisfy constraint: Member must not be null"; actual "... Value null at 'name' ...".
All five clusters report verdict=mismatch with empty stub_path and empty owned_by.

## Steps to Reproduce
1. git clone the repo and build/boot the emulator from this checkout.
2. Replay the simparity-wire-aws-v1 wire corpus (replay_wire_corpus).
3. Inspect the clusters keyed service=cloudtrail for DescribeTrails (status 400->200), UpdateTrail (Message/__type), StartLogging (Message/__type), GetEventConfiguration / GetInsightSelectors / PutInsightSelectors (Message).
4. Equivalently, by hand against the emulator's data listener: (a) DescribeTrails with trailNameList=["arn:aws:cloudtrail:us-west-2:000000000000:trail/"] -> expect 400 CloudTrailARNInvalidException, observe 200; (b) UpdateTrail with Name=<an eventdatastore ARN> -> expect InvalidTrailNameException, observe CloudTrailARNInvalidException; (c) StartLogging with Name=<a dashboard ARN> -> expect InvalidTrailNameException "Trail ARN ... format is not valid."; (d) GetEventConfiguration/GetInsightSelectors/PutInsightSelectors addressing an absent trail BY ARN -> expect "Unknown trail: <name> for the user: <account>", observe the full ARN in place of the name; (e) UpdateTrail with no Name -> expect "Value at 'name'", observe "Value null at 'name'".
