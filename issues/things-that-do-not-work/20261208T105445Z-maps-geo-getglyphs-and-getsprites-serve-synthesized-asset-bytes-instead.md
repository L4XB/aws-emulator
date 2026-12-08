Issue-Source: trace-sweep-divergence
Issue-Trace: geo-maps-glyphs-fontstack-unicode-ranges
Issue-Step: task#1
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: geo-maps-glyphs-fontstack-unicode-ranges geo-maps-vector-basemap-style-workflow geo-maps-sprites-style-color-variants
Issue-Shape-Id: com.amazonaws.geomaps#MapsService
Issue-Key: maps.geo|GetGlyphs|2xx->2xx|$.__wire_length__
Issue-Key: maps.geo|GetGlyphs|2xx->2xx|$.__wire_sha256__
Issue-Key: maps.geo|GetSprites|2xx->2xx|$.__wire_length__
Issue-Key: maps.geo|GetSprites|2xx->2xx|$.__wire_sha256__
Issue-Commit: 9fcc0d8dd070b46b9dcce524c3fcb7685e39b015

# GetGlyphs and GetSprites serve synthesized asset bytes instead of the published asset payload

> _Note: this issue was identified against the code base at commit `9fcc0d8dd070b46b9dcce524c3fcb7685e39b015`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetGlyphs

## Description
The @httpPayload Blob this service answers its binary asset reads with is RENDERED by the emulator's own generators instead of being the published asset's bytes, so the payload a client receives differs from the recorded one in both byte length and sha256 on every glyph range and every sprite sheet image in the corpus. Both operations answer the expected 200, so nothing fails loudly: the divergence is entirely in the body. This bundle carries 2 causes (one per asset family); BOTH must be closed before submitting.

Cause 1 of 2: GetGlyphs glyph-range payload — fixture geo-maps-glyphs-fontstack-unicode-ranges, step task#1.
AWS: Smithy: GetGlyphs GET /v2/glyphs/{FontStack}/{FontUnicodeRange}; FontStack @httpLabel @required @length max 1000; FontUnicodeRange @httpLabel @required @pattern ^[0-9]+-[0-9]+\.pbf$; output GetGlyphsResponse carries Blob as an @httpPayload Blob plus the Content-Type, Cache-Control and ETag headers, and the operation models NO errors. The model says nothing about the payload's content, so recorded behavior only: the recorded 200 body is the PUBLISHED typeface's SDF glyph range for the requested font stack and codepoint range — the published glyph set for that range, each glyph's SDF bitmap and its published width/height/left/top/advance — and the same request answers with the same bytes (hence the same ETag) every time. No error code or message is involved.
Emulator: 200 with a different body. For the representative step the recorded payload is 74,786 bytes with sha256 73b6ca0b7819f2dc763c75c5798d6fcb8527e74105de50744dbe32138c26ac18; the emulator answers 139,609 bytes with sha256 93b5b015200340cdd49f52bc5c9ef34bb8d0054e168311726b3385b3d20ee6b6. The body is generated rather than published: services/service-com-amazonaws-geomaps-mapsservice/src/state/glyph_pbf.rs documents that "the SHAPES come from a typeface, not from a generator: font8x8 is an embedded public-domain 8x8 bitmap font ... each glyph of a range is that typeface's own cell for the codepoint, measured and rasterized at the requested font stack's stored metrics", so the glyph set, the SDF bitmaps and the per-glyph metrics are that substitute face's, not the published face's. The specific lengths and digests above are this recording's values; the requirement is that the range decodes to the published face's glyph set and metrics, not any one literal size.
Why: a MapLibre client lays out every label from these glyph metrics. Glyphs taken from a different face at different advances mis-measure each label, so text wraps and collides at the wrong places and symbol placement shifts; the SDF bitmaps also render the wrong letterforms. Because Content-Length and ETag are derived from the body, a cache or client that validated against the published asset also sees a different entity for the same URL.
Fix: the glyph-range builder — crate::state::glyph_pbf together with the FontRecord metrics in the service's state catalog: a range must be assembled from the published face's glyphs and metrics for the requested (FontStack, FontUnicodeRange) rather than rasterized from an embedded substitute face. Do not special-case one range's byte count.
Traces: geo-maps-glyphs-fontstack-unicode-ranges#task#1. The same cluster also covers geo-maps-glyphs-fontstack-unicode-ranges#task#2, geo-maps-glyphs-fontstack-unicode-ranges#task#3 and geo-maps-vector-basemap-style-workflow#task#4 (4 steps in all).

Cause 2 of 2: GetSprites sprite-sheet image payload — fixture geo-maps-sprites-style-color-variants, step task#1.
AWS: Smithy: GetSprites GET /v2/styles/{Style}/{ColorScheme}/{Variant}/sprites/{FileName}; FileName @httpLabel @required @pattern ^sprites(@2x)?\.(png|json)$; Style, ColorScheme and Variant are @required @httpLabel enums; output carries Blob as an @httpPayload Blob plus Content-Type/Cache-Control/ETag, and NO modeled errors. The model says nothing about the image's content, so recorded behavior only: the recorded 200 body is the published sprite sheet image for that (Style, ColorScheme, Variant) sheet — the published iconography at the published raster scale, whose rectangles are exactly those the companion sprites.json index addresses.
Emulator: 200 with a different image. For the representative step the recorded payload is 121,655 bytes with sha256 f0d727b230e676e2a204c4f7ec0ab50ff2c73ead3945df40d2532ae0d4746b54; the emulator answers 22,807 bytes with sha256 2a615492e7ed77186a685fe42745858d9e12b8233b1285b86c096deb1138f4cf — roughly a fifth of the published sheet's size, i.e. a sheet drawn from the crate's own icon primitives (the IconShape/SpriteSheetRecord catalog rasterized through crate::state::assets) rather than the published artwork. Again the figures are this recording's; the requirement is the published sheet's content.
Why: a client crops every map icon out of this one image using the index's width/height/x/y. A synthesized sheet puts different artwork — and a different amount of it — at those rectangles, so route shields and POI icons render as the wrong glyph or as a slice of their neighbour even when the index is right, and the sheet's ETag/Content-Length no longer identify the published asset.
Fix: the sprite-sheet image derivation in crate::state::assets plus the icon artwork catalog in the service's state module: serve the published sheet's pixels for the addressed (Style, ColorScheme, Variant, FileName) instead of rasterizing icons from shape primitives, and keep the sheet and the sprites.json index derived from the same source so they stay consistent.
Traces: geo-maps-sprites-style-color-variants#task#1. The same cluster also covers geo-maps-sprites-style-color-variants#task#2 and geo-maps-vector-basemap-style-workflow#task#2 (3 steps in all).

Relation to open issues: 20261206T090000Z-maps-geo-getsprites-sprite-index-swiss-and-moldovan-plates-and-the-offsets-after-them.md and 20261207T211554Z-maps-geo-getsprites-sprites-json-reports-the-shield-family-constant.md both concern the NUMBERS in the sprites.json index (step task#3 of those fixtures) and carry no replay key for the sheet IMAGE or for any glyph range; neither covers either cause here. The replay marked both clusters in this bundle as unowned (owned_by empty, stub_path empty).

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator built from this checkout: 4 fixtures replayed, 12 steps, 0 passed, 12 mismatched, emulator_up true, bootstrap_signal false.

Cause 1 — cluster service=maps.geo|GetGlyphs|status=200->200|keys=$.__wire_length__,$.__wire_sha256__ ; verdict mismatch; expected_status 200, actual_status 200; representative geo-maps-glyphs-fontstack-unicode-ranges#task#1; affected_count 4 (geo-maps-glyphs-fontstack-unicode-ranges#task#1, #task#2, #task#3, geo-maps-vector-basemap-style-workflow#task#4):
  $.__wire_sha256__: expected '73b6ca0b7819f2dc763c75c5798d6fcb8527e74105de50744dbe32138c26ac18', got '93b5b015200340cdd49f52bc5c9ef34bb8d0054e168311726b3385b3d20ee6b6'
  $.__wire_length__: expected 74786, got 139609

Cause 2 — cluster service=maps.geo|GetSprites|status=200->200|keys=$.__wire_length__,$.__wire_sha256__ ; verdict mismatch; expected_status 200, actual_status 200; representative geo-maps-sprites-style-color-variants#task#1; affected_count 3 (geo-maps-sprites-style-color-variants#task#1, #task#2, geo-maps-vector-basemap-style-workflow#task#2):
  $.__wire_sha256__: expected 'f0d727b230e676e2a204c4f7ec0ab50ff2c73ead3945df40d2532ae0d4746b54', got '2a615492e7ed77186a685fe42745858d9e12b8233b1285b86c096deb1138f4cf'
  $.__wire_length__: expected 121655, got 22807

No status or error-code divergence in either cluster: both answer the expected 200 and the whole divergence is the response body. The digests and lengths quoted are the recorded values for these particular assets and are examples of the fault, not the requirement; the requirement is that the payload is the published asset's content for the addressed font stack/range and sprite sheet.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the wire corpus simparity-wire-aws-v1 (replay_wire_corpus).
2. Cause 1: replay fixture geo-maps-glyphs-fontstack-unicode-ranges, step task#1 — GET /v2/glyphs/{FontStack}/{FontUnicodeRange} — and compare the 200 body byte-for-byte with the recorded payload. Observe a different length (139,609 vs the recorded 74,786) and a different sha256; decode the .pbf and observe a glyph set and per-glyph width/height/left/top/advance from the embedded 8x8 substitute face rather than the published face. Steps task#2, task#3 and geo-maps-vector-basemap-style-workflow#task#4 are the same cause on other ranges.
3. Cause 2: replay fixture geo-maps-sprites-style-color-variants, step task#1 — GET /v2/styles/{Style}/{ColorScheme}/{Variant}/sprites/sprites.png — and compare the 200 body with the recorded sheet. Observe a different length (22,807 vs the recorded 121,655) and a different sha256, i.e. a sheet drawn from icon primitives instead of the published artwork. Steps #task#2 and geo-maps-vector-basemap-style-workflow#task#2 are the same cause on the other sheets.
4. Each cause is confirmed fixed when its step replays with no $.__wire_length__ / $.__wire_sha256__ divergence; both must be re-replayed separately, because they are produced by different generators.
