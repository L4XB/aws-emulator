Issue-Source: trace-sweep-divergence
Issue-Trace: geo-maps-sprites-style-color-variants
Issue-Step: task#3
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: geo-maps-sprites-style-color-variants geo-maps-style-descriptor-poi-density-values
Issue-Shape-Id: com.amazonaws.geomaps#MapsService
Issue-Key: maps.geo|GetStyleDescriptor|2xx->2xx|$.layers[*]
Issue-Key: maps.geo|GetStyleDescriptor|2xx->2xx|$.sources.awsImagery
Issue-Key: maps.geo|GetStyleDescriptor|2xx->2xx|$headers.cache-control
Issue-Related: 20261208T094500Z-maps-geo-getsprites-sprite-index-the-plates-after-the-blue-pentagon-and-the-offsets-that-follow-them.md
Issue-Related: 20261228T231709Z-maps-geo-getstyledescriptor-style-document-diverges-from-the-published-style.md
Issue-Related: 20261229T143832Z-maps-geo-asset-and-raster-responses-carry-emulator.md
Issue-Finder-Service: com.amazonaws.geomaps#MapsService
Issue-Trace-Services: com.amazonaws.geomaps#MapsService
Issue-Commit: 0a95ec73b5a40c9f5f96600e7fc0ce00678e25fe

# maps.geo synthesizes published catalog content: sprite index geometry and the raster-imagery style body

> _Note: this issue was identified against the code base at commit `0a95ec73b5a40c9f5f96600e7fc0ce00678e25fe`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetSprites

## Description
Two net-new causes in which the emulator composes catalog content locally instead of serving what the published maps.geo catalog holds. These are separate clusters from, and are not covered by, the open issues 20261208T094500Z-maps-geo-getsprites-sprite-index-the-plates-after-the-blue-pentagon-and-the-offsets-that-follow-them.md (a different, narrower set of sprite-index keys) and 20261228T231709Z-maps-geo-getstyledescriptor-style-document-diverges-from-the-published-style.md (the layer filter/paint catalog for the rich-options and vector-basemap fixtures); the replay reports both clusters below as unowned.

Cause 1 of 2: GetSprites sprites.json reports a synthesized uniform atlas instead of the published packed index.
AWS: GetSprites serves the sprite index for the requested Style/ColorScheme/Variant (Smithy: GetSprites @http GET /v2/styles/{Style}/{ColorScheme}/{Variant}/sprites/{FileName}, FileName @pattern ^sprites(@2x)?\.(png|json)$). Each icon entry carries the width, height and x/y origin of that icon's own box in the published sheet, so widths and heights vary per icon and every x offset is the running sum of the packing that precedes it (recorded behavior only — the model types the body as an opaque Blob). The cluster's response Content-Type also diverges from the recorded JSON type.
Emulator: emits a constant family box for the shape-named plates, the heavy-goods-vehicle signs and the trailing place icons (a uniform 20x20-class box, plus 27/34-wide long/xlong variants), so every icon whose published footprint it has not read is reported at the family size and every entry packed after it is shifted by the accumulated error — affecting the shield-*, stadium, shopping, ski, swimming, taxi, theater, toll-booth, train, truck-* and related entries.
Why: a MapLibre client slices the sprite sheet using exactly these width/height/x/y values, so each wrong box crops the neighbouring icon or a partial glyph; the resulting map renders visibly wrong icons even though the request succeeded with 200.
Fix: the GetSprites sprites.json index builder in the geo-maps service crate — the index must be read from the published per-style sprite catalog, not generated from a uniform grid; the handler's ContentType for the .json file name must likewise come from the asset class.
Traces: geo-maps-sprites-style-color-variants#task#3.

Cause 2 of 2: GetStyleDescriptor omits the published raster-imagery source and emits an emulator-authored raster layer for the imagery styles.
AWS: for the imagery-bearing styles the style document declares an "awsImagery" raster source — {type: raster, tileSize: 512, maxzoom: 19, attribution: <service attribution>, tiles: [<the service's own /v2/tiles/raster.satellite/{z}/{x}/{y} template rooted at the serving endpoint>]} — and a layer id "satellite" of type raster whose source is "awsImagery" carrying the published paint block (raster-brightness-max, raster-brightness-min, raster-contrast, raster-saturation). The asset response also carries Cache-Control: max-age=86400,must-revalidate. The sprite reference must be rooted at the authority the response was served on (recorded behavior only; the model types the body as an opaque Blob).
Emulator: omits $.sources.awsImagery entirely, substitutes a layer {id: "satellite-imagery", type: raster, source: "satellite"} with no paint block, publishes a sprite URL whose authority is the emulator's private loopback listener rather than the address clients reach it on, and answers Cache-Control: max-age=3600.
Why: the style references a source that is not declared, so a MapLibre client fails to resolve the imagery layer and renders no satellite basemap at all; the raster paint tuning AWS publishes is lost; and the sprite URL names an address the client cannot fetch, so icons do not load either.
Fix: the GetStyleDescriptor style composition in the geo-maps crate — serve the published descriptor's sources/layers for the imagery styles, root every self-referencing URL (sprite, glyphs, tiles) at the request's own authority, and use the asset Cache-Control directive.
Traces: geo-maps-style-descriptor-poi-density-values#task#3.

## Evidence
Replay of trace set simparity-wire-aws-v1 (48 steps, 0 passed). Both clusters answered 200 -> 200; the bodies diverge.

Cause 1 — geo-maps-sprites-style-color-variants#task#3, GetSprites, 200 -> 200 (excerpt of the cluster's keys; the full key list covers 51 index paths plus $headers.content-type):
  $.shield-hgv-length_restriction.width: expected 31, got 30
  $.shield-hgv-weight_per_axle_restriction_usa.height: expected 36, got 34
  $.shield-kite-white-long.height: expected 23, got 20
  $.shield-rectangle-blue-long.width: expected 57, got 27
  $.shield-rectangle-blue.width: expected 30, got 20;  $.shield-rectangle-blue.x: expected 327, got 297
  $.shield-rectangle-green-long.width: expected 48, got 27;  .x: expected 357, got 317
  $.shield-rectangle-jp.width: expected 24, got 20;  .height: expected 18, got 20;  .x: expected 435, got 364
  $.shield-rectangle-white-xlong.width: expected 74, got 34;  .height: expected 16, got 20;  .x: expected 531, got 404
  $.shield-sadc.width/.height/.x, $.stadium.*, $.shopping.x, $.ski.x, $.swimming.x, $.taxi.x, $.theater.x, $.toll-booth.x, $.train.x, $.truck-parking.x, $.truck-services.x, $.truck-weigh-station.x: same pattern — family-constant box and cumulatively shifted x
  $headers.content-type also diverges in this cluster

Cause 2 — geo-maps-style-descriptor-poi-density-values#task#3, GetStyleDescriptor, 200 -> 200:
  $.sources.awsImagery: missing (expected {'attribution': '<shaped-not-asserted>', 'maxzoom': 19, 'tiles': ['<service tiles template for raster.satellite>'], 'type': 'raster', 'tileSize': 512}, got None)
  $.layers[1]: expected {'id': 'satellite', 'paint': {'raster-brightness-max': 1, 'raster-brightness-min': 0.1, 'raster-contrast': 0.05, 'raster-saturation': 0.15}, 'source': 'awsImagery', 'type': 'raster'}, got {'id': 'satellite-imagery', 'type': 'raster', 'source': 'satellite'}
  $.sprite: value_mismatch (expected the serving endpoint's authority, got a loopback-listener URL)
  $headers.cache-control: expected 'max-age=86400,must-revalidate', got 'max-age=3600'

Model citations: Smithy com.amazonaws.geomaps — GetSprites @http GET /v2/styles/{Style}/{ColorScheme}/{Variant}/sprites/{FileName}, FileName @pattern ^sprites(@2x)?\.(png|json)$, output {Blob @httpPayload, ContentType @httpHeader("Content-Type"), CacheControl @httpHeader("Cache-Control")}; GetStyleDescriptor @http GET /v2/styles/{Style}/descriptor, output {Blob @httpPayload, ContentType, CacheControl}. The bodies are modeled as opaque Blobs, so the recorded responses are the authority for their content.

## Steps to Reproduce
1. git clone the repo and build/boot the emulator from the checkout.
2. Replay the simparity-wire-aws-v1 wire corpus (replay_wire_corpus).
3. Cause 1: replay geo-maps-sprites-style-color-variants step task#3 — GET /v2/styles/{Style}/{ColorScheme}/{Variant}/sprites/sprites.json; compare every icon entry's width/height/x against the recorded index (start with the shield-rectangle-* family and the trailing place icons) and check the Content-Type header.
4. Cause 2: replay geo-maps-style-descriptor-poi-density-values step task#3 — GET /v2/styles/{Style}/descriptor for an imagery-bearing style; check that sources.awsImagery is present with type/tileSize/maxzoom/attribution/tiles, that layers[1] is the published 'satellite' raster layer with its paint block, that the sprite URL authority equals the authority the request was served on, and that Cache-Control is the asset directive.
