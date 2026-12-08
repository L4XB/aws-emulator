// SPDX-License-Identifier: CC0-1.0

//! `GetSprites`: the footprint each published sheet reports for a route shield,
//! and how the offsets of two sheets move apart when they publish one plate
//! differently.
//!
//! A sprite index entry carries the icon's own pixel `width`/`height` and the
//! `x`/`y` at which the sheet packs it, so a client can crop that icon out of
//! `sprites.png`. Two things follow, and are what this suite holds the service
//! to over EVERY sheet the catalog publishes rather than over one of them:
//!
//! * a footprint is the published artwork's own size, read per sheet — the
//!   published indexes of this catalog do not all report one icon name at the
//!   same rectangle, exactly as they do not all carry the same icon names — so
//!   no sheet may be served another sheet's plate;
//! * an entry's `x` is the running sum of the widths of the icons listed before
//!   it on its row, so two sheets that publish one plate at different widths
//!   part company at that plate by exactly that difference, and stay apart by
//!   the accumulated difference along the rest of the row.
//!
//! The published figures themselves are pinned by the golden tables in
//! `map_assets.rs`; what is checked here is that the whole of every sheet
//! follows from them. Source for the figures, as there: the `sprites.json`
//! index the Maps asset endpoint serves for a sheet, which the icon catalog
//! `GetSprites`' own model documentation points at ("Style iconography with
//! sprites" in the Amazon Location Service Developer Guide).

use service_com_amazonaws_geomaps_mapsservice::state::{
    route_shield_box, ColorSchemeKind, MapStyleKind,
};

use crate::map_assets::{entry_rectangle, sprite_index, Emulator};

/// Both files the modelled `FileName` pattern admits for an index, with the
/// pixel ratio each one is served at.
const INDEX_FILES: [(&str, u32); 2] = [("sprites.json", 1), ("sprites@2x.json", 2)];

/// The other colour scheme of the catalog: the sheet whose plates a request for
/// this one must NOT be answered with.
fn the_other_scheme(scheme: ColorSchemeKind) -> ColorSchemeKind {
    match scheme {
        ColorSchemeKind::Light => ColorSchemeKind::Dark,
        ColorSchemeKind::Dark => ColorSchemeKind::Light,
    }
}

/// One index entry of a route shield: its name, offset and width on the row it
/// is packed on.
type PackedPlate = (String, u32, u32);

/// The route shields of `index`, by the row they are packed on, each row
/// ordered left to right. The `shield-hgv-*` restriction signs are included:
/// they are packed on the same rows and so carry the offsets too.
fn shield_rows(
    case: &str,
    index: &serde_json::Map<String, serde_json::Value>,
) -> std::collections::BTreeMap<u32, Vec<PackedPlate>> {
    let mut rows: std::collections::BTreeMap<u32, Vec<PackedPlate>> = Default::default();
    for (name, entry) in index {
        let (x, y, width, _) = entry_rectangle(case, name, entry);
        rows.entry(y).or_default().push((name.clone(), x, width));
    }
    for row in rows.values_mut() {
        row.sort_by_key(|(_, x, _)| *x);
    }
    rows
}

/// Every route shield of every sheet is reported at the footprint the catalog
/// carries for THAT sheet's colour scheme — not at the other scheme's figure,
/// and not at one figure for the whole service.
#[tokio::test]
async fn each_sheet_reports_the_plate_its_own_scheme_publishes() {
    let emulator = Emulator::new();
    for style in MapStyleKind::ALL {
        for scheme in ColorSchemeKind::ALL {
            let other = the_other_scheme(scheme);
            for (file, ratio) in INDEX_FILES {
                let sheet = format!("{}/{}/{file}", style.as_wire(), scheme.as_wire());
                let index = sprite_index(&emulator, style, scheme, file).await;
                // How many of this sheet's plates the two schemes publish
                // differently: unless the catalog carries at least one, this
                // check could not tell the two sheets' indexes apart.
                let mut told_apart = 0_u32;
                let mut shields = 0_u32;
                for (name, entry) in &index {
                    let Some(rest) = name.strip_prefix("shield-") else {
                        continue;
                    };
                    if rest.starts_with("hgv-") {
                        // The restriction signs are a family square, not a
                        // plate of the route-shield catalog.
                        continue;
                    }
                    shields += 1;
                    let case = format!("{sheet}/{name}");
                    let (_, _, width, height) = entry_rectangle(&case, name, entry);
                    let (published_width, published_height) = route_shield_box(scheme, name);
                    assert_eq!(
                        (width, height),
                        (published_width * ratio, published_height * ratio),
                        "case {case:?}: expected the {}x{} plate this sheet's scheme publishes, \
                         got {width}x{height}",
                        published_width * ratio,
                        published_height * ratio
                    );
                    if route_shield_box(other, name) != (published_width, published_height) {
                        told_apart += 1;
                    }
                }
                assert!(
                    shields > 50 && told_apart > 0,
                    "case {sheet:?}: expected the index to carry the shield catalog, including at \
                     least one plate the two schemes publish differently, got {shields} shields \
                     of which {told_apart} differ between the schemes"
                );
            }
        }
    }
}

/// Two sheets that publish one plate at different widths report every entry
/// after it on that row apart by exactly the accumulated difference: an offset
/// is the running sum of the widths before it, so nothing else can move it.
///
/// Rows of the comparison: every row the two schemes' indexes pack the same
/// icons on, over every style and both pixel ratios — so the rule is checked
/// over the whole sheet rather than over the entries a report happened to name.
#[tokio::test]
async fn the_two_schemes_offsets_part_company_by_the_footprints_that_differ() {
    let emulator = Emulator::new();
    for style in MapStyleKind::ALL {
        for (file, ratio) in INDEX_FILES {
            let case = format!("{}/{file}", style.as_wire());
            let light = sprite_index(&emulator, style, ColorSchemeKind::Light, file).await;
            let dark = sprite_index(&emulator, style, ColorSchemeKind::Dark, file).await;
            let light = shield_rows(&case, &light);
            let dark = shield_rows(&case, &dark);

            // The rows worth comparing: the ones both sheets pack the same
            // icons on, in the same order. A row the two sheets do not agree
            // on is not a comparison of offsets at all.
            let mut compared = 0_u32;
            let mut parted = 0_u32;
            for (top, light_row) in &light {
                let Some(dark_row) = dark.get(top) else {
                    continue;
                };
                let names = |row: &[PackedPlate]| {
                    row.iter().map(|(name, _, _)| name.clone()).collect::<Vec<_>>()
                };
                if names(light_row) != names(dark_row) {
                    continue;
                }
                compared += 1;
                let mut accumulated = 0_i64;
                for ((name, light_x, light_width), (_, dark_x, dark_width)) in
                    light_row.iter().zip(dark_row.iter())
                {
                    let actual = i64::from(*dark_x) - i64::from(*light_x);
                    assert_eq!(
                        actual, accumulated,
                        "case {case:?}: {name} sits at {light_x} on the light sheet and {dark_x} \
                         on the dark one, where the plates before it on the row differ by \
                         {accumulated}"
                    );
                    accumulated += i64::from(*dark_width) - i64::from(*light_width);
                    if accumulated != 0 {
                        parted += 1;
                    }
                }
            }
            assert!(
                compared > 0 && parted > 0,
                "case {case:?}: expected rows the two schemes pack alike, with the offsets after a \
                 plate they publish differently parting company, got {compared} comparable row(s) \
                 and {parted} entry(s) past such a plate (ratio {ratio})"
            );
        }
    }
}
