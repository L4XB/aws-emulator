Issue-Source: trace-sweep-divergence
Issue-Trace: datazone-asset-filter-update-and-list
Issue-Step: task#11
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: datazone-asset-filter-update-and-list datazone-glue-asset-column-filter-lifecycle datazone-glue-asset-revision-history
Issue-Shape-Id: com.amazonaws.datazone#DataZone
Issue-Key: datazone|GetAssetFilter|2xx->2xx|$.configuration.columnConfiguration.includedColumnNames[*]
Issue-Key: datazone|GetAssetFilter|2xx->2xx|$.description
Issue-Key: datazone|GetAssetFilter|2xx->2xx|$.effectiveColumnNames[*]
Issue-Key: datazone|GetAssetFilter|4xx->2xx|$.message
Issue-Key: datazone|GetAssetFilter|4xx->2xx|$headers.x-amzn-errortype
Issue-Key: datazone|GetAssetFilter|4xx->2xx|status
Issue-Key: datazone|DeleteAsset|2xx->4xx|status
Issue-Key: datazone|CreateAssetFilter|4xx->2xx|$.message
Issue-Key: datazone|CreateAssetFilter|4xx->2xx|$headers.x-amzn-errortype
Issue-Key: datazone|CreateAssetFilter|4xx->2xx|status
Issue-Key: datazone|GetAsset|2xx->2xx|$.latestTimeSeriesDataPointFormsOutput
Issue-Commit: 744953589f5915c04c9653917abcd2087aa01c72

# datazone asset filters ignore updates and deletes and assets cannot be deleted

> _Note: this issue was identified against the code base at commit `744953589f5915c04c9653917abcd2087aa01c72`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetAssetFilter

## Description
The asset-filter lifecycle neither persists updates nor honours deletes, duplicate filter names are accepted, asset delete fails, and GetAsset drops a collection member. 5 net-new causes are bundled here.

Cause 1 of 5 — UpdateAssetFilter is not applied: GetAssetFilter returns the pre-update description and column list.
AWS: after a successful UpdateAssetFilter the recorded GetAssetFilter (GET .../assets/{assetIdentifier}/filters/{identifier}, 200) returns the updated description and the updated configuration.columnConfiguration.includedColumnNames, with effectiveColumnNames derived from them. The recording's column names are its own values; the requirement is read-after-write.
Emulator: returns the original description and the original included/effective column names.
Why: a client that narrows a filter's columns believes the restriction took effect while the emulator still exposes the old projection — a data-access decision made on stale state.
Fix: the UpdateAssetFilter handler's write into asset-filter state (and recomputation of effectiveColumnNames).
Traces: datazone-asset-filter-update-and-list#task#11.

Cause 2 of 5 — GetAssetFilter returns 200 for a deleted filter instead of 404.
AWS: Smithy GetAssetFilter declares ResourceNotFoundException (httpError 404). The recording for a deleted filter is 404 with body {"message": "filter entity not found"} — fixed text, no variable parts — and an x-amzn-errortype header.
Emulator: 200 with the filter still fully readable.
Why: DeleteAssetFilter is not observable; a client cannot confirm a revocation, and the filter continues to be usable.
Fix: the DeleteAssetFilter handler's state removal and GetAssetFilter's not-found path (ResourceNotFoundException, message "filter entity not found").
Traces: datazone-asset-filter-update-and-list#task#16 (also datazone-glue-asset-column-filter-lifecycle#task#14).

Cause 3 of 5 — DeleteAsset returns 409 for an asset AWS deletes with 204.
AWS: Smithy DeleteAsset -> DELETE .../assets/{identifier}, @http code 204; ConflictException (409) is modeled but the recording deletes the fixture's asset (which has filters attached) with 204 and an empty body.
Emulator: 409 — it refuses the delete.
Why: teardown cannot remove an asset, so the domain cannot be deleted and ids leak across runs.
Fix: the DeleteAsset handler's conflict precondition (it must not treat attached filters as a conflict; delete them with the asset).
Traces: datazone-asset-filter-update-and-list#teardown#19 (also datazone-glue-asset-column-filter-lifecycle#teardown#17).

Cause 4 of 5 — CreateAssetFilter accepts a duplicate filter name instead of 409.
AWS: Smithy CreateAssetFilter -> POST .../assets/{assetIdentifier}/filters, code 201, declares ConflictException (409). The recording for a second filter with an existing name on the same asset is 409 with body {"message": "Filter: <filterName> already exists for this asset, please use another name."} — fixed text "Filter: " ... " already exists for this asset, please use another name." with the requested name interpolated from the request.
Emulator: 201, creating a second filter with the same name.
Why: filter names become ambiguous and the client never learns its create collided.
Fix: the CreateAssetFilter handler's uniqueness check (validation) against asset-filter state.
Traces: datazone-glue-asset-column-filter-lifecycle#task#12.

Cause 5 of 5 — GetAsset omits latestTimeSeriesDataPointFormsOutput.
AWS: the recorded GetAsset 200 carries latestTimeSeriesDataPointFormsOutput as an empty list when the asset has no time-series forms.
Emulator: the key is absent.
Why: a client iterating the member gets null instead of an empty collection.
Fix: the GetAsset output serializer (always project the list).
Traces: datazone-glue-asset-revision-history#task#10 (also #task#11).

## Evidence
Replay of simparity-wire-aws-v1.
- datazone-asset-filter-update-and-list#task#11 (GetAssetFilter 200/200): "$.configuration.columnConfiguration.includedColumnNames[1]: value_mismatch (expected 'amount', got 'region_code')", "$.description: value_mismatch (expected 'orders with amounts', got 'orders without amounts')", "$.effectiveColumnNames[1]: value_mismatch".
- #task#16 (GetAssetFilter, 2 affected): "status: expected 404, got 200"; expected message 'filter entity not found' and an x-amzn-errortype header, both missing.
- #teardown#19 (DeleteAsset, 2 affected): "status: expected 204, got 409".
- datazone-glue-asset-column-filter-lifecycle#task#12 (CreateAssetFilter): "status: expected 409, got 201"; expected message 'Filter: sim2real-probe-dz-filter-085507b6 already exists for this asset, please use another name.'.
- datazone-glue-asset-revision-history#task#10 (GetAsset, 2 affected): "$.latestTimeSeriesDataPointFormsOutput: missing (expected [], got None)".
Model: GetAssetFilter 200 + ResourceNotFoundException 404; DeleteAsset DELETE code 204; CreateAssetFilter POST code 201 + ConflictException 409.

## Steps to Reproduce
1. Create an asset filter, PUT an update changing description and includedColumnNames, then GET the filter — the old values come back.
2. DELETE the filter and GET it again — 200 instead of 404 'filter entity not found'.
3. DELETE the asset that owns filters — 409 instead of 204.
4. POST a second filter with the same name on one asset — 201 instead of 409 'Filter: <name> already exists for this asset, please use another name.'.
5. GET an asset with no time-series forms — latestTimeSeriesDataPointFormsOutput absent.
6. Replay datazone-asset-filter-update-and-list step task#11 and the steps in trace_ids.
