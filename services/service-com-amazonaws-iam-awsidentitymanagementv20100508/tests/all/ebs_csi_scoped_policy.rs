// SPDX-License-Identifier: CC0-1.0

use service_com_amazonaws_iam_awsidentitymanagementv20100508::state::aws_managed_policy;

#[test]
fn scoped_policy_is_published_at_root_and_keeps_cluster_conditions() {
    let name = "AmazonEBSCSIDriverEKSClusterScopedPolicy";
    let arn = format!("arn:aws:iam::aws:policy/{name}");
    let entry = aws_managed_policy(&arn).unwrap();
    assert!(entry.is_attachable);
    assert_eq!(entry.default_version_id, "v3");
    assert_eq!(entry.policy_id, "ANPAZKAPJZG4KUWAGAMWF");
    let doc = entry.document.unwrap();
    assert!(doc.contains("ebs.csi.aws.com/cluster-name"));
    assert!(doc.contains("aws:PrincipalTag/eks-cluster-name"));
    assert!(aws_managed_policy(&arn.replace("policy/", "policy/service-role/")).is_none());
    assert!(aws_managed_policy(&format!("{arn}Other")).is_none());
}
