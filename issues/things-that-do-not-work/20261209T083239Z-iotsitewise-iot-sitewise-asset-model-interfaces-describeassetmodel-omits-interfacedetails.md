Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: iotsitewise.enforced-interface-rejects-dropping-a-mapped-property-until-unlinked iotsitewise.interface-applied-by-name-adds-missing-property-that-outlives-the-link iotsitewise.interface-applied-with-create-missing-adds-property-to-asset-model iotsitewise.interface-created-property-serves-asset-values iotsitewise.interface-model-delete-rejected-while-enforced-on-a-model iotsitewise.interface-link-naming-a-plain-asset-model-as-interface-rejected iotsitewise.interface-relationship-naming-a-plain-asset-model-rejected iotsitewise.interface-relationship-rejects-an-ordinary-asset-model-as-interface iotsitewise.interface-relationship-rejects-non-interface-model iotsitewise.interface-mapped-property-removal-refused-until-relationship-removed iotsitewise.linked-asset-model-update-dropping-a-mapped-property-rejected iotsitewise.interface-applied-by-name-creates-missing-property-and-unlinks iotsitewise.unwritten-alias-time-series-rejected-beside-asset-property-ingest
Issue-Shape-Id: com.amazonaws.iotsitewise#AWSIoTSiteWise
Issue-Key: iotsitewise.enforced-interface-rejects-dropping-a-mapped-property-until-unlinked|_ready#12|AssertionError|assert time.monotonic() < deadline, (
Issue-Key: iotsitewise.interface-applied-by-name-adds-missing-property-that-outlives-the-link|run#26|AssertionError|assert after.get("interfaceDetails") == [{"id": interface_id}], (
Issue-Key: iotsitewise.interface-applied-with-create-missing-adds-property-to-asset-model|run#26|AssertionError|assert [d["id"] for d in after.get("interfaceDetails", [])] == [iface_id], (
Issue-Key: iotsitewise.interface-created-property-serves-asset-values|run#20|AssertionError|assert details == [interface_id], f"model interfaceDetails were {applied.get('interfaceDetails')!r}"
Issue-Key: iotsitewise.interface-model-delete-rejected-while-enforced-on-a-model|_read_until_active#12|AssertionError|assert time.monotonic() < deadline, (
Issue-Key: iotsitewise.interface-link-naming-a-plain-asset-model-as-interface-rejected|run#17|AssertionError|assert got == ("InvalidRequestException", "Interface model must be type Interface"), f"linking a plain asset model gave {got!r}"
Issue-Key: iotsitewise.interface-relationship-naming-a-plain-asset-model-rejected|run#10|AssertionError|assert got == ("InvalidRequestException", "Interface model must be type Interface"), (
Issue-Key: iotsitewise.interface-relationship-rejects-an-ordinary-asset-model-as-interface|run#12|AssertionError|assert refused == ("InvalidRequestException", "Interface model must be type Interface"), (
Issue-Key: iotsitewise.interface-relationship-rejects-non-interface-model|run#8|AssertionError|assert got == ("InvalidRequestException", "Interface model must be type Interface"), (
Issue-Key: iotsitewise.interface-mapped-property-removal-refused-until-relationship-removed|_error#21|AssertionError|raise AssertionError(f"expected the call to be refused, but it succeeded: {result!r}")
Issue-Key: iotsitewise.linked-asset-model-update-dropping-a-mapped-property-rejected|_refusal#20|AssertionError|raise AssertionError(f"expected the call to be refused, but it succeeded: {result!r}")
Issue-Key: iotsitewise.interface-applied-by-name-creates-missing-property-and-unlinks|run#29|AssertionError|assert refusal == ("ResourceNotFoundException", "Interface is not enforced to the asset model"), (
Issue-Key: iotsitewise.unwritten-alias-time-series-rejected-beside-asset-property-ingest|run#30|AssertionError|assert _UUID.match(series["timeSeriesId"]), f"timeSeriesId {series['timeSeriesId']!r} is not a UUID"
Issue-Commit: 09f0d0c9d5bdd31177246b61018822329c07eac5

# IoT SiteWise asset-model interfaces: DescribeAssetModel omits interfaceDetails, interface refusals use emulator-authored messages, mapped-property removal is not enforced, and an asset-property time series gets a composite timeSeriesId

> _Note: this issue was identified against the code base at commit `09f0d0c9d5bdd31177246b61018822329c07eac5`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
PutAssetModelInterfaceRelationship

## Description
Five distinct root causes in the iotsitewise emulator, all found by the behavioral suite (13 failing checks). They are numbered below; each must be closed before this issue is submitted.

Cause 1 of 5: DescribeAssetModel never returns interfaceDetails for a model that has an interface applied.
AWS: Smithy — DescribeAssetModel output member `interfaceDetails` targets `InterfaceDetails` (a list of `InterfaceDetail`, whose `id` is the interface asset model id); PutAssetModelInterfaceRelationship (PUT /asset-models/{assetModelId}/interface/{interfaceAssetModelId}/asset-model-interface-relationship, 202) links an INTERFACE asset model to an asset model. Recorded behavior: after a successful put and the model settling back to ACTIVE, DescribeAssetModel reports `interfaceDetails == [{"id": <interfaceAssetModelId>}]` (one entry per applied interface), and reports it absent/empty only while no interface is applied.
Emulator: the put is accepted (the interface's missing properties are even created on the target model — the suite observes ['Humidity','Speed','Temperature'] after a createMissingProperty put), but DescribeAssetModel returns no `interfaceDetails` member at all; clients read `None` forever, so polls for the link appearing time out ('asset model stuck at ACTIVE, interfaceDetails None').
Why: a client cannot discover which interfaces a model implements, nor confirm that a put/delete of a relationship took effect; any workflow that waits for the link to show up hangs and any reconciliation that compares desired vs applied interfaces sees nothing applied.
Fix: the DescribeAssetModel handler/serializer must project the stored interface relationships of the model onto the `interfaceDetails` output member (and the state written by PutAssetModelInterfaceRelationship / DeleteAssetModelInterfaceRelationship must be the source it reads).
Traces: iotsitewise.enforced-interface-rejects-dropping-a-mapped-property-until-unlinked, iotsitewise.interface-applied-by-name-adds-missing-property-that-outlives-the-link, iotsitewise.interface-applied-with-create-missing-adds-property-to-asset-model, iotsitewise.interface-created-property-serves-asset-values, iotsitewise.interface-model-delete-rejected-while-enforced-on-a-model.

Cause 2 of 5: PutAssetModelInterfaceRelationship refuses a non-INTERFACE interfaceAssetModelId with an emulator-authored message instead of AWS's wording.
AWS: PutAssetModelInterfaceRelationship models InvalidRequestException (HTTP 400). Recorded behavior: naming an asset model whose assetModelType is ASSET_MODEL as the interface is refused with code `InvalidRequestException` and the message, fixed text in full, `Interface model must be type Interface` — the message carries no variable parts (no ids are interpolated).
Emulator: same code, but the message is `The asset model <assetModelId> is of type ASSET_MODEL and so cannot be applied as an interface; only an asset model of type INTERFACE can.` — entirely emulator-authored text, with the model id interpolated.
Why: clients and test suites that match on AWS's refusal text (log scrapers, error-classification rules, assertions) do not recognise the refusal, and the emulator's message implies an id-specific rule where AWS states a type rule.
Fix: the PutAssetModelInterfaceRelationship validation path must raise InvalidRequestException with AWS's exact fixed message text.
Traces: iotsitewise.interface-link-naming-a-plain-asset-model-as-interface-rejected, iotsitewise.interface-relationship-naming-a-plain-asset-model-rejected, iotsitewise.interface-relationship-rejects-an-ordinary-asset-model-as-interface, iotsitewise.interface-relationship-rejects-non-interface-model.

Cause 3 of 5: UpdateAssetModel accepts an update that drops a property the applied interface maps, instead of refusing it.
AWS: UpdateAssetModel (PUT /asset-models/{assetModelId}, 202) models InvalidRequestException (HTTP 400). Recorded behavior: while an interface relationship is in place, an update whose assetModelProperties omit a property the interface maps is refused with code `InvalidRequestException` and the message template `Enforced AssetModel must implement all properties in the Interface, assetModelId : <assetModelId>, interfaceAssetModelId : <interfaceAssetModelId>` — the fixed text is everything but the two ids, which are taken from the request's assetModelId and from the interface asset model id held in state (in that order); the model's properties are left untouched by the refusal. Dropping a property the interface does NOT map stays allowed, and after DeleteAssetModelInterfaceRelationship the same dropping update succeeds.
Emulator: the update is accepted — HTTP 202 with `{assetModelId, assetModelStatus: {state: 'UPDATING'}}` — and the mapped property is removed.
Why: the invariant that an enforced model implements every interface property is silently broken; a client can delete a mapped property and leave assets/interface consumers reading a property that no longer exists, where AWS would have refused the call.
Fix: UpdateAssetModel validation must, before applying the update, compare the submitted assetModelProperties against the property mappings of every applied interface relationship and refuse with that InvalidRequestException, leaving state unchanged.
Traces: iotsitewise.interface-mapped-property-removal-refused-until-relationship-removed, iotsitewise.linked-asset-model-update-dropping-a-mapped-property-rejected.

Cause 4 of 5: DescribeAssetModelInterfaceRelationship's not-found refusal uses an emulator-authored message.
AWS: DescribeAssetModelInterfaceRelationship (GET /asset-models/{assetModelId}/interface/{interfaceAssetModelId}/asset-model-interface-relationship) models ResourceNotFoundException (HTTP 404). Recorded behavior: reading a relationship that does not exist — never created, refused, or removed by DeleteAssetModelInterfaceRelationship — answers code `ResourceNotFoundException` with the message, fixed text in full, `Interface is not enforced to the asset model` (no variable parts).
Emulator: same code, but the message is `The asset model <assetModelId> does not implement the interface asset model <interfaceAssetModelId>.` — emulator-authored wording with both ids interpolated.
Why: a client distinguishing 'no such relationship' from other 404s by message text misclassifies the refusal; the wording is not AWS's.
Fix: the DescribeAssetModelInterfaceRelationship handler's not-found path must raise ResourceNotFoundException with AWS's exact fixed message text.
Traces: iotsitewise.interface-applied-by-name-creates-missing-property-and-unlinks (the four Cause 2 checks assert the same wording immediately after the put refusal and will re-exercise it once Cause 2 is fixed).

Cause 5 of 5: the time series created for an asset property's alias is given a composite `<assetId>.<propertyId>` id instead of a time-series UUID.
AWS: Smithy — DescribeTimeSeries output `timeSeriesId` targets `TimeSeriesId` with @length min 36 max 73, and `timeSeriesArn` ends with `:time-series/<timeSeriesId>`. Recorded behavior: after an alias is set on an asset property and a value is written through it, DescribeTimeSeries(alias=...) returns a `timeSeriesId` that is a 36-character UUID (matching ^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$) distinct from the assetId and propertyId it also returns.
Emulator: `timeSeriesId` is the dotted concatenation of the asset id and the property id, e.g. `<assetId>.<propertyId>` (73 chars), so it is not a UUID.
Why: clients that parse or store the time series id as a UUID (and ARNs built from it) break; the id leaks the asset/property pair rather than identifying the series, so an id that must stay stable across re-aliasing is derived from other resources.
Fix: the time-series state/allocation path (the code that materialises a time series on first write or on alias association) must mint and persist a distinct UUID per time series, and DescribeTimeSeries/ListTimeSeries and the time-series ARN must serve that id.
Traces: iotsitewise.unwritten-alias-time-series-rejected-beside-asset-property-ingest.

Related open issue 20261029T194801Z-iotsitewise-asset-hierarchy-refusals-answer-the-wrong-error-class.md reports emulator-authored messages on the asset-hierarchy refusals (AssociateAssets/DisassociateAssets/DeleteAsset); it does not cover any interface-relationship or time-series operation named here.

## Evidence
Cause 1 — expected DescribeAssetModel.interfaceDetails == [{"id": <interfaceAssetModelId>}] after a successful PutAssetModelInterfaceRelationship; got None/absent: 'AssertionError: the model's interfaceDetails read None', 'AssertionError: interfaceDetails after the put: None', "AssertionError: model interfaceDetails were None", "AssertionError: asset model stuck at 'ACTIVE', interfaceDetails None", "AssertionError: time ran out waiting on the model: 'ACTIVE', ['Humidity', 'Speed', 'Temperature'], interfaceDetails None".

Cause 2 — expected ('InvalidRequestException', 'Interface model must be type Interface'); got ('InvalidRequestException', 'The asset model 11c7eefd-8562-4270-b8a3-2dd8aad6a0bd is of type ASSET_MODEL and so cannot be applied as an interface; only an asset model of type INTERFACE can.') (same text with other ids in the three sibling checks: 79dd69f5-..., 95f685ea-..., f734cb37-...).

Cause 3 — expected ('InvalidRequestException', 'Enforced AssetModel must implement all properties in the Interface, assetModelId : <assetModelId>, interfaceAssetModelId : <interfaceAssetModelId>'); got a success: HTTP 202 {'assetModelId': '3e3ab4c3-4f28-4701-81c3-9efadff665d0', 'assetModelStatus': {'state': 'UPDATING'}} (and 202 {'assetModelId': '2175b716-fa6f-4546-933b-01a2379a0125', 'assetModelStatus': {'state': 'UPDATING'}} in the sibling check).

Cause 4 — expected ('ResourceNotFoundException', 'Interface is not enforced to the asset model'); got ('ResourceNotFoundException', 'The asset model 1dedd31b-8117-4b52-8441-8447b8c248b5 does not implement the interface asset model fc0fdc64-e00e-4887-a57d-ab863e4c35ec.').

Cause 5 — expected a 36-char UUID timeSeriesId; got 'b1d00be3-65eb-4812-820a-ece4453350d2.80532e50-79b8-4f9f-87e5-796b32a5c959' (the assetId and propertyId joined by '.'): 'AssertionError: timeSeriesId ... is not a UUID'.

(The ids above are per-run values that fill the templates; only the codes, statuses and fixed message text are requirements.)

## Steps to Reproduce
Causes 1-4 (interfaces): CreateAssetModel with assetModelType=INTERFACE holding a measurement property, and a second plain asset model (assetModelType omitted/ASSET_MODEL) holding that property plus one more; wait for both ACTIVE.
1. PutAssetModelInterfaceRelationship(assetModelId=<plain>, interfaceAssetModelId=<interface>, propertyMappingConfiguration={matchByPropertyName:true, createMissingProperty:false}); wait for the model to settle, then DescribeAssetModel(assetModelId=<plain>) — interfaceDetails is absent instead of [{id:<interface>}] (Cause 1).
2. UpdateAssetModel(assetModelId=<plain>, assetModelName=<same>, assetModelProperties=[]) i.e. omit the interface-mapped property — the emulator answers 202 UPDATING and drops it instead of refusing with InvalidRequestException 'Enforced AssetModel must implement all properties in the Interface, assetModelId : ..., interfaceAssetModelId : ...' (Cause 3).
3. PutAssetModelInterfaceRelationship(assetModelId=<plain2>, interfaceAssetModelId=<another plain ASSET_MODEL>, propertyMappingConfiguration=...) — refused with the emulator's own 'is of type ASSET_MODEL and so cannot be applied as an interface' text instead of 'Interface model must be type Interface' (Cause 2).
4. DeleteAssetModelInterfaceRelationship(assetModelId=<plain>, interfaceAssetModelId=<interface>), then DescribeAssetModelInterfaceRelationship on the same pair — ResourceNotFoundException carries 'The asset model ... does not implement the interface asset model ...' instead of 'Interface is not enforced to the asset model' (Cause 4).

Cause 5 (time series): CreateAssetModel with a DOUBLE measurement property, CreateAsset from it, wait ACTIVE; UpdateAssetProperty(assetId, propertyId, propertyAlias='/<name>/flow'); BatchPutAssetPropertyValue one GOOD value through that alias; DescribeTimeSeries(alias='/<name>/flow') — timeSeriesId is '<assetId>.<propertyId>' instead of a UUID (and timeSeriesArn embeds that composite id).
