Issue-Source: trace-sweep-divergence
Issue-Trace: iotsitewise-time-series-moved-between-asset-properties
Issue-Step: task#8
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: iotsitewise-time-series-moved-between-asset-properties iotsitewise-list-time-series-associated-and-alias-streams
Issue-Shape-Id: com.amazonaws.iotsitewise#AWSIoTSiteWise
Issue-Key: iotsitewise|DescribeTimeSeries|2xx->2xx|$.timeSeriesArn
Issue-Key: iotsitewise|DescribeTimeSeries|2xx->2xx|$.timeSeriesId
Issue-Key: iotsitewise|ListTimeSeries|2xx->2xx|$.TimeSeriesSummaries[*].timeSeriesArn
Issue-Key: iotsitewise|ListTimeSeries|2xx->2xx|$.TimeSeriesSummaries[*].timeSeriesId
Issue-Key: iotsitewise|ListTimeSeries|2xx->4xx|$.TimeSeriesSummaries
Issue-Key: iotsitewise|ListTimeSeries|2xx->4xx|status
Issue-Key: iotsitewise|DescribeTimeSeries|4xx->2xx|$.message
Issue-Key: iotsitewise|DescribeTimeSeries|4xx->2xx|$headers.x-amzn-errortype
Issue-Key: iotsitewise|DescribeTimeSeries|4xx->2xx|status
Issue-Key: iotsitewise|AssociateTimeSeriesToAssetProperty|4xx->4xx|$.message
Issue-Key: iotsitewise|AssociateTimeSeriesToAssetProperty|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: iotsitewise|AssociateTimeSeriesToAssetProperty|4xx->4xx|status
Issue-Key: iotsitewise|DeleteTimeSeries|4xx->4xx|$.message
Issue-Key: iotsitewise|DescribeTimeSeries|4xx->4xx|$.message
Issue-Commit: 8ed3386dcf9d7de720509f71daaead22573dd44f

# iotsitewise time-series identity and lifecycle diverge: composite timeSeriesId, wrong statuses, emulator-authored refusals

> _Note: this issue was identified against the code base at commit `8ed3386dcf9d7de720509f71daaead22573dd44f`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeTimeSeries

## Description
Six distinct root causes on the iotsitewise time-series surface, found by replaying the wire fixture corpus (7 diverging clusters). Each must be closed before this issue is submitted.

Cause 1 of 6: a time series' id is derived from the asset property it is attached to instead of being its own identifier.
AWS: Smithy — DescribeTimeSeries output timeSeriesId targets TimeSeriesId (@length min 36 max 73) and timeSeriesArn ends with ':time-series/<timeSeriesId>'; ListTimeSeries' TimeSeriesSummaries carry the same pair. Recorded behavior: the id of a time series created for an asset property is a 36-character UUID distinct from the assetId and propertyId the same response reports, and the ARN embeds that UUID; the id is a property of the series, not of the (asset, property) pair it is currently associated with.
Emulator: timeSeriesId is the dotted concatenation '<assetId>.<propertyId>' (73 chars), and timeSeriesArn embeds that composite, in both DescribeTimeSeries and ListTimeSeries.
Why: clients that parse or store the id as a UUID break; the id changes meaning when a series is disassociated and re-associated, so an identifier AWS keeps stable across a move is derived from the resources it moves between, and the ARN leaks the asset/property pair.
Fix: the time-series state/allocation path must mint and persist one UUID per series, and DescribeTimeSeries, ListTimeSeries and the ARN builder must serve that stored id.
Traces: iotsitewise-time-series-moved-between-asset-properties#task#8 (same cluster: #task#10, #task#13), iotsitewise-list-time-series-associated-and-alias-streams#task#6.

Cause 2 of 6: ListTimeSeries answers 404 where AWS answers an empty page.
AWS: Smithy — ListTimeSeries GET /timeseries with optional assetId/aliasPrefix/timeSeriesType filters; output TimeSeriesSummaries is required. Recorded behavior: a filtered list that matches no time series is answered HTTP 200 with TimeSeriesSummaries == [] — an empty page, not a refusal; ListTimeSeries' ResourceNotFoundException is not used for 'the filter matched nothing'.
Emulator: HTTP 404 with no TimeSeriesSummaries member.
Why: paginating clients treat the empty result as a hard error and abort the sweep; 'no series for this asset/alias prefix' becomes indistinguishable from a missing resource.
Fix: the ListTimeSeries handler must return an empty TimeSeriesSummaries page when the filter selects nothing, refusing only when a named filter resource itself cannot exist.
Traces: iotsitewise-list-time-series-associated-and-alias-streams#task#9.

Cause 3 of 6: DescribeTimeSeries still answers 200 for an (assetId, propertyId) pair whose series has been moved away.
AWS: Smithy — DescribeTimeSeries models ResourceNotFoundException (HTTP 404). Recorded behavior: after the series is disassociated from (or re-associated away from) an asset property, a describe by that assetId+propertyId answers 404 with the message template "Provided assetId <assetId> propertyId <propertyId> didn't contain timeSeries" — the fixed text surrounds the two ids taken from the request.
Emulator: HTTP 200 describing the series as if it were still attached, with no message and no x-amzn-errortype.
Why: the association state is not observable; a client reads values through a pair AWS no longer serves, and a move/rollback workflow cannot verify that the old attachment is gone.
Fix: the DescribeTimeSeries handler must resolve the (assetId, propertyId) pair against the CURRENT association and refuse with that ResourceNotFoundException when nothing is attached.
Traces: iotsitewise-time-series-moved-between-asset-properties#task#11 (same cluster: #task#19).

Cause 4 of 6: AssociateTimeSeriesToAssetProperty answers the wrong status and error class for an alias already attached.
AWS: Smithy — AssociateTimeSeriesToAssetProperty POST /timeseries/associate models ConflictingOperationException (HTTP 409) alongside InvalidRequestException (400). Recorded behavior: associating an alias that is already attached to an asset property is refused with HTTP 409 and the message template 'Alias <alias> has already attached to assetId <assetId> propertyId <propertyId>' — the fixed text surrounds the alias from the request and the assetId/propertyId of the EXISTING attachment held in state.
Emulator: HTTP 400 with x-amzn-errortype InvalidRequestException and its own sentence ('The time series <alias> is already associated with the asset property (<assetId>, <propertyId>). Disassociate it first.').
Why: a client branching on 409 (conflict, resolve-then-retry) versus 400 (malformed, do not retry) takes the wrong path; the status, the error class and the text are all different from AWS's.
Fix: the AssociateTimeSeriesToAssetProperty conflict path must raise ConflictingOperationException (409) with AWS's template.
Traces: iotsitewise-time-series-moved-between-asset-properties#task#15.

Cause 5 of 6: DeleteTimeSeries' mutually-exclusive-identifier refusal is reworded.
AWS: Smithy — DeleteTimeSeries POST /timeseries/delete takes alias, assetId and propertyId as optional query members and models InvalidRequestException (HTTP 400). Recorded behavior: a request carrying both the alias and the assetId+propertyId is refused 400 with the message, fixed text in full, 'Only one of alias or assetId and propertyId is allowed' (no variable parts).
Emulator: same status and class, but 'Please provide either alias or assetId and propertyId' — wording that reads as 'you supplied neither' for a request that supplied both.
Why: the refusal text is the only thing distinguishing 'too many identifiers' from 'no identifier'; a client matching AWS's sentence does not recognise the refusal and may retry with the same over-specified request.
Fix: the DeleteTimeSeries identifier-validation path must use AWS's fixed text for the both-supplied case.
Traces: iotsitewise-time-series-moved-between-asset-properties#task#16.

Cause 6 of 6: the alias not-found refusal leaks the emulator's internal object rendering.
AWS: Smithy — DescribeTimeSeries models ResourceNotFoundException (HTTP 404). Recorded behavior: a describe by an alias that names no time series answers 404 with the message template "Provided Alias <alias> didn't contain timeSeries" — fixed text around the alias taken from the request.
Emulator: same status and class, but 'dataAlias with accountId AwsAccountId{value=<accountId>}, alias PropertyAlias(super=PropertyAlias{value=<alias>}) not found' — a debug rendering of internal wrapper types, exposing the account id.
Why: the message is unmatchable by any client, it is not AWS's wording, and it discloses internal representation (and the account id) in a client-facing error.
Fix: the DescribeTimeSeries alias resolution path must raise ResourceNotFoundException with AWS's template and interpolate only the alias.
Traces: iotsitewise-time-series-moved-between-asset-properties#task#18.

## Evidence
Cause 1 — DescribeTimeSeries: expected a timeSeriesId of the modeled shape (a UUID distinct from assetId/propertyId) and an ARN ending ':time-series/<that id>'; got timeSeriesId '7fba1fa5-1a1b-4b90-8b07-ac457f9b2f49.57dcd542-971a-4b4b-87a6-ef87a4bac3ce' and timeSeriesArn 'arn:aws:iotsitewise:<region>:<account>:time-series/7fba1fa5-….57dcd542-…' — the assetId and propertyId joined by '.'. Same on ListTimeSeries ('a3c366c5-733a-4f22-ba30-7ff9691f77a3.b0994b2e-0af4-4e64-888d-53b8dd871c74'). Status 200 on both sides.

Cause 2 — ListTimeSeries with a filter matching nothing: expected status 200 and $.TimeSeriesSummaries == []; got status 404 with the member missing.

Cause 3 — DescribeTimeSeries by (assetId, propertyId) after the series moved: expected status 404 and $.message "Provided assetId 7fba1fa5-1a1b-4b90-8b07-ac457f9b2f49 propertyId 57dcd542-971a-4b4b-87a6-ef87a4bac3ce didn't contain timeSeries" with x-amzn-errortype present; got status 200 with both members missing.

Cause 4 — AssociateTimeSeriesToAssetProperty on an already-attached alias: expected status 409 and $.message 'Alias /…/line/flow has already attached to assetId 7fba1fa5-… propertyId dbec2bf8-…'; got status 400, x-amzn-errortype 'InvalidRequestException', message 'The time series /…/line/flow is already associated with the asset property (7fba1fa5-…, dbec2bf8-…). Disassociate it first.'

Cause 5 — DeleteTimeSeries with alias AND assetId+propertyId: expected $.message 'Only one of alias or assetId and propertyId is allowed'; got 'Please provide either alias or assetId and propertyId' (status 400 both sides).

Cause 6 — DescribeTimeSeries by an unknown alias: expected $.message "Provided Alias /sim2real-probe-sw-tsmove-c33bc249/line/flow didn't contain timeSeries"; got 'dataAlias with accountId AwsAccountId{value=000000000000}, alias PropertyAlias(super=PropertyAlias{value=/sim2real-probe-sw-tsmove-c33bc249/line/flow}) not found' (status 404 both sides).

(All ids, aliases, account ids and regions above are per-run values filling the templates; only the statuses, error classes, id shape and fixed message text are requirements.)

## Steps to Reproduce
Setup: CreateAssetModel with two DOUBLE measurement properties, CreateAsset from it, wait ACTIVE; UpdateAssetProperty to set propertyAlias '/<name>/line/flow' on the first property and write one value through it.
1. DescribeTimeSeries(alias='/<name>/line/flow') and ListTimeSeries(assetId=<asset>) — timeSeriesId/timeSeriesArn carry '<assetId>.<propertyId>' instead of a per-series UUID (Cause 1).
2. ListTimeSeries with a filter (assetId or aliasPrefix) that matches no series — answered 404 instead of 200 with TimeSeriesSummaries [] (Cause 2).
3. AssociateTimeSeriesToAssetProperty(alias, assetId, propertyId=<the second property>) while the alias is still attached to the first — answered 400 InvalidRequestException instead of 409 'Alias … has already attached to assetId … propertyId …' (Cause 4).
4. DisassociateTimeSeriesFromAssetProperty, then DescribeTimeSeries(assetId, propertyId) for the old pair — answered 200 instead of 404 "Provided assetId … propertyId … didn't contain timeSeries" (Cause 3).
5. DeleteTimeSeries(alias=…, assetId=…, propertyId=…) all three together — message is 'Please provide either …' instead of 'Only one of alias or assetId and propertyId is allowed' (Cause 5).
6. DescribeTimeSeries(alias=<an alias no series holds>) — message is the internal 'dataAlias with accountId AwsAccountId{…}' rendering instead of "Provided Alias … didn't contain timeSeries" (Cause 6).
