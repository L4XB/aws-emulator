Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: agent-discovery.filter-condition-and-value-count-limits-rejected
Issue-Shape-Id: com.amazonaws.agentdiscovery#BelfryGlobalDP
Issue-Key: agent-discovery.filter-condition-and-value-count-limits-rejected|run#17|AssertionError|assert got == ("ValidationException", "$or takes an array of 1-10 objects."), (
Issue-Finder-Service: com.amazonaws.agentdiscovery#BelfryGlobalDP
Issue-Trace-Services: com.amazonaws.agentdiscovery#BelfryGlobalDP
Issue-Commit: ee86367aa4776cf8d64f0c6b36806adc98335da3

# SearchPublicRecords refuses an over-wide $or with non-AWS message wording ($or branch-count bound)

> _Note: this issue was identified against the code base at commit `ee86367aa4776cf8d64f0c6b36806adc98335da3`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
SearchPublicRecords

## Description
One cause in this issue, in SearchPublicRecords' `filters` bound-refusal wording for the agent-discovery service.

Cause 1 of 1: the ValidationException message refusing a `$or` that carries more branches than the documented condition bound is worded by the emulator, not by AWS. Failing check: agent-discovery.filter-condition-and-value-count-limits-rejected.
  AWS: Smithy model services/service-com-amazonaws-agentdiscovery-belfryglobaldp/smithy-model/com-amazonaws-agentdiscovery-belfryglobaldp.json — smithy_query(query="doc", shape="SearchPublicRecordsRequest", member="filters") documents the grammar and its limits: "`$eq`, `$ne` and `$in` on a field, with `$and` or `$or` over single-condition objects, never nested ... Limits, the same ones Agent Registry applies: at most 10 conditions, `$in` takes 1-25 values, values are strings of 1-512 characters, and `{}` is invalid. A `document` can't carry `@length`, so the service enforces these and answers a filter past them with a ValidationException, as Agent Registry does." The refusal is a 400 ValidationException (errorCode INVALID_ARGUMENT) whose message for this class is worded: "<operator> takes an array of <min>-<max> objects." — the FIXED text is "takes an array of", "-" and " objects."; the VARIABLE parts are the operator token the request used ($or or $and) and the documented bounds (1 and 10). There is NO `filters: ` member prefix, no "single-condition" qualifier and NO received-count suffix.
  Emulator: same status 400 and same error code, but the message is "filters: $or takes between 1 and 10 single-condition objects, got 11." — it prefixes the member name, re-words "takes an array of 1-10 objects" as "takes between 1 and 10 single-condition objects", and appends the count received.
  Why: the message is part of the contract for an error class. A client that matches, logs or surfaces the refusal reason sees text AWS never emits, so parsers keyed on AWS's wording mis-handle the refusal and any test or support tooling asserting AWS's wording fails against the emulator. The arity itself is enforced at the right bound (10 accepted, 11 refused), so the defect is purely the serialized message.
  Fix: SearchPublicRecords' validation/refusal formatting — the `filter_refusal` helper (which prepends "filters: ") and the `branches` bound message must emit AWS's wording for this rule, without the member prefix and without the received count.
  Traces: agent-discovery.filter-condition-and-value-count-limits-rejected; emulator source of the wording: services/service-com-amazonaws-agentdiscovery-belfryglobaldp/src/ops/search_public_records.rs lines ~271-276 (`filter_refusal`) and ~496-501 (`branches`).

Related: open issue 20261217T035332Z-agent-discovery-searchpublicrecords-filter-bounds-refusals-use-non-aws-wording.md names the SAME formatter for the `$in` value-count rule ($.message "$in on 'identifier' takes an array of 1-25 values."), but does not carry this check's replay key or the `$or` branch-count message, so this one is filed separately. Fixing the formatter so every bound rule emits AWS's per-rule wording closes both.

## Evidence
Behavioral replay, suite simparity-behavioral-aws-v1, check agent-discovery.filter-condition-and-value-count-limits-rejected, verdict mismatch (agent-discovery 2/3, 1 failed):

  AssertionError: an $or of 11 conditions was refused with ('ValidationException', 'filters: $or takes between 1 and 10 single-condition objects, got 11.')
  assert got == ("ValidationException", "$or takes an array of 1-10 objects.")

Expected (code, message): ("ValidationException", "$or takes an array of 1-10 objects.")
Actual   (code, message): ("ValidationException", "filters: $or takes between 1 and 10 single-condition objects, got 11.")
HTTP status and error code agree (400 / ValidationException); only $.message diverges.

The check reached this assertion after confirming that an $or of exactly 10 conditions IS admitted and filters like its narrower equivalent, so the bound value is right and only the refusal message is wrong. The check aborts at this assertion, so its later assertion on the `$in` 26-value message ("$in on 'domain' takes an array of 1-25 values.") is not reached — that sibling rule flows through the same `filter_refusal`/`in_operands` formatter and is the subject of the related open issue cited above.

Model citation: smithy_query(query="doc", shape="SearchPublicRecordsRequest", member="filters") on services/service-com-amazonaws-agentdiscovery-belfryglobaldp/smithy-model/com-amazonaws-agentdiscovery-belfryglobaldp.json — "at most 10 conditions ... answers a filter past them with a ValidationException".

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the behavioral suite check agent-discovery.filter-condition-and-value-count-limits-rejected (service agent-discovery, region us-east-1).
2. Call SearchPublicRecords with maxResults=100 and a `filters` document of the form {"$or": [ ...11 single-condition objects... ]} — one more branch than the documented maximum of 10 conditions (e.g. two {"recordType": {"$eq": <a type the unfiltered search returns>}} conditions plus nine {"domain": {"$eq": "absent-<n>.invalid"}} conditions).
3. Expected: HTTP 400 ValidationException whose Error.Message is "$or takes an array of 1-10 objects."
4. Actual: HTTP 400 ValidationException whose Error.Message is "filters: $or takes between 1 and 10 single-condition objects, got 11."
5. Control (passes today): the same request with exactly 10 branches is admitted and returns the same records as the equivalent narrower filter, so only the refusal message diverges.
