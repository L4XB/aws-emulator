// SPDX-License-Identifier: CC0-1.0

//! The published imagery half of a style descriptor.
//!
//! The rule: a published style document declares every source it draws from
//! under the name the published document gives it, and a RASTER source — one
//! whose tiles are the picture itself rather than geometry a layer catalogue
//! styles — is declared with the size its tiles are drawn at and is drawn by the
//! one published raster layer that reads it, carrying that layer's published
//! paint. Nothing about either is derived from the tileset the source happens to
//! read, and no layer of the document may read a source the document does not
//! declare: a renderer resolves a layer only through the declared source, so an
//! undeclared one renders no basemap at all.
//!
//! The rows below span every published style and every colour scheme, so the
//! rule is asserted on the imagery-bearing styles and on the styles that carry
//! no imagery at all, in both schemes.

use serde_json::Value;
use service_com_amazonaws_geomaps_mapsservice::state::{ColorSchemeKind, MapStyleKind};

use crate::map_assets::{
    assert_ok, decode_jpeg, expand_tile_template, header, path_of, Emulator, SERVED_AT,
};

/// The map styles whose basemap IS photography, so their documents declare the
/// imagery source: the two values of the modelled `MapStyle` enum
/// (`smithy_query(query="shape", shape="MapStyle")`: Standard | Monochrome |
/// Hybrid | Satellite) that draw satellite imagery — `Satellite`, the imagery
/// on its own, and `Hybrid`, the imagery under the basemap's labels. The other
/// two are drawn from the vector basemap alone.
const IMAGERY_STYLES: &[&str] = &["Satellite", "Hybrid"];

/// The published source name of the satellite imagery, the id of the layer that
/// draws it, and the tileset that layer's tiles come from — the `Tileset` value
/// `GetTile` serves the imagery under (`smithy_query(query="doc",
/// shape="GetTileRequest", member="Tileset")`: `raster.satellite | vector.basemap
/// | vector.traffic | raster.dem`).
const IMAGERY_SOURCE: &str = "awsImagery";
const IMAGERY_LAYER: &str = "satellite";
const IMAGERY_TILESET: &str = "raster.satellite";

/// What the published imagery source declares, as the style documents the Maps
/// style endpoint serves report it (the operation models the body as an opaque
/// Blob, so the published document is the authority for its content): the side
/// its tiles are drawn at and the highest zoom it has imagery for.
const IMAGERY_TILE_SIZE: u32 = 512;
const IMAGERY_MAX_ZOOM: u32 = 19;

/// The published paint block of the imagery layer, from the same published
/// documents: the brightness window, the contrast and the saturation the
/// photography is rendered at.
const IMAGERY_PAINT: &[(&str, f64)] = &[
    ("raster-brightness-max", 1.0),
    ("raster-brightness-min", 0.1),
    ("raster-contrast", 0.05),
    ("raster-saturation", 0.15),
];

/// The `Cache-Control` every published static asset of this service is served
/// under, the style descriptor included.
const ASSET_CACHE_CONTROL: &str = "max-age=86400,must-revalidate";

/// Every published style's document declares the sources its layers read, the
/// imagery-bearing ones declare the imagery source and draw it with the
/// published raster layer, and the size that source declares is the size of the
/// image `GetTile` really serves for it.
#[tokio::test]
async fn an_imagery_style_declares_the_published_source_and_draws_it_with_the_published_layer() {
    let emulator = Emulator::new();
    for style in MapStyleKind::ALL {
        for scheme in ColorSchemeKind::ALL {
            let case = format!("{}/{}", style.as_wire(), scheme.as_wire());
            let response = emulator
                .get(&format!(
                    "/v2/styles/{}/descriptor?color-scheme={}",
                    style.as_wire(),
                    scheme.as_wire()
                ))
                .await;
            assert_ok(&case, &response);
            let cache_control = header(&response, "cache-control");
            assert_eq!(
                cache_control, ASSET_CACHE_CONTROL,
                "case {case:?}: expected the asset store's directive {ASSET_CACHE_CONTROL:?}, \
                 got {cache_control:?}"
            );
            let document: Value = serde_json::from_slice(response.body()).unwrap_or_else(|error| {
                panic!("case {case:?}: a descriptor must be JSON, got {error}")
            });

            let sources = document["sources"].as_object().unwrap_or_else(|| {
                panic!(
                    "case {case:?}: expected a document declaring its sources, got {}",
                    document["sources"]
                )
            });
            let layers = document["layers"].as_array().unwrap_or_else(|| {
                panic!(
                    "case {case:?}: expected a document declaring its layers, got {}",
                    document["layers"]
                )
            });

            // Whatever the style, every layer reads a source the document
            // declares: an undeclared source resolves to nothing.
            for layer in layers {
                let Some(source) = layer["source"].as_str() else {
                    continue;
                };
                assert!(
                    sources.contains_key(source),
                    "case {case:?}: layer {} reads source {source:?}, which the document does \
                     not declare (declared: {:?})",
                    layer["id"],
                    sources.keys().collect::<Vec<_>>()
                );
            }

            if !IMAGERY_STYLES.contains(&style.as_wire()) {
                // A style drawn from the vector basemap alone declares no
                // imagery source and draws no imagery layer.
                assert!(
                    !sources.contains_key(IMAGERY_SOURCE),
                    "case {case:?}: expected no imagery source, got {}",
                    document["sources"][IMAGERY_SOURCE]
                );
                assert!(
                    !layers
                        .iter()
                        .any(|layer| layer["id"].as_str() == Some(IMAGERY_LAYER)),
                    "case {case:?}: expected no {IMAGERY_LAYER:?} layer, got {:?}",
                    layers
                        .iter()
                        .map(|layer| layer["id"].clone())
                        .collect::<Vec<_>>()
                );
                continue;
            }

            // The published imagery source: its type, the size its tiles are
            // drawn at, the zoom ceiling it has imagery for, a credit line and
            // the template that fetches its tiles from this service.
            let source = &document["sources"][IMAGERY_SOURCE];
            assert_eq!(
                source["type"].as_str(),
                Some("raster"),
                "case {case:?}: expected the imagery source declared as raster, got {source}"
            );
            assert_eq!(
                source["tileSize"].as_u64(),
                Some(u64::from(IMAGERY_TILE_SIZE)),
                "case {case:?}: expected tileSize {IMAGERY_TILE_SIZE}, got {}",
                source["tileSize"]
            );
            assert_eq!(
                source["maxzoom"].as_u64(),
                Some(u64::from(IMAGERY_MAX_ZOOM)),
                "case {case:?}: expected maxzoom {IMAGERY_MAX_ZOOM}, got {}",
                source["maxzoom"]
            );
            let attribution = source["attribution"].as_str().unwrap_or_default();
            assert!(
                !attribution.is_empty(),
                "case {case:?}: expected the imagery's credit line, got {}",
                source["attribution"]
            );
            let template = source["tiles"][0].as_str().unwrap_or_default();
            let expected_template =
                format!("{SERVED_AT}/v2/tiles/{IMAGERY_TILESET}/{{z}}/{{x}}/{{y}}");
            assert_eq!(
                template, expected_template,
                "case {case:?}: expected the imagery template {expected_template}, got {template}"
            );

            // The one published layer that draws it, whole: its id, its type,
            // the source it reads and the published paint block.
            let paint: serde_json::Map<String, Value> = IMAGERY_PAINT
                .iter()
                .map(|(property, value)| {
                    let number = match value.fract() == 0.0 {
                        true => Value::from(*value as i64),
                        false => Value::from(*value),
                    };
                    ((*property).to_string(), number)
                })
                .collect();
            let expected_layer = serde_json::json!({
                "id": IMAGERY_LAYER,
                "type": "raster",
                "source": IMAGERY_SOURCE,
                "paint": Value::Object(paint),
            });
            let drawn = layers
                .iter()
                .find(|layer| layer["id"].as_str() == Some(IMAGERY_LAYER))
                .unwrap_or_else(|| {
                    panic!(
                        "case {case:?}: expected the {IMAGERY_LAYER:?} layer, got {:?}",
                        layers
                            .iter()
                            .map(|layer| layer["id"].clone())
                            .collect::<Vec<_>>()
                    )
                });
            assert_eq!(
                drawn, &expected_layer,
                "case {case:?}: expected the published imagery layer {expected_layer}, got {drawn}"
            );
            // The imagery is painted under the labels, not over them: it is the
            // first layer after the ground.
            assert_eq!(
                layers.get(1),
                Some(&expected_layer),
                "case {case:?}: expected the imagery drawn straight over the ground, got {:?}",
                layers
                    .iter()
                    .take(2)
                    .map(|layer| layer["id"].clone())
                    .collect::<Vec<_>>()
            );

            // The declared size is the size of the image served: a client crops
            // and scales by `tileSize`, so a declaration the tiles do not match
            // misplaces every pixel of the basemap.
            for (z, x, y) in [(0, 0, 0), (IMAGERY_MAX_ZOOM, 1, 2)] {
                let address = path_of(&expand_tile_template(template, z, x, y));
                let tile_case = format!("{case} imagery tile {z}/{x}/{y}");
                let tile = emulator.get(&address).await;
                assert_ok(&tile_case, &tile);
                let (width, height, _) = decode_jpeg(&tile_case, tile.body());
                assert_eq!(
                    (width, height),
                    (IMAGERY_TILE_SIZE, IMAGERY_TILE_SIZE),
                    "case {tile_case:?}: expected a {IMAGERY_TILE_SIZE} square, got {width}x{height}"
                );
            }
        }
    }
}
