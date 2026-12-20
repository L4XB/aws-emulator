// SPDX-License-Identifier: CC0-1.0

//! End-to-end HTTP tests for the Systems Manager parameters this service resolves before it
//! writes anything.
//!
//! Every case drives the real wire path — the production `MultiServiceRouter`, restJson1
//! serialization, the modelled-constraint walk and the handlers — so what is asserted is what a
//! signed AWS SDK request observes. The emulator's own Systems Manager is mounted beside
//! imagebuilder on one engine, exactly the way the assembled emulator runs them, so the
//! Parameter Store a lookup is answered from is the one a `PutParameter` really wrote.
//!
//! The rules under test:
//!
//! * a distribution's `ssmParameterConfigurations` output names a parameter "in the target
//!   Region or account. The image distribution creates the Parameter if it doesn't already
//!   exist. Otherwise, it updates the parameter"
//!   (`smithy_query(query="shape",shape="SsmParameterConfiguration")`) — so a parameter that is
//!   not there is one the distribution would mint and is accepted, while a parameter that IS
//!   there has to be one the output could write: of the `String` type one image identifier is
//!   held as, under the data type the output writes, which is `aws:ec2:image` when the request
//!   declares none. An existing parameter that is neither refuses the call HTTP 400
//!   `InvalidParameterValueException`, naming the output's own member at the positions the
//!   entry and the output sit at, with nothing stored and nothing changed;
//! * `parentImage` may name "an Amazon Web Services Systems Manager (SSM) Parameter Store
//!   Parameter, prefixed by `ssm:`, followed by the parameter name or ARN", which Image Builder
//!   resolves at create time: a parameter the Parameter Store holds nothing under is reported
//!   MISSING (`ResourceNotFoundException` naming the `SsmParameter` resource and the parameter),
//!   a parameter holding something that is no AMI id is refused as that parameter's value
//!   (`InvalidParameterValueException`), and a parameter holding an AMI id is the base image the
//!   stored recipe reports.
//!
//! The rows span what the rules generalise over: whether the parameter exists, its type, its
//! data type, the data type the request declares (including none at all), the position of the
//! entry and of the output a refusal addresses, and which call — the create or the update —
//! carried the list.

use std::sync::Arc;

use serde_json::{json, Map, Value};
use smithy_server_runtime::{EmbeddedEmulator, MultiServiceRouter};

/// The Region every call here is signed for; the ARNs it creates carry it.
const REGION: &str = "us-west-2";

/// The canonical emulator account (`engine::EMULATOR_ACCOUNT_ID`) every ARN carries.
const ACCOUNT: &str = "000000000000";

/// The error this service refuses a parameter value with
/// (`smithy_query(query="shape",shape="InvalidParameterValueException")`: a client error,
/// `@httpError` 400).
const INVALID_PARAMETER_VALUE: &str = "InvalidParameterValueException";

/// The error this service reports a resource a request references and it cannot find with
/// (`smithy_query(query="shape",shape="ResourceNotFoundException")`: a client error,
/// `@httpError` 404).
const RESOURCE_NOT_FOUND: &str = "ResourceNotFoundException";

/// Another Region a configuration distributes to, which holds its own parameters.
const OTHER_REGION: &str = "eu-central-1";

/// An AMI id no image catalog holds, in the form Amazon EC2 prints one: what a parameter of
/// the `text` data type may hold, which this service resolves no further.
const AMI_ID: &str = "ami-0123456789abcdef0";

/// One emulator: imagebuilder, Systems Manager and Amazon EC2 on a single shared engine behind
/// the production router — what `build_router` assembles, narrowed to the services under test.
///
/// Amazon EC2 is mounted because the Parameter Store validates a put of the `aws:ec2:image`
/// data type against the account's own image catalog, which is EC2's: a parameter of that data
/// type is seeded here with an AMI id that catalog really holds ([`held_ami_id`]).
fn emulator() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(
        service_com_amazonaws_imagebuilder_imagebuilder::EmulatedService::new(Arc::clone(&engine)),
    );
    router.register_service(service_com_amazonaws_ssm_amazonssm::EmulatedService::new(
        Arc::clone(&engine),
    ));
    router.register_service(service_com_amazonaws_ec2_amazonec2::EmulatedService::new(
        engine,
    ));
    router
}

/// One AMI id the account's own image catalog holds, read from EC2 rather than written here:
/// the published images a fresh account already has are the ones an image parameter can carry.
///
/// That catalog is the same for every fresh engine, so one read of it serves every row.
async fn held_ami_id() -> String {
    let router = emulator();
    let callback = EmbeddedEmulator::from_router(router.clone());
    let config = ::aws_sdk_ec2::Config::builder()
        .behavior_version(::aws_sdk_ec2::config::BehaviorVersion::latest())
        .region(::aws_sdk_ec2::config::Region::new(REGION.to_string()))
        .endpoint_url(format!("https://ec2.{REGION}.amazonaws.com"))
        .credentials_provider(callback.aws_credentials_provider())
        .http_client(callback.http_client())
        .retry_config(::aws_sdk_ec2::config::retry::RetryConfig::disabled())
        .timeout_config(::aws_sdk_ec2::config::timeout::TimeoutConfig::disabled())
        .identity_cache(::aws_sdk_ec2::config::IdentityCache::no_cache())
        .stalled_stream_protection(::aws_sdk_ec2::config::StalledStreamProtectionConfig::disabled())
        .build();
    let answered = ::aws_sdk_ec2::Client::from_conf(config)
        .describe_images()
        .owners("amazon")
        .send()
        .await
        .expect("ec2:DescribeImages answers");
    answered
        .images()
        .iter()
        .filter_map(|image| image.image_id().map(str::to_string))
        .next()
        .expect("the account's own image catalog holds at least one image")
}

/// A Systems Manager client over the router's own in-process callback, addressed to `region`:
/// no socket is opened and nothing leaves the process, and the endpoint below is only the
/// address that transport routes on.
///
/// The Parameter Store holds its parameters PER REGION, so which Region a parameter is put in
/// is part of what the rows below vary.
fn ssm_client(router: &MultiServiceRouter, region: &str) -> ::aws_sdk_ssm::Client {
    let callback = EmbeddedEmulator::from_router(router.clone());
    let config = ::aws_sdk_ssm::Config::builder()
        .behavior_version(::aws_sdk_ssm::config::BehaviorVersion::latest())
        .region(::aws_sdk_ssm::config::Region::new(region.to_string()))
        .endpoint_url(format!("https://ssm.{region}.amazonaws.com"))
        .credentials_provider(callback.aws_credentials_provider())
        .http_client(callback.http_client())
        .retry_config(::aws_sdk_ssm::config::retry::RetryConfig::disabled())
        .timeout_config(::aws_sdk_ssm::config::timeout::TimeoutConfig::disabled())
        .identity_cache(::aws_sdk_ssm::config::IdentityCache::no_cache())
        .stalled_stream_protection(::aws_sdk_ssm::config::StalledStreamProtectionConfig::disabled())
        .build();
    ::aws_sdk_ssm::Client::from_conf(config)
}

/// What one row seeds the Parameter Store with: the parameter type, its data type and the value
/// it holds.
type Seeded = (::aws_sdk_ssm::types::ParameterType, &'static str, String);

/// Put `parameter` into [`REGION`]'s Parameter Store as `seeded` describes it.
async fn put_parameter(router: &MultiServiceRouter, case: &str, parameter: &str, seeded: &Seeded) {
    put_parameter_in(router, REGION, case, parameter, seeded).await;
}

/// Put `parameter` into `region`'s Parameter Store as `seeded` describes it, through Systems
/// Manager's own API, and assert the write landed.
async fn put_parameter_in(
    router: &MultiServiceRouter,
    region: &str,
    case: &str,
    parameter: &str,
    seeded: &Seeded,
) {
    let (parameter_type, data_type, value) = seeded;
    let answered = ssm_client(router, region)
        .put_parameter()
        .name(parameter)
        .value(value)
        .r#type(parameter_type.clone())
        .data_type(*data_type)
        .overwrite(true)
        .send()
        .await;
    assert!(
        answered.is_ok(),
        "case {case:?}: expected ssm:PutParameter to store {parameter:?} in {region}, got \
         {answered:?}"
    );
    // "a successful HTTP 200 response does not guarantee that your parameter was successfully
    // created or updated", so the seed is confirmed by READING the parameter back rather than
    // by the put's own answer.
    let held = ssm_client(router, region)
        .get_parameter()
        .name(parameter)
        .send()
        .await;
    let read_value = held
        .as_ref()
        .ok()
        .and_then(|answer| answer.parameter())
        .and_then(|held| held.value());
    assert_eq!(
        read_value,
        Some(value.as_str()),
        "case {case:?}: expected the seeded parameter {parameter:?} in {region} to hold \
         {value:?}, got {held:?}"
    );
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

/// Status and parsed body of one imagebuilder call; the error code is folded into the body as
/// `__type`, so the header and the body are read as one.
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

/// `CreateDistributionConfiguration` for `name` over `distributions`.
async fn create(router: &MultiServiceRouter, name: &str, distributions: &Value) -> (u16, Value) {
    let mut body = Map::new();
    body.insert("name".to_string(), json!(name));
    body.insert("clientToken".to_string(), json!(format!("create-{name}")));
    body.insert("distributions".to_string(), distributions.clone());
    call(
        router,
        "PUT",
        "/CreateDistributionConfiguration",
        Some(&Value::Object(body)),
    )
    .await
}

/// `UpdateDistributionConfiguration` replacing `arn`'s list with `distributions`.
async fn update(
    router: &MultiServiceRouter,
    arn: &str,
    token: &str,
    distributions: &Value,
) -> (u16, Value) {
    let body = json!({
        "distributionConfigurationArn": arn,
        "clientToken": token,
        "description": "the description the refused update must not change",
        "distributions": distributions.clone(),
    });
    call(router, "PUT", "/UpdateDistributionConfiguration", Some(&body)).await
}

/// `GetDistributionConfiguration` for `arn`.
async fn get_configuration(router: &MultiServiceRouter, arn: &str) -> (u16, Value) {
    call(
        router,
        "GET",
        &format!("/GetDistributionConfiguration?distributionConfigurationArn={arn}"),
        None,
    )
    .await
}

/// `CreateImageRecipe` building from `parent_image`.
async fn create_recipe(
    router: &MultiServiceRouter,
    name: &str,
    parent_image: &str,
) -> (u16, Value) {
    let body = json!({
        "name": name,
        "semanticVersion": "1.0.0",
        "parentImage": parent_image,
        "clientToken": format!("recipe-{name}"),
    });
    call(router, "PUT", "/CreateImageRecipe", Some(&body)).await
}

/// `GetImageRecipe` for `arn`.
async fn get_recipe(router: &MultiServiceRouter, arn: &str) -> (u16, Value) {
    call(
        router,
        "GET",
        &format!("/GetImageRecipe?imageRecipeArn={arn}"),
        None,
    )
    .await
}

/// The ARN a distribution configuration named `normalized` carries in [`REGION`].
fn configuration_arn(normalized: &str) -> String {
    format!("arn:aws:imagebuilder:{REGION}:{ACCOUNT}:distribution-configuration/{normalized}")
}

/// The ARN an image recipe of `name` at its first version carries in [`REGION`].
fn recipe_arn(name: &str) -> String {
    format!("arn:aws:imagebuilder:{REGION}:{ACCOUNT}:image-recipe/{name}/1.0.0")
}

/// The error code a refusal carries, from `__type`.
fn error_code(case: &str, body: &Value) -> String {
    body.get("__type")
        .and_then(Value::as_str)
        .unwrap_or_else(|| panic!("case {case:?}: expected an error shape, got {body}"))
        .rsplit(['#', '/'])
        .next()
        .expect("a non-empty error type")
        .to_string()
}

/// The `message` of a refusal.
fn error_message(case: &str, body: &Value) -> String {
    body.get("message")
        .and_then(Value::as_str)
        .unwrap_or_else(|| panic!("case {case:?}: expected a message member in {body}"))
        .to_string()
}

/// Assert the answer is a refusal carrying `status`, `code` and `message`.
fn assert_refused(case: &str, status: u16, body: &Value, expected: u16, code: &str, message: &str) {
    assert_eq!(
        status, expected,
        "case {case:?}: expected HTTP {expected}, got {status} with {body}"
    );
    let actual_code = error_code(case, body);
    assert_eq!(
        actual_code, code,
        "case {case:?}: expected the error code {code:?}, got {actual_code:?} with {body}"
    );
    let actual_message = error_message(case, body);
    assert_eq!(
        actual_message, message,
        "case {case:?}: expected the message {message:?}, got {actual_message:?}"
    );
}

/// The sentence an output whose parameter exists under another type is refused with.
fn type_message(entry: usize, output: usize, parameter: &str) -> String {
    format!(
        "The value supplied for parameter \
         'distributions[{entry}].ssmParameterConfigurations[{output}].parameterName' is not \
         valid. Parameter '{parameter}' exists but is not of type String."
    )
}

/// The sentence an output whose parameter exists under another data type is refused with.
fn data_type_message(entry: usize, output: usize, parameter: &str, data_type: &str) -> String {
    format!(
        "The value supplied for parameter \
         'distributions[{entry}].ssmParameterConfigurations[{output}].dataType' is not valid. \
         Parameter '{parameter}' exists but is not of specified data-type {data_type}."
    )
}

/// One `distributions` entry distributing to `region` through the Parameter Store outputs
/// `outputs`, each a parameter name with the data type the request declares for it, if any.
fn entry(region: &str, outputs: &[(&str, Option<&str>)]) -> Value {
    let outputs: Vec<Value> = outputs
        .iter()
        .map(|(parameter, data_type)| {
            let mut output = Map::new();
            output.insert("parameterName".to_string(), json!(parameter));
            if let Some(data_type) = data_type {
                output.insert("dataType".to_string(), json!(data_type));
            }
            Value::Object(output)
        })
        .collect();
    json!({ "region": region, "ssmParameterConfigurations": outputs })
}

/// RULE: an output naming a parameter the Parameter Store already holds is accepted only when
/// that parameter is of type `String` and of the data type the output writes — the one the
/// request declared, else `aws:ec2:image` — and a parameter that is not there is one the
/// distribution would create, so it is accepted. A refused create stores nothing.
#[tokio::test]
async fn an_existing_parameter_is_read_against_the_output_that_would_write_it() {
    use ::aws_sdk_ssm::types::ParameterType;

    // The image data type's own validation is the account's image catalog, so a parameter of
    // that data type holds an id that catalog really serves.
    let held = held_ami_id().await;

    // (case, what the Parameter Store already holds, the dataType the output declares,
    //  the refusal expected of the call)
    enum Expected {
        Accepted,
        /// The parameter is held under another type.
        OfAnotherType,
        /// The parameter is held under another data type; carries the one in force.
        OfAnotherDataType(&'static str),
    }
    let rows: Vec<(&str, Option<Seeded>, Option<&str>, Expected)> = vec![
        (
            "a parameter nothing holds, written with no data type declared",
            None,
            None,
            Expected::Accepted,
        ),
        (
            "a parameter nothing holds, written as an image parameter",
            None,
            Some("aws:ec2:image"),
            Expected::Accepted,
        ),
        (
            "an image parameter written with no data type declared",
            Some((ParameterType::String, "aws:ec2:image", held.clone())),
            None,
            Expected::Accepted,
        ),
        (
            "an image parameter written as an image parameter",
            Some((ParameterType::String, "aws:ec2:image", held.clone())),
            Some("aws:ec2:image"),
            Expected::Accepted,
        ),
        (
            "a text parameter written as a text parameter",
            Some((ParameterType::String, "text", "golden".to_string())),
            Some("text"),
            Expected::Accepted,
        ),
        (
            "a text parameter written with no data type declared",
            Some((ParameterType::String, "text", "golden".to_string())),
            None,
            Expected::OfAnotherDataType("aws:ec2:image"),
        ),
        (
            "a text parameter written as an image parameter",
            Some((ParameterType::String, "text", "golden".to_string())),
            Some("aws:ec2:image"),
            Expected::OfAnotherDataType("aws:ec2:image"),
        ),
        (
            "an image parameter written as a text parameter",
            Some((ParameterType::String, "aws:ec2:image", held.clone())),
            Some("text"),
            Expected::OfAnotherDataType("text"),
        ),
        (
            "a string-list parameter written with no data type declared",
            Some((
                ParameterType::StringList,
                "text",
                "golden,other".to_string(),
            )),
            None,
            Expected::OfAnotherType,
        ),
        (
            // The TYPE is read before the data type, so a parameter of another type is
            // refused as the name that pointed at it even where the data types agree.
            "a string-list parameter written as a text parameter",
            Some((
                ParameterType::StringList,
                "text",
                "golden,other".to_string(),
            )),
            Some("text"),
            Expected::OfAnotherType,
        ),
    ];

    for (index, (case, seeded, declared, expected)) in rows.into_iter().enumerate() {
        let router = emulator();
        let parameter = format!("/golden/images/{index}");
        if let Some(seeded) = &seeded {
            put_parameter(&router, case, &parameter, seeded).await;
        }

        let name = format!("ssm-output-{index}");
        let distributions = json!([entry(REGION, &[(parameter.as_str(), declared)])]);
        let (status, answer) = create(&router, &name, &distributions).await;
        let arn = configuration_arn(&name);

        match expected {
            Expected::Accepted => {
                assert_eq!(
                    status, 200,
                    "case {case:?}: expected HTTP 200, got {status} with {answer}"
                );
                let (status, read) = get_configuration(&router, &arn).await;
                assert_eq!(
                    status, 200,
                    "case {case:?}: expected the stored configuration to read back, got {status} \
                     with {read}"
                );
            }
            Expected::OfAnotherType => {
                assert_refused(
                    case,
                    status,
                    &answer,
                    400,
                    INVALID_PARAMETER_VALUE,
                    &type_message(0, 0, &parameter),
                );
            }
            Expected::OfAnotherDataType(in_force) => {
                assert_refused(
                    case,
                    status,
                    &answer,
                    400,
                    INVALID_PARAMETER_VALUE,
                    &data_type_message(0, 0, &parameter, in_force),
                );
            }
        }

        if status != 200 {
            // A refused create stored nothing, so the ARN its name would have carried names no
            // configuration at all.
            let (status, read) = get_configuration(&router, &arn).await;
            assert_eq!(
                status, 404,
                "case {case:?}: expected the refused create to have stored nothing, got {status} \
                 with {read}"
            );
        }
    }
}

/// RULE: the refusal addresses the OUTPUT that broke the requirement, at the position of the
/// entry it sits on and of the output inside that entry — the first one a request would fail
/// on.
#[tokio::test]
async fn the_refusal_addresses_the_position_the_output_sits_at() {
    use ::aws_sdk_ssm::types::ParameterType;

    let router = emulator();
    // One text parameter, named by outputs sitting at different positions below, and one image
    // parameter every other output names, which no rule refuses. The Parameter Store holds its
    // parameters per Region and an output names the parameter "in the target Region", so each
    // Region a row distributes to holds both.
    let held = held_ami_id().await;
    for region in [REGION, OTHER_REGION] {
        put_parameter_in(
            &router,
            region,
            "seed the text parameter",
            "/golden/text",
            &(ParameterType::String, "text", "golden".to_string()),
        )
        .await;
        put_parameter_in(
            &router,
            region,
            "seed the image parameter",
            "/golden/image",
            &(ParameterType::String, "aws:ec2:image", held.clone()),
        )
        .await;
    }

    // (case, the entries the request carried, the position refused)
    let rows: Vec<(&str, Value, (usize, usize))> = vec![
        (
            "the only output of the only entry",
            json!([entry(REGION, &[("/golden/text", None)])]),
            (0, 0),
        ),
        (
            "a later output of the only entry",
            json!([entry(
                REGION,
                &[("/golden/image", None), ("/golden/text", None)]
            )]),
            (0, 1),
        ),
        (
            "an output of a later entry",
            json!([
                entry(REGION, &[("/golden/image", None)]),
                entry(OTHER_REGION, &[("/golden/text", None)]),
            ]),
            (1, 0),
        ),
        (
            "a later output of a later entry",
            json!([
                entry(REGION, &[("/golden/image", None)]),
                entry(
                    OTHER_REGION,
                    &[("/golden/image", None), ("/golden/text", None)]
                ),
            ]),
            (1, 1),
        ),
    ];

    for (index, (case, distributions, (entry_index, output_index))) in rows.into_iter().enumerate()
    {
        let name = format!("ssm-output-position-{index}");
        let (status, answer) = create(&router, &name, &distributions).await;
        assert_refused(
            case,
            status,
            &answer,
            400,
            INVALID_PARAMETER_VALUE,
            &data_type_message(entry_index, output_index, "/golden/text", "aws:ec2:image"),
        );
    }
}

/// RULE: the parameter an output names is the one in the entry's TARGET Region — "the name of
/// the Parameter in the target Region or account" — so a parameter another Region holds is not
/// the parameter that output names.
#[tokio::test]
async fn the_parameter_read_is_the_one_in_the_target_region() {
    use ::aws_sdk_ssm::types::ParameterType;

    let router = emulator();
    let parameter = "/golden/elsewhere";
    put_parameter_in(
        &router,
        OTHER_REGION,
        "seed a text parameter in one Region only",
        parameter,
        &(ParameterType::String, "text", "golden".to_string()),
    )
    .await;

    // An output distributing to the Region that holds NO such parameter is one the distribution
    // would create there, so it is accepted ...
    let case = "an output whose target Region holds no such parameter";
    let elsewhere = json!([entry(REGION, &[(parameter, None)])]);
    let (status, answer) = create(&router, "ssm-output-elsewhere", &elsewhere).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200, got {status} with {answer}"
    );

    // ... while the same output distributing to the Region that DOES hold it is read against
    // that parameter.
    let case = "an output whose target Region holds the parameter";
    let there = json!([entry(OTHER_REGION, &[(parameter, None)])]);
    let (status, answer) = create(&router, "ssm-output-there", &there).await;
    assert_refused(
        case,
        status,
        &answer,
        400,
        INVALID_PARAMETER_VALUE,
        &data_type_message(0, 0, parameter, "aws:ec2:image"),
    );
}

/// RULE: an update's replacement list is read by the same rule, and a refused update leaves the
/// stored configuration — its distributions and its description — exactly as it was.
#[tokio::test]
async fn an_update_is_read_by_the_same_rule_and_changes_nothing() {
    use ::aws_sdk_ssm::types::ParameterType;

    let held = held_ami_id().await;

    // (case, what the Parameter Store holds, the dataType the replacement declares, the
    //  refusal expected)
    let rows: Vec<(&str, Seeded, Option<&str>, bool)> = vec![
        (
            "a text parameter written as an image parameter",
            (ParameterType::String, "text", "golden".to_string()),
            Some("aws:ec2:image"),
            true,
        ),
        (
            "a text parameter written with no data type declared",
            (ParameterType::String, "text", "golden".to_string()),
            None,
            true,
        ),
        (
            "a string-list parameter",
            (
                ParameterType::StringList,
                "text",
                "golden,other".to_string(),
            ),
            None,
            true,
        ),
        (
            "an image parameter written as an image parameter",
            (ParameterType::String, "aws:ec2:image", held.clone()),
            Some("aws:ec2:image"),
            false,
        ),
    ];

    for (index, (case, seeded, declared, refused)) in rows.into_iter().enumerate() {
        let router = emulator();
        let parameter = format!("/golden/updates/{index}");
        put_parameter(&router, case, &parameter, &seeded).await;

        // The configuration starts with an output naming a parameter nothing holds, which the
        // distribution would create — so the create is accepted whatever the row seeds.
        let name = format!("ssm-update-{index}");
        let stored = json!([entry(REGION, &[("/golden/unwritten", None)])]);
        let (status, created) = create(&router, &name, &stored).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected the create to succeed, got {status} with {created}"
        );
        let arn = configuration_arn(&name);

        let replacement = json!([entry(REGION, &[(parameter.as_str(), declared)])]);
        let (status, answer) = update(&router, &arn, "update-token", &replacement).await;

        if !refused {
            assert_eq!(
                status, 200,
                "case {case:?}: expected the update to succeed, got {status} with {answer}"
            );
            continue;
        }

        let expected = match seeded.0 {
            ParameterType::StringList => type_message(0, 0, &parameter),
            _ => data_type_message(0, 0, &parameter, declared.unwrap_or("aws:ec2:image")),
        };
        assert_refused(
            case,
            status,
            &answer,
            400,
            INVALID_PARAMETER_VALUE,
            &expected,
        );

        let (status, read) = get_configuration(&router, &arn).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected the configuration to still read back, got {status} with \
             {read}"
        );
        let configuration = read
            .get("distributionConfiguration")
            .unwrap_or_else(|| panic!("case {case:?}: expected a configuration in {read}"));
        let after = configuration.get("distributions").cloned();
        assert_eq!(
            after,
            Some(stored.clone()),
            "case {case:?}: expected the refused update to have changed no distributions, got \
             {after:?}"
        );
        let description = configuration.get("description");
        assert_eq!(
            description, None,
            "case {case:?}: expected the refused update to have written no description, got \
             {description:?}"
        );
    }
}

/// RULE: a `parentImage` naming a Systems Manager parameter is resolved before the recipe is
/// stored — a parameter nothing holds is reported as the missing `SsmParameter` it is, one
/// holding something that is no AMI id is refused as that parameter's value, and one holding an
/// AMI id is the base image the stored recipe reports.
#[tokio::test]
async fn a_parent_image_parameter_is_resolved_before_the_recipe_is_stored() {
    use ::aws_sdk_ssm::types::ParameterType;

    let held = held_ami_id().await;

    /// What the create answers for one row.
    enum Expected {
        /// The recipe is stored and reports the reference as its base image.
        Stored,
        /// No parameter is held under the name.
        Missing,
        /// The parameter holds something that is no AMI id.
        WithoutAnImage,
    }
    // (case, what the Parameter Store holds, the answer expected)
    let rows: Vec<(&str, Option<Seeded>, Expected)> = vec![
        ("a parameter nothing holds", None, Expected::Missing),
        (
            // An id of the form EC2 prints one in, held as text: the value a parameter carries
            // is the Parameter Store's own and is resolved no further, so the recipe is stored
            // whether or not the account's catalog holds that image.
            "a parameter holding an AMI id as text",
            Some((ParameterType::String, "text", AMI_ID.to_string())),
            Expected::Stored,
        ),
        (
            "a parameter holding an AMI id as an image parameter",
            Some((ParameterType::String, "aws:ec2:image", held.clone())),
            Expected::Stored,
        ),
        (
            "a parameter holding something that is no identifier",
            Some((ParameterType::String, "text", "golden".to_string())),
            Expected::WithoutAnImage,
        ),
        (
            "a parameter holding the AMI prefix with no identifier",
            Some((ParameterType::String, "text", "ami-".to_string())),
            Expected::WithoutAnImage,
        ),
        (
            "a parameter holding a list of AMI ids rather than one",
            Some((
                ParameterType::StringList,
                "text",
                format!("{AMI_ID},ami-0123456789abcdef1"),
            )),
            Expected::WithoutAnImage,
        ),
    ];

    for (index, (case, seeded, expected)) in rows.into_iter().enumerate() {
        let router = emulator();
        let parameter = format!("/golden/parents/{index}");
        if let Some(seeded) = &seeded {
            put_parameter(&router, case, &parameter, seeded).await;
        }

        let name = format!("ssm-parent-{index}");
        let reference = format!("ssm:{parameter}");
        let (status, answer) = create_recipe(&router, &name, &reference).await;
        let arn = recipe_arn(&name);

        match expected {
            Expected::Stored => {
                assert_eq!(
                    status, 200,
                    "case {case:?}: expected HTTP 200, got {status} with {answer}"
                );
                let (status, read) = get_recipe(&router, &arn).await;
                assert_eq!(
                    status, 200,
                    "case {case:?}: expected the stored recipe to read back, got {status} with \
                     {read}"
                );
                let stored = read
                    .get("imageRecipe")
                    .and_then(|recipe| recipe.get("parentImage"))
                    .and_then(Value::as_str);
                assert_eq!(
                    stored,
                    Some(reference.as_str()),
                    "case {case:?}: expected the stored recipe to build from {reference:?}, got \
                     {stored:?}"
                );
            }
            Expected::Missing => {
                assert_refused(
                    case,
                    status,
                    &answer,
                    404,
                    RESOURCE_NOT_FOUND,
                    &format!(
                        "The following required resource 'SsmParameter' cannot be found: \
                         '{parameter}'."
                    ),
                );
            }
            Expected::WithoutAnImage => {
                assert_refused(
                    case,
                    status,
                    &answer,
                    400,
                    INVALID_PARAMETER_VALUE,
                    "The value supplied for parameter 'parentImage' is not valid. The supplied \
                     SSM Parameter is not an AMI ID.",
                );
            }
        }

        if status != 200 {
            // A refused create stored nothing, so the ARN the recipe would have carried names
            // no recipe at all.
            let (status, read) = get_recipe(&router, &arn).await;
            assert_eq!(
                status, 404,
                "case {case:?}: expected the refused create to have stored nothing, got {status} \
                 with {read}"
            );
        }
    }
}
