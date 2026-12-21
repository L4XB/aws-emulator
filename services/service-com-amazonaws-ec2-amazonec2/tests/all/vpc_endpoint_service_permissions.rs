// SPDX-License-Identifier: CC0-1.0

//! EC2 Query coverage for service-scoped grants and their embedded consumer projection.
use super::ec2_query::{self, element, elements, error_code};
use super::wire::{param, Param};
use service_com_amazonaws_ec2_amazonec2::state::{self, endpoint_grants::PrivateLinkConsumer};
use smithy_server_runtime::MultiServiceRouter;

const MODIFY: &str = "ModifyVpcEndpointServicePermissions";
const READ: &str = "DescribeVpcEndpointServicePermissions";
const ROOT: &str = "arn:aws:iam::111111111111:root";
const ROLE: &str = "arn:aws:iam::111111111111:role/Analyst";

async fn call(r: &MultiServiceRouter, action: &str, params: &[Param]) -> (u16, String) {
    ec2_query::call(r, "us-east-1", action, params).await
}

async fn ok(r: &MultiServiceRouter, action: &str, params: &[Param]) -> String {
    let (status, xml) = call(r, action, params).await;
    assert_eq!(status, 200, "{action}: {xml}");
    xml
}

async fn service(r: &MultiServiceRouter, name: &str) -> String {
    let arn = engine::emulator_arn(
        "elasticloadbalancing",
        "us-east-1",
        &format!("loadbalancer/net/{name}/0123456789abcdef"),
    );
    let xml = ok(
        r,
        "CreateVpcEndpointServiceConfiguration",
        &[
            param("NetworkLoadBalancerArn.1", &arn),
            param("AcceptanceRequired", "true"),
        ],
    )
    .await;
    element(&xml, "serviceId").unwrap()
}

#[tokio::test]
async fn role_and_account_grants_are_distinct_and_service_scoped() {
    let (r, engine) = ec2_query::emulator();
    let first = service(&r, "first").await;
    let second = service(&r, "second").await;
    let sid = param("ServiceId", &first);
    let list = |id: &str| vec![param("ServiceId", id)];
    let added = ok(
        &r,
        MODIFY,
        &[sid.clone(), param("AddAllowedPrincipals.1", ROLE)],
    )
    .await;
    let id = element(&added, "servicePermissionId").unwrap();
    assert_eq!(element(&added, "principalType").unwrap(), "Role");
    assert_eq!(element(&added, "serviceId").unwrap(), first);
    let store = state::service_state(&*engine).unwrap();
    let allowed = |s: &str, p: &str| {
        PrivateLinkConsumer::from_arn(p)
            .unwrap()
            .allowed(&store.lock(), s)
    };
    assert!(allowed(&first, ROLE));
    assert!(!allowed(&first, ROOT));
    assert!(!allowed(&second, ROLE));
    ok(
        &r,
        MODIFY,
        &[sid.clone(), param("AddAllowedPrincipals.1", ROLE)],
    )
    .await;
    let read = ok(&r, READ, &list(&first)).await;
    assert_eq!(elements(&read, "servicePermissionId"), vec![id]);
    assert!(elements(&ok(&r, READ, &list(&second)).await, "principal").is_empty());
    ok(
        &r,
        MODIFY,
        &[
            sid.clone(),
            param("RemoveAllowedPrincipals.1", ROLE),
            param("AddAllowedPrincipals.1", ROOT),
        ],
    )
    .await;
    assert!(allowed(&first, ROOT) && allowed(&first, ROLE));
    assert!(!allowed(&first, "arn:aws:iam::222222222222:root"));
    let read = ok(&r, READ, &list(&first)).await;
    assert_eq!(elements(&read, "principal"), vec![ROOT]);
    assert_eq!(element(&read, "permissionType").unwrap(), "vpc-endpoint");
    assert_eq!(element(&read, "principalType").unwrap(), "Account");
    ok(
        &r,
        "DeleteVpcEndpointServiceConfigurations",
        &[param("ServiceId.1", &first)],
    )
    .await;
    assert!(!allowed(&first, ROLE));
    assert_ne!(call(&r, READ, &list(&first)).await.0, 200);
}

#[tokio::test]
async fn failed_batches_and_dry_run_leave_the_registry_unchanged() {
    let (r, _engine) = ec2_query::emulator();
    let service = service(&r, "dryrun").await;
    let sid = param("ServiceId", &service);
    let add = param("AddAllowedPrincipals.1", ROOT);
    let (status, body) = call(
        &r,
        MODIFY,
        &[sid.clone(), add.clone(), param("DryRun", "true")],
    )
    .await;
    assert_ne!(status, 200);
    assert_eq!(error_code(&body), "DryRunOperation");
    for extra in [
        param("RemoveAllowedPrincipals.1", ROOT),
        param(
            "AddAllowedPrincipals.2",
            "arn:aws:iam::111111111111:role/path/Invalid",
        ),
        param("AddAllowedPrincipals.2", "*invalid"),
    ] {
        assert_ne!(
            call(&r, MODIFY, &[sid.clone(), add.clone(), extra]).await.0,
            200
        );
    }
    assert!(elements(&ok(&r, READ, &[sid]).await, "principal").is_empty());
}

#[tokio::test]
async fn filters_and_scoped_pagination_preserve_distinct_grants() {
    let (r, _engine) = ec2_query::emulator();
    let sid = param("ServiceId", &service(&r, "paged").await);
    let mut add = vec![sid.clone()];
    for i in 1..=7 {
        add.push(param(
            &format!("AddAllowedPrincipals.{i}"),
            &format!("arn:aws:iam::111111111111:user/User{i}"),
        ));
    }
    add.push(param("AddAllowedPrincipals.8", ROOT));
    ok(&r, MODIFY, &add).await;
    let page = vec![
        sid.clone(),
        param("Filter.1.Name", "principal-type"),
        param("Filter.1.Value.1", "User"),
        param("MaxResults", "5"),
    ];
    let first = ok(&r, READ, &page).await;
    let token = param("NextToken", &element(&first, "nextToken").unwrap());
    assert_ne!(call(&r, READ, &[sid.clone(), token.clone()]).await.0, 200);
    let mut next = page;
    next.push(token);
    let second = ok(&r, READ, &next).await;
    let mut names = elements(&first, "principal");
    assert_eq!(names.len(), 5);
    names.extend(elements(&second, "principal"));
    names.sort();
    names.dedup();
    assert_eq!(names.len(), 7);
    assert!(!names.contains(&ROOT.to_owned()));
    assert!(element(&second, "nextToken").is_none());
    assert_ne!(
        call(&r, READ, &[sid.clone(), param("MaxResults", "4")])
            .await
            .0,
        200
    );
    let result = ok(
        &r,
        READ,
        &[
            sid,
            param("Filter.1.Name", "principal"),
            param("Filter.1.Value.1", ROOT),
        ],
    )
    .await;
    assert_eq!(elements(&result, "principal"), vec![ROOT]);
}
