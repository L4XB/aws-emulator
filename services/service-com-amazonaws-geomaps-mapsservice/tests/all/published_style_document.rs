// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the PUBLISHED style document `GetStyleDescriptor`
//! serves: the rules that make the document the map rather than a sketch of
//! one.
//!
//! Each rule is asserted over a SET of inputs — every published style, every
//! source, every layer of the published catalogue, and a sweep of the colour
//! space — rather than over one request:
//!
//! * every colour the document states is written in the published HSL
//!   notation, and a colour that is not opaque is written as `hsla()` so its
//!   alpha survives into the document;
//! * a paint property whose published value changes with zoom is serialized as
//!   an `interpolate` EXPRESSION, which is a JSON array, not a string;
//! * every source's credit line names EVERY supplier of the data behind it,
//!   each linked to that supplier's own notice;
//! * the layer list is the published style's own: every catalogue entry whose
//!   tiles carry its tile layer is declared, with a unique id, the source it
//!   reads, the geometry it filters to and paint properties of its type;
//! * a casing outlines the way above it (darker, around a gap the width of the
//!   way) and a shadow lifts a bridge off what it crosses (wider still,
//!   softened, displaced and seen through);
//! * a layer the release draws only up to a zoom states that zoom, a layer it
//!   draws broken states its dash pattern, and every layer states the whole
//!   property set its role needs;
//! * the advertised sprite base addresses the endpoint that served the
//!   descriptor, in the path form the model binds `GetSprites` at;
//! * the virtual-variant entry is part of the document whether or not a variant
//!   is in effect, and the light block belongs to the style, not to the scheme.

use std::collections::{BTreeMap, BTreeSet};

use service_com_amazonaws_geomaps_mapsservice::state::boundaries::supported_views;
use service_com_amazonaws_geomaps_mapsservice::state::style_layers::{
    self, LayerGate, LayerRole, StyleLayerSpec, BASEMAP_LAYERS,
};
use service_com_amazonaws_geomaps_mapsservice::state::{
    assets, attribution, ColorSchemeKind, Hsla, MapStyleKind, ADMIN_LAYER, DATA_SUPPLIERS, OPAQUE,
};

use crate::map_assets::{
    assert_ok, authorization_for, body_text, path_of, Emulator, HOST, SERVED_AT, SIGNING_REGION,
};

/// One published style, as the case name and the descriptor path addressing it.
fn style_cases() -> Vec<(String, String)> {
    let mut rows = Vec::new();
    for style in MapStyleKind::ALL {
        for scheme in ColorSchemeKind::ALL {
            rows.push((
                format!("{}/{}", style.as_wire(), scheme.as_wire()),
                format!(
                    "/v2/styles/{}/descriptor?color-scheme={}",
                    style.as_wire(),
                    scheme.as_wire()
                ),
            ));
        }
    }
    rows
}

async fn document(emulator: &Emulator, case: &str, path: &str) -> serde_json::Value {
    let response = emulator.get(path).await;
    assert_ok(case, &response);
    serde_json::from_slice(response.body()).unwrap_or_else(|error| {
        panic!(
            "case {case:?}: a style descriptor must be JSON, got {error} for {}",
            body_text(&response)
        )
    })
}

/// A colour literal taken apart again: `(hue, saturation, lightness, alpha in
/// thousandths)`, or `None` when the text is not one of the two published
/// notations.
fn parse_css(text: &str) -> Option<(u16, u8, u8, u16)> {
    let (opaque, body) = match text.strip_prefix("hsla(") {
        Some(body) => (false, body),
        None => (true, text.strip_prefix("hsl(")?),
    };
    let body = body.strip_suffix(')')?;
    let parts: Vec<&str> = body.split(", ").collect();
    if parts.len() != if opaque { 3 } else { 4 } {
        return None;
    }
    let hue: u16 = parts[0].parse().ok()?;
    let saturation: u8 = parts[1].strip_suffix('%')?.parse().ok()?;
    let lightness: u8 = parts[2].strip_suffix('%')?.parse().ok()?;
    let alpha = if opaque {
        OPAQUE
    } else {
        let fraction: f64 = parts[3].parse().ok()?;
        (fraction * f64::from(OPAQUE)).round() as u16
    };
    Some((hue, saturation, lightness, alpha))
}

/// Every string the document uses as a colour, under the paint keys that take
/// one, paired with the layer it came from.
fn colour_literals(document: &serde_json::Value) -> Vec<(String, String)> {
    // The paint properties of the MapLibre style specification whose value is a
    // colour; every layer type this catalogue emits carries one of them.
    const COLOUR_KEYS: &[&str] = &[
        "background-color",
        "fill-color",
        "fill-extrusion-color",
        "line-color",
        "text-color",
        "text-halo-color",
    ];
    let mut found = Vec::new();
    for layer in document["layers"].as_array().into_iter().flatten() {
        let id = layer["id"].as_str().unwrap_or_default().to_string();
        for key in COLOUR_KEYS {
            if let Some(text) = layer["paint"][*key].as_str() {
                found.push((format!("{id}.{key}"), text.to_string()));
            }
        }
    }
    for member in ["sky-color", "horizon-color", "fog-color"] {
        if let Some(text) = document["sky"][member].as_str() {
            found.push((format!("sky.{member}"), text.to_string()));
        }
    }
    found
}

/// Every colour a published document states is written in the HSL notation the
/// published styles use, and only a colour that is not opaque is written as
/// `hsla()` — which is the notation that carries the alpha channel at all.
#[tokio::test]
async fn every_colour_is_a_published_hsl_literal() {
    let emulator = Emulator::new();
    for (case, path) in style_cases() {
        // Every knob that adds layers, so the rule is checked over the traffic,
        // terrain, contour, travel-mode and building families too.
        let path = format!(
            "{path}&traffic=All&terrain=Hillshade&contour-density=High\
             &travel-modes=Truck&travel-modes=Transit&buildings=Buildings3D&political-view=IND"
        );
        let document = document(&emulator, &case, &path).await;
        let literals = colour_literals(&document);
        // The ground and the three sky bands at the very least; a style with a
        // vector basemap paints every layer of the catalogue as well.
        assert!(
            literals.len() >= 4,
            "case {case:?}: a published document states its colours, got {} of them",
            literals.len()
        );
        for (where_, text) in literals {
            let parsed = parse_css(&text).unwrap_or_else(|| {
                panic!("case {case:?}: {where_} must be an hsl()/hsla() literal, got {text:?}")
            });
            let (hue, saturation, lightness, alpha) = parsed;
            assert!(
                hue < 360 && saturation <= 100 && lightness <= 100,
                "case {case:?}: {where_} must be in range, got {text:?}"
            );
            assert_eq!(
                text.starts_with("hsla("),
                alpha < OPAQUE,
                "case {case:?}: {where_} must use hsla() exactly when it is translucent, got {text:?}"
            );
        }
    }
}

/// A colour survives the notation: every value the catalogue can hold — across
/// the hue circle, both saturation bounds, both lightness bounds and a span of
/// alphas — is written so that it reads back unchanged, and an alpha below full
/// opacity is never lost.
#[test]
fn a_catalogue_colour_round_trips_through_its_literal() {
    // The published bounds of each component, swept rather than sampled: hue
    // over the whole circle, saturation and lightness over 0..=100 including
    // both ends, and the alphas a published style states (full opacity, the
    // translucent fog band, and the extremes).
    let alphas = [OPAQUE, 800, 500, 200, 125, 50, 0];
    let mut cases = 0_u32;
    for hue in (0..360).step_by(7) {
        for saturation in (0..=100).step_by(5) {
            for lightness in (0..=100).step_by(5) {
                for alpha in alphas {
                    let color = Hsla::new(hue, saturation, lightness).with_alpha(alpha);
                    let text = color.css();
                    let parsed = parse_css(&text).unwrap_or_else(|| {
                        panic!("case {color:?}: the literal {text:?} must be readable")
                    });
                    assert_eq!(
                        parsed,
                        (hue, saturation, lightness, alpha),
                        "case {color:?}: expected the literal to read back unchanged, got {text:?}"
                    );
                    assert_eq!(
                        color.is_opaque(),
                        alpha >= OPAQUE,
                        "case {color:?}: opacity must follow the alpha, got {text:?}"
                    );
                    cases += 1;
                }
            }
        }
    }
    assert!(
        cases > 10_000,
        "the sweep must cover the colour space, got {cases} cases"
    );
}

/// A colour is also a pixel: the conversion the rasterizers use stays inside
/// the byte range at every published bound, and an achromatic colour converts
/// to a grey whose level follows its lightness whatever hue it is written at.
#[test]
fn a_catalogue_colour_converts_to_a_pixel() {
    // Row = (hue written, lightness), over both ends of the lightness range and
    // the hue circle. A zero saturation shows no hue, so the pixel must not
    // depend on the one the literal states.
    for lightness in [0, 1, 12, 50, 87, 99, 100] {
        let mut greys = BTreeSet::new();
        for hue in [0, 37, 180, 228, 359] {
            let pixel = Hsla::new(hue, 0, lightness).rgba();
            assert_eq!(
                (pixel[0], pixel[1], pixel[2]),
                (pixel[0], pixel[0], pixel[0]),
                "case (hue {hue}, lightness {lightness}): a zero saturation is grey, got {pixel:?}"
            );
            greys.insert(pixel[0]);
        }
        assert_eq!(
            greys.len(),
            1,
            "case lightness {lightness}: the hue of an achromatic colour must not change the pixel, got {greys:?}"
        );
        let expected = (f64::from(lightness) / 100.0 * 255.0).round() as u8;
        assert_eq!(
            greys.iter().next_back().copied(),
            Some(expected),
            "case lightness {lightness}: expected the grey level {expected}, got {greys:?}"
        );
    }
    // A translucent colour keeps its alpha as a pixel too.
    for alpha in [OPAQUE, 800, 200, 0] {
        let pixel = Hsla::new(208, 90, 72).with_alpha(alpha).rgba();
        let expected = (f64::from(alpha) / f64::from(OPAQUE) * 255.0).round() as u8;
        assert_eq!(
            pixel[3], expected,
            "case alpha {alpha}: expected the pixel alpha {expected}, got {pixel:?}"
        );
    }
}

/// A published paint value that changes with zoom is served as an `interpolate`
/// EXPRESSION — a JSON array whose stops ascend — and one that does not is
/// served as a colour literal. A renderer handed a string where the style
/// declares an expression cannot vary the property at all.
#[tokio::test]
async fn a_zoom_dependent_paint_value_is_served_as_an_expression() {
    let emulator = Emulator::new();
    for (case, path) in style_cases() {
        let document = document(&emulator, &case, &path).await;
        let ground = document["layers"]
            .as_array()
            .into_iter()
            .flatten()
            .find(|layer| layer["type"] == "background")
            .cloned()
            .unwrap_or_else(|| panic!("case {case:?}: the ground is the background layer"));
        let painted = &ground["paint"]["background-color"];

        // What the catalogue publishes for this style decides which of the two
        // forms is correct; both are asserted, so neither form can be served
        // where the other belongs.
        let expression = painted.as_array();
        match expression {
            None => {
                let text = painted.as_str().unwrap_or_else(|| {
                    panic!("case {case:?}: a flat ground is a colour literal, got {painted}")
                });
                assert!(
                    parse_css(text).is_some(),
                    "case {case:?}: a flat ground must be an hsl() literal, got {text:?}"
                );
            }
            Some(stops) => {
                assert_eq!(
                    stops.first().and_then(serde_json::Value::as_str),
                    Some("interpolate"),
                    "case {case:?}: a zoom-dependent paint value is an interpolate expression, got {painted}"
                );
                assert_eq!(
                    stops.get(1),
                    Some(&serde_json::json!(["linear"])),
                    "case {case:?}: the interpolation must name its curve, got {painted}"
                );
                assert_eq!(
                    stops.get(2),
                    Some(&serde_json::json!(["zoom"])),
                    "case {case:?}: the interpolation must be over zoom, got {painted}"
                );
                let pairs = &stops[3..];
                assert!(
                    pairs.len() >= 4 && pairs.len() % 2 == 0,
                    "case {case:?}: an interpolation needs at least two (zoom, colour) stops, got {painted}"
                );
                let mut previous = f64::MIN;
                for pair in pairs.chunks(2) {
                    let zoom = pair[0].as_f64().unwrap_or_else(|| {
                        panic!("case {case:?}: a stop's zoom must be a number, got {painted}")
                    });
                    assert!(
                        zoom > previous,
                        "case {case:?}: the stops must ascend, got {zoom} after {previous}"
                    );
                    previous = zoom;
                    let text = pair[1].as_str().unwrap_or_else(|| {
                        panic!("case {case:?}: a stop's value must be a colour, got {painted}")
                    });
                    assert!(
                        parse_css(text).is_some(),
                        "case {case:?}: a stop's colour must be an hsl() literal, got {text:?}"
                    );
                }
            }
        }
    }
}

/// Every source reports a credit line that names EVERY supplier of the data
/// behind it, each as a link to that supplier's own notice: a client renders the
/// line verbatim, so a supplier the line leaves out is a notice never shown.
#[tokio::test]
async fn every_source_credits_every_data_supplier() {
    let emulator = Emulator::new();
    // The whole supplier list, drawn from the catalogue rather than written out
    // here, so a supplier added to it is checked without this test changing.
    assert!(
        DATA_SUPPLIERS.len() >= 2,
        "the catalogue must name the service and its content suppliers, got {DATA_SUPPLIERS:?}"
    );
    for (case, path) in style_cases() {
        // Every source a request can add, so the traffic and terrain sources
        // are credited too and not only the always-on ones.
        let path = format!("{path}&traffic=All&terrain=Terrain3D");
        let document = document(&emulator, &case, &path).await;
        let sources = document["sources"]
            .as_object()
            .cloned()
            .unwrap_or_default();
        assert!(
            !sources.is_empty(),
            "case {case:?}: a style must declare at least one source"
        );
        for (name, source) in &sources {
            let line = source["attribution"].as_str().unwrap_or_else(|| {
                panic!("case {case:?}: source {name} must report a credit line, got {source}")
            });
            for supplier in DATA_SUPPLIERS {
                let link = format!("<a href='{}'>{}</a>", supplier.notice_url, supplier.name);
                assert!(
                    line.contains(&link),
                    "case {case:?}: source {name} must credit {} with a link to its notice, got {line:?}",
                    supplier.name
                );
            }
            assert!(
                line.starts_with('\u{a9}'),
                "case {case:?}: source {name}'s credit line must open with the copyright sign, got {line:?}"
            );
            assert_eq!(
                line,
                attribution(),
                "case {case:?}: source {name} must report the catalogue's credit line"
            );
        }
    }
}

/// The layer list is the published style's own: every catalogue entry the
/// request leaves switched on is declared, each with an id no other layer
/// shares, the source and tile layer it reads, the geometry it filters to and
/// paint properties of its own type.
#[tokio::test]
async fn the_document_declares_the_published_layer_catalogue() {
    let emulator = Emulator::new();
    // The paint property each role must carry, derived from the role so a role
    // added to the catalogue is checked here too.
    let required_paint = |role: LayerRole| match role {
        LayerRole::Area | LayerRole::Shading => "fill-color",
        LayerRole::Extrusion => "fill-extrusion-color",
        LayerRole::Way | LayerRole::Casing | LayerRole::Shadow => "line-color",
        LayerRole::Label | LayerRole::Icon => "text-color",
    };

    // Every knob that switches a family on, so the whole catalogue is expected.
    let query = "traffic=All&terrain=Hillshade&contour-density=High\
                 &travel-modes=Truck&travel-modes=Transit&buildings=Buildings3D&political-view=IND";
    for style in [MapStyleKind::Standard, MapStyleKind::Monochrome] {
        for scheme in ColorSchemeKind::ALL {
            let case = format!("{}/{}?{query}", style.as_wire(), scheme.as_wire());
            let path = format!(
                "/v2/styles/{}/descriptor?color-scheme={}&{query}",
                style.as_wire(),
                scheme.as_wire()
            );
            let document = document(&emulator, &case, &path).await;
            let layers = document["layers"].as_array().cloned().unwrap_or_default();
            let by_id: BTreeMap<String, serde_json::Value> = layers
                .iter()
                .filter_map(|layer| {
                    layer["id"]
                        .as_str()
                        .map(|id| (id.to_string(), layer.clone()))
                })
                .collect();
            assert_eq!(
                by_id.len(),
                layers.len(),
                "case {case:?}: every layer must carry an id of its own, got {} layers for {} ids",
                layers.len(),
                by_id.len()
            );

            for spec in BASEMAP_LAYERS {
                let layer = by_id.get(spec.id).unwrap_or_else(|| {
                    panic!(
                        "case {case:?}: the published layer {} must be declared, got {:?}",
                        spec.id,
                        by_id.keys().collect::<Vec<_>>()
                    )
                });
                assert_eq!(
                    layer["type"].as_str(),
                    Some(spec.role.layer_type()),
                    "case {case:?}: layer {} must be a {} layer, got {}",
                    spec.id,
                    spec.role.layer_type(),
                    layer["type"]
                );
                assert_eq!(
                    layer["source-layer"].as_str(),
                    Some(spec.source_layer),
                    "case {case:?}: layer {} must read {}, got {}",
                    spec.id,
                    spec.source_layer,
                    layer["source-layer"]
                );
                let source = layer["source"].as_str().unwrap_or_default();
                assert!(
                    document["sources"][source].is_object(),
                    "case {case:?}: layer {} reads an undeclared source {source:?}",
                    spec.id
                );
                assert!(
                    layer["filter"].is_array(),
                    "case {case:?}: layer {} must filter to the geometry it draws, got {}",
                    spec.id,
                    layer["filter"]
                );
                let key = required_paint(spec.role);
                assert!(
                    !layer["paint"][key].is_null(),
                    "case {case:?}: layer {} must carry {key}, got {}",
                    spec.id,
                    layer["paint"]
                );
                // A line layer's width is a zoom interpolation, and an
                // interpolation's stops must ascend.
                if key == "line-color" {
                    let stops = layer["paint"]["line-width"]
                        .as_array()
                        .cloned()
                        .unwrap_or_else(|| {
                            panic!(
                                "case {case:?}: layer {} must state its width as an interpolation, got {}",
                                spec.id, layer["paint"]["line-width"]
                            )
                        });
                    let mut previous = f64::MIN;
                    for pair in stops[3..].chunks(2) {
                        let zoom = pair[0].as_f64().unwrap_or_else(|| {
                            panic!("case {case:?}: layer {} has a non-numeric stop", spec.id)
                        });
                        assert!(
                            zoom > previous,
                            "case {case:?}: layer {} width stops must ascend, got {zoom} after {previous}",
                            spec.id
                        );
                        previous = zoom;
                        let width = pair[1].as_f64().unwrap_or_default();
                        assert!(
                            width > 0.0,
                            "case {case:?}: layer {} must be drawn wider than nothing, got {width}",
                            spec.id
                        );
                    }
                }
                assert_eq!(
                    layer["minzoom"].as_u64(),
                    (spec.min_zoom > 0).then_some(u64::from(spec.min_zoom)),
                    "case {case:?}: layer {} must come in at zoom {}, got {}",
                    spec.id,
                    spec.min_zoom,
                    layer["minzoom"]
                );
            }
        }
    }
}

/// A casing outlines the carriageway above it and a shadow lifts a bridge off
/// what it crosses: the casing is the darker margin drawn on either side of a
/// gap the width of the way, so its outer extent is wider than the way, and the
/// shadow is wider still, softened, displaced and translucent.
#[tokio::test]
async fn a_casing_outlines_the_way_above_it() {
    let emulator = Emulator::new();
    // Row = (the way, its casing, its shadow or None) over the grades the
    // published network is drawn in, from the widest to the narrowest.
    let rows: [(&str, &str, Option<&str>); 5] = [
        (
            "bridge_motorway-trunk",
            "bridge_motorway-trunk-casing",
            Some("bridge_motorway-trunk-shadow"),
        ),
        ("road_primary", "road_primary-casing", None),
        ("road_tertiary", "road_tertiary-casing", None),
        (
            "bridge_service",
            "bridge_service-casing",
            Some("bridge_service-shadow"),
        ),
        ("tunnel_minor", "tunnel_minor-casing", None),
    ];
    let document = document(
        &emulator,
        "Standard/Light casings",
        "/v2/styles/Standard/descriptor?traffic=All",
    )
    .await;
    let by_id: BTreeMap<String, serde_json::Value> = document["layers"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|layer| {
            layer["id"]
                .as_str()
                .map(|id| (id.to_string(), layer.clone()))
        })
        .collect();

    // The first stop of one of a line layer's width interpolations: the width
    // the layer comes in at.
    let entry = |layer: &serde_json::Value, property: &str, case: &str| {
        layer["paint"][property][4].as_f64().unwrap_or_else(|| {
            panic!(
                "case {case:?}: a line layer's {property} is a zoom interpolation, got {}",
                layer["paint"][property]
            )
        })
    };
    let colour = |layer: &serde_json::Value, case: &str| {
        let text = layer["paint"]["line-color"].as_str().unwrap_or_default();
        parse_css(text)
            .unwrap_or_else(|| panic!("case {case:?}: expected an hsl() literal, got {text:?}"))
    };

    for (way_id, casing_id, shadow_id) in rows {
        let way = by_id
            .get(way_id)
            .unwrap_or_else(|| panic!("case {way_id:?}: the way must be declared"));
        let casing = by_id
            .get(casing_id)
            .unwrap_or_else(|| panic!("case {casing_id:?}: the casing must be declared"));
        let way_width = entry(way, "line-width", way_id);
        // The casing leaves a gap the width of the way it outlines and paints
        // its margin on either side of it, so what it covers is the gap plus
        // both margins.
        let gap = entry(casing, "line-gap-width", casing_id);
        let margin = entry(casing, "line-width", casing_id);
        assert!(
            (gap - way_width).abs() < 1e-9,
            "case {casing_id:?}: expected a gap the width of the way ({way_width}), got {gap}"
        );
        let casing_width = gap + 2.0 * margin;
        assert!(
            casing_width > way_width,
            "case {casing_id:?}: expected a casing wider than {way_width}, got {casing_width}"
        );
        let (_, _, way_light, way_alpha) = colour(way, way_id);
        let (_, _, casing_light, casing_alpha) = colour(casing, casing_id);
        assert!(
            casing_light < way_light,
            "case {casing_id:?}: expected a casing darker than lightness {way_light}%, got {casing_light}%"
        );
        assert_eq!(
            (way_alpha, casing_alpha),
            (OPAQUE, OPAQUE),
            "case {casing_id:?}: a carriageway and its casing are opaque"
        );

        let Some(shadow_id) = shadow_id else {
            assert!(
                !by_id.contains_key(&format!("{way_id}-shadow")),
                "case {way_id:?}: only a bridge is lifted off what it crosses"
            );
            continue;
        };
        let shadow = by_id
            .get(shadow_id)
            .unwrap_or_else(|| panic!("case {shadow_id:?}: the shadow must be declared"));
        let shadow_width = entry(shadow, "line-width", shadow_id);
        assert!(
            shadow_width > casing_width,
            "case {shadow_id:?}: expected a shadow wider than {casing_width}, got {shadow_width}"
        );
        // What makes it a shadow: seen through, softened and displaced, in the
        // map's own frame.
        let opacity = shadow["paint"]["line-opacity"].as_f64().unwrap_or(1.0);
        assert!(
            opacity < 1.0,
            "case {shadow_id:?}: a shadow is translucent, got opacity {opacity}"
        );
        assert!(
            shadow["paint"]["line-blur"].as_f64().unwrap_or_default() > 0.0,
            "case {shadow_id:?}: a shadow is softened, got {}",
            shadow["paint"]
        );
        assert_eq!(
            shadow["paint"]["line-translate-anchor"].as_str(),
            Some("map"),
            "case {shadow_id:?}: a shadow is displaced in the map's frame, got {}",
            shadow["paint"]
        );
        assert!(
            shadow["paint"]["line-translate"]
                .as_array()
                .is_some_and(|offset| offset.len() == 2),
            "case {shadow_id:?}: a shadow states how far it is displaced, got {}",
            shadow["paint"]
        );
    }
}

/// The variant block is part of every document and states what the published
/// style HAS, so it is the same whatever the request asked for; the light block
/// belongs to the published style rather than to the colour scheme.
#[tokio::test]
async fn the_document_always_reports_its_variants_and_its_light() {
    let emulator = Emulator::new();
    // Row = a query. The terrain values are the model's own `Terrain` enum, so
    // a request that selects a variant, one that selects the other and ones
    // that select none are all covered.
    let rows = [
        "",
        "traffic=All&buildings=Buildings3D",
        "terrain=Hillshade",
        "terrain=Terrain3D&poi-density=Off",
    ];
    let mut lights: BTreeSet<String> = BTreeSet::new();
    let mut advertised: BTreeSet<String> = BTreeSet::new();
    for query in rows {
        for (name, path) in style_cases() {
            let case = format!("{name}?{query}");
            let document = document(&emulator, &case, &format!("{path}&{query}")).await;
            let recorded = &document["metadata"]["aws:virtual-variant"];
            let entries = recorded.as_array().unwrap_or_else(|| {
                panic!("case {case:?}: the variant entry is part of the document, got {recorded}")
            });
            let ids: Vec<&str> = entries
                .iter()
                .flat_map(|entry| entry["variants"].as_array().into_iter().flatten())
                .filter_map(|variant| variant["id"].as_str())
                .collect();
            assert!(
                !ids.is_empty(),
                "case {case:?}: the block must state the variants the style has, got {recorded}"
            );
            for entry in entries {
                assert_eq!(
                    entry["key"].as_str(),
                    Some("terrain"),
                    "case {case:?}: a variant entry names the knob it varies, got {entry}"
                );
            }
            advertised.insert(recorded.to_string());
            lights.insert(document["light"].to_string());
        }
    }
    assert_eq!(
        advertised.len(),
        1,
        "the variants a style publishes do not depend on the request that read them, got {advertised:?}"
    );
    assert_eq!(
        lights.len(),
        1,
        "the light block belongs to the style, not to the scheme or the knobs, got {lights:?}"
    );
}

/// The requested political view is what the disputed-boundary layers draw. Such
/// a layer is part of every published document — a client switches views without
/// fetching another style — and the view in effect is what it selects: the
/// territories that view claims, on the attribute the tiles behind it carry, and
/// nothing at all when the request named no view.
#[tokio::test]
async fn the_requested_political_view_selects_the_boundary_alignment() {
    let emulator = Emulator::new();
    // The layers that draw an alignment only one view recognises.
    let disputed = [
        "admin_country-disputed",
        "admin_country-disputed-mask",
        "admin_region-disputed",
        "admin_region-disputed-mask",
    ];
    // Row = the view asked for, or None. Every view the catalogue has a
    // disputed territory for is a case, plus one request that names none; the
    // views come from `boundaries::DISPUTED_TERRITORIES`, so a view the model
    // adds is covered without this row list changing.
    let views: BTreeSet<&'static str> = supported_views().into_iter().collect();
    assert!(
        views.len() > 3,
        "the catalogue must have disputed territories for several views, got {views:?}"
    );
    let mut cases: Vec<Option<&str>> = vec![None];
    cases.extend(views.iter().map(|view| Some(*view)));

    for view in cases {
        let case = format!("Standard political-view={view:?}");
        let query = match view {
            Some(view) => format!("political-view={view}"),
            None => String::new(),
        };
        let document = document(
            &emulator,
            &case,
            &format!("/v2/styles/Standard/descriptor?{query}"),
        )
        .await;
        let by_id: BTreeMap<String, serde_json::Value> = document["layers"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|layer| {
                layer["id"]
                    .as_str()
                    .map(|id| (id.to_string(), layer.clone()))
            })
            .collect();
        // The de-facto boundary and the alternative alignment are both part of
        // the document, whatever the request asked for.
        for id in ["admin_country", "admin_region"].into_iter().chain(disputed) {
            assert!(
                by_id.contains_key(id),
                "case {case:?}: the document must declare {id}, got {:?}",
                by_id.keys().collect::<Vec<_>>()
            );
        }
        for id in disputed {
            // The clause that narrows the layer to a view, found by the
            // attribute it reads rather than by its position, so the clause
            // list can grow without this case moving with it.
            let clause = by_id[id]["filter"]
                .as_array()
                .into_iter()
                .flatten()
                .find(|clause| clause[1] == serde_json::json!(["get", "political_view"]))
                .cloned()
                .unwrap_or_else(|| {
                    panic!(
                        "case {case:?}: layer {id} must carry a clause on the view attribute, got {}",
                        by_id[id]["filter"]
                    )
                });
            // The selected views: the one asked for, and none otherwise.
            let selected = &clause[2][1];
            assert_eq!(
                selected,
                &serde_json::json!(view.into_iter().collect::<Vec<_>>()),
                "case {case:?}: layer {id} must select the territories {view:?} claims, got {}",
                by_id[id]["filter"]
            );
            let filter = by_id[id]["filter"].to_string();
            assert!(
                filter.contains("political_view"),
                "case {case:?}: layer {id} must filter on the view attribute, got {filter}"
            );
        }
        // The de-facto boundary is not narrowed by the view at all.
        let plain = by_id["admin_country"]["filter"].to_string();
        assert!(
            !plain.contains("political_view"),
            "case {case:?}: the de-facto boundary stands whatever the view, got {plain}"
        );
    }
}

/// A layer whose tile layer no declared source carries is NOT declared: the
/// published catalogue holds families that only a knob brings into the tiles,
/// and a layer with nothing behind it would draw nothing.
#[tokio::test]
async fn a_layer_is_declared_only_when_its_tiles_carry_it() {
    let emulator = Emulator::new();
    // Row = (query, the tile layers the request puts in the tiles). Every other
    // tile layer the catalogue names must leave its layers undeclared.
    let rows: [(&str, &[&str]); 5] = [
        ("", &[]),
        ("traffic=Congestion", &["traffic_flow"]),
        ("traffic=All", &["traffic_flow", "traffic_incidents"]),
        (
            "contour-density=Medium&terrain=Hillshade&travel-modes=Truck",
            &["contour_lines", "hillshade", "logistics"],
        ),
        ("travel-modes=Transit", &["transit"]),
    ];
    // The tile layers that are in the basemap tiles whatever the request asks.
    let always: BTreeSet<&str> = BASEMAP_LAYERS
        .iter()
        .map(|spec: &StyleLayerSpec| spec.source_layer)
        .filter(|name| {
            !matches!(
                *name,
                "traffic_flow"
                    | "traffic_incidents"
                    | "contour_lines"
                    | "hillshade"
                    | "logistics"
                    | "transit"
            )
        })
        .collect();

    for (query, added) in rows {
        let case = format!("Standard?{query}");
        let document = document(
            &emulator,
            &case,
            &format!("/v2/styles/Standard/descriptor?{query}"),
        )
        .await;
        let declared: BTreeSet<&str> = document["layers"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|layer| layer["id"].as_str())
            .collect();
        for spec in BASEMAP_LAYERS {
            let behind_it = always.contains(spec.source_layer) || added.contains(&spec.source_layer);
            // A gated layer is a separate rule, checked where its knob is.
            if spec.gate != LayerGate::Always {
                continue;
            }
            assert_eq!(
                declared.contains(spec.id),
                behind_it,
                "case {case:?}: layer {} reads {} \u{2014} expected declared={behind_it}, got {}",
                spec.id,
                spec.source_layer,
                declared.contains(spec.id)
            );
        }
    }
}

/// A published layer selects the features it draws on the DATA the tiles carry:
/// its feature class, the grade of the network it draws (the alignment under
/// the ground requires the tunnel attribute, the one over it the bridge
/// attribute, the one on it neither), the exclusions its network publishes (the
/// serviced ways, which only the layer that draws them selects, and the grade
/// marked as no longer in use), and the geometry guard LAST.
#[tokio::test]
async fn a_published_layer_selects_its_class_grade_and_exclusions() {
    let emulator = Emulator::new();
    // The two clauses every layer of a network carries after its grade.
    let no_service = serde_json::json!(["!", ["has", "service"]]);
    let not_disused = serde_json::json!([
        "case",
        [
            "all",
            ["has", "kind_detail"],
            ["==", ["get", "kind_detail"], "disused"]
        ],
        false,
        true
    ]);
    let line = serde_json::json!(["==", ["geometry-type"], "LineString"]);
    let polygon = serde_json::json!(["==", ["geometry-type"], "Polygon"]);
    let class = |attribute: &str, values: &[&str]| match values {
        // A published filter states a single class as a comparison and a class
        // LIST as a match.
        [only] => serde_json::json!(["==", ["get", attribute], only]),
        _ => serde_json::json!(["match", ["get", attribute], values, true, false]),
    };

    // Row = (layer, the whole filter the rule states for it): the three grades
    // of one network, two grades of another whose class list its ids state, the
    // layer that DRAWS the serviced ways, and two layers of tile layers that
    // have no grade at all.
    let rows: Vec<(&str, serde_json::Value)> = vec![
        (
            "rail_tunnel",
            serde_json::json!([
                "all",
                class("kind", &["transit", "rail"]),
                ["has", "is_tunnel"],
                no_service,
                not_disused,
                line
            ]),
        ),
        (
            "rail_bridge",
            serde_json::json!([
                "all",
                class("kind", &["transit", "rail"]),
                ["has", "is_bridge"],
                no_service,
                not_disused,
                line
            ]),
        ),
        (
            "rail_road",
            serde_json::json!([
                "all",
                class("kind", &["transit", "rail"]),
                ["!", ["has", "is_tunnel"]],
                ["!", ["has", "is_bridge"]],
                no_service,
                not_disused,
                line
            ]),
        ),
        (
            "road_motorway-trunk",
            serde_json::json!([
                "all",
                class("kind", &["motorway", "trunk"]),
                ["!", ["has", "is_tunnel"]],
                ["!", ["has", "is_bridge"]],
                no_service,
                not_disused,
                line
            ]),
        ),
        (
            "tunnel_primary",
            serde_json::json!([
                "all",
                class("kind", &["primary"]),
                ["has", "is_tunnel"],
                no_service,
                not_disused,
                line
            ]),
        ),
        (
            "road_service",
            serde_json::json!([
                "all",
                class("kind", &["service"]),
                ["!", ["has", "is_tunnel"]],
                ["!", ["has", "is_bridge"]],
                not_disused,
                line
            ]),
        ),
        (
            "water_waterway",
            serde_json::json!(["all", class("kind", &["waterway"]), line]),
        ),
        (
            "landuse_glacier",
            serde_json::json!(["all", class("kind", &["glacier"]), polygon]),
        ),
    ];
    let mut checked = 0_usize;

    for (case, path) in style_cases() {
        let document = document(&emulator, &case, &path).await;
        let by_id: BTreeMap<String, serde_json::Value> = document["layers"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|layer| {
                layer["id"]
                    .as_str()
                    .map(|id| (id.to_string(), layer.clone()))
            })
            .collect();
        for (id, filter) in &rows {
            // A style whose tiles are imagery declares no vector layer at all,
            // so the rule is checked on the documents that carry them.
            let Some(layer) = by_id.get(*id) else {
                continue;
            };
            assert_eq!(
                &layer["filter"],
                filter,
                "case {case:?}: layer {id} must select its class, grade and exclusions, got {}",
                layer["filter"]
            );
            checked += 1;
        }
    }
    assert!(
        checked >= rows.len(),
        "every row must be checked on the documents that declare it, checked {checked}"
    );
}

/// The two stop lists a published release states a line width with, as
/// `(zoom, width)` pairs: the detail-zoom ramp of an ALIGNMENT, stated for a
/// stroke one style pixel wide at its first stop, and the whole-pixel ramp of a
/// railway's TIES.
///
/// Source: the style documents the Maps style-descriptor endpoint publishes —
/// `rail_tunnel` carries the first list (one style pixel where it comes in) and
/// `rail_tie_tunnel` the second. The recorded excerpt states the first five stop
/// values of each; the remaining tie stops (19/8, 20/9) continue the same list
/// to the top of the style's zoom range.
const PUBLISHED_ALIGNMENT_STOPS: &[(f64, f64)] = &[(15.0, 1.0), (17.0, 1.5), (20.0, 2.0)];
const PUBLISHED_TIE_STOPS: &[(f64, f64)] = &[
    (14.0, 4.0),
    (15.0, 5.0),
    (16.0, 5.0),
    (17.0, 6.0),
    (18.0, 7.0),
    (19.0, 8.0),
    (20.0, 9.0),
];

/// The `(zoom, width)` stops of one `interpolate` expression, or `None` when
/// the value is not one.
fn width_stops(value: &serde_json::Value) -> Option<Vec<(f64, f64)>> {
    let ramp = value.as_array()?;
    (ramp.first()?.as_str() == Some("interpolate")).then_some(())?;
    Some(
        ramp[3..]
            .chunks(2)
            .filter_map(|pair| Some((pair[0].as_f64()?, pair.get(1)?.as_f64()?)))
            .collect(),
    )
}

/// A line layer states its width with the stop list the published release
/// carries for it: the zooms are the release's own and the expression ENDS at
/// the last of them, rather than running a stop per integer zoom over the
/// layer's zoom range.
///
/// Asserted twice over: on the two layers whose published ramps are known
/// verbatim, in every published style and colour scheme; and over EVERY line
/// layer of every document — the ways, the casings and the gaps they leave,
/// the boundaries, the contour lines and the traffic and travel-mode families
/// — whose ramp must be its family's published list scaled to the width that
/// layer's stroke comes in at.
#[tokio::test]
async fn a_line_layers_width_ramp_is_the_published_stop_list() {
    let emulator = Emulator::new();
    let top = f64::from(assets::STYLE_MAX_ZOOM);
    let mut checked = 0_u32;
    let mut verbatim = 0_u32;
    for (case, path) in style_cases() {
        // Every knob that adds a line family, so the contour and traffic
        // families are covered too and not only the always-on ones.
        let path = format!("{path}&traffic=All&contour-density=High&travel-modes=Truck");
        let document = document(&emulator, &case, &path).await;
        for layer in document["layers"].as_array().into_iter().flatten() {
            if layer["type"] != "line" {
                continue;
            }
            let id = layer["id"].as_str().unwrap_or_default().to_string();
            // The layers the recorded documents state verbatim: their ramp is
            // the published list itself, stop for stop.
            let published = match id.as_str() {
                "rail_tunnel" => Some(PUBLISHED_ALIGNMENT_STOPS),
                "rail_tie_tunnel" => Some(PUBLISHED_TIE_STOPS),
                _ => None,
            };
            if let Some(want) = published {
                let got = width_stops(&layer["paint"]["line-width"]).unwrap_or_default();
                assert_eq!(
                    got,
                    want.to_vec(),
                    "case {case:?}: layer {id} must state the published ramp {want:?}, got {}",
                    layer["paint"]["line-width"]
                );
                verbatim += 1;
            }
            // Which list the layer's family is published with: the ties of a
            // railway are stated across the track, everything else along it.
            let shape = if id.contains("_tie") {
                PUBLISHED_TIE_STOPS
            } else {
                PUBLISHED_ALIGNMENT_STOPS
            };
            for property in ["line-width", "line-gap-width"] {
                let Some(stops) = width_stops(&layer["paint"][property]) else {
                    // Only a casing declares a gap; every line layer declares
                    // a width.
                    assert_ne!(
                        property, "line-width",
                        "case {case:?}: layer {id} must state its width as an interpolation, got {}",
                        layer["paint"][property]
                    );
                    continue;
                };
                let base = stops.first().map(|stop| stop.1).unwrap_or_default();
                assert!(
                    base > 0.0,
                    "case {case:?}: layer {id} must be drawn wider than nothing, got {}",
                    layer["paint"][property]
                );
                let zooms: Vec<f64> = stops.iter().map(|stop| stop.0).collect();
                let want: Vec<f64> = shape.iter().map(|stop| stop.0).collect();
                assert_eq!(
                    zooms, want,
                    "case {case:?}: layer {id}'s {property} must state the published stops \
                     {want:?} and end there, got {}",
                    layer["paint"][property]
                );
                assert_eq!(
                    zooms.last().copied(),
                    Some(top),
                    "case {case:?}: layer {id}'s {property} must reach the top of the style's \
                     range ({top}), got {}",
                    layer["paint"][property]
                );
                // Every further stop is the published multiple of the width the
                // stroke comes in at, stated to two decimals.
                let scale = shape.first().map(|stop| stop.1).unwrap_or(1.0);
                for ((zoom, width), (_, stop)) in stops.iter().zip(shape) {
                    let want = ((base * stop / scale) * 100.0).round() / 100.0;
                    assert!(
                        (width - want).abs() < 1e-9,
                        "case {case:?}: layer {id}'s {property} must be {want} at zoom {zoom}, \
                         got {width}"
                    );
                }
                checked += 1;
            }
        }
    }
    assert!(
        checked > 100 && verbatim >= 2,
        "the rule must be checked over the published line layers, checked {checked} ramps and \
         {verbatim} verbatim"
    );
}

/// A railway is painted from the published track colour, not from the
/// carriageway colour: the two differ in every published style, the track is
/// the darker of them, and the schemes the record publishes a track colour for
/// state exactly that colour.
#[tokio::test]
async fn a_railway_is_painted_from_its_own_track_colour() {
    let emulator = Emulator::new();
    // Row = (style, scheme, the track colour the published document states), for
    // the schemes the record publishes one for. Source: the style documents the
    // Maps style-descriptor endpoint publishes.
    let published = [
        (
            MapStyleKind::Standard,
            ColorSchemeKind::Dark,
            "hsl(196, 10%, 18%)",
        ),
        (
            MapStyleKind::Monochrome,
            ColorSchemeKind::Light,
            "hsl(228, 0%, 91%)",
        ),
    ];
    let mut checked = 0_usize;

    for style in MapStyleKind::ALL {
        for scheme in ColorSchemeKind::ALL {
            let case = format!("{}/{}", style.as_wire(), scheme.as_wire());
            let document = document(
                &emulator,
                &case,
                &format!(
                    "/v2/styles/{}/descriptor?color-scheme={}",
                    style.as_wire(),
                    scheme.as_wire()
                ),
            )
            .await;
            let colour = |id: &str| {
                document["layers"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .find(|layer| layer["id"] == id)
                    .and_then(|layer| layer["paint"]["line-color"].as_str())
                    .map(ToString::to_string)
            };
            // A style whose tiles are imagery declares no vector layer at all.
            let Some(track) = colour("rail_road") else {
                continue;
            };
            checked += 1;
            // Every grade of the railway is painted from the one entry.
            for id in ["rail_tunnel", "rail_bridge", "rail_tie"] {
                assert_eq!(
                    colour(id).as_deref(),
                    Some(track.as_str()),
                    "case {case:?}: {id} is the same network as rail_road, so it is painted from \
                     the same entry"
                );
            }
            let carriageway = colour("road_minor")
                .unwrap_or_else(|| panic!("case {case:?}: road_minor must be painted"));
            assert_ne!(
                track, carriageway,
                "case {case:?}: a railway is not painted from the carriageway colour"
            );
            let (_, _, track_light, _) = parse_css(&track)
                .unwrap_or_else(|| panic!("case {case:?}: expected an hsl() literal, got {track}"));
            let (_, _, road_light, _) = parse_css(&carriageway).unwrap_or_else(|| {
                panic!("case {case:?}: expected an hsl() literal, got {carriageway}")
            });
            assert!(
                track_light < road_light,
                "case {case:?}: the track is drawn darker than the carriageway, got {track_light}% \
                 against {road_light}%"
            );
            if let Some((_, _, literal)) = published
                .iter()
                .find(|(row_style, row_scheme, _)| *row_style == style && *row_scheme == scheme)
            {
                assert_eq!(
                    track, *literal,
                    "case {case:?}: expected the published track colour {literal}, got {track}"
                );
            }
        }
    }
    assert!(
        checked >= published.len(),
        "the rule must be checked on every style that declares a railway, checked {checked}"
    );
}

/// A layer the published release draws only up to a zoom states that zoom as
/// its own `maxzoom`, and no other layer states one.
///
/// A layer is bounded exactly where the release declares a more detailed
/// drawing of the same data: a coarse `_lowzoom` band stops where its
/// full-detail sibling comes in, and the generalized land cover stops where the
/// detailed land-use surfaces arrive. The rows below are read from the
/// catalogue itself — the sibling's own entry zoom — rather than written out,
/// so a band added to the catalogue is covered here too.
#[tokio::test]
async fn a_published_layer_is_bounded_where_its_detailed_drawing_takes_over() {
    let emulator = Emulator::new();
    // The generalized land-cover classes the detailed land-use surfaces
    // supersede, and the zoom those surfaces come in at. Source: the style
    // documents the Maps style-descriptor endpoint publishes (the same catalog
    // the layer ids are read from).
    let generalized_cover = ["landuse_desert", "landuse_urban"];
    let detailed_land_use_zoom = 12_u64;
    // What each catalogue entry must report, derived from the catalogue.
    let entry_zoom = |id: &str| {
        BASEMAP_LAYERS
            .iter()
            .find(|spec| spec.id == id)
            .map(|spec| u64::from(spec.min_zoom))
    };
    let expected = |spec: &StyleLayerSpec| -> Option<u64> {
        if let Some(detailed) = spec.id.strip_suffix("_lowzoom") {
            return entry_zoom(detailed);
        }
        generalized_cover
            .contains(&spec.id)
            .then_some(detailed_land_use_zoom)
    };
    // Every knob that switches a family on, so the whole catalogue is checked.
    let query = "traffic=All&terrain=Hillshade&contour-density=High\
                 &travel-modes=Truck&travel-modes=Transit&buildings=Buildings3D&political-view=IND";
    let mut bounded = 0_u32;

    for style in [MapStyleKind::Standard, MapStyleKind::Monochrome] {
        for scheme in ColorSchemeKind::ALL {
            let case = format!("{}/{}?{query}", style.as_wire(), scheme.as_wire());
            let document = document(
                &emulator,
                &case,
                &format!(
                    "/v2/styles/{}/descriptor?color-scheme={}&{query}",
                    style.as_wire(),
                    scheme.as_wire()
                ),
            )
            .await;
            let by_id: BTreeMap<String, serde_json::Value> = document["layers"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|layer| {
                    layer["id"]
                        .as_str()
                        .map(|id| (id.to_string(), layer.clone()))
                })
                .collect();
            for spec in BASEMAP_LAYERS {
                let Some(layer) = by_id.get(spec.id) else {
                    continue;
                };
                let want = expected(spec);
                assert_eq!(
                    layer["maxzoom"].as_u64(),
                    want,
                    "case {case:?}: layer {} must report maxzoom {want:?}, got {}",
                    spec.id,
                    layer["maxzoom"]
                );
                if let Some(max_zoom) = want {
                    bounded += 1;
                    assert!(
                        u64::from(spec.min_zoom) < max_zoom,
                        "case {case:?}: layer {} is drawn between its bounds, got {} to {max_zoom}",
                        spec.id,
                        spec.min_zoom
                    );
                }
            }
        }
    }
    assert!(
        bounded > 0,
        "the published bands and generalized cover must be checked, checked {bounded}"
    );
}

/// A line layer the published release draws as a BROKEN stroke states the
/// pattern it is broken with, and a layer drawn as one continuous stroke states
/// none.
///
/// The rows span the three dashed families — a railway's ties, the alternative
/// alignment a political view recognises and a path — the mask that hides a
/// replaced boundary rather than drawing one, and two continuous families, over
/// every published style that carries vector layers.
#[tokio::test]
async fn a_broken_stroke_states_the_pattern_it_is_broken_with() {
    let emulator = Emulator::new();
    // Row = (layer, the dash pattern its published definition states, or None
    // for a continuous stroke). Source: the style documents the Maps
    // style-descriptor endpoint publishes.
    let rows: [(&str, Option<&[f64]>); 10] = [
        ("rail_tie", Some(&[0.2, 2.0])),
        ("rail_tie_tunnel", Some(&[0.2, 2.0])),
        ("rail_tie_bridge", Some(&[0.2, 2.0])),
        ("admin_country-disputed", Some(&[3.0, 2.0])),
        ("admin_region-disputed", Some(&[3.0, 2.0])),
        ("road_path", Some(&[1.0, 1.5])),
        ("bridge_path", Some(&[1.0, 1.5])),
        // A mask hides the line a view replaces; it is not itself a boundary.
        ("admin_country-disputed-mask", None),
        ("road_minor", None),
        ("admin_country", None),
    ];
    let mut checked = 0_u32;

    for (case, path) in style_cases() {
        let document = document(&emulator, &case, &path).await;
        let by_id: BTreeMap<String, serde_json::Value> = document["layers"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|layer| {
                layer["id"]
                    .as_str()
                    .map(|id| (id.to_string(), layer.clone()))
            })
            .collect();
        for (id, dash) in rows {
            // A style whose tiles are imagery declares no vector layer at all.
            let Some(layer) = by_id.get(id) else {
                continue;
            };
            let served = layer["paint"]["line-dasharray"].clone();
            match dash {
                Some(pattern) => assert_eq!(
                    served,
                    serde_json::json!(pattern),
                    "case {case:?}: layer {id} is drawn broken, so it must state {pattern:?}, got {served}"
                ),
                None => assert!(
                    served.is_null(),
                    "case {case:?}: layer {id} is drawn as one continuous stroke, got {served}"
                ),
            }
            checked += 1;
        }
    }
    assert!(
        checked >= rows.len() as u32,
        "every row must be checked on the documents that declare it, checked {checked}"
    );
}

/// Every layer states the whole property set its ROLE needs, so a renderer
/// never has to default one: how a stroke is capped and joined, the gap a
/// casing leaves around the way it outlines, what makes a shadow a shadow, how
/// a fill's edge is drawn, how a label is set, and how an icon is placed.
#[tokio::test]
async fn a_published_layer_states_the_properties_its_role_needs() {
    let emulator = Emulator::new();
    // The properties each role must declare, in the block that carries them.
    let layout_of = |role: LayerRole| -> Vec<&'static str> {
        match role {
            LayerRole::Way | LayerRole::Casing | LayerRole::Shadow => {
                vec!["line-cap", "line-join"]
            }
            LayerRole::Label => vec![
                "text-field",
                "text-font",
                "text-size",
                "text-letter-spacing",
                "text-line-height",
                "text-max-width",
                "text-padding",
            ],
            LayerRole::Icon => vec![
                "text-field",
                "text-font",
                "text-size",
                "text-letter-spacing",
                "text-line-height",
                "text-max-width",
                "text-padding",
                "icon-image",
                "icon-anchor",
                "icon-rotation-alignment",
                "text-anchor",
                "text-offset",
            ],
            LayerRole::Area | LayerRole::Shading | LayerRole::Extrusion => Vec::new(),
        }
    };
    let paint_of = |role: LayerRole| -> Vec<&'static str> {
        match role {
            LayerRole::Area | LayerRole::Shading => {
                vec!["fill-color", "fill-antialias", "fill-outline-color", "fill-translate-anchor"]
            }
            LayerRole::Extrusion => vec!["fill-extrusion-color", "fill-extrusion-height"],
            LayerRole::Way => vec!["line-color", "line-width"],
            LayerRole::Casing => vec!["line-color", "line-width", "line-gap-width"],
            LayerRole::Shadow => vec![
                "line-color",
                "line-width",
                "line-blur",
                "line-opacity",
                "line-translate",
                "line-translate-anchor",
            ],
            LayerRole::Label | LayerRole::Icon => vec![
                "text-color",
                "text-halo-color",
                "text-halo-width",
                "text-halo-blur",
            ],
        }
    };
    // Every knob that switches a family on, so every role is covered.
    let query = "traffic=All&terrain=Hillshade&contour-density=High\
                 &travel-modes=Truck&travel-modes=Transit&buildings=Buildings3D";
    let mut roles: BTreeSet<&'static str> = BTreeSet::new();

    for style in [MapStyleKind::Standard, MapStyleKind::Monochrome] {
        for scheme in ColorSchemeKind::ALL {
            let case = format!("{}/{}?{query}", style.as_wire(), scheme.as_wire());
            let document = document(
                &emulator,
                &case,
                &format!(
                    "/v2/styles/{}/descriptor?color-scheme={}&{query}",
                    style.as_wire(),
                    scheme.as_wire()
                ),
            )
            .await;
            let by_id: BTreeMap<String, serde_json::Value> = document["layers"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|layer| {
                    layer["id"]
                        .as_str()
                        .map(|id| (id.to_string(), layer.clone()))
                })
                .collect();
            for spec in BASEMAP_LAYERS {
                let Some(layer) = by_id.get(spec.id) else {
                    continue;
                };
                roles.insert(spec.role.layer_type());
                for (block, properties) in [
                    ("layout", layout_of(spec.role)),
                    ("paint", paint_of(spec.role)),
                ] {
                    for property in properties {
                        assert!(
                            !layer[block][property].is_null(),
                            "case {case:?}: layer {} is a {:?} layer, so its {block} must state \
                             {property}, got {}",
                            spec.id,
                            spec.role,
                            layer[block]
                        );
                    }
                }
                // A fill's edge is smoothed, and every displacement is measured
                // in the map's own frame.
                if matches!(spec.role, LayerRole::Area | LayerRole::Shading) {
                    assert_eq!(
                        layer["paint"]["fill-antialias"].as_bool(),
                        Some(true),
                        "case {case:?}: layer {} must smooth its edge, got {}",
                        spec.id,
                        layer["paint"]
                    );
                    assert_eq!(
                        layer["paint"]["fill-translate-anchor"].as_str(),
                        Some("map"),
                        "case {case:?}: layer {} is anchored to the map, got {}",
                        spec.id,
                        layer["paint"]
                    );
                }
                // The alignment carried under the ground is seen through what
                // covers it; the one on it and the one over it are not.
                if style_layers::is_network(spec) && !spec.role.is_symbol() {
                    let opacity = layer["paint"]["line-opacity"].as_f64();
                    let is_tunnel =
                        style_layers::grade(spec) == style_layers::LayerGrade::Tunnel;
                    match (is_tunnel, spec.role) {
                        (true, _) | (_, LayerRole::Shadow) => assert!(
                            opacity.is_some_and(|value| value > 0.0 && value < 1.0),
                            "case {case:?}: layer {} is drawn through, got {:?}",
                            spec.id,
                            layer["paint"]["line-opacity"]
                        ),
                        _ => assert!(
                            opacity.is_none(),
                            "case {case:?}: layer {} is drawn opaque, so it states no opacity, \
                             got {:?}",
                            spec.id,
                            layer["paint"]["line-opacity"]
                        ),
                    }
                }
                // An administrative name is set in capitals; no other family
                // transforms its text.
                if spec.role.is_symbol() {
                    let transform = layer["layout"]["text-transform"].as_str();
                    let expected = (spec.source_layer == ADMIN_LAYER).then_some("uppercase");
                    assert_eq!(
                        transform, expected,
                        "case {case:?}: layer {} must report text-transform {expected:?}, got {}",
                        spec.id, layer["layout"]["text-transform"]
                    );
                }
            }
        }
    }
    assert_eq!(
        roles,
        BTreeSet::from(["fill", "fill-extrusion", "line", "symbol"]),
        "every published layer type must be exercised, got {roles:?}"
    );
}

/// One row of [`the_sprite_base_addresses_the_endpoint_that_served_the_descriptor`]:
/// the request's URI, its `Host`, and the `x-forwarded-*` fields a front end
/// put on it.
type SpriteAddressingCase = (
    &'static str,
    &'static str,
    &'static [(&'static str, &'static str)],
);

/// The sprite base the document advertises addresses the ENDPOINT THAT SERVED
/// IT — the address this process is served at, whatever authority the request
/// carried — and names it in the path form the model binds `GetSprites` at
/// (`/v2/styles/{Style}/{ColorScheme}/{Variant}/sprites/{FileName}`, with
/// `FileName` matching `^sprites(@2x)?\.(png|json)$`) — so a client that
/// fetched the style can fetch its icons from the same place it fetched the
/// style.
///
/// The rows vary every authority signal a request can carry, because that is
/// what the announced address must NOT be read from: a caller that states a
/// loopback address and port of its own, a caller that resolved a service
/// hostname, and a caller behind a front end that states a host, a port and a
/// protocol all read back the one address this emulator answers on. Each row's
/// base is then FETCHED, with each file name the model admits, at the authority
/// it names.
#[tokio::test]
async fn the_sprite_base_addresses_the_endpoint_that_served_the_descriptor() {
    let emulator = Emulator::new();
    let rows: [SpriteAddressingCase; 4] = [
        (
            "/v2/styles/Standard/descriptor?color-scheme=Dark",
            "127.0.0.1:35699",
            &[],
        ),
        (
            "https://127.0.0.1:41955/v2/styles/Monochrome/descriptor?color-scheme=Light",
            "127.0.0.1:41955",
            &[],
        ),
        ("/v2/styles/Standard/descriptor?color-scheme=Light", HOST, &[]),
        (
            "/v2/styles/Hybrid/descriptor?color-scheme=Dark",
            HOST,
            &[
                ("x-forwarded-host", "192.168.1.9"),
                ("x-forwarded-port", "8443"),
                ("x-forwarded-proto", "http"),
            ],
        ),
    ];

    for (uri, host, forwarded) in rows {
        let case = format!("{uri} host={host} forwarded={forwarded:?}");
        let mut builder = http::Request::builder()
            .method(http::Method::GET)
            .uri(uri)
            .header(http::header::HOST, host)
            .header(
                http::header::AUTHORIZATION,
                authorization_for(SIGNING_REGION),
            );
        for (field, value) in forwarded {
            builder = builder.header(*field, *value);
        }
        let response = emulator
            .router
            .dispatch(
                builder
                    .body(bytes::Bytes::new())
                    .expect("a well-formed test request"),
            )
            .await;
        assert_ok(&case, &response);
        let document: serde_json::Value = serde_json::from_slice(response.body().as_ref())
            .unwrap_or_else(|error| panic!("case {case:?}: must be JSON, got {error}"));
        let sprite = document["sprite"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: a style must advertise a sprite base"))
            .to_string();

        // The base is rooted at the endpoint that answered this very request.
        assert!(
            sprite.starts_with(&format!("{SERVED_AT}/v2/styles/")),
            "case {case:?}: expected a sprite base under {SERVED_AT}, got {sprite}"
        );
        // ...in the path form the model binds the sprite routes at: the style,
        // the colour scheme and the variant, then the sheet the client appends
        // its file name to.
        let path = path_of(&sprite);
        let segments: Vec<&str> = path.trim_start_matches('/').split('/').collect();
        assert_eq!(
            (segments.first(), segments.get(1), segments.get(5), segments.get(6), segments.len()),
            (Some(&"v2"), Some(&"styles"), Some(&"sprites"), Some(&"sprites"), 7),
            "case {case:?}: expected /v2/styles/{{Style}}/{{ColorScheme}}/{{Variant}}/sprites/sprites, got {path}"
        );

        // Every file name the model admits is served at that very authority.
        let uri: http::Uri = sprite.parse().expect("a sprite base must be a URL");
        let authority = uri
            .authority()
            .map(http::uri::Authority::as_str)
            .unwrap_or_default()
            .to_string();
        for file in [".png", ".json", "@2x.png", "@2x.json"] {
            let request = http::Request::builder()
                .method(http::Method::GET)
                .uri(format!("{path}{file}"))
                .header(http::header::HOST, &authority)
                .header(
                    http::header::AUTHORIZATION,
                    authorization_for(SIGNING_REGION),
                )
                .body(bytes::Bytes::new())
                .expect("a well-formed test request");
            let served = emulator.router.dispatch(request).await;
            assert_ok(&format!("{case} sprite {file}"), &served);
            assert!(
                !served.body().is_empty(),
                "case {case:?}: the advertised sprite base must serve {file}"
            );
        }
    }
}
