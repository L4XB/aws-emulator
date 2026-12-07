// SPDX-License-Identifier: CC0-1.0

//! End-to-end cover for `SendProjectSessionAction`: the recipe step it performs in an
//! open interactive session, the action id it answers, and the two refusals — a project
//! that does not exist, and a project that holds no open session.
//!
//! The rules pinned here: the operation "performs a recipe step within an interactive
//! DataBrew session that's currently open" (model: `smithy_query(query="operation",
//! operation="SendProjectSessionAction")` — `PUT /projects/{Name}/sendProjectSessionAction`,
//! with `ConflictException`, `ResourceNotFoundException` and `ValidationException`
//! modelled), so both halves must resolve before anything is applied: a `Name` that
//! resolves to no project is refused 404 `ResourceNotFoundException` and a project nobody
//! has opened a session on is refused 409 `ConflictException` stating that the project is
//! closed, neither of them touching the recipe the project develops. An action performed
//! in an open session appends its step to that recipe's `LATEST_WORKING` draft and carries
//! an action id of its own, while one that asks for a PREVIEW applies nothing — "if true,
//! the result of the recipe step will be returned, but not applied" (model:
//! `SendProjectSessionActionRequest$Preview`).
//!
//! The tables span what those rules generalise over rather than one recorded request:
//! every form a project name takes, every shape a project can be in when an action
//! arrives, every way a project name can fail to resolve, and the steps an action carries.
//!
//! Every case drives the real wire path (`MultiServiceRouter::dispatch` with a restJson1
//! request), so what is asserted is the HTTP status, the error code and the JSON body a
//! client sees, read back through `DescribeRecipe`.

use serde_json::{json, Value};

use crate::databrew_harness::{
    create_project, describe_working_recipe, label, seed_dataset_and_recipe, Emulator, Reply,
    ROLE_ARN,
};

/// `SendProjectSessionAction`: `PUT /projects/{Name}/sendProjectSessionAction`. `Name` is
/// an `@httpLabel`, so it travels in the URI and the body carries the rest.
async fn send_session_action(emulator: &Emulator, name: &str, body: Value) -> Reply {
    emulator
        .call(
            "PUT",
            &format!("/projects/{}/sendProjectSessionAction", label(name)),
            Some(body),
        )
        .await
}

/// `StartProjectSession`: `PUT /projects/{Name}/startProjectSession`, which is what opens
/// the session an action is performed in.
async fn start_project_session(emulator: &Emulator, name: &str) -> Reply {
    emulator
        .call(
            "PUT",
            &format!("/projects/{}/startProjectSession", label(name)),
            Some(json!({})),
        )
        .await
}

/// One recipe step, as `RecipeStep` carries it: an action naming an operation and the
/// parameters it takes.
fn recipe_step(operation: &str, column: &str) -> Value {
    json!({"Action": {"Operation": operation, "Parameters": {"sourceColumn": column}}})
}

/// The `Operation` of each step a recipe's working draft holds, in order.
fn step_operations(reply: &Reply) -> Vec<String> {
    reply
        .member("Steps")
        .as_array()
        .map(|steps| {
            steps
                .iter()
                .map(|step| {
                    step.pointer("/Action/Operation")
                        .and_then(Value::as_str)
                        .unwrap_or_default()
                        .to_string()
                })
                .collect()
        })
        .unwrap_or_default()
}

/// Create one project of `name` against a dataset and a recipe of its own, carrying the
/// `Sample` and `Tags` the row asks for, and answer the recipe it develops.
async fn given_project(
    emulator: &Emulator,
    name: &str,
    suffix: &str,
    sample: Option<Value>,
    tags: Option<Value>,
) -> String {
    let (dataset, recipe) = seed_dataset_and_recipe(emulator, suffix).await;
    let mut body = json!({
        "Name": name,
        "DatasetName": dataset,
        "RecipeName": recipe,
        "RoleArn": ROLE_ARN,
    });
    if let Some(sample) = sample {
        body["Sample"] = sample;
    }
    if let Some(tags) = tags {
        body["Tags"] = tags;
    }
    let created = create_project(emulator, body).await;
    assert_eq!(
        created.status, 200,
        "the project {name:?} an action is sent to must be created, got {} {:?}",
        created.status, created.body
    );
    recipe
}

/// The one step every created recipe carries, which is what the draft holds before any
/// action is performed (`seed_dataset_and_recipe` in the shared harness).
const SEEDED_STEP: &str = "UPPER_CASE";

/// One row of the closed-project table: the project an action is sent to and the shape of
/// its definition.
struct ClosedCase {
    /// What this row varies, named in every assertion.
    case: &'static str,
    /// The project's name, which is also the label the action travels under.
    name: &'static str,
    /// The `Sample` the project is created with, if any.
    sample: Option<Value>,
    /// The `Tags` the project is created with, if any.
    tags: Option<Value>,
    /// The body the action carries beside its `Name`.
    action: Value,
}

/// An action is performed in a session that is currently open, so a project nobody has
/// opened a session on is refused 409 `ConflictException` stating that the project was
/// closed — and the refusal changes nothing: the recipe the project develops still holds
/// the steps it held, and the same step is still accepted by `UpdateRecipe`.
///
/// The rows differ along the form of the project's name, the shape of its definition and
/// what the action carries (a step, a step with a view frame, a preview, no step at all).
#[tokio::test]
async fn an_action_on_a_project_with_no_open_session_is_refused() {
    let cases = [
        ClosedCase {
            case: "a plain name, a step and a client session id",
            name: "plain",
            sample: None,
            tags: None,
            action: json!({"ClientSessionId": "c0ffee42",
                           "RecipeStep": recipe_step("LOWER_CASE", "name")}),
        },
        ClosedCase {
            case: "a hyphenated name, a step and a view frame",
            name: "with-hyphen",
            sample: Some(json!({"Size": 1, "Type": "LAST_N"})),
            tags: None,
            action: json!({"ClientSessionId": "session-1",
                           "RecipeStep": recipe_step("UPPER_CASE", "name"),
                           "ViewFrame": {"StartColumnIndex": 0, "ColumnRange": 2}}),
        },
        ClosedCase {
            case: "a name with a space and a preview",
            name: "with space",
            sample: None,
            tags: Some(json!({"team": "data"})),
            action: json!({"ClientSessionId": "c0ffee42", "Preview": true,
                           "RecipeStep": recipe_step("DELETE", "name")}),
        },
        ClosedCase {
            case: "a name with a period and an action carrying no step",
            name: "with.period",
            sample: Some(json!({"Type": "FIRST_N"})),
            tags: None,
            action: json!({"ClientSessionId": "c0ffee42"}),
        },
        ClosedCase {
            case: "a mixed-case name and a step with a step index",
            name: "MiXeD123",
            sample: None,
            tags: None,
            action: json!({"StepIndex": 0, "RecipeStep": recipe_step("LOWER_CASE", "name")}),
        },
    ];

    let emulator = Emulator::new();
    for (index, row) in cases.into_iter().enumerate() {
        let ClosedCase {
            case,
            name,
            sample,
            tags,
            action,
        } = row;
        let recipe = given_project(&emulator, name, &index.to_string(), sample, tags).await;

        let refused = send_session_action(&emulator, name, action).await;
        assert_eq!(
            refused.status, 409,
            "case {case:?}: expected 409, got {} {:?}",
            refused.status, refused.body
        );
        assert_eq!(
            refused.error_type.as_deref(),
            Some("ConflictException"),
            "case {case:?}: expected ConflictException, got {:?}",
            refused.error_type
        );
        assert_eq!(
            refused.error_message(),
            format!("The project {name} was closed."),
            "case {case:?}: unexpected message, got {:?}",
            refused.body
        );
        assert!(
            refused.is_absent("ActionId"),
            "case {case:?}: a refused action must carry no ActionId, got {:?}",
            refused.body["ActionId"]
        );

        // The refusal left the recipe the project develops exactly as it was.
        let draft = describe_working_recipe(&emulator, &recipe).await;
        assert_eq!(
            step_operations(&draft),
            vec![SEEDED_STEP.to_string()],
            "case {case:?}: the refused action must leave the working recipe alone"
        );
        // And the same step is still accepted by the operation that does write the draft.
        let updated = emulator
            .call(
                "PUT",
                &format!("/recipes/{}", label(&recipe)),
                Some(json!({"Steps": [recipe_step(SEEDED_STEP, "name"),
                                      recipe_step("LOWER_CASE", "name")]})),
            )
            .await;
        assert_eq!(
            updated.status, 200,
            "case {case:?}: UpdateRecipe must still accept the step, got {} {:?}",
            updated.status, updated.body
        );
    }
}

/// An action is performed ON a project, so a `Name` that resolves to no project is refused
/// 404 `ResourceNotFoundException` in the sentence every project lookup words a missing
/// project with, and nothing is stored for it.
///
/// The rows differ along the way the name fails to resolve: never created, removed by a
/// delete, removed while it held a session, and names that belong to resources of other
/// kinds.
#[tokio::test]
async fn an_action_on_a_project_that_does_not_resolve_is_refused() {
    let emulator = Emulator::new();

    given_project(&emulator, "deleted-project", "deleted", None, None).await;
    assert_eq!(
        emulator
            .call("DELETE", "/projects/deleted-project", None)
            .await
            .status,
        200,
        "the project the delete removes must be deleted"
    );
    given_project(&emulator, "deleted-open", "deleted-open", None, None).await;
    assert_eq!(
        start_project_session(&emulator, "deleted-open").await.status,
        200,
        "the session on the project the delete removes must open first"
    );
    assert_eq!(
        emulator
            .call("DELETE", "/projects/deleted-open", None)
            .await
            .status,
        200,
        "a project with an open session must still delete"
    );
    // A dataset and a recipe exist under these names; neither is a project.
    let (dataset, recipe) = seed_dataset_and_recipe(&emulator, "other-kinds").await;

    let cases = [
        ("a project nobody created", "ghost".to_string()),
        ("a project a delete removed", "deleted-project".to_string()),
        (
            "a project a delete removed while a session was open on it",
            "deleted-open".to_string(),
        ),
        ("a dataset's name", dataset),
        ("a recipe's name", recipe.clone()),
    ];

    for (case, name) in cases {
        for (shape, action) in [
            (
                "a step and a client session id",
                json!({"ClientSessionId": "c0ffee42",
                       "RecipeStep": recipe_step("LOWER_CASE", "name")}),
            ),
            (
                "a preview",
                json!({"Preview": true, "RecipeStep": recipe_step("UPPER_CASE", "name")}),
            ),
            ("no step at all", json!({})),
        ] {
            let refused = send_session_action(&emulator, &name, action).await;
            assert_eq!(
                refused.status, 404,
                "case {case:?} ({shape}): expected 404, got {} {:?}",
                refused.status, refused.body
            );
            assert_eq!(
                refused.error_type.as_deref(),
                Some("ResourceNotFoundException"),
                "case {case:?} ({shape}): expected ResourceNotFoundException, got {:?}",
                refused.error_type
            );
            assert_eq!(
                refused.error_message(),
                format!("The project {name} wasn't found."),
                "case {case:?} ({shape}): unexpected message, got {:?}",
                refused.body
            );
            assert!(
                refused.is_absent("ActionId"),
                "case {case:?} ({shape}): a refused action must carry no ActionId, got {:?}",
                refused.body["ActionId"]
            );
        }
    }

    // The recipe whose name was tried as a project's was not touched by any of them.
    assert_eq!(
        step_operations(&describe_working_recipe(&emulator, &recipe).await),
        vec![SEEDED_STEP.to_string()],
        "case \"a recipe's name\": a refused action must leave that recipe alone"
    );
}

/// An action performed in an open session appends its step to the recipe the project
/// develops, so a later read of that recipe's working draft serves it as the draft's last
/// step; every action on the project answers an id of its own, and an action that asks for
/// a preview — or carries no step — applies nothing.
///
/// The rows differ along the step performed and whether the action asked for a preview, so
/// the draft a read serves afterwards is the sequence of the steps that were APPLIED.
#[tokio::test]
async fn an_action_in_an_open_session_applies_its_step_to_the_working_recipe() {
    let emulator = Emulator::new();
    let name = "open-project";
    let recipe = given_project(&emulator, name, "open", None, None).await;
    let opened = start_project_session(&emulator, name).await;
    assert_eq!(
        opened.status, 200,
        "the session the actions are performed in must open, got {} {:?}",
        opened.status, opened.body
    );
    let session_id = opened.text("ClientSessionId");

    // Each row: what the action carries, and whether its step is applied.
    let cases = [
        (
            "a step performed in the session",
            json!({"ClientSessionId": session_id, "RecipeStep": recipe_step("LOWER_CASE", "name")}),
            Some("LOWER_CASE"),
        ),
        (
            "a second step, with a view frame",
            json!({"ClientSessionId": session_id,
                   "RecipeStep": recipe_step("DELETE", "name"),
                   "ViewFrame": {"StartColumnIndex": 0}}),
            Some("DELETE"),
        ),
        (
            "a preview, which is returned but not applied",
            json!({"ClientSessionId": session_id, "Preview": true,
                   "RecipeStep": recipe_step("UPPER_CASE", "name")}),
            None,
        ),
        (
            "an action carrying no step",
            json!({"ClientSessionId": session_id}),
            None,
        ),
        (
            "a step sent with no client session id",
            json!({"RecipeStep": recipe_step("RENAME", "name")}),
            Some("RENAME"),
        ),
    ];

    let mut applied = vec![SEEDED_STEP.to_string()];
    let mut action_ids: Vec<i64> = Vec::new();
    for (case, action, step) in cases {
        let performed = send_session_action(&emulator, name, action).await;
        assert_eq!(
            performed.status, 200,
            "case {case:?}: expected 200, got {} {:?}",
            performed.status, performed.body
        );
        assert_eq!(
            performed.text("Name"),
            name,
            "case {case:?}: the action must name the project it affected, got {:?}",
            performed.body
        );
        let action_id = performed.member("ActionId").as_i64().unwrap_or_default();
        assert!(
            action_id > 0,
            "case {case:?}: expected an ActionId identifying the action, got {:?}",
            performed.body["ActionId"]
        );
        assert!(
            !action_ids.contains(&action_id),
            "case {case:?}: every action must get an id of its own, got {action_id} again"
        );
        action_ids.push(action_id);

        if let Some(step) = step {
            applied.push(step.to_string());
        }
        let draft = describe_working_recipe(&emulator, &recipe).await;
        assert_eq!(
            step_operations(&draft),
            applied,
            "case {case:?}: unexpected working draft, got {:?}",
            draft.body["Steps"]
        );
    }

    // A session taken over continues the project's action count, and the step it performs
    // lands on the same draft.
    let taken = emulator
        .call(
            "PUT",
            &format!("/projects/{}/startProjectSession", label(name)),
            Some(json!({"AssumeControl": true})),
        )
        .await;
    assert_eq!(
        taken.status, 200,
        "case \"a session taken over\": the replacing session must open, got {} {:?}",
        taken.status, taken.body
    );
    let after_takeover = send_session_action(
        &emulator,
        name,
        json!({"ClientSessionId": taken.text("ClientSessionId"),
               "RecipeStep": recipe_step("UPPER_CASE", "name")}),
    )
    .await;
    assert_eq!(
        after_takeover.status, 200,
        "case \"a session taken over\": expected 200, got {} {:?}",
        after_takeover.status, after_takeover.body
    );
    let taken_action_id = after_takeover
        .member("ActionId")
        .as_i64()
        .unwrap_or_default();
    assert!(
        !action_ids.contains(&taken_action_id),
        "case \"a session taken over\": the id must still identify one action of the project, got \
         {taken_action_id} again"
    );
    applied.push("UPPER_CASE".to_string());
    assert_eq!(
        step_operations(&describe_working_recipe(&emulator, &recipe).await),
        applied,
        "case \"a session taken over\": the action must apply its step to the same draft"
    );

    // The draft the actions wrote is the draft `UpdateRecipe` writes, so the recipe
    // reports the modification the actions made.
    let draft = describe_working_recipe(&emulator, &recipe).await;
    assert!(
        draft.body["LastModifiedDate"].as_f64().unwrap_or_default() > 0.0,
        "the actions must stamp the draft's last-modified date, got {:?}",
        draft.body["LastModifiedDate"]
    );
}

/// The most steps a recipe's working draft is grown to one action at a time
/// (`MAX_WORKING_STEPS` in `src/state.rs`, the number of steps a run applies).
const MAX_WORKING_STEPS: usize = 100;

/// A session action appends one step per request, so the draft it grows carries a ceiling:
/// the action that would take it past the number of steps a run applies is refused 400
/// `ValidationException` and appends nothing, while every action up to the ceiling is
/// admitted.
///
/// The rows are the boundary the ceiling is: the last step that fits, the first one that
/// does not, and a further attempt after it — plus a preview, which applies nothing and is
/// therefore not bounded by it.
#[tokio::test]
async fn an_action_past_the_step_ceiling_is_refused_and_appends_nothing() {
    let emulator = Emulator::new();
    let name = "filling-project";
    let recipe = given_project(&emulator, name, "filling", None, None).await;
    assert_eq!(
        start_project_session(&emulator, name).await.status,
        200,
        "the session the actions are performed in must open"
    );

    // The draft is filled to one step short of the ceiling through the operation that
    // writes the whole list, so this case drives the boundary rather than the fill.
    let steps: Vec<Value> = (0..MAX_WORKING_STEPS - 1)
        .map(|_| recipe_step("UPPER_CASE", "name"))
        .collect();
    let filled = emulator
        .call(
            "PUT",
            &format!("/recipes/{}", label(&recipe)),
            Some(json!({"Steps": steps})),
        )
        .await;
    assert_eq!(
        filled.status, 200,
        "the draft must be filled to one step short of the ceiling, got {} {:?}",
        filled.status, filled.body
    );

    let action = json!({"RecipeStep": recipe_step("LOWER_CASE", "name")});
    // The last step that fits.
    let admitted = send_session_action(&emulator, name, action.clone()).await;
    assert_eq!(
        admitted.status, 200,
        "case \"the last step that fits\": expected 200, got {} {:?}",
        admitted.status, admitted.body
    );
    let at_ceiling = step_operations(&describe_working_recipe(&emulator, &recipe).await);
    assert_eq!(
        at_ceiling.len(),
        MAX_WORKING_STEPS,
        "case \"the last step that fits\": the draft must hold the ceiling's worth of steps"
    );

    // The first one past it, and a further attempt after that: both refused, and the draft
    // is left exactly at the ceiling.
    for case in ["the first step past the ceiling", "a further attempt after it"] {
        let refused = send_session_action(&emulator, name, action.clone()).await;
        assert_eq!(
            refused.status, 400,
            "case {case:?}: expected 400, got {} {:?}",
            refused.status, refused.body
        );
        assert_eq!(
            refused.error_type.as_deref(),
            Some("ValidationException"),
            "case {case:?}: expected ValidationException, got {:?}",
            refused.error_type
        );
        assert!(
            refused.is_absent("ActionId"),
            "case {case:?}: a refused action must carry no ActionId, got {:?}",
            refused.body["ActionId"]
        );
        assert_eq!(
            step_operations(&describe_working_recipe(&emulator, &recipe).await),
            at_ceiling,
            "case {case:?}: the refused action must append nothing"
        );
    }

    // A preview applies no step, so the ceiling does not refuse it.
    let previewed = send_session_action(
        &emulator,
        name,
        json!({"Preview": true, "RecipeStep": recipe_step("LOWER_CASE", "name")}),
    )
    .await;
    assert_eq!(
        previewed.status, 200,
        "case \"a preview at the ceiling\": expected 200, got {} {:?}",
        previewed.status, previewed.body
    );
    assert_eq!(
        step_operations(&describe_working_recipe(&emulator, &recipe).await),
        at_ceiling,
        "case \"a preview at the ceiling\": a preview must append nothing"
    );
}
