Issue-Source: trace-sweep-divergence
Issue-Trace: deadline-queue-member-association-refused-for-an-unknown-identity-store
Issue-Step: task#7
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: deadline-queue-member-association-refused-for-an-unknown-identity-store deadline-update-worker-start-stop-host-properties deadline-limit-listing-and-paging deadline-queue-budget-lifecycle deadline-search-workers-request-bounds
Issue-Shape-Id: com.amazonaws.deadline#Deadline
Issue-Key: deadline|AssociateMemberToQueue|4xx->4xx|$.message
Issue-Key: deadline|UpdateWorker|4xx->4xx|$.message
Issue-Key: deadline|CreateLimit|4xx->2xx|$.message
Issue-Key: deadline|CreateLimit|4xx->2xx|$.reason
Issue-Key: deadline|CreateLimit|4xx->2xx|$headers.x-amzn-errortype
Issue-Key: deadline|CreateLimit|4xx->2xx|status
Issue-Key: deadline|UpdateBudget|4xx->2xx|$
Issue-Key: deadline|UpdateBudget|4xx->2xx|$headers.x-amzn-errortype
Issue-Key: deadline|UpdateBudget|4xx->2xx|status
Issue-Key: deadline|SearchWorkers|4xx->4xx|$.message
Issue-Key: deadline|SearchWorkers|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: deadline|SearchWorkers|4xx->4xx|status
Issue-Commit: ac8c51a0194ad48869d0c02e9625331baa973d48

# deadline request validation gaps: schema messages, unchecked limits and budget schedules

> _Note: this issue was identified against the code base at commit `ac8c51a0194ad48869d0c02e9625331baa973d48`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
AssociateMemberToQueue

## Description
Five independent request-validation causes on deadline. All five must be closed.

Cause 1 of 5: a missing required body member is reported with the generic constraint message instead of Deadline's JSON-schema message.
AWS: when a required body member is absent, Deadline's request-schema layer answers HTTP 400 ValidationException with message '[object has missing required properties (["<memberName>"])]'. Fixed text: '[object has missing required properties (["' ... '"])]'; <memberName> is the absent member's wire name from the request schema (here identityStoreId on AssociateMemberToQueue, required in the model).
Emulator: answers 400 with "1 validation error detected: Value null at 'identityStoreId' failed to satisfy constraint: Member must not be null".
Why: the two messages come from different validation layers; a client (or a test) that distinguishes a malformed document from a constraint violation by the message cannot, and the text does not match AWS's.
Fix: the deadline request-schema validation that runs before member-constraint validation, and its message rendering.
Traces: deadline-queue-member-association-refused-for-an-unknown-identity-store#task#7.

Cause 2 of 5: the schema-violation message drops the second reported problem.
AWS: when one request violates several schema rules, every problem is listed inside the one bracketed message, comma-separated: '[ECMA 262 regex "<pattern>" does not match input string "<value>", format attribute "<format>" not supported]'. Fixed text is the 'ECMA 262 regex ... does not match input string ...' and 'format attribute "..." not supported' clauses and the ', ' that joins them; pattern, value and format name come from the request and the schema. Here UpdateWorker hostProperties carries an IPv6 address that fails the ipV6Addresses pattern AND a numeric member whose "float" format the schema does not support.
Emulator: emits only the regex clause, dropping ', format attribute "float" not supported'.
Why: the client is told about one of two problems, fixes it, and is refused again - the refusal is not actionable.
Fix: UpdateWorker's hostProperties schema validation must accumulate ALL schema problems into the message rather than returning on the first.
Traces: deadline-update-worker-start-stop-host-properties#task#8.

Cause 3 of 5: CreateLimit accepts an amountRequirementName that the service refuses.
AWS: amountRequirementName is required on CreateLimit (Smithy: @length max 1024) and Deadline additionally enforces the amount-requirement naming rule; a name that breaks it is refused with HTTP 400 ValidationException, reason 'FIELD_VALIDATION_FAILED' and message 'The amountRequirementName length should be between 1 and 71 and should follow the pattern of "^amount\\.[a-zA-Z_][a-zA-Z0-9_]*$".' - that whole sentence is fixed text (the bounds 1 and 71 and the pattern are the rule itself, not values from a run). A dotted segment after the first (e.g. amount.render.seat) does not match, because the pattern allows no further '.'.
Emulator: accepts the request and answers HTTP 200 with a limitId, creating a limit whose amountRequirementName can never exist in AWS.
Why: a client that would be refused in AWS succeeds here, so the bad name propagates into GetLimit/ListLimits and into every limit association; the emulator cannot be used to validate limit naming at all.
Fix: CreateLimit's validation - add the amountRequirementName length (1..71) and pattern check and raise the modeled ValidationException.
Traces: deadline-limit-listing-and-paging#task#2 (and the follow-on read deadline-limit-listing-and-paging#task#5, where ListLimits echoes the accepted 'amount.render.seat').

Cause 4 of 5: UpdateBudget accepts a schedule whose start is not before its end.
AWS: a BudgetSchedule must start before it ends; UpdateBudget with an inverted fixed schedule is refused with HTTP 400 ValidationException, message 'Budget schedule must start before it ends' (fixed text, no variable parts) and reason 'FIELD_VALIDATION_FAILED', and the budget is left unchanged.
Emulator: answers HTTP 200 with an empty body (UpdateBudget's modeled output is empty) and applies the inverted schedule.
Why: an impossible budget window is stored, so budget enforcement and the queue's default budget action are driven off a schedule AWS would never have accepted.
Fix: UpdateBudget's validation of the schedule member (and the same check in CreateBudget).
Traces: deadline-queue-budget-lifecycle#task#9.

Cause 5 of 5: SearchWorkers validates the body before authenticating, so an unauthenticated call is answered 400 instead of 401.
AWS: authentication precedes request validation - a SearchWorkers call whose signature/credentials are not accepted is refused with HTTP 401 and message 'Unauthorized' (fixed text) regardless of what the body contains.
Emulator: answers HTTP 400 with x-amzn-errortype 'ValidationException' and message '[array is too short: must have at least 1 elements but instance has 0 elements]' - it validated fleetIds (@length min 1) and never reached the auth decision.
Why: a client with bad credentials is told its request is malformed; SDK retry/credential-refresh logic keyed on 401 never fires, and the body of an unauthenticated request is being parsed and reported back.
Fix: the deadline request pipeline's ordering - the auth scheme check must run ahead of input-shape validation for all operations.
Traces: deadline-search-workers-request-bounds#task#11.

## Evidence
Cause 1 - deadline-queue-member-association-refused-for-an-unknown-identity-store#task#7 (AssociateMemberToQueue, 400 vs 400):
  expected $.message '[object has missing required properties (["identityStoreId"])]'
  actual   $.message "1 validation error detected: Value null at 'identityStoreId' failed to satisfy constraint: Member must not be null"

Cause 2 - deadline-update-worker-start-stop-host-properties#task#8 (UpdateWorker, 400 vs 400):
  expected $.message '[ECMA 262 regex "^(?:[A-F0-9]{1,4}:){7}[A-F0-9]{1,4}$" does not match input string "2001:db8::10", format attribute "float" not supported]'
  actual   $.message '[ECMA 262 regex "^(?:[A-F0-9]{1,4}:){7}[A-F0-9]{1,4}$" does not match input string "2001:db8::10"]'

Cause 3 - deadline-limit-listing-and-paging#task#2 (CreateLimit):
  expected status 400, $.message 'The amountRequirementName length should be between 1 and 71 and should follow the pattern of "^amount\\.[a-zA-Z_][a-zA-Z0-9_]*$".', $.reason 'FIELD_VALIDATION_FAILED', header x-amzn-errortype present
  actual   status 200, no message/reason/errortype - the limit was created
  follow-on: deadline-limit-listing-and-paging#task#5 ListLimits returns $.limits[0].amountRequirementName 'amount.render.seat', a name AWS would have refused

Cause 4 - deadline-queue-budget-lifecycle#task#9 (UpdateBudget):
  expected status 400 with body {'message': 'Budget schedule must start before it ends', 'reason': 'FIELD_VALIDATION_FAILED'} and x-amzn-errortype
  actual   status 200 with body {}

Cause 5 - deadline-search-workers-request-bounds#task#11 (SearchWorkers):
  expected status 401, $.message 'Unauthorized'
  actual   status 400, $.message '[array is too short: must have at least 1 elements but instance has 0 elements]', x-amzn-errortype 'ValidationException'

## Steps to Reproduce
Cause 1: CreateFarm + CreateQueue, then AssociateMemberToQueue omitting identityStoreId.
Cause 2: CreateFarm + CreateFleet + CreateWorker, then UpdateWorker with hostProperties.ipAddresses.ipV6Addresses=['2001:db8::10'] and a float-formatted numeric member; read the 400 message.
Cause 3: CreateFarm, then CreateLimit with amountRequirementName='amount.render.seat' - it returns 200 instead of 400; then ListLimits and see the name echoed.
Cause 4: CreateFarm + CreateQueue + CreateBudget, then UpdateBudget with a fixed schedule whose start is after its end - it returns 200 instead of 400.
Cause 5: call SearchWorkers with credentials the emulator does not accept and fleetIds=[] - it answers 400 ValidationException instead of 401 Unauthorized.
