// SPDX-License-Identifier: CC0-1.0

//! MSK data-plane operations use the kafka-cluster action prefix but Kafka ARNs.
//! https://docs.aws.amazon.com/msk/latest/developerguide/kafka-actions.html

use crate::policy_simulation::{principal, simulate, ALLOWED, EXPLICIT_DENY, IMPLICIT_DENY};
use crate::user_lifecycle::{element, router};

const ACTIONS: &[(&str, &[&str])] = &[
    (
        "cluster/records/01",
        &[
            "AlterCluster",
            "AlterClusterDynamicConfiguration",
            "Connect",
            "DescribeCluster",
            "DescribeClusterDynamicConfiguration",
            "WriteDataIdempotently",
        ],
    ),
    (
        "group/records/01/readers",
        &[
            "AlterGroup",
            "AlterGroupDynamicConfiguration",
            "DeleteGroup",
            "DescribeGroup",
            "DescribeGroupDynamicConfiguration",
        ],
    ),
    (
        "topic/records/01/payments",
        &[
            "AlterTopic",
            "AlterTopicDynamicConfiguration",
            "CreateTopic",
            "DeleteTopic",
            "DescribeTopic",
            "DescribeTopicDynamicConfiguration",
            "ReadData",
            "WriteData",
        ],
    ),
    (
        "transactional-id/records/01/tx",
        &["AlterTransactionalId", "DescribeTransactionalId"],
    ),
];

#[tokio::test]
async fn msk_data_actions_match_kafka_resources_only_in_the_granted_scope() {
    let router = router();
    let policy = r#"{"Version":"2012-10-17","Statement":[
        {"Effect":"Allow","Action":"kafka-cluster:*","Resource":"arn:aws:kafka:us-east-1:123456789012:*"},
        {"Effect":"Deny","Action":"kafka-cluster:ReadData","Resource":"arn:aws:kafka:us-east-1:123456789012:topic/records/01/hold"}
    ]}"#;
    let arn = principal(&router, "MSK", "reader", &[("workload", policy)]).await;
    for &(path, operations) in ACTIONS {
        let resource = format!("arn:aws:kafka:us-east-1:123456789012:{path}");
        let other = resource.replace("us-east-1", "us-west-2");
        for operation in operations {
            let action = format!("kafka-cluster:{operation}");
            for (name, expected) in [(&resource, ALLOWED), (&other, IMPLICIT_DENY)] {
                let (status, body) = simulate(&router, &arn, &[&action], &[name], &[]).await;
                assert_eq!(status, 200, "{body}");
                assert_eq!(
                    element(&body, "EvalDecision"),
                    expected,
                    "{action} on {name}"
                );
                assert_eq!(
                    element(&body, "EvalResourceDecision"),
                    expected,
                    "{action} on {name}"
                );
            }
        }
    }

    let resource = "arn:aws:kafka:us-east-1:123456789012:topic/records/01/hold";
    for (action, expected) in [
        ("KAFKA-CLUSTER:readDATA", EXPLICIT_DENY),
        ("kafka-cluster:DescribeTopic", ALLOWED),
        ("kafka-cluster:UnlistedOperation", IMPLICIT_DENY),
        ("kafka:DescribeCluster", IMPLICIT_DENY),
    ] {
        let (status, body) = simulate(&router, &arn, &[action], &[resource], &[]).await;
        assert_eq!(status, 200, "{body}");
        assert_eq!(element(&body, "EvalDecision"), expected, "{action}");
    }
}
