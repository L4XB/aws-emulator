// SPDX-License-Identifier: CC0-1.0

//! The refusal a function whose LAYERS overrun the unzipped deployment budget is answered
//! with.
//!
//! RULE: the budget `AccountLimit$CodeSizeUnzipped` states ("the maximum size of your
//! function's code and layers when they're extracted") is measured over the whole execution
//! environment — the function's own package together with every layer mounted into it — so a
//! write that would leave that sum ABOVE the budget is refused with
//! `InvalidParameterValueException` (client, 400) and nothing of the function changes; a sum
//! at or under the budget is accepted. WHICH sentence states the refusal is which half
//! overran: layers that overrun the budget on their own are refused for the budget they
//! consumed, while layers that fit and a package that pushes the sum past the budget are
//! refused for the COMBINED measurement, which names the size the environment expands to. It
//! binds both writes that
//! attach layers to a function: `CreateFunction` (`POST /2015-03-31/functions`) and
//! `UpdateFunctionConfiguration` (`PUT /2015-03-31/functions/{FunctionName}/configuration`),
//! which model `CreateFunctionRequest$Layers` / `UpdateFunctionConfigurationRequest$Layers`
//! and that same error.
//!
//! The rows span what the rule generalises over: how the sum is made up (one layer, two
//! layers each of which fits on its own, a layer list the function's own package pushes
//! over), WHICH half overruns the budget — the layers alone, or only the two together, which
//! is what the two sentences tell apart — and where the sum falls against the budget: well
//! under it, exactly on it, one byte past it by each of the two routes, and a good way past
//! it. The published bound is a row of its own in both directions, because the sentence
//! refuses a sum that is MORE than the budget rather than one that reaches it.
//!
//! Every archive is written in memory from entries of zeros, so an archive that expands to a
//! quarter of a gigabyte is a few hundred kilobytes on the wire. The expanded sizes are read
//! off the archives' own directories, so nothing here depends on how well they compress.

use std::sync::Arc;

use serde_json::{json, Value};
use service_com_amazonaws_lambda_awsgirapiservice::state::CODE_SIZE_UNZIPPED_LIMIT;
use smithy_server_runtime::MultiServiceRouter;

use crate::function_lifecycle::{
    create_function, json_call, make_update_due, router_on, zip_file, Answer, ACCOUNT, REGION,
    ROLE,
};
// The one writer of an archive that EXPANDS to a stated size, exported by the suite that
// first needed it rather than written again here.
use crate::package_unzipped_ceiling::archive_expanding_to;

/// The modelled 400 a `Layers` list Lambda will not attach is refused with.
const INVALID_PARAMETER: &str = "InvalidParameterValueException";

/// The budget, halved: two layers of this size each fit on their own and do not fit
/// together, which is the shape a function that attaches one layer too many has.
const HALF_THE_BUDGET: i64 = CODE_SIZE_UNZIPPED_LIMIT / 2;

/// What the small layer and the small package each expand to — a size far enough under the
/// budget that a row carrying it is about the layers and not about the package.
const SMALL: i64 = 4 * 1024;

/// The sentence a function whose LAYERS alone overrun the budget is refused with: the
/// published quota the service enforces, and nothing else — the mounted layers have taken
/// the whole budget, so there is no room left to report.
fn layers_over_the_budget_message() -> String {
    format!("Layers consume more than the available size of {CODE_SIZE_UNZIPPED_LIMIT} bytes")
}

/// The sentence a function whose package and layers TOGETHER overrun the budget is refused
/// with: the published quota, and the size the environment measured to.
///
/// `actual` is the sum the row builds — the package the function carries plus every layer it
/// attaches — so each row states the figure its own environment expands to rather than one
/// taken from a recorded run.
fn combined_over_the_budget_message(actual: i64) -> String {
    format!(
        "Function code combined with layers exceeds the maximum allowed size of \
         {CODE_SIZE_UNZIPPED_LIMIT} bytes. The actual size is {actual} bytes."
    )
}

/// Which of the two sentences a row whose environment overruns the budget is refused with:
/// the layers-only one when the mounted layers overrun it on their own, and the combined one
/// — which names the measured sum — when they fit and the package pushes the sum past it.
fn expected_message(mounted: i64, actual: i64) -> String {
    if mounted > CODE_SIZE_UNZIPPED_LIMIT {
        layers_over_the_budget_message()
    } else {
        combined_over_the_budget_message(actual)
    }
}

/// The body of an answer, for a failure message.
fn body_text(answer: &Answer) -> String {
    String::from_utf8_lossy(&answer.body).to_string()
}

/// The `message` of a wire error, however the protocol spells the member.
fn message_of(answer: &Answer) -> String {
    answer
        .string("message")
        .or_else(|| answer.string("Message"))
        .unwrap_or_default()
}

/// The ARN version `version` of the layer `name` carries.
fn layer_version_arn(name: &str, version: i64) -> String {
    format!("arn:aws:lambda:{REGION}:{ACCOUNT}:layer:{name}:{version}")
}

/// `PublishLayerVersion` of one archive, asserting the version it minted and answering its
/// `LayerVersionArn`.
async fn publish_layer(router: &MultiServiceRouter, name: &str, archive: &[u8]) -> String {
    let answered = json_call(
        router,
        "POST",
        &format!("/2018-10-31/layers/{name}/versions"),
        &json!({ "Content": { "ZipFile": zip_file(archive) } }),
    )
    .await;
    assert_eq!(
        answered.status,
        201,
        "setup {name:?}: expected 201 from PublishLayerVersion, got {} {}",
        answered.status,
        body_text(&answered)
    );
    let arn = answered.string("LayerVersionArn").unwrap_or_default();
    let expected = layer_version_arn(name, 1);
    assert_eq!(
        arn, expected,
        "setup {name:?}: expected the layer version ARN {expected:?}, got {arn:?}"
    );
    arn
}

/// `CreateFunction` with one deployment package and one `Layers` list.
async fn create_with(
    router: &MultiServiceRouter,
    name: &str,
    package: &[u8],
    layers: &[String],
) -> Answer {
    create_function(
        router,
        &json!({
            "FunctionName": name,
            "Role": ROLE,
            "Runtime": "python3.12",
            "Handler": "index.handler",
            "Code": { "ZipFile": zip_file(package) },
            "Layers": layers,
        }),
    )
    .await
}

/// `UpdateFunctionConfiguration` with one `Layers` list.
async fn update_layers(
    router: &MultiServiceRouter,
    name: &str,
    layers: &[String],
) -> Answer {
    json_call(
        router,
        "PUT",
        &format!("/2015-03-31/functions/{name}/configuration"),
        &json!({ "Layers": layers }),
    )
    .await
}

/// `GetFunctionConfiguration` on one function name.
async fn read_configuration(router: &MultiServiceRouter, name: &str) -> Answer {
    json_call(
        router,
        "GET",
        &format!("/2015-03-31/functions/{name}/configuration"),
        &Value::Null,
    )
    .await
}

/// The `Arn` of every layer `GetFunctionConfiguration` reports for one function, which is
/// what a refused write must have left alone.
async fn attached_layers(router: &MultiServiceRouter, case: &str, name: &str) -> Vec<String> {
    let answered = read_configuration(router, name).await;
    assert_eq!(
        answered.status,
        200,
        "case {case:?}: expected 200 from GetFunctionConfiguration, got {} {}",
        answered.status,
        body_text(&answered)
    );
    answered
        .json()
        .get("Layers")
        .and_then(Value::as_array)
        .map(|entries| {
            entries
                .iter()
                .filter_map(|entry| entry.get("Arn").and_then(Value::as_str))
                .map(str::to_string)
                .collect()
        })
        .unwrap_or_default()
}

/// Assert `answered` is the refusal the environment a row builds gets: the layers-only
/// sentence when the mounted layers `mounted` overrun the budget alone, and the combined one
/// naming the sum `actual` otherwise.
fn assert_over_the_budget(
    case: &str,
    operation: &str,
    answered: &Answer,
    mounted: i64,
    actual: i64,
) {
    assert_eq!(
        (answered.status, answered.error_code()),
        (400, INVALID_PARAMETER.to_string()),
        "case {case:?} ({operation}): expected 400 {INVALID_PARAMETER}, got {} {}",
        answered.status,
        body_text(answered)
    );
    let expected = expected_message(mounted, actual);
    let reported = message_of(answered);
    assert_eq!(
        reported, expected,
        "case {case:?} ({operation}): expected the message {expected:?}, got {reported:?}"
    );
}

/// One row: the package the function carries, the layers a write attaches to it, and whether
/// the sum of the two is inside the budget.
struct Row {
    /// The case name, stated in every assertion.
    case: &'static str,
    /// Which function name the row's writes are made under.
    name: &'static str,
    /// How many bytes the function's own package expands to.
    package_expands_to: i64,
    /// Which published layers the row attaches, by their index in the setup below.
    layers: Vec<usize>,
    /// Whether a write naming them is accepted.
    accepted: bool,
}

/// How many bytes the LAYERS one row attaches expand to, which is the half the layers-only
/// refusal is about.
///
/// Each archive is written to declare exactly the size it is asked for
/// ([`archive_expanding_to`]), so the sum is the one the service measures off the stored
/// archives.
fn mounted_bytes(layers: &[usize], sizes: &[i64]) -> i64 {
    layers.iter().fold(0, |sum, index| sum + sizes[*index])
}

/// How many bytes the environment one row builds expands to: the package it carries plus
/// every layer it attaches, which is the sum the combined refusal reports.
fn expands_to(package_expands_to: i64, layers: &[usize], sizes: &[i64]) -> i64 {
    package_expands_to + mounted_bytes(layers, sizes)
}

/// RULE: a write that would leave a function's package and layers expanding to more than the
/// published budget is refused, on both operations that attach layers, and changes nothing; a
/// sum at or under the budget is accepted. WHICH sentence it is refused with is which half
/// overran: the layers-only one when the mounted layers overrun the budget on their own, and
/// the combined one — naming the size the environment measured to — when they fit and the
/// package pushes the sum past it.
#[tokio::test]
async fn a_layer_list_past_the_unzipped_budget_is_refused_naming_the_budget() {
    let engine = Arc::new(engine::InMemoryEngine::new());
    let router = router_on(&engine);

    // The layers the rows attach. The two halves are the same archive published under two
    // names: each fits the budget on its own and the two together fill it exactly, which is
    // what makes the pair the boundary and anything beside them the overrun.
    let half = archive_expanding_to(HALF_THE_BUDGET);
    let published = [
        publish_layer(&router, "budget-half-a", &half).await,
        publish_layer(&router, "budget-half-b", &half).await,
        publish_layer(&router, "budget-one-byte", &archive_expanding_to(1)).await,
        publish_layer(&router, "budget-small", &archive_expanding_to(SMALL)).await,
    ];
    // What each of those layers expands to, in the same order, which is what the refusal's
    // actual-size clause sums.
    let layer_sizes = [HALF_THE_BUDGET, HALF_THE_BUDGET, 1, SMALL];

    let rows = vec![
        Row {
            case: "one small layer, far inside the budget",
            name: "budget-inside",
            package_expands_to: SMALL,
            layers: vec![3],
            accepted: true,
        },
        Row {
            case: "two layers filling the budget exactly",
            name: "budget-exactly",
            package_expands_to: 0,
            layers: vec![0, 1],
            accepted: true,
        },
        Row {
            case: "two layers and one byte past the budget",
            name: "budget-one-byte-past",
            package_expands_to: 0,
            layers: vec![0, 1, 2],
            accepted: false,
        },
        // The same total one byte past the budget, reached the OTHER way: the layers fit and
        // the package is what pushes the sum past it, which is the combined reading. The pair
        // is what tells the two sentences apart, since neither total nor status differs.
        Row {
            case: "layers that fit and a package one byte past the budget together",
            name: "budget-package-and-layers",
            package_expands_to: HALF_THE_BUDGET,
            layers: vec![0, 2],
            accepted: false,
        },
        Row {
            case: "two layers the function's own package pushes past the budget",
            name: "budget-package-pushes-past",
            package_expands_to: SMALL,
            layers: vec![0, 1],
            accepted: false,
        },
        Row {
            case: "two layers and a third, well past the budget",
            name: "budget-well-past",
            package_expands_to: SMALL,
            layers: vec![0, 1, 3],
            accepted: false,
        },
    ];

    for row in rows {
        let case = row.case;
        let package = archive_expanding_to(row.package_expands_to);
        let attaching: Vec<String> = row
            .layers
            .iter()
            .map(|index| published[*index].clone())
            .collect();
        // The layer every row's function starts out with, which is what a refused update has
        // to leave attached.
        let starting = vec![published[3].clone()];
        // The size the environment the row would have built expands to, and the size its
        // layers alone take — which is what decides which of the two sentences refuses it.
        let mounted = mounted_bytes(&row.layers, &layer_sizes);
        let actual = expands_to(row.package_expands_to, &row.layers, &layer_sizes);

        // CreateFunction with the row's own list: the whole environment is judged before
        // anything is stored, so a refused create leaves no function at all.
        let created = create_with(&router, row.name, &package, &attaching).await;
        if row.accepted {
            assert_eq!(
                created.status,
                201,
                "case {case:?} (CreateFunction): expected 201, got {} {}",
                created.status,
                body_text(&created)
            );
            let attached = attached_layers(&router, case, row.name).await;
            assert_eq!(
                attached, attaching,
                "case {case:?} (CreateFunction): expected the layers {attaching:?}, got \
                 {attached:?}"
            );
        } else {
            assert_over_the_budget(case, "CreateFunction", &created, mounted, actual);
            let read = read_configuration(&router, row.name).await;
            assert_eq!(
                read.status,
                404,
                "case {case:?} (CreateFunction): expected the refused create to store no \
                 function, got {} {}",
                read.status,
                body_text(&read)
            );
        }

        // The same list on the update, against a function whose package is the row's: the
        // environment is judged against the package the function already holds, and a refused
        // update leaves the layers it already had.
        let updating = format!("{}-updated", row.name);
        let base = create_with(&router, &updating, &package, &starting).await;
        assert_eq!(
            base.status,
            201,
            "case {case:?} (setup for UpdateFunctionConfiguration): expected 201, got {} {}",
            base.status,
            body_text(&base)
        );
        // "During this time, you can't invoke or modify the function": the update below is
        // of a function whose provisioning has finished, which is what waiting for it would
        // give.
        make_update_due(&engine);
        let updated = update_layers(&router, &updating, &attaching).await;
        if row.accepted {
            assert_eq!(
                updated.status,
                200,
                "case {case:?} (UpdateFunctionConfiguration): expected 200, got {} {}",
                updated.status,
                body_text(&updated)
            );
        } else {
            assert_over_the_budget(
                case,
                "UpdateFunctionConfiguration",
                &updated,
                mounted,
                actual,
            );
        }
        let expected = if row.accepted { &attaching } else { &starting };
        let attached = attached_layers(&router, case, &updating).await;
        assert_eq!(
            &attached, expected,
            "case {case:?} (UpdateFunctionConfiguration): expected the layers {expected:?}, \
             got {attached:?}"
        );
    }
}
