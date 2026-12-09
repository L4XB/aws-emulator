Issue-Source: trace-sweep-divergence
Issue-Trace: iotsitewise-interface-relationship-apply-describe-remove
Issue-Step: task#6
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: iotsitewise-interface-relationship-apply-describe-remove iotsitewise-interface-relationship-listed-then-removed iotsitewise-interface-relationship-put-describe-delete iotsitewise-interface-relationship-reads-refuse-unknown-and-ordinary-models iotsitewise-interface-relationship-refusals
Issue-Shape-Id: com.amazonaws.iotsitewise#AWSIoTSiteWise
Issue-Key: iotsitewise|DescribeAssetModel|2xx->2xx|$.interfaceDetails
Issue-Key: iotsitewise|DescribeAssetModelInterfaceRelationship|4xx->4xx|$.message
Issue-Key: iotsitewise|ListInterfaceRelationships|4xx->2xx|$.message
Issue-Key: iotsitewise|ListInterfaceRelationships|4xx->2xx|$headers.x-amzn-errortype
Issue-Key: iotsitewise|ListInterfaceRelationships|4xx->2xx|status
Issue-Key: iotsitewise|PutAssetModelInterfaceRelationship|4xx->4xx|$.message
Issue-Key: iotsitewise|CreateAsset|4xx->4xx|$.message
Issue-Commit: 8ed3386dcf9d7de720509f71daaead22573dd44f

# iotsitewise asset-model interface relationships diverge: interfaceDetails omitted and four interface refusals reworded or absent

> _Note: this issue was identified against the code base at commit `8ed3386dcf9d7de720509f71daaead22573dd44f`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeAssetModel

## Description
Five distinct root causes on the iotsitewise asset-model interface surface, found by replaying the wire fixture corpus (5 diverging clusters, covering 11 fixture steps across five fixtures). Each must be closed before this issue is submitted.

Related open issue 20261209T083239Z-iotsitewise-iot-sitewise-asset-model-interfaces-describeassetmodel-omits-interfacedetails.md reports the same emulator defects from the BEHAVIORAL suite; it carries no wire replay key, so the fixture steps below are not re-run by it. Causes 1, 2 and 4 here are the wire evidence for its Causes 1, 4 and 3 and should be closed together; Causes 3 and 5 here are not covered by it at all.

Cause 1 of 5: DescribeAssetModel never projects the applied interface relationships onto interfaceDetails.
AWS: Smithy — DescribeAssetModel output member interfaceDetails targets InterfaceDetails (a list of InterfaceRelationship, keyed by the interface asset model id); PutAssetModelInterfaceRelationship links an INTERFACE asset model to an asset model. Recorded behavior: once the put has settled and the model is ACTIVE again, DescribeAssetModel reports interfaceDetails as one entry per applied interface, each carrying the interface asset model's id; it is absent/empty only while no interface is applied.
Emulator: the member is absent from the response altogether even though the put was accepted and the interface's properties were materialised on the target model.
Why: a client cannot discover or confirm which interfaces a model implements, so any wait-for-link or desired-vs-applied reconciliation loop never terminates.
Fix: the DescribeAssetModel handler/serializer must project the interface relationships held in state (written by Put/DeleteAssetModelInterfaceRelationship) onto interfaceDetails.
Traces: iotsitewise-interface-relationship-apply-describe-remove#task#6 (same cluster: iotsitewise-interface-relationship-listed-then-removed#task#7, iotsitewise-interface-relationship-put-describe-delete#task#6).

Cause 2 of 5: DescribeAssetModelInterfaceRelationship's not-found refusal is emulator-authored.
AWS: Smithy — DescribeAssetModelInterfaceRelationship models ResourceNotFoundException (HTTP 404). Recorded behavior: reading a relationship that was never created, was refused, or was removed by DeleteAssetModelInterfaceRelationship answers 404 with the message, fixed text in full, 'Interface is not enforced to the asset model' — no variable parts, no ids interpolated.
Emulator: same status and class, but 'The asset model <assetModelId> does not implement the interface asset model <interfaceAssetModelId>.', with both ids interpolated.
Why: a client separating 'no such relationship' from other 404s by message text misclassifies the refusal, and the emulator's wording implies an id-specific rule where AWS states a relationship rule.
Fix: the DescribeAssetModelInterfaceRelationship not-found path must raise ResourceNotFoundException with AWS's fixed text.
Traces: iotsitewise-interface-relationship-apply-describe-remove#task#12 (same cluster: iotsitewise-interface-relationship-listed-then-removed#task#13, iotsitewise-interface-relationship-put-describe-delete#task#11, iotsitewise-interface-relationship-reads-refuse-unknown-and-ordinary-models#task#5, iotsitewise-interface-relationship-refusals#task#7).

Cause 3 of 5: ListInterfaceRelationships serves a page for an interfaceAssetModelId that is not an INTERFACE model, instead of refusing it.
AWS: Smithy — ListInterfaceRelationships GET /interface/{interfaceAssetModelId}/asset-models, output interfaceRelationshipSummaries required, errors include InvalidRequestException (HTTP 400). Recorded behavior: naming an ordinary asset model (assetModelType ASSET_MODEL) as the interface is refused 400 with x-amzn-errortype naming the modeled error and the message, fixed text in full, 'Interface model must be type Interface' (no variable parts).
Emulator: HTTP 200 with a summaries list and no message/x-amzn-errortype.
Why: the type precondition is silently skipped, so a caller believes an ordinary model is a valid interface and treats the empty result as 'this interface is applied nowhere' instead of 'this is not an interface'.
Fix: the ListInterfaceRelationships handler must check the named model's assetModelType before listing and refuse with that InvalidRequestException.
Traces: iotsitewise-interface-relationship-reads-refuse-unknown-and-ordinary-models#task#4.

Cause 4 of 5: PutAssetModelInterfaceRelationship's unmapped-property refusal is emulator-authored.
AWS: Smithy — PutAssetModelInterfaceRelationship models InvalidRequestException (HTTP 400). Recorded behavior: a put whose property mapping leaves an interface property unmapped on the target model is refused 400 with the message template 'Enforced AssetModel must implement all properties in the Interface, assetModelId : <assetModelId>, interfaceAssetModelId : <interfaceAssetModelId>' — the fixed text is everything but the two ids, which come from the request's assetModelId and interfaceAssetModelId.
Emulator: same status and class, but a paragraph of its own text naming the offending interface property and suggesting remedies ('The interface asset model property <name> (<id>) maps to no property of the asset model <id>: supply an override for it, ask for matching by property name, or ask for the missing property to be created.').
Why: the refusal text is the contract; a caller matching AWS's sentence does not recognise the refusal, and the emulator's wording asserts a per-property rule where AWS states a whole-model rule.
Fix: the PutAssetModelInterfaceRelationship validation path must raise InvalidRequestException with AWS's template, interpolating only the two ids.
Traces: iotsitewise-interface-relationship-refusals#task#8 (same cluster: iotsitewise-interface-relationship-refusals#task#9).

Cause 5 of 5: CreateAsset's refusal for an INTERFACE-typed asset model is reworded.
AWS: Smithy — CreateAsset POST /assets models InvalidRequestException (HTTP 400). Recorded behavior: creating an asset from an asset model whose assetModelType is INTERFACE is refused 400 with the message, fixed text in full, 'Creating Asset from Interface type AssetModel is not allowed.' (no variable parts, trailing period included).
Emulator: same status and class, but 'Assets cannot be created from an asset model of type INTERFACE.'
Why: clients and suites matching the refusal text do not recognise it; the status and class alone do not separate this refusal from the other InvalidRequestExceptions CreateAsset raises.
Fix: the CreateAsset validation path for an INTERFACE model must use AWS's fixed text.
Traces: iotsitewise-interface-relationship-refusals#task#10.

## Evidence
Cause 1 — DescribeAssetModel after a settled PutAssetModelInterfaceRelationship: expected $.interfaceDetails == [{'id': '<interfaceAssetModelId>'}] (recorded id ba73a138-eb7d-4021-be08-6e8eff5007f7); got the member missing (None). Status 200 on both sides.

Cause 2 — DescribeAssetModelInterfaceRelationship on a pair with no relationship: expected $.message 'Interface is not enforced to the asset model'; got 'The asset model afeceea8-bff9-4f62-bd64-7767c2b513c4 does not implement the interface asset model ba73a138-eb7d-4021-be08-6e8eff5007f7.' Status 404 on both sides.

Cause 3 — ListInterfaceRelationships naming an ordinary ASSET_MODEL: expected status 400, $.message 'Interface model must be type Interface', x-amzn-errortype present; got status 200 with both missing.

Cause 4 — PutAssetModelInterfaceRelationship with an unmapped interface property: expected $.message 'Enforced AssetModel must implement all properties in the Interface, assetModelId : 256eeb8e-8892-42b8-b0e9-d0e626975e09, interfaceAssetModelId : d441bf1a-c8a5-4f2b-b9eb-2864e85a3d0b'; got 'The interface asset model property Pressure (5eea2c29-5622-4359-a7a2-945443c103c3) maps to no property of the asset model 256eeb8e-8892-42b8-b0e9-d0e626975e09: supply an override for it, ask for matching by property name, or ask for the missing property to be created.' Status 400 on both sides.

Cause 5 — CreateAsset from an INTERFACE model: expected $.message 'Creating Asset from Interface type AssetModel is not allowed.'; got 'Assets cannot be created from an asset model of type INTERFACE.' Status 400 on both sides.

(Every id and property name above is a per-run value filling a template; only the statuses, error classes and fixed message text are requirements.)

## Steps to Reproduce
Setup: CreateAssetModel with assetModelType=INTERFACE holding one measurement property, plus an ordinary asset model holding that property and one more; wait for both ACTIVE.
1. PutAssetModelInterfaceRelationship(assetModelId=<ordinary>, interfaceAssetModelId=<interface>) and wait for the model to settle, then DescribeAssetModel(<ordinary>) — interfaceDetails is absent (Cause 1).
2. DeleteAssetModelInterfaceRelationship on the same pair, then DescribeAssetModelInterfaceRelationship on it — the 404 message is the emulator's id-interpolated sentence (Cause 2).
3. ListInterfaceRelationships(interfaceAssetModelId=<an ordinary ASSET_MODEL>) — answered 200 instead of 400 'Interface model must be type Interface' (Cause 3).
4. PutAssetModelInterfaceRelationship with a propertyMappingConfiguration that leaves an interface property unmapped (matchByPropertyName=false, createMissingProperty=false, no override) — refused 400 with the emulator's per-property paragraph (Cause 4).
5. CreateAsset(assetModelId=<the INTERFACE model>) — refused 400 with 'Assets cannot be created from an asset model of type INTERFACE.' (Cause 5).
