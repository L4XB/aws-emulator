// SPDX-License-Identifier: CC0-1.0

//! End-to-end HTTP tests for what the DISTRIBUTION configuration round trip answers once the
//! configuration it created is gone: a create, a read back, an optional update and a delete,
//! followed by the read and the update of the dead ARN — and, in the last test, the same round
//! trip over one resource of each family whose own read is implemented.
//!
//! Every case drives the real wire path — the production `MultiServiceRouter`, restJson1
//! serialization, the modelled-constraint walk and the handlers — so what is asserted is what a
//! signed AWS SDK request observes.
//!
//! The rule under test: a distribution configuration the calling Region holds nothing under is
//! reported, on every route of that family that resolves one, with the not-found error this
//! service models for a resource it does not hold (`ResourceNotFoundException`, HTTP 404; the
//! shape carries one `message` member and no text,
//! `smithy_query(query="shape",shape="ResourceNotFoundException")`), and the sentence follows the
//! ROUTE: the family's own READ, whose whole subject is the ARN, quotes that ARN alone, "The
//! resource ARN '<arn>' was not found.", while its UPDATE, which resolves the ARN for the change
//! it carries, reports it as the
//! required resource it is, "The following required resource
//! 'DistributionConfiguration' cannot be found: '<arn>'."
//! Nothing
//! else of the request — the Region it was signed for, the client token, the tags the
//! configuration carried, how many target Regions it distributed to — reaches either sentence.
//! The sibling INFRASTRUCTURE configuration's own read, which the boundary test pins, quotes the
//! ARN alone too.
//!
//! The rows span what the rule generalises over: the form of the configuration name the modelled
//! pattern admits (`DistributionConfigurationArn` is
//! `^arn:aws[^:]*:imagebuilder:[^:]+:(?:[0-9]{12}|aws):distribution-configuration/[a-z0-9-_]+$`,
//! `smithy_query(query="shape",shape="DistributionConfigurationArn")`), how many target Regions
//! the configuration held while it lived (none, one, two, three, four), whether it carried tags
//! and a description, whether an UPDATE ran between the create and the delete and whether it grew
//! or narrowed the target set, and which route of the family asks for the dead ARN afterwards.

use std::sync::Arc;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

/// The Region every call is signed for unless a case says otherwise.
const REGION: &str = "us-west-2";

/// A second Region, so an update can add a target Region the create did not carry.
const OTHER_REGION: &str = "eu-west-1";

/// A third and a fourth target Region, so a configuration can distribute to more Regions than
/// two and an update can replace the whole set. Each is a Region of this tree's one Region
/// catalog (`emulator_telemetry::policy::KNOWN_REGIONS`, which `crate::state::distribution_target`
/// reads an entry's target against), so each is a target this service distributes through.
const THIRD_REGION: &str = "ap-southeast-3";
const FOURTH_REGION: &str = "eu-central-1";

/// The canonical emulator account (`engine::EMULATOR_ACCOUNT_ID`) every minted ARN carries.
const ACCOUNT: &str = "000000000000";

/// The sentence a route that resolves a resource as a REFERENCE its request held reports one it
/// could not resolve in. Spelled out here rather than taken from the crate, so a reworded
/// refusal fails.
fn kind_sentence(kind: &str, arn: &str) -> String {
    format!("The following required resource '{kind}' cannot be found: '{arn}'.")
}

/// The sentence the sibling INFRASTRUCTURE configuration's own read carries: the ARN alone.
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

/// A request signed for `imagebuilder` in `region` — the signal the router routes on and the
/// handlers read the Region from.
fn request(
    region: &str,
    method: &str,
    uri: &str,
    body: Option<&Value>,
) -> http::Request<bytes::Bytes> {
    let mut builder = http::Request::builder()
        .method(method)
        .uri(uri)
        .header("host", format!("imagebuilder.{region}.amazonaws.com"))
        .header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 Credential=AKIDIMAGEBUILDER/20260101/{region}/imagebuilder/\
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
async fn call_in(
    router: &MultiServiceRouter,
    region: &str,
    method: &str,
    uri: &str,
    body: Option<&Value>,
) -> (u16, Value) {
    let response = router.dispatch(request(region, method, uri, body)).await;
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

/// One `distributions` entry naming `region` as its target, with an AMI name of its own — the
/// least an entry may carry beside its Region.
fn entry(region: &str, name: &str) -> Value {
    json!({
        "region": region,
        "amiDistributionConfiguration": { "name": format!("{name}-{{{{ imagebuilder:buildDate }}}}") },
    })
}

/// One `distributions` list naming each of `targets`, in the order given.
fn entries(targets: &[&str], name: &str) -> Value {
    Value::Array(targets.iter().map(|region| entry(region, name)).collect())
}

/// `GET /GetDistributionConfiguration` for `arn`.
fn read_uri(arn: &str) -> String {
    format!("/GetDistributionConfiguration?distributionConfigurationArn={arn}")
}

/// The body an `UpdateDistributionConfiguration` of `arn` carries: the replacement
/// `distributions` list and an idempotency token of its own, both of which the model requires.
fn update_body(arn: &str, token: &str, distributions: Value) -> Value {
    json!({
        "distributionConfigurationArn": arn,
        "clientToken": token,
        "distributions": distributions,
    })
}

/// Assert one call was refused as the modelled not-found error carrying `expected`, and answer
/// the message it carried.
async fn assert_reports_missing(
    router: &MultiServiceRouter,
    case: &str,
    method: &str,
    uri: &str,
    body: Option<&Value>,
    expected: &str,
) -> String {
    let (status, answer) = call_in(router, REGION, method, uri, body).await;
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

/// One round trip to the refusal: what the create carries, and whether an update runs before
/// the delete.
struct RoundTrip {
    /// What this row is, named in every assertion it makes.
    case: &'static str,
    /// The configuration name the create carries, which the minted ARN is derived from.
    name: &'static str,
    /// The target Regions the create's `distributions` list names.
    targets: &'static [&'static str],
    /// The tags the create carries, if any.
    tagged: bool,
    /// The description the create carries, if any.
    described: bool,
    /// Whether an update replaces the distributions list before the delete.
    updated: bool,
}

/// RULE: a distribution configuration a round trip created and deleted is reported by each
/// route that asks for its dead ARN in THAT ROUTE's sentence — its own READ quoting the ARN
/// alone and its own UPDATE naming the kind that ARN identifies — whatever the configuration
/// carried while it lived.
#[tokio::test]
async fn a_deleted_distribution_configuration_is_reported_by_each_routes_sentence() {
    // The rows differ in the form of the name, the number of target Regions, the optional
    // members the create carried, and whether an update ran before the delete.
    let rows: &[RoundTrip] = &[
        RoundTrip {
            case: "a hyphenated name, one target Region, tags and a description",
            name: "round-trip-one",
            targets: &[REGION],
            tagged: true,
            described: true,
            updated: false,
        },
        RoundTrip {
            case: "a name of underscores and digits, no tags, updated before the delete",
            name: "round_trip_2",
            targets: &[REGION],
            tagged: false,
            described: false,
            updated: true,
        },
        RoundTrip {
            case: "a short name and two target Regions",
            name: "r33",
            targets: &[REGION, OTHER_REGION],
            tagged: false,
            described: true,
            updated: false,
        },
        RoundTrip {
            case: "a long name, no target Region at all, updated before the delete",
            name: "round-trip-with-a-much-longer-generated-name-0123456789",
            targets: &[],
            tagged: true,
            described: false,
            updated: true,
        },
    ];

    for row in rows {
        let router = emulator();

        // The create, carrying what this row says it carries.
        let mut create = json!({
            "name": row.name,
            "clientToken": format!("create-{}", row.name),
            "distributions": row.targets
                .iter()
                .map(|region| entry(region, row.name))
                .collect::<Vec<_>>(),
        });
        if row.tagged {
            create["tags"] = json!({ "owner": "platform" });
        }
        if row.described {
            create["description"] = json!("the configuration this row deletes");
        }
        let (status, created) = call_in(
            &router,
            REGION,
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
        let prefix = format!("arn:aws:imagebuilder:{REGION}:{ACCOUNT}:distribution-configuration/");
        assert!(
            arn.starts_with(&prefix),
            "case {:?}: expected an ARN of this Region's account under {prefix:?}, got {arn:?}",
            row.case
        );

        // It reads back while it is stored, so the refusals below report an ARN that resolved a
        // moment earlier.
        let (status, stored) = call_in(&router, REGION, "GET", &read_uri(&arn), None).await;
        assert_eq!(
            status, 200,
            "case {:?}: expected HTTP 200 reading it back, got {status} with {stored}",
            row.case
        );

        if row.updated {
            let replacement = json!([entry(REGION, row.name), entry(OTHER_REGION, row.name)]);
            let body = update_body(&arn, &format!("update-{}", row.name), replacement);
            let (status, updated) = call_in(
                &router,
                REGION,
                "PUT",
                "/UpdateDistributionConfiguration",
                Some(&body),
            )
            .await;
            assert_eq!(
                status, 200,
                "case {:?}: expected the update to be accepted, got {status} with {updated}",
                row.case
            );
            let (status, after) = call_in(&router, REGION, "GET", &read_uri(&arn), None).await;
            assert_eq!(
                status, 200,
                "case {:?}: expected HTTP 200 after the update, got {status} with {after}",
                row.case
            );
            let targets = after
                .get("distributionConfiguration")
                .and_then(|configuration| configuration.get("distributions"))
                .and_then(Value::as_array)
                .map(Vec::len)
                .unwrap_or_else(|| {
                    panic!(
                        "case {:?}: expected distributions in {after}",
                        row.case
                    )
                });
            assert_eq!(
                targets, 2,
                "case {:?}: expected the update's two target Regions, got {targets}",
                row.case
            );
        }

        let (status, deleted) = call_in(
            &router,
            REGION,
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

        // Each route reports the configuration in ITS OWN sentence: the family's own READ
        // quotes the ARN alone, and its UPDATE, which resolves the ARN for the change it
        // carries, names the kind that ARN identifies.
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
        let update = update_body(
            &arn,
            &format!("after-{}", row.name),
            json!([entry(REGION, row.name)]),
        );
        assert_reports_missing(
            &router,
            &format!("{}: the update after the delete", row.case),
            "PUT",
            "/UpdateDistributionConfiguration",
            Some(&update),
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

        // The sentence's fixed text is the same for every row: strip the ARN out of it and what
        // is left is the template.
        let skeleton = read_message.replace(arn.as_str(), "<arn>");
        let template = arn_sentence("<arn>");
        assert_eq!(
            skeleton, template,
            "case {:?}: expected the fixed text {template:?}, got {skeleton:?}",
            row.case
        );
    }
}

/// RULE in the sibling family: the same
/// round trip over the sibling INFRASTRUCTURE configuration is reported by its own read with the
/// ARN alone, naming no kind.
#[tokio::test]
async fn a_deleted_infrastructure_configuration_is_reported_by_its_arn_alone() {
    let router = emulator();

    for name in ["round-trip-infra", "round_trip_infra_2"] {
        let (status, created) = call_in(
            &router,
            REGION,
            "PUT",
            "/CreateInfrastructureConfiguration",
            Some(&json!({
                "name": name,
                "clientToken": format!("infra-{name}"),
                "instanceProfileName": "EC2InstanceProfileForImageBuilder",
            })),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {name:?}: expected HTTP 200 from the create, got {status} with {created}"
        );
        let arn = text(name, &created, "infrastructureConfigurationArn");

        let read = format!("/GetInfrastructureConfiguration?infrastructureConfigurationArn={arn}");
        let (status, stored) = call_in(&router, REGION, "GET", &read, None).await;
        assert_eq!(
            status, 200,
            "case {name:?}: expected HTTP 200 reading it back, got {status} with {stored}"
        );

        let (status, deleted) = call_in(
            &router,
            REGION,
            "DELETE",
            &format!("/DeleteInfrastructureConfiguration?infrastructureConfigurationArn={arn}"),
            None,
        )
        .await;
        assert_eq!(
            status, 200,
            "case {name:?}: expected HTTP 200 from the delete, got {status} with {deleted}"
        );

        let message = assert_reports_missing(
            &router,
            &format!("{name}: the read after the delete"),
            "GET",
            &read,
            None,
            &arn_sentence(&arn),
        )
        .await;
        let kind_naming = kind_sentence("InfrastructureConfiguration", &arn);
        assert_ne!(
            message, kind_naming,
            "case {name:?}: expected the read's own sentence, got the kind-naming one \
             {kind_naming:?}"
        );
    }
}

/// A build component document: one `build` phase, all the component the per-family table needs.
const BUILD_DOCUMENT: &str = "name: HelloWorld\nschemaVersion: 1.0\nphases:\n  - name: build\n    steps:\n      - name: Greet\n        action: ExecuteBash\n        inputs:\n          commands:\n            - echo hello\n";

/// One resource whose own READ is asked for after its delete: how it is created, read and
/// deleted, and the sentence that resource's FAMILY reports it missing in.
struct Family {
    /// What this row is, named in every assertion it makes.
    case: &'static str,
    /// The create that stores one, and the body it carries.
    create: &'static str,
    body: Value,
    /// The output member the create answers the minted ARN in.
    minted: &'static str,
    /// The read, up to the ARN it takes in its query string.
    read: &'static str,
    /// The delete, up to the ARN it takes in its query string.
    delete: &'static str,
    /// The kind this family's own read names, or `None` where it quotes the ARN alone.
    read_kind: Option<&'static str>,
}

/// RULE's discriminator, in one store: the sentence a post-delete OWN READ carries is a fact of
/// the ROUTE — each CONFIGURATION family's read quotes its ARN alone, its whole subject being
/// that ARN, while the versioned component's read is recorded naming the
/// kind its ARN identifies.
#[tokio::test]
async fn each_familys_own_read_reports_a_deleted_resource_in_that_familys_sentence() {
    let router = emulator();

    // The rows span the families whose own read is implemented, and so the shapes of resource
    // field an Image Builder ARN carries: a plain name (both configuration families) and a name
    // with a version and a build number (the component), as the modelled `ImageBuilderArn`
    // pattern lays them out
    // (`smithy_query(query="shape",shape="ImageBuilderArn")`).
    let rows: Vec<Family> = vec![
        Family {
            case: "the distribution configuration",
            create: "/CreateDistributionConfiguration",
            body: json!({
                "name": "family-table-dist",
                "clientToken": "family-table-dist-token",
                "distributions": [entry(REGION, "family-table-dist")],
            }),
            minted: "distributionConfigurationArn",
            read: "/GetDistributionConfiguration?distributionConfigurationArn=",
            delete: "/DeleteDistributionConfiguration?distributionConfigurationArn=",
            read_kind: None,
        },
        Family {
            case: "the infrastructure configuration",
            create: "/CreateInfrastructureConfiguration",
            body: json!({
                "name": "family-table-infra",
                "clientToken": "family-table-infra-token",
                "instanceProfileName": "EC2InstanceProfileForImageBuilder",
            }),
            minted: "infrastructureConfigurationArn",
            read: "/GetInfrastructureConfiguration?infrastructureConfigurationArn=",
            delete: "/DeleteInfrastructureConfiguration?infrastructureConfigurationArn=",
            read_kind: None,
        },
        Family {
            case: "the component build version",
            create: "/CreateComponent",
            body: json!({
                "name": "family-table-component",
                "semanticVersion": "1.0.0",
                "platform": "Linux",
                "clientToken": "family-table-component-token",
                "data": BUILD_DOCUMENT,
            }),
            minted: "componentBuildVersionArn",
            read: "/GetComponent?componentBuildVersionArn=",
            delete: "/DeleteComponent?componentBuildVersionArn=",
            read_kind: Some("Component"),
        },
    ];

    for row in &rows {
        let (status, created) =
            call_in(&router, REGION, "PUT", row.create, Some(&row.body)).await;
        assert_eq!(
            status, 200,
            "case {:?}: expected HTTP 200 from the create, got {status} with {created}",
            row.case
        );
        let arn = text(row.case, &created, row.minted);

        // It reads back while it is stored, so the refusal below reports an ARN that resolved a
        // moment earlier.
        let (status, stored) =
            call_in(&router, REGION, "GET", &format!("{}{arn}", row.read), None).await;
        assert_eq!(
            status, 200,
            "case {:?}: expected HTTP 200 reading it back, got {status} with {stored}",
            row.case
        );

        let (status, deleted) =
            call_in(&router, REGION, "DELETE", &format!("{}{arn}", row.delete), None).await;
        assert_eq!(
            status, 200,
            "case {:?}: expected HTTP 200 from the delete, got {status} with {deleted}",
            row.case
        );

        let expected = match row.read_kind {
            Some(kind) => kind_sentence(kind, &arn),
            None => arn_sentence(&arn),
        };
        let message = assert_reports_missing(
            &router,
            &format!("{}: the read after the delete", row.case),
            "GET",
            &format!("{}{arn}", row.read),
            None,
            &expected,
        )
        .await;

        // The sentence's fixed text is the same for every row of its family: strip the ARN out
        // and what is left is that family's template.
        let skeleton = message.replace(arn.as_str(), "<arn>");
        let template = match row.read_kind {
            Some(kind) => kind_sentence(kind, "<arn>"),
            None => arn_sentence("<arn>"),
        };
        assert_eq!(
            skeleton, template,
            "case {:?}: expected the fixed text {template:?}, got {skeleton:?}",
            row.case
        );
    }
}

/// The target Regions the stored configuration under `arn` reports, in the order its own read
/// carries them.
async fn stored_targets(router: &MultiServiceRouter, case: &str, arn: &str) -> Vec<String> {
    let (status, read) = call_in(router, REGION, "GET", &read_uri(arn), None).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 reading it back, got {status} with {read}"
    );
    read.get("distributionConfiguration")
        .and_then(|configuration| configuration.get("distributions"))
        .and_then(Value::as_array)
        .unwrap_or_else(|| panic!("case {case:?}: expected distributions in {read}"))
        .iter()
        .map(|target| text(case, target, "region"))
        .collect()
}

/// The configuration ARNs one unfiltered `ListDistributionConfigurations` page carries.
async fn listed_arns(router: &MultiServiceRouter, case: &str) -> Vec<String> {
    let (status, page) = call_in(
        router,
        REGION,
        "POST",
        "/ListDistributionConfigurations",
        Some(&json!({})),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from the listing, got {status} with {page}"
    );
    page.get("distributionConfigurationSummaryList")
        .and_then(Value::as_array)
        .unwrap_or_else(|| panic!("case {case:?}: expected a summary list in {page}"))
        .iter()
        .map(|summary| text(case, summary, "arn"))
        .collect()
}

/// One configuration that distributes to several Regions and is then torn down: the targets its
/// create names, and the targets an update replaces them with before the delete.
struct Teardown {
    /// What this row is, named in every assertion it makes.
    case: &'static str,
    /// The configuration name the create carries, which the minted ARN is derived from.
    name: &'static str,
    /// The target Regions the create's `distributions` list names, in order.
    created: &'static [&'static str],
    /// The target Regions an update replaces them with, where the row runs one.
    replaced: Option<&'static [&'static str]>,
}

/// RULE: the sentence a read of a distribution configuration ARN this Region resolves to nothing
/// carries is a fact of the ROUTE, not of what the configuration held — so a configuration torn
/// down after distributing to SEVERAL target Regions is reported by its own read exactly as a
/// single-target one is: the ARN the request carried, quoted alone.
///
/// The rows span how many target Regions the configuration distributed to while it lived (two,
/// three, four), which Regions those were, and whether an update grew or narrowed that set
/// before the teardown delete — and each row proves the delete really cleared the store, by the
/// listing no longer carrying the ARN, rather than by the read alone refusing.
#[tokio::test]
async fn a_multi_region_configuration_torn_down_is_quoted_by_its_arn() {
    let rows: &[Teardown] = &[
        Teardown {
            case: "two target Regions, deleted as created",
            name: "teardown-two-regions",
            created: &[REGION, OTHER_REGION],
            replaced: None,
        },
        Teardown {
            case: "three target Regions, deleted as created",
            name: "teardown_3_regions",
            created: &[REGION, OTHER_REGION, THIRD_REGION],
            replaced: None,
        },
        Teardown {
            case: "one target Region grown to four before the delete",
            name: "teardown-grown-to-four",
            created: &[REGION],
            replaced: Some(&[REGION, OTHER_REGION, THIRD_REGION, FOURTH_REGION]),
        },
        Teardown {
            case: "three target Regions narrowed to one elsewhere before the delete",
            name: "t4n",
            created: &[REGION, THIRD_REGION, FOURTH_REGION],
            replaced: Some(&[OTHER_REGION]),
        },
    ];

    for row in rows {
        let router = emulator();

        let create = json!({
            "name": row.name,
            "clientToken": format!("create-{}", row.name),
            "distributions": entries(row.created, row.name),
        });
        let (status, created) = call_in(
            &router,
            REGION,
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

        // While it lives, its read reports every target the create named, in that order.
        let targets = stored_targets(&router, row.case, &arn).await;
        assert_eq!(
            targets, row.created,
            "case {:?}: expected the created targets {:?}, got {targets:?}",
            row.case, row.created
        );

        if let Some(replaced) = row.replaced {
            let body = update_body(
                &arn,
                &format!("update-{}", row.name),
                entries(replaced, row.name),
            );
            let (status, updated) = call_in(
                &router,
                REGION,
                "PUT",
                "/UpdateDistributionConfiguration",
                Some(&body),
            )
            .await;
            assert_eq!(
                status, 200,
                "case {:?}: expected the update to be accepted, got {status} with {updated}",
                row.case
            );
            let targets = stored_targets(&router, row.case, &arn).await;
            assert_eq!(
                targets, replaced,
                "case {:?}: expected the replacement targets {replaced:?}, got {targets:?}",
                row.case
            );
        }

        // The listing carries it while it is stored, so the teardown below is observed to
        // remove it rather than only to change what the read answers.
        let listed = listed_arns(&router, row.case).await;
        assert!(
            listed.contains(&arn),
            "case {:?}: expected the stored configuration {arn:?} among {listed:?}",
            row.case
        );

        let (status, deleted) = call_in(
            &router,
            REGION,
            "DELETE",
            &format!("/DeleteDistributionConfiguration?distributionConfigurationArn={arn}"),
            None,
        )
        .await;
        assert_eq!(
            status, 200,
            "case {:?}: expected HTTP 200 from the teardown delete, got {status} with {deleted}",
            row.case
        );
        let listed = listed_arns(&router, row.case).await;
        assert!(
            !listed.contains(&arn),
            "case {:?}: expected the teardown delete to have cleared {arn:?}, got {listed:?}",
            row.case
        );

        // The read of the ARN the teardown deleted: that ARN alone, as the request carried it.
        let expected = arn_sentence(&arn);
        let message = assert_reports_missing(
            &router,
            &format!("{}: the read after the teardown delete", row.case),
            "GET",
            &read_uri(&arn),
            None,
            &expected,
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
            again, message,
            "case {:?}: expected the repeated read to carry {message:?}, got {again:?}",
            row.case
        );

        // However many Regions the configuration distributed to, the sentence differs in the
        // ARN alone: strip the ARN out and what is left is one and the same fixed text.
        let skeleton = message.replace(arn.as_str(), "<arn>");
        let template = arn_sentence("<arn>");
        assert_eq!(
            skeleton, template,
            "case {:?}: expected the fixed text {template:?}, got {skeleton:?}",
            row.case
        );
    }
}
