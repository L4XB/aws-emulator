// SPDX-License-Identifier: CC0-1.0

//! Where a `ListAliases` `Marker` resumes the alias listing, driven end-to-end over the
//! wire (`awsJson1_1`, `POST /` with `X-Amz-Target: TrentService.<Operation>`) through the
//! shared [`super::harness`].
//!
//! The rule under test: **a `Marker` inside `MarkerType`'s modelled length and pattern
//! (`@length(1, 1024)` over `@pattern(^[\u0020-\u00FF]*$)`,
//! `smithy_query(query="shape",shape="MarkerType")`) says WHERE THE LISTING CONTINUES: a
//! token the listing minted resumes after the alias it names, and a token that names no
//! alias of the listing resumes past its end — which is the empty page (`Aliases` empty,
//! `AliasCount` 0, `Truncated` false), not a refusal.** A paginating client that
//! round-trips a legal marker is therefore never broken mid-pagination.
//!
//! The rows span what the rule generalises over: the CONTENT of the token (text that is no
//! token of this service, a token of another listing of this service, a token naming an
//! alias this endpoint does not hold), the characters it is written with (each edge of the
//! modelled pattern, `\u0020` and `\u00FF`, and values between them), and its LENGTH (one
//! character, the modelled maximum of 1024, and lengths between). What a marker OUTSIDE the
//! modelled form earns is the boundary validator's refusal, which
//! [`super::listing_page_limit_bound`] and [`super::refusal_and_rotation_contracts`] span.

use serde_json::{json, Value};

use super::harness::{
    alias_arn, call, create_alias, create_key, error_code, ok, router, text, REGION,
};

/// The aliases a listing answer carries, by name.
fn listed_names(case: &str, answer: &Value) -> Vec<String> {
    answer["Aliases"]
        .as_array()
        .unwrap_or_else(|| panic!("case {case}: expected a page of aliases, got {answer}"))
        .iter()
        .map(|entry| text(case, entry, "AliasName"))
        .collect()
}

/// Assert `answer` is the page that follows the END of the listing: no alias, a count of
/// none, and nothing more to come.
fn assert_empty_page(case: &str, answer: &Value) {
    assert_eq!(
        listed_names(case, answer),
        Vec::<String>::new(),
        "case {case:?}: expected the empty page past the end of the list, got {answer}"
    );
    assert_eq!(
        answer["AliasCount"],
        json!(0),
        "case {case:?}: the page past the end of the list carries no alias, got {answer}"
    );
    assert_eq!(
        answer["Truncated"],
        json!(false),
        "case {case:?}: the page past the end of the list is complete, got {answer}"
    );
    assert!(
        answer["NextMarker"].is_null(),
        "case {case:?}: a complete page names nowhere to resume, got {answer}"
    );
}

/// A marker the listing itself minted resumes after the alias it names, and one that names
/// no alias of the listing answers the empty page rather than a refusal.
#[tokio::test]
async fn a_marker_says_where_the_alias_listing_continues() {
    let router = router();
    let metadata = create_key(&router, &json!({"Description": "marker continuation"})).await;
    let key_id = text("setup", &metadata, "KeyId");

    // Three aliases of one key, so a page of one leaves two to resume over.
    let held = ["alias/marker-one", "alias/marker-two", "alias/marker-three"];
    for alias in held {
        create_alias(&router, "setup", alias, &key_id).await;
    }

    // The listing's OWN token: the first page of one carries a `NextMarker`, and sending it
    // back resumes after the alias that page ended on.
    let first = ok(
        &router,
        "ListAliases",
        &json!({"KeyId": &key_id, "Limit": 1}),
    )
    .await;
    assert_eq!(
        listed_names("the first page", &first),
        vec![held[0].to_string()],
        "case the first page: expected the first alias alone, got {first}"
    );
    assert_eq!(
        first["Truncated"],
        json!(true),
        "case the first page: two aliases remain, got {first}"
    );
    let minted = text("the first page", &first, "NextMarker");
    let resumed = ok(
        &router,
        "ListAliases",
        &json!({"KeyId": &key_id, "Marker": &minted}),
    )
    .await;
    assert_eq!(
        listed_names("the minted token", &resumed),
        vec![held[1].to_string(), held[2].to_string()],
        "case the minted token: expected the aliases after the first, got {resumed}"
    );

    // Rows: a token inside the modelled form that names NO alias of this listing. They
    // differ in what the token is made of and in how long it is — each edge of the modelled
    // pattern and of its length included.
    let foreign_alias = hex::encode(format!("aliases/1/{}", alias_arn(REGION, "alias/absent")));
    let rows: Vec<(&str, String)> = vec![
        ("text that is no token of this service", "not-a-token-at-all".to_string()),
        ("a token of the KEY listing", hex::encode("keys/1/whatever")),
        ("a token of the GRANT listing", hex::encode("grants/1/a")),
        ("a token naming an alias this endpoint does not hold", foreign_alias),
        // The characters at each edge of `^[\u0020-\u00FF]*$`: the space it opens with and
        // the `ÿ` it ends with, alone and together.
        ("one space, the shortest value the pattern admits", " ".to_string()),
        ("the character the pattern ends at", "\u{00FF}".to_string()),
        ("both edges of the pattern", " \u{00FF}".to_string()),
        ("a value written with the whole pattern", "\u{0020}A\u{00BF}\u{00FF}".to_string()),
        // The modelled length: the longest value the member admits, and one below it.
        ("the longest token the modelled length admits", "m".repeat(1024)),
        ("one character below the modelled maximum", "m".repeat(1023)),
    ];

    for (case, marker) in rows {
        // Over the whole account's aliases and over one key's: the rule is about the
        // token, so narrowing the listing does not change it.
        for (scope, mut request) in [
            ("the account's aliases", json!({})),
            ("one key's aliases", json!({"KeyId": &key_id})),
        ] {
            let case = format!("{case} over {scope}");
            request["Marker"] = json!(&marker);
            let (status, payload) = call(&router, REGION, "ListAliases", &request).await;
            assert_eq!(
                status,
                200,
                "case {case:?}: a marker inside the modelled form is served, got {status} \
                 {:?}",
                error_code(&payload)
            );
            assert_empty_page(&case, &payload);
        }
    }

    // Reading a page changes nothing: the aliases the key holds are the ones it held.
    let after = ok(&router, "ListAliases", &json!({"KeyId": &key_id})).await;
    assert_eq!(
        listed_names("after the markers", &after),
        held.iter().map(ToString::to_string).collect::<Vec<String>>(),
        "case after the markers: the listing must report every alias again, got {after}"
    );
}
