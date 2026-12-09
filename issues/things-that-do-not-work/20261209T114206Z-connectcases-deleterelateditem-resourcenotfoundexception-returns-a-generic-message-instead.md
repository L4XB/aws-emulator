Issue-Source: trace-sweep-divergence
Issue-Trace: connectcases-related-item-comment-and-custom
Issue-Step: task#9
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: connectcases-related-item-comment-and-custom connectcases-related-item-crud-and-search
Issue-Shape-Id: com.amazonaws.connectcases#AmazonConnectCases
Issue-Key: connectcases|DeleteRelatedItem|4xx->4xx|$.message
Issue-Commit: dd178cfefd033fb2abfbb5e5385601d1d190e8a2

# connectcases DeleteRelatedItem ResourceNotFoundException returns a generic message instead of naming the missing related-item

> _Note: this issue was identified against the code base at commit `dd178cfefd033fb2abfbb5e5385601d1d190e8a2`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DeleteRelatedItem

## Description
Cause 1 of 1: DeleteRelatedItem on a related-item id that does not exist in the case returns the correct HTTP status and error shape, but the exception's `message` is a fixed generic string rather than AWS's resource-specific sentence.

AWS: Smithy (com.amazonaws.connectcases) — DeleteRelatedItem is DELETE /domains/{domainId}/cases/{caseId}/related-items/{relatedItemId} and models ResourceNotFoundException (errorKind client, httpError 404), whose required members are `message`, `resourceId` and `resourceType`. The model documents the shape but not the message text, so the message requirement is recorded behavior only: the recording shows 404 ResourceNotFoundException with message "A related-item with id '<relatedItemId>' could not be found." The fixed text of that template is "A related-item with id '" ... "' could not be found."; the only variable part is the related-item id, which is taken verbatim from the request's {relatedItemId} path label (in the recorded step it happened to be 796af174-fa50-410b-8767-765a968020c1 — that value is an example, not part of the requirement).

Emulator: replies 404 with ResourceNotFoundException but message 'Requested resource not found.' — a constant string that names neither the resource kind (related-item) nor the id that was not found, for any missing related-item id.

Why: a client that relies on AWS's behavior loses the identity of the failing resource. ConnectCases callers delete related items in batches (comment and custom related items for a case) and parse or log the exception message to report which related-item id was rejected; retry/reconcile logic that matches the documented sentence, and operators reading the message, cannot distinguish a missing related-item from any other missing ConnectCases resource because every not-found path yields the same text. Tests written against AWS that assert on the message fail against the emulator even though the status and shape are right.

Fix: the DeleteRelatedItem handler's not-found error construction in the connectcases service crate — the point where the related-item lookup against case state misses and the ResourceNotFoundException is built. It must format the message from the requested related-item id instead of emitting a shared generic constant, and keep `resourceId`/`resourceType` consistent with it.

Traces: connectcases-related-item-comment-and-custom#task#9 (representative) and connectcases-related-item-crud-and-search#task#9 — same divergence_key service=connectcases|DeleteRelatedItem|status=404->404|keys=$.message.

## Evidence
Step connectcases-related-item-comment-and-custom#task#9 (DeleteRelatedItem), verdict=mismatch, expected_status=404, actual_status=404.
Diverging JSON member: $.message (value_mismatch).
  Expected (AWS recording): "A related-item with id '796af174-fa50-410b-8767-765a968020c1' could not be found."
  Actual (emulator):        "Requested resource not found."
Fixed text that is the requirement: "A related-item with id '" + <relatedItemId from the request path> + "' could not be found."
Variable part: the related-item id, taken from the request's {relatedItemId} path label (the uuid above is one run's value).
Status (404) and error code (ResourceNotFoundException) match; only the message diverges.
Cluster affected_count=2: connectcases-related-item-comment-and-custom#task#9, connectcases-related-item-crud-and-search#task#9.
Smithy citation: DeleteRelatedItem errors include ResourceNotFoundException (httpError 404, client) with required members message/resourceId/resourceType.

## Steps to Reproduce
1. git_clone() and boot the emulator built from the checkout.
2. Replay fixture connectcases-related-item-comment-and-custom, step task#9 (also reproducible with connectcases-related-item-crud-and-search, step task#9).
3. The step issues DELETE /domains/{domainId}/cases/{caseId}/related-items/{relatedItemId} for a related-item id that is not present on the case.
4. Observe the response is 404 ResourceNotFoundException, then compare the `message` member: the emulator returns 'Requested resource not found.' where AWS returns "A related-item with id '<relatedItemId>' could not be found." with the id echoed from the request path.
5. Re-run both listed fixture steps to confirm a fix; both must match on $.message.
