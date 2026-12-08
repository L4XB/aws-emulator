// SPDX-License-Identifier: CC0-1.0

//! WHICH page the deep link an action's state carries names, and on WHOSE host.
//!
//! The rule under test: `ActionState$entityUrl` is the action type's published
//! `entityUrlTemplate` RESOLVED for the action and the read — the console placeholder
//! (`{Console}`) to the AWS console base of the partition the Region read for belongs to,
//! `{Region}` to that Region, and every `{Config:<property>}` reference to the action's
//! configuration value for that property — so the reported link is an absolute URL on the
//! host the resolved template names: the AWS console for an action type deep-linking into a
//! console page, and the external system's own site for one whose template names it. No part
//! of the link is an address of this emulator, which serves no console, and an action type
//! publishing no template reports no link at all.
//!
//! The rows span what the rule generalises over: the action type (a source, an invoke, a
//! deploy, an approval gate that publishes no template, a partner integration whose
//! template names the partner's own host, and ones the CALLER registered, whose template
//! names its system in each of the three forms a URL reference can take plus one that names
//! the console), the configuration values its references resolve to, the Region the state is
//! read in — across three partitions, each administered through its own console host — and
//! the endpoint the reading request addressed (an address with a port, a loopback name, a
//! bracketed IPv6 literal, an in-process caller on a served emulator, and an emulator served
//! on no port at all), which the link does not depend on.
//!
//! Every assertion goes through the router, and every published template is read back out of
//! `ListActionTypes` rather than written out here: what is asserted is that the state
//! resolves the PUBLISHED template onto its own console, with the rows the issue cited
//! pinned to the literal URL they must report.

use serde_json::{json, Value};

use crate::pipeline_lifecycle::{build_stage, source_stage, Emulator, ROLE_ARN};

/// The scheme a console base is reached over.
const CONSOLE_SCHEME: &str = "https://";

/// The AWS console base a deep link into the console of `region`'s partition opens at,
/// written out here rather than read off the implementation.
///
/// Source: the console host of each partition whose Regions carry a label prefix of their
/// own — `console.amazonaws.cn` for the China Regions (`cn-`) and
/// `console.amazonaws-us-gov.com` for the GovCloud Regions (`us-gov-`) — and
/// `console.aws.amazon.com` for every Region of the commercial partition. Which REGION's
/// page the console then shows is the template's own `{Region}` placeholder, not the host.
pub(crate) fn console_base(region: &str) -> String {
    let host = if region.starts_with("cn-") {
        "console.amazonaws.cn"
    } else if region.starts_with("us-gov-") {
        "console.amazonaws-us-gov.com"
    } else {
        "console.aws.amazon.com"
    };
    format!("{CONSOLE_SCHEME}{host}")
}

/// One row of the table.
struct Row {
    case: &'static str,
    /// The base URL the emulator publishes, when it is served on a port.
    base: Option<&'static str>,
    /// The endpoint the reading request addressed.
    host: Option<&'static str>,
    /// The Region every call of the row is signed for.
    region: &'static str,
    /// The `ActionTypeId` of the action under test, and the owner filter the listing
    /// reports it under.
    category: &'static str,
    owner: &'static str,
    provider: &'static str,
    /// The action's own configuration — what the template's references resolve to.
    configuration: Value,
    /// Whether the action takes the source stage's artifact (its action type's
    /// `inputArtifactDetails` minimum).
    input_artifact: bool,
    /// The `entityUrlTemplate` to REGISTER the action type with, for a row whose owner is
    /// `Custom` — the template text is the caller's, so the forms a `UrlTemplate` may take
    /// are a row's to vary. `None` for an action type the service publishes itself.
    registered_template: Option<&'static str>,
    /// The link the row's read must report, written out in full. `None` for a row that is
    /// asserted against the published template alone.
    expected_url: Option<&'static str>,
}

fn rows() -> Vec<Row> {
    vec![
        // The two action types the issue cited, each pinned to the link it must report.
        Row {
            case: "a CodeCommit source read on the loopback data port",
            base: None,
            host: Some("127.0.0.1:37915"),
            region: "us-west-2",
            category: "Source",
            owner: "AWS",
            provider: "CodeCommit",
            configuration: json!({"RepositoryName": "etl-repo", "BranchName": "main"}),
            input_artifact: false,
            registered_template: None,
            expected_url: Some(
                "https://console.aws.amazon.com/codesuite/codecommit/repositories/\
                 etl-repo/browse/main?region=us-west-2",
            ),
        },
        Row {
            case: "a Lambda invoke read through a loopback name",
            base: None,
            host: Some("localhost:9297"),
            region: "us-east-1",
            category: "Invoke",
            owner: "AWS",
            provider: "Lambda",
            configuration: json!({"FunctionName": "transform", "UserParameters": "{}"}),
            input_artifact: false,
            registered_template: None,
            expected_url: Some(
                "https://console.aws.amazon.com/lambda/home?region=us-east-1\
                 #/functions/transform",
            ),
        },
        // An action type the issue did not cite, whose template carries its reference in a
        // path segment and the Region in the query.
        Row {
            case: "an S3 deploy read over an IPv6 loopback",
            base: None,
            host: Some("[::1]:9297"),
            region: "eu-west-2",
            category: "Deploy",
            owner: "AWS",
            provider: "S3",
            configuration: json!({
                "BucketName": "deploy-target",
                "Extract": "true",
                "ObjectKey": "app/release.zip",
            }),
            input_artifact: true,
            registered_template: None,
            expected_url: Some(
                "https://console.aws.amazon.com/s3/buckets/deploy-target\
                 ?region=eu-west-2",
            ),
        },
        // The same deploy action in a CHINA Region, whose console is its partition's.
        Row {
            case: "an S3 deploy read in a China Region",
            base: None,
            host: Some("127.0.0.1:37915"),
            region: "cn-north-1",
            category: "Deploy",
            owner: "AWS",
            provider: "S3",
            configuration: json!({"BucketName": "deploy-target", "Extract": "true"}),
            input_artifact: true,
            registered_template: None,
            expected_url: Some(
                "https://console.amazonaws.cn/s3/buckets/deploy-target?region=cn-north-1",
            ),
        },
        // And in a GOVCLOUD Region, the third console host family.
        Row {
            case: "a Lambda invoke read in a GovCloud Region",
            base: None,
            host: None,
            region: "us-gov-west-1",
            category: "Invoke",
            owner: "AWS",
            provider: "Lambda",
            configuration: json!({"FunctionName": "transform"}),
            input_artifact: false,
            registered_template: None,
            expected_url: Some(
                "https://console.amazonaws-us-gov.com/lambda/home\
                 ?region=us-gov-west-1#/functions/transform",
            ),
        },
        Row {
            case: "a Step Functions invoke on an emulator served at its data port",
            base: Some("https://127.0.0.1:9443"),
            host: None,
            region: "ap-southeast-1",
            category: "Invoke",
            owner: "AWS",
            provider: "StepFunctions",
            configuration: json!({
                "StateMachineArn": "arn:aws:states:ap-southeast-1:000000000000:stateMachine:etl",
            }),
            input_artifact: false,
            registered_template: None,
            expected_url: None,
        },
        // A partner integration, whose published template names the PARTNER's own host:
        // the same rule, one system further out — the link names the partner's page,
        // because that is the system the action acts on.
        Row {
            case: "a GitHub source action, whose template names the partner's host",
            base: None,
            host: Some("127.0.0.1:37915"),
            region: "us-east-2",
            category: "Source",
            owner: "ThirdParty",
            provider: "GitHub",
            configuration: json!({
                "Owner": "an-org",
                "Repo": "etl",
                "Branch": "release",
                "OAuthToken": "token",
            }),
            input_artifact: false,
            registered_template: None,
            expected_url: Some("https://github.com/an-org/etl/tree/release"),
        },
        Row {
            case: "an approval gate, whose action type publishes no template",
            base: None,
            host: Some("127.0.0.1:41001"),
            region: "us-east-1",
            category: "Approval",
            owner: "AWS",
            provider: "Manual",
            configuration: json!({"CustomData": "ship it"}),
            input_artifact: false,
            registered_template: None,
            expected_url: None,
        },
        // The three forms a registered `UrlTemplate` can name its system in — a scheme and
        // an authority, an authority alone, and a reference with neither — plus one naming
        // the console, which resolves the same way a published template's does.
        Row {
            case: "a registered template naming a scheme and a host, served on no port",
            base: None,
            host: None,
            region: "us-east-2",
            category: "Test",
            owner: "Custom",
            provider: "Nightly-Suite_1",
            configuration: json!({"JobName": "nightly"}),
            input_artifact: false,
            registered_template: Some("https://ci.example.test/jobs/{Config:JobName}/runs"),
            expected_url: Some("https://ci.example.test/jobs/nightly/runs"),
        },
        Row {
            case: "a registered template naming a host and no scheme",
            base: None,
            host: Some("127.0.0.1:37915"),
            region: "us-east-2",
            category: "Test",
            owner: "Custom",
            provider: "Nightly-Suite_2",
            configuration: json!({"JobName": "weekly"}),
            input_artifact: false,
            registered_template: Some("//ci.example.test/jobs/{Config:JobName}/runs"),
            expected_url: Some("//ci.example.test/jobs/weekly/runs"),
        },
        Row {
            case: "a registered template naming a path and no host at all",
            base: None,
            host: Some("localhost:9297"),
            region: "us-east-2",
            category: "Test",
            owner: "Custom",
            provider: "Nightly-Suite_3",
            configuration: json!({"JobName": "hourly"}),
            input_artifact: false,
            registered_template: Some("jobs/{Config:JobName}/runs"),
            expected_url: Some("jobs/hourly/runs"),
        },
        Row {
            case: "a registered template naming the console and the Region",
            base: None,
            host: Some("127.0.0.1:41001"),
            region: "ap-northeast-1",
            category: "Test",
            owner: "Custom",
            provider: "Nightly-Suite_4",
            configuration: json!({"JobName": "nightly-2"}),
            input_artifact: false,
            registered_template: Some(
                "{Console}/codesuite/settings/{Config:JobName}?region={Region}",
            ),
            expected_url: Some(
                "https://console.aws.amazon.com/codesuite/settings/nightly-2\
                 ?region=ap-northeast-1",
            ),
        },
    ]
}

/// The action under test, as a declared action of its own stage.
fn action_of(row: &Row) -> Value {
    let mut action = json!({
        "name": "Subject",
        "actionTypeId": {
            "category": row.category,
            "owner": row.owner,
            "provider": row.provider,
            "version": "1",
        },
        "configuration": row.configuration,
    });
    if row.input_artifact {
        action["inputArtifacts"] = json!([{"name": "SourceOut"}]);
    }
    if row.category == "Source" {
        action["outputArtifacts"] = json!([{"name": "SourceOut"}]);
    }
    action
}

/// The declaration the row's action is read out of, and the stage the state reports it
/// under: a source action is the pipeline's own source stage, and any other action acts on
/// what a source stage before it fetched (`state::validate_declaration` holds a
/// declaration to both).
fn declaration_of(row: &Row, name: &str) -> (Value, usize) {
    let (stages, stage_index) = if row.category == "Source" {
        (
            vec![
                json!({"name": "Source", "actions": [action_of(row)]}),
                build_stage("Build", 1),
            ],
            0,
        )
    } else {
        (
            vec![
                source_stage("Source"),
                json!({"name": "Subject", "actions": [action_of(row)]}),
            ],
            1,
        )
    };
    (
        json!({
            "name": name,
            "roleArn": ROLE_ARN,
            "artifactStore": {"type": "S3", "location": "my-bucket"},
            "stages": stages,
        }),
        stage_index,
    )
}

/// `template` as the link a caller FOLLOWS: the two placeholders a published template
/// carries for the console it opens in (`{Console}`) and the Region that console is read in
/// (`{Region}`) resolved for this read — the console being the one the Region's partition is
/// administered through — and every `{Config:<property>}` reference replaced by
/// `configuration`'s value for that property.
pub(crate) fn resolved(template: &str, configuration: &Value, region: &str) -> String {
    let mut link = template
        .replace("{Console}", &console_base(region))
        .replace("{Region}", region);
    for (property, value) in configuration.as_object().into_iter().flatten() {
        let value = value.as_str().unwrap_or_default();
        link = link.replace(&format!("{{Config:{property}}}"), value);
    }
    link
}

/// The `entityUrlTemplate` the listing publishes for one action type in `region`, or
/// `None` when that action type publishes none.
async fn published_template(emulator: &Emulator, row: &Row) -> Option<String> {
    let catalog = emulator
        .ok_addressed(
            row.region,
            row.host,
            "ListActionTypes",
            &json!({"actionOwnerFilter": row.owner}),
        )
        .await;
    catalog["actionTypes"]
        .as_array()
        .into_iter()
        .flatten()
        .find(|entry| {
            entry["id"]["category"] == json!(row.category)
                && entry["id"]["provider"] == json!(row.provider)
        })
        .unwrap_or_else(|| {
            panic!(
                "case {:?}: the listing publishes the action type under test, got {catalog}",
                row.case
            )
        })["settings"]["entityUrlTemplate"]
        .as_str()
        .map(str::to_string)
}

/// Register the row's action type when the CALLER owns it, with the template the row
/// names.
async fn register_if_custom(emulator: &Emulator, row: &Row) {
    let Some(template) = row.registered_template else {
        return;
    };
    emulator
        .ok_addressed(
            row.region,
            row.host,
            "CreateCustomActionType",
            &json!({
                "category": row.category,
                "provider": row.provider,
                "version": "1",
                "settings": {
                    "entityUrlTemplate": template,
                },
                "configurationProperties": [{
                    "name": "JobName",
                    "required": true,
                    "key": true,
                    "secret": false,
                    "queryable": false,
                }],
                "inputArtifactDetails": {"minimumCount": 0, "maximumCount": 1},
                "outputArtifactDetails": {"minimumCount": 0, "maximumCount": 1},
            }),
        )
        .await;
}

/// The `entityUrl` the row's pipeline reports for its action under test, and the template
/// the listing publishes for that action type.
async fn reported_link(emulator: &Emulator, row: &Row, pipeline: &str) -> (Option<String>, Option<String>) {
    let (declaration, stage_index) = declaration_of(row, pipeline);
    emulator
        .ok_addressed(
            row.region,
            row.host,
            "CreatePipeline",
            &json!({"pipeline": declaration}),
        )
        .await;
    let template = published_template(emulator, row).await;
    let state = emulator
        .ok_addressed(
            row.region,
            row.host,
            "GetPipelineState",
            &json!({"name": pipeline}),
        )
        .await;
    let reported = state["stageStates"][stage_index]["actionStates"][0]
        .get("entityUrl")
        .and_then(Value::as_str)
        .map(str::to_string);
    (reported, template)
}

#[tokio::test]
async fn an_action_state_links_the_page_its_action_types_template_names() {
    for (index, row) in rows().into_iter().enumerate() {
        let emulator = Emulator::served_at(row.base);
        register_if_custom(&emulator, &row).await;

        let pipeline = format!("linked-{index}");
        let (reported, template) = reported_link(&emulator, &row, &pipeline).await;

        let Some(template) = template else {
            assert_eq!(
                reported, None,
                "case {:?}: the action type publishes no template, so the state reports no \
                 link, got {reported:?}",
                row.case
            );
            continue;
        };

        let expected = resolved(&template, &row.configuration, row.region);
        assert!(
            !expected.contains("{Config:") && !expected.contains("{Region}"),
            "case {:?}: every reference of the published template is resolved by the \
             action's configuration and the Region read for, got {expected:?}",
            row.case
        );
        assert_eq!(
            reported.as_deref(),
            Some(expected.as_str()),
            "case {:?}: expected the published template resolved for the action \
             ({expected:?}), got {reported:?}",
            row.case
        );
        // The rows the issue cited, and the ones whose template this suite registered,
        // also state the whole link they must report.
        if let Some(pinned) = row.expected_url {
            assert_eq!(
                reported.as_deref(),
                Some(pinned),
                "case {:?}: expected {pinned:?}, got {reported:?}",
                row.case
            );
        }
    }
}

/// RULE, read as the invariant it exists for: a reported link names the system the action
/// acts on, so no part of it is an address of THIS emulator — which serves no console, no
/// repository browser and no partner site — and a link into an AWS console page is an
/// absolute `https` URL on that Region's console host.
#[tokio::test]
async fn no_reported_link_names_an_address_of_this_emulator() {
    // The hosts and ports the reading requests of this suite arrive on, none of which may
    // appear in a reported link.
    let emulator_addresses = [
        "127.0.0.1",
        "localhost",
        "[::1]",
        "37915",
        "9297",
        "9443",
        "41001",
        smithy_server_runtime::UNSERVED_URL_BASE,
    ];

    for (index, row) in rows().into_iter().enumerate() {
        let emulator = Emulator::served_at(row.base);
        register_if_custom(&emulator, &row).await;

        let pipeline = format!("announced-{index}");
        let (reported, _) = reported_link(&emulator, &row, &pipeline).await;
        let Some(reported) = reported else {
            continue;
        };
        for address in emulator_addresses {
            assert!(
                !reported.contains(address),
                "case {:?}: {address} is an address of this emulator, which serves no page \
                 a deep link names, got {reported:?}",
                row.case
            );
        }
        // A template naming the console resolves onto that Region's console base, which is
        // where the whole link then starts.
        if row.registered_template.unwrap_or_default().contains("{Console}")
            || row.owner == "AWS"
        {
            let base = console_base(row.region);
            assert!(
                reported.starts_with(&base),
                "case {:?}: a link into an AWS console page opens at {base:?}, got \
                 {reported:?}",
                row.case
            );
        }
    }
}

/// RULE (the same rule as an invariant over the READER): the link is a fact about the
/// action's declaration and its action type, so one stored action reports the SAME link at
/// every endpoint it is read at — the address the read arrived on is no part of it.
#[tokio::test]
async fn one_stored_action_reports_one_link_at_every_endpoint_it_is_read_at() {
    // The endpoints the same pipeline is read at: an address with a port, two other host
    // forms, and an in-process caller that addressed none.
    let endpoints: [Option<&str>; 4] = [
        Some("127.0.0.1:37915"),
        Some("localhost:9297"),
        Some("[::1]:9297"),
        None,
    ];
    let emulator = Emulator::served_at(None);
    let row = Row {
        case: "one pipeline read at several endpoints",
        base: None,
        host: None,
        region: "us-west-2",
        category: "Deploy",
        owner: "AWS",
        provider: "S3",
        configuration: json!({"BucketName": "deploy-target", "Extract": "true"}),
        input_artifact: true,
        registered_template: None,
        expected_url: None,
    };
    let (declaration, stage_index) = declaration_of(&row, "read-anywhere");
    emulator
        .ok_addressed(
            row.region,
            None,
            "CreatePipeline",
            &json!({"pipeline": declaration}),
        )
        .await;
    let template = published_template(&emulator, &row)
        .await
        .unwrap_or_else(|| panic!("the S3 deploy action type publishes a template"));
    let expected = resolved(&template, &row.configuration, row.region);

    for host in endpoints {
        let state = emulator
            .ok_addressed(
                row.region,
                host,
                "GetPipelineState",
                &json!({"name": "read-anywhere"}),
            )
            .await;
        let reported = state["stageStates"][stage_index]["actionStates"][0]["entityUrl"]
            .as_str()
            .unwrap_or_default()
            .to_string();
        assert_eq!(
            reported, expected,
            "case {host:?}: expected the stored action's own link ({expected:?}) whatever \
             endpoint the read arrived at, got {reported:?}"
        );
    }
}

/// RULE, read in the other direction: the Region the state is read FOR is the Region whose
/// console page the template lays out, so one stored action read in several Regions names
/// each Region's own page — in the template's own `{Region}` placeholder, and in the console
/// host where the Region's partition has one of its own.
#[tokio::test]
async fn the_region_the_state_is_read_for_is_the_one_the_link_names() {
    let emulator = Emulator::served_at(None);
    /// The row under test, read for `region`.
    fn lambda_in(region: &'static str) -> Row {
        Row {
            case: "one pipeline read for several Regions",
            base: None,
            host: None,
            region,
            category: "Invoke",
            owner: "AWS",
            provider: "Lambda",
            configuration: json!({"FunctionName": "transform"}),
            input_artifact: false,
            registered_template: None,
            expected_url: None,
        }
    }

    // One Region of each partition whose Regions carry a label prefix of their own, and two
    // of the commercial partition.
    for region in ["us-west-2", "eu-central-1", "cn-north-1", "us-gov-west-1"] {
        let in_region = lambda_in(region);
        let pipeline = format!("regional-{region}");
        let (declaration, stage_index) = declaration_of(&in_region, &pipeline);
        emulator
            .ok_addressed(
                region,
                None,
                "CreatePipeline",
                &json!({"pipeline": declaration}),
            )
            .await;
        let template = published_template(&emulator, &in_region)
            .await
            .unwrap_or_else(|| {
                panic!("case {region:?}: the Lambda action type publishes a template")
            });
        let expected = resolved(&template, &in_region.configuration, region);
        assert!(
            expected.starts_with(&console_base(region)) && expected.contains(region),
            "case {region:?}: the published template names the console and the Region with \
             the placeholders a read resolves, got {expected:?}"
        );
        let state = emulator
            .ok_addressed(
                region,
                None,
                "GetPipelineState",
                &json!({"name": pipeline}),
            )
            .await;
        let reported = state["stageStates"][stage_index]["actionStates"][0]["entityUrl"]
            .as_str()
            .unwrap_or_default()
            .to_string();
        assert_eq!(
            reported, expected,
            "case {region:?}: expected the page the Region's own console lays out \
             ({expected:?}), got {reported:?}"
        );
    }
}
