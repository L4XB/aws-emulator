// SPDX-License-Identifier: CC0-1.0

//! The key a page cursor carries is read back WHOLE, by every listing of this service.
//!
//! The rule under test: **a page cursor authenticates one payload layout — the digest of
//! the scope of the listing that issued it, one field separator, then the key the page ran
//! to — and every listing of this service's census (`state::PAGINATED_LISTINGS`) pages over
//! identifiers its own sequences are keyed by, written in identifier characters and never
//! carrying that separator; so a cursor a listing issued reads back as exactly the key its
//! page ended on, whichever listing issued it, and a payload whose key DOES carry the
//! separator is one no listing of this service minted and is refused rather than split into
//! a shorter key that would serve a page.**
//!
//! Why it is stated over the census rather than over a list of listings: a payload layout
//! is unambiguous only while every sequence that mints a cursor runs to a key the layout
//! can hold, so the set of listings the claim covers has to be the set that mints cursors.
//! The table below is therefore driven from `state::PAGINATED_LISTINGS` and compared with
//! it, and a listing added there — whose key kind nobody re-checked — fails here rather
//! than passing unnoticed.
//!
//! The rows differ along what the rule generalises over: the listing (every one of the
//! census, so every KIND of key this service pages over — a `ConnectionId`, an
//! `environmentId` of the Region's published catalog, an attach-point identifier in both of
//! its forms, and a `SearchIdentifier`), the page size the walk is windowed by, and, for the
//! refusal rows, where in the key the separator sits (alone, ahead of a key a page really
//! ran to, behind it, and between two of them) beside the same key without it.
//!
//! Every call goes through a router with Interconnect mounted beside the service that owns
//! the account's Direct Connect gateways on one engine, exactly as the production router
//! mounts them, so each assertion exercises the real wire path.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use serde_json::{json, Map, Value};

use service_com_amazonaws_interconnect_interconnect::state::partner_availability::{
    search_cursor_scope,
};
use service_com_amazonaws_interconnect_interconnect::state::{
    attach_point_cursor_scope, connection_cursor_scope, cursor_not_issued_message, decode_cursor,
    encode_cursor, environment_cursor_scope, service_state, PageTokenKey, CURSOR_FIELD_SEPARATOR,
};

use crate::emulator::{
    code, create_with_tags, creatable_environments, message, placements, text, Emulator,
    DEFAULT_SIGNING_REGION,
};
use crate::paginated_listing_census::census_operations;

/// The error this service models for a fault in the request's own input (HTTP 400), which
/// is the one class every listing refuses a cursor it did not issue with.
const VALIDATION_CODE: &str = "InterconnectValidationException";

/// The page sizes each walk is windowed by: one record per page, which cuts a cursor at
/// every position of the sequence, and two, which cuts them at every other one — so the key
/// a cursor is read back as is asserted over more than one page boundary per listing.
const PAGE_SIZES: [i64; 2] = [1, 2];

/// How many connections the fixture creates, which is more than one page at either size.
const CONNECTIONS_CREATED: usize = 3;

/// The gateways the account holds while these rows run: an attach point IS a Direct Connect
/// gateway, and two of them make that listing pageable. The names and `amazonSideAsn`s
/// differ so no assertion is keyed to one form of gateway.
const GATEWAY_ROWS: [(&str, Option<i64>); 2] = [
    ("ic-page-key-default-asn", None),
    ("ic page key spaced name", Some(64_515)),
];

/// The localities the fixture's searches are started at, one per search, so the search
/// listing has a sequence to page and no assertion is keyed to one address.
const SEARCH_LOCALITIES: [&str; 3] = ["Ashburn", "Columbus", "Portland"];

/// One paginated listing under test: the request that makes it, the member its page arrives
/// in, the member of an item that is its page key, and the scope its cursors are minted
/// under.
struct Listing {
    /// The operation the request names, which is also what its refusal wording names.
    operation: &'static str,
    /// The output member the page's items arrive in.
    items_member: &'static str,
    /// The member of an item that is its page key, which is what a cursor carries.
    key_member: &'static str,
    /// The request this listing is made with, before `nextToken` and `maxResults`.
    body: Value,
    /// The scope this listing mints its cursors under.
    scope: String,
}

/// Whether `key` is written in identifier characters — the property the payload layout
/// rests on, since a unit separator is not one of them.
///
/// The keys this service's listings run to are a `ConnectionId`
/// (`smithy_query(query="shape",shape="ConnectionId")` -> pattern
/// `^(mcc|lmcc)-[a-z0-9]{8}$`), an `environmentId` of the Region's own published catalog,
/// an attach-point identifier — a Direct Connect gateway identifier, or the ARN form
/// `AttachPoint$arn` names (`AmazonResourceName`, whose pattern spells the colons and the
/// slash of an ARN) — and a `SearchIdentifier`
/// (`smithy_query(query="shape",shape="PartnerAvailabilitySearchSummary")` -> pattern
/// `^[0-9a-fA-F]{8}-…-[0-9a-fA-F]{12}$`). These are the characters all of them are spelled
/// in, and none of them is a control character.
fn is_identifier_text(key: &str) -> bool {
    !key.is_empty()
        && key
            .chars()
            .all(|character| character.is_ascii_alphanumeric() || "-_.:/".contains(character))
}

/// One page of `listing`, optionally resuming from `token` and windowed by `max_results`.
async fn page(
    emulator: &Emulator,
    listing: &Listing,
    token: Option<&str>,
    max_results: Option<i64>,
) -> (u16, Value) {
    let mut request: Map<String, Value> = listing.body.as_object().cloned().unwrap_or_default();
    if let Some(token) = token {
        request.insert("nextToken".to_string(), json!(token));
    }
    if let Some(max) = max_results {
        request.insert("maxResults".to_string(), json!(max));
    }
    emulator
        .ic_in(
            DEFAULT_SIGNING_REGION,
            listing.operation,
            Value::Object(request),
        )
        .await
}

/// The page keys a successful page carries, in the order the page reports them.
fn keys_of(listing: &Listing, body: &Value) -> Vec<String> {
    body[listing.items_member]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .map(|item| text(item, listing.key_member))
        .collect()
}

/// The whole sequence `listing` walks, read unwindowed, which is what a paged walk of it
/// has to equal.
async fn sequence(emulator: &Emulator, listing: &Listing) -> Vec<String> {
    let (status, body) = page(emulator, listing, None, None).await;
    assert_eq!(
        status, 200,
        "case {}: expected the unwindowed listing to be served, got {status} with {body:?}",
        listing.operation
    );
    assert!(
        body["nextToken"].as_str().is_none(),
        "case {}: expected the unwindowed listing to run to the end of the sequence, got a \
         cursor in {body:?}",
        listing.operation
    );
    keys_of(listing, &body)
}

/// One `Address` a search is started at, as the model shapes one
/// (`smithy_query(query="shape",shape="Address")`: `street`, `locality`, `region`,
/// `postalCode` and `country` all required).
fn search_address(locality: &str) -> Value {
    json!({
        "street": "2121 Cooperative Way",
        "locality": locality,
        "region": "VA",
        "postalCode": "20147",
        "country": "US",
    })
}

/// One emulator and the secret its Interconnect store authenticates page cursors under — so
/// a row can read an issued cursor back, and mint one over a key no listing would run to.
fn emulator_with_store_key() -> (Emulator, PageTokenKey) {
    let engine = Arc::new(engine::InMemoryEngine::new());
    let emulator = Emulator::on_engine(Arc::clone(&engine));
    let key = service_state(&*engine)
        .expect("the Interconnect store is mounted on this engine")
        .lock()
        .page_token_key;
    (emulator, key)
}

/// Every paginated listing of this service, each over LIVE state: connections created
/// through the Region's own catalog and carried to the state that makes their ARNs attach
/// points too, the account's own Direct Connect gateways, the published Environment catalog,
/// and the partner availability searches started on this endpoint.
async fn listings(emulator: &Emulator) -> Vec<Listing> {
    let region = DEFAULT_SIGNING_REGION;
    let placements = placements(emulator).await;
    assert!(
        !placements.is_empty(),
        "case \"placements\": expected the catalog to offer somewhere to create, got none"
    );
    for seed in 0..CONNECTIONS_CREATED {
        let created = create_with_tags(
            emulator,
            &placements[seed % placements.len()],
            seed,
            &BTreeMap::new(),
        )
        .await;
        // Waited for, so the attach-point sequence this suite walks is settled before it is
        // read: a connection's own ARN is an attach point once it is fully provisioned, and
        // what a walk is compared with is the sequence as the unwindowed listing reports it.
        emulator
            .provisioned_connection(region, &text(&created, "id"))
            .await;
    }
    emulator.ready_gateways(&GATEWAY_ROWS).await;
    for locality in SEARCH_LOCALITIES {
        emulator
            .ic_ok_in(
                region,
                "StartPartnerAvailabilitySearch",
                json!({ "address": search_address(locality) }),
            )
            .await;
    }

    let catalog = emulator.environments_in(region).await;
    let creatable = creatable_environments(&catalog);
    assert!(
        !creatable.is_empty(),
        "case \"catalog\": expected an Environment a Connection can be placed on, got {catalog:?}"
    );
    let environment = text(&creatable[0], "environmentId");

    vec![
        Listing {
            operation: "ListConnections",
            items_member: "connections",
            key_member: "id",
            body: json!({}),
            scope: connection_cursor_scope(region, None, None, None, None),
        },
        Listing {
            operation: "ListEnvironments",
            items_member: "environments",
            key_member: "environmentId",
            body: json!({}),
            scope: environment_cursor_scope(region, None),
        },
        Listing {
            operation: "ListAttachPoints",
            items_member: "attachPoints",
            key_member: "identifier",
            body: json!({ "environmentId": environment }),
            scope: attach_point_cursor_scope(region, &environment),
        },
        Listing {
            operation: "ListPartnerAvailabilitySearches",
            items_member: "items",
            key_member: "id",
            body: json!({}),
            scope: search_cursor_scope(region),
        },
    ]
}

/// The table, with the census it is required to be.
async fn census_listings(emulator: &Emulator) -> Vec<Listing> {
    let table = listings(emulator).await;
    let driven: BTreeSet<&str> = table.iter().map(|listing| listing.operation).collect();
    assert_eq!(
        driven,
        census_operations(),
        "case \"the listing table\": expected every listing of the crate's census to be driven, \
         got {driven:?}"
    );
    table
}

/// RULE: a cursor a listing issued reads back as exactly the key its page ran to, for every
/// listing of the census and every kind of key they page over — so the payload's scope
/// digest and its key are told apart at one place whatever the key holds — and every key
/// those listings hand out is identifier text, carrying no field separator for the layout to
/// be confused by.
#[tokio::test]
async fn every_listing_reads_its_own_page_key_back_whole() {
    let (emulator, store_key) = emulator_with_store_key();
    let table = census_listings(&emulator).await;

    // How many cursors a listing itself handed back and this suite read: the walks below
    // window sequences the SERVICE decides the length of (the Region's published Environment
    // catalog is one entry), so the count is asserted over the table rather than per listing.
    let mut cursors_read = 0_usize;

    for listing in &table {
        let whole = sequence(&emulator, listing).await;
        assert!(
            !whole.is_empty(),
            "case {}: expected the listing to walk a sequence, got none",
            listing.operation
        );
        for key in &whole {
            assert!(
                is_identifier_text(key),
                "case {}: expected every key this listing pages over to be identifier text, got \
                 {key:?}",
                listing.operation
            );
            assert!(
                !key.contains(CURSOR_FIELD_SEPARATOR),
                "case {}: expected a page key free of the payload's field separator, got {key:?}",
                listing.operation
            );
            // Every key of this kind, whatever it spells, is read back out of a payload of
            // this listing's scope as itself — so the digest and the key are told apart at
            // one place, wherever the key's own characters fall.
            let minted = encode_cursor(&store_key, &listing.scope, key);
            let read_back = decode_cursor(&store_key, &minted, &listing.scope);
            assert_eq!(
                read_back,
                Some(key.clone()),
                "case {} with a cursor of the key {key:?}: expected the payload to read back as \
                 that key, got {read_back:?}",
                listing.operation
            );
        }

        for size in PAGE_SIZES {
            let label = format!("{} at page size {size}", listing.operation);
            let mut walked: Vec<String> = Vec::new();
            let mut token: Option<String> = None;
            loop {
                let (status, body) = page(&emulator, listing, token.as_deref(), Some(size)).await;
                assert_eq!(
                    status, 200,
                    "case {label:?}: expected the page resuming from {token:?} to be served, got \
                     {status} with {body:?}"
                );
                let keys = keys_of(listing, &body);
                assert!(
                    !keys.is_empty(),
                    "case {label:?}: expected the page resuming from {token:?} to carry records, \
                     got {body:?}"
                );
                walked.extend(keys.iter().cloned());
                let Some(issued) = body["nextToken"].as_str().map(str::to_string) else {
                    break;
                };
                let ran_to = keys.last().cloned().unwrap_or_default();
                let read_back = decode_cursor(&store_key, &issued, &listing.scope);
                assert_eq!(
                    read_back,
                    Some(ran_to.clone()),
                    "case {label:?}: expected the cursor the page handed back to read as the key \
                     it ran to ({ran_to:?}), got {read_back:?}"
                );
                cursors_read += 1;
                token = Some(issued);
                assert!(
                    walked.len() <= whole.len(),
                    "case {label:?}: expected the walk to stay inside the sequence, got {walked:?}"
                );
            }
            assert_eq!(
                walked, whole,
                "case {label:?}: expected the paged walk to equal the whole sequence, got \
                 {walked:?}"
            );
        }
    }

    assert!(
        cursors_read > 0,
        "case \"the walks\": expected the listings to have handed back cursors for this rule to \
         be read over, got none"
    );
}

/// The keys a payload could carry the field separator in, beside the key the same row sends
/// without it: the separator alone, it ahead of a key the listing really ran to, behind it,
/// and between two of them.
///
/// Each is minted under the listing's OWN scope and this store's OWN secret, so neither the
/// scope nor the authenticator is what can refuse it: the key is.
fn separator_keys(held: &str) -> Vec<(String, String)> {
    vec![
        (
            "the separator alone".to_string(),
            CURSOR_FIELD_SEPARATOR.to_string(),
        ),
        (
            "the separator ahead of a key the listing ran to".to_string(),
            format!("{CURSOR_FIELD_SEPARATOR}{held}"),
        ),
        (
            "the separator behind a key the listing ran to".to_string(),
            format!("{held}{CURSOR_FIELD_SEPARATOR}"),
        ),
        (
            "the separator between two keys the listing ran to".to_string(),
            format!("{held}{CURSOR_FIELD_SEPARATOR}{held}"),
        ),
    ]
}

/// RULE: a payload whose key carries the field separator is one no listing of this service
/// minted, so every listing of the census refuses it — HTTP 400, this service's one class
/// and one wording for a cursor it did not issue, with no page at all — rather than reading
/// the key up to the separator and serving the page that shorter key names. The same key
/// WITHOUT the separator is served, so what refuses these is the separator and not the
/// store, the scope or the key's position in the sequence.
#[tokio::test]
async fn a_key_carrying_the_field_separator_is_refused_rather_than_split() {
    let (emulator, store_key) = emulator_with_store_key();
    let table = census_listings(&emulator).await;

    for listing in &table {
        let whole = sequence(&emulator, listing).await;
        let held = whole.first().cloned().unwrap_or_else(|| {
            panic!(
                "case {}: expected the listing to hold a key",
                listing.operation
            )
        });

        // The control: that very key, carrying no separator, is a position this listing
        // serves — so the refusals below are about the separator and nothing else.
        let served = encode_cursor(&store_key, &listing.scope, &held);
        let (status, body) = page(&emulator, listing, Some(&served), None).await;
        assert_eq!(
            status, 200,
            "case {} with a cursor of the key {held:?}: expected the position to be served, got \
             {status} with {body:?}",
            listing.operation
        );
        assert_eq!(
            keys_of(listing, &body),
            whole[1..].to_vec(),
            "case {} with a cursor of the key {held:?}: expected the records after it, got \
             {body:?}",
            listing.operation
        );

        for (case, key) in separator_keys(&held) {
            let label = format!("{} with {case}", listing.operation);
            let token = encode_cursor(&store_key, &listing.scope, &key);
            let (status, body) = page(&emulator, listing, Some(&token), None).await;
            assert_eq!(
                status, 400,
                "case {label:?}: expected HTTP 400 for a payload whose key no listing could have \
                 run to, got {status} with {body:?}"
            );
            assert!(
                code(&body).contains(VALIDATION_CODE),
                "case {label:?}: expected {VALIDATION_CODE}, got {:?}",
                code(&body)
            );
            assert_eq!(
                message(&body),
                cursor_not_issued_message(listing.operation),
                "case {label:?}: expected this service's one wording for a cursor it did not \
                 issue, got {:?}",
                message(&body)
            );
            assert!(
                body[listing.items_member].as_array().is_none(),
                "case {label:?}: expected no page at all, got {:?}",
                body[listing.items_member]
            );
        }
    }
}
