// SPDX-License-Identifier: CC0-1.0

//! Replay the role attachment required by existing EKS cluster definitions.
//! Expected names come from the caller, independent of the catalog being tested.

use crate::role_permissions_boundary::create_role;
use crate::user_lifecycle::{call, element, elements, router};

#[tokio::test]
async fn eks_service_policy_resolves_and_attaches_to_the_intended_role() {
    let service = router();
    let role = "eks-cluster-role";
    let other = "unrelated-role";
    create_role(&service, role, "/").await;
    create_role(&service, other, "/").await;
    let names = [
        "AmazonEKSClusterPolicy",
        "AmazonEKSServicePolicy",
        "AmazonEKSVPCResourceController",
    ];
    let mut expected = Vec::new();
    for name in names {
        let arn = format!("arn:aws:iam::aws:policy/{name}");
        let (status, policy) = call(&service, "GetPolicy", &[("PolicyArn", &arn)]).await;
        assert_eq!(status, 200, "missing catalog entry for {name}");
        assert_eq!(element(&policy, "Arn"), arn);
        assert_eq!(element(&policy, "PolicyName"), name);
        assert_eq!(element(&policy, "IsAttachable"), "true");
        if name == "AmazonEKSServicePolicy" {
            assert_eq!(element(&policy, "DefaultVersionId"), "v7");
        }
        let (status, _) = call(
            &service,
            "AttachRolePolicy",
            &[("RoleName", role), ("PolicyArn", &arn)],
        )
        .await;
        assert_eq!(status, 200, "attachment failed for {name}");
        expected.push(arn);
    }
    expected.sort();
    for (target, wanted) in [(role, expected), (other, Vec::new())] {
        let (status, body) = call(
            &service,
            "ListAttachedRolePolicies",
            &[("RoleName", target)],
        )
        .await;
        assert_eq!(status, 200);
        let mut received = elements(&body, "PolicyArn");
        received.sort();
        assert_eq!(received, wanted);
    }
    let missing = "arn:aws:iam::aws:policy/NotAnEKSServicePolicy";
    let (status, _) = call(&service, "GetPolicy", &[("PolicyArn", missing)]).await;
    assert_eq!(status, 404);
}
