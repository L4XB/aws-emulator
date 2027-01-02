// SPDX-License-Identifier: CC0-1.0

//! `GetSprites`: the plates and signs that close the second row of a published
//! sheet, and the row the offsets they add up to opens.
//!
//! The rule these cases pin, over every sheet the catalog publishes rather than
//! over one recorded request: an index entry reports the icon's OWN published
//! footprint and the offset the icons listed before it on its row add up to, so
//! a sign or plate the published index draws at a rectangle of its own is
//! reported at that rectangle — never at its family's box — and the entries
//! after it sit where that rectangle leaves them, including the ones the row
//! break carries onto the row below.
//!
//! The figures below are the ones the published `sprites.json` index reports
//! for the run that closes the second row (the icon catalog `GetSprites`' own
//! model documentation points at it: "Style iconography with sprites" in the
//! Amazon Location Service Developer Guide). They are read here from the WIRE,
//! for both pixel ratios the modelled `FileName` pattern admits and for every
//! (style, colour scheme) sheet, so what is checked is what a client crops by.

use service_com_amazonaws_geomaps_mapsservice::state::{
    restriction_shield_box, route_shield_box, route_shield_width, ColorSchemeKind, MapStyleKind,
    RESTRICTION_SHIELD_BOX, SHIELD_HEIGHT, SPRITE_SHEET_WIDTH,
};

use crate::map_assets::{
    entry_rectangle, sprite_index, Emulator, PUBLISHED_SECOND_ROW_HEIGHT,
    TALLEST_SECOND_ROW_PLATE,
};

/// One row of [`PUBLISHED_TAIL`]: the icon, its published width and height, and
/// the `x` the published index reports for it.
type PublishedEntry = (&'static str, u32, u32, u32);

/// The run of restriction signs that closes the second row of a light-scheme
/// sheet, and the plates that open the row below it: every figure the published
/// index reports for them.
///
/// The rows span the whole shape of the rule — signs the index draws taller
/// than they are wide (the European length sign at 30x34, its Korean-expressway
/// United States placard at 34x35 and the weight-per-axle sign at 30x36), a
/// United States placard drawn at the 30 square rather than at the 34 its
/// neighbours use, the plates whose own figures follow (an 18x23 kite narrower
/// than the family's base box, a 23x24 and a 22x28 plate) — and every offset
/// after them, which is the running sum of those widths: a figure none of the
/// rows states twice.
const PUBLISHED_TAIL: &[PublishedEntry] = &[
    ("shield-hgv-height_restriction_usa", 34, 34, 1740),
    ("shield-hgv-length_restriction", 30, 34, 1774),
    ("shield-hgv-length_restriction_kpra_usa", 34, 35, 1804),
    ("shield-hgv-length_restriction_usa", 34, 34, 1838),
    ("shield-hgv-speed_limit", 30, 30, 1872),
    ("shield-hgv-trailer_restriction", 30, 30, 1902),
    ("shield-hgv-trailer_restriction_usa", 30, 30, 1932),
    ("shield-hgv-weight_per_axle_restriction", 30, 36, 1962),
];

/// The run the break carries onto the row below, with the `x` the published
/// index reports for each: the four United States/European pairs the row opens
/// with, the kite plate and the plates listed after it. The row opens on the
/// United States weight-per-axle placard, which the index reports 36 tall like
/// the European sign of the same regulation that closes the row above.
const PUBLISHED_NEXT_ROW: &[PublishedEntry] = &[
    ("shield-hgv-weight_per_axle_restriction_usa", 34, 36, 0),
    ("shield-hgv-weight_restriction", 30, 30, 34),
    ("shield-hgv-weight_restriction_usa", 34, 34, 64),
    ("shield-hgv-width_restriction", 30, 30, 98),
    ("shield-hgv-width_restriction_usa", 34, 34, 128),
    ("shield-kite-white", 18, 23, 184),
    ("shield-mashreq", 23, 24, 202),
    ("shield-md:national", 23, 26, 225),
    ("shield-na", 22, 28, 248),
];

/// The icon the second row's run closes on, and the one that opens the row
/// below it: the break the published offsets state.
const LAST_OF_THE_SECOND_ROW: &str = "shield-hgv-weight_per_axle_restriction";
const FIRST_OF_THE_THIRD_ROW: &str = "shield-hgv-weight_per_axle_restriction_usa";

/// The sign of the run a DARK sheet's index publishes at a width of its own: the
/// one figure inside the run the two schemes do not share, so the entries listed
/// after it on that sheet sit a pixel further along than the light sheet's index
/// reports and the ones listed before it do not move.
const WIDENED_ON_A_DARK_SHEET: &str = "shield-hgv-length_restriction";

/// Every entry of the run is reported at its published rectangle and at the
/// published offset the rectangles before it add up to.
#[tokio::test]
async fn the_run_closing_the_second_row_reports_its_published_rectangles() {
    let emulator = Emulator::new();
    // The figures above are the LIGHT sheet's: the two colour schemes draw the
    // United States highway plates differently, so the dark sheet's offsets are
    // these plus that difference, which
    // [`the_dark_sheet_shifts_the_run_by_its_own_wider_plates`] checks.
    let scheme = ColorSchemeKind::Light;
    for style in MapStyleKind::ALL {
        for (file, ratio) in [("sprites.json", 1_u32), ("sprites@2x.json", 2)] {
            let index = sprite_index(&emulator, style, scheme, file).await;
            for (name, width, height, offset) in PUBLISHED_TAIL {
                let case = format!(
                    "{}/{}/{file}/{name}",
                    style.as_wire(),
                    scheme.as_wire()
                );
                let entry = index
                    .get(*name)
                    .unwrap_or_else(|| panic!("case {case:?}: the index must describe {name}"));
                let actual = entry_rectangle(&case, name, entry);
                assert_eq!(
                    (actual.0, actual.2, actual.3),
                    (offset * ratio, width * ratio, height * ratio),
                    "case {case:?}: expected the published {}x{} rectangle at x {}, got \
                     {}x{} at x {}",
                    width * ratio,
                    height * ratio,
                    offset * ratio,
                    actual.2,
                    actual.3,
                    actual.0
                );
            }
        }
    }
}

/// The row the break opens carries the rest of the run, each entry again at its
/// own published rectangle and at the offset the entries before it add up to.
#[tokio::test]
async fn the_row_below_the_break_reports_its_published_rectangles() {
    let emulator = Emulator::new();
    // The offsets of this row are the same on both sheets — the plates the two
    // schemes draw differently are on the row above — and the figures are read
    // for the light one.
    let scheme = ColorSchemeKind::Light;
    for style in MapStyleKind::ALL {
        for (file, ratio) in [("sprites.json", 1_u32), ("sprites@2x.json", 2)] {
            let index = sprite_index(&emulator, style, scheme, file).await;
            let row_top = {
                let case = format!(
                    "{}/{}/{file}/{FIRST_OF_THE_THIRD_ROW}",
                    style.as_wire(),
                    scheme.as_wire()
                );
                let entry = index.get(FIRST_OF_THE_THIRD_ROW).unwrap_or_else(|| {
                    panic!("case {case:?}: the index must describe {FIRST_OF_THE_THIRD_ROW}")
                });
                entry_rectangle(&case, FIRST_OF_THE_THIRD_ROW, entry).1
            };
            for (name, width, height, offset) in PUBLISHED_NEXT_ROW {
                let case = format!(
                    "{}/{}/{file}/{name}",
                    style.as_wire(),
                    scheme.as_wire()
                );
                let entry = index
                    .get(*name)
                    .unwrap_or_else(|| panic!("case {case:?}: the index must describe {name}"));
                let actual = entry_rectangle(&case, name, entry);
                assert_eq!(
                    actual,
                    (offset * ratio, row_top, width * ratio, height * ratio),
                    "case {case:?}: expected the published {}x{} rectangle at {},{row_top}, got \
                     {actual:?}",
                    width * ratio,
                    height * ratio,
                    offset * ratio
                );
            }
        }
    }
}

/// The break itself: the run closes on the last sign that FITS the sheet, and
/// the sign listed after it opens the row below because what is left of the row
/// is narrower than that sign — the rule that decides which entries the row
/// below carries at all.
#[tokio::test]
async fn the_run_wraps_where_the_next_sign_no_longer_fits() {
    let emulator = Emulator::new();
    for style in MapStyleKind::ALL {
        for scheme in ColorSchemeKind::ALL {
            for (file, ratio) in [("sprites.json", 1_u32), ("sprites@2x.json", 2)] {
                let sheet = format!("{}/{}/{file}", style.as_wire(), scheme.as_wire());
                let index = sprite_index(&emulator, style, scheme, file).await;
                let rectangle = |name: &str| {
                    let entry = index
                        .get(name)
                        .unwrap_or_else(|| panic!("case {sheet:?}: the index must describe {name}"));
                    entry_rectangle(&sheet, name, entry)
                };
                let sheet_width = SPRITE_SHEET_WIDTH * ratio;

                let (last_x, last_y, last_width, _) = rectangle(LAST_OF_THE_SECOND_ROW);
                let reach = last_x + last_width;
                assert!(
                    reach <= sheet_width,
                    "case {sheet:?}: {LAST_OF_THE_SECOND_ROW} closes its row inside the \
                     {sheet_width}-pixel sheet, got {reach}"
                );
                let (next_x, next_y, next_width, _) = rectangle(FIRST_OF_THE_THIRD_ROW);
                assert_eq!(
                    next_x, 0,
                    "case {sheet:?}: {FIRST_OF_THE_THIRD_ROW} opens the row below, got x {next_x}"
                );
                assert!(
                    next_y > last_y,
                    "case {sheet:?}: {FIRST_OF_THE_THIRD_ROW} must sit on the row below \
                     {LAST_OF_THE_SECOND_ROW} at y {last_y}, got y {next_y}"
                );
                assert!(
                    reach + next_width > sheet_width,
                    "case {sheet:?}: {FIRST_OF_THE_THIRD_ROW} still fits its row at {reach}, so \
                     it must not start a new one"
                );

                // The row below opens as far down as the tallest figure the
                // closing row reports, so a sign published taller than its
                // family's square moves it. Which plate that is and how tall
                // the published index reports it are stated once, in
                // `map_assets.rs`.
                let (tallest, height) = (TALLEST_SECOND_ROW_PLATE, PUBLISHED_SECOND_ROW_HEIGHT);
                let (_, _, _, tallest_height) = rectangle(tallest);
                assert_eq!(
                    tallest_height,
                    height * ratio,
                    "case {sheet:?}: expected {tallest} at the published height {}, got \
                     {tallest_height}",
                    height * ratio
                );
                assert_eq!(
                    next_y - last_y,
                    height * ratio,
                    "case {sheet:?}: the row below opens {} below the row {tallest} sets the \
                     height of, got {}",
                    height * ratio,
                    next_y - last_y
                );
            }
        }
    }
}

/// The run is packed from the plates of the SHEET it is served for: the dark
/// sheet draws the United States highway plates wider and its own drawing of the
/// European length sign a pixel wider again, so every offset of the run that
/// follows one of them is the light sheet's offset plus that difference — which
/// is what makes the offsets a running sum of published widths rather than a
/// table keyed on the icon's name.
#[tokio::test]
async fn the_dark_sheet_shifts_the_run_by_its_own_wider_plates() {
    let emulator = Emulator::new();
    // The two plates the two schemes draw differently BEFORE the run, read from
    // the catalog so the shift is the difference the published indexes report
    // and not a constant restated here.
    let widened: u32 = ["shield-US-Hwy-1-2", "shield-US-Hwy-3"]
        .into_iter()
        .map(|plate| {
            route_shield_box(ColorSchemeKind::Dark, plate).0
                - route_shield_box(ColorSchemeKind::Light, plate).0
        })
        .sum();
    assert!(
        widened > 0,
        "case \"catalog\": the dark sheet draws the United States highway plates wider, got a \
         difference of {widened}"
    );
    // The sign INSIDE the run the two schemes draw differently: it shifts only
    // the entries the index lists after it, which is what tells a shared shift
    // apart from a running sum.
    let widened_inside = restriction_shield_box(ColorSchemeKind::Dark, WIDENED_ON_A_DARK_SHEET).0
        - restriction_shield_box(ColorSchemeKind::Light, WIDENED_ON_A_DARK_SHEET).0;
    let listed_after = PUBLISHED_TAIL
        .iter()
        .position(|(name, _, _, _)| *name == WIDENED_ON_A_DARK_SHEET)
        .expect("the run carries the sign the dark sheet draws wider");

    for style in MapStyleKind::ALL {
        for (file, ratio) in [("sprites.json", 1_u32), ("sprites@2x.json", 2)] {
            let dark = sprite_index(&emulator, style, ColorSchemeKind::Dark, file).await;
            for (place, (name, width, height, offset)) in PUBLISHED_TAIL.iter().enumerate() {
                let case = format!("{}/Dark/{file}/{name}", style.as_wire());
                let entry = dark
                    .get(*name)
                    .unwrap_or_else(|| panic!("case {case:?}: the index must describe {name}"));
                let actual = entry_rectangle(&case, name, entry);
                // The dark sheet's own figure for the sign it draws wider, and
                // the shift that figure leaves on the entries listed after it.
                let own_width = width + if place == listed_after { widened_inside } else { 0 };
                let shift = widened + if place > listed_after { widened_inside } else { 0 };
                let expected = (
                    (offset + shift) * ratio,
                    own_width * ratio,
                    height * ratio,
                );
                assert_eq!(
                    (actual.0, actual.2, actual.3),
                    expected,
                    "case {case:?}: expected the published {}x{} rectangle at x {}, got \
                     {}x{} at x {}",
                    own_width * ratio,
                    height * ratio,
                    (offset + shift) * ratio,
                    actual.2,
                    actual.3,
                    actual.0
                );
            }
        }
    }
}

/// Not every published figure is a whole rectangle: the index states the long
/// kite plate's WIDTH through the offset of the plate listed after it and no
/// height of its own for it anywhere, so what is pinned here is the width and
/// the two offsets it sits between — the figure the index really reports — and
/// not a height no sheet publishes.
///
/// The plate, the published width, and the `x` the index reports for it.
const PUBLISHED_WIDTH_ONLY: (&str, u32, u32) = ("shield-kite-white-long", 22, 162);

/// None of the signs and plates of the run is reported at its family's box, in
/// EITHER dimension: a family figure served for an icon the published index
/// gives a rectangle of its own is the wrong rectangle for every client that
/// crops by it, and a width that reverted to the family's base is as wrong as a
/// height that did.
///
/// The cases above read the published figures off the wire; this one asks the
/// other question — that neither dimension served is the fallback — over the
/// whole run and from the catalog the packer reads.
#[test]
fn no_icon_of_the_run_is_reported_at_its_familys_box() {
    for (name, _, _, _) in PUBLISHED_TAIL.iter().chain(PUBLISHED_NEXT_ROW) {
        let (family, actual) = if name.starts_with("shield-hgv-") {
            (
                (RESTRICTION_SHIELD_BOX, RESTRICTION_SHIELD_BOX),
                restriction_shield_box(ColorSchemeKind::Light, name),
            )
        } else {
            (
                (route_shield_width(name), SHIELD_HEIGHT),
                route_shield_box(ColorSchemeKind::Light, name),
            )
        };
        assert_ne!(
            actual.0, family.0,
            "case {name:?}: the published index gives this icon a width of its own, so it must \
             not be reported at the family's {}",
            family.0
        );
        assert_ne!(
            actual.1, family.1,
            "case {name:?}: the published index gives this icon a height of its own, so it must \
             not be reported at the family's {}",
            family.1
        );
    }
}

/// The long kite plate: the published offsets either side of it state its width,
/// and the wire reports it there.
#[tokio::test]
async fn the_long_kite_plate_is_reported_at_the_width_its_neighbours_offsets_state() {
    let emulator = Emulator::new();
    let (name, width, offset) = PUBLISHED_WIDTH_ONLY;
    for style in MapStyleKind::ALL {
        for scheme in ColorSchemeKind::ALL {
            for (file, ratio) in [("sprites.json", 1_u32), ("sprites@2x.json", 2)] {
                let case = format!("{}/{}/{file}/{name}", style.as_wire(), scheme.as_wire());
                let index = sprite_index(&emulator, style, scheme, file).await;
                let entry = index
                    .get(name)
                    .unwrap_or_else(|| panic!("case {case:?}: the index must describe {name}"));
                let (x, _, actual_width, _) = entry_rectangle(&case, name, entry);
                assert_eq!(
                    (x, actual_width),
                    (offset * ratio, width * ratio),
                    "case {case:?}: expected the published {} width at x {}, got {actual_width} \
                     at x {x}",
                    width * ratio,
                    offset * ratio
                );
            }
        }
    }
}
