Issue-Source: trace-sweep-divergence
Issue-Trace: apiportal-api-inventory-max-results-bounds
Issue-Step: task#3
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: apiportal-api-inventory-max-results-bounds apiportal-product-request-member-bounds apiportal-discovery-and-inventory-validation apiportal-managed-api-refusals-without-discovery apiportal-list-products-resource-owner-enum apiportal-product-api-page-update-refusals apiportal-unpublished-portal-lifecycle apiportal-product-managed-api-association apiportal-product-request-list-and-length-limits apiportal-rule-based-product-filter-count apiportal-product-section-api-page-arn-length
Issue-Shape-Id: com.amazonaws.apiportal#APIPortalControlService
Issue-Key: apiportal|ListApiInventoryItems|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: apiportal|CreateManagedApi|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: apiportal|ListProducts|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: apiportal|UpdateProductApiPage|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: apiportal|CreatePortal|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: apiportal|ListApiInventoryItems|4xx->4xx|$.message
Issue-Key: apiportal|PutDiscoveryConfiguration|4xx->4xx|$.message
Issue-Key: apiportal|PutDiscoveryConfiguration|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: apiportal|AssociateManagedApis|4xx->4xx|$.message
Issue-Key: apiportal|AssociateManagedApis|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: apiportal|CreateProduct|4xx->4xx|$.message
Issue-Key: apiportal|CreateProduct|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: apiportal|UpdateProduct|4xx->4xx|$.message
Issue-Key: apiportal|UpdateProduct|4xx->4xx|$headers.x-amzn-errortype
Issue-Finder-Service: com.amazonaws.apiportal#APIPortalControlService
Issue-Trace-Services: com.amazonaws.apiportal#APIPortalControlService
Issue-Commit: 81a4d5b237a69fc66bf66bd673b6b367dcabbf57

# apiportal validation refusals answer unmodeled ValidationException with non-AWS constraint messages

> _Note: this issue was identified against the code base at commit `81a4d5b237a69fc66bf66bd673b6b367dcabbf57`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListApiInventoryItems

## Description
Every request-validation refusal the API Portal control plane emits is serialized with an error code the service does not model, and the constraint sentence inside it is rendered with emulator-invented substitutions for collection values. The status code (400) is right on all of these; the error identity and the message text are not. 2 causes, 10 divergence clusters.

Cause 1 of 2: validation refusals are serialized as `ValidationException` instead of the service's modeled `BadRequestException`.
  AWS: Smithy (services/service-com-amazonaws-apiportal-apiportalcontrolservice/smithy-model/com-amazonaws-apiportal-apiportalcontrolservice.json): EVERY operation in com.amazonaws.apiportal models its client-side refusal as BadRequestException (errorKind client, httpError 400; shape doc "The request is not valid. The message identifies the field or value that failed validation."). The shape `ValidationException` does not exist anywhere in the model (smithy_query shape='ValidationException' -> "shape 'ValidationException' not found", suggesting BadRequestException). A rest-json1 error is identified by the `x-amzn-errortype` response header and the body's `__type`, so a 400 constraint refusal must carry `x-amzn-errortype: BadRequestException` and a body of {"message": "<constraint sentence>"}.
  Emulator: every validation refusal answers `x-amzn-errortype: ValidationException` (and `__type: ValidationException` in the body, visible in the UntagResource cluster's body diff). Affected operations in this corpus: ListApiInventoryItems (maxResults out of its @range 1..100, and an over-length filters ARN), CreateManagedApi, ListProducts (resourceOwner enum), UpdateProductApiPage, CreatePortal, PutDiscoveryConfiguration, AssociateManagedApis, CreateProduct, UpdateProduct, TagResource, UntagResource, GetManagedApi, GetProduct.
  Why: a client that catches the modeled exception (botocore `client.exceptions.BadRequestException`, or any generated SDK's typed error) does not catch ValidationException at all - the refusal escapes as an untyped ClientError, so validation/retry branches are skipped and the error is reported as an unknown server fault. Nothing in the apiportal API surface ever produces ValidationException, so no client can be written to expect it.
  Fix: the shared request-validation error path / rest-json1 error serializer for the apiportal service crate - build the modeled BadRequestException (400) for constraint violations rather than a generic ValidationException.
  Traces: apiportal-api-inventory-max-results-bounds#task#3 (representative, also #task#4), apiportal-discovery-and-inventory-validation#task#2, apiportal-list-products-resource-owner-enum#task#2, apiportal-product-api-page-update-refusals#task#7, apiportal-unpublished-portal-lifecycle#task#8, apiportal-product-request-member-bounds#task#14 (ListApiInventoryItems over-length filter ARN - the message diverges on this step too, see Evidence).

Cause 2 of 2: the constraint message renders a collection as a COUNT ("0 items", "11 items", "0 entries") instead of the offending collection's rendered value.
  AWS: recorded behavior (the message template is AWS's standard constraint-violation sentence; the limits are the model's). The sentence is `<n> validation error(s) detected: Value '<rendered value>' at '<member path>' failed to satisfy constraint: Member must have length <less|greater> than or equal to <limit>`, joined with `; ` when several members fail. Fixed text: `1 validation error detected: Value '`, `' at '`, `' failed to satisfy constraint: Member must have length greater than or equal to `/`... less than or equal to `. Variable parts, taken from the request and the model: the member path (`discoverySources`, `managedApiIds`, `apiSelectionConfiguration.ruleFilters.1.member.values`, `displayOrder.productPageArns`, `tags`), the LIMIT from the Smithy @length trait (NonEmptyDiscoverySourceList min 1; ManagedApiIdList min 1 max 25; RuleFilterValues max 10; ProductPageArnList max 40; Tags min 1 max 50), and the VALUE, which for a list is the list rendered as `[elem, elem, ...]` - an empty list renders as `[]`, an 11-element list renders as `[/v1/r0, /v1/r1, ... /v1/r10]`.
  Emulator: the same sentence, same limit, same member path, but the value slot is filled with a cardinality phrase the API never emits: `'0 items'` for an empty list, `'11 items'` for an 11-element list, `'0 entries'` for an empty map, `'51 items'` for a 51-element list.
  Why: the message is a documented part of the refusal - clients, test suites and log scrapers match on it, and tooling parses the quoted value to show the user what they sent. A count is not the value, so exact-match assertions fail and the rejected input is no longer recoverable from the error.
  Fix: the constraint-message formatter shared by the apiportal input validators - render list/map values element-wise (`[a, b, c]`, `[]`) instead of substituting a count.
  Traces: apiportal-discovery-and-inventory-validation#task#3 (PutDiscoveryConfiguration discoverySources `[]` -> `0 items`), apiportal-product-managed-api-association#task#5 (AssociateManagedApis managedApiIds, also apiportal-product-request-member-bounds #task#6/#task#7/#task#9/#task#10), apiportal-product-request-list-and-length-limits#task#3 (CreateProduct ruleFilters values, also #task#4 and apiportal-rule-based-product-filter-count #task#3/#task#4), apiportal-product-request-list-and-length-limits#task#11 (UpdateProduct displayOrder.productPageArns, also #task#13 and apiportal-product-section-api-page-arn-length #task#4/#task#6).

Related but NOT covering: open issue 20261216T191929Z-apiportal-5-net-new-causes-product-validation-and.md (behavioral corpus) reports the same unmodeled ValidationException for PutProductSharingPolicy only, and carries no wire replay key for any step here.

## Evidence
Replay of trace set simparity-wire-aws-v1 (emulator up, /__admin/health 200): 185 steps, 43 passed, score 23.2%.

Cause 1 - x-amzn-errortype shape_mismatch, status correct on both sides:
  apiportal-api-inventory-max-results-bounds#task#3 (ListApiInventoryItems, 400->400): $headers.x-amzn-errortype: shape_mismatch (expected '<shaped-not-asserted>', got 'ValidationException'); cluster also covers #task#4 and apiportal-product-request-member-bounds#task#12.
  apiportal-discovery-and-inventory-validation#task#2 (CreateManagedApi, 400->400): same header mismatch; cluster also covers apiportal-managed-api-refusals-without-discovery#task#7.
  apiportal-list-products-resource-owner-enum#task#2 (ListProducts, 400->400): same; also #task#3.
  apiportal-product-api-page-update-refusals#task#7 (UpdateProductApiPage, 400->400): same; also #task#8.
  apiportal-unpublished-portal-lifecycle#task#8 (CreatePortal, 400->400): same.
  apiportal-product-request-member-bounds#task#14 (ListApiInventoryItems, 400->400): keys=$.message,$headers.x-amzn-errortype - expected message echoes the request's full over-length ARN value ("1 validation error detected: Value 'arn:aws:s3:::zzzz...zzz' at ..."); the emulator's differs as well as the header.
  Model: no ValidationException shape exists in com.amazonaws.apiportal; every op models BadRequestException httpError 400.

Cause 2 - $.message value_mismatch, count substituted for the value:
  apiportal-discovery-and-inventory-validation#task#3 (PutDiscoveryConfiguration):
    expected: "1 validation error detected: Value '[]' at 'discoverySources' failed to satisfy constraint: Member must have length greater than or equal to 1"
    actual:   "1 validation error detected: Value '0 items' at 'discoverySources' failed to satisfy constraint: Member must have length greater than or equal to 1"
  apiportal-product-managed-api-association#task#5 (AssociateManagedApis):
    expected: "... Value '[]' at 'managedApiIds' failed to satisfy constraint: Member must have length greater than or equal to 1"
    actual:   "... Value '0 items' at 'managedApiIds' ..."
  apiportal-product-request-list-and-length-limits#task#3 (CreateProduct):
    expected: "1 validation error detected: Value '[/v1/r0, /v1/r1, /v1/r2, /v1/r3, /v1/r4, /v1/r5, /v1/r6, /v1/r7, /v1/r8, /v1/r9, /v1/r10]' at 'apiSelectionConfiguration.ruleFilters.1.member.values' failed to satisfy constraint: Member must have length less than or equal to 10"
    actual:   "1 validation error detected: Value '11 items' at 'apiSelectionConfiguration.ruleFilters.1.member.values' failed to satisfy constraint: Member must have length less than or equal to 10"
  apiportal-product-request-list-and-length-limits#task#11 (UpdateProduct): expected message renders the full productPageArns list element-wise (`[arn:...:productpages/pg0000000000, arn:...pg0000000001, ...]`); the emulator renders the count.
  Each of these steps ALSO carries the Cause 1 header mismatch.

## Steps to Reproduce
Against the emulator's apiportal endpoint (replay the fixtures named in Issue-Trace/trace_ids, or by hand):

Cause 1: POST /api-inventory with maxResults=0 (outside @range 1..100) and inspect the response's `x-amzn-errortype` header and the body's `__type`: both say ValidationException where AWS says BadRequestException. The same holds for CreateManagedApi, ListProducts (bad resourceOwner enum), UpdateProductApiPage (bad productApiPageId), CreatePortal, PutDiscoveryConfiguration, AssociateManagedApis, TagResource and UntagResource.

Cause 2: PUT /discovery-configuration with discoverySources=[] -> read $.message and note the value slot reads '0 items' instead of '[]'. POST /products/{productId}/associate with managedApiIds=[] -> same. CreateProduct with apiSelectionConfiguration.ruleFilters[1].values holding 11 strings -> value slot reads '11 items' instead of the bracketed list. TagResource with tags={} -> '0 entries'.
