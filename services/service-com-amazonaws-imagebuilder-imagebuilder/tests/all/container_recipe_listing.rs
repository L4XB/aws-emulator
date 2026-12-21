// SPDX-License-Identifier: CC0-1.0

//! End-to-end HTTP tests for `ListContainerRecipes`.
//!
//! Every case drives the real wire path — the production `MultiServiceRouter`, restJson1
//! serialization, this service's front door, the modelled-constraint walk and the handler — so
//! what is asserted is what a signed AWS SDK request observes.
//!
//! The rules under test, each from the modelled documentation:
//!
//! * the listing reports the recipes this store holds for the caller's own account — "You can
//!   omit this field to return container recipes belonging to your account" — so an omitted
//!   `owner` is `Self`, and an owner whose resources this emulator holds none of reports an
//!   empty page;
//! * a filter selects on the member it names, case-sensitively, over the four members the
//!   `filters` member lists ("Use the following filters to streamline results: containerType,
//!   name, parentImage, platform"), and a name the listing does not filter on is refused
//!   rather than ignored;
//! * one page carries at most `maxResults` entries and answers with a `nextToken` only while
//!   the listing has more, and that token continues THAT listing — a token minted for another
//!   query is refused;
//! * a listed entry reports the same stored record a read of the recipe reports;
//! * the listing reports every recipe the store holds, one entry per stored version of a name,
//!   and only those: a version a caller deleted is gone from it, and walking it one entry at a
//!   time reports the same entries, in the same order, as the unpaged listing.
//!
//! The rows span what the rules generalise over: which member a filter names, how many values
//! it carries, the case of a value, which owner the request asks for, how many versions of one
//! name the store holds, which of them has been deleted, and how a listing is walked a page at
//! a time.

use serde_json::{json, Map, Value};
use smithy_server_runtime::MultiServiceRouter;

use super::image_pipeline_schedule::{assert_ok, call, emulator, error_code, error_message, text};

/// The Region every case signs for; the ARNs it creates carry it.
const REGION: &str = "us-west-2";

/// The canonical emulator account (`engine::EMULATOR_ACCOUNT_ID`) every ARN carries.
const ACCOUNT: &str = "000000000000";

/// The class a parameter this service cannot accept is refused with.
const INVALID_PARAMETER_VALUE: &str = "InvalidParameterValueException";

/// A Dockerfile template every recipe below carries inline.
const INLINE_TEMPLATE: &str = "FROM {{{ imagebuilder:parentImage }}}\n";

/// The version every recipe below is created at.
const VERSION: &str = "1.0.0";

/// One recipe these cases create: its name, its base image and the platform it builds for.
struct Recipe {
    name: &'static str,
    parent_image: &'static str,
    platform: &'static str,
}

/// The recipes the store holds for these cases, spanning the members the listing filters on.
const RECIPES: &[Recipe] = &[
    Recipe {
        name: "listing-alpha",
        parent_image: "amazonlinux:latest",
        platform: "Linux",
    },
    Recipe {
        name: "listing-beta",
        parent_image: "public.ecr.aws/docker/library/nginx:1.27",
        platform: "Windows",
    },
    Recipe {
        name: "listing-gamma",
        parent_image: "amazonlinux:latest",
        platform: "Windows",
    },
];

/// A `CreateContainerRecipe` body for `recipe`.
fn recipe_body(recipe: &Recipe) -> Value {
    let mut body = Map::new();
    body.insert("name".to_string(), json!(recipe.name));
    body.insert("semanticVersion".to_string(), json!(VERSION));
    body.insert("containerType".to_string(), json!("DOCKER"));
    body.insert("parentImage".to_string(), json!(recipe.parent_image));
    body.insert("platformOverride".to_string(), json!(recipe.platform));
    body.insert("clientToken".to_string(), json!(recipe.name));
    body.insert(
        "dockerfileTemplateData".to_string(),
        json!(INLINE_TEMPLATE),
    );
    body.insert(
        "targetRepository".to_string(),
        json!({ "service": "ECR", "repositoryName": "team-a/my-repo" }),
    );
    Value::Object(body)
}

/// The ARN the recipe named `name` carries.
fn recipe_arn(name: &str) -> String {
    format!("arn:aws:imagebuilder:{REGION}:{ACCOUNT}:container-recipe/{name}/{VERSION}")
}

/// Create every recipe of [`RECIPES`], answering with their ARNs in creation order.
async fn given_recipes(router: &MultiServiceRouter) -> Vec<String> {
    let mut created = Vec::new();
    for recipe in RECIPES {
        let (status, answer) = call(
            router,
            "PUT",
            "/CreateContainerRecipe",
            Some(&recipe_body(recipe)),
        )
        .await;
        let answer = assert_ok(recipe.name, status, answer);
        created.push(text(recipe.name, &answer, "containerRecipeArn"));
    }
    created
}

/// `ListContainerRecipes` with `body`.
async fn list_recipes(router: &MultiServiceRouter, body: &Value) -> (u16, Value) {
    call(router, "POST", "/ListContainerRecipes", Some(body)).await
}

/// The ARNs one listing page reports, in the order it reports them.
fn listed_arns(case: &str, answer: &Value) -> Vec<String> {
    answer
        .get("containerRecipeSummaryList")
        .and_then(Value::as_array)
        .unwrap_or_else(|| {
            panic!("case {case:?}: expected a containerRecipeSummaryList in {answer}")
        })
        .iter()
        .map(|entry| text(case, entry, "arn"))
        .collect()
}

#[tokio::test]
async fn the_listing_reports_the_callers_recipes_and_filters_on_the_members_it_names() {
    let router = emulator();
    given_recipes(&router).await;

    // The store is keyed by ARN, so an unfiltered listing walks the recipes in ARN order.
    let every = vec![
        recipe_arn("listing-alpha"),
        recipe_arn("listing-beta"),
        recipe_arn("listing-gamma"),
    ];

    // (case, the request body, the ARNs the page reports)
    let rows: Vec<(&str, Value, Vec<String>)> = vec![
        (
            "no owner at all, which means the caller's own recipes",
            json!({}),
            every.clone(),
        ),
        (
            "the caller's own recipes, named",
            json!({ "owner": "Self" }),
            every.clone(),
        ),
        (
            // The only recipes this store holds are the ones a caller created, so no other
            // ownership reports any of them.
            "recipes Amazon publishes",
            json!({ "owner": "Amazon" }),
            Vec::new(),
        ),
        (
            "recipes shared with the caller",
            json!({ "owner": "Shared" }),
            Vec::new(),
        ),
        (
            "filtered on one name",
            json!({ "filters": [{ "name": "name", "values": ["listing-beta"] }] }),
            vec![recipe_arn("listing-beta")],
        ),
        (
            "filtered on two names at once",
            json!({
                "filters": [{ "name": "name", "values": ["listing-gamma", "listing-alpha"] }],
            }),
            vec![recipe_arn("listing-alpha"), recipe_arn("listing-gamma")],
        ),
        (
            // "Filter values are case-sensitive."
            "filtered on a name in another case",
            json!({ "filters": [{ "name": "name", "values": ["LISTING-BETA"] }] }),
            Vec::new(),
        ),
        (
            "filtered on the platform",
            json!({ "filters": [{ "name": "platform", "values": ["Windows"] }] }),
            vec![recipe_arn("listing-beta"), recipe_arn("listing-gamma")],
        ),
        (
            "filtered on the base image",
            json!({ "filters": [{ "name": "parentImage", "values": ["amazonlinux:latest"] }] }),
            vec![recipe_arn("listing-alpha"), recipe_arn("listing-gamma")],
        ),
        (
            "filtered on the container type",
            json!({ "filters": [{ "name": "containerType", "values": ["DOCKER"] }] }),
            every.clone(),
        ),
        (
            // Several filters hold TOGETHER: an entry has to satisfy every one of them.
            "filtered on the platform and the base image together",
            json!({
                "filters": [
                    { "name": "platform", "values": ["Windows"] },
                    { "name": "parentImage", "values": ["amazonlinux:latest"] },
                ],
            }),
            vec![recipe_arn("listing-gamma")],
        ),
        (
            "filtered on a value no recipe reports",
            json!({ "filters": [{ "name": "parentImage", "values": ["scratch"] }] }),
            Vec::new(),
        ),
    ];

    for (case, body, expected) in &rows {
        let (status, answer) = list_recipes(&router, body).await;
        let answer = assert_ok(case, status, answer);
        let listed = listed_arns(case, &answer);
        assert_eq!(
            listed, *expected,
            "case {case:?}: expected the page to report {expected:?}, got {listed:?}"
        );
        assert!(
            answer.get("nextToken").is_none(),
            "case {case:?}: expected no continuation token on a page that exhausts the listing, \
             got {answer}"
        );
        assert!(
            answer.get("requestId").is_some(),
            "case {case:?}: expected a requestId on the answer, got {answer}"
        );
    }
}

#[tokio::test]
async fn a_listed_entry_reports_the_same_record_a_read_of_the_recipe_reports() {
    let router = emulator();
    let created = given_recipes(&router).await;

    for (recipe, arn) in RECIPES.iter().zip(&created) {
        let case = recipe.name;
        let (status, answer) = list_recipes(
            &router,
            &json!({ "filters": [{ "name": "name", "values": [recipe.name] }] }),
        )
        .await;
        let answer = assert_ok(case, status, answer);
        let entries = answer
            .get("containerRecipeSummaryList")
            .and_then(Value::as_array)
            .unwrap_or_else(|| panic!("case {case:?}: expected a summary list in {answer}"));
        assert_eq!(
            entries.len(),
            1,
            "case {case:?}: expected exactly one entry, got {entries:?}"
        );
        let entry = &entries[0];

        let (status, read) = call(
            &router,
            "GET",
            &format!("/GetContainerRecipe?containerRecipeArn={arn}"),
            None,
        )
        .await;
        let read = assert_ok(case, status, read);
        let stored = read
            .get("containerRecipe")
            .unwrap_or_else(|| panic!("case {case:?}: expected a containerRecipe in {read}"));

        // Every member the summary shares with the read reports the SAME stored value.
        for member in ["arn", "name", "containerType", "platform", "owner", "parentImage",
            "dateCreated"]
        {
            let listed = text(case, entry, member);
            let reported = text(case, stored, member);
            assert_eq!(
                listed, reported,
                "case {case:?}: expected the listing's {member} to be {reported:?}, got \
                 {listed:?}"
            );
        }
    }
}

#[tokio::test]
async fn a_filter_naming_a_member_the_listing_does_not_filter_on_is_refused() {
    let router = emulator();
    given_recipes(&router).await;

    /// The sentence a filter name this listing does not serve is refused with: the member the
    /// value arrived in, then the names it admits, in the order this API's own refusal of
    /// this operation states them (`crate::state::CONTAINER_RECIPE_FILTER_NAMES`).
    const UNSUPPORTED: &str = "The value supplied for parameter 'filters' is not valid. Allowed \
                               filters for ListContainerRecipes are: name, platform, \
                               parentImage, containerType.";

    // (case, the filter name the request carried)
    let rows: &[(&str, &str)] = &[
        ("a member of the recipe the listing does not filter on", "description"),
        ("a member of another resource's listing", "version"),
        // The names are case-SENSITIVE, so the same name in another case is not one of them.
        ("a served name in another case", "Name"),
        ("a name nothing of this service carries", "notAMember"),
    ];

    for (case, name) in rows {
        let (status, refused) = list_recipes(
            &router,
            &json!({ "filters": [{ "name": name, "values": ["listing-alpha"] }] }),
        )
        .await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected HTTP 400, got {status} with {refused}"
        );
        let code = error_code(case, &refused);
        assert_eq!(
            code, INVALID_PARAMETER_VALUE,
            "case {case:?}: expected {INVALID_PARAMETER_VALUE}, got {code:?} with {refused}"
        );
        let message = error_message(case, &refused);
        assert_eq!(
            message, UNSUPPORTED,
            "case {case:?}: expected the message {UNSUPPORTED:?}, got {message:?}"
        );
    }
}

#[tokio::test]
async fn a_page_carries_at_most_the_requested_size_and_its_token_continues_that_listing() {
    let router = emulator();
    given_recipes(&router).await;

    // Walking the listing two entries at a time visits every recipe exactly once, in ARN
    // order, and the last page carries no token.
    let mut walked: Vec<String> = Vec::new();
    let mut token: Option<String> = None;
    for page in 0..RECIPES.len() + 1 {
        let case = format!("page {page}");
        let mut body = Map::new();
        body.insert("maxResults".to_string(), json!(2));
        if let Some(token) = &token {
            body.insert("nextToken".to_string(), json!(token));
        }
        let (status, answer) = list_recipes(&router, &Value::Object(body)).await;
        let answer = assert_ok(&case, status, answer);
        let listed = listed_arns(&case, &answer);
        assert!(
            listed.len() <= 2,
            "case {case:?}: expected at most 2 entries, got {listed:?}"
        );
        walked.extend(listed);
        token = answer
            .get("nextToken")
            .and_then(Value::as_str)
            .map(str::to_string);
        if token.is_none() {
            break;
        }
    }
    assert_eq!(
        walked,
        vec![
            recipe_arn("listing-alpha"),
            recipe_arn("listing-beta"),
            recipe_arn("listing-gamma"),
        ],
        "case \"walking the listing in pages\": expected every recipe exactly once in ARN \
         order, got {walked:?}"
    );
    assert!(
        token.is_none(),
        "case \"the last page\": expected no continuation token, got {token:?}"
    );

    // A token is issued FOR one listing: a token minted for the unfiltered listing is not a
    // value the filtered listing's `nextToken` admits, and neither is a value this service
    // never issued.
    let (status, answer) = list_recipes(&router, &json!({ "maxResults": 1 })).await;
    let answer = assert_ok("a first page to take a token from", status, answer);
    let issued = text("a first page to take a token from", &answer, "nextToken");

    // (case, the body carrying the token)
    let rows: Vec<(&str, Value)> = vec![
        (
            "a token of the unfiltered listing spent on a filtered one",
            json!({
                "maxResults": 1,
                "nextToken": issued,
                "filters": [{ "name": "platform", "values": ["Windows"] }],
            }),
        ),
        (
            "a token this service never issued",
            json!({ "maxResults": 1, "nextToken": "not-a-token-this-service-minted" }),
        ),
    ];
    for (case, body) in &rows {
        let (status, refused) = list_recipes(&router, body).await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected HTTP 400, got {status} with {refused}"
        );
        let code = error_code(case, &refused);
        assert_eq!(
            code, INVALID_PARAMETER_VALUE,
            "case {case:?}: expected {INVALID_PARAMETER_VALUE}, got {code:?} with {refused}"
        );
        let message = error_message(case, &refused);
        assert_eq!(
            message,
            "The value supplied for parameter 'nextToken' is not valid. The provided token does \
             not meet the required format.",
            "case {case:?}: got {message:?}"
        );
    }
}

/// The name every version below is created under.
const VERSIONED_NAME: &str = "listing-versioned";

/// The versions of [`VERSIONED_NAME`] the store below holds. Chosen so the ARN order the store
/// is keyed by is unambiguous, and so the set spans a patch bump and a major bump.
const VERSIONS: &[&str] = &["1.0.0", "1.0.1", "2.0.0"];

/// A `CreateContainerRecipe` body for one version of `name`.
fn versioned_recipe_body(name: &str, version: &str) -> Value {
    json!({
        "name": name,
        "semanticVersion": version,
        "containerType": "DOCKER",
        "parentImage": "amazonlinux:latest",
        "platformOverride": "Linux",
        "clientToken": format!("{name}-{version}"),
        "dockerfileTemplateData": INLINE_TEMPLATE,
        "targetRepository": { "service": "ECR", "repositoryName": "team-a/my-repo" },
    })
}

/// The ARN the `version` build of the recipe named `name` carries.
fn versioned_arn(name: &str, version: &str) -> String {
    format!("arn:aws:imagebuilder:{REGION}:{ACCOUNT}:container-recipe/{name}/{version}")
}

/// Walk the WHOLE listing `page_size` entries at a time, answering with every ARN it reports in
/// the order the pages reported them. `at_most` bounds how many entries the listing can hold, so
/// a listing that never stops handing out tokens fails the case instead of looping forever.
async fn walk_in_pages(
    router: &MultiServiceRouter,
    case: &str,
    page_size: u64,
    at_most: usize,
) -> Vec<String> {
    let mut walked: Vec<String> = Vec::new();
    let mut token: Option<String> = None;
    for page in 0..=at_most {
        let page_case = format!("{case}, page {page}");
        let mut body = Map::new();
        body.insert("maxResults".to_string(), json!(page_size));
        if let Some(token) = &token {
            body.insert("nextToken".to_string(), json!(token));
        }
        let (status, answer) = list_recipes(router, &Value::Object(body)).await;
        let answer = assert_ok(&page_case, status, answer);
        let listed = listed_arns(&page_case, &answer);
        assert!(
            listed.len() as u64 <= page_size,
            "case {page_case:?}: expected at most {page_size} entries, got {listed:?}"
        );
        walked.extend(listed);
        token = answer
            .get("nextToken")
            .and_then(Value::as_str)
            .map(str::to_string);
        if token.is_none() {
            return walked;
        }
    }
    panic!(
        "case {case:?}: expected the listing to run out within {at_most} pages of {page_size}, \
         got {walked:?} and still a token {token:?}"
    );
}

#[tokio::test]
async fn the_listing_reports_each_stored_version_once_and_drops_a_deleted_one() {
    let router = emulator();
    for version in VERSIONS {
        let case = format!("create {VERSIONED_NAME} {version}");
        let (status, answer) = call(
            &router,
            "PUT",
            "/CreateContainerRecipe",
            Some(&versioned_recipe_body(VERSIONED_NAME, version)),
        )
        .await;
        let answer = assert_ok(&case, status, answer);
        let created = text(&case, &answer, "containerRecipeArn");
        let expected = versioned_arn(VERSIONED_NAME, version);
        assert_eq!(
            created, expected,
            "case {case:?}: expected the create to report {expected:?}, got {created:?}"
        );
    }

    // Every version of the name is its own stored recipe, so the listing reports each of them
    // exactly once, in the ARN order the store is keyed by. Walking the listing one entry at a
    // time reports the same entries in the same order as the unpaged listing.
    let every: Vec<String> = VERSIONS
        .iter()
        .map(|version| versioned_arn(VERSIONED_NAME, version))
        .collect();

    // (case, how many entries a page may carry — `None` for an unpaged listing)
    let sizes: &[(&str, Option<u64>)] = &[
        ("the unpaged listing", None),
        ("one entry a page", Some(1)),
        ("two entries a page", Some(2)),
        ("a page wider than the listing", Some(25)),
    ];
    for (case, page_size) in sizes {
        let listed = match page_size {
            None => {
                let (status, answer) = list_recipes(&router, &json!({})).await;
                let answer = assert_ok(case, status, answer);
                listed_arns(case, &answer)
            }
            Some(size) => walk_in_pages(&router, case, *size, every.len()).await,
        };
        assert_eq!(
            listed, every,
            "case {case:?}: expected every stored version exactly once as {every:?}, got \
             {listed:?}"
        );
    }

    // Deleting one version removes THAT version from the listing and leaves the others where
    // they were: the listing reports what the store holds, not what was ever created.
    let dropped = versioned_arn(VERSIONED_NAME, VERSIONS[1]);
    let (status, answer) = call(
        &router,
        "DELETE",
        &format!("/DeleteContainerRecipe?containerRecipeArn={dropped}"),
        None,
    )
    .await;
    assert_ok("delete the middle version", status, answer);

    let remaining: Vec<String> = every
        .iter()
        .filter(|arn| **arn != dropped)
        .cloned()
        .collect();
    for (case, page_size) in sizes {
        let case = format!("{case}, after the delete");
        let listed = match page_size {
            None => {
                let (status, answer) = list_recipes(&router, &json!({})).await;
                let answer = assert_ok(&case, status, answer);
                listed_arns(&case, &answer)
            }
            Some(size) => walk_in_pages(&router, &case, *size, every.len()).await,
        };
        assert_eq!(
            listed, remaining,
            "case {case:?}: expected the deleted version to be gone, leaving {remaining:?}, got \
             {listed:?}"
        );
    }

    // The deleted version is gone from the resource too, not just from the listing.
    let (status, read) = call(
        &router,
        "GET",
        &format!("/GetContainerRecipe?containerRecipeArn={dropped}"),
        None,
    )
    .await;
    assert_eq!(
        status, 404,
        "case \"reading the deleted version\": expected HTTP 404, got {status} with {read}"
    );
}
