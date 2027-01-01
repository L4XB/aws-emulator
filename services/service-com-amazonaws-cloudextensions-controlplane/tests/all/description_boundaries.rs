// SPDX-License-Identifier: CC0-1.0

//! The `description` a write carries EMPTY, which is a write that states no description.
//!
//! The rules under test:
//!
//! * a `description` carried as the empty string states no description, so it is admitted
//!   wherever one is carried — at a create as at an update — rather than judged against the
//!   length and grammar a description itself is held to; what a read then reports is what the
//!   write left stored;
//! * a description INSIDE those bounds round-trips verbatim, and one character past the
//!   published maximum is still refused with the modelled `ValidationException`, so admitting
//!   the empty string does not widen the bound a description is judged by.
//!
//! The boundary is the one the recorded service answers: a create carrying the empty string is
//! accepted and answers the description it stored. Each case drives its own emulator, so no
//! case depends on another's writes.

use serde_json::{json, Value};

use crate::harness::{
    call, create_entry, create_profile, emulator, error_code, id_of, SECRETS_EXTENSION,
};

/// The published length of `Description_256`, "A human-readable description, up to 256
/// characters" (`smithy_query(query="shape",shape="Description_256")` declares len 1..256).
const DESCRIPTION_MAX: usize = 256;

/// One description a write carries, and what every read of the resource then reports for it.
struct DescriptionCase {
    case: &'static str,
    /// The `description` the request carries.
    carried: String,
    /// The `description` every read reports afterwards, `Value::Null` for a resource that
    /// holds none.
    reported: Value,
}

/// The rows every description-carrying write is driven over: the empty string that states no
/// description, the shortest description there is, one inside the range and the longest the
/// model publishes.
fn rows() -> Vec<DescriptionCase> {
    vec![
        DescriptionCase {
            case: "the empty string, which states no description",
            carried: String::new(),
            reported: json!(""),
        },
        DescriptionCase {
            case: "the shortest description the bound admits",
            carried: "d".to_string(),
            reported: json!("d"),
        },
        DescriptionCase {
            case: "a description inside the range",
            carried: "an audit profile for the regional estate".to_string(),
            reported: json!("an audit profile for the regional estate"),
        },
        DescriptionCase {
            case: "the longest description the model publishes",
            carried: "d".repeat(DESCRIPTION_MAX),
            reported: json!("d".repeat(DESCRIPTION_MAX)),
        },
    ]
}

/// RULE: a profile create carrying a description at any point of its published range — the
/// empty string that states none included — is served, and a read reports the description the
/// create stored.
#[tokio::test]
async fn a_profile_create_stores_the_description_it_carries() {
    for (row, DescriptionCase {
        case,
        carried,
        reported,
    }) in rows().into_iter().enumerate()
    {
        let router = emulator();
        let name = format!("described-profile-{row:02}");
        let (status, created) = call(
            &router,
            "POST",
            "/profiles",
            Some(&json!({ "name": name, "description": carried })),
        )
        .await;
        assert_eq!(
            status, 201,
            "case {case:?}: create answered {status} {created}"
        );
        assert_eq!(
            created["description"], reported,
            "case {case:?}: the create must report {reported}, got {created}"
        );

        let (status, read) = call(
            &router,
            "GET",
            &format!("/profiles/{}", id_of(&created)),
            None,
        )
        .await;
        assert_eq!(status, 200, "case {case:?}: read answered {status} {read}");
        assert_eq!(
            read["description"], reported,
            "case {case:?}: a read must report {reported}, got {read}"
        );
    }
}

/// RULE: a profile ENTRY create carries a description under the same rule, and the entry
/// reports what it stored.
#[tokio::test]
async fn an_entry_create_stores_the_description_it_carries() {
    for (row, DescriptionCase {
        case,
        carried,
        reported,
    }) in rows().into_iter().enumerate()
    {
        let router = emulator();
        let profile = format!("described-entry-{row:02}");
        create_profile(&router, &profile).await;
        let (status, created) = create_entry(
            &router,
            &profile,
            SECRETS_EXTENSION,
            json!({ "description": carried }),
        )
        .await;
        assert_eq!(
            status, 201,
            "case {case:?}: create answered {status} {created}"
        );
        assert_eq!(
            created["description"], reported,
            "case {case:?}: the create must report {reported}, got {created}"
        );

        let (status, read) = call(
            &router,
            "GET",
            &format!("/profiles/{profile}/entries/{}", id_of(&created)),
            None,
        )
        .await;
        assert_eq!(status, 200, "case {case:?}: read answered {status} {read}");
        assert_eq!(
            read["description"], reported,
            "case {case:?}: a read must report {reported}, got {read}"
        );
    }
}

/// RULE: one character past the published maximum is refused with the modelled
/// `ValidationException` naming the description's own bound, at a create and at an update
/// alike — the empty string is admitted because it states no description, not because the
/// bound moved.
#[tokio::test]
async fn one_character_past_the_published_maximum_is_refused() {
    let router = emulator();
    let profile = create_profile(&router, "bounded-description").await;
    let over = "d".repeat(DESCRIPTION_MAX + 1);

    // (case, the request that carries it)
    let rows: Vec<(&str, &str, String, Value)> = vec![
        (
            "a profile create",
            "POST",
            "/profiles".to_string(),
            json!({ "name": "over-long-description", "description": over.clone() }),
        ),
        (
            "a profile update",
            "PATCH",
            format!("/profiles/{}", id_of(&profile)),
            json!({ "description": over.clone() }),
        ),
        (
            "an entry create",
            "POST",
            format!("/profiles/{}/entries", id_of(&profile)),
            json!({
                "extensionIdentifier": SECRETS_EXTENSION,
                "approve": ["secretsmanager"],
                "description": over.clone(),
            }),
        ),
    ];

    for (case, method, path, body) in rows {
        let (status, refused) = call(&router, method, &path, Some(&body)).await;
        assert_eq!(
            status, 400,
            "case {case:?}: a description past the bound must be refused, got {refused}"
        );
        assert_eq!(
            error_code(&refused),
            "ValidationException",
            "case {case:?}: got {refused}"
        );
    }
}
