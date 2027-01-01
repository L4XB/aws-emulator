// SPDX-License-Identifier: CC0-1.0

//! End-to-end HTTP tests for what a DISTRIBUTION configuration's own round trip answers once the
//! configuration it created has been deleted: the read and the update of the dead ARN.
//!
//! Every case drives the real wire path — the production `MultiServiceRouter`, restJson1
//! serialization, the modelled-constraint walk and the handlers — so what is asserted is what a
//! signed AWS SDK request observes.
//!
//! The rule under test: an Image Builder ARN the calling Region holds no resource under is
//! refused with the error this service models for a resource it does not hold
//! (`ResourceNotFoundException`, HTTP 404; the shape carries one `message` member and no text,
//! `smithy_query(query="shape",shape="ResourceNotFoundException")`), and WHICH sentence the
//! message carries follows the ROUTE the lookup was made on: a route that resolves the ARN FOR
//! SOMETHING ELSE reports it as the required resource it is — naming the kind that ARN
//! identifies and quoting the ARN the
//! request carried, "The following required resource '<Kind>' cannot be found: '<arn>'." —
//! while a call whose whole subject is one configuration's own ARN, either family's own
//! read and the INFRASTRUCTURE family's own delete, quotes that ARN alone, "The resource
//! ARN '<arn>' was not found."
//! So a dead distribution configuration is quoted alone by its own read
//! (`GetDistributionConfiguration`, one required `@httpQuery` `distributionConfigurationArn`)
//! and reported by its kind by its own update (`UpdateDistributionConfiguration`, that ARN plus
//! `distributions` and
//! `clientToken`), as wherever another subject holds one as a reference
//! (`smithy_query(query="operation",operation="GetDistributionConfiguration,UpdateDistributionConfiguration")`).
//!
//! The rows span what the rule generalises over: what the configuration carried while it lived
//! (no target Region, one, two, three), whether it carried tags and a description, whether an
//! update replaced its `distributions` list before the delete, the form of the configuration name
//! the modelled pattern admits (`DistributionConfigurationArn` is
//! `^arn:aws[^:]*:imagebuilder:[^:]+:(?:[0-9]{12}|aws):distribution-configuration/[a-z0-9-_]+$`,
//! `smithy_query(query="shape",shape="DistributionConfigurationArn")`), the account field that
//! pattern admits (a 12-digit account or the literal `aws`), and which route of the family asks
//! for the dead ARN afterwards.

use std::sync::Arc;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

/// The Region every call is signed for.
const REGION: &str = "us-west-2";

/// Further target Regions, so a configuration can distribute to more than one. Each is a Region
/// of this tree's one Region catalog (`emulator_telemetry::policy::KNOWN_REGIONS`), so each is a
/// target this service distributes through.
const SECOND_REGION: &str = "eu-west-1";
const THIRD_REGION: &str = "ap-southeast-3";

/// The canonical emulator account (`engine::EMULATOR_ACCOUNT_ID`) every minted ARN carries.
const ACCOUNT: &str = "000000000000";

/// The sentence a resource this Region holds nothing under is reported in, naming the kind its
/// ARN identifies. Spelled out here rather than taken from the crate, so a reworded refusal
/// fails.
fn kind_sentence(kind: &str, arn: &str) -> String {
    format!("The following required resource '{kind}' cannot be found: '{arn}'.")
}

/// The sentence the INFRASTRUCTURE configuration's own read carries: the ARN alone.
fn arn_sentence(arn: &str) -> String {
    format!("The resource ARN '{arn}' was not found.")
}

/// One emulator with an empty store, mounted exactly as the router mounts it.
fn emulator() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(
        service_com_amazonaws_imagebuilder_imagebuilder::EmulatedService::new(engine),
    );
    router
}

/// A request signed for `imagebuilder` in [`REGION`] — the signal the router routes on and the
/// handlers read the Region from.
fn request(method: &str, uri: &str, body: Option<&Value>) -> http::Request<bytes::Bytes> {
    let mut builder = http::Request::builder()
        .method(method)
        .uri(uri)
        .header("host", format!("imagebuilder.{REGION}.amazonaws.com"))
        .header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 Credential=AKIDIMAGEBUILDER/20260101/{REGION}/imagebuilder/\
                 aws4_request, SignedHeaders=host, Signature=0000"
            ),
        );
    let payload = match body {
        Some(value) => {
            builder = builder.header("content-type", "application/json");
            bytes::Bytes::from(serde_json::to_vec(value).expect("serialize the request body"))
        }
        None => bytes::Bytes::new(),
    };
    builder.body(payload).expect("a well-formed test request")
}

/// Status and parsed body of one call; the error code travels in `x-amzn-errortype`, so it is
/// folded into the body as `__type` and the header and the body are read as one.
async fn call(
    router: &MultiServiceRouter,
    method: &str,
    uri: &str,
    body: Option<&Value>,
) -> (u16, Value) {
    let response = router.dispatch(request(method, uri, body)).await;
    let status = response.status().as_u16();
    let error_type = response
        .headers()
        .get("x-amzn-errortype")
        .and_then(|value| value.to_str().ok())
        .map(str::to_string);
    let raw = response.into_body();
    let mut parsed: Value = if raw.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&raw)
            .unwrap_or_else(|_| Value::String(String::from_utf8_lossy(&raw).to_string()))
    };
    if let (Some(error_type), Value::Object(map)) = (error_type, &mut parsed) {
        map.entry("__type")
            .or_insert_with(|| Value::String(error_type));
    }
    (status, parsed)
}

/// The text one member of an answer carries.
fn text(case: &str, body: &Value, member: &str) -> String {
    body.get(member)
        .and_then(Value::as_str)
        .unwrap_or_else(|| panic!("case {case:?}: expected text in {member} of {body}"))
        .to_string()
}

/// The error code a refusal carries, read from the folded `__type`.
fn error_code(case: &str, body: &Value) -> String {
    text(case, body, "__type")
        .rsplit(['#', '/'])
        .next()
        .unwrap_or_default()
        .to_string()
}

/// One `distributions` entry naming `region` as its target, with an AMI name of its own. The
/// name carries the `{{ imagebuilder:buildDate }}` token the AMI name must contain.
fn entry(region: &str, name: &str) -> Value {
    json!({
        "region": region,
        "amiDistributionConfiguration": {
            "name": format!("{name}-{{{{ imagebuilder:buildDate }}}}"),
        },
    })
}

/// The `distributions` list naming each of `targets`, in the order given.
fn entries(targets: &[&str], name: &str) -> Value {
    Value::Array(targets.iter().map(|target| entry(target, name)).collect())
}

/// `GET /GetDistributionConfiguration` for `arn`.
fn read_uri(arn: &str) -> String {
    format!("/GetDistributionConfiguration?distributionConfigurationArn={arn}")
}

/// Assert one call is refused as the modelled not-found error carrying `expected`, and answer the
/// message it carried.
async fn assert_reports_missing(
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
    let actual = text(case, &answer, "message");
    assert_eq!(
        actual, expected,
        "case {case:?}: expected the message {expected:?}, got {actual:?}"
    );
    actual
}

/// One round trip to the refusal: what the create carried, and whether an update ran before the
/// delete.
struct RoundTrip {
    /// What this row is, named in every assertion it makes.
    case: &'static str,
    /// The configuration name the create carries, which the minted ARN is derived from.
    name: &'static str,
    /// The target Regions the create's `distributions` list names, in order.
    created: &'static [&'static str],
    /// The target Regions an update replaces them with before the delete, where a row runs one.
    replaced: Option<&'static [&'static str]>,
    /// The tags the create carries, if any.
    tags: Option<Value>,
    /// The description the create carries, if any.
    description: Option<&'static str>,
}

/// RULE: once a distribution configuration is deleted, its own READ of that dead ARN quotes the
/// ARN alone while its own UPDATE of it reports it as the required resource it is, naming
/// the kind the ARN identifies — whatever the configuration held while it lived, and
/// the ARN is each sentence's only variable part.
#[tokio::test]
async fn a_deleted_distribution_configuration_is_reported_by_each_routes_own_sentence() {
    let rows: Vec<RoundTrip> = vec![
        RoundTrip {
            case: "one target Region, created and deleted",
            name: "round-trip-one",
            created: &[REGION],
            replaced: None,
            tags: None,
            description: None,
        },
        RoundTrip {
            case: "one target Region with tags and a description",
            name: "round_trip_2_tagged",
            created: &[REGION],
            replaced: None,
            tags: Some(json!({ "owner": "platform", "env": "test" })),
            description: Some("the configuration this row tears down"),
        },
        RoundTrip {
            case: "a second target Region added by an update before the delete",
            name: "r_3",
            created: &[REGION],
            replaced: Some(&[REGION, SECOND_REGION]),
            tags: None,
            description: None,
        },
        RoundTrip {
            case: "three target Regions narrowed to one before the delete",
            name: "round-trip-narrowed",
            created: &[REGION, SECOND_REGION, THIRD_REGION],
            replaced: Some(&[SECOND_REGION]),
            tags: Some(json!({ "owner": "platform" })),
            description: None,
        },
        RoundTrip {
            case: "no target Region at all",
            name: "round_trip_empty",
            created: &[],
            replaced: None,
            tags: None,
            description: None,
        },
    ];

    for row in &rows {
        let router = emulator();

        let mut create = json!({
            "name": row.name,
            "clientToken": format!("create-{}", row.name),
            "distributions": entries(row.created, row.name),
        });
        if let Value::Object(body) = &mut create {
            if let Some(tags) = &row.tags {
                body.insert("tags".to_string(), tags.clone());
            }
            if let Some(description) = row.description {
                body.insert(
                    "description".to_string(),
                    Value::String(description.to_string()),
                );
            }
        }
        let (status, created) = call(
            &router,
            "PUT",
            "/CreateDistributionConfiguration",
            Some(&create),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {:?}: expected HTTP 200 from the create, got {status} with {created}",
            row.case
        );
        let arn = text(row.case, &created, "distributionConfigurationArn");

        // It reads back while it is stored, so the refusals below report an ARN that resolved a
        // moment earlier rather than one nothing ever minted.
        let (status, stored) = call(&router, "GET", &read_uri(&arn), None).await;
        assert_eq!(
            status, 200,
            "case {:?}: expected HTTP 200 reading it back, got {status} with {stored}",
            row.case
        );

        if let Some(replaced) = row.replaced {
            let update = json!({
                "distributionConfigurationArn": arn,
                "clientToken": format!("update-{}", row.name),
                "distributions": entries(replaced, row.name),
            });
            let (status, updated) = call(
                &router,
                "PUT",
                "/UpdateDistributionConfiguration",
                Some(&update),
            )
            .await;
            assert_eq!(
                status, 200,
                "case {:?}: expected HTTP 200 from the update, got {status} with {updated}",
                row.case
            );
        }

        let (status, deleted) = call(
            &router,
            "DELETE",
            &format!("/DeleteDistributionConfiguration?distributionConfigurationArn={arn}"),
            None,
        )
        .await;
        assert_eq!(
            status, 200,
            "case {:?}: expected HTTP 200 from the delete, got {status} with {deleted}",
            row.case
        );

        // Each route of the family that reaches the dead ARN reports it in the sentence THAT
        // ROUTE carries: the read, whose whole subject is the ARN, quotes it alone, and the
        // update, which resolves it for the change it carries, names the kind.
        let expected = arn_sentence(&arn);
        let read_message = assert_reports_missing(
            &router,
            &format!("{}: the read after the delete", row.case),
            "GET",
            &read_uri(&arn),
            None,
            &expected,
        )
        .await;
        assert_reports_missing(
            &router,
            &format!("{}: the update after the delete", row.case),
            "PUT",
            "/UpdateDistributionConfiguration",
            Some(&json!({
                "distributionConfigurationArn": arn,
                "clientToken": format!("after-{}", row.name),
                "distributions": entries(&[REGION], row.name),
            })),
            &kind_sentence("DistributionConfiguration", &arn),
        )
        .await;

        // A read writes nothing, so asking again answers the same sentence.
        let again = assert_reports_missing(
            &router,
            &format!("{}: the read repeated", row.case),
            "GET",
            &read_uri(&arn),
            None,
            &expected,
        )
        .await;
        assert_eq!(
            again, read_message,
            "case {:?}: expected the repeated read to carry {read_message:?}, got {again:?}",
            row.case
        );

        // The rows differ in the ARN alone, so their sentences differ in the ARN alone: strip the
        // ARN out and what is left is one and the same fixed text.
        let skeleton = read_message.replace(arn.as_str(), "<arn>");
        let template = arn_sentence("<arn>");
        assert_eq!(
            skeleton, template,
            "case {:?}: expected the fixed text {template:?}, got {skeleton:?}",
            row.case
        );
    }
}

/// RULE over the ARN forms nothing ever created: the same sentence, whatever the name and the
/// account field of the ARN the read names — and the ARN is reported exactly as the request
/// carried it.
#[tokio::test]
async fn a_distribution_configuration_arn_nothing_created_is_quoted_alone_too() {
    let router = emulator();

    let arn_of = |account: &str, name: &str| {
        format!("arn:aws:imagebuilder:{REGION}:{account}:distribution-configuration/{name}")
    };
    // (row, the ARN the read names) — the name forms span the modelled pattern's character class
    // and the account field spans both of its alternatives.
    let rows: Vec<(&str, String)> = vec![
        (
            "a hyphenated name nothing created",
            arn_of(ACCOUNT, "absent-configuration"),
        ),
        (
            "a name of underscores and digits nothing created",
            arn_of(ACCOUNT, "absent_2_config_7"),
        ),
        ("a one-character name nothing created", arn_of(ACCOUNT, "k")),
        (
            "the account field's service-owned alternative",
            arn_of("aws", "absent-service-owned"),
        ),
    ];

    for (row, arn) in &rows {
        assert_reports_missing(
            &router,
            row,
            "GET",
            &read_uri(arn),
            None,
            &arn_sentence(arn),
        )
        .await;
    }
}

/// RULE in the sibling family: the INFRASTRUCTURE
/// configuration's own read of an ARN it cannot resolve quotes that ARN alone through the very
/// same round trip.
#[tokio::test]
async fn the_infrastructure_configuration_read_still_quotes_the_arn_alone() {
    let router = emulator();

    let case = "create the infrastructure configuration the round trip deletes";
    let (status, created) = call(
        &router,
        "PUT",
        "/CreateInfrastructureConfiguration",
        Some(&json!({
            "name": "round-trip-infra",
            "clientToken": "round-trip-infra-token",
            "instanceProfileName": "EC2InstanceProfileForImageBuilder",
        })),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200, got {status} with {created}"
    );
    let arn = text(case, &created, "infrastructureConfigurationArn");

    let (status, deleted) = call(
        &router,
        "DELETE",
        &format!("/DeleteInfrastructureConfiguration?infrastructureConfigurationArn={arn}"),
        None,
    )
    .await;
    assert_eq!(
        status, 200,
        "case \"the delete that clears it\": expected HTTP 200, got {status} with {deleted}"
    );

    let message = assert_reports_missing(
        &router,
        "the infrastructure configuration read after its delete",
        "GET",
        &format!("/GetInfrastructureConfiguration?infrastructureConfigurationArn={arn}"),
        None,
        &arn_sentence(&arn),
    )
    .await;
    let kind_naming = kind_sentence("InfrastructureConfiguration", &arn);
    assert_ne!(
        message, kind_naming,
        "case \"the infrastructure configuration read after its delete\": expected that route's \
         own sentence, got the kind-naming one {kind_naming:?}"
    );
}
