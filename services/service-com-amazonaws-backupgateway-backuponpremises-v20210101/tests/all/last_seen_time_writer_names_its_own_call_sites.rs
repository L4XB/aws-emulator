// SPDX-License-Identifier: CC0-1.0

//! Tests for ONE rule about where this crate states which calls move a gateway's
//! `LastSeenTime`: wherever that scope is stated, it is the scope the code really has.
//!
//! The field has exactly one writer after the record is minted
//! (`crate::state::StoredGateway::mark_seen`), and this crate states the rule about it in two
//! places — the module documentation of `src/state.rs` and the doc of that writer — so a
//! maintainer asking "which calls move it?" reads whichever they reach first. The rule under
//! test: the documentation of the ONE writer of a field names every call site that writes it
//! and no call that does not, so the two statements of one rule cannot drift apart and a call
//! site this crate gains is not left out of the authoritative copy.
//!
//! The span is DERIVED from the crate's own source rather than listed here: every function of
//! `src/` whose body calls the writer is a row, so a fifth call site fails this suite until
//! the writer's own doc names it, and a call site removed fails it until the doc stops
//! claiming it. The second test carries the same rule out to the contract a client reads: the
//! operation file that reaches each of those call sites — the file declared the only file to
//! touch for that operation — states that the call moves the field.
//!
//! The wire behaviour the docs state is pinned elsewhere, over the calls a request names a
//! gateway with (`gateway_last_seen_time`), the calls it names the hypervisor a gateway
//! serves with (`appliance_reached_by_a_hypervisor_named_call`) and the many-gateway shape of
//! the latter (`every_serving_appliance_is_marked_reached`); nothing here drives a request, so
//! nothing here depends on how fast the host runs.

use std::collections::BTreeSet;
use std::fs;

use crate::delete_states_every_record_it_destroys::module_doc;
use crate::error_census_states_what_the_handler_answers::operation_sources;
use crate::validation_census_names_every_cause::{ops_dir, src_dir, source_files};

/// The one writer of `LastSeenTime` after the record is minted, by name.
const WRITER: &str = "mark_seen";

/// The file that declares the writer, the store methods that call it, and the module census
/// of the same rule.
const STATE_SOURCE: &str = "state.rs";

/// How a line declares a function, whatever its visibility or asyncness: the forms this
/// crate's own source uses.
const DECLARATIONS: [&str; 6] = [
    "fn ",
    "pub fn ",
    "pub(crate) fn ",
    "pub(super) fn ",
    "async fn ",
    "pub async fn ",
];

/// The source of one file under `src/`, documentation and all.
fn source(file: &str) -> String {
    let path = src_dir().join(file);
    fs::read_to_string(&path).unwrap_or_else(|error| {
        panic!(
            "case {file:?}: the source file must be readable at {}, got {error}",
            path.display()
        )
    })
}

/// The name of the function `line` declares — `None` for every other line, a comment
/// included.
fn declared_fn(line: &str) -> Option<String> {
    let code = line.trim_start();
    if code.starts_with("//") {
        return None;
    }
    let rest = DECLARATIONS
        .iter()
        .find_map(|declaration| code.strip_prefix(declaration))?;
    let name: String = rest
        .chars()
        .take_while(|character| character.is_ascii_alphanumeric() || *character == '_')
        .collect();
    (!name.is_empty()).then_some(name)
}

/// Whether `line` is CODE (not documentation, not a comment) that calls `name`.
fn calls(line: &str, name: &str) -> bool {
    let code = line.trim_start();
    !code.starts_with("//") && code.contains(&format!("{name}("))
}

/// Every function of this crate whose body calls the writer, by name — read off the source of
/// `src/` rather than listed, so this is the class the docs under test claim to span.
fn call_sites_of_the_writer() -> BTreeSet<String> {
    let mut sites = BTreeSet::new();
    for file in source_files() {
        let text = source(&file);
        let mut enclosing: Option<String> = None;
        for line in text.lines() {
            if let Some(name) = declared_fn(line) {
                enclosing = Some(name);
            }
            if !calls(line, WRITER) {
                continue;
            }
            // The writer's own declaration line names it without being a call site of it.
            if let Some(name) = enclosing.as_ref().filter(|name| *name != WRITER) {
                sites.insert(name.clone());
            }
        }
    }
    sites
}

/// The `///` documentation of the function `name` — the lines directly above its declaration,
/// as one run of words, so what the doc STATES is what is asserted however its lines wrap.
fn doc_of(text: &str, name: &str) -> String {
    let lines: Vec<&str> = text.lines().collect();
    let declared = lines
        .iter()
        .position(|line| declared_fn(line).as_deref() == Some(name))
        .unwrap_or_else(|| panic!("case {name:?}: the source must declare this function"));
    let mut doc: Vec<&str> = Vec::new();
    for line in lines[..declared].iter().rev() {
        match line.trim_start().strip_prefix("///") {
            Some(text) => doc.push(text),
            None => break,
        }
    }
    doc.reverse();
    doc.iter()
        .flat_map(|line| line.split_whitespace())
        .collect::<Vec<_>>()
        .join(" ")
}

/// The last segment of every intra-doc link (`` [`path::to::item`] ``) of `doc`: the item the
/// doc cites, whether it cited it by its full path or through `Self`.
fn cited_items(doc: &str) -> BTreeSet<String> {
    let mut cited = BTreeSet::new();
    let mut rest = doc;
    while let Some(open) = rest.find("[`") {
        let after = &rest[open + 2..];
        let Some(close) = after.find("`]") else {
            break;
        };
        let path = &after[..close];
        let item = path.rsplit("::").next().unwrap_or(path);
        // A link to a call SITE names the method; a link carrying arguments or a method call
        // is not one.
        cited.insert(item.trim_end_matches("()").to_string());
        rest = &after[close + 2..];
    }
    cited
}

/// Every name this crate declares a function under, across `src/` — what tells a cited item
/// that names a function from one that names a field or a type.
fn declared_functions() -> BTreeSet<String> {
    let mut declared = BTreeSet::new();
    for file in source_files() {
        for line in source(&file).lines() {
            if let Some(name) = declared_fn(line) {
                declared.insert(name);
            }
        }
    }
    declared
}

/// RULE: the documentation of the ONE writer of `LastSeenTime` names every call site that
/// writes the field and no call that does not, and the module census of the same rule names
/// them too — so the two statements of one rule state one scope.
#[test]
fn the_writers_own_doc_names_every_call_that_moves_the_field() {
    let state = source(STATE_SOURCE);
    let call_sites = call_sites_of_the_writer();
    assert!(
        call_sites.len() > 1,
        "case the source: the writer {WRITER:?} must have been found to have call sites, got \
         {call_sites:?}"
    );

    let writer_doc = doc_of(&state, WRITER);
    let census = module_doc(&state);
    let cited_by_the_writer = cited_items(&writer_doc);
    for site in &call_sites {
        assert!(
            cited_by_the_writer.contains(site),
            "case {site:?}: it calls {WRITER}, so the doc of {WRITER} — the one writer of the \
             field — must name it, got the cited items {cited_by_the_writer:?}"
        );
        assert!(
            cited_items(&census).contains(site),
            "case {site:?}: it calls {WRITER}, so the module census of the same rule must name \
             it, got the cited items {:?}",
            cited_items(&census)
        );
    }

    // And nothing the writer's doc claims is a call site of it really is not: a doc that names
    // a function this crate declares is claiming that function moves the field.
    let functions = declared_functions();
    for cited in &cited_by_the_writer {
        if !functions.contains(cited) || cited == WRITER {
            continue;
        }
        assert!(
            call_sites.contains(cited),
            "case {cited:?}: the doc of {WRITER} names it among the calls that move the field, \
             but its body does not call {WRITER}, so the call sites are {call_sites:?}"
        );
    }
}

/// RULE, carried out to the contract a client reads: every call site of the writer is stated
/// where the call site itself is declared, and the operation whose handler reaches it — the
/// one file declared the only file to touch for that operation — states that the call moves
/// the field.
#[test]
fn every_call_that_moves_the_field_states_so_where_it_is_declared() {
    let state = source(STATE_SOURCE);
    let call_sites = call_sites_of_the_writer();
    assert!(
        call_sites.len() > 1,
        "case the source: the writer {WRITER:?} must have been found to have call sites, got \
         {call_sites:?}"
    );

    for site in &call_sites {
        let doc = doc_of(&state, site);
        assert!(
            cited_items(&doc).contains(WRITER),
            "case {site:?}: it moves the field, so its own doc must cite {WRITER}, got {doc:?}"
        );

        let handlers: Vec<String> = operation_sources()
            .into_iter()
            .filter(|handler| {
                let text = fs::read_to_string(ops_dir().join(handler)).unwrap_or_else(|error| {
                    panic!("case {handler:?}: the operation's file must be readable, got {error}")
                });
                text.lines().any(|line| calls(line, &format!(".{site}")))
            })
            .collect();
        assert!(
            !handlers.is_empty(),
            "case {site:?}: a call that moves the field is one this service carries out, so an \
             operation of this service must reach it, found none among {:?}",
            operation_sources()
        );
        for handler in &handlers {
            let text = fs::read_to_string(ops_dir().join(handler)).unwrap_or_else(|error| {
                panic!("case {handler:?}: the operation's file must be readable, got {error}")
            });
            assert!(
                module_doc(&text).contains(WRITER),
                "case {handler:?}: it calls {site}, which moves the gateway's LastSeenTime, so \
                 the operation's own file must state that, got its module doc without \
                 {WRITER:?}"
            );
        }
    }
}
