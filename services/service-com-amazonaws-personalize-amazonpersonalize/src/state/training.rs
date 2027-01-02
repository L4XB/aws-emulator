// SPDX-License-Identifier: CC0-1.0

//! What a solution version is TRAINED on: the catalog read out of a dataset group's own
//! records when `CreateSolutionVersion` runs, and which a campaign deploying that
//! version recommends from.
//!
//! # What is real here, and what Amazon Personalize does instead
//!
//! Amazon Personalize fits a learned model (User-Personalization, Personalized-Ranking,
//! SIMS, …) to the interactions, items and users of the dataset group and serves
//! inference from it. This emulator cannot fit those models, and it never invents a
//! catalog: everything below is READ from records that were actually put into the
//! dataset group —
//!
//! * the rows a `CreateDatasetImportJob` imported out of object storage
//!   ([`crate::state::DatasetRecord::imported`]), and
//! * the records and events the Amazon Personalize Events data plane ingested into the
//!   same datasets and the group's event trackers.
//!
//! What it fits instead is stated once, here, so every campaign agrees:
//!
//! * a catalog ENTRY is an item id (or an action id) that either the Items/Actions
//!   dataset describes or an interaction mentions;
//! * its POPULARITY is the number of interactions that mention it — the only signal
//!   these records carry about how likely it is to be chosen — and an entry nothing
//!   interacted with carries none;
//! * an ingested event the ingestion plane recorded as a repeat of an event id that
//!   stream had already seen is not part of the training data at all: "Any subsequent
//!   events after the first with the same event ID are not used in model training"
//!   (`Event$eventId`), which is a rule about TRAINING — the record itself stays in the
//!   stream, and every other reader of it still sees it;
//! * its METADATA columns are the other columns of its Items (or Actions) row, which is
//!   what a `metadataColumns` request and a filter expression read;
//! * a USER's affinity is the other side of those same interactions — which items each
//!   user's interactions mention, and how many — which is what a model of a
//!   user-segmentation recipe reads ([`UserAffinity`]).
//!
//! The inference plane turns a popularity into a per-user prediction score of its own
//! (`scoring::Seed::relevance` in the runtime crate); nothing here claims to be a model.
//! Deterministic and derived from persisted rows: two solution versions trained on the
//! same records agree, and no campaign recommends an item nothing stored.

use std::collections::BTreeMap;

use ::service_com_amazonaws_personalizeevents_amazonpersonalizeevents::state as ingestion;
use ::service_com_amazonaws_personalizeruntime_amazonpersonalizeruntime::state as runtime;

use crate::state::import::{column, Row, ACTION_ID_COLUMN, ITEM_ID_COLUMN, USER_ID_COLUMN};
use crate::state::ingested::properties_of;
use crate::state::{is_dataset_type, ComAmazonawsPersonalizeAmazonpersonalizeState};

/// The most catalog entries one solution version retains.
///
/// An EMULATOR bound on what one trained model holds, and therefore on what one campaign
/// registered in the inference registry keeps resident: a dataset may hold far more rows
/// ([`crate::state::import::MAX_DATASET_ROWS`]) than a developer host should keep a
/// per-campaign copy of. The entries kept are the most popular ones, so a bounded catalog
/// is the head of the same ordering a full one would report. How many catalogs the store
/// keeps at once is bounded in turn by
/// [`crate::state::pipeline::MAX_RETAINED_CATALOG_ENTRIES`], so the PRODUCT is capped and
/// not just each factor.
pub const MAX_CATALOG_ENTRIES: usize = 1_000;

/// What the model knows about ONE user: how much of the training data is that user's, and
/// which items it saw them interact with.
///
/// It is the other side of the same interactions an entry's popularity is counted from —
/// an interaction mentions a user and an item — and it is what a model of a
/// user-segmentation recipe reads: "creates segments of users based on their affinity for
/// the items you specify" ([`crate::state::pipeline::RECIPES`]), so the affinity a segment
/// is drawn from is how many of those interactions are this user's with those items
/// ([`crate::state::batch_segments::Audience::segment`]).
#[derive(Debug, Clone, Default)]
pub struct UserAffinity {
    /// The user id the training data carried.
    pub user_id: String,
    /// How many interactions of the training data are this user's, items and actions
    /// together.
    pub interactions: usize,
    /// How many of them are with each ITEM, keyed by item id. An action interaction
    /// mentions an action rather than an item, so it counts towards `interactions` and
    /// stands in no entry here.
    pub items: BTreeMap<String, usize>,
}

/// The catalog a solution version was trained on.
#[derive(Debug, Clone, Default)]
pub struct TrainedCatalog {
    /// The items the model knows, most popular first.
    pub items: Vec<runtime::Item>,
    /// The actions the model knows, most popular first.
    pub actions: Vec<runtime::Action>,
    /// How many interactions the training data held, across items and actions. The
    /// training signal itself: a dataset group with none has nothing to fit a model to.
    pub interactions: usize,
    /// How many distinct users those interactions came from.
    pub users: usize,
    /// The users the model knows, the most interactions first and bounded exactly as the
    /// catalog's entries are ([`MAX_CATALOG_ENTRIES`]): the audience a batch segment job
    /// draws a segment from.
    pub user_affinity: Vec<UserAffinity>,
}

impl TrainedCatalog {
    /// How many catalog entries this trained model holds, items and actions together:
    /// what one more trained version (and one more campaign deploying it) costs the
    /// store, measured against
    /// [`crate::state::pipeline::MAX_RETAINED_CATALOG_ENTRIES`].
    pub fn entries(&self) -> usize {
        self.items.len().saturating_add(self.actions.len())
    }
}

/// One entry under construction: its popularity and its metadata columns.
///
/// The columns are a row keyed by the dataset FIELD each of its names names
/// ([`runtime::columns::Row`]), because the two sources that describe an entry spell a
/// field their own way — an import's rows carry the schema's column names, an ingested
/// record carries the caller's `properties` keys — and both describe ONE column per field:
/// a value from either replaces that field's value instead of standing beside it as a
/// second column, so the trained entry holds the value the latest of them wrote.
#[derive(Debug, Default)]
struct Entry {
    interactions: usize,
    attributes: runtime::columns::Row,
}

/// Train on everything the dataset group `dataset_group_arn` holds.
///
/// `ingested` is the Amazon Personalize Events store, when this engine carries it: the
/// records that data plane holds for the group's datasets and trackers are part of the
/// group's data exactly as the bulk-imported rows are ("how new bulk records influence
/// recommendations depends on the [...] recipe", `CreateDatasetImportJob` doc), so a
/// model trained without them would ignore data the caller streamed in.
///
/// A pure read of both stores: training derives a catalog, it changes no dataset.
pub fn train(
    store: &ComAmazonawsPersonalizeAmazonpersonalizeState,
    dataset_group_arn: &str,
    ingested: Option<&ingestion::ComAmazonawsPersonalizeeventsAmazonpersonalizeeventsState>,
) -> TrainedCatalog {
    let mut items: BTreeMap<String, Entry> = BTreeMap::new();
    let mut actions: BTreeMap<String, Entry> = BTreeMap::new();
    let mut users: BTreeMap<String, UserAffinity> = BTreeMap::new();
    let mut interactions = 0_usize;

    for dataset in store
        .datasets
        .values()
        .filter(|dataset| dataset.dataset_group_arn == dataset_group_arn)
    {
        // The BULK rows an import job read into this dataset.
        if is_dataset_type(dataset, "Interactions") {
            for row in &dataset.imported {
                let item_id = column(row, ITEM_ID_COLUMN);
                if let Some(item_id) = item_id {
                    items.entry(item_id.to_string()).or_default().interactions += 1;
                    interactions += 1;
                }
                if let Some(user_id) = column(row, USER_ID_COLUMN) {
                    interacted(&mut users, user_id, item_id);
                }
            }
        } else if is_dataset_type(dataset, "Action_Interactions") {
            for row in &dataset.imported {
                if let Some(action_id) = column(row, ACTION_ID_COLUMN) {
                    actions.entry(action_id.to_string()).or_default().interactions += 1;
                    interactions += 1;
                }
                if let Some(user_id) = column(row, USER_ID_COLUMN) {
                    interacted(&mut users, user_id, None);
                }
            }
        } else if is_dataset_type(dataset, "Items") {
            for row in &dataset.imported {
                if let Some(item_id) = column(row, ITEM_ID_COLUMN) {
                    describe(items.entry(item_id.to_string()).or_default(), row, ITEM_ID_COLUMN);
                }
            }
        } else if is_dataset_type(dataset, "Actions") {
            for row in &dataset.imported {
                if let Some(action_id) = column(row, ACTION_ID_COLUMN) {
                    describe(
                        actions.entry(action_id.to_string()).or_default(),
                        row,
                        ACTION_ID_COLUMN,
                    );
                }
            }
        } else if is_dataset_type(dataset, "Users") {
            for row in &dataset.imported {
                if let Some(user_id) = column(row, USER_ID_COLUMN) {
                    known_user(&mut users, user_id);
                }
            }
        }

        // The records the INGESTION data plane holds for the same dataset.
        let Some(ingested) = ingested else { continue };
        let Some(streamed) = ingested.datasets.get(&dataset.dataset_arn) else {
            continue;
        };
        for (id, record) in &streamed.items {
            let entry = items.entry(id.clone()).or_default();
            for (name, value) in properties_of(record) {
                entry.attributes.set(&name, value);
            }
        }
        for (id, record) in &streamed.actions {
            let entry = actions.entry(id.clone()).or_default();
            for (name, value) in properties_of(record) {
                entry.attributes.set(&name, value);
            }
        }
        for user_id in streamed.users.keys() {
            known_user(&mut users, user_id);
        }
    }

    // The events the group's own trackers ingested are interactions too — except the ones
    // the ingestion plane recorded as repeats of an event id it had already seen: "Any
    // subsequent events after the first with the same event ID are not used in model
    // training" (`Event$eventId` / `ActionInteraction$eventId`), so training is where
    // that exclusion applies, and the stream still holds every record for every other
    // reader of it.
    if let Some(ingested) = ingested {
        for tracker in ingested
            .event_trackers
            .values()
            .filter(|tracker| tracker.dataset_group_arn.as_deref() == Some(dataset_group_arn))
        {
            for event in tracker
                .events
                .iter()
                .filter(|event| event.used_in_model_training)
            {
                if let Some(item_id) = &event.item_id {
                    items.entry(item_id.clone()).or_default().interactions += 1;
                    interactions += 1;
                }
                if let Some(user_id) = &event.user_id {
                    interacted(&mut users, user_id, event.item_id.as_deref());
                }
            }
            for interaction in tracker
                .action_interactions
                .iter()
                .filter(|interaction| interaction.used_in_model_training)
            {
                actions
                    .entry(interaction.action_id.clone())
                    .or_default()
                    .interactions += 1;
                interactions += 1;
                if let Some(user_id) = &interaction.user_id {
                    interacted(&mut users, user_id, None);
                }
            }
        }
    }

    TrainedCatalog {
        items: ranked(items)
            .into_iter()
            .map(|(id, entry)| runtime::Item {
                item_id: id,
                base_score: entry.interactions as f64,
                attributes: entry.attributes.into_columns(),
            })
            .collect(),
        actions: ranked(actions)
            .into_iter()
            .map(|(id, entry)| runtime::Action {
                action_id: id,
                base_score: entry.interactions as f64,
                attributes: entry.attributes.into_columns(),
            })
            .collect(),
        interactions,
        users: users.len(),
        user_affinity: ranked_users(users),
    }
}

/// Record that the training data holds one interaction of `user_id`, with `item_id` when
/// it mentions an item.
///
/// The user is known to the model from the interaction alone: a dataset group whose Users
/// dataset never described them still saw them interact.
fn interacted(
    users: &mut BTreeMap<String, UserAffinity>,
    user_id: &str,
    item_id: Option<&str>,
) {
    let user = known_user(users, user_id);
    user.interactions += 1;
    if let Some(item_id) = item_id {
        *user.items.entry(item_id.to_string()).or_default() += 1;
    }
}

/// The entry for a user the model knows, created holding no interaction at all: a user a
/// Users dataset describes, or one the ingestion plane stored a record for, is part of the
/// audience whether or not any interaction mentions them.
fn known_user<'a>(
    users: &'a mut BTreeMap<String, UserAffinity>,
    user_id: &str,
) -> &'a mut UserAffinity {
    users.entry(user_id.to_string()).or_insert_with(|| UserAffinity {
        user_id: user_id.to_string(),
        ..UserAffinity::default()
    })
}

/// The users of one model, the most interactions first and bounded by
/// [`MAX_CATALOG_ENTRIES`] exactly as the catalog's entries are, with the id settling a tie
/// so the audience is the same on every run.
fn ranked_users(users: BTreeMap<String, UserAffinity>) -> Vec<UserAffinity> {
    let mut ranked: Vec<UserAffinity> = users.into_values().collect();
    ranked.sort_by(|left, right| {
        right
            .interactions
            .cmp(&left.interactions)
            .then_with(|| left.user_id.cmp(&right.user_id))
    });
    ranked.truncate(MAX_CATALOG_ENTRIES);
    ranked
}

/// Record an entry's metadata columns: every column of its own row except the one that
/// names it, which is the entry's id rather than a column of its metadata.
///
/// The id column is recognised through the same spelling correspondence every other reader
/// of a record's columns uses ([`crate::state::names_same_field`]), so no spelling of it
/// reads back as an attribute of the entry it identifies.
fn describe(entry: &mut Entry, row: &Row, id_column: &str) {
    for (name, value) in row {
        if crate::state::names_same_field(name, id_column) || value.is_empty() {
            continue;
        }
        entry.attributes.set(name, value.clone());
    }
}

/// The entries of one catalog, most popular first and bounded by
/// [`MAX_CATALOG_ENTRIES`], with the id settling a tie so the catalog is the same on
/// every run.
fn ranked(entries: BTreeMap<String, Entry>) -> Vec<(String, Entry)> {
    let mut ranked: Vec<(String, Entry)> = entries.into_iter().collect();
    ranked.sort_by(|(left_id, left), (right_id, right)| {
        right
            .interactions
            .cmp(&left.interactions)
            .then_with(|| left_id.cmp(right_id))
    });
    ranked.truncate(MAX_CATALOG_ENTRIES);
    ranked
}

#[cfg(test)]
mod tests {
    use std::time::SystemTime;

    use super::*;

    /// The dataset group whose trackers the cases ingest through.
    const GROUP: &str = "arn:aws:personalize:us-east-1:000000000000:dataset-group/demo";

    /// One submitted item-interaction event: the `eventId` the caller sent and the item it
    /// mentions.
    type Submitted = (&'static str, &'static str);

    /// One case: the batch as sent, how many interactions the training data must then
    /// hold, and the catalog it must fit (item id and popularity, most popular first).
    struct TrainingCase {
        label: &'static str,
        batch: &'static [Submitted],
        expected_interactions: usize,
        expected_items: &'static [(&'static str, f64)],
    }

    /// Ingest `batch` into the item-interaction stream of one tracker of [`GROUP`], by the
    /// ingestion plane's OWN pass — so what the stream holds, and which of its records the
    /// ingestion plane recorded as the first under its event id, are decided exactly as
    /// `PutEvents` decides them.
    fn ingested_store(
        batch: &[Submitted],
    ) -> ingestion::ComAmazonawsPersonalizeeventsAmazonpersonalizeeventsState {
        let mut store =
            ingestion::ComAmazonawsPersonalizeeventsAmazonpersonalizeeventsState::default();
        let mut minted = 0_u64;
        store
            .register_event_tracker("tracker-1", Some(GROUP.to_string()))
            .expect("the store accepts the tracker");
        // The pass reads the tracker's stream and the store's dataset registry at once (a
        // record is validated against the columns of the dataset its stream feeds), so the
        // borrow is split by field, exactly as `PutEvents` splits it.
        let ingestion::ComAmazonawsPersonalizeeventsAmazonpersonalizeeventsState {
            event_trackers,
            datasets,
            ..
        } = &mut store;
        let tracker = event_trackers
            .get_mut("tracker-1")
            .expect("the tracker just registered");
        ingestion::ingest_event_stream_records(
            tracker,
            datasets,
            &mut minted,
            batch,
            |submitted: &Submitted| ingestion::SubmittedEventStreamRecord {
                event_id: Some(submitted.0),
                properties: None,
            },
            |submitted, settled, properties| ingestion::StoredEvent {
                event_id: settled.event_id,
                used_in_model_training: settled.used_in_model_training,
                event_type: "click".to_string(),
                sent_at: ::aws_smithy_types::DateTime::from_secs(1_764_000_000),
                received_at: SystemTime::UNIX_EPOCH,
                session_id: "session-1".to_string(),
                user_id: Some("user-1".to_string()),
                item_id: Some(submitted.1.to_string()),
                event_value: None,
                properties,
                recommendation_id: None,
                impression: Vec::new(),
                metric_attribution: None,
            },
        )
        .expect("the batch ingests");
        store
    }

    /// RULE: the training data a solution version is fitted to holds, of the events a
    /// tracker ingested, only the FIRST under each event id — "Any subsequent events after
    /// the first with the same event ID are not used in model training" — while the stream
    /// itself keeps every record the ingestion plane stored, repeats included.
    ///
    /// The rows differ along how often an id repeats, where the repeat sits, whether the
    /// repeat mentions the same item or another one, and how many distinct ids the batch
    /// carries.
    #[test]
    fn model_training_uses_only_the_first_event_under_each_event_id() {
        let cases = [
            TrainingCase {
                label: "one id, sent once",
                batch: &[("e-1", "item-1")],
                expected_interactions: 1,
                expected_items: &[("item-1", 1.0)],
            },
            TrainingCase {
                label: "the same id twice, the same item",
                batch: &[("e-1", "item-1"), ("e-1", "item-1")],
                expected_interactions: 1,
                expected_items: &[("item-1", 1.0)],
            },
            TrainingCase {
                label: "the same id twice, a different item",
                batch: &[("e-1", "item-1"), ("e-1", "item-2")],
                expected_interactions: 1,
                expected_items: &[("item-1", 1.0)],
            },
            TrainingCase {
                label: "two distinct ids",
                batch: &[("e-1", "item-1"), ("e-2", "item-2")],
                expected_interactions: 2,
                expected_items: &[("item-1", 1.0), ("item-2", 1.0)],
            },
            TrainingCase {
                label: "a repeat between distinct ids, one item mentioned twice",
                batch: &[
                    ("e-1", "item-1"),
                    ("e-2", "item-1"),
                    ("e-1", "item-1"),
                    ("e-3", "item-2"),
                ],
                expected_interactions: 3,
                expected_items: &[("item-1", 2.0), ("item-2", 1.0)],
            },
        ];

        for case in cases {
            let label = case.label;
            let ingested = ingested_store(case.batch);
            // Every record the call carried is still in the stream: the exclusion is about
            // training, not about ingestion.
            let held = ingested.event_trackers["tracker-1"].events.len();
            assert_eq!(
                held,
                case.batch.len(),
                "case {label:?}: expected the stream to hold all {} ingested events, got \
                 {held}",
                case.batch.len()
            );

            let store = ComAmazonawsPersonalizeAmazonpersonalizeState::default();
            let trained = train(&store, GROUP, Some(&ingested));
            assert_eq!(
                trained.interactions, case.expected_interactions,
                "case {label:?}: expected {} interactions in the training data, got {}",
                case.expected_interactions, trained.interactions
            );
            let items: Vec<(String, f64)> = trained
                .items
                .iter()
                .map(|item| (item.item_id.clone(), item.base_score))
                .collect();
            let expected: Vec<(String, f64)> = case
                .expected_items
                .iter()
                .map(|(id, score)| ((*id).to_string(), *score))
                .collect();
            assert_eq!(
                items, expected,
                "case {label:?}: expected the catalog {expected:?}, got {items:?}"
            );
        }
    }
}
