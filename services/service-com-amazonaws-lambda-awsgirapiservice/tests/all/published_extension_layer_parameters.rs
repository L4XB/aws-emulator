// SPDX-License-Identifier: CC0-1.0

//! The AWS-PUBLISHED public parameters that carry the ARN of a LAMBDA LAYER AWS publishes,
//! driven over the two services that decide them: Systems Manager serves the read of AWS's own
//! `/aws/service` hierarchy, and Lambda publishes the layer version each name resolves to.
//!
//! RULE under test: a public parameter of AWS's published `/aws/service` hierarchy is served
//! read-only to every caller in every Region, and it resolves to an identifier of a resource
//! the service that publishes it really serves — so a name that advertises a layer resolves to
//! a layer version ARN of the Region the read was made in, that same service's own by-ARN read
//! answers for, and a function's `Layers` mounts.
//!
//! The name is served by one service's read path and the value it resolves to is another
//! service's resource, so the two can only be seen to agree where both are mounted over one
//! engine — which is what this suite does, in the crate that PUBLISHES the layer: its own test
//! target already links Systems Manager, so nothing here needs the assembled router.
//!
//! The rows span what the rule generalises over: WHICH publisher advertises the layer (the AWS
//! Parameters and Secrets Lambda Extension, AWS Secrets Manager User Guide, "Use AWS Secrets
//! Manager secrets in AWS Lambda functions"; and the AWS Cloud Extensions runtime layer), WHICH
//! name form that publisher uses (an architecture level with a newest-version leaf, and a
//! single leaf naming what is published and its architecture), each architecture a publisher
//! publishes a build for and each spelling of the 64-bit x86 level, each read of Parameter
//! Store that can reach a published name (the single read, the batch read and the hierarchy
//! read), and two Regions, because a layer is a regional resource and the ARN a read reports
//! carries the Region it was read in. The published VERSION is not a row: AWS republishes such
//! a layer per Region, so what is asserted of it is that the ARN names a version this endpoint
//! serves, not which number it is.

use std::collections::BTreeSet;
use std::sync::Arc;

use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

/// The account every ARN of this emulator carries.
const ACCOUNT: &str = "000000000000";

/// The execution role a create below names, and the deployment package it uploads: an empty
/// archive, because nothing here runs a handler.
const ROLE: &str = "arn:aws:iam::000000000000:role/service-role/lambda-exec";
/// See [`ROLE`].
const ZIP_FILE: &str = "UEsFBgAAAAAAAAAAAAAAAAAAAAAAAA==";

/// The hierarchy of AWS's published namespace the extension's layer ARN is advertised under
/// (AWS Secrets Manager User Guide, "Use AWS Secrets Manager secrets in AWS Lambda
/// functions").
const PUBLISHED_PATH: &str = "/aws/service/aws-parameters-and-secrets-lambda-extension";

/// The hierarchy of that same namespace the AWS Cloud Extensions runtime layer's ARN is
/// advertised under, in the name form THAT publisher uses: one leaf per architecture.
const CLOUD_EXTENSIONS_PATH: &str = "/aws/service/aws-cloudextensions";

/// The bare layer names the extension's two builds are published under.
const X86_LAYER: &str = "AWS-Parameters-and-Secrets-Lambda-Extension";
const ARM64_LAYER: &str = "AWS-Parameters-and-Secrets-Lambda-Extension-Arm64";

/// The bare layer names the Cloud Extensions runtime's two builds are published under.
const CLOUD_EXTENSIONS_X86_LAYER: &str = "AWS-CloudExtensions-Runtime";
const CLOUD_EXTENSIONS_ARM64_LAYER: &str = "AWS-CloudExtensions-Runtime-Arm64";

/// The `ParameterType` and `ParameterDataType` AWS's published parameters are reported as:
/// the modelled `String` type and the default data type (`smithy_query(query="doc",
/// shape="Parameter", member="DataType")` — "The default is text").
const PUBLISHED_TYPE: &str = "String";
const PUBLISHED_DATA_TYPE: &str = "text";

/// The two Regions every row is read in: a layer is a regional resource, so the ARN a read
/// reports has to be of the Region the read was made in.
const REGIONS: &[&str] = &["us-east-1", "eu-west-1"];

/// The runtime and handler the function of each row declares, and how long one invocation
/// would be given. Nothing here invokes; the function exists to mount the layer.
const RUNTIME: &str = "python3.12";
const HANDLER: &str = "index.handler";

/// One published name, and the build it addresses.
struct Row {
    /// What makes this row different from the others.
    case: &'static str,
    /// The hierarchy its publisher advertises in.
    namespace: &'static str,
    /// The public parameter name it is read by — that hierarchy followed by the form its
    /// publisher addresses one architecture's build in.
    name: &'static str,
    /// The bare layer name that build is published under.
    layer: &'static str,
    /// The instruction set architecture that build declares, as the model's `Architecture`
    /// enum spells it (`smithy_query(query="shape", shape="Architecture")`).
    architecture: &'static str,
}

/// Every published name of the two hierarchies, and the build each addresses.
const ROWS: &[Row] = &[
    Row {
        case: "the short spelling of the extension's 64-bit x86 level",
        namespace: PUBLISHED_PATH,
        name: "/aws/service/aws-parameters-and-secrets-lambda-extension/x86/latest",
        layer: X86_LAYER,
        architecture: "x86_64",
    },
    Row {
        case: "the enum's spelling of the extension's 64-bit x86 level",
        namespace: PUBLISHED_PATH,
        name: "/aws/service/aws-parameters-and-secrets-lambda-extension/x86_64/latest",
        layer: X86_LAYER,
        architecture: "x86_64",
    },
    Row {
        case: "the extension's 64-bit Arm level, a build and a layer of its own",
        namespace: PUBLISHED_PATH,
        name: "/aws/service/aws-parameters-and-secrets-lambda-extension/arm64/latest",
        layer: ARM64_LAYER,
        architecture: "arm64",
    },
    Row {
        case: "the Cloud Extensions runtime layer for 64-bit x86, a single-leaf name form",
        namespace: CLOUD_EXTENSIONS_PATH,
        name: "/aws/service/aws-cloudextensions/lambda-layer-x86_64",
        layer: CLOUD_EXTENSIONS_X86_LAYER,
        architecture: "x86_64",
    },
    Row {
        case: "the Cloud Extensions runtime layer for 64-bit Arm",
        namespace: CLOUD_EXTENSIONS_PATH,
        name: "/aws/service/aws-cloudextensions/lambda-layer-arm64",
        layer: CLOUD_EXTENSIONS_ARM64_LAYER,
        architecture: "arm64",
    },
];

/// The namespaces the rows read, each with a name of ITS own form that nothing is published
/// under — the contrast every suite below carries, so a miss is the NAME missing rather than
/// the namespace being closed.
const NAMESPACES: &[(&str, &str)] = &[
    (
        PUBLISHED_PATH,
        "/aws/service/aws-parameters-and-secrets-lambda-extension/sparc64/latest",
    ),
    (
        CLOUD_EXTENSIONS_PATH,
        "/aws/service/aws-cloudextensions/lambda-layer-sparc64",
    ),
];

impl Row {
    /// The public parameter name this row is read by.
    fn parameter(&self) -> String {
        self.name.to_string()
    }

    /// The hierarchy the name lies in — "the parameter name except the last part of the
    /// parameter" (`GetParametersByPathRequest$Path`), which is the path a level-by-level
    /// hierarchy read reports it under.
    fn hierarchy(&self) -> String {
        let (above, _leaf) = self
            .name
            .rsplit_once('/')
            .unwrap_or_else(|| panic!("a published name is hierarchical: {}", self.name));
        above.to_string()
    }
}

/// Both services over ONE shared engine, as `core/router/src/lib.rs` mounts them.
fn emulator() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    // Nothing here signs: the `Authorization` header carries only the credential scope, which
    // is where each service reads the Region and the caller's access key id.
    router.set_request_authentication(false);
    router.register_service(service_com_amazonaws_ssm_amazonssm::EmulatedService::new(
        Arc::clone(&engine),
    ));
    router.register_service(
        service_com_amazonaws_lambda_awsgirapiservice::EmulatedService::new(engine),
    );
    router
}

/// A SigV4 `Authorization` header whose credential scope names `signing_name` and `region`.
fn authorization(region: &str, signing_name: &str) -> String {
    format!(
        "AWS4-HMAC-SHA256 Credential=AKIDTESTPUBLISHED/20260101/{region}/{signing_name}/\
         aws4_request, SignedHeaders=host, Signature=0000"
    )
}

/// The wire error code of an answer, as the short shape name a client reads (`""` on a
/// success).
fn error_code(headers: &http::HeaderMap, body: &Value) -> String {
    let raw = body
        .get("__type")
        .and_then(Value::as_str)
        .map(str::to_string)
        .or_else(|| {
            headers
                .get("x-amzn-errortype")
                .and_then(|value| value.to_str().ok())
                .map(str::to_string)
        })
        .unwrap_or_default();
    raw.split('#').next_back().unwrap_or(&raw).to_string()
}

/// One Systems Manager call on its `awsJson1_1` wire, answered with the status, the wire error
/// code and the JSON body.
async fn ssm(
    router: &MultiServiceRouter,
    region: &str,
    operation: &str,
    body: &Value,
) -> (u16, String, Value) {
    let host = format!("ssm.{region}.amazonaws.com");
    let request = http::Request::builder()
        .method("POST")
        .uri(format!("https://{host}/"))
        .header("host", &host)
        .header("content-type", "application/x-amz-json-1.1")
        .header("x-amz-target", format!("AmazonSSM.{operation}"))
        .header("authorization", authorization(region, "ssm"))
        .body(Bytes::from(
            serde_json::to_vec(body).expect("the request body serializes"),
        ))
        .expect("a well-formed awsJson1_1 request");
    answered(router, request).await
}

/// One AWS Lambda call on its `restJson1` wire, answered the same way.
async fn lambda(
    router: &MultiServiceRouter,
    region: &str,
    method: &str,
    uri: &str,
    body: Option<&Value>,
) -> (u16, String, Value) {
    let host = format!("lambda.{region}.amazonaws.com");
    let payload = body.map_or_else(Bytes::new, |document| {
        Bytes::from(serde_json::to_vec(document).expect("the request body serializes"))
    });
    let request = http::Request::builder()
        .method(method)
        .uri(format!("https://{host}{uri}"))
        .header("host", &host)
        .header("content-type", "application/json")
        .header("authorization", authorization(region, "lambda"))
        .body(payload)
        .expect("a well-formed restJson1 request");
    answered(router, request).await
}

/// Dispatch one request and read the answer every helper above reports.
async fn answered(
    router: &MultiServiceRouter,
    request: http::Request<Bytes>,
) -> (u16, String, Value) {
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let headers = response.headers().clone();
    let raw = response.into_body();
    let parsed: Value = if raw.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&raw)
            .unwrap_or_else(|_| Value::String(String::from_utf8_lossy(&raw).to_string()))
    };
    let code = error_code(&headers, &parsed);
    (status, code, parsed)
}

/// The `Name`s a hierarchy or batch read reported, as a set.
fn names(parameters: &Value, case: &str) -> BTreeSet<String> {
    parameters
        .as_array()
        .unwrap_or_else(|| panic!("case {case:?}: expected a list of parameters, got {parameters}"))
        .iter()
        .map(|parameter| {
            parameter["Name"]
                .as_str()
                .unwrap_or_else(|| {
                    panic!("case {case:?}: every reported parameter carries a Name: {parameter}")
                })
                .to_string()
        })
        .collect()
}

/// The layer version `arn` names, as `(the bare layer name, the version number)` — or the
/// reason it is no layer version ARN of `region`.
fn layer_version_named(region: &str, arn: &str) -> Result<(String, i64), String> {
    let prefix = format!("arn:aws:lambda:{region}:{ACCOUNT}:layer:");
    let resource = arn
        .strip_prefix(&prefix)
        .ok_or_else(|| format!("expected an ARN starting {prefix:?}"))?;
    let (name, version) = resource
        .rsplit_once(':')
        .ok_or_else(|| "expected the version appended to the layer ARN".to_string())?;
    let version: i64 = version
        .parse()
        .map_err(|_| format!("expected a version number, got {version:?}"))?;
    if version < 1 {
        return Err(format!("expected a version of at least 1, got {version}"));
    }
    Ok((name.to_string(), version))
}

/// RULE: the published parameter of each name is served in every Region and resolves to the ARN
/// of a layer version Lambda itself serves there — the by-ARN read answers for it, and a
/// function mounts it without the account having published a layer of its own.
#[tokio::test]
async fn the_published_extension_parameter_resolves_to_a_layer_version_lambda_serves() {
    let router = emulator();

    for region in REGIONS {
        for (index, row) in ROWS.iter().enumerate() {
            let name = row.parameter();
            let case = format!("{} in {region}", row.case);

            let (status, code, read) =
                ssm(&router, region, "GetParameter", &json!({ "Name": name })).await;
            assert_eq!(
                (status, code.as_str()),
                (200, ""),
                "case {case}: expected the published name to be served, got {status} {code:?}: \
                 {read}"
            );
            let parameter = &read["Parameter"];
            assert_eq!(
                (
                    parameter["Name"].as_str(),
                    parameter["Type"].as_str(),
                    parameter["DataType"].as_str()
                ),
                (
                    Some(name.as_str()),
                    Some(PUBLISHED_TYPE),
                    Some(PUBLISHED_DATA_TYPE)
                ),
                "case {case}: expected the name echoed as a {PUBLISHED_TYPE} parameter \
                 carrying {PUBLISHED_DATA_TYPE}, got {read}"
            );
            let value = parameter["Value"].as_str().unwrap_or_default().to_string();
            let (named_layer, version) = layer_version_named(region, &value)
                .unwrap_or_else(|why| panic!("case {case}: {why}, got {value:?}"));
            assert_eq!(
                named_layer, row.layer,
                "case {case}: expected the value to name the layer {:?}, got {value:?}",
                row.layer
            );

            // The service that PUBLISHES the layer answers for that very ARN: the parameter
            // advertises no version Lambda does not serve.
            let (status, code, held) = lambda(
                &router,
                region,
                "GET",
                &format!("/2018-10-31/layers?find=LayerVersion&Arn={value}"),
                None,
            )
            .await;
            assert_eq!(
                (status, code.as_str()),
                (200, ""),
                "case {case}: expected Lambda's by-ARN read to serve {value:?}, got {status} \
                 {code:?}: {held}"
            );
            assert_eq!(
                (
                    held["LayerVersionArn"].as_str(),
                    held["Version"].as_i64(),
                    held["CompatibleArchitectures"].as_array().map(|list| {
                        list.iter()
                            .filter_map(Value::as_str)
                            .map(str::to_string)
                            .collect::<Vec<String>>()
                    }),
                ),
                (
                    Some(value.as_str()),
                    Some(version),
                    Some(vec![row.architecture.to_string()])
                ),
                "case {case}: expected the version's own ARN, number and architecture, got \
                 {held}"
            );

            // And a function MOUNTS it: the ARN a client resolved by name is a layer version
            // `Layers` accepts, reported back on the function's own configuration.
            let function = format!("xpub-layer-{region}-{index}");
            let (status, code, created) = lambda(
                &router,
                region,
                "POST",
                "/2015-03-31/functions",
                Some(&json!({
                    "FunctionName": function,
                    "Role": ROLE,
                    "Runtime": RUNTIME,
                    "Handler": HANDLER,
                    "Architectures": [row.architecture],
                    "Code": { "ZipFile": ZIP_FILE },
                    "Layers": [value],
                })),
            )
            .await;
            assert_eq!(
                (status, code.as_str()),
                (201, ""),
                "case {case}: expected the create to mount the published layer, got {status} \
                 {code:?}: {created}"
            );
            assert_eq!(
                created["Layers"][0]["Arn"].as_str(),
                Some(value.as_str()),
                "case {case}: expected the created function to carry the mounted layer, got \
                 {created}"
            );

            let (status, code, configuration) = lambda(
                &router,
                region,
                "GET",
                &format!("/2015-03-31/functions/{function}/configuration"),
                None,
            )
            .await;
            assert_eq!(
                (status, code.as_str()),
                (200, ""),
                "case {case}: expected the function's configuration to be read back, got \
                 {status} {code:?}: {configuration}"
            );
            assert_eq!(
                configuration["Layers"][0]["Arn"].as_str(),
                Some(value.as_str()),
                "case {case}: expected the read-back configuration to carry the mounted \
                 layer, got {configuration}"
            );
        }
    }
}

/// RULE: a published name resolves through every read of Parameter Store that can reach it —
/// the batch read reports it beside the names it could not resolve, and the hierarchy read
/// reports exactly the names published under the path it was given, whichever publisher's form
/// those names carry.
#[tokio::test]
async fn every_read_of_parameter_store_reaches_the_published_hierarchy() {
    let router = emulator();
    let region = REGIONS[0];
    let published: BTreeSet<String> = ROWS.iter().map(Row::parameter).collect();
    // One name of each publisher's own form that nothing is published under.
    let unpublished: BTreeSet<String> = NAMESPACES
        .iter()
        .map(|(_, absent)| (*absent).to_string())
        .collect();

    let mut asked: Vec<String> = published.iter().cloned().collect();
    asked.extend(unpublished.iter().cloned());
    let (status, code, batch) =
        ssm(&router, region, "GetParameters", &json!({ "Names": asked })).await;
    assert_eq!(
        (status, code.as_str()),
        (200, ""),
        "case \"the batch read\": expected HTTP 200, got {status} {code:?}: {batch}"
    );
    assert_eq!(
        names(&batch["Parameters"], "the batch read"),
        published,
        "case \"the batch read\": expected every published name resolved, got {batch}"
    );
    assert_eq!(
        batch["InvalidParameters"].as_array().map(|list| list
            .iter()
            .filter_map(Value::as_str)
            .map(str::to_string)
            .collect::<BTreeSet<String>>()),
        Some(unpublished.clone()),
        "case \"the batch read\": expected only the unpublished names reported invalid, got \
         {batch}"
    );

    for (namespace, _absent) in NAMESPACES {
        let case = format!("the recursive read of {namespace}");
        let (status, code, recursive) = ssm(
            &router,
            region,
            "GetParametersByPath",
            &json!({ "Path": namespace, "Recursive": true }),
        )
        .await;
        assert_eq!(
            (status, code.as_str()),
            (200, ""),
            "case {case:?}: expected HTTP 200, got {status} {code:?}: {recursive}"
        );
        let under: BTreeSet<String> = ROWS
            .iter()
            .filter(|row| row.namespace == *namespace)
            .map(Row::parameter)
            .collect();
        assert_eq!(
            names(&recursive["Parameters"], &case),
            under,
            "case {case:?}: expected exactly the names published there, got {recursive}"
        );
    }

    for row in ROWS {
        let level = row.hierarchy();
        let (status, code, listed) = ssm(
            &router,
            region,
            "GetParametersByPath",
            &json!({ "Path": level }),
        )
        .await;
        assert_eq!(
            (status, code.as_str()),
            (200, ""),
            "case {:?}: expected HTTP 200 from the level's own read, got {status} {code:?}: \
             {listed}",
            row.case
        );
        let at_level: BTreeSet<String> = ROWS
            .iter()
            .filter(|other| other.hierarchy() == level)
            .map(Row::parameter)
            .collect();
        assert_eq!(
            names(&listed["Parameters"], row.case),
            at_level,
            "case {:?}: expected the names published at {level}, got {listed}",
            row.case
        );
    }
}

/// RULE: only the names AWS publishes are served — a name of a published hierarchy that nothing
/// is published under is reported absent, whichever publisher's form it carries, and a layer
/// version ARN of a layer nothing published is served by neither the by-ARN read nor a
/// function's `Layers`.
#[tokio::test]
async fn nothing_unpublished_is_served_under_the_hierarchy() {
    let router = emulator();
    let region = REGIONS[0];

    for (namespace, unpublished) in NAMESPACES {
        let case = format!("a name of {namespace} nothing is published under");
        let (status, code, refused) = ssm(
            &router,
            region,
            "GetParameter",
            &json!({ "Name": unpublished }),
        )
        .await;
        assert_eq!(
            (status, code.as_str()),
            (400, "ParameterNotFound"),
            "case {case:?}: expected the modelled not-found, got {status} {code:?}: {refused}"
        );
    }

    let absent = format!("arn:aws:lambda:{region}:{ACCOUNT}:layer:{X86_LAYER}-NoSuchBuild:1");
    let (status, code, answered) = lambda(
        &router,
        region,
        "GET",
        &format!("/2018-10-31/layers?find=LayerVersion&Arn={absent}"),
        None,
    )
    .await;
    assert_eq!(
        (status, code.as_str()),
        (404, "ResourceNotFoundException"),
        "case \"a layer version nothing published\": expected the modelled 404 from the \
         by-ARN read, got {status} {code:?}: {answered}"
    );

    let (status, code, answered) = lambda(
        &router,
        region,
        "POST",
        "/2015-03-31/functions",
        Some(&json!({
            "FunctionName": "xpub-extension-absent",
            "Role": ROLE,
            "Runtime": RUNTIME,
            "Handler": HANDLER,
            "Code": { "ZipFile": ZIP_FILE },
            "Layers": [absent],
        })),
    )
    .await;
    assert_eq!(
        (status, code.as_str()),
        (400, "InvalidParameterValueException"),
        "case \"a layer version nothing published\": expected the create refused, got {status} \
         {code:?}: {answered}"
    );
    assert_eq!(
        answered["message"].as_str(),
        Some(format!("Layer version {absent} does not exist.").as_str()),
        "case \"a layer version nothing published\": expected the absent-version sentence, got \
         {answered}"
    );
}
