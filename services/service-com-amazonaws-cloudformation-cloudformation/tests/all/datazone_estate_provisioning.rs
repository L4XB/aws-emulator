// SPDX-License-Identifier: CC0-1.0

//! The Amazon DataZone estate a stack declares, end to end: the governance domain, the
//! project, the environment profile and the project profile exist in that service itself,
//! under the identifiers it minted; an update that drops the children takes only those away;
//! deleting the stack takes the domain away — and a declaration that service REFUSES fails
//! the resource with its own refusal and rolls the stack back.
//!
//! RULE: a resource type AWS publishes is one a template may declare, and a declaration of it
//! is DEPLOYED by calling the service that owns the type — so the handle the stack publishes
//! (`Ref`) resolves in that service, the values the type publishes are the ones that service
//! reported, and what that service refuses is a FAILED RESOURCE rather than the
//! `Template format error: Unrecognized resource types` a type CloudFormation does not know
//! is refused with.
//!
//! The rows of the deploy table differ along what the rule generalises over: WHICH of the
//! four `AWS::DataZone::*` types the stack declares, which domain VERSION the domain is
//! created at (the default, and `V2` with the service role that version takes), which
//! published return value the output reads (`Ref`, `Fn::GetAtt Id`, `ProjectId`,
//! `EnvironmentBlueprintId`, `CreatedAt`), and whether the declaration carries the type's own
//! `Tags`.
//!
//! Everything goes over the wire each service speaks through the one router `harness.rs`
//! builds — the CloudFormation calls over its awsQuery wire, the Amazon DataZone calls over
//! that service's own `restJson1` wire — so what is asserted is what a client that deploys the
//! template and then calls Amazon DataZone observes.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::harness::{
    call, create_stack, member, router, settled_stack_status, stack_event_reasons, REGION,
    SETTLE_DEADLINE, SETTLE_POLL_INTERVAL,
};
use crate::stack_lifecycle::{describe_stack, output_value};

/// The resource types under test.
const DOMAIN: &str = "AWS::DataZone::Domain";
const PROJECT: &str = "AWS::DataZone::Project";
const ENVIRONMENT_PROFILE: &str = "AWS::DataZone::EnvironmentProfile";
const PROJECT_PROFILE: &str = "AWS::DataZone::ProjectProfile";

/// The fixed text CloudFormation refuses a template declaring a type it does NOT know with,
/// which no row of either table may ever see.
const UNRECOGNIZED_TYPES: &str = "Unrecognized resource types";

/// The service principal a domain's roles have to admit, which is what Amazon DataZone's own
/// create resolves them against.
const DATAZONE_PRINCIPAL: &str = "datazone.amazonaws.com";

/// The blueprint every domain is born holding that an environment profile of this suite is
/// made from — the data-lake blueprint Amazon DataZone manages.
const MANAGED_BLUEPRINT: &str = "DefaultDataLake";

/// The refusal Amazon DataZone answers a call into an API family the addressed domain's
/// version does not serve with, which the failed resource's reason quotes.
const API_NOT_SUPPORTED: &str = "API not supported for domain version";

/// The `HandlerErrorCode` a refusal of the REQUEST is classified under, which the failed
/// resource's reason closes with.
const HANDLER_ERROR_INVALID_REQUEST: &str = "HandlerErrorCode: InvalidRequest";

/// The trust policy a domain's roles carry, naming the principal that service assumes them as.
fn trust_policy() -> Value {
    json!({
        "Version": "2012-10-17",
        "Statement": [{
            "Effect": "Allow",
            "Principal": {"Service": DATAZONE_PRINCIPAL},
            "Action": ["sts:AssumeRole", "sts:TagSession"],
        }],
    })
}

/// One Amazon DataZone call over the `restJson1` wire its model declares, on the method and
/// URI that operation's own `@http` binding names, signed for `datazone` — that model's own
/// `sigv4Name` — in the Region the stack's resources live in.
async fn datazone(
    router: &MultiServiceRouter,
    method: &str,
    uri: &str,
    body: Option<&Value>,
) -> (u16, Value) {
    let payload = body.map(ToString::to_string).unwrap_or_default();
    let request = http::Request::builder()
        .method(method)
        .uri(format!("https://datazone.{REGION}.amazonaws.com{uri}"))
        .header("host", format!("datazone.{REGION}.amazonaws.com"))
        .header("content-type", "application/json")
        .header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/{REGION}/datazone/\
                 aws4_request, SignedHeaders=host, Signature=0123456789abcdef"
            ),
        )
        .body(bytes::Bytes::from(payload))
        .expect("a well-formed Amazon DataZone request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let raw = response.into_body();
    let parsed = if raw.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&raw).unwrap_or(Value::Null)
    };
    (status, parsed)
}

/// That service's own read of one governance domain, by the `DomainId` it minted.
async fn get_domain(router: &MultiServiceRouter, domain: &str) -> (u16, Value) {
    datazone(router, "GET", &format!("/v2/domains/{domain}"), None).await
}

/// The `id` of every item one of that service's listings reports, in the order reported.
async fn listed_ids(router: &MultiServiceRouter, uri: &str) -> Vec<String> {
    let (status, answered) = datazone(router, "GET", uri, None).await;
    assert_eq!(
        status, 200,
        "expected HTTP 200 from the listing at {uri}, got {status} with {answered}"
    );
    answered
        .get("items")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default()
        .iter()
        .filter_map(|item| item.get("id").and_then(Value::as_str).map(str::to_string))
        .collect()
}

/// The `EnvironmentBlueprintId` of the managed blueprint every domain is born holding, read
/// out of that service's own listing — which is how a client discovers it.
async fn blueprint_id(router: &MultiServiceRouter, domain: &str) -> String {
    let (status, answered) = datazone(
        router,
        "GET",
        &format!("/v2/domains/{domain}/environment-blueprints?name={MANAGED_BLUEPRINT}"),
        None,
    )
    .await;
    assert_eq!(
        status, 200,
        "expected HTTP 200 from ListEnvironmentBlueprints, got {status} with {answered}"
    );
    answered["items"][0]["id"]
        .as_str()
        .unwrap_or_else(|| panic!("a domain holds the managed blueprints, got {answered}"))
        .to_string()
}

/// Submit `template` as `stack_name` and answer the `CreateStack` body: a type AWS publishes
/// is ADMITTED, so this never sees the template-format refusal.
async fn submitted(router: &MultiServiceRouter, case: &str, stack_name: &str, template: &str) {
    let (status, body) = create_stack(
        router,
        stack_name,
        template,
        &[member("Capabilities.member.1", "CAPABILITY_IAM")],
    )
    .await;
    assert!(
        !body.contains(UNRECOGNIZED_TYPES),
        "case {case:?}: expected every type Amazon Web Services publishes to be recognised, got \
         {body}"
    );
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from CreateStack — every `AWS::DataZone::*` type is one \
         a template may declare — got {status} with body {body}"
    );
}

/// Deploy `template` as `stack_name` and answer the `DescribeStacks` body of the COMPLETED
/// stack, quoting the stack's own failure reasons when the create did not complete.
async fn deployed(
    router: &MultiServiceRouter,
    case: &str,
    stack_name: &str,
    template: &str,
) -> String {
    submitted(router, case, stack_name, template).await;
    let reached = settled_stack_status(case, router, REGION, stack_name).await;
    assert_eq!(
        reached, "CREATE_COMPLETE",
        "case {case:?}: expected the create to complete, got {reached} with failure reasons {:?}",
        stack_event_reasons(router, REGION, stack_name).await
    );
    let (status, described) = describe_stack(router, stack_name).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from DescribeStacks, got {status} with {described}"
    );
    described
}

/// Apply `template` to `stack_name` and answer the status the update settled in, together
/// with the stack's own event reasons.
async fn updated(
    router: &MultiServiceRouter,
    case: &str,
    stack_name: &str,
    template: &str,
) -> (String, Vec<String>) {
    let (status, body) = call(
        router,
        "UpdateStack",
        &[
            member("StackName", stack_name),
            member("TemplateBody", template),
            member("Capabilities.member.1", "CAPABILITY_IAM"),
        ],
    )
    .await;
    assert!(
        !body.contains(UNRECOGNIZED_TYPES),
        "case {case:?}: expected every type Amazon Web Services publishes to be recognised, got \
         {body}"
    );
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from UpdateStack, got {status} with {body}"
    );
    let reached = settled_stack_status(case, router, REGION, stack_name).await;
    let reasons = stack_event_reasons(router, REGION, stack_name).await;
    (reached, reasons)
}

/// Whether `id` has the form a `DomainId` publishes (`^dzd[-_][a-zA-Z0-9_-]{1,36}$`), which is
/// what a client hands every domain-scoped call as its URI label.
fn is_a_domain_id(id: &str) -> bool {
    let Some(rest) = id.strip_prefix("dzd").filter(|rest| rest.len() >= 2) else {
        return false;
    };
    let (separator, drawn) = rest.split_at(1);
    (separator == "-" || separator == "_")
        && (1..=36).contains(&drawn.chars().count())
        && drawn
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
}

/// Whether `id` has the form the identifier of a resource a domain HOLDS publishes
/// (`^[a-zA-Z0-9_-]{1,36}$`).
fn is_a_held_resource_id(id: &str) -> bool {
    (1..=36).contains(&id.chars().count())
        && id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
}

/// The declaration of the IAM role a domain is run as, which that service resolves against
/// this account's own IAM before it mints the domain.
fn exec_role() -> Value {
    json!({
        "Type": "AWS::IAM::Role",
        "Properties": {"AssumeRolePolicyDocument": trust_policy()},
    })
}

/// The template one row deploys FIRST: the role and one domain, read back by `Ref` and by
/// every attribute the type publishes.
fn domain_template(domain_properties: Value) -> String {
    json!({
        "AWSTemplateFormatVersion": "2010-09-09",
        "Resources": {
            "ExecRole": exec_role(),
            "Domain": {"Type": DOMAIN, "Properties": domain_properties},
        },
        "Outputs": {
            "DomainRef": {"Value": {"Ref": "Domain"}},
            "DomainId": {"Value": {"Fn::GetAtt": ["Domain", "Id"]}},
            "DomainArn": {"Value": {"Fn::GetAtt": ["Domain", "Arn"]}},
        },
    })
    .to_string()
}

/// One row of the deploy table: which domain the stack declares, and what that domain must
/// read back as.
struct Row {
    case: &'static str,
    stack_name: &'static str,
    /// The `Properties` of the declared domain, less the execution role every row reads from
    /// the stack's own role.
    properties: Value,
    /// The `domainVersion` that service must report the domain at.
    domain_version: &'static str,
    /// The tags the domain must carry, as the declaration states them.
    tags: &'static [(&'static str, &'static str)],
}

fn rows() -> Vec<Row> {
    vec![
        // The default domain version, single sign-on disabled, with the type's own tags.
        Row {
            case: "the default domain version, with the type's own tags",
            stack_name: "datazone-domain-default",
            properties: json!({
                "Name": "dz-default",
                "DomainExecutionRole": {"Fn::GetAtt": ["ExecRole", "Arn"]},
                "SingleSignOn": {"Type": "DISABLED"},
                "Tags": [{"Key": "estate", "Value": "default"}],
            }),
            // `DomainVersion` is V1 | V2 (smithy_query query="shape" shape="DomainVersion"); a
            // create naming none gets the older version.
            domain_version: "V1",
            tags: &[("estate", "default")],
        },
        // The newer version, which takes a service role beside the execution role, and no
        // tags at all.
        Row {
            case: "the newer domain version with its own service role, and no tags",
            stack_name: "datazone-domain-v2",
            properties: json!({
                "Name": "dz-v2",
                "DomainExecutionRole": {"Fn::GetAtt": ["ExecRole", "Arn"]},
                "ServiceRole": {"Fn::GetAtt": ["ExecRole", "Arn"]},
                "DomainVersion": "V2",
                "SingleSignOn": {"Type": "DISABLED"},
                "Description": "the estate the newer version governs",
            }),
            domain_version: "V2",
            tags: &[],
        },
    ]
}

#[tokio::test]
async fn a_declared_domain_is_created_in_amazon_datazone_and_read_back_by_its_published_id() {
    let router = router();
    for row in rows() {
        let described = deployed(
            &router,
            row.case,
            row.stack_name,
            &domain_template(row.properties.clone()),
        )
        .await;

        // `Ref` returns the `DomainId` that service minted, and `Fn::GetAtt Id` the same
        // identifier — neither a name the template states.
        let published = output_value(&described, "DomainRef")
            .unwrap_or_else(|| panic!("case {:?}: no DomainRef output in {described}", row.case));
        assert!(
            is_a_domain_id(&published),
            "case {:?}: expected a minted DomainId, got {published:?}",
            row.case
        );
        assert_eq!(
            output_value(&described, "DomainId").as_deref(),
            Some(published.as_str()),
            "case {:?}: expected the Id attribute to be the identifier Ref publishes, got \
             {described}",
            row.case
        );

        // The domain really exists in that service, under the identity the stack published,
        // carrying exactly what the declaration stated.
        let (status, domain) = get_domain(&router, &published).await;
        assert_eq!(
            status, 200,
            "case {:?}: expected Amazon DataZone's own GetDomain to resolve {published:?}, got \
             {status} with {domain}",
            row.case
        );
        let declared_name = row.properties["Name"].as_str().unwrap_or_default();
        assert_eq!(
            (
                domain.get("name").and_then(Value::as_str),
                domain.get("status").and_then(Value::as_str),
                domain.get("domainVersion").and_then(Value::as_str),
                domain
                    .get("singleSignOn")
                    .and_then(|sso| sso.get("type"))
                    .and_then(Value::as_str),
            ),
            (
                Some(declared_name),
                Some("AVAILABLE"),
                Some(row.domain_version),
                Some("DISABLED"),
            ),
            "case {:?}: expected the templated domain, got {domain}",
            row.case
        );
        // The ARN the type publishes is the one that service built around the identifier it
        // minted, not one the naming rules computed.
        assert_eq!(
            output_value(&described, "DomainArn").as_deref(),
            domain.get("arn").and_then(Value::as_str),
            "case {:?}: expected the ARN that service reports, got {described}",
            row.case
        );
        // A row that declares the newer version's service role reads it back; one that
        // declares none has none.
        assert_eq!(
            domain.get("serviceRole").and_then(Value::as_str).is_some(),
            row.properties.get("ServiceRole").is_some(),
            "case {:?}: expected the declared service role to decide what is reported, got \
             {domain}",
            row.case
        );
        // And the tag set the declaration states is the one the domain carries.
        for (key, value) in row.tags {
            assert_eq!(
                domain
                    .get("tags")
                    .and_then(|tags| tags.get(*key))
                    .and_then(Value::as_str),
                Some(*value),
                "case {:?}: expected the declared tag {key:?}, got {domain}",
                row.case
            );
        }
    }
}

#[tokio::test]
async fn the_children_a_domain_holds_are_created_dropped_and_released_with_the_stack() {
    let router = router();
    let case = "a project and an environment profile under a templated domain";
    let stack_name = "datazone-domain-children";
    let domain_properties = json!({
        "Name": "dz-children",
        "DomainExecutionRole": {"Fn::GetAtt": ["ExecRole", "Arn"]},
        "SingleSignOn": {"Type": "DISABLED"},
    });

    // The domain first: the blueprint an environment profile is made from is minted WITH the
    // domain, so a client reads its id out of that service before it declares the profile.
    let described = deployed(
        &router,
        case,
        stack_name,
        &domain_template(domain_properties.clone()),
    )
    .await;
    let domain = output_value(&described, "DomainRef")
        .unwrap_or_else(|| panic!("case {case:?}: no DomainRef output in {described}"));
    let blueprint = blueprint_id(&router, &domain).await;

    // Then the two children, each addressed by the domain the stack published and depending
    // on each other through the values the types publish.
    let with_children = json!({
        "AWSTemplateFormatVersion": "2010-09-09",
        "Resources": {
            "ExecRole": exec_role(),
            "Domain": {"Type": DOMAIN, "Properties": domain_properties},
            "Project": {
                "Type": PROJECT,
                "Properties": {
                    "DomainIdentifier": {"Ref": "Domain"},
                    "Name": "p1",
                },
            },
            "EnvProfile": {
                "Type": ENVIRONMENT_PROFILE,
                "Properties": {
                    "DomainIdentifier": {"Ref": "Domain"},
                    "ProjectIdentifier": {"Fn::GetAtt": ["Project", "Id"]},
                    "EnvironmentBlueprintIdentifier": blueprint,
                    "Name": "ep1",
                    "AwsAccountId": {"Ref": "AWS::AccountId"},
                    "AwsAccountRegion": {"Ref": "AWS::Region"},
                },
            },
        },
        "Outputs": {
            "DomainRef": {"Value": {"Ref": "Domain"}},
            "ProjectRef": {"Value": {"Ref": "Project"}},
            "ProjectId": {"Value": {"Fn::GetAtt": ["Project", "Id"]}},
            "ProfileRef": {"Value": {"Ref": "EnvProfile"}},
            "ProfileId": {"Value": {"Fn::GetAtt": ["EnvProfile", "Id"]}},
            "ProfileProjectId": {"Value": {"Fn::GetAtt": ["EnvProfile", "ProjectId"]}},
            "ProfileBlueprintId": {
                "Value": {"Fn::GetAtt": ["EnvProfile", "EnvironmentBlueprintId"]}
            },
            "ProfileCreatedAt": {"Value": {"Fn::GetAtt": ["EnvProfile", "CreatedAt"]}},
        },
    })
    .to_string();
    let (reached, reasons) = updated(&router, case, stack_name, &with_children).await;
    assert_eq!(
        reached, "UPDATE_COMPLETE",
        "case {case:?}: expected the update to complete, got {reached} with failure reasons \
         {reasons:?}"
    );

    let (_, described) = describe_stack(&router, stack_name).await;
    let project_id = output_value(&described, "ProjectId")
        .unwrap_or_else(|| panic!("case {case:?}: no ProjectId output in {described}"));
    let profile_id = output_value(&described, "ProfileId")
        .unwrap_or_else(|| panic!("case {case:?}: no ProfileId output in {described}"));
    // Each child's `Ref` is the domain and its own minted identifier joined; its `Id`
    // attribute is the bare identifier, which is what every call on the child takes.
    for (label, id, ref_output) in [
        ("project", &project_id, "ProjectRef"),
        ("environment profile", &profile_id, "ProfileRef"),
    ] {
        assert!(
            is_a_held_resource_id(id),
            "case {case:?}: expected a minted {label} identifier, got {id:?}"
        );
        assert_eq!(
            output_value(&described, ref_output).as_deref(),
            Some(format!("{domain}|{id}").as_str()),
            "case {case:?}: expected the {label}'s Ref to be the domain and its id joined, got \
             {described}"
        );
    }
    // The published values of the environment profile are the ones that service reported.
    assert_eq!(
        (
            output_value(&described, "ProfileProjectId").as_deref(),
            output_value(&described, "ProfileBlueprintId").as_deref(),
        ),
        (Some(project_id.as_str()), Some(blueprint.as_str())),
        "case {case:?}: expected the profile to publish the project and blueprint that service \
         reported, got {described}"
    );
    // The INSTANT the type publishes is the one that service recorded, in the form
    // CloudFormation publishes an instant in: ISO 8601 UTC with exactly three fractional
    // digits, whatever precision the owning service wrote its own answer at.
    let created_at = output_value(&described, "ProfileCreatedAt")
        .unwrap_or_else(|| panic!("case {case:?}: no ProfileCreatedAt output in {described}"));
    let fraction = created_at
        .strip_suffix('Z')
        .and_then(|body| body.split_once('.').map(|(_, fraction)| fraction.to_string()))
        .unwrap_or_default();
    assert!(
        fraction.len() == 3 && fraction.chars().all(|digit| digit.is_ascii_digit()),
        "case {case:?}: expected a millisecond-precision UTC instant, got {created_at:?}"
    );

    // Both children really exist in that service, under the identities the stack published.
    let (status, project) = datazone(
        &router,
        "GET",
        &format!("/v2/domains/{domain}/projects/{project_id}"),
        None,
    )
    .await;
    assert_eq!(
        (status, project.get("name").and_then(Value::as_str)),
        (200, Some("p1")),
        "case {case:?}: expected GetProject to resolve the templated project, got {status} with \
         {project}"
    );
    let (status, profile) = datazone(
        &router,
        "GET",
        &format!("/v2/domains/{domain}/environment-profiles/{profile_id}"),
        None,
    )
    .await;
    assert_eq!(
        (
            status,
            profile.get("name").and_then(Value::as_str),
            profile.get("projectId").and_then(Value::as_str),
            profile.get("environmentBlueprintId").and_then(Value::as_str),
            profile.get("awsAccountId").and_then(Value::as_str),
            profile.get("awsAccountRegion").and_then(Value::as_str),
        ),
        (
            200,
            Some("ep1"),
            Some(project_id.as_str()),
            Some(blueprint.as_str()),
            Some("000000000000"),
            Some(REGION),
        ),
        "case {case:?}: expected GetEnvironmentProfile to resolve the templated profile, got \
         {status} with {profile}"
    );
    // And it is the SAME instant that service recorded, re-rendered rather than invented: the
    // two spellings agree down to the second the owning service wrote.
    assert_eq!(
        profile
            .get("createdAt")
            .and_then(Value::as_str)
            .and_then(|reported| reported.strip_suffix('Z'))
            .map(|body| body.split_once('.').map_or(body, |(seconds, _)| seconds)),
        created_at
            .strip_suffix('Z')
            .map(|body| body.split_once('.').map_or(body, |(seconds, _)| seconds)),
        "case {case:?}: expected the published instant to be the one that service reported, got \
         {created_at:?} against {profile}"
    );

    // An update that drops only the two children takes only those away: neither is listed any
    // more, and the domain still reads back unchanged.
    let (reached, reasons) = updated(
        &router,
        case,
        stack_name,
        &domain_template(json!({
            "Name": "dz-children",
            "DomainExecutionRole": {"Fn::GetAtt": ["ExecRole", "Arn"]},
            "SingleSignOn": {"Type": "DISABLED"},
        })),
    )
    .await;
    assert_eq!(
        reached, "UPDATE_COMPLETE",
        "case {case:?}: expected the child-removal update to complete, got {reached} with \
         failure reasons {reasons:?}"
    );
    assert!(
        listed_ids(&router, &format!("/v2/domains/{domain}/projects")).await.is_empty(),
        "case {case:?}: expected the dropped project to be gone"
    );
    assert!(
        listed_ids(
            &router,
            &format!("/v2/domains/{domain}/environment-profiles")
        )
        .await
        .is_empty(),
        "case {case:?}: expected the dropped environment profile to be gone"
    );
    let (status, still_there) = get_domain(&router, &domain).await;
    assert_eq!(
        (status, still_there.get("name").and_then(Value::as_str)),
        (200, Some("dz-children")),
        "case {case:?}: expected the domain to be untouched, got {status} with {still_there}"
    );

    // And deleting the stack takes the domain away, so a domain-scoped read is refused the way
    // that service refuses one naming a domain it serves none of. The removal is owed to the
    // stack's own clock, so what is waited for is the CONDITION rather than a span of wall
    // clock, under a generous deadline.
    let (status, body) = call(&router, "DeleteStack", &[member("StackName", stack_name)]).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from DeleteStack, got {status} with {body}"
    );
    let deadline = std::time::Instant::now() + SETTLE_DEADLINE;
    loop {
        let (status, answered) = datazone(
            &router,
            "GET",
            &format!("/v2/domains/{domain}/environment-profiles/{profile_id}"),
            None,
        )
        .await;
        if status == 403 {
            assert_eq!(
                answered.get("message").and_then(Value::as_str),
                Some("User is not permitted to perform operation: GetEnvironmentProfile"),
                "case {case:?}: expected that service's own denial for a domain it serves none \
                 of, got {answered}"
            );
            return;
        }
        assert!(
            std::time::Instant::now() < deadline,
            "case {case:?}: expected the domain to be released with the stack, still got {status} \
             with {answered}"
        );
        tokio::time::sleep(SETTLE_POLL_INTERVAL).await;
    }
}

#[tokio::test]
async fn a_project_profile_is_served_by_a_v2_domain_and_refused_by_the_older_one() {
    let router = router();
    let case = "a project profile against each domain version";
    let stack_name = "datazone-project-profile";
    let domains = |extra: Value| -> String {
        let mut resources = json!({
            "ExecRole": exec_role(),
            "DomainV1": {
                "Type": DOMAIN,
                "Properties": {
                    "Name": "pp-v1",
                    "DomainExecutionRole": {"Fn::GetAtt": ["ExecRole", "Arn"]},
                    "SingleSignOn": {"Type": "DISABLED"},
                },
            },
            "DomainV2": {
                "Type": DOMAIN,
                "Properties": {
                    "Name": "pp-v2",
                    "DomainExecutionRole": {"Fn::GetAtt": ["ExecRole", "Arn"]},
                    "ServiceRole": {"Fn::GetAtt": ["ExecRole", "Arn"]},
                    "DomainVersion": "V2",
                    "SingleSignOn": {"Type": "DISABLED"},
                },
            },
        });
        if let (Some(resources), Some(extra)) = (resources.as_object_mut(), extra.as_object()) {
            for (logical_id, declaration) in extra {
                resources.insert(logical_id.clone(), declaration.clone());
            }
        }
        json!({
            "AWSTemplateFormatVersion": "2010-09-09",
            "Resources": resources,
            "Outputs": {
                "DomainV1Ref": {"Value": {"Ref": "DomainV1"}},
                "DomainV2Ref": {"Value": {"Ref": "DomainV2"}},
                "ProfileRef": {"Value": {"Ref": "Profile"}},
                "ProfileId": {"Value": {"Fn::GetAtt": ["Profile", "Id"]}},
            },
        })
        .to_string()
    };

    // The two domains alone first — the outputs that read the profile only exist once it is
    // declared, so this template carries just the pair.
    let described = deployed(
        &router,
        case,
        stack_name,
        &json!({
            "AWSTemplateFormatVersion": "2010-09-09",
            "Resources": {
                "ExecRole": exec_role(),
                "DomainV1": {
                    "Type": DOMAIN,
                    "Properties": {
                        "Name": "pp-v1",
                        "DomainExecutionRole": {"Fn::GetAtt": ["ExecRole", "Arn"]},
                        "SingleSignOn": {"Type": "DISABLED"},
                    },
                },
                "DomainV2": {
                    "Type": DOMAIN,
                    "Properties": {
                        "Name": "pp-v2",
                        "DomainExecutionRole": {"Fn::GetAtt": ["ExecRole", "Arn"]},
                        "ServiceRole": {"Fn::GetAtt": ["ExecRole", "Arn"]},
                        "DomainVersion": "V2",
                        "SingleSignOn": {"Type": "DISABLED"},
                    },
                },
            },
            "Outputs": {
                "DomainV1Ref": {"Value": {"Ref": "DomainV1"}},
                "DomainV2Ref": {"Value": {"Ref": "DomainV2"}},
            },
        })
        .to_string(),
    )
    .await;
    let v2_domain = output_value(&described, "DomainV2Ref")
        .unwrap_or_else(|| panic!("case {case:?}: no DomainV2Ref output in {described}"));

    // A project profile against the OLDER domain version is a call that service does not serve
    // at all: the resource FAILS with that service's own refusal, quoted in the resource's
    // reason under the registry handler's invalid-request class, and the stack rolls back.
    let (reached, reasons) = updated(
        &router,
        case,
        stack_name,
        &domains(json!({
            "Profile": {
                "Type": PROJECT_PROFILE,
                "Properties": {
                    "DomainIdentifier": {"Ref": "DomainV1"},
                    "Name": "pp-neg",
                },
            },
        })),
    )
    .await;
    assert_eq!(
        reached, "UPDATE_ROLLBACK_COMPLETE",
        "case {case:?}: expected the refused profile to roll the stack back, got {reached} with \
         reasons {reasons:?}"
    );
    let quoted = reasons
        .iter()
        .find(|reason| reason.contains(API_NOT_SUPPORTED))
        .unwrap_or_else(|| {
            panic!("case {case:?}: expected that service's own refusal in {reasons:?}")
        });
    for expected in [
        "Resource handler returned message:",
        API_NOT_SUPPORTED,
        "(Service: DataZone, Status Code: 400, Request ID:",
        HANDLER_ERROR_INVALID_REQUEST,
    ] {
        assert!(
            quoted.contains(expected),
            "case {case:?}: expected the reason to carry {expected:?}, got {quoted:?}"
        );
    }

    // The same profile against the domain created at the NEWER version is served: the stack
    // reaches UPDATE_COMPLETE, its `Ref` is the domain and the minted identifier joined, and
    // that service's own read and listing resolve it.
    let (reached, reasons) = updated(
        &router,
        case,
        stack_name,
        &domains(json!({
            "Profile": {
                "Type": PROJECT_PROFILE,
                "Properties": {
                    "DomainIdentifier": {"Ref": "DomainV2"},
                    "Name": "pp-pos",
                },
            },
        })),
    )
    .await;
    assert_eq!(
        reached, "UPDATE_COMPLETE",
        "case {case:?}: expected the profile in the newer domain version to deploy, got {reached} \
         with reasons {reasons:?}"
    );
    let (_, described) = describe_stack(&router, stack_name).await;
    let profile_id = output_value(&described, "ProfileId")
        .unwrap_or_else(|| panic!("case {case:?}: no ProfileId output in {described}"));
    assert!(
        is_a_held_resource_id(&profile_id),
        "case {case:?}: expected a minted ProjectProfileId, got {profile_id:?}"
    );
    assert_eq!(
        output_value(&described, "ProfileRef").as_deref(),
        Some(format!("{v2_domain}|{profile_id}").as_str()),
        "case {case:?}: expected the profile's Ref to be the domain and its id joined, got \
         {described}"
    );
    let (status, profile) = datazone(
        &router,
        "GET",
        &format!("/v2/domains/{v2_domain}/project-profiles/{profile_id}"),
        None,
    )
    .await;
    assert_eq!(
        (
            status,
            profile.get("name").and_then(Value::as_str),
            profile.get("domainId").and_then(Value::as_str),
        ),
        (200, Some("pp-pos"), Some(v2_domain.as_str())),
        "case {case:?}: expected GetProjectProfile to resolve the templated profile, got {status} \
         with {profile}"
    );
    assert_eq!(
        listed_ids(&router, &format!("/v2/domains/{v2_domain}/project-profiles")).await,
        vec![profile_id],
        "case {case:?}: expected the listing to report the profile the stack created"
    );
}
