// SPDX-License-Identifier: CC0-1.0

//! End-to-end HTTP tests for the sentence a TEARDOWN READ carries — the read a caller makes to
//! confirm a distribution configuration is gone.
//!
//! Every case drives the real wire path — the production `MultiServiceRouter`, restJson1
//! serialization, the modelled-constraint walk and the handlers — so what is asserted is what a
//! signed AWS SDK request observes.
//!
//! The rule under test: a DISTRIBUTION configuration an ARN resolves nothing for is reported
//! missing by the error this service models for a resource it does not hold
//! (`ResourceNotFoundException`, HTTP 404; the shape carries one `message` member and no text of
//! its own, `smithy_query(query="shape",shape="ResourceNotFoundException")`) — and the TEARDOWN
//! READ, whose whole subject is the ARN it was handed
//! (`smithy_query(query="operation",operation="GetDistributionConfiguration,GetInfrastructureConfiguration")`
//! shows it taking one required `@httpQuery` ARN and resolving nothing else), quotes that ARN
//! by itself and names no kind, exactly as the sibling INFRASTRUCTURE configuration's own read
//! does. The routes that resolve the configuration FOR SOMETHING ELSE — its update, its delete,
//! a tagging write on it — name the kind that ARN identifies, so a caller confirming a teardown
//! reads the sentence of the route it asked on.
//!
//! The rows span what the rule generalises over: why the ARN resolves to nothing (it was created
//! and deleted, it was created, updated and deleted, nothing ever created it, it is a stored
//! configuration reached through another Region's endpoint), how many target Regions the
//! configuration distributed to while it lived (none, one, three), the form of the configuration
//! name the modelled pattern admits (`DistributionConfigurationArn` ends in `[a-z0-9-_]+`,
//! `smithy_query(query="shape",shape="DistributionConfigurationArn")`) and the account field that
//! pattern admits (a 12-digit account or the literal `aws`).

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

// The harness is the sibling suite's: one request builder signed for `imagebuilder`, one
// dispatcher and one set of answer accessors serve every suite of this crate.
use super::image_pipeline_schedule::{assert_ok, call, emulator, text};
// The two sentences and the assertion that one call carried one of them are the sibling
// call-site suite's, so this suite asks the same rule of another axis without a second copy.
use crate::configuration_miss_sentence_by_call_site::{
    arn_sentence, assert_reports_missing, kind_sentence,
};
// The ARN a tagging route takes in its URI path travels percent-encoded, through the one helper
// this suite's siblings already share for it.
use crate::untag_resource::encode_label;

/// The Region every call of the shared harness is signed for.
const REGION: &str = "us-west-2";

/// A second Region, so a stored configuration of one Region can be named by an ARN of another
/// and a configuration can distribute beyond its own Region.
const OTHER_REGION: &str = "eu-west-1";

/// A third target Region, so a row can distribute to more than two.
const THIRD_REGION: &str = "ap-southeast-2";

/// The canonical emulator account (`engine::EMULATOR_ACCOUNT_ID`) every minted ARN carries.
const ACCOUNT: &str = "000000000000";

/// The kind token this model names a distribution configuration by.
const DISTRIBUTION_KIND: &str = "DistributionConfiguration";

/// `GET /GetDistributionConfiguration` for `arn`.
fn read_uri(arn: &str) -> String {
    format!("/GetDistributionConfiguration?distributionConfigurationArn={arn}")
}

/// `DELETE /DeleteDistributionConfiguration` for `arn`.
fn delete_uri(arn: &str) -> String {
    format!("/DeleteDistributionConfiguration?distributionConfigurationArn={arn}")
}

/// The ARN a distribution configuration named `name` carries in `region` under `account`.
fn distribution_arn(region: &str, account: &str, name: &str) -> String {
    format!("arn:aws:imagebuilder:{region}:{account}:distribution-configuration/{name}")
}

/// One `distributions` entry naming `region` as its target, with the AMI settings that are the
/// least an entry may carry.
fn entry(region: &str) -> Value {
    json!({ "region": region, "amiDistributionConfiguration": {} })
}

/// Store one distribution configuration named `name` distributing to `targets`, answering the
/// ARN it minted.
async fn create_distribution(
    router: &MultiServiceRouter,
    name: &str,
    targets: &[&str],
) -> String {
    let case = format!("create the distribution configuration {name}");
    let body = json!({
        "name": name,
        "clientToken": format!("teardown-{name}"),
        "distributions": targets.iter().map(|region| entry(region)).collect::<Vec<_>>(),
    });
    let (status, answer) = call(router, "PUT", "/CreateDistributionConfiguration", Some(&body)).await;
    let answer = assert_ok(&case, status, answer);
    text(&case, &answer, "distributionConfigurationArn")
}

/// Read `arn` back and require the configuration to be there, so a teardown row reports what is
/// absent rather than a store this suite broke.
async fn assert_reads_back(router: &MultiServiceRouter, case: &str, arn: &str) {
    let (status, answer) = call(router, "GET", &read_uri(arn), None).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200, got {status} with {answer}"
    );
}

/// Delete `arn`, requiring the delete to succeed.
async fn delete_distribution(router: &MultiServiceRouter, case: &str, arn: &str) {
    let (status, answer) = call(router, "DELETE", &delete_uri(arn), None).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from the delete, got {status} with {answer}"
    );
}

/// RULE: the teardown read of a distribution-configuration ARN the calling Region holds nothing
/// under quotes that ARN alone — whatever the reason the ARN resolves to
/// nothing, whatever the configuration distributed to while it lived and whatever form the ARN
/// takes — and the ARN is that sentence's only variable part.
#[tokio::test]
async fn a_teardown_read_of_a_configuration_this_region_holds_nothing_under_quotes_its_arn() {
    let router = emulator();

    // One configuration per fan-out, each read back and then deleted, so three rows ask for an
    // ARN that resolved a moment earlier.
    let mut torn_down = Vec::new();
    for (name, targets) in [
        ("teardown-one", &[REGION][..]),
        ("teardown_3_regions", &[REGION, OTHER_REGION, THIRD_REGION][..]),
        ("t00", &[][..]),
    ] {
        let arn = create_distribution(&router, name, targets).await;
        assert_reads_back(&router, &format!("the configuration {name}"), &arn).await;
        delete_distribution(&router, &format!("the configuration {name}"), &arn).await;
        torn_down.push(arn);
    }

    // One created, updated and then deleted, so a row asks for an ARN whose record changed
    // before it was cleared.
    let updated = create_distribution(&router, "teardown-updated", &[REGION]).await;
    let (status, answer) = call(
        &router,
        "PUT",
        "/UpdateDistributionConfiguration",
        Some(&json!({
            "distributionConfigurationArn": updated,
            "clientToken": "teardown-update-before-the-delete",
            "distributions": [entry(REGION), entry(OTHER_REGION)],
        })),
    )
    .await;
    assert_ok("the update before the teardown delete", status, answer);
    delete_distribution(&router, "the configuration teardown-updated", &updated).await;

    // One left standing, so a row can name a stored configuration of another Region.
    let standing = create_distribution(&router, "teardown-standing", &[REGION]).await;

    // (row, the ARN the read names)
    let rows: Vec<(&str, String)> = vec![
        ("a configuration of one target Region, torn down", torn_down[0].clone()),
        (
            "a configuration of three target Regions, torn down",
            torn_down[1].clone(),
        ),
        (
            "a configuration of no target Region at all, torn down",
            torn_down[2].clone(),
        ),
        (
            "a configuration updated before it was torn down",
            updated.clone(),
        ),
        (
            "a hyphenated name nothing created",
            distribution_arn(REGION, ACCOUNT, "absent-configuration"),
        ),
        (
            "a name of underscores and digits nothing created",
            distribution_arn(REGION, ACCOUNT, "absent_2_config_7"),
        ),
        (
            "a one-character name nothing created",
            distribution_arn(REGION, ACCOUNT, "k"),
        ),
        (
            "the account field's service-owned alternative",
            distribution_arn(REGION, "aws", "absent-service-owned"),
        ),
        (
            "a stored configuration named by an ARN of another Region",
            distribution_arn(OTHER_REGION, ACCOUNT, "teardown-standing"),
        ),
    ];

    for (row, arn) in &rows {
        let expected = arn_sentence(arn);
        let message = assert_reports_missing(
            &router,
            &format!("the teardown read on {row}"),
            "GET",
            &read_uri(arn),
            None,
            &expected,
        )
        .await;

        // The rows differ in the ARN alone, so their sentences differ in the ARN alone: strip
        // the ARN out and what is left is one and the same fixed text.
        let skeleton = message.replace(arn.as_str(), "<arn>");
        let fixed = arn_sentence("<arn>");
        assert_eq!(
            skeleton, fixed,
            "case {row:?}: expected the fixed text {fixed:?}, got {skeleton:?}"
        );

        // A read writes nothing, so the same ARN read again answers the same sentence.
        assert_reports_missing(
            &router,
            &format!("the teardown read on {row}, asked for again"),
            "GET",
            &read_uri(arn),
            None,
            &expected,
        )
        .await;
    }

    // None of the reads above touched the configuration left standing.
    assert_reads_back(&router, "the configuration left standing", &standing).await;
}

/// RULE across the routes, in one store: the routes that resolve the SAME dead ARN for
/// something else — the update whose target it is, the delete asked for again, a tagging write
/// naming it — all
/// report it as the required resource it is, naming the kind its ARN identifies, while the
/// READS whose whole subject is that ARN — the teardown read itself, and the sibling
/// INFRASTRUCTURE family's own read — quote the dead ARN alone.
#[tokio::test]
async fn every_route_that_resolves_the_same_dead_configuration_states_its_own_sentence() {
    let router = emulator();

    let arn = create_distribution(&router, "discriminator-one", &[REGION]).await;
    assert_reads_back(&router, "the configuration discriminator-one", &arn).await;
    delete_distribution(&router, "the configuration discriminator-one", &arn).await;

    let kind = kind_sentence(DISTRIBUTION_KIND, &arn);
    // (case, method, target, body) — every route that resolves the configuration for something
    // else rather than reporting on the ARN it was handed.
    let kind_naming: Vec<(&str, &str, String, Option<Value>)> = vec![
        (
            "the update whose target the dead configuration is",
            "PUT",
            "/UpdateDistributionConfiguration".to_string(),
            Some(json!({
                "distributionConfigurationArn": arn,
                "clientToken": "discriminator-update",
                "distributions": [entry(REGION)],
            })),
        ),
        (
            "the delete of the dead configuration, asked for again",
            "DELETE",
            delete_uri(&arn),
            None,
        ),
        (
            "a tagging write naming the dead configuration",
            "POST",
            format!("/tags/{}", encode_label(&arn)),
            Some(json!({ "tags": { "owner": "platform" } })),
        ),
    ];

    for (case, method, uri, body) in &kind_naming {
        assert_reports_missing(&router, case, method, uri, body.as_ref(), &kind).await;
    }

    // The same ARN, in the same store, through its own read: the ARN alone, the read's whole
    // subject being that one ARN.
    assert_reports_missing(
        &router,
        "the teardown read of the dead configuration",
        "GET",
        &read_uri(&arn),
        None,
        &arn_sentence(&arn),
    )
    .await;

    // The CONTRAST, in that same store: the sibling infrastructure configuration's own read
    // quotes the dead ARN it was handed and names no kind.
    let case = "create the infrastructure configuration discriminator-infra";
    let (status, created) = call(
        &router,
        "PUT",
        "/CreateInfrastructureConfiguration",
        Some(&json!({
            "name": "discriminator-infra",
            "clientToken": "discriminator-infra-token",
            "instanceProfileName": "EC2InstanceProfileForImageBuilder",
        })),
    )
    .await;
    let created = assert_ok(case, status, created);
    let infrastructure = text(case, &created, "infrastructureConfigurationArn");
    let (status, cleared) = call(
        &router,
        "DELETE",
        &format!(
            "/DeleteInfrastructureConfiguration?infrastructureConfigurationArn={infrastructure}"
        ),
        None,
    )
    .await;
    assert_ok("the delete of discriminator-infra", status, cleared);
    assert_reports_missing(
        &router,
        "the teardown read of the dead infrastructure configuration",
        "GET",
        &format!(
            "/GetInfrastructureConfiguration?infrastructureConfigurationArn={infrastructure}"
        ),
        None,
        &arn_sentence(&infrastructure),
    )
    .await;
}
