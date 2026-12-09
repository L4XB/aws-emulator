// SPDX-License-Identifier: CC0-1.0

//! What this store answers about a configuration a polling client already holds.
//!
//! RULE: "the client already has the latest version" is a comparison of the configuration in
//! force against the one that session was already served, every part of it included — its
//! content, the media type describing it, its label and the version naming it — because the
//! version is the store's identity of WHICH version is in force and not of what is in it: the
//! store a configuration profile points at may replace the bytes behind one of its version
//! identities in place.
//!
//! The end-to-end statement of the same rule, over a configuration profile whose bytes live in
//! an object store, is `core/router/tests/all/\
//! appconfigdata_replaced_object_version_reaches_the_poll.rs`.

use std::sync::Arc;
use std::time::SystemTime;

use super::*;

/// One configuration a session may be served, written out in full so a row can differ from
/// another in exactly one of its parts.
fn configuration(
    content: &str,
    content_type: &str,
    version_label: Option<&str>,
    version: &str,
) -> ServedConfiguration {
    ServedConfiguration {
        content: content.as_bytes().to_vec(),
        content_type: content_type.to_string(),
        version_label: version_label.map(ToString::to_string),
        version: version.to_string(),
    }
}

/// A session as this store mints one, having already been served `served` — `None` for a
/// session whose first poll is still to come.
fn session_already_served(served: Option<ServedConfiguration>) -> Session {
    let now = SystemTime::now();
    let mut store = ComAmazonawsAppconfigdataAppconfigdataState::default();
    let target = store.mint_rollout_bucket(now);
    let token = store.start_session(
        "my-application",
        "my-environment",
        "my-profile",
        ResolvedTriple::new("application-id", "environment-id", "profile-id"),
        None,
        served.clone().map(Arc::new),
        target,
        now,
    );
    let mut session = store
        .session(&token)
        .expect("the store holds the session it just started")
        .clone();
    session.last_served = served.map(Arc::new);
    session
}

#[test]
fn a_client_holds_only_the_configuration_it_was_served_in_every_part() {
    // The rows differ along what the rule generalises over: whether the session has been
    // served anything at all, and WHICH part of the configuration in force differs from the
    // one the client holds — the version naming it, its content, the media type describing it
    // or its label.
    let held = configuration(
        r#"{"feature": "on"}"#,
        "application/json",
        Some("live"),
        "null",
    );
    let rows: &[(&str, Option<ServedConfiguration>, ServedConfiguration, bool)] = &[
        (
            "a session whose first poll is still to come",
            None,
            held.clone(),
            false,
        ),
        (
            "the same configuration in every part",
            Some(held.clone()),
            held.clone(),
            true,
        ),
        (
            "the same version, with the content behind it replaced",
            Some(held.clone()),
            configuration(
                r#"{"feature": "off"}"#,
                "application/json",
                Some("live"),
                "null",
            ),
            false,
        ),
        (
            "the same version, described by another media type",
            Some(held.clone()),
            configuration(
                r#"{"feature": "on"}"#,
                "text/plain",
                Some("live"),
                "null",
            ),
            false,
        ),
        (
            "the same version, carrying another label",
            Some(held.clone()),
            configuration(
                r#"{"feature": "on"}"#,
                "application/json",
                Some("rehearsal"),
                "null",
            ),
            false,
        ),
        (
            "the same version, carrying no label at all",
            Some(held.clone()),
            configuration(r#"{"feature": "on"}"#, "application/json", None, "null"),
            false,
        ),
        (
            "another version holding the same content",
            Some(held.clone()),
            configuration(
                r#"{"feature": "on"}"#,
                "application/json",
                Some("live"),
                "2",
            ),
            false,
        ),
    ];

    for row in rows {
        let (case, holds, in_force, expected) = row;
        let session = session_already_served(holds.clone());
        let actual = session.already_holds(in_force);
        assert_eq!(
            actual, *expected,
            "case {case:?}: expected already_holds to be {expected}, got {actual} for the \
             configuration in force {in_force:?} against the one held {holds:?}"
        );
    }
}
