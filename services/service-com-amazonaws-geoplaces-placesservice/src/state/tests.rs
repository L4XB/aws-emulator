// SPDX-License-Identifier: CC0-1.0

use super::*;

/// Every handle the catalog hands out is indexed, and no two attributions
/// share one: GetPlace resolves what the search operations hand out, for the
/// default attribution of every record and for each political view that
/// reattributes one.
#[test]
fn every_seeded_place_is_indexed_under_a_unique_id() {
    let state = ComAmazonawsGeoplacesPlacesserviceState::default();
    let handles: usize = state
        .places
        .iter()
        .map(|place| 1 + place.political_attributions.len())
        .sum();
    assert_eq!(
        state.place_index.len(),
        handles,
        "case index-size: expected one index entry per attribution, got {} for \
             {handles} attributions of {} places",
        state.place_index.len(),
        state.places.len()
    );
    for place in &state.places {
        let found = state.place(&place.place_id);
        assert!(
            found.is_some_and(|record| record.title == place.title),
            "case {}: the index must resolve a place's own id back to it, got {:?}",
            place.title,
            found.map(|record| record.title.clone())
        );
    }
    // A view handle resolves back to the attribution it names, not merely to
    // the record: that is the round trip a client makes with a handle it
    // captured from a result served under a political view.
    for place in &state.places {
        for (view, attribution) in &place.political_attributions {
            let found = state.resolve_place(&attribution.place_id);
            assert!(
                found.is_some_and(|(record, resolved)| record.title == place.title
                    && resolved == Some(view.as_str())),
                "case {}-{view}: expected the view's handle to resolve to that \
                     view's attribution of the place, got {:?}",
                place.title,
                found.map(|(record, resolved)| (
                    record.title.clone(),
                    resolved.map(str::to_string)
                ))
            );
        }
    }
}

/// Every seeded record's handle is place data: the one its row names where the
/// data names one, the derived one where it does not, both in a single token
/// class, and each resolvable back to its own record.
///
/// The rows are the whole seeded catalog, so the rule is asserted over every
/// record rather than over the two the recorded fixtures reach.
#[test]
fn every_seeded_record_carries_the_handle_its_place_data_names() {
    let state = ComAmazonawsGeoplacesPlacesserviceState::default();
    let prefix = opaque_token(&PLACE_ID_VERSION);
    let mut named = Vec::new();
    let mut derived = 0_usize;
    for place in &state.places {
        let would_derive = synthesize_place_id(&place.title, place.position);
        // One token class, whichever source the handle came from: the service's
        // version prefix and the length a derived handle carries.
        assert!(
            place.place_id.starts_with(&prefix)
                && place.place_id.len() == would_derive.len(),
            "case {}: expected a handle of one token class ({prefix}, {} \
                 characters), got {:?}",
            place.title,
            would_derive.len(),
            place.place_id
        );
        if place.place_id == would_derive {
            derived += 1;
        } else {
            named.push(place.title.clone());
        }
        assert!(
            state
                .place(&place.place_id)
                .is_some_and(|record| record.title == place.title),
            "case {}: a record's handle resolves back to that record, got {:?}",
            place.title,
            state.place(&place.place_id).map(|record| record.title.clone())
        );
    }
    assert!(
        !named.is_empty(),
        "case named: the catalog carries the handles its place data names, so \
             some record's handle is not the one derived from its own text"
    );
    assert!(
        derived > 0,
        "case derived: a record whose row names no handle keeps the derived one, \
             got {derived} of {} records",
        state.places.len()
    );
}

/// A distance is symmetric, zero at the same point, and correct to within a
/// percent on a known separation.
#[test]
fn distances_are_symmetric_and_calibrated() {
    let white_house = [-77.036_560, 38.897_957];
    let lincoln_memorial = [-77.050_143, 38.889_248];
    let there = distance_metres(white_house, lincoln_memorial);
    let back = distance_metres(lincoln_memorial, white_house);
    assert_eq!(
        there, back,
        "case symmetry: expected equal distances, got {there} and {back}"
    );
    assert_eq!(
        distance_metres(white_house, white_house),
        0,
        "case identity: a point is zero metres from itself"
    );
    // One degree of latitude is ~111.2 km on the sphere used above.
    let degree = distance_metres([0.0, 0.0], [0.0, 1.0]);
    assert!(
        (111_000..=111_400).contains(&degree),
        "case one-degree-of-latitude: expected ~111.2 km, got {degree} m"
    );
}

/// Every entry of the hand-carried ISO 3166-1 register is well formed, listed
/// once, and resolvable from either of its forms; a code the register assigns
/// to no country resolves to nothing.
///
/// The checked entries are ones no request in this service's issues names, so
/// the table is a register and not a list fitted to a recorded value.
#[test]
fn the_country_code_register_is_well_formed() {
    let mut alpha2: Vec<&str> = ISO_3166_1_COUNTRIES.iter().map(|(code, _)| *code).collect();
    let mut alpha3: Vec<&str> = ISO_3166_1_COUNTRIES.iter().map(|(_, code)| *code).collect();
    for (code, length) in [(&mut alpha2, 2_usize), (&mut alpha3, 3)] {
        for entry in code.iter() {
            assert!(
                entry.len() == length
                    && entry.chars().all(|character| character.is_ascii_uppercase()),
                "case {entry}: every code is {length} uppercase ASCII letters"
            );
        }
        let listed = code.len();
        code.sort_unstable();
        code.dedup();
        assert_eq!(
            code.len(),
            listed,
            "case duplicates: a country is listed once, got {listed} entries and \
                 {} distinct codes",
            code.len()
        );
    }

    for (alpha2, alpha3) in [("NZ", "NZL"), ("MA", "MAR"), ("IN", "IND"), ("KM", "COM")] {
        assert_eq!(
            (country_alpha3(alpha2), country_alpha3(alpha3)),
            (Some(alpha3), Some(alpha3)),
            "case {alpha2}: both forms of a country resolve to its alpha-3 code"
        );
    }
    for unassigned in ["ZZ", "ZZZ", "XX", "QQQ"] {
        assert!(
            country_alpha3(unassigned).is_none(),
            "case {unassigned}: a code the register assigns to no country resolves \
                 to nothing, got {:?}",
            country_alpha3(unassigned)
        );
    }
}

/// A position outside the World Geodetic System range the modeled `Position`
/// documents is no position at all, whatever its length.
#[test]
fn a_position_outside_the_wgs84_range_is_not_a_position() {
    for inside in [
        [0.0, 0.0],
        [180.0, 90.0],
        [-180.0, -90.0],
        [33.859_39, 45.714_2],
    ] {
        assert!(
            is_wgs84(inside),
            "case {inside:?}: a position on or inside the published bounds is one"
        );
    }
    for outside in [
        [180.000_001, 0.0],
        [-180.000_001, 0.0],
        [0.0, 90.000_001],
        [0.0, -90.000_001],
        [1.0e9, 0.0],
        [f64::NAN, 0.0],
        [0.0, f64::INFINITY],
    ] {
        assert!(
            !is_wgs84(outside),
            "case {outside:?}: a pair outside the WGS 84 range is no position"
        );
    }
}

/// A `BoundingBox` is two coordinates, so each of its corners is held to the same
/// WGS 84 contract a `Position` is: a box is taken only when both corners are
/// coordinates, whichever of the four doubles leaves the range, and the
/// antimeridian-crossing box (west east of east) is still an area.
#[test]
fn a_bounding_box_corner_outside_the_wgs84_range_is_no_box() {
    for inside in [
        [-180.0, -90.0, 180.0, 90.0],
        [170.0, -10.0, -170.0, 10.0],
        [2.352_2, 48.856_6, 2.352_2, 48.856_6],
    ] {
        assert_eq!(
            bounding_box(&inside),
            Some(inside),
            "case {inside:?}: a box of real coordinates is a box"
        );
    }
    for outside in [
        [-180.000_001, -10.0, 10.0, 10.0],
        [-10.0, -10.0, 180.000_001, 10.0],
        [-10.0, -90.000_001, 10.0, 10.0],
        [-10.0, -10.0, 10.0, 90.000_001],
        [-500.0, -500.0, 500.0, 500.0],
        [f64::NAN, f64::NAN, f64::NAN, f64::NAN],
        [-10.0, -10.0, f64::INFINITY, 10.0],
    ] {
        assert!(
            bounding_box(&outside).is_none(),
            "case {outside:?}: a box with a corner that is no coordinate is no box, \
             got {:?}",
            bounding_box(&outside)
        );
    }
    for wrong_length in [vec![-10.0, -10.0, 10.0], vec![-10.0, -10.0, 10.0, 10.0, 0.0]] {
        assert!(
            bounding_box(&wrong_length).is_none(),
            "case {wrong_length:?}: a box is exactly four doubles"
        );
    }
}

/// The dimensions of one query, as [`query_fingerprint`] takes them.
fn dimensions(values: &[(&'static str, &str)]) -> Vec<(&'static str, String)> {
    values
        .iter()
        .map(|(dimension, value)| (*dimension, (*value).to_string()))
        .collect()
}

/// Distinct queries fingerprint distinctly: a dimension's value is written
/// length-first, so no value can carry the separators a canonical rendering uses
/// and so pass itself off as another query's dimensions.
///
/// The rows differ along what the rendering has to keep apart — where one
/// dimension's text ends and the next begins, the SPLIT of a list dimension's
/// entries, their order, and an entry that is a separator — and every pair of them
/// renders alike when the values are merely pasted between separators.
#[test]
fn only_equal_queries_fingerprint_equally() {
    let splits: Vec<(&str, Vec<&str>)> = vec![
        ("three-entries", vec!["restaurant", "hotel", "cafe"]),
        ("leading-pair-joined", vec!["restaurant,hotel", "cafe"]),
        ("trailing-pair-joined", vec!["restaurant", "hotel,cafe"]),
        ("all-joined", vec!["restaurant,hotel,cafe"]),
        ("reordered", vec!["hotel", "restaurant", "cafe"]),
        ("separator-entry", vec!["restaurant", ",", "hotel,cafe"]),
        ("one-entry", vec!["restaurant"]),
        ("no-entries", vec![]),
    ];

    let mut seen: BTreeMap<String, String> = BTreeMap::new();
    for (case, entries) in &splits {
        let entries: Vec<String> = entries.iter().map(|entry| (*entry).to_string()).collect();
        let list = fingerprint_list(&entries);
        let query = dimensions(&[("QueryText", "cafe"), ("IncludeCategories", &list)]);
        let fingerprint = query_fingerprint(&query);
        // One query always fingerprints alike, however often it is rendered: that
        // is what lets the token it minted resume it.
        assert_eq!(
            query_fingerprint(&dimensions(&[
                ("QueryText", "cafe"),
                ("IncludeCategories", &list),
            ])),
            fingerprint,
            "case {case}: one query must always fingerprint alike, got {fingerprint}"
        );
        let clash = seen.insert(fingerprint.clone(), (*case).to_string());
        assert!(
            clash.is_none(),
            "case {case}: a list the same text splits differently is a different query \
             and must fingerprint differently, got {fingerprint}, which case {clash:?} \
             already fingerprints as"
        );
    }

    // Dimension boundaries, which are the same problem one level up: a value that
    // spells the separator and the name of the dimension behind it must not
    // fingerprint as the query that really carries that dimension.
    let boundaries: Vec<(&str, Vec<(&'static str, &str)>)> = vec![
        (
            "both-dimensions",
            vec![("QueryText", "cafe"), ("IncludeCategories", "hotel")],
        ),
        (
            "second-spelled-into-the-first",
            vec![
                ("QueryText", "cafe;IncludeCategories=hotel"),
                ("IncludeCategories", ""),
            ],
        ),
        (
            "first-dimension-only",
            vec![("QueryText", "cafe"), ("IncludeCategories", "")],
        ),
        (
            "second-dimension-spelled-twice",
            vec![
                ("QueryText", "cafe"),
                ("IncludeCategories", "hotel;IncludeCategories="),
            ],
        ),
    ];
    let mut seen: BTreeMap<String, String> = BTreeMap::new();
    for (case, query) in &boundaries {
        let fingerprint = query_fingerprint(&dimensions(query));
        let clash = seen.insert(fingerprint.clone(), (*case).to_string());
        assert!(
            clash.is_none(),
            "case {case}: a query whose dimensions differ must fingerprint differently, \
             got {fingerprint}, which case {clash:?} already fingerprints as"
        );
    }
}

/// A page token resumes only the operation and query that issued it.
#[test]
fn a_page_token_is_bound_to_its_operation_and_query() {
    let token = encode_page_token("SearchText", "fingerprint", 3);
    assert_eq!(
        decode_page_token(&token, "SearchText", "fingerprint"),
        Some(3),
        "case own-token: a token must resume at the offset it carries"
    );
    assert!(
        decode_page_token(&token, "SearchNearby", "fingerprint").is_none(),
        "case foreign-operation: a SearchText token must not resume SearchNearby"
    );
    assert!(
        decode_page_token(&token, "SearchText", "other").is_none(),
        "case foreign-query: a token must not resume a different query"
    );
    assert!(
        decode_page_token("not-a-token", "SearchText", "fingerprint").is_none(),
        "case garbage: an unparseable token must be refused"
    );
}

/// The characters the model allows the member a minted `QueryId` is written into
/// (`SuggestQueryResult$QueryId`, `len 0..500`) and the member it is handed back on
/// (`SearchTextRequest$QueryId`, `len 1..500`).
const QUERY_ID_CEILING: usize = 500;

/// The codes a country filter may name (`CountryCodeList`, `len 1..100`).
const COUNTRY_CODES_MAX: usize = 100;

/// The characters a language tag may spell (`LanguageTag`, `len 2..35`).
const LANGUAGE_TAG_CEILING: usize = 35;

/// The widest shaping a Suggest request can give the query its `QueryId`s stand
/// for: the whole country filter the model allows, one search area, a political
/// view and a language tag at its published ceiling.
fn widest_context(area: &str) -> QueryContext {
    QueryContext {
        include_countries: Some(
            ISO_3166_1_COUNTRIES
                .iter()
                .take(COUNTRY_CODES_MAX)
                .map(|(_, alpha3)| (*alpha3).to_string())
                .collect(),
        ),
        bias_position: (area == "bias-position").then_some([-122.349_358, 47.620_506]),
        bounding_box: (area == "bounding-box").then(|| vec![-180.0, -90.0, 180.0, 90.0]),
        circle: (area == "circle").then(|| FilterCircle {
            center: vec![-122.349_358, 47.620_506],
            radius: 21_000_000,
        }),
        political_view: Some("FRA".to_string()),
        language: Some("a".repeat(LANGUAGE_TAG_CEILING)),
    }
}

/// Every `QueryId` this service mints fits the ceiling the model declares for the
/// member it is written into, and reads back as the very query it was minted for —
/// under the WIDEST shaping a Suggest request may give that query.
///
/// The rows are every query term the seeded catalog can suggest (each category
/// name and each business chain name it holds, which is the whole vocabulary
/// `query_terms` draws a `Query` suggestion from) crossed with each kind of search
/// area a request may name, so the ceiling is asserted over every id a mint can
/// produce rather than over the terms one request reaches.
#[test]
fn every_minted_query_id_fits_the_ceiling_its_member_is_modeled_with() {
    let state = ComAmazonawsGeoplacesPlacesserviceState::default();
    let mut terms: Vec<(&str, String)> = Vec::new();
    for place in &state.places {
        for category in &place.categories {
            terms.push((QUERY_TYPE_CATEGORY, category.name.clone()));
        }
        for chain in &place.business_chains {
            terms.push((QUERY_TYPE_BUSINESS_CHAIN, chain.clone()));
        }
    }
    assert!(
        terms.len() > 1,
        "case vocabulary: expected the seeded catalog to hold query terms to mint ids \
         for, got {}",
        terms.len()
    );

    for area in ["none", "bias-position", "bounding-box", "circle"] {
        let context = widest_context(area);
        for (query_type, term) in &terms {
            let case = format!("{area}/{query_type}/{term}");
            let query_id = encode_query_id(query_type, term, &context);
            assert!(
                !query_id.is_empty() && query_id.len() <= QUERY_ID_CEILING,
                "case {case}: expected a minted id of 1 to {QUERY_ID_CEILING} characters, \
                 got {} characters",
                query_id.len()
            );
            let decoded = decode_query_id(&query_id);
            let Some(decoded) = decoded else {
                panic!("case {case}: expected the minted id {query_id:?} to read back");
            };
            assert_eq!(
                (decoded.query_type.as_str(), decoded.term.as_str()),
                (*query_type, term.as_str()),
                "case {case}: expected the id to name the query it was minted for"
            );
            assert_eq!(
                format!("{:?}", decoded.context),
                format!("{context:?}"),
                "case {case}: expected the id to retain the shaping it was minted with"
            );
        }
    }
}

/// A retained country filter reads back as the very codes it was minted with,
/// across the whole code space the modeled `CountryCode` pattern spells
/// (`^([A-Z]{2}|[A-Z]{3})$`) — the two-letter codes and the three-letter ones
/// alike, not only the ones ISO 3166-1 assigns a country to.
///
/// The codes are walked in filters of the length `CountryCodeList` allows, so
/// every code the pattern admits is minted into an id and read back out of one.
#[test]
fn a_retained_country_filter_reads_back_every_code_the_pattern_spells() {
    let letters = || (b'A'..=b'Z').map(char::from);
    let mut spelled: Vec<String> = Vec::new();
    for first in letters() {
        for second in letters() {
            spelled.push(format!("{first}{second}"));
            for third in letters() {
                spelled.push(format!("{first}{second}{third}"));
            }
        }
    }
    assert_eq!(
        spelled.len(),
        26 * 26 + 26 * 26 * 26,
        "case code-space: expected every two- and three-letter code, got {}",
        spelled.len()
    );

    for filter in spelled.chunks(COUNTRY_CODES_MAX) {
        let context = QueryContext {
            include_countries: Some(filter.to_vec()),
            ..QueryContext::default()
        };
        let query_id = encode_query_id(QUERY_TYPE_CATEGORY, "coffee_shop", &context);
        assert!(
            query_id.len() <= QUERY_ID_CEILING,
            "case {:?}: expected a minted id inside the modeled ceiling, got {} characters",
            filter.first(),
            query_id.len()
        );
        let read_back = decode_query_id(&query_id).and_then(|query| query.context.include_countries);
        assert_eq!(
            read_back.as_deref(),
            Some(filter),
            "case {:?}: expected the retained filter to read back as the codes it was \
             minted with, got {read_back:?}",
            filter.first()
        );
    }
}

/// A search circle is held to BOTH of its members where the area is applied: a
/// `Radius` outside the metres the member models is refused naming that member,
/// exactly as a `Center` that is no coordinate is refused naming its own.
///
/// SOURCE of the bounds: `FilterCircle$Radius` (`smithy_query` query="shape"
/// shape="FilterCircle"), `range 1..21000000` over `DistanceMeters` — the rows
/// restate that pair, and the catalog the state seeds supplies the candidates, so
/// a refusal cannot be mistaken for "the circle kept nothing".
#[test]
fn a_filter_circle_is_refused_on_its_radius_as_on_its_centre() {
    let state = ComAmazonawsGeoplacesPlacesserviceState::default();
    assert!(
        !state.places.is_empty(),
        "case catalog: expected the seeded catalog to hold candidates to filter"
    );
    // One candidate per seeded place, so a refusal is the only thing that can
    // empty the answer.
    let seeded: Vec<Scored> = (0..state.places.len())
        .map(|index| Scored {
            index,
            score: 1.0,
            name_score: 1.0,
            named_share: 1.0,
            distance: 0,
        })
        .collect();
    // A centre every seeded place lies within 21 000 000 m of, so the widest
    // radius really keeps the candidates it admits.
    let center = state.places[0].position.to_vec();
    let circle = |radius: i64| FilterCircle {
        center: center.clone(),
        radius,
    };
    // Named so the closure's borrow is tied to the circle it is handed.
    fn area(circle: &FilterCircle) -> SearchArea<'_> {
        SearchArea {
            circle: Some(circle),
            ..SearchArea::default()
        }
    }

    // Every radius the member admits, in ascending order: its published floor,
    // three values in between and its published ceiling.
    for radius in [SEARCH_RADIUS_MIN, 2, 5_000, 1_000_000, SEARCH_RADIUS_MAX] {
        let mut candidates = seeded.clone();
        let circle = circle(radius);
        let applied = state.apply_search_area(&mut candidates, area(&circle));
        assert!(
            applied.is_ok(),
            "case radius-{radius}: a radius inside the modeled range must be served, \
             got {:?}",
            applied.err()
        );
        if radius == SEARCH_RADIUS_MAX {
            // No two points on Earth are more than 21 000 000 m apart, so the
            // widest radius the member admits keeps every candidate: the served
            // rows reach the filtering and not merely the check.
            assert_eq!(
                candidates.len(),
                seeded.len(),
                "case radius-{radius}: a radius that reaches the whole planet must keep \
                 every candidate, got {} of {}",
                candidates.len(),
                seeded.len()
            );
        }
    }

    // Each bound broken: one step past it, far past it, and the floor of the
    // target shape's own range (`DistanceMeters`, `range 0..4294967295`), which
    // this member's range excludes.
    let below = must_not_be_less_than(CIRCLE_RADIUS_MEMBER, &SEARCH_RADIUS_MIN.to_string());
    let above = must_not_be_greater_than(CIRCLE_RADIUS_MEMBER, &SEARCH_RADIUS_MAX.to_string());
    for (radius, rule) in [
        (SEARCH_RADIUS_MIN - 1, &below),
        (-1, &below),
        (i64::MIN, &below),
        (SEARCH_RADIUS_MAX + 1, &above),
        (SEARCH_RADIUS_MAX * 2, &above),
        (i64::MAX, &above),
    ] {
        let mut candidates = seeded.clone();
        let circle = circle(radius);
        let refused = state.apply_search_area(&mut candidates, area(&circle));
        let refused = refused.expect_err(&format!(
            "case radius-{radius}: a radius outside the modeled range must be refused, \
             not answered with whatever the containment test keeps"
        ));
        assert_eq!(
            (
                refused.message.as_str(),
                refused.reason.as_str(),
                refused
                    .field_list
                    .iter()
                    .map(|field| (field.name.as_str(), field.message.as_str()))
                    .collect::<Vec<_>>()
            ),
            (
                rule.as_str(),
                REASON_FIELD_VALIDATION_FAILED,
                vec![(CIRCLE_RADIUS_MEMBER, rule.as_str())]
            ),
            "case radius-{radius}: expected the refusal to state {rule:?} against \
             {CIRCLE_RADIUS_MEMBER}, got {refused:?}"
        );
    }

    // The sibling member, for contrast: a centre that is no coordinate is refused
    // naming the CENTRE, with the coordinate at fault named in the message, even
    // though the radius beside it is inside the range, so the two members of one
    // circle answer alike.
    let mut candidates = seeded.clone();
    let off_world = FilterCircle {
        center: vec![999.0, 47.61],
        radius: 5_000,
    };
    let refused = state
        .apply_search_area(&mut candidates, area(&off_world))
        .expect_err("case off-world-centre: a centre outside WGS 84 must be refused");
    assert_eq!(
        (
            refused.field_list.first().map(|field| field.name.as_str()),
            refused.message.as_str(),
        ),
        (
            Some(CIRCLE_CENTER_MEMBER),
            format!("'{CIRCLE_CENTER_MEMBER}[0]' must be between -180 and 180.").as_str(),
        ),
        "case off-world-centre: expected the refusal to name the centre and state the \
         range its longitude had to be in, got {refused:?}"
    );
}

/// Only the spelling an opaque byte token was handed out in names the bytes it
/// carries: the bytes round-trip through the minted spelling, the spellings the
/// minter cannot emit (the padded form, the `+`/`/` alphabet, a trailing group
/// whose unused bits are set) are refused outright, and a re-cased token never
/// reads back as the bytes the minted one carried.
#[test]
fn only_the_minted_spelling_of_an_opaque_byte_token_reads_back() {
    // One payload per remainder the encoding has to handle (none, one and two
    // bytes over a whole three-byte group), plus the empty one.
    for length in 0_usize..=8 {
        let bytes: Vec<u8> = (0..length).map(|index| (index * 37 + 1) as u8).collect();
        let token = opaque_token(&bytes);
        assert_eq!(
            decode_opaque_bytes(&token).as_deref(),
            Some(bytes.as_slice()),
            "case {length}-bytes: expected {token:?} to read back as the bytes it carries"
        );
        assert!(
            !token.contains('='),
            "case {length}-bytes: expected an unpadded token, got {token:?}"
        );
    }

    let bytes: Vec<u8> = (0..32).map(|index| (index * 7 + 3) as u8).collect();
    let token = opaque_token(&bytes);
    // A trailing group whose unused bits are not zero carries the same bytes in a
    // spelling the encoder cannot emit.
    let trailing = opaque_token(&[0x01]);
    let non_canonical: String = trailing
        .char_indices()
        .map(|(index, character)| if index == 1 { 'B' } else { character })
        .collect();
    for (case, respelled) in [
        ("padded", format!("{token}=")),
        (
            "standard-alphabet",
            ::aws_smithy_types::base64::encode(&bytes),
        ),
        ("non-canonical-trailing-bits", non_canonical),
    ] {
        assert!(
            respelled != token && decode_opaque_bytes(&respelled).is_none(),
            "case {case}: expected a spelling the minter never emits to be refused, got \
             {:?} for {respelled:?}",
            decode_opaque_bytes(&respelled)
        );
    }

    // base64 is case-SENSITIVE, so a re-cased token spells other bytes than the
    // ones the minted token carries — never the same ones under another spelling.
    for (case, respelled) in [
        ("upper-cased", token.to_uppercase()),
        ("lower-cased", token.to_lowercase()),
    ] {
        assert!(
            respelled != token
                && decode_opaque_bytes(&respelled).as_deref() != Some(bytes.as_slice()),
            "case {case}: expected {respelled:?} not to name the bytes the minted token \
             carries"
        );
    }
}

/// One operation that reports a `PricingBucket`, with the tier its UNQUALIFIED
/// query — one that declares no `IntendedUse: Storage` and names no
/// `AdditionalFeatures` — is charged in.
struct Charged {
    operation: &'static str,
    /// The tier that operation's unqualified query falls in: recorded behaviour,
    /// since the model enumerates no bucket tokens. The type-ahead operations,
    /// which complete what a user is typing, are priced together and the catalog
    /// searches share the other tier.
    unqualified: &'static str,
    /// Does this operation's own `*IntendedUse` enum declare the value that says
    /// the caller will persist the results? Autocomplete and Suggest declare
    /// `SingleUse` alone, so neither has a storage-priced variant to report.
    stores: bool,
}

/// Every operation that reports a `PricingBucket`, from this crate's
/// `OPERATIONS.md`.
const CHARGED: [Charged; 7] = [
    Charged {
        operation: "Autocomplete",
        unqualified: PRICING_BUCKET_LABEL,
        stores: false,
    },
    Charged {
        operation: "Suggest",
        unqualified: PRICING_BUCKET_LABEL,
        stores: false,
    },
    Charged {
        operation: "Geocode",
        unqualified: PRICING_BUCKET_CORE,
        stores: true,
    },
    Charged {
        operation: "GetPlace",
        unqualified: PRICING_BUCKET_CORE,
        stores: true,
    },
    Charged {
        operation: "ReverseGeocode",
        unqualified: PRICING_BUCKET_CORE,
        stores: true,
    },
    Charged {
        operation: "SearchNearby",
        unqualified: PRICING_BUCKET_CORE,
        stores: true,
    },
    Charged {
        operation: "SearchText",
        unqualified: PRICING_BUCKET_CORE,
        stores: true,
    },
];

/// The tier a response announces follows WHAT THE REQUEST ASKED FOR before it
/// follows which operation answered it, so two requests of one operation that
/// differ only in `AdditionalFeatures` are charged in different tiers.
///
/// The rows cross every operation that reports the header with the three
/// `IntendedUse` forms a request takes (unstated, the single-use value, the
/// storage value) and the four feature sets `AdditionalFeatures` takes (none at
/// all, the core-fields value alone, a feature beyond the core result, and that
/// feature beside the core value), so no operation can satisfy the rule with a
/// resolution of its own and none can satisfy it by keying on the operation name.
#[test]
fn the_pricing_tier_follows_what_the_request_asked_for() {
    let state = ComAmazonawsGeoplacesPlacesserviceState::default();
    for charged in &CHARGED {
        for (use_case, intended_use) in [
            ("intended-use-unstated", None),
            ("single-use", Some("SingleUse")),
            ("storage", Some(INTENDED_USE_STORAGE)),
        ] {
            // The feature sets, each with the tier it falls in when the request
            // does not also declare a storage use.
            let asked: [(&str, Vec<String>, &str); 4] = [
                ("nothing-asked", Vec::new(), charged.unqualified),
                (
                    "core-only",
                    vec![FEATURE_CORE.to_string()],
                    PRICING_BUCKET_CORE,
                ),
                (
                    "beyond-core",
                    vec![FEATURE_TIME_ZONE.to_string()],
                    PRICING_BUCKET_ADVANCED,
                ),
                (
                    "core-beside-a-feature",
                    vec![FEATURE_CORE.to_string(), FEATURE_TIME_ZONE.to_string()],
                    PRICING_BUCKET_ADVANCED,
                ),
            ];
            for (asked_case, features, unstored) in asked {
                // A declared storage use is the rate the request is billed at,
                // whatever else it asked for — and an operation that models no
                // such use has no storage tier to report.
                let stored = intended_use == Some(INTENDED_USE_STORAGE) && charged.stores;
                let expected = if stored {
                    PRICING_BUCKET_STORED
                } else {
                    unstored
                };
                let case = format!("{}/{use_case}/{asked_case}", charged.operation);
                let bucket = state.pricing_bucket(
                    charged.operation,
                    intended_use,
                    RequestedFeatures::new(Some(&features)),
                );
                assert_eq!(
                    bucket, expected,
                    "case {case}: expected the {expected:?} tier for a request asking for \
                     {features:?}, got {bucket:?}"
                );
                // The tier is a token of the PRICING vocabulary: never the
                // operation that answered, and never the request value that
                // selected it.
                assert!(
                    bucket != charged.operation && Some(bucket.as_str()) != intended_use,
                    "case {case}: expected a pricing token rather than a request or \
                     operation name, got {bucket:?}"
                );
            }
        }

        // Two requests of ONE operation that differ only in `AdditionalFeatures`:
        // the tier cannot be a per-operation constant.
        let unqualified = state.pricing_bucket(
            charged.operation,
            None,
            RequestedFeatures::new(None),
        );
        let core_named = state.pricing_bucket(
            charged.operation,
            None,
            RequestedFeatures::new(Some(&[FEATURE_CORE.to_string()])),
        );
        assert_eq!(
            unqualified, charged.unqualified,
            "case {}/unqualified: expected the {:?} tier, got {unqualified:?}",
            charged.operation, charged.unqualified
        );
        assert_eq!(
            core_named, PRICING_BUCKET_CORE,
            "case {}/core-named: expected the {PRICING_BUCKET_CORE:?} tier for a request \
             naming the core fields, got {core_named:?}",
            charged.operation
        );
        if charged.unqualified != PRICING_BUCKET_CORE {
            assert_ne!(
                unqualified, core_named,
                "case {}: expected the tier to differ between a request naming the core \
                 fields and one naming no feature, got {unqualified:?} for both",
                charged.operation
            );
        }
    }
}
