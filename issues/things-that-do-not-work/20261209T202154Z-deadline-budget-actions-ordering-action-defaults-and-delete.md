Issue-Source: trace-sweep-divergence
Issue-Trace: deadline-queue-budget-lifecycle
Issue-Step: task#4
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: deadline-queue-budget-lifecycle
Issue-Shape-Id: com.amazonaws.deadline#Deadline
Issue-Key: deadline|GetBudget|2xx->2xx|$.actions[*]
Issue-Key: deadline|GetBudget|2xx->2xx|$.arn
Issue-Key: deadline|GetBudget|4xx->2xx|$.message
Issue-Key: deadline|GetBudget|4xx->2xx|$.resourceId
Issue-Key: deadline|GetBudget|4xx->2xx|$.resourceType
Issue-Key: deadline|GetBudget|4xx->2xx|$headers.x-amzn-errortype
Issue-Key: deadline|GetBudget|4xx->2xx|status
Issue-Key: deadline|ListBudgets|2xx->2xx|$.budgets[*]
Issue-Commit: ac8c51a0194ad48869d0c02e9625331baa973d48

# deadline budget actions ordering, action defaults and delete are wrong

> _Note: this issue was identified against the code base at commit `ac8c51a0194ad48869d0c02e9625331baa973d48`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetBudget

## Description
Four failing clusters on the budget lifecycle. All four must be closed.

Cause 1 of 4: GetBudget returns the budget's actions in the wrong order and omits each action's default description.
AWS: Smithy GetBudget output declares actions (ResponseBudgetActionList, required, @length 0..10). AWS returns the actions ordered by thresholdPercentage ascending, and every ResponseBudgetAction carries a `description` - the Description member whose model @default is the empty string, so an action created without one reports description "" rather than no member at all.
Emulator: returns the actions in creation order (the 80% action first, the 100% action second is expected; the emulator returns 100% at index 1 only after returning 80% at index 0 - i.e. a different order than the recording's threshold ordering) and omits `description` from the action that was created without one.
Why: a client rendering a budget's escalation ladder shows the thresholds out of order, and code reading action['description'] gets a KeyError on actions that were created without a description instead of the empty string.
Fix: GetBudget's actions serializer - order by thresholdPercentage and apply the Description @default of "".
Traces: deadline-queue-budget-lifecycle#task#4.

Cause 2 of 4: the same missing default description on an action added by UpdateBudget.
AWS: an action supplied through actionsToAdd without a description is read back with description "".
Emulator: that action is returned with no description member.
Why: as cause 1 - read-back of an added action is not shaped like AWS's.
Fix: the same actions serializer, applied to actions added through UpdateBudget.
Traces: deadline-queue-budget-lifecycle#task#8.

Cause 3 of 4: DeleteBudget does not delete - GetBudget still answers 200 for a deleted budget.
AWS: Smithy GetBudget models ResourceNotFoundException (httpError 404) with required members message, resourceId and resourceType. After DeleteBudget succeeds, GetBudget on that budgetId answers HTTP 404, x-amzn-errortype ResourceNotFoundException, resourceType 'Budget', resourceId '<budgetId>' and message 'Resource of type Budget with id <budgetId> does not exist.' - fixed text 'Resource of type ', ' with id ', ' does not exist.'; the type name 'Budget' and the budgetId come from the request.
Emulator: answers HTTP 200 with the budget body, with no message/resourceType/resourceId and no errortype header.
Why: a delete that reads back as present breaks every delete-then-verify flow; a client cannot tell a deleted budget from a live one and will keep acting on a budget AWS has removed.
Fix: DeleteBudget's state mutation (actually remove the budget) and GetBudget's lookup path (raise the modeled ResourceNotFoundException).
Traces: deadline-queue-budget-lifecycle#task#11.

Cause 4 of 4: ListBudgets still enumerates the deleted budget.
AWS: after DeleteBudget the budget is gone from ListBudgets - for a farm whose only budget was deleted, budgets is the empty list.
Emulator: returns the deleted budget as budgets[0], complete with its updated displayName and timestamps.
Why: the same stale state surfaces through the listing, so an enumerating client (console, cleanup job, cost report) sees a resource that no longer exists.
Fix: the same DeleteBudget state mutation; ListBudgets reads whatever the state still holds.
Traces: deadline-queue-budget-lifecycle#task#12.

## Evidence
Cause 1 - deadline-queue-budget-lifecycle#task#4 (GetBudget, 200 vs 200):
  expected $.actions[0] == {'type': 'STOP_SCHEDULING_AND_CANCEL_TASKS', 'thresholdPercentage': 100.0, 'description': ''} and $.actions[1] == {'type': 'STOP_SCHEDULING_AND_COMPLETE_TASKS', 'thresholdPercentage': 80.0, 'description': 'finish running work'}
  actual   $.actions[0] == {'type': 'STOP_SCHEDULING_AND_COMPLETE_TASKS', 'thresholdPercentage': 80.0, 'description': 'finish running work'} and $.actions[1] == {'type': 'STOP_SCHEDULING_AND_CANCEL_TASKS', 'thresholdPercentage': 100.0} (no description)
  plus $.arn missing.
Cause 2 - ...#task#8 (GetBudget): $.actions[1] expected {'type': 'STOP_SCHEDULING_AND_CANCEL_TASKS', 'thresholdPercentage': 95.0, 'description': ''}, got the same action with no 'description' member; $.arn missing.
Cause 3 - ...#task#11 (GetBudget after DeleteBudget):
  expected status 404, $.message 'Resource of type Budget with id <budgetId> does not exist.', $.resourceType 'Budget', $.resourceId '<budgetId>', x-amzn-errortype present
  actual   status 200, none of those members present
  (recording's budgetId: budget-df2bb21125bfcd7c4b09f9e2e6782568 - a per-run value filling the template)
Cause 4 - ...#task#12 (ListBudgets after DeleteBudget): $.budgets[0] expected None (empty list), got the deleted budget {'budgetId': ..., 'status': 'ACTIVE', 'displayName': ..., 'approximateDollarLimit': 40.0, ...}.

## Steps to Reproduce
Boot the emulator and replay deadline-queue-budget-lifecycle.
Causes 1-2: CreateFarm + CreateQueue, CreateBudget with two actions (80% STOP_SCHEDULING_AND_COMPLETE_TASKS with a description, 100% STOP_SCHEDULING_AND_CANCEL_TASKS with none), GetBudget - the actions come back in creation order and the description-less action has no `description`; then UpdateBudget actionsToAdd a 95% action with no description and GetBudget again.
Causes 3-4: DeleteBudget, then GetBudget (returns 200 instead of 404 ResourceNotFoundException) and ListBudgets (still lists the budget instead of returning an empty list).
