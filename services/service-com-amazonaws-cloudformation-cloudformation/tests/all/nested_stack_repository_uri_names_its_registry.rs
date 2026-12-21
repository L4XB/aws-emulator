// SPDX-License-Identifier: CC0-1.0

//! The ADDRESS Amazon ECR reports for a repository a STACK provisioned, read the way a
//! container client reads it.
//!
//! The rule under test: **a reported `Repository` publishes `repositoryUri` as the authority
//! of the registry holding it, one `/`, and exactly that repository's own
//! `repositoryName` — and the first four DNS labels of that authority are the registry's own:
//! the registry id the same body reports in `registryId`, the fixed labels `dkr` and `ecr`,
//! and the Region of the call, followed by at least one further non-empty label.** The member
//! is "The URI for the repository. You can use this URI for container image `push` and `pull`
//! operations"
//! (`smithy_query(query="doc",shape="Repository",member="repositoryUri",model_path="services/service-com-amazonaws-ecr-amazonec2containerregistry-v20150921/smithy-model/com-amazonaws-ecr-amazonec2containerregistry-v20150921.json")`),
//! so a consumer splits it on the first `/`, DIALS what precedes it and reads the account and
//! the Region back out of its labels — which is how a task definition's `image`, a build's push
//! target or a policy condition is derived from the value. The suffix the labels stand over is
//! the zone the address this emulator answers that registry at is announced in, so the value is
//! an address a client of this process reaches as well as the registry's own name.
//!
//! The rows differ along what the rule generalises over: WHO created the repository (a client
//! calling `CreateRepository` itself, the parent stack's own resource, a child stack's
//! resource, and a grandchild's two levels down), whether the name is the one the template
//! DECLARED or one CloudFormation generated, and the shape of that name (one segment, and a
//! namespaced name carrying a `/` of its own).
//!
//! Everything goes over the wire each service speaks — awsQuery for CloudFormation, awsJson1.1
//! for Amazon ECR — through the one router `harness.rs` builds.

use serde_json::{json, Value};

use crate::harness::{create_stack, router_with_engine, settled_stack, xml_text, REGION};
use crate::nested_stacks::{staged_url, STACK_RESOURCE_TYPE};
use crate::provisioned_ecr_repository::{ecr, repository};
use crate::stack_outputs::{output_for, wire_outputs, WireOutput};
use crate::template_by_reference::{create_staging_bucket, stage};
use service_com_amazonaws_cloudformation_cloudformation::state::status;

/// The staged templates of the estate one deployment brings up: the child the parent declares,
/// and the grandchild that child declares in turn.
const CHILD_KEY: &str = "repository-uri-child.json";
const GRANDCHILD_KEY: &str = "repository-uri-grandchild.json";

/// The repository a client creates through Amazon ECR itself, beside the estate's — the row
/// that says the rule is the REGISTRY's, not one provisioning path's.
const CLIENT_CREATED: &str = "client-created-images";

/// The grandchild template: a repository the template does not NAME, so the name is the one
/// CloudFormation generated for it, two levels below the parent.
fn grandchild_template() -> String {
    json!({
        "Resources": {
            "Generated": {"Type": "AWS::ECR::Repository"}
        },
        "Outputs": {
            "GeneratedName": {"Value": {"Ref": "Generated"}},
            "GeneratedUri": {"Value": {"Fn::GetAtt": ["Generated", "RepositoryUri"]}}
        }
    })
    .to_string()
}

/// The child template: the service repository of the platform, a namespaced repository shared
/// across it, and the grandchild stack whose outputs it republishes.
fn child_template() -> String {
    json!({
        "Resources": {
            "Service": {
                "Type": "AWS::ECR::Repository",
                "Properties": {
                    "RepositoryName": "xsvc-repo",
                    "ImageScanningConfiguration": {"ScanOnPush": true}
                }
            },
            "Shared": {
                "Type": "AWS::ECR::Repository",
                "Properties": {"RepositoryName": "platform/shared"}
            },
            "Deeper": {
                "Type": STACK_RESOURCE_TYPE,
                "Properties": {"TemplateURL": staged_url(GRANDCHILD_KEY)}
            }
        },
        "Outputs": {
            "ServiceName": {"Value": {"Ref": "Service"}},
            "ServiceUri": {"Value": {"Fn::GetAtt": ["Service", "RepositoryUri"]}},
            "SharedName": {"Value": {"Ref": "Shared"}},
            "SharedUri": {"Value": {"Fn::GetAtt": ["Shared", "RepositoryUri"]}},
            "GeneratedName": {"Value": {"Fn::GetAtt": ["Deeper", "Outputs.GeneratedName"]}},
            "GeneratedUri": {"Value": {"Fn::GetAtt": ["Deeper", "Outputs.GeneratedUri"]}}
        }
    })
    .to_string()
}

/// The parent template: a repository of its own beside the child stack, and every address the
/// estate published republished as an output of its own.
fn parent_template() -> String {
    json!({
        "Resources": {
            "Platform": {
                "Type": STACK_RESOURCE_TYPE,
                "Properties": {"TemplateURL": staged_url(CHILD_KEY)}
            },
            "Own": {
                "Type": "AWS::ECR::Repository",
                "Properties": {"RepositoryName": "platform-parent-images"}
            }
        },
        "Outputs": {
            "OwnName": {"Value": {"Ref": "Own"}},
            "OwnUri": {"Value": {"Fn::GetAtt": ["Own", "RepositoryUri"]}},
            "ServiceName": {"Value": {"Fn::GetAtt": ["Platform", "Outputs.ServiceName"]}},
            "ServiceUri": {"Value": {"Fn::GetAtt": ["Platform", "Outputs.ServiceUri"]}},
            "SharedName": {"Value": {"Fn::GetAtt": ["Platform", "Outputs.SharedName"]}},
            "SharedUri": {"Value": {"Fn::GetAtt": ["Platform", "Outputs.SharedUri"]}},
            "GeneratedName": {"Value": {"Fn::GetAtt": ["Platform", "Outputs.GeneratedName"]}},
            "GeneratedUri": {"Value": {"Fn::GetAtt": ["Platform", "Outputs.GeneratedUri"]}}
        }
    })
    .to_string()
}

/// One repository of the estate: the output keys the platform publishes its name and its
/// address under.
struct Row {
    case: &'static str,
    name_key: &'static str,
    uri_key: &'static str,
}

fn stack_rows() -> Vec<Row> {
    vec![
        Row {
            case: "a repository the PARENT stack declares, named by its template",
            name_key: "OwnName",
            uri_key: "OwnUri",
        },
        Row {
            case: "a repository a CHILD stack declares, named by its template",
            name_key: "ServiceName",
            uri_key: "ServiceUri",
        },
        Row {
            case: "a NAMESPACED repository a child stack declares, whose name carries a `/`",
            name_key: "SharedName",
            uri_key: "SharedUri",
        },
        Row {
            case: "a repository two levels down, whose name CloudFormation generated",
            name_key: "GeneratedName",
            uri_key: "GeneratedUri",
        },
    ]
}

/// The `OutputValue` the platform published under `key`, or a panic naming the case.
fn published(case: &str, outputs: &[WireOutput], key: &str) -> String {
    output_for(outputs, key)
        .and_then(|output| output.value.clone())
        .filter(|value| !value.is_empty())
        .unwrap_or_else(|| {
            panic!("case {case:?}: expected the platform to publish {key:?}, got {outputs:?}")
        })
}

/// The AUTHORITY of a reported `repositoryUri`, asserted to be the registry's own — read off
/// the response the way a container client reads the value: split on the first `/`, the labels
/// of what precedes it walked for the registry they name, and the path taken as the repository
/// asked for.
///
/// The registry id is the one the SAME body reports, so the two members cannot disagree, and
/// the labels past the Region are only required to carry a name: the zone they stand over is
/// the one the address this emulator answers that registry at is announced in, which keeps its
/// serving port. (`ecs_task_definition_image_round_trip.rs` reads the authority of a declared
/// container IMAGE, which a template writes in the host form AWS publishes, so it holds that
/// value to a portless host; the two readings answer different questions and are deliberately
/// not one helper.)
fn assert_published_registry_authority(case: &str, held: &Value) -> String {
    let uri = held["repositoryUri"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: expected a repositoryUri, got {held}"));
    let name = held["repositoryName"].as_str().unwrap_or_default();
    // The registry the body itself names, which the authority has to agree with.
    let registry_id = held["registryId"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: expected a registryId beside the URI, got {held}"));
    assert!(
        registry_id.len() == 12 && registry_id.chars().all(|digit| digit.is_ascii_digit()),
        "case {case:?}: expected the owning account's 12-digit registry id, got {registry_id:?}"
    );
    assert!(
        !uri.contains("://"),
        "case {case:?}: a repository URI is an authority and a path, not a URL, got {uri:?}"
    );
    let (authority, path) = uri.split_once('/').unwrap_or_else(|| {
        panic!("case {case:?}: expected <authority>/<repositoryName>, got {uri:?}")
    });
    assert_eq!(
        path, name,
        "case {case:?}: expected exactly the repository's own name after the authority, got \
         {uri:?}"
    );
    let labels: Vec<&str> = authority.split('.').collect();
    assert!(
        labels.len() > 4,
        "case {case:?}: expected the registry id, `dkr`, `ecr`, the Region and the zone that \
         registry is served in in {authority:?}"
    );
    assert_eq!(
        (labels[0], labels[1], labels[2], labels[3]),
        (registry_id, "dkr", "ecr", REGION),
        "case {case:?}: expected the registry's own labels, \
         <registryId>.dkr.ecr.<region>.<suffix>, in {authority:?}"
    );
    assert!(
        labels[4..].iter().all(|label| !label.is_empty()),
        "case {case:?}: expected every label past the Region to carry a name, got {authority:?}"
    );
    authority.to_string()
}

/// RULE: every repository Amazon ECR reports publishes its `repositoryUri` at the authority of
/// the registry holding it — the registry id the body reports, `dkr`, `ecr` and the Region of
/// the call, over the zone that registry is served in — followed by exactly the repository's
/// own name, whoever created it: a client, a stack, or a stack a stack created.
#[tokio::test]
async fn every_reported_repository_uri_names_the_registry_holding_it() {
    let (router, _engine) = router_with_engine();
    create_staging_bucket(&router).await;
    stage(&router, GRANDCHILD_KEY, &grandchild_template()).await;
    stage(&router, CHILD_KEY, &child_template()).await;

    let parent = "repository-uri-parent";
    let (code, body) = create_stack(&router, parent, &parent_template(), &[]).await;
    assert_eq!(code, 200, "the parent must be created, got {code} {body}");
    let settled = settled_stack("the nested-stack platform", &router, REGION, parent).await;
    assert_eq!(
        xml_text(&settled, "StackStatus").as_deref(),
        Some(status::CREATE_COMPLETE),
        "expected the nested-stack platform to come up, got {settled}"
    );
    let outputs = wire_outputs(&settled);

    // The row no stack created: a client's own `CreateRepository`, against the same registry.
    let client_case = "a repository a client created through Amazon ECR itself";
    let (code, created) = ecr(
        &router,
        "CreateRepository",
        &json!({"repositoryName": CLIENT_CREATED}),
    )
    .await;
    assert_eq!(
        code, 200,
        "case {client_case:?}: CreateRepository must answer, got {code} {created}"
    );
    let mut cases: Vec<(&str, String, String)> = vec![(
        client_case,
        CLIENT_CREATED.to_string(),
        created["repository"]["repositoryUri"]
            .as_str()
            .unwrap_or_else(|| {
                panic!("case {client_case:?}: the create reports a repositoryUri, got {created}")
            })
            .to_string(),
    )];
    for row in stack_rows() {
        cases.push((
            row.case,
            published(row.case, &outputs, row.name_key),
            published(row.case, &outputs, row.uri_key),
        ));
    }

    let mut authorities: Vec<(&str, String)> = Vec::new();
    for (case, name, handed) in &cases {
        let held = repository(&router, name)
            .await
            .unwrap_or_else(|| panic!("case {case:?}: expected Amazon ECR to hold {name:?}"));
        assert_eq!(
            held["repositoryName"],
            json!(name),
            "case {case:?}: expected the repository to be keyed by {name:?}, got {held}"
        );
        // What the creator was handed is what a later reader is reported.
        assert_eq!(
            held["repositoryUri"].as_str().unwrap_or_default(),
            handed,
            "case {case:?}: expected the address the create published, got {held}"
        );
        authorities.push((case, assert_published_registry_authority(case, &held)));
    }

    // One registry, one address: every repository of this account's registry in this Region is
    // published under the same authority, whichever caller created it.
    for (case, authority) in &authorities[1..] {
        assert_eq!(
            authority, &authorities[0].1,
            "case {case:?}: expected the one authority this registry is published at, got \
             {authority:?} against {:?}",
            authorities[0].1
        );
    }
}
