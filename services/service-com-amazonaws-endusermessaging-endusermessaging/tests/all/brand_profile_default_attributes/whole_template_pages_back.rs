// SPDX-License-Identifier: CC0-1.0

//! That the attribute list pages back the WHOLE default attribute template a create
//! seeded — not a part of it — and that every slot of that template is reachable by
//! its own name.
//!
//! A child suite of `brand_profile_default_attributes`. Its parent's assertions walk
//! the crate's own table, so they hold for a template of any size at all; the rows
//! here are the service's default attributes, written out in
//! `super::service_template::SERVICE_DEFAULT_TEMPLATE` independently of that table, so
//! a list that reports only part of the template fails here. Declared by its parent,
//! because this crate's one test target declares the suites directly under
//! `tests/all/`.
//!
//! The rules under test, each over a SET of inputs rather than one recorded request:
//!
//! * the attributes a created brand profile holds are exactly the service's default
//!   attribute template — every slot, with its own `attributeName`, `attributeType`
//!   and `category`, and nothing besides — and `attributesCreated` is how many that
//!   is;
//! * the list reports that whole set in `attributeName` order, once per slot, for
//!   every page size a caller walks it with and for the unpaged call;
//! * every slot of the template is addressable by its own name the moment the profile
//!   exists: the single-attribute read serves it, and a write to it is stored under
//!   that name.

use std::collections::BTreeSet;

use serde_json::json;

use super::service_template::SERVICE_DEFAULT_TEMPLATE;
use super::{attribute_name, Emulator};

/// The value a write stores on a slot, so the read that follows reports something no
/// seed could have put there.
const WRITTEN_VALUE: &str = "stored by the whole-template suite";

/// The names of the service's default attribute template, in `attributeName` order.
fn template_names() -> Vec<String> {
    let mut names: Vec<String> = SERVICE_DEFAULT_TEMPLATE
        .iter()
        .map(|(name, _, _)| (*name).to_string())
        .collect();
    names.sort();
    names
}

/// The page sizes one list walk is driven with: one entry at a time, a size that
/// splits the template unevenly, each size either side of the template's own size, and
/// `maxResults`' modelled maximum — every class of page a caller can ask for against a
/// template of this size. The maximum is the `MaxResults` range the model states for
/// this operation's own member (`smithy_query(query="operation",
/// operation="ListBrandProfileAttributes")`: range 1..100).
fn page_sizes(template_size: usize) -> Vec<usize> {
    let mut sizes = vec![1, 2, 3, template_size.saturating_sub(1).max(1)];
    sizes.extend([template_size, template_size + 1, 100]);
    sizes.sort_unstable();
    sizes.dedup();
    sizes
}

#[tokio::test]
async fn the_list_pages_back_the_whole_service_default_template() {
    let em = Emulator::new();
    let created = em.create_named("whole-template").await;
    let id = created.string("brandProfileId");
    let expected = template_names();

    // The unpaged call and every page size: the walk is the same whole set however it
    // was asked for.
    let mut walks: Vec<(String, Vec<serde_json::Value>)> = Vec::new();
    walks.push((
        "unpaged".to_string(),
        em.all_attributes("unpaged", &id, None).await,
    ));
    for size in page_sizes(expected.len()) {
        let case = format!("maxResults={size}");
        let listed = em.all_attributes(&case, &id, Some(size)).await;
        walks.push((case, listed));
    }

    for (case, listed) in &walks {
        let names: Vec<String> = listed
            .iter()
            .map(|item| attribute_name(case, item))
            .collect();
        assert_eq!(
            names, expected,
            "case {case}: the list reports the service's whole default template, once per \
             slot and in attributeName order, got {names:?}"
        );
        assert_eq!(
            created.number("attributesCreated"),
            SERVICE_DEFAULT_TEMPLATE.len() as f64,
            "case {case}: attributesCreated counts the service's whole default template, \
             got {:?} for {names:?}",
            created.body
        );
        assert_eq!(
            created.number("attributesCreated"),
            listed.len() as f64,
            "case {case}: attributesCreated counts the attributes the list pages back, \
             got {:?} for {names:?}",
            created.body
        );

        // Each slot carries the type and the category the service gives it.
        for (name, expected_type, expected_category) in SERVICE_DEFAULT_TEMPLATE {
            let row = format!("{case} attributeName={name:?}");
            let summary = listed
                .iter()
                .find(|item| item["attributeName"] == json!(name))
                .unwrap_or_else(|| panic!("case {row}: the list reports no such slot"));
            assert_eq!(
                summary["attributeType"],
                json!(expected_type),
                "case {row}: expected attributeType {expected_type:?}, got {summary:?}"
            );
            assert_eq!(
                summary["category"],
                json!(expected_category),
                "case {row}: expected category {expected_category:?}, got {summary:?}"
            );
        }
    }
}

#[tokio::test]
async fn every_slot_of_the_service_default_template_is_reachable_by_its_own_name() {
    let em = Emulator::new();
    let created = em.create_named("template-slots-by-name").await;
    let id = created.string("brandProfileId");

    let listed = em.all_attributes("by name", &id, None).await;
    let paged: BTreeSet<String> = listed
        .iter()
        .map(|item| attribute_name("by name", item))
        .collect();

    for (name, expected_type, expected_category) in SERVICE_DEFAULT_TEMPLATE {
        let case = format!("attributeName={name:?}");
        assert!(
            paged.contains(*name),
            "case {case}: the list must page the slot back, got {paged:?}"
        );

        let read = em.get_attribute(&id, name).await;
        assert_eq!(
            read.status, 200,
            "case {case}: a default slot is readable by its own name, got {} / {:?}",
            read.status, read.body
        );
        assert_eq!(
            read.member("attributeType"),
            &json!(expected_type),
            "case {case}: expected attributeType {expected_type:?}, got {:?}",
            read.body
        );
        assert_eq!(
            read.member("category"),
            &json!(expected_category),
            "case {case}: expected category {expected_category:?}, got {:?}",
            read.body
        );

        // Addressable for a WRITE too, under that same name: what the update stored is
        // what a later read reports.
        let updated = em
            .update_attribute(&id, name, json!({ "attributeValue": WRITTEN_VALUE }))
            .await;
        assert_eq!(
            updated.status, 200,
            "case {case}: a default slot is writable by its own name, got {} / {:?}",
            updated.status, updated.body
        );
        let reread = em.get_attribute(&id, name).await;
        assert_eq!(
            reread.string("attributeValue"),
            WRITTEN_VALUE,
            "case {case}: the slot reports the value the update stored, got {:?}",
            reread.body
        );
        assert_eq!(
            reread.member("attributeType"),
            &json!(expected_type),
            "case {case}: a write never changes the slot's type, got {:?}",
            reread.body
        );
    }

    // The writes above changed values, never which slots the profile holds.
    let after: BTreeSet<String> = em
        .all_attributes("after the writes", &id, None)
        .await
        .iter()
        .map(|item| attribute_name("after the writes", item))
        .collect();
    assert_eq!(
        after, paged,
        "writing a slot's value never changes which slots the profile holds, got {after:?}"
    );
}
