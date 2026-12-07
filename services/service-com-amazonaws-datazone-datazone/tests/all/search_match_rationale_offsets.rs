// SPDX-License-Identifier: CC0-1.0

//! WHERE a free-text search found each keyword: the `TEXT_MATCH_RATIONALE` offsets of
//! `Search`.
//!
//! THE RULE (`smithy_query(query="closure", operation="Search")` for the shapes,
//! `query="doc" shape="Search"` for the text semantics): a search text is a conjunction of
//! its KEYWORDS, each of which must be carried by some attribute the search looks at
//! (`searchIn`, or the entry's searchable attributes when the request names none), and a
//! search that asks for `TEXT_MATCH_RATIONALE` is told every place each keyword stands, as
//! half-open offsets into the attribute's text measured in CHARACTERS rather than bytes. A
//! keyword the text names again, and an attribute `searchIn` names again, ask the question
//! that was already asked, so they add no hit of their own. A text wrapped in double quotes
//! is LEXICAL — "will only return results that contain the keywords wrapped by double
//! quotes" — so each of its keywords must stand as a whole word rather than inside a longer
//! one.
//!
//! The rows span that class over one stored asset: a keyword occurring once and one
//! occurring three times, the same keyword repeated in the text, the same attribute
//! repeated in `searchIn`, two keywords found in different attributes, and a keyword that
//! only stands INSIDE a longer word — searched both plainly and lexically. The stored text
//! carries multi-byte characters before and between the hits, so an offset counted in bytes
//! disagrees with every row.
//!
//! Every assertion reads a RESPONSE BODY, so a search answering from anything but the
//! stored asset fails here.

use std::collections::BTreeMap;

use serde_json::{json, Value};

use crate::harness::{Answer, Emulator};

/// The asset's stored name, and the description the rows are searched over. The leading
/// `Ω` and the `—` are multi-byte: every offset below is a CHARACTER offset, which is what
/// the model's `MatchOffset` means.
const ASSET_NAME: &str = "orders";
const ASSET_DESCRIPTION: &str = "Ωmega orders ledger — orders mirror orders";

/// One row: the case, the search text, the attributes the request names (none when it names
/// none), and the offsets each attribute must report — or `None` when no entry matches at
/// all.
struct Row {
    case: &'static str,
    search_text: &'static str,
    search_in: Option<Vec<&'static str>>,
    reported: Option<BTreeMap<&'static str, Vec<(i64, i64)>>>,
}

fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "one keyword, standing three times in the description and once in the name",
            search_text: "orders",
            search_in: None,
            reported: Some(BTreeMap::from([
                ("name", vec![(0, 6)]),
                ("description", vec![(6, 12), (22, 28), (36, 42)]),
            ])),
        },
        Row {
            case: "the same keyword repeated in the search text, in both cases",
            search_text: "orders ORDERS orders",
            search_in: None,
            reported: Some(BTreeMap::from([
                ("name", vec![(0, 6)]),
                ("description", vec![(6, 12), (22, 28), (36, 42)]),
            ])),
        },
        Row {
            case: "the same attribute repeated in searchIn",
            search_text: "orders",
            search_in: Some(vec!["description", "description"]),
            reported: Some(BTreeMap::from([(
                "description",
                vec![(6, 12), (22, 28), (36, 42)],
            )])),
        },
        Row {
            case: "two keywords, one of them only in the description",
            search_text: "orders ledger",
            search_in: None,
            reported: Some(BTreeMap::from([
                ("name", vec![(0, 6)]),
                ("description", vec![(6, 12), (13, 19), (22, 28), (36, 42)]),
            ])),
        },
        Row {
            case: "a keyword standing only inside a longer word",
            search_text: "order",
            search_in: None,
            reported: Some(BTreeMap::from([
                ("name", vec![(0, 5)]),
                ("description", vec![(6, 11), (22, 27), (36, 41)]),
            ])),
        },
        Row {
            case: "the same keyword lexically: a whole word is required, and it stands in none",
            search_text: "\"order\"",
            search_in: None,
            reported: None,
        },
        Row {
            case: "a lexical keyword that does stand as a whole word",
            search_text: "\"orders\"",
            search_in: None,
            reported: Some(BTreeMap::from([
                ("name", vec![(0, 6)]),
                ("description", vec![(6, 12), (22, 28), (36, 42)]),
            ])),
        },
    ]
}

/// The one asset every row is searched over.
async fn asset_to_search(dz: &Emulator) -> String {
    let domain = dz.available_domain("rationale-offsets").await;
    let project = dz.project(&domain, "rationale-offsets owner").await;
    let created = dz
        .call(
            "POST",
            &format!("/v2/domains/{domain}/assets"),
            Some(json!({
                "name": ASSET_NAME,
                "owningProjectIdentifier": project,
                "typeIdentifier": "amazon.datazone.RelationalTable",
                "description": ASSET_DESCRIPTION,
                "formsInput": [{
                    "formName": "RelationalTableForm",
                    "typeIdentifier": "amazon.datazone.RelationalTableFormType",
                    "content": "{\"columns\":[]}",
                }],
            })),
        )
        .await;
    assert_eq!(
        created.status, 201,
        "creating the searched asset: expected 201, got {} {:?}",
        created.status, created.body
    );
    domain
}

/// The rationale a search answered, as `{attribute: [(start, end)]}` with each attribute's
/// offsets sorted — the SET of places each attribute carries a keyword, so a row asserts
/// where the hits are rather than which keyword the matcher looked for first.
fn reported_offsets(answer: &Answer, case: &str) -> Option<BTreeMap<String, Vec<(i64, i64)>>> {
    let items = answer
        .body
        .get("items")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let item = items.first()?;
    let body = item
        .as_object()
        .expect("every search result item is a tagged union member")
        .values()
        .next()
        .cloned()
        .unwrap_or(Value::Null);
    let text_matches = body
        .get("additionalAttributes")
        .and_then(|additional| additional.get("matchRationale"))
        .and_then(Value::as_array)
        .and_then(|rationale| rationale.first())
        .and_then(|entry| entry.get("textMatches"))
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_else(|| panic!("case {case:?}: no match rationale in {body}"));

    let mut found: BTreeMap<String, Vec<(i64, i64)>> = BTreeMap::new();
    for text_match in text_matches {
        let attribute = text_match
            .get("attribute")
            .and_then(Value::as_str)
            .unwrap_or_else(|| panic!("case {case:?}: a text match names no attribute"))
            .to_string();
        // The rationale quotes the text the keyword was found in, which is the stored value
        // of that attribute.
        let quoted = text_match.get("text").and_then(Value::as_str);
        let stored = if attribute == "name" {
            ASSET_NAME
        } else {
            ASSET_DESCRIPTION
        };
        assert_eq!(
            quoted,
            Some(stored),
            "case {case:?}: the rationale for {attribute} must quote the stored text, \
             got {text_match}"
        );
        let offsets = found.entry(attribute).or_default();
        for offset in text_match
            .get("matchOffsets")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default()
        {
            offsets.push((
                offset.get("startOffset").and_then(Value::as_i64).unwrap_or(-1),
                offset.get("endOffset").and_then(Value::as_i64).unwrap_or(-1),
            ));
        }
        offsets.sort_unstable();
    }
    Some(found)
}

#[tokio::test]
async fn the_match_rationale_reports_every_place_each_keyword_stands() {
    let dz = Emulator::new();
    let domain = asset_to_search(&dz).await;

    for row in rows() {
        let mut body = json!({
            "searchScope": "ASSET",
            "searchText": row.search_text,
            "additionalAttributes": ["TEXT_MATCH_RATIONALE"],
        });
        if let Some(named) = &row.search_in {
            body["searchIn"] = json!(named
                .iter()
                .map(|attribute| json!({"attribute": attribute}))
                .collect::<Vec<_>>());
        }
        let answer = dz
            .call("POST", &format!("/v2/domains/{domain}/search"), Some(body))
            .await;
        assert_eq!(
            answer.status, 200,
            "case {:?}: expected Search 200, got {} {:?}",
            row.case, answer.status, answer.body
        );

        let wanted = row.reported.as_ref().map(|reported| {
            reported
                .iter()
                .map(|(attribute, offsets)| {
                    let mut offsets = offsets.clone();
                    offsets.sort_unstable();
                    ((*attribute).to_string(), offsets)
                })
                .collect::<BTreeMap<String, Vec<(i64, i64)>>>()
        });
        let got = reported_offsets(&answer, row.case);
        assert_eq!(
            got, wanted,
            "case {:?}: expected the rationale {wanted:?}, got {got:?} in {:?}",
            row.case, answer.body
        );
    }
}
