// SPDX-License-Identifier: CC0-1.0

//! End-to-end HTTP tests for the pca-connector-ad connector/template slice, down to
//! the group access control entries a template carries.
//!
//! Every case drives the real wire path: a `restJson1` request through the same
//! `MultiServiceRouter::dispatch` the production front door uses, so routing,
//! `@httpLabel` binding, constraint validation, the handler and serialization are
//! all exercised. Nothing reaches into the state struct. The request path itself
//! — the router, the request builder, the `@httpLabel` encoding and the error-code
//! read — comes from [`super::harness`], which every suite in this crate shares.

use std::collections::BTreeSet;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use super::harness::{
    call as dispatch, call_at_host, encode_label, register_directory, router, ACCOUNT,
    ACCOUNT_KEY_ID, REGION,
};

// The store bounds the handlers refuse past, imported from the crate so these
// tests cannot drift from the caps the handlers enforce.
use service_com_amazonaws_pcaconnectorad_pcaconnectorad::state::{
    template_name_report, CONNECTOR_ACTIVATION_DELAY, MAX_ACCESS_CONTROL_ENTRIES_PER_TEMPLATE,
    MAX_CONNECTORS, MAX_TEMPLATES_PER_CONNECTOR,
};

// The values the model declares for `IpAddressType`, read off the crate's own
// rendering of the enum so the table below is the model's and not a copy of it.
use service_com_amazonaws_pcaconnectorad_pcaconnectorad::ops::types::IP_ADDRESS_TYPE_VALUES;

/// The Microsoft AD certificate-template OID arc a template's `ObjectIdentifier`
/// sits under (see `state::template_object_identifier`).
const AD_TEMPLATE_OID_ARC: &str = "1.3.6.1.4.1.311.21.8";

/// Past the handler's activation delay by a wide margin, so a connector read
/// after it has certainly settled. Derived from the crate's own constant, so the
/// case cannot drift from the span the handler stores.
const PAST_ACTIVATION: std::time::Duration =
    CONNECTOR_ACTIVATION_DELAY.saturating_add(std::time::Duration::from_millis(750));

/// Status plus parsed JSON body of a dispatched request, with the wire error code
/// surfaced as `__code` so a case can assert it without caring whether the
/// protocol put it in the header or the body.
async fn call(
    router: &MultiServiceRouter,
    method: &str,
    path_and_query: &str,
    body: Option<&Value>,
) -> (u16, Value) {
    let (status, code, parsed) = dispatch(router, method, path_and_query, body).await;
    let parsed = match (code.is_empty(), parsed) {
        (true, parsed) => parsed,
        (false, Value::Object(mut map)) => {
            map.insert("__code".to_string(), Value::String(code));
            Value::Object(map)
        }
        (false, _) => json!({ "__code": code }),
    };
    (status, parsed)
}

/// Whether `value` is a lowercase hyphenated random (version 4) UUID, the form
/// the connector and template ARN patterns require: 8-4-4-4-12 hex groups, the
/// version nibble `4` leading the third group and an RFC 4122 §4.4 variant
/// nibble (`8`, `9`, `a` or `b`) leading the fourth.
fn is_uuid(value: &str) -> bool {
    let groups: Vec<&str> = value.split('-').collect();
    let shaped = groups.len() == 5
        && [8usize, 4, 4, 4, 12]
            .iter()
            .zip(&groups)
            .all(|(len, group)| {
                group.len() == *len
                    && group
                        .bytes()
                        .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
            });
    shaped
        && groups[2].starts_with('4')
        && groups[3]
            .chars()
            .next()
            .is_some_and(|variant| matches!(variant, '8' | '9' | 'a' | 'b'))
}

fn connector_arn_prefix() -> String {
    format!("arn:aws:pca-connector-ad:{REGION}:{ACCOUNT}:connector/")
}

/// One row of the connector table: inputs that differ along what the rule
/// generalises over (directory id, CA, security-group count, IP address type,
/// tag count).
struct ConnectorCase {
    name: &'static str,
    directory_id: &'static str,
    certificate_authority_arn: &'static str,
    security_group_ids: &'static [&'static str],
    ip_address_type: Option<&'static str>,
    tags: &'static [(&'static str, &'static str)],
}

/// `IpAddressType` values come from the modelled enum (`IP_ADDRESS_TYPE_VALUES`:
/// `IPV4`, `DUALSTACK`); `SecurityGroupIds` is modelled `length 1..4`, so the
/// rows span both published bounds.
const CONNECTOR_CASES: &[ConnectorCase] = &[
    ConnectorCase {
        name: "one security group, no ip address type, no tags",
        directory_id: "d-0123456789",
        certificate_authority_arn:
            "arn:aws:acm-pca:us-west-2:000000000000:certificate-authority/11111111-2222-3333-4444-555555555555",
        security_group_ids: &["sg-0123456789abcdef0"],
        ip_address_type: None,
        tags: &[],
    },
    ConnectorCase {
        name: "four security groups at the modelled maximum, IPV4, one tag",
        directory_id: "d-abcdef0123",
        certificate_authority_arn:
            "arn:aws:acm-pca:us-west-2:000000000000:certificate-authority/aaaaaaaa-bbbb-cccc-dddd-eeeeeeeeeeee",
        security_group_ids: &[
            "sg-00000000000000001",
            "sg-00000000000000002",
            "sg-00000000000000003",
            "sg-00000000000000004",
        ],
        ip_address_type: Some("IPV4"),
        tags: &[("Team", "pki")],
    },
    ConnectorCase {
        name: "two security groups, DUALSTACK, several tags",
        directory_id: "d-00000000ff",
        certificate_authority_arn:
            "arn:aws:acm-pca:us-west-2:000000000000:certificate-authority/0f0f0f0f-1e1e-2d2d-3c3c-4b4b4b4b4b4b",
        security_group_ids: &["sg-000000000000000ab", "sg-000000000000000cd"],
        ip_address_type: Some("DUALSTACK"),
        tags: &[("Env", "test"), ("Owner", "ad")],
    },
];

impl ConnectorCase {
    fn body(&self) -> Value {
        let mut vpc = json!({ "SecurityGroupIds": self.security_group_ids });
        if let Some(ip_address_type) = self.ip_address_type {
            vpc["IpAddressType"] = json!(ip_address_type);
        }
        let mut body = json!({
            "DirectoryId": self.directory_id,
            "CertificateAuthorityArn": self.certificate_authority_arn,
            "VpcInformation": vpc,
        });
        if !self.tags.is_empty() {
            body["Tags"] = Value::Object(
                self.tags
                    .iter()
                    .map(|(k, v)| ((*k).to_string(), json!(v)))
                    .collect(),
            );
        }
        body
    }
}

/// `CreateConnector` for `body`, answering the ARN it minted.
///
/// `pub(crate)` because the sibling suites that need a connector to hang a child
/// resource off need the same prerequisite chain, and a second copy of it is how two
/// suites come to set up two different things.
pub(crate) async fn create_connector(router: &MultiServiceRouter, body: &Value) -> String {
    // A connector's directory must already be registered with this service: the
    // create resolves its `DirectoryId` against the directory-registration store,
    // so the prerequisite is established before every case below.
    register_directory(
        router,
        body["DirectoryId"]
            .as_str()
            .unwrap_or_else(|| panic!("a connector body must carry a DirectoryId: {body}")),
    )
    .await;
    let (status, parsed) = call(router, "POST", "/connectors", Some(body)).await;
    assert_eq!(
        status, 202,
        "CreateConnector must answer the modelled 202, got {status} / {parsed}"
    );
    parsed["ConnectorArn"]
        .as_str()
        .unwrap_or_else(|| panic!("CreateConnector returned no ConnectorArn: {parsed}"))
        .to_string()
}

/// The `Arn` of every summary in a `ListConnectors` response, in the order the
/// service returned them.
fn listed_arns(listed: &Value) -> Vec<String> {
    listed["Connectors"]
        .as_array()
        .map(|summaries| {
            summaries
                .iter()
                .filter_map(|summary| summary["Arn"].as_str())
                .map(str::to_string)
                .collect()
        })
        .unwrap_or_default()
}

async fn get_connector(router: &MultiServiceRouter, arn: &str) -> (u16, Value) {
    call(
        router,
        "GET",
        &format!("/connectors/{}", encode_label(arn)),
        None,
    )
    .await
}

#[tokio::test]
async fn create_connector_mints_a_modelled_arn_and_get_connector_reads_the_record_back() {
    let router = router();

    for case in CONNECTOR_CASES {
        let body = case.body();
        let started = std::time::Instant::now();
        let arn = create_connector(&router, &body).await;

        let prefix = connector_arn_prefix();
        assert!(
            arn.starts_with(&prefix),
            "case {}: expected a connector ARN starting {prefix}, got {arn:?}",
            case.name
        );
        assert!(
            is_uuid(&arn[prefix.len()..]),
            "case {}: expected a uuid after `connector/`, got {arn:?}",
            case.name
        );

        let (status, parsed) = get_connector(&router, &arn).await;
        assert_eq!(
            status, 200,
            "case {}: expected GetConnector 200, got {status} / {parsed}",
            case.name
        );
        let connector = &parsed["Connector"];
        assert_eq!(
            connector["Arn"].as_str(),
            Some(arn.as_str()),
            "case {}: GetConnector must report the ARN it was asked for, got {connector}",
            case.name
        );
        assert_eq!(
            connector["DirectoryId"], body["DirectoryId"],
            "case {}: DirectoryId must be what CreateConnector persisted, got {connector}",
            case.name
        );
        assert_eq!(
            connector["CertificateAuthorityArn"], body["CertificateAuthorityArn"],
            "case {}: CertificateAuthorityArn must round-trip, got {connector}",
            case.name
        );
        assert_eq!(
            connector["VpcInformation"], body["VpcInformation"],
            "case {}: VpcInformation must round-trip, got {connector}",
            case.name
        );
        // The connector is CREATING until the clock-owed activation delay has
        // passed; the read below is well inside it unless the host is so loaded
        // that the whole round trip outran the delay, in which case the settled
        // value is the correct one. The dedicated settle case proves the move.
        let elapsed = started.elapsed();
        let expected_status = if elapsed < CONNECTOR_ACTIVATION_DELAY {
            "CREATING"
        } else {
            "ACTIVE"
        };
        assert_eq!(
            connector["Status"].as_str(),
            Some(expected_status),
            "case {}: a connector read {elapsed:?} after CreateConnector (delay \
             {CONNECTOR_ACTIVATION_DELAY:?}) must be {expected_status}, got {connector}",
            case.name
        );
        assert!(
            connector["CreatedAt"].is_number(),
            "case {}: CreatedAt must be set, got {connector}",
            case.name
        );
        assert_eq!(
            connector["CreatedAt"], connector["UpdatedAt"],
            "case {}: an untouched connector has UpdatedAt == CreatedAt, got {connector}",
            case.name
        );
        let endpoint = connector["CertificateEnrollmentPolicyServerEndpoint"]
            .as_str()
            .unwrap_or_default();
        let connector_id = &arn[prefix.len()..];
        assert!(
            endpoint.contains(connector_id) && endpoint.contains(REGION),
            "case {}: the enrollment endpoint must name the connector and its region, got {endpoint:?}",
            case.name
        );
        assert!(
            connector["StatusReason"].is_null(),
            "case {}: a connector that did not fail carries no StatusReason, got {connector}",
            case.name
        );
    }
}

#[tokio::test]
async fn every_ip_address_type_the_model_admits_is_persisted_and_reported_back() {
    let router = router();

    // The table is the MODELLED enum itself rather than a second hand-written list,
    // so a value the next model update adds to `IpAddressType` is driven here too
    // instead of being silently left out.
    for (index, ip_address_type) in IP_ADDRESS_TYPE_VALUES.iter().enumerate() {
        let body = json!({
            // One directory per row: a directory carries at most one registration,
            // and `DirectoryId` is modelled `^d-[0-9a-f]{10}$`.
            "DirectoryId": format!("d-{index:010x}"),
            "CertificateAuthorityArn": format!(
                "arn:aws:acm-pca:{REGION}:{ACCOUNT}:certificate-authority/\
                 33333333-4444-5555-6666-777777777777"
            ),
            "VpcInformation": {
                "IpAddressType": ip_address_type,
                "SecurityGroupIds": ["sg-0123456789abcdef0"],
            },
        });
        let arn = create_connector(&router, &body).await;

        let (status, parsed) = get_connector(&router, &arn).await;
        assert_eq!(
            status, 200,
            "case {ip_address_type}: expected GetConnector 200, got {status} / {parsed}"
        );
        let connector = &parsed["Connector"];
        assert_eq!(
            connector["VpcInformation"]["IpAddressType"].as_str(),
            Some(*ip_address_type),
            "case {ip_address_type}: the IpAddressType the create carried must come back, \
             got {connector}"
        );
        assert_eq!(
            connector["VpcInformation"], body["VpcInformation"],
            "case {ip_address_type}: the whole VpcInformation must round-trip, got {connector}"
        );
    }
}

#[tokio::test]
async fn get_connector_on_an_arn_that_was_never_created_is_resource_not_found() {
    let router = router();
    // Well-formed connector ARNs the service never minted: a different uuid, a
    // different region, and one created-then-deleted below in its own case.
    let unknown = [
        format!("{}11111111-2222-3333-4444-555555555555", connector_arn_prefix()),
        format!("arn:aws:pca-connector-ad:eu-west-1:{ACCOUNT}:connector/aaaaaaaa-bbbb-cccc-dddd-eeeeeeeeeeee"),
        format!("{}00000000-0000-0000-0000-000000000000", connector_arn_prefix()),
    ];

    for arn in &unknown {
        let (status, parsed) = get_connector(&router, arn).await;
        assert_eq!(
            status, 404,
            "case {arn}: an unknown connector ARN is a 404, got {status} / {parsed}"
        );
        assert_eq!(
            parsed["__code"].as_str(),
            Some("ResourceNotFoundException"),
            "case {arn}: expected ResourceNotFoundException, got {parsed}"
        );
        assert_eq!(
            parsed["ResourceType"].as_str(),
            Some("Connector"),
            "case {arn}: the refusal must name the resource type, got {parsed}"
        );
    }
}

#[tokio::test]
async fn a_connector_settles_from_creating_to_active_after_its_activation_delay() {
    let router = router();
    // The CREATING observation is owed only while less than the activation delay
    // has elapsed since the create; on a loaded machine the two dispatches can
    // themselves take longer than that, so the case asserts against the time the
    // round trip actually took rather than flaking on a slow build host.
    let started = std::time::Instant::now();
    let arn = create_connector(&router, &CONNECTOR_CASES[0].body()).await;

    let (_, immediately) = get_connector(&router, &arn).await;
    let elapsed = started.elapsed();
    let expected_status = if elapsed < CONNECTOR_ACTIVATION_DELAY {
        "CREATING"
    } else {
        "ACTIVE"
    };
    assert_eq!(
        immediately["Connector"]["Status"].as_str(),
        Some(expected_status),
        "a connector read {elapsed:?} after CreateConnector (delay {CONNECTOR_ACTIVATION_DELAY:?}) \
         must be {expected_status}, got {immediately}"
    );

    tokio::time::sleep(PAST_ACTIVATION).await;

    let (_, settled) = get_connector(&router, &arn).await;
    assert_eq!(
        settled["Connector"]["Status"].as_str(),
        Some("ACTIVE"),
        "after the activation delay the connector must be ACTIVE, got {settled}"
    );
    assert_eq!(
        settled["Connector"]["Arn"], immediately["Connector"]["Arn"],
        "settling must not change the connector's identity, got {settled}"
    );
}

#[tokio::test]
async fn list_connectors_pages_through_every_connector_once_in_creation_order() {
    let router = router();

    // Six connectors, so page sizes below span "divides evenly", "leaves a
    // remainder" and "larger than the collection".
    let mut created = Vec::new();
    for index in 0..6 {
        let case = &CONNECTOR_CASES[index % CONNECTOR_CASES.len()];
        created.push(create_connector(&router, &case.body()).await);
    }

    for page_size in [1usize, 2, 4, 6, 1000] {
        let mut seen = Vec::new();
        let mut token: Option<String> = None;
        let mut pages = 0;
        loop {
            let query = match &token {
                Some(token) => format!(
                    "/connectors?MaxResults={page_size}&NextToken={}",
                    encode_label(token)
                ),
                None => format!("/connectors?MaxResults={page_size}"),
            };
            let (status, parsed) = call(&router, "GET", &query, None).await;
            assert_eq!(
                status, 200,
                "case page_size={page_size}: ListConnectors must answer 200, got {status} / {parsed}"
            );
            let page = parsed["Connectors"]
                .as_array()
                .unwrap_or_else(|| panic!("case page_size={page_size}: no Connectors: {parsed}"));
            assert!(
                !page.is_empty() && page.len() <= page_size,
                "case page_size={page_size}: a page holds 1..={page_size} items, got {}",
                page.len()
            );
            for summary in page {
                seen.push(
                    summary["Arn"]
                        .as_str()
                        .unwrap_or_else(|| {
                            panic!("case page_size={page_size}: summary without Arn: {summary}")
                        })
                        .to_string(),
                );
            }
            pages += 1;
            assert!(
                pages <= created.len() + 1,
                "case page_size={page_size}: paging did not terminate after {pages} pages"
            );
            match parsed["NextToken"].as_str() {
                Some(next) => token = Some(next.to_string()),
                None => break,
            }
        }
        assert_eq!(
            seen, created,
            "case page_size={page_size}: paging must yield every connector exactly once in creation order"
        );
        assert_eq!(
            seen.iter().collect::<BTreeSet<_>>().len(),
            created.len(),
            "case page_size={page_size}: paging must not duplicate a connector, got {seen:?}"
        );
    }
}

#[tokio::test]
async fn list_connectors_refuses_a_next_token_it_never_issued() {
    let router = router();
    create_connector(&router, &CONNECTOR_CASES[0].body()).await;

    // Every value here satisfies the modelled `NextToken` pattern (base64url
    // characters in groups of four), so the refusal comes from the handler's
    // cursor check and not from the boundary validator. The rows span the ways a
    // token can be foreign: a value with no service tag at all, the tag alone,
    // the tag with a cursor field of the wrong width, the tag with a field that
    // is not hex, a wrong-case tag, and a bare cursor field — the shape a
    // service without a tagged token would silently honour.
    let foreign = [
        "YWJj",
        "AAAA",
        "X-_a",
        "Nw==",
        "pcad",
        "pcad00000000000000010000",
        "pcadzzzzzzzzzzzzzzzz",
        "pcaD0000000000000001",
        "0000000000000001",
    ];
    for token in foreign {
        let (status, parsed) = call(
            &router,
            "GET",
            &format!("/connectors?NextToken={}", encode_label(token)),
            None,
        )
        .await;
        assert_eq!(
            status, 400,
            "case {token}: a token this service never issued is a 400, got {status} / {parsed}"
        );
        assert_eq!(
            parsed["__code"].as_str(),
            Some("ValidationException"),
            "case {token}: expected ValidationException, got {parsed}"
        );
        // One wording for this error class across this service's list operations
        // (`state::pagination_token_message`): the fixed sentence, the operation
        // from the request, then the schema the presented token declares. The
        // layer that reads the token keys it at the lowercase `message` member.
        assert!(
            parsed["message"]
                .as_str()
                .unwrap_or_default()
                .starts_with("Pagination token exception in operation 'ListConnectors': "),
            "case {token}: the refusal must read as a pagination-token failure of this \
             operation, got {parsed}"
        );
    }
}

/// One row of the template table: the definition union version, which fixes the
/// `PolicySchema` the service must report.
struct TemplateCase {
    name: &'static str,
    expected_policy_schema: i64,
    definition: fn() -> Value,
}

fn certificate_validity() -> Value {
    // `ValidityPeriodType` values come from the modelled enum
    // (`VALIDITY_PERIOD_TYPE_VALUES`).
    json!({
        "ValidityPeriod": { "PeriodType": "YEARS", "Period": 1 },
        "RenewalPeriod": { "PeriodType": "WEEKS", "Period": 6 },
    })
}

fn template_v2() -> Value {
    json!({ "TemplateV2": {
        "CertificateValidity": certificate_validity(),
        "PrivateKeyAttributes": { "MinimalKeyLength": 2048, "KeySpec": "KEY_EXCHANGE" },
        "PrivateKeyFlags": { "ClientVersion": "WINDOWS_SERVER_2016" },
        "EnrollmentFlags": { "NoSecurityExtension": true },
        "SubjectNameFlags": { "SanRequireDirectoryGuid": true },
        "GeneralFlags": { "MachineType": true },
        "Extensions": { "KeyUsage": { "UsageFlags": { "KeyEncipherment": true, "DigitalSignature": true } } },
    }})
}

fn template_v3() -> Value {
    json!({ "TemplateV3": {
        "CertificateValidity": certificate_validity(),
        "PrivateKeyAttributes": {
            "MinimalKeyLength": 2048,
            "KeySpec": "KEY_EXCHANGE",
            "KeyUsageProperty": { "PropertyType": "ALL" },
            "Algorithm": "RSA",
        },
        "PrivateKeyFlags": { "ClientVersion": "WINDOWS_SERVER_2016" },
        "EnrollmentFlags": { "NoSecurityExtension": true },
        "SubjectNameFlags": { "SanRequireDirectoryGuid": true },
        "GeneralFlags": { "MachineType": true },
        "HashAlgorithm": "SHA256",
        "Extensions": { "KeyUsage": { "UsageFlags": { "KeyEncipherment": true } } },
    }})
}

fn template_v4() -> Value {
    json!({ "TemplateV4": {
        "CertificateValidity": certificate_validity(),
        "PrivateKeyAttributes": { "MinimalKeyLength": 2048, "KeySpec": "KEY_EXCHANGE" },
        "PrivateKeyFlags": { "ClientVersion": "WINDOWS_SERVER_2016" },
        "EnrollmentFlags": { "NoSecurityExtension": true },
        "SubjectNameFlags": { "SanRequireDirectoryGuid": true },
        "GeneralFlags": { "MachineType": true },
        "Extensions": { "KeyUsage": { "UsageFlags": { "KeyEncipherment": true } } },
    }})
}

/// The `TemplateDefinition` union's members are `TemplateV2`, `TemplateV3` and
/// `TemplateV4`; the schema version AWS reports is the version of the member
/// supplied, so the table covers every one of them.
const TEMPLATE_CASES: &[TemplateCase] = &[
    TemplateCase {
        name: "TemplateV2",
        expected_policy_schema: 2,
        definition: template_v2,
    },
    TemplateCase {
        name: "TemplateV3",
        expected_policy_schema: 3,
        definition: template_v3,
    },
    TemplateCase {
        name: "TemplateV4",
        expected_policy_schema: 4,
        definition: template_v4,
    },
];

async fn create_template(
    router: &MultiServiceRouter,
    connector_arn: &str,
    name: &str,
    definition: &Value,
) -> (u16, Value) {
    let body = json!({
        "ConnectorArn": connector_arn,
        "Name": name,
        "Definition": definition,
    });
    call(router, "POST", "/templates", Some(&body)).await
}

#[tokio::test]
async fn create_template_persists_the_definition_and_get_template_reads_it_back() {
    let router = router();
    let connector_arn = create_connector(&router, &CONNECTOR_CASES[0].body()).await;

    for case in TEMPLATE_CASES {
        let definition = (case.definition)();
        let template_name = format!("Template-{}", case.name);
        let (status, parsed) =
            create_template(&router, &connector_arn, &template_name, &definition).await;
        assert_eq!(
            status, 200,
            "case {}: CreateTemplate must answer the modelled 200, got {status} / {parsed}",
            case.name
        );
        let template_arn = parsed["TemplateArn"]
            .as_str()
            .unwrap_or_else(|| panic!("case {}: no TemplateArn: {parsed}", case.name))
            .to_string();
        let child_prefix = format!("{connector_arn}/template/");
        assert!(
            template_arn.starts_with(&child_prefix)
                && is_uuid(&template_arn[child_prefix.len()..]),
            "case {}: expected `<connectorArn>/template/<uuid>`, got {template_arn:?}",
            case.name
        );

        let (status, parsed) = call(
            &router,
            "GET",
            &format!("/templates/{}", encode_label(&template_arn)),
            None,
        )
        .await;
        assert_eq!(
            status, 200,
            "case {}: expected GetTemplate 200, got {status} / {parsed}",
            case.name
        );
        let template = &parsed["Template"];
        assert_eq!(
            template["Arn"].as_str(),
            Some(template_arn.as_str()),
            "case {}: GetTemplate must report the ARN it was asked for, got {template}",
            case.name
        );
        assert_eq!(
            template["ConnectorArn"].as_str(),
            Some(connector_arn.as_str()),
            "case {}: the template must name its parent connector, got {template}",
            case.name
        );
        assert_eq!(
            template["Name"].as_str(),
            Some(template_name.as_str()),
            "case {}: Name must round-trip, got {template}",
            case.name
        );
        assert_eq!(
            template["Definition"], definition,
            "case {}: Definition must come back exactly as supplied, got {template}",
            case.name
        );
        assert_eq!(
            template["PolicySchema"].as_i64(),
            Some(case.expected_policy_schema),
            "case {}: PolicySchema is the definition's own version, got {template}",
            case.name
        );
        assert_eq!(
            template["Status"].as_str(),
            Some("ACTIVE"),
            "case {}: TemplateStatus models only ACTIVE/DELETING, so a new template is ACTIVE, got {template}",
            case.name
        );
        assert_eq!(
            template["Revision"],
            json!({ "MajorRevision": 1, "MinorRevision": 0 }),
            "case {}: a never-updated template sits at its first revision, got {template}",
            case.name
        );
        let oid = template["ObjectIdentifier"].as_str().unwrap_or_default();
        assert!(
            oid.starts_with(&format!("{AD_TEMPLATE_OID_ARC}.")),
            "case {}: the template OID must sit under the AD template arc, got {oid:?}",
            case.name
        );
        assert!(
            oid.split('.').all(|part| !part.is_empty()
                && part.bytes().all(|b| b.is_ascii_digit())),
            "case {}: an OID is dot-separated non-negative integers, got {oid:?}",
            case.name
        );
        assert!(
            template["CreatedAt"].is_number() && template["UpdatedAt"].is_number(),
            "case {}: CreatedAt/UpdatedAt must be set, got {template}",
            case.name
        );
    }
}

/// Every `SubjectNameFlags*` member the model declares, each set to a value of its
/// own so a flag dropped or confused with its neighbour cannot pass: the ten
/// booleans `SubjectNameFlagsV2`, `V3` and `V4` all carry.
fn every_subject_name_flag() -> Value {
    json!({
        "SanRequireDomainDns": true,
        "SanRequireSpn": false,
        "SanRequireDirectoryGuid": true,
        "SanRequireUpn": false,
        "SanRequireEmail": true,
        "SanRequireDns": false,
        "RequireDnsAsCn": true,
        "RequireEmail": false,
        "RequireCommonName": true,
        "RequireDirectoryPath": false,
    })
}

/// Every `EnrollmentFlags*` member the model declares, as [`every_subject_name_flag`].
fn every_enrollment_flag() -> Value {
    json!({
        "IncludeSymmetricAlgorithms": true,
        "UserInteractionRequired": false,
        "RemoveInvalidCertificateFromPersonalStore": true,
        "NoSecurityExtension": false,
        "EnableKeyReuseOnNtTokenKeysetStorageFull": true,
    })
}

/// A `KeyUsage` carrying its optional `Critical` and every one of the five
/// `KeyUsageFlags` the model declares.
fn every_key_usage_flag() -> Value {
    json!({
        "Critical": true,
        "UsageFlags": {
            "DigitalSignature": true,
            "NonRepudiation": false,
            "KeyEncipherment": true,
            "DataEncipherment": false,
            "KeyAgreement": true,
        },
    })
}

/// `Extensions*`' optional `ApplicationPolicies`, carrying BOTH members of the
/// `ApplicationPolicy` union: a `PolicyType` from the modelled enum
/// (`APPLICATION_POLICY_TYPE_VALUES`) and a `PolicyObjectIdentifier`, whose own
/// expression admits the dotted arcs below.
fn application_policies() -> Value {
    json!({
        "Critical": true,
        "Policies": [
            { "PolicyType": "SMART_CARD_LOGIN" },
            { "PolicyObjectIdentifier": "1.3.6.1.4.1.311.20.2.2" },
        ],
    })
}

/// A `TemplateV2` carrying every member the shape declares, required and optional
/// alike, with `ValidityPeriod$Period` at the modelled maximum (8766000) and
/// `MinimalKeyLength` at its modelled minimum (1).
fn maximal_template_v2() -> Value {
    json!({ "TemplateV2": {
        "CertificateValidity": {
            "ValidityPeriod": { "PeriodType": "HOURS", "Period": 8_766_000i64 },
            "RenewalPeriod": { "PeriodType": "DAYS", "Period": 1 },
        },
        "SupersededTemplates": ["Legacy Machine", "Older Machine"],
        "PrivateKeyAttributes": {
            "MinimalKeyLength": 1,
            "KeySpec": "SIGNATURE",
            "CryptoProviders": [
                "Microsoft Enhanced Cryptographic Provider v1.0",
                "Microsoft Base Cryptographic Provider v1.0",
            ],
        },
        "PrivateKeyFlags": {
            "ExportableKey": true,
            "StrongKeyProtectionRequired": false,
            "ClientVersion": "WINDOWS_SERVER_2003",
        },
        "EnrollmentFlags": every_enrollment_flag(),
        "SubjectNameFlags": every_subject_name_flag(),
        "GeneralFlags": { "AutoEnrollment": true, "MachineType": false },
        "Extensions": {
            "KeyUsage": every_key_usage_flag(),
            "ApplicationPolicies": application_policies(),
        },
    }})
}

/// A `TemplateV3` carrying every member the shape declares, with the
/// `KeyUsageProperty` union's `PropertyFlags` member (the variant the minimal
/// definitions elsewhere in this suite do not reach).
fn maximal_template_v3() -> Value {
    json!({ "TemplateV3": {
        "CertificateValidity": {
            "ValidityPeriod": { "PeriodType": "MONTHS", "Period": 12 },
            "RenewalPeriod": { "PeriodType": "HOURS", "Period": 8_766_000i64 },
        },
        "SupersededTemplates": ["Legacy User"],
        "PrivateKeyAttributes": {
            "MinimalKeyLength": 4096,
            "KeySpec": "KEY_EXCHANGE",
            "CryptoProviders": ["Microsoft Software Key Storage Provider"],
            "KeyUsageProperty": {
                "PropertyFlags": { "Decrypt": true, "KeyAgreement": false, "Sign": true },
            },
            "Algorithm": "ECDH_P521",
        },
        "PrivateKeyFlags": {
            "ExportableKey": false,
            "StrongKeyProtectionRequired": true,
            "RequireAlternateSignatureAlgorithm": true,
            "ClientVersion": "WINDOWS_SERVER_2008",
        },
        "EnrollmentFlags": every_enrollment_flag(),
        "SubjectNameFlags": every_subject_name_flag(),
        "GeneralFlags": { "AutoEnrollment": false, "MachineType": true },
        "HashAlgorithm": "SHA512",
        "Extensions": {
            "KeyUsage": every_key_usage_flag(),
            "ApplicationPolicies": application_policies(),
        },
    }})
}

/// A `TemplateV4` carrying every member the shape declares — including the two
/// `PrivateKeyFlagsV4` members no other version has (`RequireSameKeyRenewal`,
/// `UseLegacyProvider`) and the optional `HashAlgorithm`, `KeyUsageProperty` and
/// `Algorithm` this shape declares where `TemplateV3` requires them.
fn maximal_template_v4() -> Value {
    json!({ "TemplateV4": {
        "CertificateValidity": {
            "ValidityPeriod": { "PeriodType": "YEARS", "Period": 2 },
            "RenewalPeriod": { "PeriodType": "WEEKS", "Period": 6 },
        },
        "SupersededTemplates": ["Legacy Machine", "Legacy User", "Older User"],
        "PrivateKeyAttributes": {
            "MinimalKeyLength": 2048,
            "KeySpec": "KEY_EXCHANGE",
            "CryptoProviders": ["Microsoft Platform Crypto Provider"],
            "KeyUsageProperty": { "PropertyType": "ALL" },
            "Algorithm": "RSA",
        },
        "PrivateKeyFlags": {
            "ExportableKey": true,
            "StrongKeyProtectionRequired": true,
            "RequireAlternateSignatureAlgorithm": false,
            "RequireSameKeyRenewal": true,
            "UseLegacyProvider": false,
            "ClientVersion": "WINDOWS_SERVER_2012",
        },
        "EnrollmentFlags": every_enrollment_flag(),
        "SubjectNameFlags": every_subject_name_flag(),
        "GeneralFlags": { "AutoEnrollment": true, "MachineType": true },
        "HashAlgorithm": "SHA384",
        "Extensions": {
            "KeyUsage": every_key_usage_flag(),
            "ApplicationPolicies": application_policies(),
        },
    }})
}

/// The same three union members as [`TEMPLATE_CASES`], each at its FULLEST: every
/// optional member of every nested shape set, both members of the
/// `KeyUsageProperty` and `ApplicationPolicy` unions reached, and the published
/// bounds of `Period` and `MinimalKeyLength` sat on.
const MAXIMAL_TEMPLATE_CASES: &[TemplateCase] = &[
    TemplateCase {
        name: "TemplateV2, every member",
        expected_policy_schema: 2,
        definition: maximal_template_v2,
    },
    TemplateCase {
        name: "TemplateV3, every member",
        expected_policy_schema: 3,
        definition: maximal_template_v3,
    },
    TemplateCase {
        name: "TemplateV4, every member",
        expected_policy_schema: 4,
        definition: maximal_template_v4,
    },
];

#[tokio::test]
async fn a_definition_carrying_every_modelled_member_round_trips_through_get_template() {
    let router = router();
    let connector_arn = create_connector(&router, &CONNECTOR_CASES[0].body()).await;

    for case in MAXIMAL_TEMPLATE_CASES {
        let definition = (case.definition)();
        let template_name = format!("Full-{}", case.expected_policy_schema);
        let (status, parsed) =
            create_template(&router, &connector_arn, &template_name, &definition).await;
        assert_eq!(
            status, 200,
            "case {}: CreateTemplate must accept every member the model declares, \
             got {status} / {parsed}",
            case.name
        );
        let template_arn = parsed["TemplateArn"]
            .as_str()
            .unwrap_or_else(|| panic!("case {}: no TemplateArn: {parsed}", case.name))
            .to_string();

        let (status, parsed) = call(
            &router,
            "GET",
            &format!("/templates/{}", encode_label(&template_arn)),
            None,
        )
        .await;
        assert_eq!(
            status, 200,
            "case {}: expected GetTemplate 200, got {status} / {parsed}",
            case.name
        );
        let template = &parsed["Template"];
        assert_eq!(
            template["Definition"], definition,
            "case {}: every member of the definition must come back exactly as supplied, \
             got {template}",
            case.name
        );
        assert_eq!(
            template["PolicySchema"].as_i64(),
            Some(case.expected_policy_schema),
            "case {}: PolicySchema is the definition's own version, got {template}",
            case.name
        );
    }
}

#[tokio::test]
async fn template_names_are_unique_per_connector_and_free_on_another_connector() {
    let router = router();
    let first = create_connector(&router, &CONNECTOR_CASES[0].body()).await;
    let second = create_connector(&router, &CONNECTOR_CASES[1].body()).await;

    for case in TEMPLATE_CASES {
        let definition = (case.definition)();
        let name = format!("Shared-{}", case.name);

        let (status, parsed) = create_template(&router, &first, &name, &definition).await;
        assert_eq!(
            status, 200,
            "case {}: the first use of a name must succeed, got {status} / {parsed}",
            case.name
        );

        let (status, parsed) = create_template(&router, &first, &name, &definition).await;
        assert_eq!(
            status, 409,
            "case {}: a duplicate name on the same connector is a 409, got {status} / {parsed}",
            case.name
        );
        assert_eq!(
            parsed["__code"].as_str(),
            Some("ConflictException"),
            "case {}: expected ConflictException, got {parsed}",
            case.name
        );

        let (status, parsed) = create_template(&router, &second, &name, &definition).await;
        assert_eq!(
            status, 200,
            "case {}: the same name on another connector is free, got {status} / {parsed}",
            case.name
        );
    }
}

#[tokio::test]
async fn create_template_on_a_connector_that_does_not_exist_is_resource_not_found() {
    let router = router();
    let unknown = format!(
        "{}99999999-8888-7777-6666-555555555555",
        connector_arn_prefix()
    );

    for case in TEMPLATE_CASES {
        let (status, parsed) =
            create_template(&router, &unknown, "Orphan", &(case.definition)()).await;
        assert_eq!(
            status, 404,
            "case {}: an unknown ConnectorArn is a 404, got {status} / {parsed}",
            case.name
        );
        assert_eq!(
            parsed["__code"].as_str(),
            Some("ResourceNotFoundException"),
            "case {}: expected ResourceNotFoundException, got {parsed}",
            case.name
        );
    }
}

/// `ListTemplates` for `connector_arn`, with `extra` appended to the query string.
///
/// The connector this listing is scoped to is a QUERY parameter rather than a path
/// label (`smithy_query(query="operation",operation="ListTemplates")`), so its ARN
/// is escaped the way an SDK escapes a query value.
async fn list_templates(
    router: &MultiServiceRouter,
    connector_arn: &str,
    extra: &str,
) -> (u16, Value) {
    call(
        router,
        "GET",
        &format!(
            "/templates?ConnectorArn={}{extra}",
            encode_label(connector_arn)
        ),
        None,
    )
    .await
}

/// The `Arn` of every summary in a `ListTemplates` response, in the order the
/// service returned them.
fn listed_template_arns(listed: &Value) -> Vec<String> {
    listed["Templates"]
        .as_array()
        .map(|summaries| {
            summaries
                .iter()
                .filter_map(|summary| summary["Arn"].as_str())
                .map(str::to_string)
                .collect()
        })
        .unwrap_or_default()
}

/// One parent of the template-listing table: the connector it is built from and the
/// templates hung off it. The rows span an empty collection, a single child and
/// several — what a parent-scoped listing generalises over — with names spanning the
/// modelled `TemplateName` character class (letters, digits, a space, a dash, a dot).
struct TemplateListingCase {
    connector: &'static ConnectorCase,
    template_names: &'static [&'static str],
}

fn template_listing_cases() -> Vec<TemplateListingCase> {
    vec![
        TemplateListingCase {
            connector: &CONNECTOR_CASES[0],
            template_names: &["WebServer", "Workstation Auth-2", "Code.Signing 3"],
        },
        TemplateListingCase {
            connector: &CONNECTOR_CASES[1],
            template_names: &["DomainController"],
        },
        TemplateListingCase {
            connector: &CONNECTOR_CASES[2],
            template_names: &[],
        },
    ]
}

#[tokio::test]
async fn list_templates_reports_only_the_templates_of_the_connector_it_addresses() {
    let router = router();

    // Every parent is created before any listing, so each answer below comes out of
    // a store that also holds the other parents' templates.
    let mut parents: Vec<(&'static str, String, Vec<String>)> = Vec::new();
    for case in template_listing_cases() {
        let connector_arn = create_connector(&router, &case.connector.body()).await;
        let mut created = Vec::new();
        for name in case.template_names {
            let (status, parsed) =
                create_template(&router, &connector_arn, name, &template_v2()).await;
            assert_eq!(
                status, 200,
                "case {}: CreateTemplate must answer the modelled 200, got {status} / {parsed}",
                case.connector.name
            );
            created.push(
                parsed["TemplateArn"]
                    .as_str()
                    .unwrap_or_else(|| {
                        panic!("case {}: no TemplateArn: {parsed}", case.connector.name)
                    })
                    .to_string(),
            );
        }
        parents.push((case.connector.name, connector_arn, created));
    }

    for (case, (name, connector_arn, created)) in
        template_listing_cases().iter().zip(parents.iter())
    {
        let (status, parsed) = list_templates(&router, connector_arn, "").await;
        assert_eq!(
            status, 200,
            "case {name}: ListTemplates must answer 200 for a connector this service \
             holds, got {status} / {parsed}"
        );
        assert_eq!(
            &listed_template_arns(&parsed),
            created,
            "case {name}: the listing must report this connector's templates, in creation \
             order, and no other connector's — got {parsed}"
        );
        assert!(
            parsed["NextToken"].is_null(),
            "case {name}: a page that exhausts the collection carries no token, got {parsed}"
        );

        let summaries = parsed["Templates"]
            .as_array()
            .unwrap_or_else(|| panic!("case {name}: no Templates member: {parsed}"));
        for (index, summary) in summaries.iter().enumerate() {
            assert_eq!(
                summary["ConnectorArn"].as_str(),
                Some(connector_arn.as_str()),
                "case {name}: a summary must name the connector it was listed under, \
                 got {summary}"
            );
            assert_eq!(
                summary["Name"].as_str(),
                Some(case.template_names[index]),
                "case {name}: expected the name the create carried, got {summary}"
            );
            // The listing reports the record the implemented reader reports: every
            // member the two shapes share is read back through `GetTemplate`.
            let (status, read) = get_template(&router, &created[index]).await;
            assert_eq!(
                status, 200,
                "case {name}: GetTemplate must answer 200 for a listed template, \
                 got {status} / {read}"
            );
            for member in [
                "Arn",
                "ConnectorArn",
                "Definition",
                "Name",
                "ObjectIdentifier",
                "PolicySchema",
                "Status",
                "Revision",
                "CreatedAt",
                "UpdatedAt",
            ] {
                assert_eq!(
                    &read["Template"][member], &summary[member],
                    "case {name}: the listing and GetTemplate must report {member} alike, \
                     got {summary} against {read}"
                );
            }
        }
    }
}

#[tokio::test]
async fn list_templates_pages_through_every_template_of_one_connector_once() {
    let router = router();
    let connector_arn = create_connector(&router, &CONNECTOR_CASES[0].body()).await;
    // A second connector whose templates must never appear in the pages below.
    let other_arn = create_connector(&router, &CONNECTOR_CASES[1].body()).await;

    let mut created = Vec::new();
    for name in ["First", "Second", "Third", "Fourth", "Fifth", "Sixth"] {
        let (status, parsed) =
            create_template(&router, &connector_arn, name, &template_v2()).await;
        assert_eq!(
            status, 200,
            "setup {name}: CreateTemplate must answer the modelled 200, got {status} / {parsed}"
        );
        created.push(parsed["TemplateArn"].as_str().unwrap_or_default().to_string());
        let (status, parsed) =
            create_template(&router, &other_arn, &format!("Other {name}"), &template_v2()).await;
        assert_eq!(
            status, 200,
            "setup {name}: the other connector's template must be created, \
             got {status} / {parsed}"
        );
    }

    // The page sizes span "divides evenly", "leaves a remainder", "equals the
    // collection" and "larger than it", up to the modelled maximum.
    for page_size in [1usize, 2, 4, 6, 1000] {
        let mut seen = Vec::new();
        let mut token: Option<String> = None;
        let mut pages = 0;
        loop {
            let extra = match &token {
                Some(token) => format!(
                    "&MaxResults={page_size}&NextToken={}",
                    encode_label(token)
                ),
                None => format!("&MaxResults={page_size}"),
            };
            let (status, parsed) = list_templates(&router, &connector_arn, &extra).await;
            assert_eq!(
                status, 200,
                "case page_size={page_size}: ListTemplates must answer 200, \
                 got {status} / {parsed}"
            );
            let page = parsed["Templates"]
                .as_array()
                .unwrap_or_else(|| panic!("case page_size={page_size}: no Templates: {parsed}"));
            assert!(
                !page.is_empty() && page.len() <= page_size,
                "case page_size={page_size}: a page holds 1..={page_size} items, got {}",
                page.len()
            );
            seen.extend(listed_template_arns(&parsed));
            pages += 1;
            assert!(
                pages <= created.len() + 1,
                "case page_size={page_size}: paging did not terminate after {pages} pages"
            );
            match parsed["NextToken"].as_str() {
                Some(next) => token = Some(next.to_string()),
                None => break,
            }
        }
        assert_eq!(
            seen, created,
            "case page_size={page_size}: paging must yield every template of this connector \
             exactly once in creation order"
        );
        assert_eq!(
            seen.iter().collect::<BTreeSet<_>>().len(),
            created.len(),
            "case page_size={page_size}: paging must not duplicate a template, got {seen:?}"
        );
    }
}

#[tokio::test]
async fn list_templates_on_a_connector_that_does_not_exist_is_resource_not_found() {
    let router = router();
    // A connector that DOES exist and carries a template, so every refusal below is a
    // populated store answering about the connector it does not hold.
    let held = create_connector(&router, &CONNECTOR_CASES[0].body()).await;
    let (status, parsed) = create_template(&router, &held, "WebServer", &template_v2()).await;
    assert_eq!(
        status, 200,
        "setup: CreateTemplate must answer the modelled 200, got {status} / {parsed}"
    );

    // A connector this store held until it was deleted: its ARN is absent in the same
    // way one that was never minted is.
    let deleted = create_connector(&router, &CONNECTOR_CASES[1].body()).await;
    let (status, parsed) = create_template(&router, &deleted, "WebServer", &template_v2()).await;
    assert_eq!(
        status, 200,
        "setup: the template of the connector to delete must be created, \
         got {status} / {parsed}"
    );
    let (status, parsed) = call(
        &router,
        "DELETE",
        &format!("/connectors/{}", encode_label(&deleted)),
        None,
    )
    .await;
    assert_eq!(
        status, 202,
        "setup: DeleteConnector must answer the modelled 202, got {status} / {parsed}"
    );

    // The rows span the ways a pattern-valid connector ARN can name nothing this
    // service holds: never created, another Region, another partition, and deleted.
    let absent = [
        (
            "never created",
            format!(
                "{}99999999-8888-7777-6666-555555555555",
                connector_arn_prefix()
            ),
        ),
        (
            "another Region",
            format!(
                "arn:aws:pca-connector-ad:eu-west-1:{ACCOUNT}:connector/\
                 11111111-2222-3333-4444-555555555555"
            ),
        ),
        (
            "another partition",
            format!(
                "arn:aws-us-gov:pca-connector-ad:{REGION}:{ACCOUNT}:connector/\
                 11111111-2222-3333-4444-555555555555"
            ),
        ),
        ("deleted", deleted.clone()),
    ];

    for (case, arn) in absent {
        let (status, parsed) = list_templates(&router, &arn, "").await;
        assert_eq!(
            status, 404,
            "case {case}: a parent this service does not hold is a 404, not an empty page, \
             got {status} / {parsed}"
        );
        assert_eq!(
            parsed["__code"].as_str(),
            Some("ResourceNotFoundException"),
            "case {case}: expected ResourceNotFoundException, got {parsed}"
        );
        // This service's one wording for an absent resource
        // (`state::not_found_message`): the type, the identifier the request
        // supplied, then a full stop.
        let expected = format!("Connector was not found: {arn}.");
        assert_eq!(
            parsed["Message"].as_str(),
            Some(expected.as_str()),
            "case {case}: expected message {expected:?}, got {parsed}"
        );
        assert_eq!(
            parsed["ResourceId"].as_str(),
            Some(arn.as_str()),
            "case {case}: the refusal must name the identifier as supplied, got {parsed}"
        );
        assert_eq!(
            parsed["ResourceType"].as_str(),
            Some("Connector"),
            "case {case}: the refusal must name the resource type, got {parsed}"
        );
    }

    // The refusal is about an ABSENT parent only: the connector this store holds is
    // still listed.
    let (status, parsed) = list_templates(&router, &held, "").await;
    assert_eq!(
        status, 200,
        "case the held connector: it must still be listed, got {status} / {parsed}"
    );
    assert_eq!(
        listed_template_arns(&parsed).len(),
        1,
        "case the held connector: its one template must be reported, got {parsed}"
    );
}

#[tokio::test]
async fn list_templates_refuses_a_next_token_it_never_issued() {
    let router = router();
    let connector_arn = create_connector(&router, &CONNECTOR_CASES[0].body()).await;
    for name in ["First", "Second"] {
        let (status, parsed) =
            create_template(&router, &connector_arn, name, &template_v2()).await;
        assert_eq!(
            status, 200,
            "setup {name}: CreateTemplate must answer the modelled 200, got {status} / {parsed}"
        );
    }

    // The same foreign tokens the account-wide listing is refused for: the rule is
    // the service's, so a listing scoped to a parent reads a cursor no differently.
    let foreign = [
        "YWJj",
        "AAAA",
        "pcad",
        "pcad00000000000000010000",
        "pcadzzzzzzzzzzzzzzzz",
        "pcaD0000000000000001",
        "0000000000000001",
    ];
    for token in foreign {
        let (status, parsed) = list_templates(
            &router,
            &connector_arn,
            &format!("&NextToken={}", encode_label(token)),
        )
        .await;
        assert_eq!(
            status, 400,
            "case {token}: a token this service never issued is a 400, got {status} / {parsed}"
        );
        assert_eq!(
            parsed["__code"].as_str(),
            Some("ValidationException"),
            "case {token}: expected ValidationException, got {parsed}"
        );
        assert!(
            parsed["message"]
                .as_str()
                .unwrap_or_default()
                .starts_with("Pagination token exception in operation 'ListTemplates': "),
            "case {token}: the refusal must read as a pagination-token failure of this \
             operation, got {parsed}"
        );
    }

    // A token this read DID hand out still continues the listing it came from.
    let (status, first) = list_templates(&router, &connector_arn, "&MaxResults=1").await;
    assert_eq!(
        status, 200,
        "case an issued token: the first page must be served, got {status} / {first}"
    );
    let issued = first["NextToken"]
        .as_str()
        .unwrap_or_else(|| panic!("case an issued token: a truncated page carries one: {first}"))
        .to_string();
    let (status, second) = list_templates(
        &router,
        &connector_arn,
        &format!("&MaxResults=1&NextToken={}", encode_label(&issued)),
    )
    .await;
    assert_eq!(
        status, 200,
        "case an issued token: it must be accepted, got {status} / {second}"
    );
    assert_ne!(
        listed_template_arns(&second),
        listed_template_arns(&first),
        "case an issued token: the next page must start past the record the first page \
         ended at, got {first} then {second}"
    );
}

/// `GetTemplate` for `template_arn` — the read every update below is proved through.
async fn get_template(router: &MultiServiceRouter, template_arn: &str) -> (u16, Value) {
    call(
        router,
        "GET",
        &format!("/templates/{}", encode_label(template_arn)),
        None,
    )
    .await
}

/// `UpdateTemplate` carrying only the members a case supplies: both of them are
/// optional (`smithy_query(query="operation",operation="UpdateTemplate")`), so a
/// request naming neither is a well-formed call this service still has to answer.
async fn update_template(
    router: &MultiServiceRouter,
    template_arn: &str,
    definition: Option<&Value>,
    reenroll_all_certificate_holders: Option<bool>,
) -> (u16, Value) {
    let mut body = serde_json::Map::new();
    if let Some(definition) = definition {
        body.insert("Definition".to_string(), definition.clone());
    }
    if let Some(reenroll) = reenroll_all_certificate_holders {
        body.insert(
            "ReenrollAllCertificateHolders".to_string(),
            Value::Bool(reenroll),
        );
    }
    call(
        router,
        "PATCH",
        &format!("/templates/{}", encode_label(template_arn)),
        Some(&Value::Object(body)),
    )
    .await
}

/// One `UpdateTemplate` call applied to a template, and what that template reports
/// afterwards.
struct UpdateCase {
    /// Why this row is here: which of the two optional members the request carries.
    case: &'static str,
    /// The definition the request submits, or `None` for a request carrying none.
    definition: Option<fn() -> Value>,
    /// What the request says about re-enrolling every certificate holder, or `None`
    /// when it says nothing at all.
    reenroll: Option<bool>,
    /// The revision the template carries once the call has been answered.
    expected_major: i64,
    expected_minor: i64,
    /// The schema version reported beside the definition, which is the version of
    /// the definition union the template now carries.
    expected_policy_schema: i64,
}

/// The rule the model publishes for a template's revision: "Template updates will
/// increment the minor revision. Re-enrolling all certificate holders will increment
/// the major revision." (`smithy_query(query="doc",shape="TemplateRevision")`).
///
/// The rows are applied IN ORDER to one template created from `TEMPLATE_CASES[0]`,
/// which starts at major 1 / minor 0 carrying a `TemplateV2` definition, and they span
/// what the rule generalises over: a definition with and without the flag, the flag
/// alone, the flag declined, a request carrying neither member, and each version of the
/// definition union — whose number is the schema version reported beside it.
const UPDATE_CASES: &[UpdateCase] = &[
    UpdateCase {
        case: "a definition alone increments the minor revision",
        definition: Some(template_v2),
        reenroll: None,
        expected_major: 1,
        expected_minor: 1,
        expected_policy_schema: 2,
    },
    UpdateCase {
        case: "a definition of another union version, re-enrolment declined",
        definition: Some(template_v3),
        reenroll: Some(false),
        expected_major: 1,
        expected_minor: 2,
        expected_policy_schema: 3,
    },
    UpdateCase {
        case: "re-enrolment alone increments the major revision",
        definition: None,
        reenroll: Some(true),
        expected_major: 2,
        expected_minor: 2,
        expected_policy_schema: 3,
    },
    UpdateCase {
        case: "a definition together with re-enrolment increments both",
        definition: Some(template_v4),
        reenroll: Some(true),
        expected_major: 3,
        expected_minor: 3,
        expected_policy_schema: 4,
    },
    UpdateCase {
        case: "a request carrying neither member changes nothing",
        definition: None,
        reenroll: None,
        expected_major: 3,
        expected_minor: 3,
        expected_policy_schema: 4,
    },
    UpdateCase {
        case: "a definition back at the first union version, re-enrolment declined",
        definition: Some(template_v2),
        reenroll: Some(false),
        expected_major: 3,
        expected_minor: 4,
        expected_policy_schema: 2,
    },
];

#[tokio::test]
async fn update_template_persists_the_definition_and_advances_the_published_revision() {
    let router = router();
    let connector_arn = create_connector(&router, &CONNECTOR_CASES[0].body()).await;
    let template_name = "UpdatedTemplate";
    let (status, parsed) = create_template(
        &router,
        &connector_arn,
        template_name,
        &(TEMPLATE_CASES[0].definition)(),
    )
    .await;
    assert_eq!(
        status, 200,
        "setup: CreateTemplate must answer the modelled 200, got {status} / {parsed}"
    );
    let template_arn = parsed["TemplateArn"]
        .as_str()
        .unwrap_or_else(|| panic!("setup: CreateTemplate returned no TemplateArn: {parsed}"))
        .to_string();

    let (status, created) = get_template(&router, &template_arn).await;
    assert_eq!(
        status, 200,
        "setup: GetTemplate must read the new template back, got {status} / {created}"
    );
    let created_at = created["Template"]["CreatedAt"].clone();

    // What the update is applied to: the definition the template carries now, which a
    // call submitting none leaves exactly where it is.
    let mut carried = (TEMPLATE_CASES[0].definition)();
    for case in UPDATE_CASES {
        let submitted = case.definition.map(|definition| definition());
        let (status, parsed) = update_template(
            &router,
            &template_arn,
            submitted.as_ref(),
            case.reenroll,
        )
        .await;
        assert_eq!(
            status, 200,
            "case {:?}: UpdateTemplate must answer the modelled 200, got {status} / {parsed}",
            case.case
        );
        if let Some(submitted) = submitted {
            carried = submitted;
        }

        let (status, read) = get_template(&router, &template_arn).await;
        assert_eq!(
            status, 200,
            "case {:?}: GetTemplate must read the updated template back, got {status} / {read}",
            case.case
        );
        let template = &read["Template"];
        assert_eq!(
            template["Definition"], carried,
            "case {:?}: the definition in force must be the last one submitted, got {template}",
            case.case
        );
        assert_eq!(
            template["PolicySchema"].as_i64(),
            Some(case.expected_policy_schema),
            "case {:?}: PolicySchema is the version of the definition carried, got {template}",
            case.case
        );
        assert_eq!(
            template["Revision"],
            json!({
                "MajorRevision": case.expected_major,
                "MinorRevision": case.expected_minor,
            }),
            "case {:?}: expected revision {}.{}, got {template}",
            case.case,
            case.expected_major,
            case.expected_minor
        );
        // An update changes the template's configuration, not its identity.
        assert_eq!(
            template["Arn"].as_str(),
            Some(template_arn.as_str()),
            "case {:?}: the ARN must be the one addressed, got {template}",
            case.case
        );
        assert_eq!(
            template["Name"].as_str(),
            Some(template_name),
            "case {:?}: an update carries no name, so the name must stand, got {template}",
            case.case
        );
        assert_eq!(
            template["Status"].as_str(),
            Some("ACTIVE"),
            "case {:?}: an updated template stays ACTIVE, got {template}",
            case.case
        );
        assert_eq!(
            template["CreatedAt"], created_at,
            "case {:?}: an update must not move CreatedAt, got {template}",
            case.case
        );
        let updated_at = template["UpdatedAt"].as_f64().unwrap_or_default();
        assert!(
            updated_at >= created_at.as_f64().unwrap_or_default(),
            "case {:?}: UpdatedAt must not predate CreatedAt, got {template}",
            case.case
        );
    }
}

#[tokio::test]
async fn update_template_on_a_template_that_does_not_exist_is_resource_not_found() {
    let router = router();
    let connector_arn = create_connector(&router, &CONNECTOR_CASES[0].body()).await;
    let held = template_for_entries(&router, "HeldThroughRefusals").await;

    // Two ways a well-formed `TemplateArn` resolves to nothing, each addressed by a
    // request carrying a different set of the operation's optional members: the
    // refusal is about the TEMPLATE, whatever else the request asks for.
    let definition = (TEMPLATE_CASES[2].definition)();
    let absent: [(&str, String, Option<&Value>, Option<bool>); 3] = [
        (
            "a template never created under an existing connector",
            unminted_template_arn(&connector_arn),
            Some(&definition),
            Some(true),
        ),
        (
            "a template under a connector that was never created",
            unminted_template_arn(&format!(
                "{}99999999-8888-4777-a666-555555555555",
                connector_arn_prefix()
            )),
            None,
            Some(true),
        ),
        (
            "a template addressed by a request carrying neither member",
            unminted_template_arn(&connector_arn),
            None,
            None,
        ),
    ];

    for (case, template_arn, definition, reenroll) in absent {
        let (status, parsed) =
            update_template(&router, &template_arn, definition, reenroll).await;
        assert_eq!(
            status, 404,
            "case {case:?}: a template that does not exist is a 404, got {status} / {parsed}"
        );
        assert_eq!(
            parsed["__code"].as_str(),
            Some("ResourceNotFoundException"),
            "case {case:?}: expected ResourceNotFoundException, got {parsed}"
        );
        let expected = format!("Template was not found: {template_arn}.");
        assert_eq!(
            parsed["Message"].as_str(),
            Some(expected.as_str()),
            "case {case:?}: expected message {expected:?}, got {parsed}"
        );
        assert_eq!(
            parsed["ResourceId"].as_str(),
            Some(template_arn.as_str()),
            "case {case:?}: the refusal must echo the identifier as supplied, got {parsed}"
        );
        assert_eq!(
            parsed["ResourceType"].as_str(),
            Some("Template"),
            "case {case:?}: the refusal must name the resource type, got {parsed}"
        );

        // The refused update minted nothing: the same read is still a 404.
        let (status, parsed) = get_template(&router, &template_arn).await;
        assert_eq!(
            status, 404,
            "case {case:?}: a refused update must persist nothing, got {status} / {parsed}"
        );
    }

    // And it touched no template this store DOES hold.
    let (status, read) = get_template(&router, &held).await;
    assert_eq!(
        status, 200,
        "the held template must still be readable, got {status} / {read}"
    );
    assert_eq!(
        read["Template"]["Revision"],
        json!({ "MajorRevision": 1, "MinorRevision": 0 }),
        "a refusal of another ARN must not advance a held template's revision, got {read}"
    );
}

#[tokio::test]
async fn an_update_whose_superseded_name_breaks_the_expression_is_refused_before_the_lookup() {
    let router = router();
    let connector_arn = create_connector(&router, &CONNECTOR_CASES[0].body()).await;
    let (status, parsed) = create_template(
        &router,
        &connector_arn,
        "SupersedingTemplate",
        &(TEMPLATE_CASES[0].definition)(),
    )
    .await;
    assert_eq!(
        status, 200,
        "setup: CreateTemplate must answer the modelled 200, got {status} / {parsed}"
    );
    let template_arn = parsed["TemplateArn"]
        .as_str()
        .unwrap_or_else(|| panic!("setup: CreateTemplate returned no TemplateArn: {parsed}"))
        .to_string();
    let absent = unminted_template_arn(&connector_arn);

    // Each entry of a definition's `SupersededTemplates` targets `TemplateName`, whose
    // expression the boundary validator skips, so this handler applies it — before the
    // template is resolved, which is why an absent ARN earns the same refusal.
    let offending = [
        ("a comma, one of the excluded characters", "bad,name"),
        ("a value that is whitespace end to end", " "),
        ("a tab, outside the printable class", "bad\tname"),
    ];
    for (case, name) in offending {
        let mut definition = (TEMPLATE_CASES[0].definition)();
        definition["TemplateV2"]["SupersededTemplates"] = json!([name]);
        let expected = template_name_report(std::iter::once(name))
            .unwrap_or_else(|| panic!("case {case:?}: the expression must refuse {name:?}"));

        for (addressed, arn) in [
            ("a template this store holds", &template_arn),
            ("a template it does not hold", &absent),
        ] {
            let (status, parsed) =
                update_template(&router, arn, Some(&definition), Some(true)).await;
            assert_eq!(
                status, 400,
                "case {case:?} against {addressed}: a name the expression does not admit is \
                 refused with 400, got {status} / {parsed}"
            );
            assert_eq!(
                parsed["__code"].as_str(),
                Some("ValidationException"),
                "case {case:?} against {addressed}: expected ValidationException, got {parsed}"
            );
            assert_eq!(
                parsed["message"].as_str(),
                Some(expected.as_str()),
                "case {case:?} against {addressed}: expected message {expected:?}, got {parsed}"
            );
        }
    }

    // Every refusal above wrote nothing: the template still carries what it was
    // created with, at the revision it was created at.
    let (status, read) = get_template(&router, &template_arn).await;
    assert_eq!(
        status, 200,
        "the template must still be readable, got {status} / {read}"
    );
    assert_eq!(
        read["Template"]["Definition"],
        (TEMPLATE_CASES[0].definition)(),
        "a refused update must leave the definition in force, got {read}"
    );
    assert_eq!(
        read["Template"]["Revision"],
        json!({ "MajorRevision": 1, "MinorRevision": 0 }),
        "a refused update must advance no revision, got {read}"
    );
}

#[tokio::test]
async fn delete_connector_removes_it_with_its_templates_and_stays_idempotent() {
    let router = router();
    let doomed = create_connector(&router, &CONNECTOR_CASES[0].body()).await;
    let survivor = create_connector(&router, &CONNECTOR_CASES[2].body()).await;

    let mut doomed_templates = Vec::new();
    for case in TEMPLATE_CASES {
        let (_, parsed) = create_template(
            &router,
            &doomed,
            &format!("Doomed-{}", case.name),
            &(case.definition)(),
        )
        .await;
        doomed_templates.push(parsed["TemplateArn"].as_str().unwrap_or_default().to_string());
    }
    let (_, survivor_template) = create_template(
        &router,
        &survivor,
        "Survivor",
        &(TEMPLATE_CASES[0].definition)(),
    )
    .await;
    let survivor_template_arn = survivor_template["TemplateArn"]
        .as_str()
        .unwrap_or_default()
        .to_string();

    // Two deletes of the same ARN, and one of an ARN that never existed: all 202.
    let never_existed = format!(
        "{}12121212-3434-5656-7878-909090909090",
        connector_arn_prefix()
    );
    for (attempt, arn) in [&doomed, &doomed, &never_existed].iter().enumerate() {
        let (status, parsed) = call(
            &router,
            "DELETE",
            &format!("/connectors/{}", encode_label(arn)),
            None,
        )
        .await;
        assert_eq!(
            status, 202,
            "case attempt {attempt} on {arn}: @idempotent DeleteConnector always answers 202, got {status} / {parsed}"
        );
    }

    let (status, parsed) = get_connector(&router, &doomed).await;
    assert_eq!(
        status, 404,
        "a deleted connector must read back as 404, got {status} / {parsed}"
    );

    for template_arn in &doomed_templates {
        let (status, parsed) = call(
            &router,
            "GET",
            &format!("/templates/{}", encode_label(template_arn)),
            None,
        )
        .await;
        assert_eq!(
            status, 404,
            "case {template_arn}: a deleted connector's templates go with it, got {status} / {parsed}"
        );
    }

    let (status, parsed) = call(
        &router,
        "GET",
        &format!("/templates/{}", encode_label(&survivor_template_arn)),
        None,
    )
    .await;
    assert_eq!(
        status, 200,
        "another connector's template must survive, got {status} / {parsed}"
    );

    let (status, listed) = call(&router, "GET", "/connectors", None).await;
    assert_eq!(status, 200, "ListConnectors must answer 200, got {listed}");
    let arns = listed_arns(&listed);
    assert_eq!(
        arns,
        vec![survivor.clone()],
        "after the delete only the surviving connector is listed, got {listed}"
    );
}

#[tokio::test]
async fn a_repeated_client_token_returns_the_first_resource_rather_than_a_second_one() {
    let router = router();

    // Connector: the same token twice must name one connector, and a different
    // token must mint another.
    let mut body = CONNECTOR_CASES[0].body();
    body["ClientToken"] = json!("token-connector-1");
    let first = create_connector(&router, &body).await;
    let repeat = create_connector(&router, &body).await;
    assert_eq!(
        first, repeat,
        "case ClientToken reuse: a retried CreateConnector must return the first ARN, got {first} then {repeat}"
    );

    let mut other = CONNECTOR_CASES[1].body();
    other["ClientToken"] = json!("token-connector-2");
    let second = create_connector(&router, &other).await;
    assert_ne!(
        first, second,
        "case distinct ClientTokens: a new token must mint a new connector, got {second}"
    );

    let (_, listed) = call(&router, "GET", "/connectors", None).await;
    let arns = listed_arns(&listed);
    assert_eq!(
        arns,
        vec![first.clone(), second.clone()],
        "two tokens over three calls must leave exactly two connectors, got {listed}"
    );

    // Template: the same rule, on the child resource.
    for case in TEMPLATE_CASES {
        let definition = (case.definition)();
        let body = json!({
            "ConnectorArn": first,
            "Name": format!("Idempotent-{}", case.name),
            "Definition": definition,
            "ClientToken": format!("token-template-{}", case.name),
        });
        let (status, created) = call(&router, "POST", "/templates", Some(&body)).await;
        assert_eq!(
            status, 200,
            "case {}: CreateTemplate must answer 200, got {status} / {created}",
            case.name
        );
        let (status, retried) = call(&router, "POST", "/templates", Some(&body)).await;
        assert_eq!(
            status, 200,
            "case {}: a retried CreateTemplate must answer 200, got {status} / {retried}",
            case.name
        );
        assert_eq!(
            created["TemplateArn"], retried["TemplateArn"],
            "case {}: a retried CreateTemplate must return the first ARN, got {created} then {retried}",
            case.name
        );

        // The same token against a DIFFERENT connector addresses a different
        // resource, so it must mint a new template under that connector rather
        // than answer with the first connector's ARN.
        let mut elsewhere = body.clone();
        elsewhere["ConnectorArn"] = json!(second);
        let (status, other) = call(&router, "POST", "/templates", Some(&elsewhere)).await;
        assert_eq!(
            status, 200,
            "case {}: the same token on another connector must succeed, got {status} / {other}",
            case.name
        );
        assert_ne!(
            created["TemplateArn"], other["TemplateArn"],
            "case {}: a token reused against another connector must not return the first connector's template, got {other}",
            case.name
        );
        let other_arn = other["TemplateArn"].as_str().unwrap_or_default();
        assert!(
            other_arn.starts_with(&format!("{second}/template/")),
            "case {}: the new template must be a child of the connector addressed, got {other_arn:?}",
            case.name
        );
    }
}

#[tokio::test]
async fn the_connector_store_is_bounded_and_refuses_past_its_quota() {
    let router = router();
    // The bound is on connectors, and several connectors may share one directory,
    // so the prerequisite registrations are established once up front.
    for case in CONNECTOR_CASES {
        register_directory(&router, case.directory_id).await;
    }

    for index in 0..MAX_CONNECTORS {
        let case = &CONNECTOR_CASES[index % CONNECTOR_CASES.len()];
        let (status, parsed) = call(&router, "POST", "/connectors", Some(&case.body())).await;
        assert_eq!(
            status, 202,
            "case connector {index}: every create up to the bound must succeed, got {status} / {parsed}"
        );
    }

    let (status, parsed) = call(
        &router,
        "POST",
        "/connectors",
        Some(&CONNECTOR_CASES[0].body()),
    )
    .await;
    assert_eq!(
        status, 402,
        "case one past the bound: the create must be refused with the modelled quota status, got {status} / {parsed}"
    );
    assert_eq!(
        parsed["__code"].as_str(),
        Some("ServiceQuotaExceededException"),
        "case one past the bound: expected ServiceQuotaExceededException, got {parsed}"
    );
    assert_eq!(
        parsed["ResourceType"].as_str(),
        Some("Connector"),
        "case one past the bound: the refusal must name the resource type, got {parsed}"
    );

    // The refusal did not grow the store: exactly the bound is held.
    let (_, listed) = call(
        &router,
        "GET",
        &format!("/connectors?MaxResults={MAX_CONNECTORS}"),
        None,
    )
    .await;
    assert_eq!(
        listed_arns(&listed).len(),
        MAX_CONNECTORS,
        "a refused create must not have been stored, got {} connectors",
        listed_arns(&listed).len()
    );
}

#[tokio::test]
async fn the_template_store_is_bounded_per_connector_and_refuses_past_its_quota() {
    let router = router();
    let connector_arn = create_connector(&router, &CONNECTOR_CASES[0].body()).await;
    let other_arn = create_connector(&router, &CONNECTOR_CASES[1].body()).await;
    let definition = (TEMPLATE_CASES[0].definition)();

    for index in 0..MAX_TEMPLATES_PER_CONNECTOR {
        let (status, parsed) = create_template(
            &router,
            &connector_arn,
            &format!("Bounded-{index}"),
            &definition,
        )
        .await;
        assert_eq!(
            status, 200,
            "case template {index}: every create up to the bound must succeed, got {status} / {parsed}"
        );
    }

    let (status, parsed) =
        create_template(&router, &connector_arn, "OnePastTheBound", &definition).await;
    assert_eq!(
        status, 402,
        "case one past the bound: the create must be refused with the modelled quota status, got {status} / {parsed}"
    );
    assert_eq!(
        parsed["__code"].as_str(),
        Some("ServiceQuotaExceededException"),
        "case one past the bound: expected ServiceQuotaExceededException, got {parsed}"
    );

    // The bound is per connector, so another connector is unaffected.
    let (status, parsed) =
        create_template(&router, &other_arn, "FirstOnAnotherConnector", &definition).await;
    assert_eq!(
        status, 200,
        "case another connector: the per-connector bound must not spill over, got {status} / {parsed}"
    );
}

// --- The group access control entries one template carries -------------------
//
// An entry says whether ONE Active Directory group may enroll and autoenroll
// certificates with ONE template, and is addressed by that pair: the template's
// ARN and the group's security identifier. It has no ARN of its own and the
// create's modelled output is `Unit`, so every case below reads the entry back
// through `GetTemplateGroupAccessControlEntry` rather than off the create.

/// One row of the entry table: inputs that differ along what the rule generalises
/// over (the shape and length of the group identifier, the display name, and which
/// of the two access rights the request carries).
struct EntryCase {
    name: &'static str,
    /// `GroupSecurityIdentifier`, modelled `len 7..256` with pattern
    /// `^S-[0-9]-([0-9]+-){1,14}[0-9]+$`
    /// (`smithy_query(query="operation",operation="CreateTemplateGroupAccessControlEntry")`).
    group_security_identifier: String,
    /// `GroupDisplayName`, modelled `DisplayName` `len 0..256` with pattern
    /// `^[\x20-\x7E]+$`.
    group_display_name: String,
    /// `AccessRights$Enroll` / `$AutoEnroll`, both optional, each one of the modelled
    /// `AccessRight` enum's values (`ACCESS_RIGHT_VALUES`: `ALLOW`, `DENY`).
    enroll: Option<&'static str>,
    auto_enroll: Option<&'static str>,
}

impl EntryCase {
    fn body(&self) -> Value {
        let mut rights = json!({});
        if let Some(enroll) = self.enroll {
            rights["Enroll"] = json!(enroll);
        }
        if let Some(auto_enroll) = self.auto_enroll {
            rights["AutoEnroll"] = json!(auto_enroll);
        }
        json!({
            "GroupSecurityIdentifier": self.group_security_identifier,
            "GroupDisplayName": self.group_display_name,
            "AccessRights": rights,
        })
    }
}

/// The rows span both published bounds of the two string members — the shortest
/// identifier the SID pattern admits (which is also its modelled minimum length of
/// 7) and a display name at the modelled maximum of 256 characters — the maximum
/// number of sub-authorities the pattern admits (14), and every combination of the
/// two access rights a request can carry.
fn entry_cases() -> Vec<EntryCase> {
    vec![
        EntryCase {
            name: "the shortest SID the pattern admits, enroll allowed and autoenroll denied",
            group_security_identifier: "S-1-5-1".to_string(),
            group_display_name: "pki-enrollers".to_string(),
            enroll: Some("ALLOW"),
            auto_enroll: Some("DENY"),
        },
        EntryCase {
            name: "a domain SID with a relative id, both rights allowed",
            group_security_identifier: "S-1-5-21-1004336348-1177238915-682003330-1401".to_string(),
            group_display_name: "Domain Computers".to_string(),
            enroll: Some("ALLOW"),
            auto_enroll: Some("ALLOW"),
        },
        EntryCase {
            name: "the maximum 14 sub-authorities, both rights denied",
            group_security_identifier: "S-1-5-21-1-2-3-4-5-6-7-8-9-10-11-12-13".to_string(),
            group_display_name: "x".to_string(),
            enroll: Some("DENY"),
            auto_enroll: Some("DENY"),
        },
        EntryCase {
            name: "only Enroll supplied, a display name at the modelled 256-character maximum",
            group_security_identifier: "S-1-15-2-7".to_string(),
            group_display_name: "D".repeat(256),
            enroll: Some("ALLOW"),
            auto_enroll: None,
        },
        EntryCase {
            name: "only AutoEnroll supplied, printable punctuation in the display name",
            group_security_identifier: "S-2-0-0".to_string(),
            group_display_name: "Trusted Users (read-only) #1".to_string(),
            enroll: None,
            auto_enroll: Some("DENY"),
        },
    ]
}

fn entries_path(template_arn: &str) -> String {
    format!("/templates/{}/accessControlEntries", encode_label(template_arn))
}

fn entry_path(template_arn: &str, group_security_identifier: &str) -> String {
    format!(
        "{}/{}",
        entries_path(template_arn),
        encode_label(group_security_identifier)
    )
}

async fn create_entry(
    router: &MultiServiceRouter,
    template_arn: &str,
    body: &Value,
) -> (u16, Value) {
    call(
        router,
        "POST",
        &entries_path(template_arn),
        Some(body),
    )
    .await
}

async fn get_entry(
    router: &MultiServiceRouter,
    template_arn: &str,
    group_security_identifier: &str,
) -> (u16, Value) {
    call(
        router,
        "GET",
        &entry_path(template_arn, group_security_identifier),
        None,
    )
    .await
}

/// A connector with one template on it, answering the template's ARN: the parent
/// every entry below hangs off.
async fn template_for_entries(router: &MultiServiceRouter, name: &str) -> String {
    let connector_arn = create_connector(router, &CONNECTOR_CASES[0].body()).await;
    let (status, parsed) =
        create_template(router, &connector_arn, name, &(TEMPLATE_CASES[0].definition)()).await;
    assert_eq!(
        status, 200,
        "setup {name}: CreateTemplate must answer the modelled 200, got {status} / {parsed}"
    );
    parsed["TemplateArn"]
        .as_str()
        .unwrap_or_else(|| panic!("setup {name}: CreateTemplate returned no TemplateArn: {parsed}"))
        .to_string()
}

/// A template ARN of the modelled child form under `connector_arn` that no
/// `CreateTemplate` ever minted, so it resolves to nothing.
fn unminted_template_arn(connector_arn: &str) -> String {
    format!("{connector_arn}/template/dddddddd-eeee-4fff-8aaa-bbbbbbbbbbbb")
}

#[tokio::test]
async fn create_template_group_access_control_entry_persists_it_and_get_reads_it_back() {
    let router = router();
    let template_arn = template_for_entries(&router, "EntryRoundTrip").await;

    for case in entry_cases() {
        let body = case.body();
        let (status, parsed) = create_entry(&router, &template_arn, &body).await;
        assert_eq!(
            status, 200,
            "case {}: CreateTemplateGroupAccessControlEntry must answer the modelled 200, \
             got {status} / {parsed}",
            case.name
        );
        // The modelled output is `Unit`, so the success carries no members.
        assert!(
            parsed.is_null() || parsed.as_object().is_some_and(serde_json::Map::is_empty),
            "case {}: the modelled output is empty, got {parsed}",
            case.name
        );

        let (status, parsed) =
            get_entry(&router, &template_arn, &case.group_security_identifier).await;
        assert_eq!(
            status, 200,
            "case {}: the created entry must read back, got {status} / {parsed}",
            case.name
        );
        let entry = &parsed["AccessControlEntry"];
        assert_eq!(
            entry["TemplateArn"].as_str(),
            Some(template_arn.as_str()),
            "case {}: the entry must name the template it was created under, got {entry}",
            case.name
        );
        assert_eq!(
            entry["GroupSecurityIdentifier"].as_str(),
            Some(case.group_security_identifier.as_str()),
            "case {}: the entry must report the identifier it was addressed by, got {entry}",
            case.name
        );
        assert_eq!(
            entry["GroupDisplayName"].as_str(),
            Some(case.group_display_name.as_str()),
            "case {}: GroupDisplayName must be what the create persisted, got {entry}",
            case.name
        );
        assert_eq!(
            entry["AccessRights"], body["AccessRights"],
            "case {}: AccessRights must round-trip exactly as supplied, got {entry}",
            case.name
        );
        assert!(
            entry["CreatedAt"].is_number(),
            "case {}: CreatedAt must be set, got {entry}",
            case.name
        );
        assert_eq!(
            entry["CreatedAt"], entry["UpdatedAt"],
            "case {}: an untouched entry has UpdatedAt == CreatedAt, got {entry}",
            case.name
        );
    }
}

#[tokio::test]
async fn an_entry_is_addressed_by_its_template_so_two_templates_hold_their_own() {
    let router = router();
    let connector_arn = create_connector(&router, &CONNECTOR_CASES[0].body()).await;
    let mut template_arns = Vec::new();
    for name in ["EntryScopeFirst", "EntryScopeSecond"] {
        let (_, parsed) =
            create_template(&router, &connector_arn, name, &(TEMPLATE_CASES[0].definition)()).await;
        template_arns.push(
            parsed["TemplateArn"]
                .as_str()
                .unwrap_or_else(|| panic!("setup {name}: no TemplateArn: {parsed}"))
                .to_string(),
        );
    }
    let case = &entry_cases()[0];

    let (status, parsed) = create_entry(&router, &template_arns[0], &case.body()).await;
    assert_eq!(
        status, 200,
        "case the first template: the create must succeed, got {status} / {parsed}"
    );

    // The same group on the other template: a different entry, so nothing reports it
    // until it is created there too.
    let (status, parsed) =
        get_entry(&router, &template_arns[1], &case.group_security_identifier).await;
    assert_eq!(
        status, 404,
        "case the other template: one template's entry is not another's, got {status} / {parsed}"
    );
    let (status, parsed) = create_entry(&router, &template_arns[1], &case.body()).await;
    assert_eq!(
        status, 200,
        "case the other template: the same group may be entered on another template, \
         got {status} / {parsed}"
    );
    for template_arn in &template_arns {
        let (status, parsed) =
            get_entry(&router, template_arn, &case.group_security_identifier).await;
        assert_eq!(
            status, 200,
            "case {template_arn}: each template must hold its own entry, got {status} / {parsed}"
        );
        assert_eq!(
            parsed["AccessControlEntry"]["TemplateArn"].as_str(),
            Some(template_arn.as_str()),
            "case {template_arn}: the entry must name the template it belongs to, got {parsed}"
        );
    }
}

#[tokio::test]
async fn creating_a_group_entry_on_a_template_that_does_not_exist_is_resource_not_found() {
    let router = router();
    let connector_arn = create_connector(&router, &CONNECTOR_CASES[0].body()).await;
    let case = &entry_cases()[1];

    // Two ways a well-formed `TemplateArn` resolves to nothing: a template never
    // minted under a connector this store holds, and one under a connector it does
    // not hold either. Both are refused for the TEMPLATE the request named.
    let absent = [
        (
            "a template never created under an existing connector",
            unminted_template_arn(&connector_arn),
        ),
        (
            "a template under a connector that was never created",
            unminted_template_arn(&format!(
                "{}99999999-8888-4777-a666-555555555555",
                connector_arn_prefix()
            )),
        ),
    ];

    for (name, template_arn) in absent {
        let (status, parsed) = create_entry(&router, &template_arn, &case.body()).await;
        assert_eq!(
            status, 404,
            "case {name}: a template that does not exist is a 404, got {status} / {parsed}"
        );
        assert_eq!(
            parsed["__code"].as_str(),
            Some("ResourceNotFoundException"),
            "case {name}: expected ResourceNotFoundException, got {parsed}"
        );
        let expected = format!("Template was not found: {template_arn}.");
        assert_eq!(
            parsed["Message"].as_str(),
            Some(expected.as_str()),
            "case {name}: expected message {expected:?}, got {parsed}"
        );
        assert_eq!(
            parsed["ResourceId"].as_str(),
            Some(template_arn.as_str()),
            "case {name}: the refusal must echo the identifier as supplied, got {parsed}"
        );
        assert_eq!(
            parsed["ResourceType"].as_str(),
            Some("Template"),
            "case {name}: the refusal must name the resource type, got {parsed}"
        );

        // The refused create stored nothing: the same read is still a 404.
        let (status, parsed) =
            get_entry(&router, &template_arn, &case.group_security_identifier).await;
        assert_eq!(
            status, 404,
            "case {name}: a refused create must persist nothing, got {status} / {parsed}"
        );
    }
}

#[tokio::test]
async fn reading_a_group_entry_a_template_does_not_carry_is_resource_not_found() {
    let router = router();
    let template_arn = template_for_entries(&router, "EntryMissing").await;
    let created = &entry_cases()[0];
    let (status, parsed) = create_entry(&router, &template_arn, &created.body()).await;
    assert_eq!(
        status, 200,
        "setup: the create must succeed, got {status} / {parsed}"
    );

    // A template this store holds, and groups it carries no entry for: the resource
    // the request addressed is the ENTRY, named by the identifier it supplied.
    for absent in ["S-1-5-32-544", "S-1-5-21-9999999999-1-2-3"] {
        let (status, parsed) = get_entry(&router, &template_arn, absent).await;
        assert_eq!(
            status, 404,
            "case {absent}: a group with no entry is a 404, got {status} / {parsed}"
        );
        assert_eq!(
            parsed["__code"].as_str(),
            Some("ResourceNotFoundException"),
            "case {absent}: expected ResourceNotFoundException, got {parsed}"
        );
        let expected = format!("AccessControlEntry was not found: {absent}.");
        assert_eq!(
            parsed["Message"].as_str(),
            Some(expected.as_str()),
            "case {absent}: expected message {expected:?}, got {parsed}"
        );
        assert_eq!(
            parsed["ResourceId"].as_str(),
            Some(absent),
            "case {absent}: the refusal must echo the identifier as supplied, got {parsed}"
        );
        assert_eq!(
            parsed["ResourceType"].as_str(),
            Some("AccessControlEntry"),
            "case {absent}: the refusal must name the resource type, got {parsed}"
        );
    }
}

#[tokio::test]
async fn a_repeated_create_of_one_group_entry_answers_the_recorded_entry_unchanged() {
    let router = router();
    let template_arn = template_for_entries(&router, "EntryIdempotent").await;
    let case = &entry_cases()[1];

    // `@idempotent`: the template and the group identify at most one entry, so the
    // same create repeated — with and without a `ClientToken`, and with a second,
    // different token — is the same 200 and leaves the entry as it was.
    let mut bodies = [case.body(), case.body(), case.body()];
    bodies[1]["ClientToken"] = json!("entry-token-1");
    bodies[2]["ClientToken"] = json!("entry-token-2");

    let mut first_created_at = Value::Null;
    for (attempt, body) in bodies.iter().enumerate() {
        let (status, parsed) = create_entry(&router, &template_arn, body).await;
        assert_eq!(
            status, 200,
            "case attempt {attempt}: every repeat answers the modelled 200, got {status} / {parsed}"
        );
        let (status, parsed) =
            get_entry(&router, &template_arn, &case.group_security_identifier).await;
        assert_eq!(
            status, 200,
            "case attempt {attempt}: the entry must still read back, got {status} / {parsed}"
        );
        let entry = &parsed["AccessControlEntry"];
        if attempt == 0 {
            first_created_at = entry["CreatedAt"].clone();
        }
        assert_eq!(
            entry["CreatedAt"], first_created_at,
            "case attempt {attempt}: a repeat must not mint a second entry, got {entry}"
        );
        assert_eq!(
            entry["CreatedAt"], entry["UpdatedAt"],
            "case attempt {attempt}: a repeat changes nothing, got {entry}"
        );
        assert_eq!(
            entry["AccessRights"], case.body()["AccessRights"],
            "case attempt {attempt}: the recorded rights must be unchanged, got {entry}"
        );
    }
}

#[tokio::test]
async fn deleting_the_connector_takes_its_templates_group_entries_with_it() {
    let router = router();
    let connector_arn = create_connector(&router, &CONNECTOR_CASES[0].body()).await;
    let (_, parsed) = create_template(
        &router,
        &connector_arn,
        "EntryCascade",
        &(TEMPLATE_CASES[0].definition)(),
    )
    .await;
    let template_arn = parsed["TemplateArn"]
        .as_str()
        .unwrap_or_else(|| panic!("setup: no TemplateArn: {parsed}"))
        .to_string();
    let case = &entry_cases()[0];
    let (status, parsed) = create_entry(&router, &template_arn, &case.body()).await;
    assert_eq!(
        status, 200,
        "setup: the create must succeed, got {status} / {parsed}"
    );

    let (status, parsed) = call(
        &router,
        "DELETE",
        &format!("/connectors/{}", encode_label(&connector_arn)),
        None,
    )
    .await;
    assert_eq!(
        status, 202,
        "DeleteConnector answers the modelled 202, got {status} / {parsed}"
    );

    // The template went with the connector, so the entry it held is gone too — and
    // the refusal is about the template, which is the identifier that now resolves
    // to nothing.
    let (status, parsed) = get_entry(&router, &template_arn, &case.group_security_identifier).await;
    assert_eq!(
        status, 404,
        "a deleted connector's template group entries go with it, got {status} / {parsed}"
    );
    let expected = format!("Template was not found: {template_arn}.");
    assert_eq!(
        parsed["Message"].as_str(),
        Some(expected.as_str()),
        "expected message {expected:?}, got {parsed}"
    );
}

#[tokio::test]
async fn the_group_entry_store_is_bounded_per_template_and_refuses_past_its_quota() {
    let router = router();
    let connector_arn = create_connector(&router, &CONNECTOR_CASES[0].body()).await;
    let mut template_arns = Vec::new();
    for name in ["EntryBounded", "EntryBoundedOther"] {
        let (_, parsed) =
            create_template(&router, &connector_arn, name, &(TEMPLATE_CASES[0].definition)()).await;
        template_arns.push(
            parsed["TemplateArn"]
                .as_str()
                .unwrap_or_else(|| panic!("setup {name}: no TemplateArn: {parsed}"))
                .to_string(),
        );
    }

    /// A distinct group identifier per index, inside the modelled SID pattern.
    fn group(index: usize) -> String {
        format!("S-1-5-21-1004336348-1177238915-682003330-{}", 1000 + index)
    }

    for index in 0..MAX_ACCESS_CONTROL_ENTRIES_PER_TEMPLATE {
        let body = json!({
            "GroupSecurityIdentifier": group(index),
            "GroupDisplayName": format!("group-{index}"),
            "AccessRights": { "Enroll": "ALLOW", "AutoEnroll": "DENY" },
        });
        let (status, parsed) = create_entry(&router, &template_arns[0], &body).await;
        assert_eq!(
            status, 200,
            "case entry {index}: every create up to the bound must succeed, got {status} / {parsed}"
        );
    }

    let past = MAX_ACCESS_CONTROL_ENTRIES_PER_TEMPLATE;
    let body = json!({
        "GroupSecurityIdentifier": group(past),
        "GroupDisplayName": "one-past-the-bound",
        "AccessRights": { "Enroll": "ALLOW" },
    });
    let (status, parsed) = create_entry(&router, &template_arns[0], &body).await;
    assert_eq!(
        status, 402,
        "case one past the bound: the create must be refused with the modelled quota status, \
         got {status} / {parsed}"
    );
    assert_eq!(
        parsed["__code"].as_str(),
        Some("ServiceQuotaExceededException"),
        "case one past the bound: expected ServiceQuotaExceededException, got {parsed}"
    );
    assert_eq!(
        parsed["ResourceType"].as_str(),
        Some("Template"),
        "case one past the bound: the refusal names the resource holding the bound, got {parsed}"
    );
    let (status, parsed) = get_entry(&router, &template_arns[0], &group(past)).await;
    assert_eq!(
        status, 404,
        "case one past the bound: a refused create must not have been stored, \
         got {status} / {parsed}"
    );

    // The bound is per template, so another template is unaffected.
    let (status, parsed) = create_entry(&router, &template_arns[1], &body).await;
    assert_eq!(
        status, 200,
        "case another template: the per-template bound must not spill over, got {status} / {parsed}"
    );
}

/// `UpdateTemplateGroupAccessControlEntry`: the modelled `PATCH` of one entry, at the
/// same path the read is served from, since the pair in the path is what addresses it.
async fn update_entry(
    router: &MultiServiceRouter,
    template_arn: &str,
    group_security_identifier: &str,
    body: &Value,
) -> (u16, Value) {
    call(
        router,
        "PATCH",
        &entry_path(template_arn, group_security_identifier),
        Some(body),
    )
    .await
}

/// One row of the update table: which of the two optional members the `PATCH` carries
/// — what the rule generalises over — and the group it is applied to.
struct EntryUpdateCase {
    name: &'static str,
    /// A group of this row's own, inside the modelled SID pattern, so each row updates
    /// an entry no other row touches.
    group_security_identifier: String,
    /// `GroupDisplayName`, left out of the request body when `None`.
    group_display_name: Option<String>,
    /// `AccessRights`, left out of the request body when `None`.
    access_rights: Option<Value>,
}

impl EntryUpdateCase {
    fn body(&self) -> Value {
        let mut body = json!({});
        if let Some(name) = &self.group_display_name {
            body["GroupDisplayName"] = json!(name);
        }
        if let Some(rights) = &self.access_rights {
            body["AccessRights"] = rights.clone();
        }
        body
    }
}

/// What every row updates FROM: the entry the create persisted, so each row's
/// expectation for a member it does not carry is this body's value for it.
fn entry_update_baseline(group_security_identifier: &str) -> Value {
    json!({
        "GroupSecurityIdentifier": group_security_identifier,
        "GroupDisplayName": "pki-enrollers",
        "AccessRights": { "Enroll": "ALLOW", "AutoEnroll": "DENY" },
    })
}

/// The rows span which members a `PATCH` supplies — both, either one alone, and
/// neither — and, inside `AccessRights`, each shape the structure can take: both
/// rights, and one right on its own.
fn entry_update_cases() -> Vec<EntryUpdateCase> {
    vec![
        EntryUpdateCase {
            name: "both members supplied, every right flipped",
            group_security_identifier: "S-1-5-21-2001-2002-2003-1101".to_string(),
            group_display_name: Some("enrollment operators".to_string()),
            access_rights: Some(json!({ "Enroll": "DENY", "AutoEnroll": "ALLOW" })),
        },
        EntryUpdateCase {
            name: "only AccessRights supplied, so the display name stands",
            group_security_identifier: "S-1-5-21-2001-2002-2003-1102".to_string(),
            group_display_name: None,
            access_rights: Some(json!({ "Enroll": "ALLOW", "AutoEnroll": "ALLOW" })),
        },
        EntryUpdateCase {
            name: "only AccessRights supplied, carrying one right on its own",
            group_security_identifier: "S-1-5-21-2001-2002-2003-1103".to_string(),
            group_display_name: None,
            access_rights: Some(json!({ "AutoEnroll": "DENY" })),
        },
        EntryUpdateCase {
            // `DisplayName` is modelled `len 0..256`, so its maximum is a row of its own.
            name: "only GroupDisplayName supplied, at the modelled 256-character maximum",
            group_security_identifier: "S-1-5-21-2001-2002-2003-1104".to_string(),
            group_display_name: Some("N".repeat(256)),
            access_rights: None,
        },
        EntryUpdateCase {
            name: "neither member supplied, so the entry keeps everything it held",
            group_security_identifier: "S-1-5-21-2001-2002-2003-1105".to_string(),
            group_display_name: None,
            access_rights: None,
        },
    ]
}

#[tokio::test]
async fn updating_a_group_entry_replaces_the_members_it_supplies_and_keeps_the_rest() {
    let router = router();
    let template_arn = template_for_entries(&router, "EntryUpdate").await;

    for case in entry_update_cases() {
        let baseline = entry_update_baseline(&case.group_security_identifier);
        let (status, parsed) = create_entry(&router, &template_arn, &baseline).await;
        assert_eq!(
            status, 200,
            "case {}: setup create must answer the modelled 200, got {status} / {parsed}",
            case.name
        );
        let (status, parsed) =
            get_entry(&router, &template_arn, &case.group_security_identifier).await;
        assert_eq!(
            status, 200,
            "case {}: setup read must answer 200, got {status} / {parsed}",
            case.name
        );
        let created_at = parsed["AccessControlEntry"]["CreatedAt"].clone();

        let (status, parsed) = update_entry(
            &router,
            &template_arn,
            &case.group_security_identifier,
            &case.body(),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {}: UpdateTemplateGroupAccessControlEntry must answer the modelled 200, \
             got {status} / {parsed}",
            case.name
        );
        // The modelled output is `Unit`, so the success carries no members.
        assert!(
            parsed.is_null() || parsed.as_object().is_some_and(serde_json::Map::is_empty),
            "case {}: the modelled output is empty, got {parsed}",
            case.name
        );

        let (status, parsed) =
            get_entry(&router, &template_arn, &case.group_security_identifier).await;
        assert_eq!(
            status, 200,
            "case {}: the updated entry must read back, got {status} / {parsed}",
            case.name
        );
        let entry = &parsed["AccessControlEntry"];
        let expected_name = case
            .group_display_name
            .clone()
            .unwrap_or_else(|| baseline["GroupDisplayName"].as_str().unwrap_or("").to_string());
        assert_eq!(
            entry["GroupDisplayName"].as_str(),
            Some(expected_name.as_str()),
            "case {}: expected GroupDisplayName {expected_name:?}, got {entry}",
            case.name
        );
        let expected_rights = case
            .access_rights
            .clone()
            .unwrap_or_else(|| baseline["AccessRights"].clone());
        assert_eq!(
            entry["AccessRights"], expected_rights,
            "case {}: expected AccessRights {expected_rights}, got {entry}",
            case.name
        );
        // The pair in the path addresses the entry, so no update moves it.
        assert_eq!(
            entry["TemplateArn"].as_str(),
            Some(template_arn.as_str()),
            "case {}: the entry must still name its template, got {entry}",
            case.name
        );
        assert_eq!(
            entry["GroupSecurityIdentifier"].as_str(),
            Some(case.group_security_identifier.as_str()),
            "case {}: the entry must still name its group, got {entry}",
            case.name
        );
        assert_eq!(
            entry["CreatedAt"], created_at,
            "case {}: an update must not re-create the entry, got {entry}",
            case.name
        );
        let created = entry["CreatedAt"].as_f64().unwrap_or_else(|| {
            panic!(
                "case {}: the entry must report a numeric CreatedAt, got {entry}",
                case.name
            )
        });
        let updated = entry["UpdatedAt"].as_f64().unwrap_or_else(|| {
            panic!(
                "case {}: an updated entry must report a numeric UpdatedAt, got {entry}",
                case.name
            )
        });
        assert!(
            updated >= created,
            "case {}: the touched entry's UpdatedAt must not precede its CreatedAt, \
             got {updated} against {created} in {entry}",
            case.name
        );
    }
}

#[tokio::test]
async fn updating_a_group_entry_on_a_template_that_does_not_exist_is_resource_not_found() {
    let router = router();
    let connector_arn = create_connector(&router, &CONNECTOR_CASES[0].body()).await;
    let case = &entry_update_cases()[0];

    // Two ways a well-formed `TemplateArn` resolves to nothing: a template never
    // minted under a connector this store holds, and one under a connector it does
    // not hold either. Both are refused for the TEMPLATE the request named.
    let absent = [
        (
            "a template never created under an existing connector",
            unminted_template_arn(&connector_arn),
        ),
        (
            "a template under a connector that was never created",
            unminted_template_arn(&format!(
                "{}77777777-6666-4555-a444-333333333333",
                connector_arn_prefix()
            )),
        ),
    ];

    for (name, template_arn) in absent {
        let (status, parsed) = update_entry(
            &router,
            &template_arn,
            &case.group_security_identifier,
            &case.body(),
        )
        .await;
        assert_eq!(
            status, 404,
            "case {name}: a template that does not exist is a 404, got {status} / {parsed}"
        );
        assert_eq!(
            parsed["__code"].as_str(),
            Some("ResourceNotFoundException"),
            "case {name}: expected ResourceNotFoundException, got {parsed}"
        );
        let expected = format!("Template was not found: {template_arn}.");
        assert_eq!(
            parsed["Message"].as_str(),
            Some(expected.as_str()),
            "case {name}: expected message {expected:?}, got {parsed}"
        );
        assert_eq!(
            parsed["ResourceId"].as_str(),
            Some(template_arn.as_str()),
            "case {name}: the refusal must echo the identifier as supplied, got {parsed}"
        );
        assert_eq!(
            parsed["ResourceType"].as_str(),
            Some("Template"),
            "case {name}: the refusal must name the resource type, got {parsed}"
        );

        // The refused update is no upsert: neither the entry nor the template it was
        // addressed under exists afterwards, and both reads refuse it the same way.
        for (reader, (status, parsed)) in [
            (
                "GetTemplateGroupAccessControlEntry",
                get_entry(&router, &template_arn, &case.group_security_identifier).await,
            ),
            ("GetTemplate", get_template(&router, &template_arn).await),
        ] {
            assert_eq!(
                status, 404,
                "case {name}: {reader} must still refuse the ARN, got {status} / {parsed}"
            );
            assert_eq!(
                parsed["Message"].as_str(),
                Some(expected.as_str()),
                "case {name}: {reader} must answer the same message, got {parsed}"
            );
            assert_eq!(
                parsed["ResourceId"].as_str(),
                Some(template_arn.as_str()),
                "case {name}: {reader} must echo the same identifier, got {parsed}"
            );
            assert_eq!(
                parsed["ResourceType"].as_str(),
                Some("Template"),
                "case {name}: {reader} must name the same resource type, got {parsed}"
            );
        }
    }
}

#[tokio::test]
async fn updating_a_group_entry_a_template_does_not_carry_is_resource_not_found() {
    let router = router();
    let template_arn = template_for_entries(&router, "EntryUpdateMissing").await;
    let created = &entry_cases()[0];
    let (status, parsed) = create_entry(&router, &template_arn, &created.body()).await;
    assert_eq!(
        status, 200,
        "setup: the create must succeed, got {status} / {parsed}"
    );

    // This operation updates an entry a create made: a template this store holds and a
    // group it carries no entry for is refused for the ENTRY, and creates none.
    for absent in ["S-1-5-32-544", "S-1-5-21-9999999999-1-2-3"] {
        let (status, parsed) = update_entry(
            &router,
            &template_arn,
            absent,
            &json!({ "AccessRights": { "Enroll": "ALLOW" } }),
        )
        .await;
        assert_eq!(
            status, 404,
            "case {absent}: a group with no entry is a 404, got {status} / {parsed}"
        );
        assert_eq!(
            parsed["__code"].as_str(),
            Some("ResourceNotFoundException"),
            "case {absent}: expected ResourceNotFoundException, got {parsed}"
        );
        let expected = format!("AccessControlEntry was not found: {absent}.");
        assert_eq!(
            parsed["Message"].as_str(),
            Some(expected.as_str()),
            "case {absent}: expected message {expected:?}, got {parsed}"
        );
        assert_eq!(
            parsed["ResourceId"].as_str(),
            Some(absent),
            "case {absent}: the refusal must echo the identifier as supplied, got {parsed}"
        );
        assert_eq!(
            parsed["ResourceType"].as_str(),
            Some("AccessControlEntry"),
            "case {absent}: the refusal must name the resource type, got {parsed}"
        );

        let (status, parsed) = get_entry(&router, &template_arn, absent).await;
        assert_eq!(
            status, 404,
            "case {absent}: a refused update must create no entry, got {status} / {parsed}"
        );
    }

    // The entry the template DOES carry was untouched by those refusals.
    let (status, parsed) =
        get_entry(&router, &template_arn, &created.group_security_identifier).await;
    assert_eq!(
        status, 200,
        "the entry that exists must be unaffected, got {status} / {parsed}"
    );
    assert_eq!(
        parsed["AccessControlEntry"]["AccessRights"], created.body()["AccessRights"],
        "the entry that exists must keep its rights, got {parsed}"
    );
}

/// `DeleteTemplateGroupAccessControlEntry`: the modelled `DELETE` at the path the
/// read is served from, since the pair in the path is what addresses the entry.
async fn delete_entry(
    router: &MultiServiceRouter,
    template_arn: &str,
    group_security_identifier: &str,
) -> (u16, Value) {
    call(
        router,
        "DELETE",
        &entry_path(template_arn, group_security_identifier),
        None,
    )
    .await
}

/// One row of the delete table: what the path the delete addresses resolves to — the
/// one thing the rule generalises over, since a delete asks for an absence whatever
/// is there now.
struct EntryDeleteCase {
    case: String,
    /// The `TemplateArn` in the path.
    template_arn: String,
    /// The `GroupSecurityIdentifier` in the path.
    group_security_identifier: String,
    /// The entry to create before the delete, so a row covers a removal that has
    /// something to remove as well as the rows that do not.
    create: Option<Value>,
    /// Whether this service holds the template the path names, which is what decides
    /// WHICH resource a read of the same path afterwards reports as absent.
    template_exists: bool,
}

impl EntryDeleteCase {
    /// The refusal a read of the same path answers once the delete has run: the
    /// template when that is what resolves to nothing, else the entry.
    fn expected_absence(&self) -> (&'static str, String) {
        if self.template_exists {
            (
                "AccessControlEntry",
                self.group_security_identifier.clone(),
            )
        } else {
            ("Template", self.template_arn.clone())
        }
    }
}

/// The rows of [`EntryDeleteCase`]: an entry this service holds (in two of the forms
/// the SID pattern takes), a group the template carries no entry for, and three ways
/// the template in the path resolves to nothing — never minted under a connector this
/// store holds, minted under no connector at all, and carried away by the delete of
/// its connector.
async fn entry_delete_cases(router: &MultiServiceRouter) -> Vec<EntryDeleteCase> {
    let connector_arn = create_connector(router, &CONNECTOR_CASES[0].body()).await;
    let (status, parsed) = create_template(
        router,
        &connector_arn,
        "EntryDelete",
        &(TEMPLATE_CASES[0].definition)(),
    )
    .await;
    assert_eq!(
        status, 200,
        "setup EntryDelete: CreateTemplate must answer the modelled 200, got {status} / {parsed}"
    );
    let template_arn = parsed["TemplateArn"]
        .as_str()
        .unwrap_or_else(|| panic!("setup EntryDelete: no TemplateArn: {parsed}"))
        .to_string();

    // A connector of its own with a template and an entry under it, then deleted: the
    // template went with the connector, so this row's path resolves to nothing by the
    // cascade rather than by never having been created.
    let cascaded_connector = create_connector(router, &CONNECTOR_CASES[1].body()).await;
    let (status, parsed) = create_template(
        router,
        &cascaded_connector,
        "EntryDeleteCascade",
        &(TEMPLATE_CASES[0].definition)(),
    )
    .await;
    assert_eq!(
        status, 200,
        "setup EntryDeleteCascade: CreateTemplate must answer the modelled 200, \
         got {status} / {parsed}"
    );
    let cascaded_template = parsed["TemplateArn"]
        .as_str()
        .unwrap_or_else(|| panic!("setup EntryDeleteCascade: no TemplateArn: {parsed}"))
        .to_string();
    let cascaded_entry = &entry_cases()[0];
    let (status, parsed) = create_entry(router, &cascaded_template, &cascaded_entry.body()).await;
    assert_eq!(
        status, 200,
        "setup EntryDeleteCascade: the create must succeed, got {status} / {parsed}"
    );
    let (status, parsed) = call(
        router,
        "DELETE",
        &format!("/connectors/{}", encode_label(&cascaded_connector)),
        None,
    )
    .await;
    assert_eq!(
        status, 202,
        "setup EntryDeleteCascade: DeleteConnector must answer the modelled 202, \
         got {status} / {parsed}"
    );

    let held = entry_cases();
    vec![
        EntryDeleteCase {
            case: format!("an entry this template carries ({})", held[0].name),
            template_arn: template_arn.clone(),
            group_security_identifier: held[0].group_security_identifier.clone(),
            create: Some(held[0].body()),
            template_exists: true,
        },
        EntryDeleteCase {
            case: format!("an entry this template carries ({})", held[1].name),
            template_arn: template_arn.clone(),
            group_security_identifier: held[1].group_security_identifier.clone(),
            create: Some(held[1].body()),
            template_exists: true,
        },
        EntryDeleteCase {
            case: "a group this template carries no entry for".to_string(),
            template_arn: template_arn.clone(),
            group_security_identifier: "S-1-5-32-544".to_string(),
            create: None,
            template_exists: true,
        },
        EntryDeleteCase {
            case: "a template never created under a connector this store holds".to_string(),
            template_arn: unminted_template_arn(&connector_arn),
            group_security_identifier: held[0].group_security_identifier.clone(),
            create: None,
            template_exists: false,
        },
        EntryDeleteCase {
            case: "a template under a connector that was never created".to_string(),
            template_arn: unminted_template_arn(&format!(
                "{}55555555-4444-4333-a222-111111111111",
                connector_arn_prefix()
            )),
            group_security_identifier: held[2].group_security_identifier.clone(),
            create: None,
            template_exists: false,
        },
        EntryDeleteCase {
            case: "a template whose connector was deleted".to_string(),
            template_arn: cascaded_template,
            group_security_identifier: cascaded_entry.group_security_identifier.clone(),
            create: None,
            template_exists: false,
        },
    ]
}

#[tokio::test]
async fn deleting_a_group_entry_is_idempotent_whatever_the_path_resolves_to() {
    let router = router();

    for row in entry_delete_cases(&router).await {
        if let Some(body) = &row.create {
            let (status, parsed) = create_entry(&router, &row.template_arn, body).await;
            assert_eq!(
                status, 200,
                "case {:?}: setup create must answer the modelled 200, got {status} / {parsed}",
                row.case
            );
            let (status, parsed) =
                get_entry(&router, &row.template_arn, &row.group_security_identifier).await;
            assert_eq!(
                status, 200,
                "case {:?}: the entry must be there before the delete, got {status} / {parsed}",
                row.case
            );
        }

        // Twice: the operation is `@idempotent`, so a repeat of the same request —
        // which is what a retried delete is — answers the same success and is no more a
        // refusal the second time than the first.
        for attempt in 1..=2 {
            let (status, parsed) =
                delete_entry(&router, &row.template_arn, &row.group_security_identifier).await;
            assert_eq!(
                status, 200,
                "case {:?}: attempt {attempt} of DeleteTemplateGroupAccessControlEntry must \
                 answer the modelled 200, got {status} / {parsed}",
                row.case
            );
            // The modelled output is `Unit`, so the success carries no members.
            assert!(
                parsed.is_null() || parsed.as_object().is_some_and(serde_json::Map::is_empty),
                "case {:?}: attempt {attempt}: the modelled output is empty, got {parsed}",
                row.case
            );
        }

        // What the delete asked for: the pair the path names reports no entry
        // afterwards, in this service's one not-found wording for whichever resource
        // now resolves to nothing.
        let (resource_type, identifier) = row.expected_absence();
        let (status, parsed) =
            get_entry(&router, &row.template_arn, &row.group_security_identifier).await;
        assert_eq!(
            status, 404,
            "case {:?}: the entry must be gone after the delete, got {status} / {parsed}",
            row.case
        );
        assert_eq!(
            parsed["__code"].as_str(),
            Some("ResourceNotFoundException"),
            "case {:?}: expected ResourceNotFoundException, got {parsed}",
            row.case
        );
        let expected = format!("{resource_type} was not found: {identifier}.");
        assert_eq!(
            parsed["Message"].as_str(),
            Some(expected.as_str()),
            "case {:?}: expected message {expected:?}, got {parsed}",
            row.case
        );
        assert_eq!(
            parsed["ResourceType"].as_str(),
            Some(resource_type),
            "case {:?}: the refusal must name the resource type, got {parsed}",
            row.case
        );

        // A delete of an absent entry minted nothing either: the template it named is
        // exactly as absent as it was.
        if !row.template_exists {
            let (status, parsed) = get_template(&router, &row.template_arn).await;
            assert_eq!(
                status, 404,
                "case {:?}: the delete must not have created the template it named, \
                 got {status} / {parsed}",
                row.case
            );
        }
    }
}

#[tokio::test]
async fn deleting_one_group_entry_leaves_every_other_entry_where_it_was() {
    let router = router();
    let connector_arn = create_connector(&router, &CONNECTOR_CASES[0].body()).await;
    let mut template_arns = Vec::new();
    for name in ["EntryDeleteScopeFirst", "EntryDeleteScopeSecond"] {
        let (_, parsed) =
            create_template(&router, &connector_arn, name, &(TEMPLATE_CASES[0].definition)()).await;
        template_arns.push(
            parsed["TemplateArn"]
                .as_str()
                .unwrap_or_else(|| panic!("setup {name}: no TemplateArn: {parsed}"))
                .to_string(),
        );
    }
    let entries = entry_cases();

    // Every group of the table on BOTH templates, so the removal below has neighbours
    // on its own template and a namesake on the other one.
    for template_arn in &template_arns {
        for case in &entries {
            let (status, parsed) = create_entry(&router, template_arn, &case.body()).await;
            assert_eq!(
                status, 200,
                "setup {template_arn} / {}: the create must succeed, got {status} / {parsed}",
                case.name
            );
        }
    }

    let removed = &entries[1];
    let (status, parsed) = delete_entry(
        &router,
        &template_arns[0],
        &removed.group_security_identifier,
    )
    .await;
    assert_eq!(
        status, 200,
        "the delete must answer the modelled 200, got {status} / {parsed}"
    );

    for template_arn in &template_arns {
        for case in &entries {
            let (status, parsed) =
                get_entry(&router, template_arn, &case.group_security_identifier).await;
            // The pair addresses the entry, so exactly one entry of one template went.
            let survives = !(template_arn == &template_arns[0]
                && case.group_security_identifier == removed.group_security_identifier);
            if !survives {
                assert_eq!(
                    status, 404,
                    "case {template_arn} / {}: the deleted entry must be gone, \
                     got {status} / {parsed}",
                    case.name
                );
                continue;
            }
            assert_eq!(
                status, 200,
                "case {template_arn} / {}: an entry no delete named must still read back, \
                 got {status} / {parsed}",
                case.name
            );
            assert_eq!(
                parsed["AccessControlEntry"]["AccessRights"], case.body()["AccessRights"],
                "case {template_arn} / {}: a surviving entry keeps its rights, got {parsed}",
                case.name
            );
            assert_eq!(
                parsed["AccessControlEntry"]["GroupDisplayName"].as_str(),
                Some(case.group_display_name.as_str()),
                "case {template_arn} / {}: a surviving entry keeps its display name, got {parsed}",
                case.name
            );
        }
    }

    // The group whose entry went may be entered again: the delete took the record away
    // and left no tombstone behind it.
    let (status, parsed) = create_entry(&router, &template_arns[0], &removed.body()).await;
    assert_eq!(
        status, 200,
        "re-creating a deleted entry must succeed, got {status} / {parsed}"
    );
    let (status, parsed) = get_entry(
        &router,
        &template_arns[0],
        &removed.group_security_identifier,
    )
    .await;
    assert_eq!(
        status, 200,
        "the re-created entry must read back, got {status} / {parsed}"
    );
    assert_eq!(
        parsed["AccessControlEntry"]["AccessRights"], removed.body()["AccessRights"],
        "the re-created entry must carry the rights the create supplied, got {parsed}"
    );
}

// ---------------------------------------------------------------------------
// The address a connector ANNOUNCES its enrollment policy server at
// ---------------------------------------------------------------------------

/// The path a connector's enrollment policy server is announced under, behind the
/// reserved segment every address this emulator announces on its own endpoint sits
/// under and the segment naming this plane: the Region, the connector's id, and the
/// Active Directory policy-provider CEP path AWS publishes such an endpoint under
/// (see `state::enrollment_policy_server_endpoint`).
fn expected_enrollment_endpoint(authority: &str, connector_id: &str) -> String {
    format!(
        "https://{authority}/_aws/cep/{REGION}/{connector_id}\
         /ADPolicyProvider_CEP_Kerberos/service.svc/CEP"
    )
}

/// The `host[:port]` of the base this emulator reports while it is served on no port —
/// which is the position an in-process suite's router is in, and the only address such
/// an emulator has to name. Taken from the framework's own constant, so this case
/// cannot drift from the base a handler reads.
fn unserved_authority() -> String {
    smithy_server_runtime::UNSERVED_URL_BASE
        .trim_start_matches("https://")
        .to_string()
}

/// One row: the host a request REACHED this emulator on, and the authority the
/// connector it creates must therefore be announced at.
struct EnrollmentEndpointCase {
    name: &'static str,
    /// The `Host` (and absolute-form URI authority) the create arrives with.
    host: &'static str,
    /// The authority the announced endpoint must carry, or `None` when the request
    /// addressed a host that names a service, where the address to announce is the
    /// base this emulator itself reports ([`unserved_authority`]).
    expected_authority: Option<&'static str>,
    /// A directory of this row's own, pattern-admitted (`^d-[0-9a-f]{10}$`) and named
    /// by no other case in this suite.
    directory_id: &'static str,
}

/// The rows span what the rule generalises over — the FORM of the address a client
/// reached this emulator on: a loopback name with a port, an IPv4 address with a
/// port, a bracketed IPv6 literal with a port, and the endpoint hosts AWS publishes
/// this service at (which name a service, so they are not an address of this
/// emulator's), in this Region and in another.
const ENROLLMENT_ENDPOINT_CASES: &[EnrollmentEndpointCase] = &[
    EnrollmentEndpointCase {
        name: "a client configured with the local endpoint URL",
        host: "localhost:9297",
        expected_authority: Some("localhost:9297"),
        directory_id: "d-aaaa000011",
    },
    EnrollmentEndpointCase {
        name: "a client that dialled the loopback address on another port",
        host: "127.0.0.1:34567",
        expected_authority: Some("127.0.0.1:34567"),
        directory_id: "d-bbbb000022",
    },
    EnrollmentEndpointCase {
        name: "a client that dialled the IPv6 loopback literal",
        host: "[::1]:8443",
        expected_authority: Some("[::1]:8443"),
        directory_id: "d-cccc000033",
    },
    EnrollmentEndpointCase {
        name: "an SDK addressing this service's published endpoint host",
        host: "pca-connector-ad.us-west-2.amazonaws.com",
        expected_authority: None,
        directory_id: "d-dddd000044",
    },
    EnrollmentEndpointCase {
        name: "an SDK addressing this service's published endpoint host in another Region",
        host: "pca-connector-ad.eu-west-1.amazonaws.com",
        expected_authority: None,
        directory_id: "d-eeee000055",
    },
];

impl EnrollmentEndpointCase {
    fn body(&self) -> Value {
        json!({
            "DirectoryId": self.directory_id,
            "CertificateAuthorityArn": format!(
                "arn:aws:acm-pca:{REGION}:{ACCOUNT}:certificate-authority/\
                 66666666-7777-8888-9999-aaaaaaaaaaaa"
            ),
            "VpcInformation": { "SecurityGroupIds": ["sg-0123456789abcdef0"] },
        })
    }

    fn authority(&self) -> String {
        self.expected_authority
            .map_or_else(unserved_authority, str::to_string)
    }
}

/// `CreateConnector` arriving on `host`, answering the ARN it minted. The directory is
/// registered first, which is the prerequisite the create resolves.
async fn create_connector_at_host(
    router: &MultiServiceRouter,
    host: &str,
    body: &Value,
) -> String {
    let directory_id = body["DirectoryId"]
        .as_str()
        .unwrap_or_else(|| panic!("a connector body must carry a DirectoryId: {body}"));
    register_directory(router, directory_id).await;
    let (status, code, parsed) = call_at_host(
        router,
        host,
        ACCOUNT_KEY_ID,
        "POST",
        "/connectors",
        Some(body),
    )
    .await;
    assert_eq!(
        status, 202,
        "host {host}: CreateConnector must answer the modelled 202, \
         got {status} / {code:?} / {parsed}"
    );
    parsed["ConnectorArn"]
        .as_str()
        .unwrap_or_else(|| panic!("host {host}: CreateConnector returned no ConnectorArn: {parsed}"))
        .to_string()
}

/// The `CertificateEnrollmentPolicyServerEndpoint` `ListConnectors` serves for `arn`.
async fn listed_enrollment_endpoint(router: &MultiServiceRouter, arn: &str) -> String {
    let (status, listed) = call(router, "GET", "/connectors", None).await;
    assert_eq!(
        status, 200,
        "ListConnectors must answer 200, got {status} / {listed}"
    );
    listed["Connectors"]
        .as_array()
        .and_then(|summaries| {
            summaries
                .iter()
                .find(|summary| summary["Arn"].as_str() == Some(arn))
                .cloned()
        })
        .unwrap_or_else(|| panic!("ListConnectors served no summary for {arn}: {listed}"))
        ["CertificateEnrollmentPolicyServerEndpoint"]
        .as_str()
        .unwrap_or_default()
        .to_string()
}

#[tokio::test]
async fn the_enrollment_endpoint_is_announced_on_an_address_this_emulator_answers_on() {
    let router = router();
    let prefix = connector_arn_prefix();
    let mut announced = BTreeSet::new();

    for case in ENROLLMENT_ENDPOINT_CASES {
        let arn = create_connector_at_host(&router, case.host, &case.body()).await;
        let connector_id = arn[prefix.len()..].to_string();
        let expected = expected_enrollment_endpoint(&case.authority(), &connector_id);

        let (status, read) = get_connector(&router, &arn).await;
        assert_eq!(
            status, 200,
            "case {}: GetConnector must read the connector back, got {status} / {read}",
            case.name
        );
        let from_get = read["Connector"]["CertificateEnrollmentPolicyServerEndpoint"]
            .as_str()
            .unwrap_or_default();
        assert_eq!(
            from_get, expected,
            "case {}: GetConnector must announce the enrollment endpoint on the address the \
             create reached this emulator on: expected {expected:?}, got {from_get:?}",
            case.name
        );

        // The same projection of the same record: the list reports what the read does.
        let from_list = listed_enrollment_endpoint(&router, &arn).await;
        assert_eq!(
            from_list, expected,
            "case {}: ListConnectors must serve the same endpoint GetConnector does: \
             expected {expected:?}, got {from_list:?}",
            case.name
        );

        // Whatever address it is announced on, it is never a host AWS publishes: such a
        // host resolves nowhere near this process.
        assert!(
            !from_list.contains("amazonaws.com"),
            "case {}: the announced endpoint must name no AWS-published host, got {from_list:?}",
            case.name
        );
        assert!(
            announced.insert(from_list.clone()),
            "case {}: two connectors must not share one enrollment endpoint, got {from_list:?}",
            case.name
        );
    }

    assert_eq!(
        announced.len(),
        ENROLLMENT_ENDPOINT_CASES.len(),
        "every case must have announced an endpoint of its own, got {announced:?}"
    );
}

#[tokio::test]
async fn the_enrollment_endpoint_is_fixed_when_the_connector_is_created() {
    let router = router();
    let prefix = connector_arn_prefix();
    // Created on the local endpoint URL a client on this machine dials...
    let case = &ENROLLMENT_ENDPOINT_CASES[0];
    let mut body = case.body();
    body["DirectoryId"] = json!("d-ffff000066");
    let arn = create_connector_at_host(&router, case.host, &body).await;
    let expected = expected_enrollment_endpoint(&case.authority(), &arn[prefix.len()..]);

    // ...and read back through requests arriving on every other address: a read reports
    // the connector's own stored endpoint and recomputes nothing, so the value a client
    // was handed does not move under it.
    for other in &ENROLLMENT_ENDPOINT_CASES[1..] {
        let (status, code, read) = call_at_host(
            &router,
            other.host,
            ACCOUNT_KEY_ID,
            "GET",
            &format!("/connectors/{}", encode_label(&arn)),
            None,
        )
        .await;
        assert_eq!(
            status, 200,
            "read from {}: GetConnector must answer 200, got {status} / {code:?} / {read}",
            other.name
        );
        let from_get = read["Connector"]["CertificateEnrollmentPolicyServerEndpoint"]
            .as_str()
            .unwrap_or_default();
        assert_eq!(
            from_get, expected,
            "read from {}: the endpoint is fixed when the connector is created: \
             expected {expected:?}, got {from_get:?}",
            other.name
        );
    }
}
