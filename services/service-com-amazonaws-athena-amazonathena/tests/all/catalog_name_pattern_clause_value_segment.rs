// SPDX-License-Identifier: CC0-1.0

//! Whether the clause refusing a `CatalogNameString` for the modelled `@pattern` states the
//! rejected value, over EVERY character the expression excludes below the space, driven end to
//! end over the same router the emulator boots (awsJson1_1,
//! `x-amz-target: AmazonAthena.<Operation>`).
//!
//! THE RULE UNDER TEST: a clause is a line of text a client reads, logs and matches on, so the
//! refusal quotes the value that broke the expression only where that value is one a text line
//! can carry. A name holding a character with no written form — a control character below the
//! space other than the tab, the newline and the carriage return — is stated as NO value at all:
//! the clause reads `Value at '<member>'`, naming the member and quoting the expression, and the
//! refusal reflects none of those bytes back to the caller. A name refused that way registers
//! nothing.
//!
//! `tests/all/published_constraint_renderings.rs` holds the other half of this rendering — the
//! values a sentence CAN carry, quoted back, across every operation of this service that takes a
//! catalog name — and `tests/all/data_catalog_name_rules.rs` the service's own sentence for a
//! name the expression admits. What is asserted HERE is the excluded-character class in full:
//! the rows differ along WHICH code point the class excludes, WHERE it sits in the name, and
//! which of the two writes carried it.
//!
//! Nothing here waits on the wall clock: every assertion is about what one call answers.

use serde_json::{json, Value};
use service_com_amazonaws_athena_amazonathena::state::{
    DATA_CATALOG_TYPE_GLUE, ERROR_CODE_INVALID_INPUT,
};
use smithy_server_runtime::MultiServiceRouter;

use crate::harness::{assert_refusal, call, message, router};

/// The expression a clause about a `CatalogNameString` quotes: the modelled one
/// (`smithy_query(query="shape",shape="CatalogNameString",model_path="services/service-com-amazonaws-athena-amazonathena/smithy-model/com-amazonaws-athena-amazonathena.json")`,
/// `^[\u0020-\uD7FF\uE000-\uFFFD\uD800\uDC00-\uDBFF\uDFFF\t]*$`) as this service publishes it,
/// which is the expression inside its whole-value anchors.
///
/// Written out here rather than read off the implementation, so a clause that lost any part of
/// the expression fails the row.
const PUBLISHED_CATALOG_NAME_PATTERN: &str =
    r"[\u0020-\uD7FF\uE000-\uFFFD\uD800\uDC00-\uDBFF\uDFFF\t]*";

/// The `catalog-id` parameter a GLUE catalog requires, carried by every row below so no row is
/// refused for its parameters instead of its name.
const CATALOG_ID: &str = "000000000000";

/// The member path a clause about either write's catalog name names.
const NAME_MEMBER: &str = "name";

/// The characters a refusal's sentence CAN carry among the ones below the space: the tab the
/// expression itself admits, plus the two line breaks a text line holds.
const WRITTEN_CONTROLS: [char; 3] = ['\t', '\n', '\r'];

/// The two operations that take a catalog name as the name of the catalog they WRITE, with the
/// members each requires beside it.
fn write_operations() -> [(&'static str, Value); 2] {
    [
        (
            "CreateDataCatalog",
            json!({ "Type": DATA_CATALOG_TYPE_GLUE, "Parameters": { "catalog-id": CATALOG_ID } }),
        ),
        (
            "UpdateDataCatalog",
            json!({ "Type": DATA_CATALOG_TYPE_GLUE, "Parameters": { "catalog-id": CATALOG_ID } }),
        ),
    ]
}

/// Ask `operation` for a catalog called `name`.
async fn write(
    router: &MultiServiceRouter,
    operation: &str,
    beside: &Value,
    name: &str,
) -> (u16, Value) {
    let mut request = beside.clone();
    request["Name"] = Value::String(name.to_string());
    call(router, operation, &request).await
}

/// Every catalog name the account's listing reports.
async fn listed(router: &MultiServiceRouter) -> Vec<String> {
    let (status, body) = call(router, "ListDataCatalogs", &json!({ "MaxResults": 50 })).await;
    assert_eq!(
        status, 200,
        "the account's catalogs must be listable, got {status} with {body:?}"
    );
    body["DataCatalogsSummary"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .filter_map(|summary| summary["CatalogName"].as_str().map(ToString::to_string))
        .collect()
}

/// RULE: a catalog name holding a character a sentence cannot carry is refused as the modelled
/// expression with NO value segment, whichever excluded character it holds, wherever that
/// character sits and whichever write carried it — and the refusal reflects none of those bytes
/// back, and registers nothing.
#[tokio::test]
async fn a_name_a_sentence_cannot_carry_is_refused_without_a_value_segment() {
    let router = router();
    let before = listed(&router).await;
    let expected = format!(
        "1 validation error detected: Value at '{NAME_MEMBER}' failed to satisfy constraint: \
         Member must satisfy regular expression pattern: {PUBLISHED_CATALOG_NAME_PATTERN}"
    );

    // Exhaustive over the code points the class excludes below the space — `U+0000`..`U+001F`
    // minus the tab it names, the newline and the carriage return a line of text still holds —
    // each placed at the end of a name, inside it, and alone.
    for code_point in 0x00u32..=0x1Fu32 {
        let excluded = char::from_u32(code_point).expect("every C0 code point is a character");
        if WRITTEN_CONTROLS.contains(&excluded) {
            continue;
        }
        for (placement, name) in [
            ("at the end", format!("orders_catalog{excluded}")),
            ("in the middle", format!("orders{excluded}catalog")),
            ("alone", excluded.to_string()),
        ] {
            for (operation, beside) in write_operations() {
                let case = format!("{operation}: U+{code_point:04X} {placement}");
                let (status, refused) = write(&router, operation, &beside, &name).await;
                assert_refusal(&case, status, &refused, ERROR_CODE_INVALID_INPUT, &expected);
                let stated = message(&refused);
                assert!(
                    !stated.contains("Value '"),
                    "case {case:?}: the clause must state no value, got {stated:?}"
                );
                assert!(
                    !stated
                        .chars()
                        .any(|ch| ch.is_control() && !WRITTEN_CONTROLS.contains(&ch)),
                    "case {case:?}: the refusal must reflect no unwritable character back, \
                     got {stated:?}"
                );
            }
        }
    }

    // A refused name registers nothing, so the account's listing is the one it opened with.
    assert_eq!(
        listed(&router).await,
        before,
        "a refused name must register no catalog"
    );
}
