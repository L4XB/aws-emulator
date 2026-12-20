Issue-Source: trace-sweep-divergence
Issue-Trace: license-manager-license-configuration-request-validation
Issue-Step: task#3
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: license-manager-license-configuration-request-validation
Issue-Shape-Id: com.amazonaws.licensemanager#AWSLicenseManager
Issue-Key: license-manager|ListResourceInventory|2xx->2xx|$.NextToken
Issue-Key: license-manager|ListResourceInventory|4xx->4xx|$.Message
Issue-Finder-Service: com.amazonaws.licensemanager#AWSLicenseManager
Issue-Trace-Services: com.amazonaws.licensemanager#AWSLicenseManager
Issue-Commit: a3e9c0493e9edd623fc4badff8bebb88e358f15b

# license-manager ListResourceInventory omits NextToken and authors its own invalid-filter-key refusal message

> _Note: this issue was identified against the code base at commit `a3e9c0493e9edd623fc4badff8bebb88e358f15b`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListResourceInventory

## Description
License Manager's ListResourceInventory diverges from AWS in two independent ways: it drops the pagination token from a truncated success response, and it refuses an unsupported filter name with an emulator-authored message instead of AWS's wording. Both causes live in the same operation and must both be closed.

Cause 1 of 2 - ListResourceInventory success response has no NextToken member (fixture license-manager-license-configuration-request-validation, step task#3).
AWS: Smithy (services/service-com-amazonaws-licensemanager-awslicensemanager) models ListResourceInventoryResponse with members ResourceInventoryList (ResourceInventoryList) and NextToken (String, documented "Token for the next set of results."), and ListResourceInventoryRequest accepts MaxResults (BoxInteger) and NextToken (String). The operation is a paginated list: when the inventory page returned is bounded by MaxResults and more results remain, AWS returns a NextToken in the response body that the caller passes back as the request's NextToken to retrieve the following page. The recording for this step shows the response body carrying a NextToken value (asserted shape-only, as the token is an opaque, per-run continuation value and not a fixed string).
Emulator: HTTP 200 is returned, but $.NextToken is absent from the response body entirely (replay detail: "$.NextToken: missing (expected '<shaped-not-asserted>', got None)"). The emulator serializes only ResourceInventoryList, with no continuation token, so from a client's point of view the first page is always the last page.
Why: a client paginating ListResourceInventory (the AWS SDK paginators, the CLI's automatic paging, or any hand-written do/while on NextToken) terminates after the first page and silently sees a truncated inventory. There is no error to notice, so callers under-report resources and any logic that reconciles inventory against expectation (quota checks, license-count reconciliation) computes on a short list. It is a silent-wrong-answer failure, not a visible one.
Fix: the ListResourceInventory handler and its output serializer - the handler must slice the inventory list against the request's MaxResults/NextToken and emit an opaque continuation token in the response's NextToken member whenever the state holds more entries than the page it returned (and omit the member only when the page is the final one); the serializer must carry that member on the wire.
Traces: license-manager-license-configuration-request-validation#task#3.

Cause 2 of 2 - the invalid-filter-key refusal message is emulator-authored (fixture license-manager-license-configuration-request-validation, step task#21).
AWS: recorded behavior only for the exact text - the model documents InventoryFilter.Name only as "Name of the filter." and lists no enumerated value set, and ListResourceInventory models InvalidParameterValueException (client error, HTTP 400, "One or more parameter values are not valid.") with a single Message member. The recording shows that supplying an unsupported InventoryFilter.Name is refused with HTTP 400 and the message "Invalid filter key: bogus_name". Reading that as a template: the fixed text is "Invalid filter key: " and the variable part is the rejected filter name copied verbatim from the request's Filters[].Name - here "bogus_name", which is this recording's request value and is NOT part of the requirement. The status (400) and the error class (InvalidParameterValueException) already match; only the message text diverges.
Emulator: returns HTTP 400 with Message "bogus_name is not a supported filter." (replay detail: "$.Message: value_mismatch (expected 'Invalid filter key: bogus_name', got 'bogus_name is not a supported filter.')"). The emulator has invented its own sentence shape - the rejected name leads the message and the fixed text is "... is not a supported filter." - rather than AWS's "Invalid filter key: <name>".
Why: the message is a requirement of the error, and clients consume it. Callers that surface API failures to operators show wording no AWS runbook or log search matches, and test suites or log-scrapers that assert on the documented "Invalid filter key:" prefix pass against AWS and fail against the emulator (or the reverse), so the emulator is not substitutable for AWS in validation tests of filter handling.
Fix: the ListResourceInventory input validation - where an unrecognised InventoryFilter.Name is rejected, construct the InvalidParameterValueException message as the fixed text "Invalid filter key: " followed by the offending name taken from the request, instead of the locally worded sentence.
Traces: license-manager-license-configuration-request-validation#task#21.

Related open issues (neither covers this operation): 20261217T022435Z-license-manager-listtagsforresource-refusal-message-is-emulator-authored.md and 20261219T084523Z-license-manager-updatelicenseassetgroup-refusal-message-for-a-usage-dimension-change.md are the same family of emulator-authored refusal text, but for ListTagsForResource and UpdateLicenseAssetGroup respectively; 20261219T131134Z-license-manager-mints-license-asset-group-and-license.md covers ARN minting. Cause 2 here is a third, distinct call site.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the booted emulator (emulator_up=true, /__admin/health 200):

Cause 1 - divergence_key service=license-manager|ListResourceInventory|status=200->200|keys=$.NextToken
  fixture_id: license-manager-license-configuration-request-validation, step_key: task#3
  verdict: mismatch; expected_status 200, actual_status 200
  detail: $.NextToken: missing (expected '<shaped-not-asserted>', got None)
  Expected: response body contains a NextToken string (opaque continuation token, shape-asserted).
  Actual:   response body has no NextToken member at all.

Cause 2 - divergence_key service=license-manager|ListResourceInventory|status=400->400|keys=$.Message
  fixture_id: license-manager-license-configuration-request-validation, step_key: task#21
  verdict: mismatch; expected_status 400, actual_status 400
  detail: $.Message: value_mismatch (expected 'Invalid filter key: bogus_name', got 'bogus_name is not a supported filter.')
  Expected message template: fixed text "Invalid filter key: " + the request's rejected Filters[].Name.
  Actual message template:   the rejected name + fixed text " is not a supported filter."

Model evidence (smithy_query on services/service-com-amazonaws-licensemanager-awslicensemanager/smithy-model/com-amazonaws-licensemanager-awslicensemanager.json):
  ListResourceInventory input {MaxResults: BoxInteger, NextToken: String, Filters: InventoryFilterList}, output {ResourceInventoryList, NextToken: String "Token for the next set of results."}
  errors include InvalidParameterValueException (client, httpError 400, "One or more parameter values are not valid.", members {Message})
  InventoryFilter {Name: String required "Name of the filter.", Condition: InventoryFilterCondition required, Value: String} - no enumerated Name values in the model.

## Steps to Reproduce
1. git clone the repo and boot the emulator built from it; confirm /__admin/health answers 200.
2. Replay fixture license-manager-license-configuration-request-validation from trace set simparity-wire-aws-v1.
3. Cause 1 - at step task#3, call license-manager ListResourceInventory with a MaxResults that bounds the page below the number of inventory entries the fixture's earlier steps created. Observe HTTP 200 whose body contains ResourceInventoryList but no NextToken member; AWS returns a NextToken there so the next page can be fetched. Re-issuing the call with that token is impossible against the emulator.
4. Cause 2 - at step task#21, call ListResourceInventory with Filters=[{Name: <an unsupported filter name>, Condition: EQUALS, Value: <any>}]. Observe HTTP 400 / InvalidParameterValueException whose Message is "<name> is not a supported filter." instead of AWS's "Invalid filter key: <name>".
5. Both steps report verdict=mismatch with the expected/actual bodies above.
