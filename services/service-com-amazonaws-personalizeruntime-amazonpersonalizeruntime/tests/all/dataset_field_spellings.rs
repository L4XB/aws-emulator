// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the ONE correspondence between the two spellings of a dataset
//! column name: the `properties` key an ingested record writes a value under, and the
//! schema FIELD name a filter clause and a `metadataColumns` entry name that column by.
//!
//! The rule this suite pins: a column of a Personalize dataset is identified by the FIELD
//! it names, and a `properties` key and a schema field name are two spellings of one such
//! name — differing only in case and in the word separators between the words — so every
//! reader of an ingested value matches the two as names of one field and never by exact
//! string equality. A value the ingestion plane stored under the camel case the model
//! documents for a `properties` key ("The keys use camel case names that match the fields
//! in the schema") is therefore the value of the column a clause spells the way a schema
//! does, and a property naming a column the interaction row DERIVED from the record is
//! that same column — so it is dropped whichever spelling it is written in, and can never
//! sit beside the derived value as a second column for one field.
//!
//! Both services are mounted on ONE engine, every record and event is PUT through the
//! ingestion operations and what they changed is read back through an inference response,
//! so the correspondence is exercised across the two planes the way a caller drives it.
//!
//! Each suite is a table whose rows differ along what the rule generalises over: the
//! spelling the record wrote (the schema's own, the documented camel case, lower snake,
//! upper camel), the spelling the reader names (either of those), how many words the
//! field has, which reader asks (a filter clause over the entity dataset, a clause over
//! the interaction dataset, a requested metadata column) — and names that fold to
//! DIFFERENT fields, which must stay different columns.

use std::time::SystemTime;

use serde_json::{json, Value};

use service_com_amazonaws_personalizeevents_amazonpersonalizeevents::state as ingestion;
use service_com_amazonaws_personalizeruntime_amazonpersonalizeruntime::state::{
    self as registry, Campaign, RecipeType,
};

use crate::support::{entries, ids, items, Emulator, COLUMN_GENRE, RECOMMENDATIONS};

/// The dataset group every resource of this suite belongs to.
const GROUP: &str = "arn:aws:personalize:us-east-1:000000000000:dataset-group/spellings";
/// The group's Items dataset, whose records the catalog rows are put into.
const ITEMS_DATASET: &str = "arn:aws:personalize:us-east-1:000000000000:dataset/spellings/ITEMS";
/// The tracking id the group's event tracker is addressed by.
const TRACKING_ID: &str = "tracker-spellings";

/// The `USER_PERSONALIZATION` campaign of the group, with metadata in recommendations
/// enabled so a `metadataColumns` request is served rather than refused for the resource.
const CAMPAIGN: &str = "arn:aws:personalize:us-east-1:000000000000:campaign/spellings";

/// How many items the fitted catalog holds.
const CATALOG_SIZE: usize = 4;

/// The item every catalog row puts: an id the FITTED catalog does not hold, so its columns
/// are the ones its record carries and nothing else.
const PUT_ITEM: &str = "item-put";

/// The value every catalog row stores, in a spelling no seeded column carries — so a
/// clause naming it selects the put record or nothing.
const NEEDLE: &str = "needle";

/// The item the interaction rows are about, which the fitted catalog holds.
const INTERACTION_ITEM: &str = "item-0";
/// Another fitted item, which the derived-column rows name in a property so a value that
/// reshaped the row would be visible.
const SHADOW_ITEM: &str = "item-2";
/// The user those rows record their one interaction for.
const USER: &str = "user-1";
/// `Event$eventValue` the interaction rows carry: the value the row DERIVES for the
/// `EVENT_VALUE` column, against a property naming that same column.
const DERIVED_EVENT_VALUE: f64 = 5.0;
/// `Event$sentAt`: a fixed client-side instant, so nothing here depends on the wall clock.
const SENT_AT: f64 = 1_764_000_000.0;

/// The ingestion routes this suite calls (`PutItems` `POST /items`, `PutEvents`
/// `POST /events`).
const ITEMS_ROUTE: &str = "/items";
const EVENTS_ROUTE: &str = "/events";

/// One row of the two catalog suites: the spelling the record wrote a value under, the
/// spelling the reader names the column by, and whether the two name ONE dataset field.
struct SpellingRow {
    case: &'static str,
    /// The `properties` key the record is put with.
    key: &'static str,
    /// The column a filter clause or a `metadataColumns` entry names.
    column: &'static str,
    /// Whether `key` and `column` are two spellings of one field.
    same_field: bool,
}

/// The spellings a dataset column name is written in, paired with the spellings a reader
/// names it by.
///
/// Source for the correspondence: the `properties` members of the ingestion model, which
/// state that a key is "camel case names that match the fields in the ... dataset's
/// schema" and give `numberOfRatings` for the field `NUMBER_OF_RATINGS` — the two differ
/// in case and in the underscores that separate the words. The multi-word field here is
/// one the issue did not cite, and the last three rows are names that fold to DIFFERENT
/// fields, which no folding may collapse.
const SPELLING_ROWS: [SpellingRow; 9] = [
    SpellingRow {
        case: "the schema spelling on both sides",
        key: "RUNTIME_MINUTES",
        column: "RUNTIME_MINUTES",
        same_field: true,
    },
    SpellingRow {
        case: "the documented camel case key, read by the schema spelling",
        key: "runtimeMinutes",
        column: "RUNTIME_MINUTES",
        same_field: true,
    },
    SpellingRow {
        case: "a lower snake case key, read by the schema spelling",
        key: "runtime_minutes",
        column: "RUNTIME_MINUTES",
        same_field: true,
    },
    SpellingRow {
        case: "an upper camel case key, read by the schema spelling",
        key: "RuntimeMinutes",
        column: "RUNTIME_MINUTES",
        same_field: true,
    },
    SpellingRow {
        case: "the schema spelling, read by a camel case column",
        key: "RUNTIME_MINUTES",
        column: "runtimeMinutes",
        same_field: true,
    },
    SpellingRow {
        case: "a single-word field, the key in lower case",
        key: "genre",
        column: COLUMN_GENRE,
        same_field: true,
    },
    SpellingRow {
        case: "a key naming a shorter field",
        key: "RUNTIME",
        column: "RUNTIME_MINUTES",
        same_field: false,
    },
    SpellingRow {
        case: "a key naming another field of the same first word",
        key: "runtimeSeconds",
        column: "RUNTIME_MINUTES",
        same_field: false,
    },
    SpellingRow {
        case: "a key one character short of the field",
        key: "runtimeMinute",
        column: "RUNTIME_MINUTES",
        same_field: false,
    },
];

/// Register the group's ingestion targets — the event tracker and the Items dataset — as
/// the Amazon Personalize CONTROL plane mints them.
fn register_ingestion_targets(engine: &::engine::InMemoryEngine) {
    let store =
        engine.state::<ingestion::ComAmazonawsPersonalizeeventsAmazonpersonalizeeventsState>();
    let mut store = store.lock();
    store
        .register_event_tracker(TRACKING_ID, Some(GROUP.to_string()))
        .expect("the ingestion store accepts the event tracker");
    store
        .register_dataset(ITEMS_DATASET)
        .expect("the ingestion store accepts the Items dataset");
}

/// An emulator with both data planes on one engine, the group's ingestion targets, the
/// campaign fitted to the group and — when a row reads one — ONE registered filter.
///
/// A fresh one per row, so no row reads a record or an interaction another row put.
fn fixture(filter: Option<(&str, &str)>) -> Emulator {
    let emulator = Emulator::with_ingestion();
    let engine = &*emulator.engine;
    register_ingestion_targets(engine);

    // The campaign was fitted before this row ingests anything, as the control plane
    // records for the solution version a campaign deploys.
    let fitted_at = SystemTime::now();
    assert!(
        registry::register_campaign(
            engine,
            Campaign::new(
                CAMPAIGN,
                "spellings",
                RecipeType::UserPersonalization,
                items(CATALOG_SIZE)
            )
            .with_metadata_enabled()
            .fitted_to(GROUP, fitted_at)
        ),
        "the campaign seam must register the campaign"
    );
    if let Some((arn, expression)) = filter {
        assert_eq!(
            registry::register_filter(engine, arn, expression),
            Ok(true),
            "case {expression:?}: the filter seam must accept the expression"
        );
    }
    emulator
}

/// The ARN of the one filter a row registers, kept distinct per row.
fn filter_arn(index: usize) -> String {
    format!("arn:aws:personalize:us-east-1:000000000000:filter/spellings-{index}")
}

/// Put [`PUT_ITEM`] into the group's Items dataset with ONE property, written under `key`.
async fn put_item_with_property(emulator: &Emulator, key: &str, value: &str) {
    emulator
        .ingest(
            ITEMS_ROUTE,
            json!({
                "datasetArn": ITEMS_DATASET,
                "items": [{
                    "itemId": PUT_ITEM,
                    "properties": json!({ key: value }).to_string(),
                }],
            }),
        )
        .await;
}

/// Record ONE item interaction for [`USER`] on [`INTERACTION_ITEM`] through `PutEvents`,
/// carrying [`DERIVED_EVENT_VALUE`] and the row's `properties`.
async fn record_event_with_properties(emulator: &Emulator, properties: &Value) {
    emulator
        .ingest(
            EVENTS_ROUTE,
            json!({
                "trackingId": TRACKING_ID,
                "sessionId": format!("session-{USER}"),
                "userId": USER,
                "eventList": [{
                    "eventType": "watch",
                    "sentAt": SENT_AT,
                    "itemId": INTERACTION_ITEM,
                    "eventValue": DERIVED_EVENT_VALUE,
                    "eventId": "spellings-row",
                    "properties": properties.to_string(),
                }],
            }),
        )
        .await;
}

/// One `GetRecommendations` body for the suite's campaign, asking for the whole catalog
/// and the put record on top of it.
fn request(extra: Value) -> Value {
    let mut body = json!({
        "campaignArn": CAMPAIGN,
        "userId": USER,
        "numResults": CATALOG_SIZE + 1,
    });
    let Value::Object(extra) = extra else {
        panic!("the extra members of a request are an object, got {extra}");
    };
    for (member, value) in extra {
        body[member] = value;
    }
    body
}

#[tokio::test]
async fn a_filter_clause_reads_an_ingested_property_as_the_field_its_name_names() {
    for (index, row) in SPELLING_ROWS.iter().enumerate() {
        let arn = filter_arn(index);
        let expression = format!(
            "INCLUDE ItemID WHERE Items.{} IN (\"{NEEDLE}\")",
            row.column
        );
        let emulator = fixture(Some((&arn, &expression)));
        put_item_with_property(&emulator, row.key, NEEDLE).await;

        let response = emulator
            .ok(RECOMMENDATIONS, request(json!({ "filterArn": arn })))
            .await;
        let returned = ids(&response, "itemList", "itemId");
        // An INCLUDE clause keeps only the entries whose column holds the value it names,
        // and no fitted entry holds it — so the put record comes back exactly when its
        // property names the field the clause reads.
        let expected: Vec<String> = if row.same_field {
            vec![PUT_ITEM.to_string()]
        } else {
            Vec::new()
        };
        assert_eq!(
            returned, expected,
            "case {:?}: the clause {expression:?} over a record put with {:?} expected \
             {expected:?}, got {returned:?}",
            row.case, row.key
        );
    }
}

#[tokio::test]
async fn a_requested_metadata_column_serves_the_value_the_ingested_property_stored() {
    for row in SPELLING_ROWS.iter() {
        let emulator = fixture(None);
        put_item_with_property(&emulator, row.key, NEEDLE).await;
        let body = request(json!({ "metadataColumns": { "ITEMS": [row.column] } }));

        if !row.same_field {
            // The requested column names a field no entry of the catalog carries, so the
            // request is refused for the resolved catalog — the rule that holds whatever
            // the record's own key happened to be.
            let refusal = emulator.refusal(RECOMMENDATIONS, body).await;
            assert_eq!(
                (refusal.status, refusal.code.as_str()),
                (400, "InvalidInputException"),
                "case {:?}: a column no catalog entry carries must be refused, got {refusal:?}",
                row.case
            );
            assert!(
                refusal.message.contains("the column is not in the Items dataset"),
                "case {:?}: expected the refusal naming the Items dataset, got {:?}",
                row.case,
                refusal.message
            );
            continue;
        }

        let response = emulator.ok(RECOMMENDATIONS, body).await;
        let served = entries(&response, "itemList")
            .into_iter()
            .find(|entry| entry.get("itemId").and_then(Value::as_str) == Some(PUT_ITEM))
            .unwrap_or_else(|| {
                panic!("case {:?}: no entry for {PUT_ITEM} in {response}", row.case)
            });
        assert_eq!(
            served
                .get("metadata")
                .and_then(|metadata| metadata.get(row.column))
                .and_then(Value::as_str),
            Some(NEEDLE),
            "case {:?}: the column {} of a record put with {:?} expected {NEEDLE}, got {served}",
            row.case,
            row.column,
            row.key
        );
    }
}

/// One row of the interaction suite: the `properties` the event carries beside its own
/// members, and the clause the row is read back through.
struct DerivedRow {
    case: &'static str,
    /// The event's `properties` object, as the modelled JSON string map.
    properties: fn() -> Value,
    /// The registered filter's expression.
    expression: &'static str,
    /// Whether the item the interaction is about survives the filter — always the answer
    /// the RECORD's own values give, because a property naming a column the row derived
    /// cannot reshape it.
    kept: bool,
}

/// The interaction rows: a property naming a column the row DERIVED (`EVENT_VALUE` from
/// `Event$eventValue`, `ITEM_ID` from `Event$itemId`) in several spellings of that
/// column's name, read back through clauses in both spellings — plus a property naming a
/// column the row derives NOTHING for, which is kept like any other.
const DERIVED_ROWS: [DerivedRow; 8] = [
    DerivedRow {
        case: "a camel case eventValue property, read by the schema spelling",
        properties: || json!({ "eventValue": "42" }),
        expression: "INCLUDE ItemID WHERE Interactions.EVENT_VALUE > 10",
        kept: false,
    },
    DerivedRow {
        case: "a camel case eventValue property, read by its own spelling",
        properties: || json!({ "eventValue": "42" }),
        expression: "INCLUDE ItemID WHERE Interactions.eventValue > 10",
        kept: false,
    },
    DerivedRow {
        case: "the derived event value answers a camel case clause",
        properties: || json!({ "eventValue": "42" }),
        expression: "INCLUDE ItemID WHERE Interactions.eventValue < 10",
        kept: true,
    },
    DerivedRow {
        case: "a lower snake case event_value property",
        properties: || json!({ "event_value": "42" }),
        expression: "INCLUDE ItemID WHERE Interactions.EVENT_VALUE > 10",
        kept: false,
    },
    DerivedRow {
        case: "a camel case itemId property naming another item",
        properties: || json!({ "itemId": SHADOW_ITEM }),
        expression: "INCLUDE ItemID WHERE Interactions.itemId IN (\"item-2\")",
        kept: false,
    },
    DerivedRow {
        case: "the row's own item answers a camel case clause",
        properties: || json!({ "itemId": SHADOW_ITEM }),
        expression: "INCLUDE ItemID WHERE Interactions.itemId IN (\"item-0\")",
        kept: true,
    },
    DerivedRow {
        case: "an ITEM_ID property in the schema spelling",
        properties: || json!({ "ITEM_ID": SHADOW_ITEM }),
        expression: "INCLUDE ItemID WHERE Interactions.ITEM_ID IN (\"item-0\")",
        kept: true,
    },
    DerivedRow {
        case: "a camel case property naming a column the row derives nothing for",
        properties: || json!({ "deviceType": "mobile" }),
        expression: "INCLUDE ItemID WHERE Interactions.DEVICE_TYPE IN (\"mobile\")",
        kept: true,
    },
];

#[tokio::test]
async fn a_property_naming_a_derived_interaction_column_cannot_reshape_the_row() {
    for (index, row) in DERIVED_ROWS.iter().enumerate() {
        let arn = filter_arn(index);
        let emulator = fixture(Some((&arn, row.expression)));
        record_event_with_properties(&emulator, &(row.properties)()).await;

        let response = emulator
            .ok(RECOMMENDATIONS, request(json!({ "filterArn": arn })))
            .await;
        let returned = ids(&response, "itemList", "itemId");
        // An INCLUDE clause over an interaction dataset keeps the entries this user's
        // recorded rows match, and the one recorded row is about one item — so the row
        // either keeps that item or nothing at all.
        let expected: Vec<String> = if row.kept {
            vec![INTERACTION_ITEM.to_string()]
        } else {
            Vec::new()
        };
        assert_eq!(
            returned, expected,
            "case {:?}: the clause {:?} over an event carrying {} expected {expected:?}, got \
             {returned:?}",
            row.case,
            row.expression,
            (row.properties)()
        );
    }
}
