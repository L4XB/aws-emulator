Issue-Source: trace-sweep-divergence
Issue-Trace: personalize-runtime-action-recommendations-validation-errors
Issue-Step: task#2
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: personalize-runtime-action-recommendations-validation-errors personalize-runtime-personalized-ranking-validation-errors personalize-runtime-recommendations-input-validation-errors personalize-runtime-recommendations-promotion-filter-arn-pattern personalize-runtime-recommendations-promotion-filter-value-length-bounds
Issue-Shape-Id: com.amazonaws.personalizeruntime#AmazonPersonalizeRuntime
Issue-Key: personalize-runtime|GetActionRecommendations|4xx->4xx|$.message
Issue-Key: personalize-runtime|GetPersonalizedRanking|4xx->4xx|$.message
Issue-Key: personalize-runtime|GetRecommendations|4xx->4xx|$.message
Issue-Key: personalize-runtime|GetRecommendations|4xx->4xx|$headers.x-amzn-errortype
Issue-Finder-Service: com.amazonaws.personalizeruntime#AmazonPersonalizeRuntime
Issue-Trace-Services: com.amazonaws.personalizeruntime#AmazonPersonalizeRuntime
Issue-Commit: 7a9cd0e278ac580815a0896ba870e159c6f8d988

# personalize-runtime input validation misquotes @pattern and refuses in-bounds filterValues

> _Note: this issue was identified against the code base at commit `7a9cd0e278ac580815a0896ba870e159c6f8d988`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetRecommendations

## Description
The personalize-runtime request-validation boundary diverges from AWS in FOUR distinct places: three operations quote the campaignArn @pattern expression with an anchor AWS does not advertise, and GetRecommendations refuses a promotion filterValues map value that is inside the modelled length bound. There are 4 causes in this issue and all 4 must be closed.

Cause 1 of 4 — GetActionRecommendations quotes campaignArn's pattern with a leading ^ (fixture personalize-runtime-action-recommendations-validation-errors, step task#2).
AWS: Smithy (services/service-com-amazonaws-personalizeruntime-amazonpersonalizeruntime/smithy-model/com-amazonaws-personalizeruntime-amazonpersonalizeruntime.json) declares GetActionRecommendations.campaignArn -> shape Arn, @length(min 0, max 256), @pattern("^arn:([a-z\\d-]+):personalize:.*:.*:.+$"); modelled errors InvalidInputException (400) and ResourceNotFoundException (404). How the expression is QUOTED inside a refusal is recorded behavior only. The recording is HTTP 400, x-amzn-errortype ValidationException, message:
  1 validation error detected: Value at 'campaignArn' failed to satisfy constraint: Member must satisfy regular expression pattern: arn:([a-z\\d-]+):personalize:.*:.*:.+
Fixed text of that message: the "N validation error(s) detected: " envelope, "Value at '<member path>' failed to satisfy constraint: ", and the literal "Member must satisfy regular expression pattern: ". Variable parts taken from the request and the model: the error count, the member path (campaignArn — whichever member the caller got wrong), and the expression read off that member's @pattern trait. For the Arn shape the quoted expression carries NEITHER anchor: not the ^ that opens the declared pattern nor the $ that closes it. The submitted value is not echoed.
Emulator: same status 400 and same code ValidationException, but quotes the expression with the opening anchor retained: "...Member must satisfy regular expression pattern: ^arn:([a-z\\d-]+):personalize:.*:.*:.+". The sole difference is the leading ^.
Why: a client that lifts the advertised expression out of the refusal to pre-validate input, to show it to a user, or to compile it, is handed an expression anchored at its start where AWS advertises an unanchored find; byte-for-byte comparison of the refusal against AWS diverges on every call, since campaignArn is the member every call to this service supplies.
Fix: the pattern-quoting seam this service hands to the shared validation renderer — it must choose the rendering per declaring shape (Arn unanchored at BOTH ends) instead of applying one global "drop only the closing anchor" rule to every member. Note the distinction a fix must preserve: a clause about Promotion.name (@pattern "^[a-zA-Z0-9][a-zA-Z0-9\\-_]*$") is recorded RETAINING its leading ^, so the rendering cannot simply be switched to fully unanchored everywhere.
Traces: personalize-runtime-action-recommendations-validation-errors#task#2.

Cause 2 of 4 — GetPersonalizedRanking quotes campaignArn's pattern with a leading ^ (fixture personalize-runtime-personalized-ranking-validation-errors, step task#1).
AWS: Smithy: GetPersonalizedRanking.campaignArn -> shape Arn, @required, @length(0,256), @pattern("^arn:([a-z\\d-]+):personalize:.*:.*:.+$"); errors InvalidInputException (400), ResourceNotFoundException (404). Recorded: 400 / ValidationException / "1 validation error detected: Value at 'campaignArn' failed to satisfy constraint: Member must satisfy regular expression pattern: arn:([a-z\\d-]+):personalize:.*:.*:.+" — expression quoted with no anchors.
Emulator: same message with the leading ^ retained before arn:.
Why: as Cause 1, on the ranking operation.
Fix: the same per-shape pattern-quoting seam; it is shared by all three operations, so this cause is the same renderer reached from GetPersonalizedRanking's validation.
Traces: personalize-runtime-personalized-ranking-validation-errors#task#1.

Cause 3 of 4 — GetRecommendations quotes campaignArn's pattern with a leading ^ (fixture personalize-runtime-recommendations-input-validation-errors, step task#1; same cluster also covers personalize-runtime-recommendations-promotion-filter-arn-pattern#task#2).
AWS: Smithy: GetRecommendations.campaignArn -> shape Arn, @length(0,256), @pattern("^arn:([a-z\\d-]+):personalize:.*:.*:.+$"); errors InvalidInputException (400), ResourceNotFoundException (404). Recorded: 400 / ValidationException / "1 validation error detected: Value at 'campaignArn' failed to satisfy constraint: Member must satisfy regular expression pattern: arn:([a-z\\d-]+):personalize:.*:.*:.+".
Emulator: same message with a leading ^ on the quoted expression.
Why: as Cause 1, on the recommendations operation, including requests whose real fault lies in a promotion's filterArn.
Fix: the same per-shape pattern-quoting seam, reached from GetRecommendations' validation.
Traces: personalize-runtime-recommendations-input-validation-errors#task#1, personalize-runtime-recommendations-promotion-filter-arn-pattern#task#2.

Cause 4 of 4 — GetRecommendations refuses a promotion filterValues map value that satisfies the modelled length bound (fixture personalize-runtime-recommendations-promotion-filter-value-length-bounds, steps task#1 and task#3).
AWS: Smithy: GetRecommendations.promotions -> PromotionList @length(0,1) of Promotion; Promotion.filterValues -> FilterValues, a map @length(0,25) whose value targets FilterAttributeValue @length(min 0, max 1000) (@sensitive) and whose key targets FilterAttributeName @length(0,50) @pattern("^[A-Za-z0-9_]+$"). A value whose length is within 0..=1000 therefore satisfies the constraint and must pass the boundary; the request then fails on resource resolution. The recording for such a request is HTTP 400 with the campaign-resolution refusal, message of the form "<campaignArn> does not exist or is not active yet." — fixed text " does not exist or is not active yet." with the campaign ARN taken verbatim from the request (the recording's own ARN value is one environment's generated campaign and is not part of the requirement); the recorded error shape is the operation's modelled client error for invalid input, InvalidInputException (400), and is not ValidationException.
Emulator: rejects the request at the boundary instead, answering 400 with x-amzn-errortype ValidationException and "1 validation error detected: Value at 'promotions.1.member.filterValues' failed to satisfy constraint: Map value must satisfy constraint: [Member must have length less than or equal to 1000, Member must have length greater than or equal to 0]" — i.e. it declares the value out of a bound the value is inside, and never reaches campaign resolution. Hypothesis: the upper bound is applied exclusively (a value of exactly the maximum length is refused) or the length is measured over something other than the value's characters; the model and the recording state only that an in-bounds value must be accepted.
Why: a client sending a legitimate maximum-length promotion filter value is told its input is malformed and is given a ValidationException the operation does not model for that condition, instead of the InvalidInputException that tells it the campaign is missing or inactive. Boundary-length probes and any caller using long filter values are blocked outright, and the error class a client dispatches on is wrong.
Fix: the promotion filterValues length validation in GetRecommendations' boundary/validation layer — the bound must be inclusive of the modelled maximum so an in-bounds value passes through to the handler's campaign resolution, which then produces the InvalidInputException refusal.
Traces: personalize-runtime-recommendations-promotion-filter-value-length-bounds#task#1 and #task#3.

Related open issues, neither of which carries these fixture steps' replay keys: 20261230T135734Z-personalize-runtime-pattern-constraint-clause-for-the-arn-shape-campaignarn.md describes the same leading-^ rendering from the BEHAVIORAL suite (no wire fixture binding), and 20261228T175008Z-personalize-runtime-getrecommendations-error-response--r9.md concerns which member path a promotion filterValues BINDING failure names, not its length bound.

## Evidence
Replay of simparity-wire-aws-v1 against the emulator built from this checkout: 68 steps, 62 passed, 6 mismatched, score 91.2%. All 6 mismatched steps are personalize-runtime and cluster into the 4 causes above.

Cause 1 — fixture personalize-runtime-action-recommendations-validation-errors step task#2, GetActionRecommendations, expected 400 / actual 400:
  $.message expected: "1 validation error detected: Value at 'campaignArn' failed to satisfy constraint: Member must satisfy regular expression pattern: arn:([a-z\\d-]+):personalize:.*:.*:.+"
  $.message actual:   "1 validation error detected: Value at 'campaignArn' failed to satisfy constraint: Member must satisfy regular expression pattern: ^arn:([a-z\\d-]+):personalize:.*:.*:.+"
  divergence_key: service=personalize-runtime|GetActionRecommendations|status=400->400|keys=$.message

Cause 2 — fixture personalize-runtime-personalized-ranking-validation-errors step task#1, GetPersonalizedRanking, expected 400 / actual 400: identical expected-vs-actual message pair (sole difference: leading ^).
  divergence_key: service=personalize-runtime|GetPersonalizedRanking|status=400->400|keys=$.message

Cause 3 — fixture personalize-runtime-recommendations-input-validation-errors step task#1, GetRecommendations, expected 400 / actual 400: identical expected-vs-actual message pair; cluster also contains personalize-runtime-recommendations-promotion-filter-arn-pattern#task#2.
  divergence_key: service=personalize-runtime|GetRecommendations|status=400->400|keys=$.message

Cause 4 — fixture personalize-runtime-recommendations-promotion-filter-value-length-bounds steps task#1 and task#3, GetRecommendations, expected 400 / actual 400:
  $.message expected: "<campaignArn> does not exist or is not active yet." (recorded with that environment's generated campaign ARN)
  $.message actual:   "1 validation error detected: Value at 'promotions.1.member.filterValues' failed to satisfy constraint: Map value must satisfy constraint: [Member must have length less than or equal to 1000, Member must have length greater than or equal to 0]"
  $headers.x-amzn-errortype expected: <shaped-not-asserted> (the recorded shape is the operation's InvalidInputException) ; actual: ValidationException
  divergence_key: service=personalize-runtime|GetRecommendations|status=400->400|keys=$.message,$headers.x-amzn-errortype

Model facts (smithy_query on services/service-com-amazonaws-personalizeruntime-amazonpersonalizeruntime/smithy-model/com-amazonaws-personalizeruntime-amazonpersonalizeruntime.json):
  - GetRecommendations / GetPersonalizedRanking / GetActionRecommendations campaignArn -> Arn, @length(0,256), @pattern("^arn:([a-z\\d-]+):personalize:.*:.*:.+$"); errors InvalidInputException (400), ResourceNotFoundException (404).
  - FilterValues: map @length(0,25), key FilterAttributeName @length(0,50) @pattern("^[A-Za-z0-9_]+$"), value FilterAttributeValue @length(0,1000) @sensitive.
  - PromotionList @length(0,1); Promotion.filterValues -> FilterValues.
No step in these fixtures was blocked or errored; every cause is a live, answered response whose body diverges.

## Steps to Reproduce
1. git clone the repo and boot the emulator built from this checkout.
2. Cause 1: POST /action-recommendations with {"campaignArn": "not-an-arn", "userId": "user-1"}. Observe 400 / ValidationException whose message quotes the pattern as ^arn:([a-z\\d-]+):personalize:.*:.*:.+ ; AWS quotes it with no anchors at all.
3. Cause 2: POST /personalize-ranking with {"campaignArn": "not-an-arn", "userId": "user-1", "inputList": ["item-a", "item-b"]}. Same leading-^ divergence.
4. Cause 3: POST /recommendations with {"campaignArn": "not-an-arn", "userId": "user-1"}. Same leading-^ divergence.
5. Cause 4: POST /recommendations with a syntactically valid but unregistered campaignArn and a promotion carrying a filterValues entry whose value length is at the modelled maximum (1000 characters), e.g. {"campaignArn": "arn:aws:personalize:us-west-2:000000000000:campaign/does-not-exist", "userId": "user-1", "promotions": [{"name": "promo", "percentPromotedItems": 50, "filterArn": "arn:aws:personalize:us-west-2:000000000000:filter/f", "filterValues": {"GENRE": "<1000 characters>"}}]}. Observe 400 / ValidationException complaining that promotions.1.member.filterValues must have length <= 1000, for a value that is exactly 1000 long; AWS accepts the value and answers 400 InvalidInputException "<campaignArn> does not exist or is not active yet." Repeat with a shorter in-bounds value to confirm which lengths the emulator accepts.
6. Re-replay the fixtures in Issue-Trace/Issue-Step and trace_ids: personalize-runtime-action-recommendations-validation-errors#task#2, personalize-runtime-personalized-ranking-validation-errors#task#1, personalize-runtime-recommendations-input-validation-errors#task#1 (and personalize-runtime-recommendations-promotion-filter-arn-pattern#task#2), personalize-runtime-recommendations-promotion-filter-value-length-bounds#task#1 and #task#3. All six steps must pass before this issue is closed.
