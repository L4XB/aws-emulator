Issue-Source: trace-sweep-divergence
Issue-Trace: geo-maps-sprites-style-color-variants
Issue-Step: task#3
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: geo-maps-sprites-style-color-variants geo-maps-vector-basemap-style-workflow
Issue-Shape-Id: com.amazonaws.geomaps#MapsService
Issue-Key: maps.geo|GetSprites|2xx->2xx|$.shield-md:national.height
Issue-Key: maps.geo|GetSprites|2xx->2xx|$.shield-md:national.x
Issue-Key: maps.geo|GetSprites|2xx->2xx|$.shield-md:national.y
Issue-Related: 20261206T090000Z-maps-geo-getsprites-sprite-index-swiss-and-moldovan-plates-and-the-offsets-after-them.md
Issue-Related: 20261208T094500Z-maps-geo-getsprites-sprite-index-the-plates-after-the-blue-pentagon-and-the-offsets-that-follow-them.md

# GetSprites sprites.json reports the Moldovan plate at the family's height, on the second row instead of the third

## Operation
GetSprites

## Description
This carries the residual replay keys of
`20261206T090000Z-maps-geo-getsprites-sprite-index-swiss-and-moldovan-plates-and-the-offsets-after-them.md`,
whose four other members are closed: the published footprint of `shield-ch:national` and of the
plates between the Taiwanese run and it is read into the per-icon footprint catalog in
`services/service-com-amazonaws-geomaps-mapsservice/src/state.rs` (`ROUTE_SHIELD_BOXES`, read by
`route_shield_box`, per colour scheme where the two schemes publish a plate differently). Three
members of the same two steps still diverge, all three of `shield-md:national`.

AWS: recorded behaviour only (the model binds the body as an opaque `@httpPayload` Blob and says
nothing about its structure, so the recorded index is the requirement). Each entry of the index
carries that icon's own pixel `width`/`height` and the `x`/`y` where the sheet packs it, so an
entry's `x` is the running sum of the footprints of the plates listed before it on its row and its
`y` is the sum of the heights of the rows above it.

Emulator: 200 with `shield-md:national` reported at the shield family's `SHIELD_HEIGHT` for its
height (its published width, 23, is carried), at an `x` short by the accumulated difference of the
plates between the Cypriot plate and it, and on the second row where the recorded index reports the
third.

  - `$.shield-md:national.height` — the catalog has not read this plate's published height, so it
    reports the family's constant. Fix: read the plate's published height into the catalog, in the
    same `(scheme, name, width, height)` shape the plates beside it use. Do NOT derive a figure
    from the icon's name or from a constant, and do not guess one: a footprint is the published
    artwork's own size.
  - `$.shield-md:national.x` and `$.shield-md:national.y` — both follow from the widths of the run
    between the Cypriot plate and the Moldovan one: the `shield-green-*` plates, the whole 37-plate
    `shield-hgv-*` family, `shield-kite-*` and `shield-mashreq`, whose own published footprints are
    the Issue-Keys of
    `20261208T094500Z-maps-geo-getsprites-sprite-index-the-plates-after-the-blue-pentagon-and-the-offsets-that-follow-them.md`.
    Those widths are also what moves the second row's break, which is what decides whether this
    plate sits on the second row or the third and so decides its `y`. Fix: this cannot be closed
    before the footprints of that run are read, so close it together with that report and verify
    both steps afterwards.

Note for whoever picks this up: the published figures these three members need are NOT in any
report of this service, and the wire replay withholds recorded values, so they have to come from
the recorded index itself. Without them neither member can be closed, and a guessed figure is a
wrong rectangle served to every client.

Why it matters: a client crops each icon out of `sprites.png` with the index's
`width`/`height`/`x`/`y`, so a plate reported at the wrong rectangle renders clipped or shows a
slice of its neighbour. The response is 200, so nothing fails loudly.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator built with the preceding fixes: both
GetSprites sprite-index steps (geo-maps-sprites-style-color-variants#task#3 and
geo-maps-vector-basemap-style-workflow#task#3) answer 200. Four of the seven members the preceding
issue carried no longer diverge on their own member — `$.shield-VE:T.x`,
`$.shield-ch:national.width`, `$.shield-ch:national.x` and `$.shield-cy:national.x`, which now land
on the published 589/585, 36, 791 and 827 — and the three members above still mismatch.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the wire corpus simparity-wire-aws-v1.
2. Replay fixture geo-maps-sprites-style-color-variants, step task#3 — `GET
   /v2/styles/{Style}/{ColorScheme}/{Variant}/sprites/sprites.json` — and compare
   `shield-md:national`'s `width`/`height`/`x`/`y` with the recorded index.
3. Observe the family's 20-pixel height, the `x` short by the accumulated difference of the plates
   between the Cypriot plate and it, and the second row where the recorded index reports the third.
4. Replay fixture geo-maps-vector-basemap-style-workflow, step task#3 and compare the same members:
   the same plate diverges on the sheet that step requests.
5. The fix is confirmed when both steps replay with no member divergence on any of the keys above.
