// SPDX-License-Identifier: CC0-1.0

//! Verify the published version and scoped lifecycle rules via IAM Query responses.

use crate::user_lifecycle::{call, document_element, element, router};
use serde_json::{json, Value};

const ARN: &str = "arn:aws:iam::aws:policy/service-role/EC2ImageBuilderLifecycleExecutionPolicy";

#[tokio::test]
async fn lifecycle_default_version_and_conditions() {
    let service = router();
    let (status, meta) = call(&service, "GetPolicy", &[("PolicyArn", ARN)]).await;
    assert_eq!(status, 200, "{meta}");
    assert_eq!(element(&meta, "Arn"), ARN);
    let version = element(&meta, "DefaultVersionId");
    assert_eq!(version, "v1");
    let (status, body) = call(
        &service,
        "GetPolicyVersion",
        &[("PolicyArn", ARN), ("VersionId", &version)],
    )
    .await;
    assert_eq!(status, 200, "{body}");
    let doc: Value =
        serde_json::from_str(&document_element(&body, "Document")).expect("policy document");
    let statements = doc["Statement"].as_array().expect("statements");
    assert_eq!(statements.len(), 5);
    assert!(statements.iter().all(|s| s["Effect"] == "Allow"));
    let statement = |sid: &str| {
        statements
            .iter()
            .find(|r| r["Sid"] == sid)
            .expect("statement")
    };
    let images = statement("Ec2ImagePermission");
    let snapshots = statement("EC2DeleteSnapshotPermission");
    assert_eq!(images["Resource"], "arn:aws:ec2:*::image/*");
    assert_eq!(snapshots["Resource"], "arn:aws:ec2:*::snapshot/*");
    assert_eq!(snapshots["Action"], "ec2:DeleteSnapshot");
    for action in [
        "ec2:EnableImage",
        "ec2:DisableImage",
        "ec2:EnableImageDeprecation",
        "ec2:DisableImageDeprecation",
        "ec2:DescribeImageAttribute",
        "ec2:DeregisterImage",
    ] {
        assert!(
            images["Action"]
                .as_array()
                .unwrap()
                .contains(&json!(action)),
            "{action}"
        );
    }
    for stmt in [images, snapshots] {
        assert_eq!(
            stmt["Condition"],
            json!({"StringEquals":{"aws:ResourceTag/CreatedBy":"EC2 Image Builder"}})
        );
    }
    let tagging = statement("EC2TagsPermission");
    assert_eq!(
        tagging["Condition"]["ForAllValues:StringEquals"]["aws:TagKeys"],
        "DeprecatedBy"
    );
    assert_eq!(
        tagging["Condition"]["StringEquals"]["aws:RequestTag/DeprecatedBy"],
        "EC2 Image Builder"
    );
    let ecr = statement("ECRImagePermission");
    assert_eq!(
        ecr["Condition"]["StringEquals"]["ecr:ResourceTag/LifecycleExecutionAccess"],
        "EC2 Image Builder"
    );
    let all: Vec<_> = statements.iter().filter(|s| s["Resource"] == "*").collect();
    assert_eq!(all.len(), 1);
    assert_eq!(
        all[0]["Action"],
        json!([
            "ec2:DescribeImages",
            "tag:GetResources",
            "imagebuilder:DeleteImage"
        ])
    );
}
