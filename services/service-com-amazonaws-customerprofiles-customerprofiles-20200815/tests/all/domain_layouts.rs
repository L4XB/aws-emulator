// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the domain-layout surface of a domain: `CreateDomainLayout`, the
//! edit that changes one (`UpdateDomainLayout`) and the readers that serve what they
//! stored (`GetDomainLayout`, `ListDomainLayouts`).
//!
//! The rule under test: a domain layout is a resource of its domain, identified by the
//! (domain, `LayoutDefinitionName`) pair. A create persists the layout, the labels and the
//! `IsDefault` flag the request carried — as sent, for that layout alone — and answers
//! from the record it stored; the reader serves that same record and changes nothing; an
//! edit replaces the members it states, leaves the ones it omits, and advances the
//! layout's `LastUpdatedAt` while leaving the version it was created at alone. A name the
//! domain already holds is refused `BadRequestException` (400) with the stored layout
//! untouched, a domain that is not stored is `ResourceNotFoundException` (404), and a
//! layout the domain does not hold is `ResourceNotFoundException` (404) to a read and
//! `BadRequestException` (400) to an edit, with nothing written either way.
//!
//! Every case goes through the real router, so what is asserted is the wire behaviour a
//! client sees. The HTTP plumbing and the create helpers are this crate's one test
//! harness, in `tests/all/domain_profile_lifecycle.rs`.

use serde_json::{json, Value};

use service_com_amazonaws_customerprofiles_customerprofiles_20200815::state::LAYOUT_VERSION;

use crate::domain_profile_lifecycle::{error_code, error_message, Emulator};

/// The one `LayoutType` the model admits (`LayoutType`, one of: PROFILE_EXPLORER).
const LAYOUT_TYPE: &str = "PROFILE_EXPLORER";

/// `CreateDomainLayout` over the wire:
/// `POST /domains/{DomainName}/layouts/{LayoutDefinitionName}`.
async fn create(emulator: &Emulator, domain: &str, name: &str, body: Value) -> (u16, Value) {
    emulator
        .post(&format!("/domains/{domain}/layouts/{name}"), body)
        .await
}

/// `GetDomainLayout` over the wire:
/// `GET /domains/{DomainName}/layouts/{LayoutDefinitionName}`.
async fn get(emulator: &Emulator, domain: &str, name: &str) -> (u16, Value) {
    emulator
        .send("GET", &format!("/domains/{domain}/layouts/{name}"), None)
        .await
}

/// `UpdateDomainLayout` over the wire:
/// `PUT /domains/{DomainName}/layouts/{LayoutDefinitionName}`.
async fn update(emulator: &Emulator, domain: &str, name: &str, body: Value) -> (u16, Value) {
    emulator
        .send(
            "PUT",
            &format!("/domains/{domain}/layouts/{name}"),
            Some(body),
        )
        .await
}

/// `ListDomainLayouts` over the wire: `GET /domains/{DomainName}/layouts`, with the paging
/// parameters the model binds to the query string (`max-results`, `next-token`).
async fn list(
    emulator: &Emulator,
    domain: &str,
    max_results: Option<u32>,
    next_token: Option<&str>,
) -> (u16, Value) {
    let mut query = Vec::new();
    if let Some(max) = max_results {
        query.push(format!("max-results={max}"));
    }
    if let Some(token) = next_token {
        query.push(format!("next-token={token}"));
    }
    let path = if query.is_empty() {
        format!("/domains/{domain}/layouts")
    } else {
        format!("/domains/{domain}/layouts?{}", query.join("&"))
    };
    emulator.send("GET", &path, None).await
}

/// The `LayoutDefinitionName`s one listing reports, in the order it reported them.
fn listed_names(body: &Value) -> Vec<String> {
    body.get("Items")
        .and_then(Value::as_array)
        .map(|items| {
            items
                .iter()
                .map(|item| {
                    item.get("LayoutDefinitionName")
                        .and_then(Value::as_str)
                        .unwrap_or_default()
                        .to_string()
                })
                .collect()
        })
        .unwrap_or_default()
}

/// One layout document, as a caller authors it: `Layout` is caller-written content, so the
/// rows below differ in what it says rather than restating one recorded document.
fn layout_document(attributes: &[&str]) -> String {
    json!({
        "Attributes": attributes,
        "Sections": [{ "Name": "Profile", "Attributes": attributes }],
    })
    .to_string()
}

/// The member a read reports, as text.
fn member(body: &Value, name: &str) -> Option<String> {
    body.get(name)
        .and_then(Value::as_str)
        .map(ToString::to_string)
}

/// RULE: a create persists the layout, the labels and the flag the request carried, and
/// answers from the record it stored, so the reader reports the same layout at the same
/// version and reading it changes nothing.
#[tokio::test]
async fn a_created_domain_layout_reads_back_as_it_was_stored() {
    let emulator = Emulator::new();
    emulator.create_domain("layoutdom", 90).await;

    // The longest `LayoutDefinitionName` the model admits: its `@length(max: 64)`.
    let longest_name = "L".repeat(64);
    // The longest `Description` the model admits: its `@length(max: 1000)`.
    let longest_description = "d".repeat(1000);

    // The rows differ along what the rule generalises over: the shape of the layout's own
    // name, whether the request asks for the default layout, how long the description and
    // the layout document are, and whether the request carries tags.
    let rows: Vec<(&str, &str, Value)> = vec![
        (
            "the members a create requires, and no default",
            "ProfileExplorer",
            json!({
                "Description": "The explorer layout",
                "DisplayName": "Profile explorer",
                "LayoutType": LAYOUT_TYPE,
                "Layout": layout_document(&["_email"]),
            }),
        ),
        (
            "a hyphenated name asking to be the default, with tags",
            "support-layout",
            json!({
                "Description": "What support sees",
                "DisplayName": "Support view",
                "IsDefault": true,
                "LayoutType": LAYOUT_TYPE,
                "Layout": layout_document(&["_email", "_phone", "FirstName"]),
                "Tags": { "team": "support", "cost-center": "42" },
            }),
        ),
        (
            "an underscored name stating the flag as false",
            "sales_layout_2",
            json!({
                "Description": "What sales sees",
                "DisplayName": "Sales view",
                "IsDefault": false,
                "LayoutType": LAYOUT_TYPE,
                "Layout": layout_document(&["AccountNumber"]),
                "Tags": { "team": "sales" },
            }),
        ),
        (
            "the longest name and description the model admits",
            &longest_name,
            json!({
                "Description": longest_description,
                "DisplayName": "Long",
                "IsDefault": true,
                "LayoutType": LAYOUT_TYPE,
                "Layout": layout_document(&["_fullName"]),
            }),
        ),
    ];

    for (case, name, request) in &rows {
        let (status, created) = create(&emulator, "layoutdom", name, request.clone()).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected CreateDomainLayout 200, got {status} {created:?}"
        );

        // The create answers from the record it stored: the name it was addressed by, the
        // members the request carried, and the flag exactly as sent (false for a request
        // that states none — the member's modelled default).
        let expected_default = request
            .get("IsDefault")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        for (field, expected) in [
            ("LayoutDefinitionName", json!(name)),
            ("Description", request.get("Description").cloned().unwrap()),
            ("DisplayName", request.get("DisplayName").cloned().unwrap()),
            ("LayoutType", json!(LAYOUT_TYPE)),
            ("Layout", request.get("Layout").cloned().unwrap()),
            ("IsDefault", json!(expected_default)),
        ] {
            assert_eq!(
                created.get(field),
                Some(&expected),
                "case {case:?}: expected the create to report {field} = {expected:?}, got {:?}",
                created.get(field)
            );
        }
        // `Tags` is reported either way: the map the request carried, or an empty map for
        // a create that carried none.
        let expected_tags = request.get("Tags").cloned().unwrap_or_else(|| json!({}));
        assert_eq!(
            created.get("Tags"),
            Some(&expected_tags),
            "case {case:?}: expected Tags {expected_tags:?}, got {:?}",
            created.get("Tags")
        );
        assert!(
            created
                .get("CreatedAt")
                .is_some_and(|instant| instant.is_number()),
            "case {case:?}: expected a CreatedAt timestamp, got {:?}",
            created.get("CreatedAt")
        );
        let version = member(&created, "Version")
            .unwrap_or_else(|| panic!("case {case:?}: no Version in {created:?}"));
        // Every created layout reports the version a create mints.
        assert_eq!(
            version, LAYOUT_VERSION,
            "case {case:?}: expected a created layout to report the created version, got \
             {version:?}"
        );

        // The reader serves that same record.
        let (status, read) = get(&emulator, "layoutdom", name).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected GetDomainLayout 200, got {status} {read:?}"
        );
        for field in [
            "LayoutDefinitionName",
            "Description",
            "DisplayName",
            "IsDefault",
            "LayoutType",
            "Layout",
            "Version",
            "Tags",
            "CreatedAt",
        ] {
            assert_eq!(
                read.get(field),
                created.get(field),
                "case {case:?}: expected the reader's {field} to be the create's ({:?}), got {:?}",
                created.get(field),
                read.get(field)
            );
        }
        // A layout no edit has landed on was last changed when it was created.
        assert_eq!(
            read.get("LastUpdatedAt"),
            read.get("CreatedAt"),
            "case {case:?}: expected LastUpdatedAt to be CreatedAt for an unedited layout, \
             got {:?}",
            read.get("LastUpdatedAt")
        );
        assert_eq!(
            member(&read, "Version"),
            Some(version),
            "case {case:?}: expected the reader to report the created version, got {:?}",
            member(&read, "Version")
        );

        // A read reports, so a second one answers exactly the same.
        let (status, again) = get(&emulator, "layoutdom", name).await;
        assert_eq!(
            (status, &again),
            (200, &read),
            "case {case:?}: a read must not change what a later caller sees"
        );
    }
}

/// RULE: `IsDefault` is a property of the layout it was sent for, so every layout of a
/// domain keeps the flag its own write carried whatever any other layout of that domain
/// was written with.
#[tokio::test]
async fn the_default_flag_is_kept_per_layout_as_sent() {
    let emulator = Emulator::new();
    emulator.create_domain("flagdom", 90).await;
    emulator.create_domain("otherdom", 90).await;

    // Written in this order, mixing the flag both ways and asking for the default more
    // than once: the rule is per-layout, so a later default does not demote an earlier one.
    let written = [
        ("first_default", true),
        ("not_default", false),
        ("second_default", true),
        ("another_plain", false),
    ];

    for (index, (name, is_default)) in written.iter().enumerate() {
        let (name, is_default) = (*name, *is_default);
        let (status, created) = create(
            &emulator,
            "flagdom",
            name,
            json!({
                "Description": format!("Layout {name}"),
                "DisplayName": "Mixed flags",
                "IsDefault": is_default,
                "LayoutType": LAYOUT_TYPE,
                "Layout": layout_document(&["_email"]),
            }),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {name:?}: expected CreateDomainLayout 200, got {status} {created:?}"
        );
        assert_eq!(
            created.get("IsDefault"),
            Some(&json!(is_default)),
            "case {name:?}: expected the create to report IsDefault = {is_default}, got {:?}",
            created.get("IsDefault")
        );

        // Every layout written so far still reports the flag its own create carried.
        for (held, held_default) in written.iter().take(index + 1) {
            let (status, read) = get(&emulator, "flagdom", held).await;
            assert_eq!(
                (status, read.get("IsDefault")),
                (200, Some(&json!(held_default))),
                "case {name:?}: expected {held:?} to keep IsDefault = {held_default}, got \
                 {status} {read:?}"
            );
        }
    }

    // The identity is the PAIR, so a layout of the same name in another domain is a
    // different layout and keeps its own flag.
    let (status, created) = create(
        &emulator,
        "otherdom",
        "first_default",
        json!({
            "Description": "Elsewhere",
            "DisplayName": "Elsewhere",
            "IsDefault": false,
            "LayoutType": LAYOUT_TYPE,
            "Layout": layout_document(&["_phone"]),
        }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case \"another domain's layout\": expected 200, got {status} {created:?}"
    );
    let (status, read) = get(&emulator, "flagdom", "first_default").await;
    assert_eq!(
        (status, read.get("IsDefault")),
        (200, Some(&json!(true))),
        "case \"another domain's layout\": expected the first domain's layout to keep its own \
         flag, got {status} {read:?}"
    );

    // The listing reports the same flag per layout as the reader does, so a caller that
    // asks the domain for its layouts sees each one's own flag.
    let (status, listed) = list(&emulator, "flagdom", None, None).await;
    assert_eq!(
        status, 200,
        "case \"the listing\": expected ListDomainLayouts 200, got {status} {listed:?}"
    );
    for (name, is_default) in written {
        let item = listed
            .get("Items")
            .and_then(Value::as_array)
            .and_then(|items| {
                items.iter().find(|item| {
                    item.get("LayoutDefinitionName").and_then(Value::as_str) == Some(name)
                })
            })
            .cloned()
            .unwrap_or(Value::Null);
        assert_eq!(
            item.get("IsDefault"),
            Some(&json!(is_default)),
            "case {name:?}: expected the listing to report IsDefault = {is_default}, got {:?}",
            item.get("IsDefault")
        );
    }
}

/// RULE: a listing reports every layout of the domain it addressed, each from the same
/// record the reader serves, in `LayoutDefinitionName` order, and `MaxResults` with the
/// `NextToken` of the previous page walks that order exactly once.
#[tokio::test]
async fn a_listing_reports_the_layouts_of_its_domain_in_name_order() {
    let emulator = Emulator::new();
    emulator.create_domain("listdom", 90).await;
    emulator.create_domain("otherdom", 90).await;
    emulator.create_domain("empty", 90).await;

    // Created out of order, so what is asserted is the ORDER the listing imposes.
    let created_order = ["zulu", "alpha", "Mike", "bravo"];
    for name in created_order {
        let (status, body) = create(
            &emulator,
            "listdom",
            name,
            json!({
                "Description": format!("Layout {name}"),
                "DisplayName": "Listed",
                "LayoutType": LAYOUT_TYPE,
                "Layout": layout_document(&["_email"]),
                "Tags": { "layout": name },
            }),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {name:?}: expected CreateDomainLayout 200, got {status} {body:?}"
        );
    }
    // The identity is the PAIR, so another domain's layout of the same name belongs to no
    // listing but its own.
    let (status, body) = create(
        &emulator,
        "otherdom",
        "alpha",
        json!({
            "Description": "Elsewhere",
            "DisplayName": "Elsewhere",
            "LayoutType": LAYOUT_TYPE,
            "Layout": layout_document(&["_phone"]),
        }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case \"another domain's layout\": expected 200, got {status} {body:?}"
    );

    let mut expected: Vec<String> = created_order.iter().map(|name| name.to_string()).collect();
    expected.sort();

    let (status, listed) = list(&emulator, "listdom", None, None).await;
    assert_eq!(
        status, 200,
        "case \"one page\": expected ListDomainLayouts 200, got {status} {listed:?}"
    );
    assert_eq!(
        listed_names(&listed),
        expected,
        "case \"one page\": expected the domain's layouts in name order, got {:?}",
        listed_names(&listed)
    );
    assert_eq!(
        listed.get("NextToken"),
        None,
        "case \"one page\": expected no NextToken on the last page, got {:?}",
        listed.get("NextToken")
    );

    // Each item is the same record the reader serves, less the layout document itself:
    // `LayoutItem` declares no `Layout` member.
    for name in &expected {
        let (_, read) = get(&emulator, "listdom", name).await;
        let item = listed
            .get("Items")
            .and_then(Value::as_array)
            .and_then(|items| {
                items.iter().find(|item| {
                    item.get("LayoutDefinitionName").and_then(Value::as_str) == Some(name.as_str())
                })
            })
            .cloned()
            .unwrap_or(Value::Null);
        for field in [
            "LayoutDefinitionName",
            "Description",
            "DisplayName",
            "IsDefault",
            "LayoutType",
            "Tags",
            "CreatedAt",
            "LastUpdatedAt",
        ] {
            assert_eq!(
                item.get(field),
                read.get(field),
                "case {name:?}: expected the listing's {field} to be the reader's ({:?}), got {:?}",
                read.get(field),
                item.get(field)
            );
        }
    }

    // Paging walks that same order exactly once, whatever the page size.
    for page_size in [1_u32, 2, 3, expected.len() as u32, 100] {
        let mut walked: Vec<String> = Vec::new();
        let mut token: Option<String> = None;
        loop {
            let (status, page) = list(&emulator, "listdom", Some(page_size), token.as_deref()).await;
            assert_eq!(
                status, 200,
                "case {page_size:?}: expected ListDomainLayouts 200, got {status} {page:?}"
            );
            let names = listed_names(&page);
            assert!(
                names.len() <= page_size as usize,
                "case {page_size:?}: expected at most {page_size} items, got {names:?}"
            );
            walked.extend(names);
            match page.get("NextToken").and_then(Value::as_str) {
                Some(next) => token = Some(next.to_string()),
                None => break,
            }
        }
        assert_eq!(
            walked, expected,
            "case {page_size:?}: expected paging to walk the name order exactly once, got \
             {walked:?}"
        );
    }

    // A listing reports, so a second one answers exactly the same.
    let (status, again) = list(&emulator, "listdom", None, None).await;
    assert_eq!(
        (status, &again),
        (200, &listed),
        "case \"a repeated listing\": a read must not change what a later caller sees"
    );

    // The other domain reports only its own layout, and a domain holding none lists none
    // rather than being refused.
    let (status, elsewhere) = list(&emulator, "otherdom", None, None).await;
    assert_eq!(
        (status, listed_names(&elsewhere)),
        (200, vec!["alpha".to_string()]),
        "case \"another domain\": expected only that domain's own layout, got {elsewhere:?}"
    );
    let (status, none) = list(&emulator, "empty", None, None).await;
    assert_eq!(
        (status, listed_names(&none)),
        (200, Vec::<String>::new()),
        "case \"a domain holding no layout\": expected an empty listing, got {none:?}"
    );
}

/// RULE: an edit replaces every member it states, leaves every member it omits, and
/// advances the layout's version and the instant it reports as last edited; the reader
/// serves exactly the record the edit left behind.
#[tokio::test]
async fn an_edit_replaces_what_it_states_and_leaves_the_rest() {
    let emulator = Emulator::new();
    emulator.create_domain("editdom", 90).await;

    let created_request = json!({
        "Description": "As created",
        "DisplayName": "Created name",
        "IsDefault": true,
        "LayoutType": LAYOUT_TYPE,
        "Layout": layout_document(&["_email"]),
        "Tags": { "team": "crm" },
    });

    // The rows differ along which members the edit states: one member at a time, several
    // at once, the flag alone, and an edit that states no editable member at all.
    let rows: Vec<(&str, Value)> = vec![
        ("the description alone", json!({ "Description": "Edited", "IsDefault": true })),
        (
            "the display name alone",
            json!({ "DisplayName": "Edited name", "IsDefault": true }),
        ),
        (
            "the layout document alone",
            json!({ "Layout": layout_document(&["_phone", "LastName"]), "IsDefault": true }),
        ),
        (
            "every editable member at once",
            json!({
                "Description": "Edited again",
                "DisplayName": "Edited again",
                "IsDefault": false,
                "LayoutType": LAYOUT_TYPE,
                "Layout": layout_document(&["AccountNumber"]),
            }),
        ),
        ("the flag alone, turning the default off", json!({ "IsDefault": false })),
        ("no editable member at all", json!({ "IsDefault": true })),
    ];

    for (index, (case, request)) in rows.iter().enumerate() {
        // Each row edits its own layout, so what is asserted is the edit's own effect.
        let name = format!("layout_{index}");
        let (status, created) = create(&emulator, "editdom", &name, created_request.clone()).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected CreateDomainLayout 200, got {status} {created:?}"
        );

        let (status, edited) = update(&emulator, "editdom", &name, request.clone()).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected UpdateDomainLayout 200, got {status} {edited:?}"
        );

        // A member the edit states is what the layout now reports; one it omits still
        // reports what the create stored.
        for field in ["Description", "DisplayName", "LayoutType", "Layout"] {
            let expected = request
                .get(field)
                .or_else(|| created_request.get(field))
                .cloned()
                .unwrap();
            assert_eq!(
                edited.get(field),
                Some(&expected),
                "case {case:?}: expected {field} = {expected:?} after the edit, got {:?}",
                edited.get(field)
            );
        }
        let expected_default = request
            .get("IsDefault")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        assert_eq!(
            edited.get("IsDefault"),
            Some(&json!(expected_default)),
            "case {case:?}: expected IsDefault = {expected_default} after the edit, got {:?}",
            edited.get("IsDefault")
        );
        // The create's own members an edit cannot touch are untouched: the name it is
        // addressed by, the instant it was created, the tags it was created with and the
        // version it was created at.
        for field in ["LayoutDefinitionName", "CreatedAt", "Tags", "Version"] {
            assert_eq!(
                edited.get(field),
                created.get(field),
                "case {case:?}: expected the edit to leave {field} as created ({:?}), got {:?}",
                created.get(field),
                edited.get(field)
            );
        }

        // The edit landed, so the layout reports an edit instant past the instant it was
        // created at — the version is the one it was created at, whatever edits land.
        let created_at = created.get("CreatedAt").and_then(Value::as_i64);
        let last_updated_at = edited.get("LastUpdatedAt").and_then(Value::as_i64);
        assert!(
            last_updated_at > created_at,
            "case {case:?}: expected LastUpdatedAt ({last_updated_at:?}) past CreatedAt \
             ({created_at:?})"
        );

        // The reader serves exactly the record the edit left behind.
        let (status, read) = get(&emulator, "editdom", &name).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected GetDomainLayout 200, got {status} {read:?}"
        );
        for field in [
            "LayoutDefinitionName",
            "Description",
            "DisplayName",
            "IsDefault",
            "LayoutType",
            "Layout",
            "Version",
            "Tags",
            "CreatedAt",
            "LastUpdatedAt",
        ] {
            assert_eq!(
                read.get(field),
                edited.get(field),
                "case {case:?}: expected the reader's {field} to be the edit's ({:?}), got {:?}",
                edited.get(field),
                read.get(field)
            );
        }
    }
}

/// RULE: the (domain, name) pair identifies one layout, so a create of a name the domain
/// already holds is refused `BadRequestException` (400) and leaves the stored layout
/// exactly as it was.
#[tokio::test]
async fn a_layout_name_identifies_one_layout_in_its_domain() {
    let emulator = Emulator::new();
    emulator.create_domain("conflictdom", 90).await;

    let rows: Vec<(&str, &str, Value, Value)> = vec![
        (
            "a loser carrying another layout document",
            "Shared_Name",
            json!({
                "Description": "The winner",
                "DisplayName": "Winner",
                "IsDefault": true,
                "LayoutType": LAYOUT_TYPE,
                "Layout": layout_document(&["_email"]),
                "Tags": { "team": "crm" },
            }),
            json!({
                "Description": "The loser",
                "DisplayName": "Loser",
                "IsDefault": false,
                "LayoutType": LAYOUT_TYPE,
                "Layout": layout_document(&["_phone"]),
            }),
        ),
        (
            "a loser carrying the same layout document",
            "Another-Shared",
            json!({
                "Description": "The winner",
                "DisplayName": "Winner",
                "LayoutType": LAYOUT_TYPE,
                "Layout": layout_document(&["AccountNumber"]),
            }),
            json!({
                "Description": "The winner",
                "DisplayName": "Winner",
                "LayoutType": LAYOUT_TYPE,
                "Layout": layout_document(&["AccountNumber"]),
                "Tags": { "team": "analytics" },
            }),
        ),
    ];

    for (case, name, winner, loser) in &rows {
        let (status, created) = create(&emulator, "conflictdom", name, winner.clone()).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected the first create to win, got {status} {created:?}"
        );

        let (status, refused) = create(&emulator, "conflictdom", name, loser.clone()).await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected HTTP 400 for a name the domain holds, got {status} \
             {refused:?}"
        );
        assert_eq!(
            error_code(&refused),
            "BadRequestException",
            "case {case:?}: expected BadRequestException, got {refused:?}"
        );

        // The refused create changed nothing: the read still reports the winner.
        let (status, read) = get(&emulator, "conflictdom", name).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected the winner still readable, got {status} {read:?}"
        );
        for field in [
            "Description",
            "DisplayName",
            "IsDefault",
            "Layout",
            "Version",
        ] {
            assert_eq!(
                read.get(field),
                created.get(field),
                "case {case:?}: the refused create must leave {field} as the winner stored it \
                 ({:?}), got {:?}",
                created.get(field),
                read.get(field)
            );
        }
    }
}

/// RULE: a reference to a domain that is not stored is `ResourceNotFoundException` (404),
/// a READ of a layout the domain does not hold is `ResourceNotFoundException` (404) and an
/// EDIT of one is `BadRequestException` (400); every refused call writes nothing, so an
/// edit never creates the layout it could not find.
#[tokio::test]
async fn an_absent_domain_or_layout_is_refused() {
    let emulator = Emulator::new();
    emulator.create_domain("here", 90).await;

    let create_request = json!({
        "Description": "Anything",
        "DisplayName": "Anything",
        "LayoutType": LAYOUT_TYPE,
        "Layout": layout_document(&["_email"]),
    });
    let update_request = json!({ "Description": "Anything", "IsDefault": true });

    for (case, domain) in [
        ("a domain that was never created", "nowhere"),
        ("a domain whose name differs in case", "Here"),
    ] {
        for (operation, (status, refused)) in [
            (
                "CreateDomainLayout",
                create(&emulator, domain, "Any_Name", create_request.clone()).await,
            ),
            ("GetDomainLayout", get(&emulator, domain, "Any_Name").await),
            (
                "ListDomainLayouts",
                list(&emulator, domain, None, None).await,
            ),
            (
                "UpdateDomainLayout",
                update(&emulator, domain, "Any_Name", update_request.clone()).await,
            ),
        ] {
            assert_eq!(
                status, 404,
                "case {case:?}: expected {operation} 404, got {status} {refused:?}"
            );
            assert_eq!(
                error_code(&refused),
                "ResourceNotFoundException",
                "case {case:?}: expected ResourceNotFoundException from {operation}, got \
                 {refused:?}"
            );
            let expected = format!("Domain {domain} is not found");
            assert_eq!(
                error_message(&refused),
                expected,
                "case {case:?}: expected {expected:?} from {operation}, got {:?}",
                error_message(&refused)
            );
        }
    }

    // The domain exists, the layout does not: the read reports an absent resource and the
    // edit refuses the request, and neither leaves the domain holding such a layout.
    let (status, created) = create(&emulator, "here", "Stored", create_request.clone()).await;
    assert_eq!(
        status, 200,
        "case \"the stored layout\": expected 200, got {status} {created:?}"
    );
    for (case, name) in [
        ("a layout that was never created", "Absent"),
        ("a layout whose name differs in case", "stored"),
    ] {
        let (status, refused) = get(&emulator, "here", name).await;
        assert_eq!(
            status, 404,
            "case {case:?}: expected GetDomainLayout 404, got {status} {refused:?}"
        );
        assert_eq!(
            error_code(&refused),
            "ResourceNotFoundException",
            "case {case:?}: expected ResourceNotFoundException from GetDomainLayout, got \
             {refused:?}"
        );
        let expected = format!("DomainLayout {name} is not found");
        assert_eq!(
            error_message(&refused),
            expected,
            "case {case:?}: expected {expected:?} from GetDomainLayout, got {:?}",
            error_message(&refused)
        );

        let (status, refused) = update(&emulator, "here", name, update_request.clone()).await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected UpdateDomainLayout 400, got {status} {refused:?}"
        );
        assert_eq!(
            error_code(&refused),
            "BadRequestException",
            "case {case:?}: expected BadRequestException from UpdateDomainLayout, got {refused:?}"
        );
        let expected = format!("Layout with name {name} doesn't exist");
        assert_eq!(
            error_message(&refused),
            expected,
            "case {case:?}: expected {expected:?} from UpdateDomainLayout, got {:?}",
            error_message(&refused)
        );

        // The refused edit created nothing.
        let (status, read) = get(&emulator, "here", name).await;
        assert_eq!(
            status, 404,
            "case {case:?}: expected the refused edit to persist nothing, got {status} {read:?}"
        );
    }

    // The layout that IS stored is untouched by any of it.
    let (status, read) = get(&emulator, "here", "Stored").await;
    assert_eq!(
        status, 200,
        "case \"the stored layout\": expected it still readable, got {status} {read:?}"
    );
    assert_eq!(
        read.get("Layout"),
        create_request.get("Layout"),
        "case \"the stored layout\": expected its layout document untouched, got {:?}",
        read.get("Layout")
    );
}

/// RULE: a tag key outside the bounds `TagKey` declares is refused `BadRequestException`
/// (400) and nothing is persisted — the key is the one half of a tag map the request
/// boundary does not validate.
#[tokio::test]
async fn a_tag_key_outside_the_declared_bounds_is_refused() {
    let emulator = Emulator::new();
    emulator.create_domain("tagdom", 90).await;

    // The rows are the three ways the key shape's own constraints are broken: the
    // reserved prefix its pattern's lookahead excludes, a character the pattern admits
    // nowhere, and a key past its declared maximum length.
    let rows: Vec<(&str, &str, String)> = vec![
        ("the reserved prefix", "Reserved", "aws:owner".to_string()),
        (
            "a character the pattern admits nowhere",
            "Spaced",
            "team name".to_string(),
        ),
        (
            "past the declared maximum length",
            "TooLong",
            "k".repeat(129),
        ),
    ];

    for (case, name, key) in &rows {
        let (status, refused) = create(
            &emulator,
            "tagdom",
            name,
            json!({
                "Description": "Tagged",
                "DisplayName": "Tagged",
                "LayoutType": LAYOUT_TYPE,
                "Layout": layout_document(&["_email"]),
                "Tags": { key.as_str(): "crm" },
            }),
        )
        .await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected HTTP 400, got {status} {refused:?}"
        );
        assert_eq!(
            error_code(&refused),
            "BadRequestException",
            "case {case:?}: expected BadRequestException, got {refused:?}"
        );

        // Nothing was persisted, so the reader holds no such layout.
        let (status, read) = get(&emulator, "tagdom", name).await;
        assert_eq!(
            status, 404,
            "case {case:?}: expected the refused create to persist nothing, got {status} {read:?}"
        );
    }
}
