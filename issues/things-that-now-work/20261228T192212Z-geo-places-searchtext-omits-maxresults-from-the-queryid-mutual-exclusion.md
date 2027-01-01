Issue-Source: trace-sweep-divergence
Issue-Trace: search-text-validation-rejected
Issue-Step: task#2
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: search-text-validation-rejected
Issue-Shape-Id: com.amazonaws.geoplaces#PlacesService
Issue-Key: geo-places|SearchText|4xx->4xx|$.fieldList[name="MaxResults"]
Issue-Finder-Service: com.amazonaws.geoplaces#PlacesService
Issue-Trace-Services: com.amazonaws.geoplaces#PlacesService
Issue-Commit: c8e35f14a02b0708b91f4cb3666685e71a3d8fd6

# SearchText omits MaxResults from the QueryId mutual-exclusion refusal

> _Note: this issue was identified against the code base at commit `c8e35f14a02b0708b91f4cb3666685e71a3d8fd6`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
SearchText

## Description
Cause 1 of 1: a SearchText request that sets BOTH QueryId and MaxResults is refused by the emulator, but the refusal's ValidationException$FieldList is missing the entry for MaxResults, so a caller is told to fix only some of the fields it actually has to drop. Fixture search-text-validation-rejected, step task#2.

AWS: recorded behavior only for the MaxResults half of the rule. The Smithy model (services/service-com-amazonaws-geoplaces-placesservice/smithy-model/com-amazonaws-geoplaces-placesservice.json) documents SearchTextRequest$QueryId as "Exactly one of the following fields must be set: QueryText or QueryId" and documents SearchTextRequest$MaxResults only as "An optional limit for the number of results returned in a single call. Default value: 20" (Integer, @range 1..100) — the model states NO MaxResults/QueryId exclusion. The recording shows AWS nonetheless treats MaxResults as a member a QueryId does not admit beside it: the refusal is HTTP 400 ValidationException (ValidationException @httpError 400, Reason/FieldList both @required, jsonName reason/fieldList) and its fieldList carries an entry {"name": "MaxResults", "message": "Only one of the following fields may be set: 'QueryId', 'MaxResults'."} alongside the entries for the other set members. In that message the fixed text is "Only one of the following fields may be set: " followed by the single-quoted, comma-separated member names and a trailing period; the variable parts are the member names of the mutually exclusive pair — here the id member 'QueryId' and the member the request also set, 'MaxResults' — which come from the request, not from any one recording. The entry's name is likewise the offending member name as the request spelled it.

Emulator: the handler refuses the request with HTTP 400 ValidationException and reason FieldValidationFailed, but builds the fieldList from a fixed two-member conflict group that lists only QueryText and BiasPosition, so no entry is emitted for MaxResults. Replay detail: `$.fieldList[name="MaxResults"]: missing (expected {'name': 'MaxResults', 'message': "Only one of the following fields may be set: 'QueryId', 'MaxResults'."}, got None)`. Expected status 400, actual status 400 — the status and error code match; only the per-field list diverges.

Why: ValidationException$FieldList is the machine-readable list of fields the caller must change. A client that drives a retry or a form-level error display off fieldList sees MaxResults reported as acceptable beside QueryId, retries with MaxResults still set, and is refused again — an un-terminating fix loop — or surfaces a validation summary that omits one of the fields AWS flagged. Code that only reads the top-level Message is unaffected, which is why this surfaces as a silent, partial refusal rather than an outright wrong status.

Fix: SearchText's input validation — the QueryId mutual-exclusion group and the FieldList builder that renders it. MaxResults must be a member of the group that a QueryId excludes, so the group's presence scan reports it and the builder emits one fieldList entry per set member, each naming the pair it breaks, in the order SearchTextRequest declares its members. The handler's current doc comment argues the opposite (that MaxResults "says nothing the id says and is answered beside it"); the recording contradicts it, so the comment has to change with the group. Note this is distinct from the three open geo-places issues (autocomplete language, SearchNearby AdditionalFeatures, Suggest word-segmentation duplication) — none of them covers SearchText's QueryId validation.

Traces: search-text-validation-rejected#task#2.

## Evidence
Expected (recorded AWS, HTTP 400 ValidationException, reason FieldValidationFailed): fieldList includes {"name": "MaxResults", "message": "Only one of the following fields may be set: 'QueryId', 'MaxResults'."}.
Actual (emulator, HTTP 400 ValidationException): that fieldList entry is absent — `$.fieldList[name="MaxResults"]: missing (expected {'name': 'MaxResults', 'message': "Only one of the following fields may be set: 'QueryId', 'MaxResults'."}, got None)`.
Source: services/service-com-amazonaws-geoplaces-placesservice/src/ops/search_text.rs:217 (`const QUERY_ID_CONFLICTS: [&str; 2] = ["QueryText", "BiasPosition"];`) and :231-252 (`query_id_exception`, which maps only that group into FieldList), reached from :356-365. Divergence key: service=geo-places|SearchText|status=400->400|keys=$.fieldList[name="MaxResults"].

## Steps to Reproduce
1. Boot the emulator from this checkout and replay fixture `search-text-validation-rejected`, step `task#2`.
2. The step POSTs to /v2/search-text (SearchText) a body that sets BOTH `QueryId` and `MaxResults`.
3. Observe the 400 ValidationException body: `fieldList` carries no entry whose `name` is `MaxResults`.
4. Expected: `fieldList` contains {"name": "MaxResults", "message": "Only one of the following fields may be set: 'QueryId', 'MaxResults'."} beside the entries for the other members the id does not admit.
