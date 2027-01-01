// SPDX-License-Identifier: CC0-1.0

//! End-to-end HTTP tests for WHICH of this service's two missing-resource sentences a call
//! carries, decided by the ROUTE that looked the resource up rather than by the resource
//! itself.
//!
//! Every case drives the real wire path — the production `MultiServiceRouter`, restJson1
//! serialization, the modelled-constraint walk and the handlers — so what is asserted is what a
//! signed AWS SDK request observes.
//!
//! The rule under test: a call that resolves one of this service's ARNs to nothing in the calling
//! Region is refused with the error the model defines for a resource the service does not hold
//! (`ResourceNotFoundException`, HTTP 404; the shape carries one `message` member and no text,
//! `smithy_query(query="shape",shape="ResourceNotFoundException")`), and WHICH sentence that
//! refusal carries follows the ROUTE the lookup was made on:
//!
//! * a CONFIGURATION's OWN READ — the route whose whole subject is the single
//!   ARN the request carries, which resolves nothing else (`GetInfrastructureConfiguration`
//!   takes one required `@httpQuery` ARN and no other member, and
//!   `smithy_query(query="operation",operation="GetDistributionConfiguration,GetInfrastructureConfiguration")`
//!   shows the distribution family's read taking the same one member)
//!   — quotes that ARN by itself and names no kind: "The resource ARN '<arn>' was not found.";
//! * every call that resolves a configuration FOR SOMETHING ELSE — a pipeline's reference to
//!   it, the target of an update, a delete of a distribution configuration, a tagging write —
//!   reports it as the required resource it is, naming the kind its ARN identifies: "The
//!   following required resource '<Kind>' cannot be found: '<arn>'."
//!
//! Both have to hold at once, which is why one sentence cannot serve every refusal of the
//! service. The ARN, as the request carried it, is each sentence's only variable part beside the
//! kind.
//!
//! The rows span what the rule generalises over: which configuration family the ARN names, why
//! the ARN resolves to nothing (nothing ever created it, it was created and deleted, it was
//! created, updated and deleted), the form of the configuration name the modelled patterns admit
//! (`DistributionConfigurationArn` and `InfrastructureConfigurationArn` both end in
//! `[a-z0-9-_]+`, `smithy_query(query="shape",shape="DistributionConfigurationArn,InfrastructureConfigurationArn")`),
//! the account field those patterns admit (a 12-digit account or the literal `aws`), and which
//! call site performs the lookup.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

// The harness, the emulator and the pipeline fixture are the sibling suite's: one request
// builder, one `CreateImagePipeline` body and one set of accessors serve both.
use super::image_pipeline_schedule::{
    assert_ok, call, create_pipeline, emulator, error_code, error_message, text, Fixture,
};
// The ARN a tagging route takes in its URI path travels percent-encoded, through the one helper
// this suite's siblings already share for it.
use crate::untag_resource::encode_label;

/// The Region every call of the shared harness is signed for.
const REGION: &str = "us-west-2";

/// The canonical emulator account (`engine::EMULATOR_ACCOUNT_ID`) every minted ARN carries.
const ACCOUNT: &str = "000000000000";

/// The sentence the infrastructure configuration's own READ carries. Spelled out here rather
/// than taken from the
/// crate, so a reworded refusal fails.
pub(crate) fn arn_sentence(arn: &str) -> String {
    format!("The resource ARN '{arn}' was not found.")
}

/// The sentence a call that had to resolve a REQUIRED REFERENCE carries.
pub(crate) fn kind_sentence(kind: &str, arn: &str) -> String {
    format!("The following required resource '{kind}' cannot be found: '{arn}'.")
}

/// Assert one call was refused as a resource this service does not hold, carrying `expected`, and
/// answer the message it carried.
pub(crate) async fn assert_reports_missing(
    router: &MultiServiceRouter,
    case: &str,
    method: &str,
    uri: &str,
    body: Option<&Value>,
    expected: &str,
) -> String {
    let (status, answer) = call(router, method, uri, body).await;
    assert_eq!(
        status, 404,
        "case {case:?}: expected HTTP 404, got {status} with {answer}"
    );
    let code = error_code(case, &answer);
    assert_eq!(
        code, "ResourceNotFoundException",
        "case {case:?}: expected ResourceNotFoundException, got {code:?} with {answer}"
    );
    let actual = error_message(case, &answer);
    assert_eq!(
        actual, expected,
        "case {case:?}: expected the message {expected:?}, got {actual:?}"
    );
    actual
}

/// Which configuration family a row is about: how one is created, read, updated and addressed.
#[derive(Clone, Copy)]
struct Family {
    /// What this family is, named in every assertion about it.
    label: &'static str,
    /// The kind token a report names a resource of this family by, where it names one.
    kind: &'static str,
    /// The resource type an ARN of this family carries.
    resource: &'static str,
    /// The create that stores one.
    create: &'static str,
    /// The output member the create answers the minted ARN in.
    minted: &'static str,
    /// The member every route names a configuration of this family by.
    member: &'static str,
    /// The read under test, and the delete that clears one.
    read: &'static str,
    delete: &'static str,
    /// The update that MUTATES one, and the members it requires beside the ARN and the token.
    update: &'static str,
    /// The body a create of `name` carries.
    create_body: fn(&str) -> Value,
    /// The members an update of one carries beside the ARN and its client token.
    update_members: fn() -> Value,
}

/// The sentence `family`'s own READ carries for `arn`: the ARN alone, the read's whole subject
/// being that one ARN.
fn read_sentence_of(_family: Family, arn: &str) -> String {
    arn_sentence(arn)
}

/// One `distributions` entry naming [`REGION`] as its target, with the AMI settings that are the
/// least an entry may carry.
fn entry() -> Value {
    json!({ "region": REGION, "amiDistributionConfiguration": {} })
}

/// The body a `CreateDistributionConfiguration` of `name` carries.
fn distribution_create(name: &str) -> Value {
    json!({
        "name": name,
        "clientToken": format!("dist-{name}"),
        "distributions": [entry()],
    })
}

/// The body a `CreateInfrastructureConfiguration` of `name` carries: the instance profile the
/// model requires beside the name and the token.
fn infrastructure_create(name: &str) -> Value {
    json!({
        "name": name,
        "clientToken": format!("infra-{name}"),
        "instanceProfileName": "EC2InstanceProfileForImageBuilder",
    })
}

/// The members an `UpdateDistributionConfiguration` requires beside the ARN and the token.
fn distribution_update_members() -> Value {
    json!({ "distributions": [entry()] })
}

/// The members an `UpdateInfrastructureConfiguration` requires beside the ARN and the token.
fn infrastructure_update_members() -> Value {
    json!({ "instanceProfileName": "EC2InstanceProfileForImageBuilder" })
}

const DISTRIBUTION: Family = Family {
    label: "the distribution configuration",
    kind: "DistributionConfiguration",
    resource: "distribution-configuration",
    create: "/CreateDistributionConfiguration",
    minted: "distributionConfigurationArn",
    member: "distributionConfigurationArn",
    read: "/GetDistributionConfiguration?distributionConfigurationArn=",
    delete: "/DeleteDistributionConfiguration?distributionConfigurationArn=",
    update: "/UpdateDistributionConfiguration",
    create_body: distribution_create,
    update_members: distribution_update_members,
};

const INFRASTRUCTURE: Family = Family {
    label: "the infrastructure configuration",
    kind: "InfrastructureConfiguration",
    resource: "infrastructure-configuration",
    create: "/CreateInfrastructureConfiguration",
    minted: "infrastructureConfigurationArn",
    member: "infrastructureConfigurationArn",
    read: "/GetInfrastructureConfiguration?infrastructureConfigurationArn=",
    delete: "/DeleteInfrastructureConfiguration?infrastructureConfigurationArn=",
    update: "/UpdateInfrastructureConfiguration",
    create_body: infrastructure_create,
    update_members: infrastructure_update_members,
};

/// The ARN a configuration of `family` named `name` carries in [`REGION`] under `account`.
fn arn_of(family: Family, account: &str, name: &str) -> String {
    format!(
        "arn:aws:imagebuilder:{REGION}:{account}:{}/{name}",
        family.resource
    )
}

/// Store one configuration of `family` named `name`, answering the ARN it minted.
async fn create(router: &MultiServiceRouter, family: Family, name: &str) -> String {
    let case = format!("create {} {name}", family.label);
    let body = (family.create_body)(name);
    let (status, answer) = call(router, "PUT", family.create, Some(&body)).await;
    let answer = assert_ok(&case, status, answer);
    text(&case, &answer, family.minted)
}

/// Read `arn` back and require it to be there, so the rows that follow report what is absent
/// rather than a store this suite broke.
async fn assert_reads_back(router: &MultiServiceRouter, case: &str, family: Family, arn: &str) {
    let (status, answer) = call(router, "GET", &format!("{}{arn}", family.read), None).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200, got {status} with {answer}"
    );
}

/// Delete `arn`, requiring the delete to succeed.
async fn delete(router: &MultiServiceRouter, case: &str, family: Family, arn: &str) {
    let (status, answer) = call(router, "DELETE", &format!("{}{arn}", family.delete), None).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from the delete, got {status} with {answer}"
    );
}

/// The ARNs of both families this suite asks for, with the reason each resolves to nothing: one
/// created and deleted, one created, updated and deleted, and the forms nothing ever created.
async fn rows_of(router: &MultiServiceRouter, family: Family) -> Vec<(String, String)> {
    let deleted = create(router, family, "gone-one").await;
    assert_reads_back(router, "the configuration gone-one", family, &deleted).await;
    delete(router, "the configuration gone-one", family, &deleted).await;

    let updated = create(router, family, "gone_two_2").await;
    let case = "the update before the delete";
    let mut body = json!({
        family.member: updated,
        "clientToken": "update-before-the-delete",
    });
    if let (Value::Object(body), Value::Object(members)) = (&mut body, (family.update_members)()) {
        for (member, value) in members {
            body.insert(member, value);
        }
    }
    let (status, answer) = call(router, "PUT", family.update, Some(&body)).await;
    assert_ok(case, status, answer);
    delete(router, "the configuration gone_two_2", family, &updated).await;

    vec![
        ("a configuration that was created and deleted".to_string(), deleted),
        (
            "a configuration that was created, updated and deleted".to_string(),
            updated,
        ),
        (
            "a hyphenated name nothing created".to_string(),
            arn_of(family, ACCOUNT, "absent-configuration"),
        ),
        (
            "a name of underscores and digits nothing created".to_string(),
            arn_of(family, ACCOUNT, "absent_2_config_7"),
        ),
        (
            "a one-character name nothing created".to_string(),
            arn_of(family, ACCOUNT, "k"),
        ),
        (
            "the account field's service-owned alternative".to_string(),
            arn_of(family, "aws", "absent-service-owned"),
        ),
    ]
}

/// RULE, first half: a CONFIGURATION's own read reports an ARN the calling
/// Region resolves nothing under by quoting that ARN alone, for either family,
/// whatever the reason it resolves to
/// nothing and whatever form the ARN takes, and the ARN is the sentence's only variable part.
#[tokio::test]
async fn a_configuration_read_reports_the_arn_it_could_not_resolve() {
    for family in [DISTRIBUTION, INFRASTRUCTURE] {
        let router = emulator();
        let rows = rows_of(&router, family).await;

        for (row, arn) in &rows {
            let case = format!("{} on {row}", family.label);
            let message = assert_reports_missing(
                &router,
                &case,
                "GET",
                &format!("{}{arn}", family.read),
                None,
                &read_sentence_of(family, arn),
            )
            .await;

            // Two rows differ in the ARN alone, so their sentences differ in the ARN alone:
            // strip the ARN out and what is left is one and the same fixed text.
            let skeleton = message.replace(arn.as_str(), "<arn>");
            let fixed = read_sentence_of(family, "<arn>");
            assert_eq!(
                skeleton, fixed,
                "case {case:?}: expected the fixed text {fixed:?}, got {skeleton:?}"
            );
        }

        // A read writes nothing, so asking the first row again answers the same sentence.
        let (row, arn) = &rows[0];
        assert_reports_missing(
            &router,
            &format!("{} on {row}, asked for again", family.label),
            "GET",
            &format!("{}{arn}", family.read),
            None,
            &read_sentence_of(family, arn),
        )
        .await;
    }
}

/// RULE, second half: the kind-naming sentence is not one route's — every call that had to
/// resolve a configuration as a REQUIRED REFERENCE carries it too, for either family: a
/// pipeline's reference to it, the target of its update, a tagging write on it.
#[tokio::test]
async fn a_lookup_that_resolves_a_configuration_as_a_reference_names_its_kind() {
    for family in [DISTRIBUTION, INFRASTRUCTURE] {
        let router = emulator();
        // The recipe and the infrastructure configuration a pipeline cannot be created without,
        // so a pipeline create reaches the reference under test rather than a missing member.
        let fixture = Fixture::given(&router).await;
        let rows = rows_of(&router, family).await;

        for (index, (row, arn)) in rows.iter().enumerate() {
            let expected = kind_sentence(family.kind, arn);

            // The pipeline's own reference to this configuration: a create whose
            // `<family>ConfigurationArn` member names an ARN this Region resolves to nothing.
            let pipeline_body = fixture.create_body(
                &format!("pipeline-{index}"),
                &format!("pipeline-{}-{index}", family.resource),
                json!({ family.member: arn }),
            );
            let (status, answer) = create_pipeline(&router, &pipeline_body).await;
            let case = format!("CreateImagePipeline referencing {row}");
            assert_eq!(
                status, 404,
                "case {case:?}: expected HTTP 404, got {status} with {answer}"
            );
            let code = error_code(&case, &answer);
            assert_eq!(
                code, "ResourceNotFoundException",
                "case {case:?}: expected ResourceNotFoundException, got {code:?} with {answer}"
            );
            let actual = error_message(&case, &answer);
            assert_eq!(
                actual, expected,
                "case {case:?}: expected the message {expected:?}, got {actual:?}"
            );

            // The update whose target it is, and a tagging write naming it.
            let mut update = json!({
                family.member: arn,
                "clientToken": format!("update-absent-{index}"),
            });
            if let (Value::Object(update), Value::Object(members)) =
                (&mut update, (family.update_members)())
            {
                for (member, value) in members {
                    update.insert(member, value);
                }
            }
            assert_reports_missing(
                &router,
                &format!("the update of {row}"),
                "PUT",
                family.update,
                Some(&update),
                &expected,
            )
            .await;
            assert_reports_missing(
                &router,
                &format!("a tagging write naming {row}"),
                "POST",
                &format!("/tags/{}", encode_label(arn)),
                Some(&json!({ "tags": { "owner": "platform" } })),
                &expected,
            )
            .await;

            // And the read of that very ARN, in the same store, quotes the ARN alone: the two
            // sentences hold at once, selected by the route the lookup was made on.
            assert_reports_missing(
                &router,
                &format!("{} read on {row}", family.label),
                "GET",
                &format!("{}{arn}", family.read),
                None,
                &read_sentence_of(family, arn),
            )
            .await;
        }
    }
}
