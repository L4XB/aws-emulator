// SPDX-License-Identifier: CC0-1.0

//! ONE column per dataset field: what a catalog row answers when the names it was filled
//! with are several spellings of ONE field.
//!
//! The rule this suite pins: a row of dataset columns holds exactly one value per dataset
//! FIELD — a value written under another spelling of a field the row already holds
//! replaces that field's value instead of standing beside it as a second column — so every
//! reader of a row answers from that one value, whichever spelling a `metadataColumns`
//! entry or a filter clause names the field by, and a value written later for the field is
//! what every one of them reads.
//!
//! Two spellings of one field differ only in case and in the word separators between the
//! words, which is the correspondence the ingestion model publishes for a `properties`
//! key ("The keys use camel case names that match the fields in the schema ... the
//! `numberOfRatings` matches the 'NUMBER_OF_RATINGS' field defined in the Items schema") —
//! the source for every spelling written out in [`FIELD_ROWS`].
//!
//! Each suite is a TABLE whose rows differ along what the rule generalises over: how many
//! spellings one field's value was written under (one, two, three), the ORDER they were
//! written in, how many words the field name has, and which spellings the readers name it
//! by (the schema's own, the documented camel case, lower snake case, upper camel case).
//! Three readers are driven over each row: a requested metadata column, a filter clause
//! that must keep the entry, and a filter clause on a replaced value that must drop it.
//!
//! The rows are read back through three assemblies of one catalog row: the one this
//! crate's registration seam builds, the RAW column map another plane hands the registry
//! (the Amazon Personalize control plane fills one from an import's own column names and
//! from a record's caller-spelled `properties`), and a row an ingested `PutItems` is
//! applied over after the catalog was fitted.

use std::collections::{BTreeMap, BTreeSet};
use std::time::SystemTime;

use serde_json::{json, Value};

use service_com_amazonaws_personalizeevents_amazonpersonalizeevents::state as ingestion;
use service_com_amazonaws_personalizeruntime_amazonpersonalizeruntime::state::{
    self as registry, Campaign, Item, RecipeType,
};

use crate::support::{entries, ids, Emulator, RECOMMENDATIONS};

/// The campaign every row reads, with metadata in recommendations enabled so a
/// `metadataColumns` request is served rather than refused for the resource.
const CAMPAIGN: &str = "arn:aws:personalize:us-east-1:000000000000:campaign/one-column";

/// The dataset group the overlay suite's campaign is fitted to, and its Items dataset —
/// the ingestion target `PutItems` writes into.
const GROUP: &str = "arn:aws:personalize:us-east-1:000000000000:dataset-group/one-column";
const ITEMS_DATASET: &str = "arn:aws:personalize:us-east-1:000000000000:dataset/one-column/ITEMS";

/// `PutItems`: `POST /items` on the ingestion data plane.
const ITEMS_ROUTE: &str = "/items";

/// The user every request personalizes for.
const USER: &str = "user-1";

/// The catalog entry whose row carries the spellings under test, and a second entry so no
/// row is read out of a one-entry catalog.
const SUBJECT: &str = "item-subject";
const OTHER: &str = "item-other";

/// The value an ingested `PutItems` writes over the fitted row in the overlay suite, in a
/// form no fitted value takes.
const PUT_VALUE: &str = "put-after-fitting";

/// One row of the tables: the spellings one field's value is written under, in write
/// order, and the spellings a reader names that field by.
struct FieldRow {
    case: &'static str,
    /// `(spelling, value)`, applied in this order. Every entry names ONE dataset field.
    written: &'static [(&'static str, &'static str)],
    /// The spellings a `metadataColumns` entry and a filter clause name the field by.
    readers: &'static [&'static str],
}

impl FieldRow {
    /// The value the LAST write gave the field: what every reader of a row built by
    /// writing them in order must answer.
    fn latest(&self) -> &'static str {
        self.written
            .last()
            .expect("every row writes at least one value")
            .1
    }

    /// The values the row wrote, as a set — what one answer of an ambiguous row has to be
    /// drawn from.
    fn values(&self) -> BTreeSet<&'static str> {
        self.written.iter().map(|(_, value)| *value).collect()
    }

    /// The row's columns as a RAW map, the way a plane that fills a column map by name
    /// hands one over.
    fn raw_columns(&self) -> BTreeMap<String, String> {
        self.written
            .iter()
            .map(|(name, value)| ((*name).to_string(), (*value).to_string()))
            .collect()
    }
}

/// The spellings under test. Source for the correspondence: the `properties` members of
/// the ingestion model, which state that a key is a camel case name matching the dataset
/// schema's field and give `numberOfRatings` for the field `NUMBER_OF_RATINGS` — so two
/// spellings of one field differ only in case and in the word separators. `RUNTIME_MINUTES`
/// is a field the issue did not cite.
const FIELD_ROWS: &[FieldRow] = &[
    FieldRow {
        case: "a single-word field, the schema spelling then lower case",
        written: &[("GENRE", "drama"), ("genre", "comedy")],
        readers: &["GENRE", "genre", "Genre"],
    },
    FieldRow {
        case: "the same single-word field, written the other way round",
        written: &[("genre", "comedy"), ("GENRE", "drama")],
        readers: &["GENRE", "genre"],
    },
    FieldRow {
        case: "a two-word field, the schema spelling then the documented camel case",
        written: &[("RUNTIME_MINUTES", "90"), ("runtimeMinutes", "120")],
        readers: &["RUNTIME_MINUTES", "runtimeMinutes", "runtime_minutes"],
    },
    FieldRow {
        case: "a two-word field written under three spellings",
        written: &[
            ("runtimeMinutes", "90"),
            ("RUNTIME_MINUTES", "100"),
            ("RuntimeMinutes", "110"),
        ],
        readers: &[
            "RUNTIME_MINUTES",
            "runtimeMinutes",
            "RuntimeMinutes",
            "runtime_minutes",
        ],
    },
    FieldRow {
        case: "one spelling only, read by every other",
        written: &[("GENRE", "documentary")],
        readers: &["GENRE", "genre", "Genre"],
    },
];

/// The ARN of the one filter a case registers, kept distinct per registration.
fn filter_arn(index: usize) -> String {
    format!("arn:aws:personalize:us-east-1:000000000000:filter/one-column-{index}")
}

/// Register the campaign the suites read, over a catalog whose [`SUBJECT`] entry carries
/// `attributes`, optionally fitted to [`GROUP`] at `fitted_at`.
fn register(emulator: &Emulator, attributes: BTreeMap<String, String>, fitted_at: Option<SystemTime>) {
    let subject = Item {
        item_id: SUBJECT.to_string(),
        base_score: 2.0,
        attributes,
    };
    let campaign = Campaign::new(
        CAMPAIGN,
        "one-column",
        RecipeType::UserPersonalization,
        vec![subject, Item::new(OTHER, 1.0)],
    )
    .with_metadata_enabled();
    let campaign = match fitted_at {
        Some(fitted_at) => campaign.fitted_to(GROUP, fitted_at),
        None => campaign,
    };
    assert!(
        registry::register_campaign(&*emulator.engine, campaign),
        "the campaign seam must register the campaign"
    );
}

/// One `GetRecommendations` body over the suite's campaign.
fn request(extra: Value) -> Value {
    let mut body = json!({
        "campaignArn": CAMPAIGN,
        "userId": USER,
        "numResults": 4,
    });
    let Value::Object(extra) = extra else {
        panic!("the extra members of a request are an object, got {extra}");
    };
    for (member, value) in extra {
        body[member] = value;
    }
    body
}

/// The `metadata` map the response reports for [`SUBJECT`].
fn metadata_of(case: &str, response: &Value) -> Value {
    entries(response, "itemList")
        .into_iter()
        .find(|entry| entry.get("itemId").and_then(Value::as_str) == Some(SUBJECT))
        .unwrap_or_else(|| panic!("case {case:?}: no entry for {SUBJECT} in {response}"))
        .get("metadata")
        .cloned()
        .unwrap_or(Value::Null)
}

/// The value a `metadataColumns` request naming `column` reports for [`SUBJECT`], and the
/// assertion that the reported map carries exactly that ONE column: a row holds one column
/// per field, so one requested column is answered with one.
async fn reported_value(emulator: &Emulator, case: &str, column: &str) -> String {
    let response = emulator
        .ok(
            RECOMMENDATIONS,
            request(json!({ "metadataColumns": { "ITEMS": [column] } })),
        )
        .await;
    let metadata = metadata_of(case, &response);
    let reported = metadata
        .as_object()
        .unwrap_or_else(|| panic!("case {case:?}: expected a metadata map, got {metadata}"));
    assert_eq!(
        reported.len(),
        1,
        "case {case:?}: the column {column:?} must be answered with one value, got {metadata}"
    );
    reported
        .get(column)
        .and_then(Value::as_str)
        .unwrap_or_else(|| {
            panic!("case {case:?}: expected the column {column:?} in {metadata}")
        })
        .to_string()
}

/// The ids a request filtered by `INCLUDE ItemID WHERE Items.<column> IN ("<value>")`
/// reports — the second reader of a row, which reads the same stored value the metadata
/// map does.
async fn filtered_ids(
    emulator: &Emulator,
    case: &str,
    index: usize,
    column: &str,
    value: &str,
) -> Vec<String> {
    let arn = filter_arn(index);
    let expression = format!("INCLUDE ItemID WHERE Items.{column} IN (\"{value}\")");
    assert_eq!(
        registry::register_filter(&*emulator.engine, &arn, &expression),
        Ok(true),
        "case {case:?}: the filter seam must accept {expression:?}"
    );
    let response = emulator
        .ok(RECOMMENDATIONS, request(json!({ "filterArn": arn })))
        .await;
    ids(&response, "itemList", "itemId")
}

#[tokio::test]
async fn a_value_written_under_another_spelling_of_a_field_replaces_that_fields_value() {
    for row in FIELD_ROWS {
        let emulator = Emulator::new();
        let mut subject = Item::new(SUBJECT, 2.0);
        for (spelling, value) in row.written {
            subject = subject.with_attribute(*spelling, *value);
        }
        // The seam fills the row one column at a time, so the row the registry holds is
        // the one its writes meant: one column, the latest value.
        register(&emulator, subject.attributes.clone(), None);
        assert_eq!(
            subject.attributes.len(),
            1,
            "case {:?}: the entry must carry ONE column for the field, got {:?}",
            row.case,
            subject.attributes
        );

        for reader in row.readers {
            let reported = reported_value(&emulator, row.case, reader).await;
            assert_eq!(
                reported,
                row.latest(),
                "case {:?}: the column {reader:?} expected {:?}, got {reported:?}",
                row.case,
                row.latest()
            );
        }
    }
}

#[tokio::test]
async fn a_row_assembled_elsewhere_answers_one_value_to_every_reader_spelling() {
    for row in FIELD_ROWS {
        let emulator = Emulator::new();
        // The RAW map another plane hands over, which may name one field twice.
        register(&emulator, row.raw_columns(), None);

        let mut answered: BTreeSet<String> = BTreeSet::new();
        for reader in row.readers {
            answered.insert(reported_value(&emulator, row.case, reader).await);
        }
        assert_eq!(
            answered.len(),
            1,
            "case {:?}: one row must answer one way, got {answered:?} for {:?}",
            row.case,
            row.readers
        );
        let answer = answered
            .iter()
            .next()
            .expect("one answer")
            .clone();
        assert!(
            row.values().contains(answer.as_str()),
            "case {:?}: the answer {answer:?} must be one of the written values {:?}",
            row.case,
            row.values()
        );

        // Every filter clause reads that same one value, whichever spelling it names the
        // field by: the clause on the answer keeps the entry, a clause on a value the row
        // no longer answers with keeps nothing.
        for (index, reader) in row.readers.iter().enumerate() {
            let kept = filtered_ids(&emulator, row.case, index, reader, &answer).await;
            assert_eq!(
                kept,
                vec![SUBJECT.to_string()],
                "case {:?}: a clause on {reader:?} = {answer:?} must keep {SUBJECT}, got {kept:?}",
                row.case
            );
        }
        for (index, replaced) in row
            .values()
            .into_iter()
            .filter(|value| *value != answer)
            .enumerate()
        {
            let reader = row.readers[index % row.readers.len()];
            let dropped = filtered_ids(
                &emulator,
                row.case,
                row.readers.len() + index,
                reader,
                replaced,
            )
            .await;
            assert!(
                dropped.is_empty(),
                "case {:?}: a clause on {reader:?} = {replaced:?}, a value the row does not \
                 hold, must keep nothing, got {dropped:?}",
                row.case
            );
        }
    }
}

#[tokio::test]
async fn an_ingested_put_replaces_the_fitted_value_for_every_reader_spelling() {
    for row in FIELD_ROWS {
        let emulator = Emulator::with_ingestion();
        {
            let store = emulator
                .engine
                .state::<ingestion::ComAmazonawsPersonalizeeventsAmazonpersonalizeeventsState>();
            let mut store = store.lock();
            store
                .register_dataset(ITEMS_DATASET)
                .expect("the ingestion store accepts the Items dataset");
        }
        // The catalog was fitted before this row puts anything, as the control plane
        // records for the solution version a campaign deploys.
        register(&emulator, row.raw_columns(), Some(SystemTime::now()));

        // The latest put for the field, written under the LAST spelling the row reads by —
        // so the put and the fitted row never agree on the key.
        let put_under = row.readers[row.readers.len() - 1];
        emulator
            .ingest(
                ITEMS_ROUTE,
                json!({
                    "datasetArn": ITEMS_DATASET,
                    "items": [{
                        "itemId": SUBJECT,
                        "properties": json!({ put_under: PUT_VALUE }).to_string(),
                    }],
                }),
            )
            .await;

        for reader in row.readers {
            let reported = reported_value(&emulator, row.case, reader).await;
            assert_eq!(
                reported, PUT_VALUE,
                "case {:?}: after a put under {put_under:?}, the column {reader:?} expected \
                 {PUT_VALUE:?}, got {reported:?}",
                row.case
            );
        }
        // And no clause reads the value the put replaced, whichever spelling names it.
        for (index, replaced) in row.values().into_iter().enumerate() {
            let reader = row.readers[index % row.readers.len()];
            let dropped = filtered_ids(&emulator, row.case, index, reader, replaced).await;
            assert!(
                dropped.is_empty(),
                "case {:?}: a clause on {reader:?} = {replaced:?}, the value the put \
                 replaced, must keep nothing, got {dropped:?}",
                row.case
            );
        }
    }
}
