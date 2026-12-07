Issue-Source: trace-sweep-divergence
Issue-Trace: geo-maps-glyphs-fontstack-unicode-ranges
Issue-Step: task#1
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: geo-maps-glyphs-fontstack-unicode-ranges geo-maps-vector-basemap-style-workflow geo-maps-sprites-style-color-variants
Issue-Shape-Id: com.amazonaws.geomaps#MapsService
Issue-Key: maps.geo|GetGlyphs|2xx->2xx|$.__wire_length__
Issue-Key: maps.geo|GetGlyphs|2xx->2xx|$.__wire_sha256__
Issue-Key: maps.geo|GetSprites|2xx->2xx|$.__wire_length__
Issue-Key: maps.geo|GetSprites|2xx->2xx|$.__wire_sha256__
Issue-Commit: 5838303207e8956a5654cfa1bd7274322462681d

# geo-maps serves locally generated glyph and sprite-sheet binaries: GetGlyphs and GetSprites payload bytes diverge from the published assets

> _Note: this issue was identified against the code base at commit `5838303207e8956a5654cfa1bd7274322462681d`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetGlyphs

## Description
The two binary asset endpoints of the maps service answer 200 with a body the emulator draws/encodes itself from its own in-crate font-metric and sprite catalogs, so the delivered object is not the published artifact: its byte length and its digest both differ from the recorded response body. This bundle carries 2 causes; BOTH must be closed before submitting.

Cause 1 of 4 is not used — the bundle has exactly 2 causes, numbered below.

Cause 1 of 2: GetGlyphs glyph range body.
AWS: recorded behavior only. Smithy: GetGlyphs GET /v2/glyphs/{FontStack}/{FontUnicodeRange}, output member Blob is an @httpPayload Blob ("The Glyph, as a binary blob"), with ContentType/CacheControl/ETag bound to headers and no modeled errors; the model says nothing about the protobuf's contents, so the recorded object IS the requirement: a GetGlyphs response body must be the published SDF glyph range for that font stack and codepoint window, byte for byte, and its ETag must be the digest of that object. The recording for a 200 range answers with a body of 74786 bytes, sha256 73b6ca0b7819f2dc763c75c5798d6fcb8527e74105de50744dbe32138c26ac18.
Emulator: 200 with a body it generates per request — services/service-com-amazonaws-geomaps-mapsservice/src/ops/get_glyphs.rs:181 calls crate::state::assets::glyph_range_bytes(&font, &input.font_stack, start, end) over the metrics in src/state.rs and then mints the ETag from its own bytes (get_glyphs.rs:183). The replayed body is 139609 bytes, sha256 93b5b015200340cdd49f52bc5c9ef34bb8d0054e168311726b3385b3d20ee6b6 — roughly 1.9x the published object and a different digest, on every replayed glyph step (4 steps in this cluster).
Why: a renderer parses the range as a Mapbox/MapLibre SDF glyph PBF and lays out labels from the per-glyph bitmaps, advances and SDF padding it carries. A self-generated range renders labels at the wrong metrics or fails to parse, and because the body is a different object with a different digest, client/CDN caching and any ETag or content-length assertion against the real service disagrees. Nothing fails loudly: the status is 200.
Fix: the GetGlyphs asset source — crate::state::assets::glyph_range_bytes and the glyph/font catalog it reads in src/state.rs. Serve the published glyph range object for the (font stack, range) pair instead of encoding one from font metrics, and derive the ETag from that object. Do NOT tune the generator to hit one recorded length: a glyph range is a stored object, not a computed one.
Traces: geo-maps-glyphs-fontstack-unicode-ranges#task#1 (representative), plus geo-maps-glyphs-fontstack-unicode-ranges#task#2, geo-maps-glyphs-fontstack-unicode-ranges#task#3 and geo-maps-vector-basemap-style-workflow#task#4 in the same cluster.

Cause 2 of 2: GetSprites sprite-sheet (PNG) body.
AWS: recorded behavior only. Smithy: GetSprites GET /v2/styles/{Style}/{ColorScheme}/{Variant}/sprites/{FileName}, FileName @pattern ^sprites(@2x)?\.(png|json)$, output Blob is an @httpPayload Blob, no modeled errors. The published sheet is a stored object, so the body must be that PNG byte for byte. The recording answers the sheet request with 121655 bytes, sha256 f0d727b230e676e2a204c4f7ec0ab50ff2c73ead3945df40d2532ae0d4746b54.
Emulator: 200 with a PNG it renders per request — src/ops/get_sprites.rs:207-209 calls crate::state::assets::layout_sprites(&sheet, file.pixel_ratio) and assets::render_sprite_sheet(&layout) over the sprite catalog in src/state.rs. The replayed body is 22807 bytes, sha256 2a615492e7ed77186a685fe42745858d9e12b8233b1285b86c096deb1138f4cf — about a fifth of the published sheet, on all 3 steps in this cluster.
Why: a client crops every icon out of this raster using the index in sprites.json. A re-drawn sheet has different artwork at different places, so icons render as blank or wrong-shaped boxes even when the index happens to agree, and the object's digest/length never match the real service.
Fix: the GetSprites asset source — assets::render_sprite_sheet / assets::layout_sprites and the sprite catalog in src/state.rs: serve the published sprites.png (and its @2x pair) for the style/color-scheme/variant instead of rendering one.
Traces: geo-maps-sprites-style-color-variants#task#1 (representative of cause 2), plus geo-maps-sprites-style-color-variants#task#2 and geo-maps-vector-basemap-style-workflow#task#2.

No error message or status is involved: every step answers the expected 200, and the divergence is entirely in the payload object. Related open issue 20261205T153947Z-maps-geo-getstyledescriptor-style-document-diverges-sprite-endpoint-unreachable-and.md covers the GetStyleDescriptor document (sprite URL and layer catalog) and does NOT cover these two payloads; the earlier emulator-authored-asset issues for this service are resolved and therefore cover nothing here.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator built from this checkout (12 steps replayed, 0 passed).

Cause 1 — GetGlyphs, cluster service=maps.geo|GetGlyphs|status=200->200|keys=$.__wire_length__,$.__wire_sha256__, representative geo-maps-glyphs-fontstack-unicode-ranges#task#1, 4 affected steps:
  $.__wire_sha256__: expected '73b6ca0b7819f2dc763c75c5798d6fcb8527e74105de50744dbe32138c26ac18', got '93b5b015200340cdd49f52bc5c9ef34bb8d0054e168311726b3385b3d20ee6b6'
  $.__wire_length__: expected 74786, got 139609
  expected_status 200, actual_status 200 (verdict mismatch)

Cause 2 — GetSprites sheet, cluster service=maps.geo|GetSprites|status=200->200|keys=$.__wire_length__,$.__wire_sha256__, representative geo-maps-sprites-style-color-variants#task#1, 3 affected steps:
  $.__wire_sha256__: expected 'f0d727b230e676e2a204c4f7ec0ab50ff2c73ead3945df40d2532ae0d4746b54', got '2a615492e7ed77186a685fe42745858d9e12b8233b1285b86c096deb1138f4cf'
  $.__wire_length__: expected 121655, got 22807
  expected_status 200, actual_status 200 (verdict mismatch)

The lengths/digests above are the recorded objects for those particular requests; the requirement is that the body IS the published object for the requested font stack+range / style+scheme+variant+file, not that it has any one specific length.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the wire corpus simparity-wire-aws-v1.
2. Replay fixture geo-maps-glyphs-fontstack-unicode-ranges, step task#1 — GET /v2/glyphs/{FontStack}/{FontUnicodeRange} — and compare the response body's byte length and sha256 with the recorded body: the emulator's body is a different object (139609 bytes vs the recorded 74786).
3. Repeat for steps task#2 and task#3 of that fixture and for geo-maps-vector-basemap-style-workflow#task#4: every glyph range diverges the same way.
4. Replay fixture geo-maps-sprites-style-color-variants, step task#1 — GET /v2/styles/{Style}/{ColorScheme}/{Variant}/sprites/sprites.png — and compare body length/sha256 with the recording (22807 bytes vs the recorded 121655). Repeat for task#2 of the same fixture and geo-maps-vector-basemap-style-workflow#task#2.
5. Both causes are confirmed fixed when all 7 steps replay with no $.__wire_length__ / $.__wire_sha256__ divergence.
