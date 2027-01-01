Issue-Source: trace-sweep-divergence
Issue-Trace: connectcases-batch-create-related-item-custom-entity-length-bound
Issue-Step: task#5
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: connectcases-batch-create-related-item-custom-entity-length-bound connectcases-case-batch-and-search-request-bounds connectcases-batch-related-item-custom-string-length connectcases-search-cases-filter-string-value-length-bound connectcases-field-option-filter-and-event-field-bounds connectcases-layout-field-group-entry-bound
Issue-Shape-Id: com.amazonaws.connectcases#AmazonConnectCases
Issue-Key: connectcases|BatchCreateRelatedItem|4xx->2xx|$.message
Issue-Key: connectcases|BatchCreateRelatedItem|4xx->2xx|$headers.x-amzn-errortype
Issue-Key: connectcases|BatchCreateRelatedItem|4xx->2xx|status
Issue-Key: connectcases|CreateRelatedItem|4xx->2xx|$.message
Issue-Key: connectcases|CreateRelatedItem|4xx->2xx|$headers.x-amzn-errortype
Issue-Key: connectcases|CreateRelatedItem|4xx->2xx|status
Issue-Key: connectcases|SearchCases|4xx->2xx|$.message
Issue-Key: connectcases|SearchCases|4xx->2xx|$headers.x-amzn-errortype
Issue-Key: connectcases|SearchCases|4xx->2xx|status
Issue-Key: connectcases|PutCaseEventConfiguration|4xx->2xx|$
Issue-Key: connectcases|PutCaseEventConfiguration|4xx->2xx|$headers.x-amzn-errortype
Issue-Key: connectcases|PutCaseEventConfiguration|4xx->2xx|status
Issue-Key: connectcases|CreateLayout|4xx->2xx|$.message
Issue-Key: connectcases|CreateLayout|4xx->2xx|$headers.x-amzn-errortype
Issue-Key: connectcases|CreateLayout|4xx->2xx|status
Issue-Key: connectcases|ListLayouts|2xx->2xx|$.layouts[*]
Issue-Key: connectcases|BatchUpdateCase|2xx->2xx|$.failedCases[*]
Issue-Key: connectcases|BatchUpdateCase|2xx->2xx|$.successfulCases[*]
Issue-Finder-Service: com.amazonaws.connectcases#AmazonConnectCases
Issue-Trace-Services: com.amazonaws.connectcases#AmazonConnectCases
Issue-Commit: a74c505fafff94081c81e6321dc364648947eb45

# connectcases: request-body and field-bound validation missing, so invalid requests are accepted with 200

> _Note: this issue was identified against the code base at commit `a74c505fafff94081c81e6321dc364648947eb45`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
BatchCreateRelatedItem, CreateRelatedItem, SearchCases, PutCaseEventConfiguration, CreateLayout, ListLayouts, BatchUpdateCase

## Description
Seven net-new root causes in the Amazon Connect Cases emulator, all of them the SAME class of defect: a request that AWS refuses (or refuses per batch entry) because it breaches a modeled or documented bound is instead ACCEPTED, so the call returns HTTP 200 with a success body and the emulator's state gains a resource or a field value AWS would never have created. Each cause is a different operation's validation and must be closed separately.

Cause 1 of 7 - BatchCreateRelatedItem: custom related-item content breaching a request-body constraint is accepted.
AWS: Smithy: BatchCreateRelatedItem.content -> RelatedItemInputContent (union, required); its `custom` member -> CustomInputContent.fields -> FieldValueList @length min 1 max 50, whose FieldValue.id is @length min 1 max 500 and whose FieldValue.value -> FieldValueUnion.stringValue is @length max 4100; cases -> BatchCreateRelatedItemIdentifierList @length min 1 max 100; modeled error ValidationException (client, httpError 400). A request whose custom content breaches one of those body-level constraints is refused whole, before any related item is attached, with HTTP 400, an x-amzn-errortype error header and the message `Invalid request body` - the entire string is fixed text and interpolates nothing. Recorded response: HTTP 400 with exactly that message.
Emulator: HTTP 200 with a normal BatchCreateRelatedItem success body; no `message` member and no x-amzn-errortype header at all, and the related items are created.
Why: a client that sends an over-long custom entity gets a success it must then reconcile - the SDK raises no ValidationException, the caller believes the related items were attached under the values it sent, and the emulator's domain now holds related-item content no AWS region would store. Every later read of that case diverges too.
Fix: the BatchCreateRelatedItem handler's request-body validation - the constraint enforcement over the RelatedItemInputContent union's `custom` member must run before the handler mutates state and must emit the body-level 400.
Traces: connectcases-batch-create-related-item-custom-entity-length-bound#task#5 (representative); also connectcases-case-batch-and-search-request-bounds#task#7 and #task#8.

Cause 2 of 7 - CreateRelatedItem: a custom-content field identifier longer than its 500-character bound is accepted.
AWS: Smithy: CreateRelatedItem.content -> RelatedItemInputContent, required; custom -> CustomInputContent.fields -> FieldValueList, FieldValue.id -> FieldId @length min 1 max 500; modeled error ValidationException (client, httpError 400). A value past that 500-character bound is refused with HTTP 400, an x-amzn-errortype header and the constraint message `Member must have length less than or equal to 500` - the whole string is fixed text for this constraint class, with the limit (500) taken from the breached @length max. Recorded response: HTTP 400 with that message. Hypothesis: the breached member is the custom content's FieldValue.id, that being the only 500-bounded member reachable from this request body; the requirement - refuse with 400 and this constraint message - does not depend on which of them it is.
Emulator: HTTP 200 with a CreateRelatedItem success body (relatedItemId/relatedItemArn); no message, no error header, and the related item is persisted.
Why: the client gets a related item id for content AWS would have rejected, so the bound is unenforceable in the emulator and code paths that exist only to handle the 400 are never exercised.
Fix: the CreateRelatedItem handler's input validation (length enforcement on the custom content's field identifiers) must reject before persisting.
Traces: connectcases-batch-related-item-custom-string-length#task#8.

Cause 3 of 7 - SearchCases: a `contains` filter value longer than 255 characters is accepted.
AWS: Smithy: SearchCases.filter -> CaseFilter -> FieldFilter.contains -> FieldValue.value -> FieldValueUnion.stringValue @length max 4100 - the model does NOT state the 255 limit, so this is recorded behavior only: AWS refuses a `contains` filter value longer than 255 characters with HTTP 400, an x-amzn-errortype error header and the message `Contains filter values must be 255 characters or fewer.` The entire message is fixed text; the 255 is the documented limit, not a value from the request.
Emulator: HTTP 200 with a SearchCases result body; no message and no error header, the filter simply matching nothing.
Why: a client that builds a `contains` filter from user input relies on the 400 to tell it the term is too long. Against the emulator it gets an empty, successful result set instead, which is indistinguishable from "no cases matched" - a silently wrong answer rather than an error.
Fix: the SearchCases handler's filter validation (the FieldFilter `contains` branch) must enforce the 255-character bound and raise ValidationException.
Traces: connectcases-case-batch-and-search-request-bounds#task#12 (representative); the same cause also fails #task#13, #task#14 and connectcases-search-cases-filter-string-value-length-bound#task#5, #task#6, #task#7.

Cause 4 of 7 - PutCaseEventConfiguration: field ids that do not exist in the domain are accepted.
AWS: Smithy: PutCaseEventConfiguration.eventBridge -> EventBridgeConfiguration (required) -> includedData -> EventIncludedData.caseData -> CaseEventIncludedData.fields -> FieldIdentifierList @length max 400, required; modeled error ValidationException (client, httpError 400). Every field identifier named in caseData.fields must resolve to a field of the domain; one that does not is refused with HTTP 400, an x-amzn-errortype error header and the message `The following field IDs provided in CaseEventFieldIds do not exist: <fieldId>` - fixed text `The following field IDs provided in CaseEventFieldIds do not exist: ` followed by the offending field identifiers taken from the request (semicolon-separated when more than one).
Emulator: HTTP 200 with an EMPTY body and no error header, and the configuration is stored naming fields that do not exist.
Why: the operation is how a caller wires the case event stream, so accepting unknown field ids means a configuration that can never emit the data it names is reported as installed; the client never learns its field id was wrong.
Fix: the PutCaseEventConfiguration handler's validation must resolve caseData.fields against the domain's fields before writing the configuration to state.
Traces: connectcases-field-option-filter-and-event-field-bounds#task#7.

Cause 5 of 7 - CreateLayout: a layout whose content names the same field id twice is accepted.
AWS: Smithy: CreateLayout.content -> LayoutContent (union, required) -> basic -> BasicLayout.topPanel/moreInfo -> LayoutSections.sections @length max 1 -> FieldGroup.fields -> FieldList @length max 220, required; modeled error ValidationException (client, httpError 400). A field identifier appearing more than once across the layout's content is refused with HTTP 400, an x-amzn-errortype error header and the message `The following field IDs were provided more than once in content: <fieldId>` - fixed text `The following field IDs were provided more than once in content: ` followed by the duplicated field ids from the request (the recording's `summary` is one request's value, not part of the template).
Emulator: HTTP 200 with a CreateLayout success body (layoutId/layoutArn); no message, no error header, and the invalid layout is persisted.
Why: the client receives a layout id for a layout AWS refuses, and the duplicate-field layout then shows up in every later read of the domain (see Cause 6).
Fix: the CreateLayout handler's content validation must detect duplicate field identifiers across topPanel and moreInfo before persisting the layout.
Traces: connectcases-layout-field-group-entry-bound#task#4.

Cause 6 of 7 - ListLayouts returns the layout AWS refused instead of the accepted one.
AWS: Smithy: ListLayouts output layouts -> LayoutSummaryList, required, each LayoutSummary carrying layoutId/layoutArn/name (all required). ListLayouts enumerates exactly the layouts that exist in the domain - that is, only layouts whose CreateLayout call succeeded. In the recording the domain holds one layout, the one created by the request AWS accepted, and layouts[0] is that layout's summary.
Emulator: layouts[0] is the summary of the layout created by the request AWS REFUSES (the duplicate-field-id content of Cause 5), so the enumeration advertises a layout no AWS region would hold, with a different layoutId, layoutArn and name.
Why: a client that lists layouts to pick one to attach to a template is offered an invalid layout, and the layout it actually created successfully is not where it expects it. (The layout ids and the generated names in the recording are per-run values; the requirement is that the enumeration contains only layouts AWS would have created.)
Fix: the layout state - once CreateLayout rejects duplicate-field content (Cause 5), nothing persists for it, and ListLayouts enumerates from that state - so this cause is closed by making ListLayouts reflect only accepted layouts; verify it separately, since a fix to Cause 5 that leaves already-written state or ListLayouts' own filtering alone will not close it.
Traces: connectcases-layout-field-group-entry-bound#task#7.

Cause 7 of 7 - BatchUpdateCase: an invalid customerId is applied instead of being reported in failedCases.
AWS: Smithy: BatchUpdateCase.customerId -> CustomerProfileArn @length min 1 max 500, pattern ^[a-zA-Z0-9/_\-:.]+$; output successfulCases -> BatchUpdateCaseSuccessEntryList (required) and failedCases -> BatchUpdateCaseErrorEntryList (required), each BatchUpdateCaseErrorEntry carrying caseIdentifier, errorCode and errorMessage (all required). A batch entry whose customer identifier is not a valid value for the field does not fail the call: it returns HTTP 200, the case is NOT updated, successfulCases does not contain it, and failedCases carries an entry for it whose errorCode is `VALIDATION_ERROR` and whose errorMessage is `Invalid value for field: <fieldId>.` - fixed text `Invalid value for field: ` plus the field id from the request plus a trailing `.` (the recording's field id is `customer_id`).
Emulator: HTTP 200 with the case in successfulCases and failedCases empty - the invalid customer identifier is written to the case, which is then visible on GetCase.
Why: a client that reads failedCases to find out which entries were rejected sees none, concludes every case was updated, and carries on against a case whose customer_id AWS would have refused. Partial-failure handling - the whole reason BatchUpdateCase returns 200 with two lists - is never exercised. Related but distinct: the open issue `connectcases__customer-profiles: CreateCase accepts a customer_id whose Customer Profiles profile has been deleted instead of refusing it with Validat...` covers CreateCase, not this batch path, and does not carry this replay key.
Fix: the BatchUpdateCase handler's per-entry validation must validate customerId for each entry and route a rejected entry into failedCases (with the VALIDATION_ERROR code and the message template above) instead of applying it.
Traces: connectcases-case-batch-and-search-request-bounds#task#10.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator built from this checkout (emulator_up=true, 323 steps, 26 mismatched).

Cause 1 - connectcases-batch-create-related-item-custom-entity-length-bound#task#5 (BatchCreateRelatedItem), cluster of 3 steps
  status: expected 400, got 200
  $.message: missing (expected 'Invalid request body', got None)
  $headers.x-amzn-errortype: missing (expected a shaped error type, got None)

Cause 2 - connectcases-batch-related-item-custom-string-length#task#8 (CreateRelatedItem)
  status: expected 400, got 200
  $.message: missing (expected 'Member must have length less than or equal to 500', got None)
  $headers.x-amzn-errortype: missing (expected a shaped error type, got None)

Cause 3 - connectcases-case-batch-and-search-request-bounds#task#12 (SearchCases), cluster of 6 steps
  status: expected 400, got 200
  $.message: missing (expected 'Contains filter values must be 255 characters or fewer.', got None)
  $headers.x-amzn-errortype: missing (expected a shaped error type, got None)

Cause 4 - connectcases-field-option-filter-and-event-field-bounds#task#7 (PutCaseEventConfiguration)
  status: expected 400, got 200
  $: empty_body (expected {'message': 'The following field IDs provided in CaseEventFieldIds do not exist: <fieldId>'}, got {})
  $headers.x-amzn-errortype: missing (expected a shaped error type, got None)
  (the recorded field id is a 300-character 'ccc...' probe value from the request; only the prefix is fixed text)

Cause 5 - connectcases-layout-field-group-entry-bound#task#4 (CreateLayout)
  status: expected 400, got 200
  $.message: missing (expected 'The following field IDs were provided more than once in content: summary', got None)
  $headers.x-amzn-errortype: missing (expected a shaped error type, got None)
  ('summary' is the duplicated field id from this request)

Cause 6 - connectcases-layout-field-group-entry-bound#task#7 (ListLayouts)
  $.layouts[0]: expected the summary of the accepted layout (name 'sim2real-probe-cc-fgok-...'), got the summary of the layout whose content duplicates a field id (name 'sim2real-probe-cc-fgdup-...')
  (layoutId/layoutArn/name values are per-run; the requirement is that the refused layout is absent)

Cause 7 - connectcases-case-batch-and-search-request-bounds#task#10 (BatchUpdateCase)
  $.failedCases[0]: missing (expected {'caseIdentifier': {'caseId': <caseId>}, 'errorCode': 'VALIDATION_ERROR', 'errorMessage': 'Invalid value for field: customer_id.'}, got None)
  $.successfulCases[0]: extra (expected None, got {'caseIdentifier': {'caseId': <caseId>}})
  (the case id is this run's value; errorCode and the message template are the requirement)

## Steps to Reproduce
Common setup (as the fixtures do): CreateDomain, poll GetDomain until domainStatus is 'Active', CreateField(s) and CreateTemplate(status='Active'), then CreateCase to obtain a case id.

Cause 1: replay fixture connectcases-batch-create-related-item-custom-entity-length-bound, step task#5 - call BatchCreateRelatedItem(domainId, cases=[{caseIdentifier:{caseId}}], content={custom:{fields:[...]}}) with a custom entity that breaches the body constraint. Expect HTTP 400 with message 'Invalid request body'; the emulator answers 200.

Cause 2: replay connectcases-batch-related-item-custom-string-length, step task#8 - call CreateRelatedItem(domainId, caseId, type='Custom', content={custom:{fields:[{id:<a 501-character identifier>, value:{stringValue:'x'}}]}}). Expect 400 'Member must have length less than or equal to 500'; the emulator answers 200 with a relatedItemId.

Cause 3: replay connectcases-case-batch-and-search-request-bounds, step task#12 - call SearchCases(domainId, filter={field:{contains:{id:<fieldId>, value:{stringValue:<256 characters>}}}}). Expect 400 'Contains filter values must be 255 characters or fewer.'; the emulator answers 200 with an empty result set.

Cause 4: replay connectcases-field-option-filter-and-event-field-bounds, step task#7 - call PutCaseEventConfiguration(domainId, eventBridge={enabled:true, includedData:{caseData:{fields:[{id:<a field id that does not exist in the domain>}]}}}). Expect 400 'The following field IDs provided in CaseEventFieldIds do not exist: <fieldId>'; the emulator answers 200 with an empty body.

Cause 5: replay connectcases-layout-field-group-entry-bound, step task#4 - call CreateLayout(domainId, name, content={basic:{topPanel:{sections:[{fieldGroup:{fields:[{id:'summary'},{id:'summary'}]}}]}}}). Expect 400 'The following field IDs were provided more than once in content: summary'; the emulator answers 200 with a layoutId.

Cause 6: in the same fixture, after the CreateLayout of Cause 5 and the CreateLayout that AWS accepts, call ListLayouts(domainId) (step task#7) and inspect layouts[0]: the emulator returns the duplicate-field layout.

Cause 7: replay connectcases-case-batch-and-search-request-bounds, step task#10 - call BatchUpdateCase(domainId, cases=[{caseIdentifier:{caseId}}], fields=[...], customerId=<a value that is not valid for customer_id>). Expect HTTP 200 with the case in failedCases (errorCode 'VALIDATION_ERROR', errorMessage 'Invalid value for field: customer_id.') and successfulCases empty; the emulator puts it in successfulCases.
