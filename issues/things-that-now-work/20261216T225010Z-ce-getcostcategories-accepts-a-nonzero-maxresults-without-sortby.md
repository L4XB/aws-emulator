Issue-Source: trace-sweep-divergence
Issue-Trace: ce-cost-category-names-previous-month
Issue-Step: task#2
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: ce-cost-category-names-previous-month
Issue-Shape-Id: com.amazonaws.costexplorer#AWSInsightsIndexService
Issue-Key: ce|GetCostCategories|4xx->2xx|$.__type
Issue-Key: ce|GetCostCategories|4xx->2xx|$.message
Issue-Key: ce|GetCostCategories|4xx->2xx|status
Issue-Finder-Service: com.amazonaws.costexplorer#AWSInsightsIndexService
Issue-Trace-Services: com.amazonaws.costexplorer#AWSInsightsIndexService
Issue-Commit: 88832b8d892dd10fdfacbb9ce63c015d952cda8a

# ce GetCostCategories accepts a nonzero MaxResults without SortBy instead of refusing with ValidationException

> _Note: this issue was identified against the code base at commit `88832b8d892dd10fdfacbb9ce63c015d952cda8a`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetCostCategories

## Description
Cause 1 of 1: GetCostCategories does not enforce the MaxResults/SortBy coupling rule, so a request that AWS refuses is served as a successful page.

AWS: Cost Explorer's GetCostCategories accepts MaxResults only when SortBy is also supplied. Smithy: GetCostCategories.MaxResults -> MaxResults (@range min 1) and its member documentation states verbatim "You can use this field only when you specify the SortBy value in the request. If you specify a nonzero MaxResults without SortBy, the request fails with a ValidationException." The recorded response for such a request is HTTP 400 with the awsJson1.1 error shape __type = "ValidationException" and message = "MaxResult parameter is not supported if you don't want to get sorted result, it will return all the results by default." That message is entirely FIXED text for this error class — it interpolates nothing from the request or from service state, so it must be reproduced character for character (note AWS's singular "MaxResult" and the comma splice; both are part of the wording). ValidationException is not in the operation's modeled `errors` list for this service, so its status and code here are grounded in the recorded response rather than the model (recorded behavior only for the error binding; the rule itself is modeled in the member documentation).

Emulator: the request is accepted. Replay shows status 400 expected, 200 returned, with no body at all where the error document belongs: $.__type missing (expected 'ValidationException') and $.message missing (expected the sentence above). The emulator instead returns a normal GetCostCategories result page, applying MaxResults as an unconditional page-size cap.

Why: a client that relies on AWS's behavior is told its request is valid when AWS would reject it. Code paths that exercise the refusal (SDK error handling, retry/branch logic, tests asserting ValidationException) never fire against the emulator, and callers silently receive a truncated, arbitrarily ordered page that AWS would never produce — AWS either refuses, or, when MaxResults is omitted, defaults to returning all results (1000). Any logic written against the emulator will fail the first time it runs against real Cost Explorer.

Fix: the GetCostCategories request validation in the ce service crate's handler — add the cross-member precondition (MaxResults present and nonzero while SortBy is absent/empty) ahead of the page-size application, and have it raise the ValidationException the serializer renders as HTTP 400 with __type "ValidationException" and the fixed message text. The same coupling applies to GetCostCategories' sibling GetDimensionValues/GetTags family, so place the check where it can be shared rather than inline at the page-size cap.

Note: the only other open ce issue on this operation, 20261213T131213Z-ce-getcostcategories-rejects-an-unissued-nextpagetoken-with-emulator.md, covers the NextPageToken refusal wording and does not cover this missing refusal.

Traces: ce-cost-category-names-previous-month#task#2 (the sole member of this divergence cluster).

## Evidence
Fixture ce-cost-category-names-previous-month, step task#2 (operation GetCostCategories, verdict mismatch):
  status: expected 400, got 200
  $.__type: missing (expected 'ValidationException', got None)
  $.message: missing (expected "MaxResult parameter is not supported if you don't want to get sorted result, it will return all the results by default.", got None)
Expected (AWS): HTTP 400, awsJson1.1 error body {"__type": "ValidationException", "message": "MaxResult parameter is not supported if you don't want to get sorted result, it will return all the results by default."} — all fixed text, no request- or state-derived values.
Actual (emulator): HTTP 200 with a normal GetCostCategoriesResponse page; no __type and no message members.
Model grounding: Smithy GetCostCategoriesRequest.MaxResults documentation — "If you specify a nonzero MaxResults without SortBy, the request fails with a ValidationException."

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the wire corpus (replay_wire_corpus).
2. Replay fixture ce-cost-category-names-previous-month, step task#2: POST to the ce endpoint with X-Amz-Target AWSInsightsIndexService.GetCostCategories and a body carrying a valid TimePeriod plus a nonzero MaxResults and NO SortBy member.
3. Observe the emulator answers HTTP 200 with a result page.
4. Expected: HTTP 400 with {"__type":"ValidationException","message":"MaxResult parameter is not supported if you don't want to get sorted result, it will return all the results by default."}.
