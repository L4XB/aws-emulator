// SPDX-License-Identifier: CC0-1.0

//! The ceiling a recipe's PUBLISHED version history carries.
//!
//! The rule pinned here: every store a caller can grow one request at a time is bounded,
//! and a recipe's published history is one of them — each `PublishRecipe` freezes another
//! version, so past the retained version count the publish is REFUSED with the modelled
//! `ServiceQuotaExceededException` (`smithy_query(query="operation",
//! operation="PublishRecipe")` binds it as a 402 client error) instead of appending, and
//! the history stops growing rather than growing without limit.
//!
//! This is the same rule `tests/all/databrew_core_loop.rs` spans over the dataset and job
//! counts and the per-job run window; the cases here are the recipe-version history's,
//! driven over the real wire path so what is asserted is the status, the error code and
//! the body a client sees.

use serde_json::{json, Value};

use service_com_amazonaws_databrew_awsgluedatabrew::state::MAX_PUBLISHED_RECIPE_VERSIONS;

use crate::databrew_harness::{label, Emulator, Reply};

/// A recipe definition of one step, which is what each publish freezes a copy of.
fn one_step() -> Value {
    json!([{"Action": {"Operation": "UPPER_CASE", "Parameters": {"sourceColumn": "name"}}}])
}

/// `CreateRecipe`: `POST /recipes`.
async fn create_recipe(emulator: &Emulator, name: &str) -> Reply {
    emulator
        .call(
            "POST",
            "/recipes",
            Some(json!({"Name": name, "Steps": one_step()})),
        )
        .await
}

/// `PublishRecipe`: `POST /recipes/{Name}/publishRecipe` (model:
/// `smithy_query(query="operation", operation="PublishRecipe")`).
async fn publish_recipe(emulator: &Emulator, name: &str) -> Reply {
    emulator
        .call(
            "POST",
            &format!("/recipes/{}/publishRecipe", label(name)),
            Some(json!({})),
        )
        .await
}

/// The number of versions `ListRecipeVersions` reports for `name`, across EVERY page.
///
/// The listing reports the published versions and leaves the working draft out
/// ("Lists the versions of a particular DataBrew recipe, except for LATEST_WORKING",
/// model: `ListRecipeVersions`), so this is the length of the history itself.
async fn published_version_count(emulator: &Emulator, name: &str) -> usize {
    let mut held = 0;
    let mut token: Option<String> = None;
    loop {
        let uri = match &token {
            Some(token) => format!(
                "/recipeVersions?name={}&maxResults=100&nextToken={token}",
                label(name)
            ),
            None => format!("/recipeVersions?name={}&maxResults=100", label(name)),
        };
        let listed = emulator.call("GET", &uri, None).await;
        assert_eq!(
            listed.status, 200,
            "the version listing of {name:?} must be served, got {} {:?}",
            listed.status, listed.body
        );
        held += listed
            .member("Recipes")
            .as_array()
            .map(Vec::len)
            .unwrap_or_default();
        let next = listed.text("NextToken");
        token = (!next.is_empty()).then_some(next);
        if token.is_none() {
            return held;
        }
    }
}

/// Publishing past the retained version count is refused, and the history stops growing:
/// the publishes inside the ceiling are served, every one after it answers 402
/// `ServiceQuotaExceededException`, and the recipe still holds exactly the retained
/// versions with its latest published version unmoved.
#[tokio::test]
async fn a_recipes_published_history_stops_growing_at_its_ceiling() {
    let emulator = Emulator::new();
    let recipe = "bounded-history";
    let created = create_recipe(&emulator, recipe).await;
    assert_eq!(
        created.status, 200,
        "the recipe the publishes freeze versions of must be created, got {} {:?}",
        created.status, created.body
    );

    for nth in 0..MAX_PUBLISHED_RECIPE_VERSIONS {
        let published = publish_recipe(&emulator, recipe).await;
        assert_eq!(
            published.status, 200,
            "case \"publish {nth} inside the ceiling\": expected 200, got {} {:?}",
            published.status, published.body
        );
    }

    let at_capacity = published_version_count(&emulator, recipe).await;
    assert_eq!(
        at_capacity, MAX_PUBLISHED_RECIPE_VERSIONS,
        "case \"at the ceiling\": expected {MAX_PUBLISHED_RECIPE_VERSIONS} retained versions, got {at_capacity}"
    );
    let newest = emulator
        .call(
            "GET",
            &format!("/recipes/{recipe}?recipeVersion=LATEST_PUBLISHED"),
            None,
        )
        .await
        .text("RecipeVersion");

    // Every publish past the ceiling is refused, however many a caller drives.
    for nth in 0..3 {
        let over = publish_recipe(&emulator, recipe).await;
        assert_eq!(
            over.status, 402,
            "case \"publish {nth} past the ceiling\": expected 402, got {} {:?}",
            over.status, over.body
        );
        assert_eq!(
            over.error_type.as_deref(),
            Some("ServiceQuotaExceededException"),
            "case \"publish {nth} past the ceiling\": expected ServiceQuotaExceededException, got {:?}",
            over.error_type
        );
        let expected = format!(
            "A service quota is exceeded: recipe {recipe} already holds the maximum of {MAX_PUBLISHED_RECIPE_VERSIONS} published versions."
        );
        assert_eq!(
            over.error_message(),
            expected,
            "case \"publish {nth} past the ceiling\": expected {expected:?}, got {:?}",
            over.error_message()
        );
    }

    let after = published_version_count(&emulator, recipe).await;
    assert_eq!(
        after, MAX_PUBLISHED_RECIPE_VERSIONS,
        "case \"after the refused publishes\": the history must stop growing, got {after}"
    );
    let still_newest = emulator
        .call(
            "GET",
            &format!("/recipes/{recipe}?recipeVersion=LATEST_PUBLISHED"),
            None,
        )
        .await;
    assert_eq!(
        (still_newest.status, still_newest.text("RecipeVersion")),
        (200, newest.clone()),
        "case \"after the refused publishes\": the latest published version must be unmoved from {newest:?}, got {} {:?}",
        still_newest.status,
        still_newest.body
    );
}
