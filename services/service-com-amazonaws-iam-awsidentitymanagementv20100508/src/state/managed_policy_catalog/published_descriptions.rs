// SPDX-License-Identifier: CC0-1.0

//! The DESCRIPTION AWS publishes for a policy of its own catalog — the prose
//! `Policy$Description` carries for an `arn:aws:iam::aws:policy/` policy.
//!
//! Separated from the membership tables beside it (`published_policies` and
//! `published_service_role_policies`) because it is a different FACT about a
//! policy from its identity: a policy is in AWS's catalog whether or not this project
//! has read the sentence AWS describes it by, so the two grow independently and an
//! entry's description is looked up by the friendly name that identifies it
//! (`aws_managed_policy_named`: one policy per name in the namespace that owns it).
//!
//! SOURCE: the AWS Managed Policy Reference (the per-policy pages of the IAM User
//! Guide), which publishes each policy's description beside its document — the same
//! reference the membership tables take each policy's path and friendly name from. The
//! sentence is AWS's own text, quoted exactly, including its punctuation: `GetPolicy`
//! reports the description as AWS stores it, so a description written out differently
//! here would be as wrong as a changed id.
//!
//! A policy whose description this project has not read carries none, and a read of it
//! reports no `Description` member — the same absence the catalog answers with for a
//! policy whose document it does not carry (`AwsManagedPolicy::document`) —
//! rather than prose invented for it. Closing that gap is done by ADDING the policy's
//! published sentence here.


/// What AWS publishes as each catalog policy's description, keyed by the friendly name
/// that identifies the policy, ordered by that name.
///
/// SOURCE: the AWS Managed Policy Reference, as the module header states. Every name
/// here is a policy the catalog carries, which the unit test
/// [`tests::every_described_name_is_a_catalog_entry`] asserts over the whole table, so a
/// description can never describe a policy this emulator does not publish.
const PUBLISHED_DESCRIPTIONS: &[(&str, &str)] = &[
    (
        "AWSCloudFormationReadOnlyAccess",
        "Provides access to AWS CloudFormation via the AWS Management Console.",
    ),
    ("AWSDenyAll", "Deny all access."),
    (
        "AWSLambdaBasicExecutionRole",
        "Provides write permissions to CloudWatch Logs.",
    ),
    (
        "AWSLambdaDynamoDBExecutionRole",
        "Provides list and read access to DynamoDB streams and write permissions to CloudWatch logs.",
    ),
    (
        "AWSLambdaKinesisExecutionRole",
        "Provides list and read access to Kinesis streams and write permissions to CloudWatch logs.",
    ),
    (
        "AWSLambdaSQSQueueExecutionRole",
        "Provides receive message, delete message, and read attribute access to SQS queues, and write permissions to CloudWatch logs.",
    ),
    (
        "AWSLambdaVPCAccessExecutionRole",
        "Provides minimum permissions for a Lambda function to execute while accessing a resource within a VPC - create, describe, delete network interfaces and write permissions to CloudWatch Logs.",
    ),
    (
        "AWSXRayDaemonWriteAccess",
        "Allow the AWS X-Ray Daemon to relay raw trace segments data to the service's API and retrieve sampling data (rules, targets, etc.) to be used by the X-Ray SDK.",
    ),
    ("AWSXrayFullAccess", "AWS X-Ray full access managed policy"),
    (
        "AWSXrayReadOnlyAccess",
        "AWS X-Ray read only managed policy",
    ),
    (
        "AWSXrayWriteOnlyAccess",
        "AWS X-Ray write only managed policy",
    ),
    (
        "AdministratorAccess",
        "Provides full access to AWS services and resources.",
    ),
    (
        "AmazonAthenaFullAccess",
        "Provide full access to Amazon Athena and scoped access to the dependencies needed to \
         enable querying, writing results, and data management.",
    ),
    (
        "AmazonDynamoDBFullAccess",
        "Provides full access to Amazon DynamoDB via the AWS Management Console.",
    ),
    (
        "AmazonDynamoDBReadOnlyAccess",
        "Provides read only access to Amazon DynamoDB via the AWS Management Console.",
    ),
    (
        "AmazonEC2ContainerRegistryPowerUser",
        "Provides full access to Amazon EC2 Container Registry repositories, but does not allow repository deletion or policy changes.",
    ),
    (
        "AmazonEC2ContainerRegistryReadOnly",
        "Provides read-only access to Amazon EC2 Container Registry repositories.",
    ),
    (
        "AmazonEC2FullAccess",
        "Provides full access to Amazon EC2 via the AWS Management Console.",
    ),
    (
        "AmazonEC2ReadOnlyAccess",
        "Provides read only access to Amazon EC2 via the AWS Management Console.",
    ),
    (
        "AmazonECSTaskExecutionRolePolicy",
        "Provides access to other AWS service resources that are required to run Amazon ECS tasks",
    ),
    (
        "AmazonEKSClusterPolicy",
        "This policy provides Kubernetes the permissions it requires to manage resources on your \
         behalf. Kubernetes requires Ec2:CreateTags permissions to place identifying information \
         on EC2 resources including but not limited to Instances, Security Groups, and Elastic \
         Network Interfaces.",
    ),
    (
        "AmazonEKSWorkerNodePolicy",
        "This policy allows Amazon EKS worker nodes to connect to Amazon EKS Clusters.",
    ),
    (
        "AmazonEKS_CNI_Policy",
        "This policy provides the Amazon VPC CNI Plugin (amazon-vpc-cni-k8s) the permissions it \
         requires to modify the IP address configuration on your EKS worker nodes. This \
         permission set allows the CNI to list, describe, and modify Elastic Network Interfaces \
         on your behalf. More information on the AWS VPC CNI Plugin is available here: \
         https://github.com/aws/amazon-vpc-cni-k8s",
    ),
    (
        "AmazonRDSFullAccess",
        "Provides full access to Amazon RDS via the AWS Management Console.",
    ),
    (
        "AmazonRDSReadOnlyAccess",
        "Provides read only access to Amazon RDS via the AWS Management Console.",
    ),
    (
        "AmazonS3FullAccess",
        "Provides full access to all buckets via the AWS Management Console.",
    ),
    (
        "AmazonS3ReadOnlyAccess",
        "Provides read only access to all buckets via the AWS Management Console.",
    ),
    (
        "AmazonSNSFullAccess",
        "Provides full access to Amazon SNS via the AWS Management Console.",
    ),
    (
        "AmazonSNSReadOnlyAccess",
        "Provides read only access to Amazon SNS via the AWS Management Console.",
    ),
    (
        "AmazonSQSFullAccess",
        "Provides full access to Amazon SQS via the AWS Management Console.",
    ),
    (
        "AmazonSQSReadOnlyAccess",
        "Provides read only access to Amazon SQS via the AWS Management Console.",
    ),
    (
        "AmazonSSMManagedInstanceCore",
        "The policy for Amazon EC2 Role to enable AWS Systems Manager service core functionality.",
    ),
    (
        "AmazonSageMakerFullAccess",
        "Provides full access to Amazon SageMaker via the AWS Management Console and SDK. Also \
         provides select access to related services (e.g., S3, ECR, CloudWatch Logs).",
    ),
    (
        "CloudWatchAgentServerPolicy",
        "Permissions required to use AmazonCloudWatchAgent on servers",
    ),
    (
        "CloudWatchLambdaInsightsExecutionRolePolicy",
        "Policy required for the Lambda Insights Extension",
    ),
    (
        "CloudWatchLogsFullAccess",
        "Provides full access to CloudWatch Logs",
    ),
    (
        "CloudWatchLogsReadOnlyAccess",
        "Provides read only access to CloudWatch Logs",
    ),
    (
        "IAMFullAccess",
        "Provides full access to IAM via the AWS Management Console.",
    ),
    (
        "IAMReadOnlyAccess",
        "Provides read only access to IAM via the AWS Management Console.",
    ),
    (
        "PowerUserAccess",
        "Provides full access to AWS services and resources, but does not allow management of Users and groups.",
    ),
    (
        "ReadOnlyAccess",
        "Provides read-only access to AWS services and resources.",
    ),
];

/// The description AWS publishes for the catalog policy whose friendly name is
/// `policy_name`, or `None` for a policy whose description this project has not read.
///
/// Matched without regard to ASCII case, the folding every IAM name is keyed under
/// (`name_key`), so a request spelling a policy's name in another case reads the same
/// policy's description — the same identity test the catalog resolves a `PolicyArn`
/// through (`aws_managed_policy`).
pub fn published_description(policy_name: &str) -> Option<&'static str> {
    PUBLISHED_DESCRIPTIONS
        .iter()
        .find(|(name, _)| name.eq_ignore_ascii_case(policy_name))
        .map(|(_, description)| *description)
}

/// Every name this table describes, for a reader that has to check the descriptions
/// against the catalog's membership (the suite named on [`PUBLISHED_DESCRIPTIONS`]).
pub fn described_policy_names() -> impl Iterator<Item = &'static str> {
    PUBLISHED_DESCRIPTIONS.iter().map(|(name, _)| *name)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::aws_managed_policy_named;

    /// RULE: a catalog policy's description is the sentence AWS publishes for it, found
    /// by the friendly name that identifies the policy whatever case it is spelled in,
    /// and absent for a policy whose description this project has not read.
    #[test]
    fn a_description_is_found_by_the_name_that_identifies_the_policy() {
        // The rows differ along what the rule generalises over: the case the name is
        // spelled in, the path the policy is published under, the length of the
        // description, and a name the table does not describe.
        let rows: [(&str, &str, Option<&str>); 6] = [
            (
                "the name as AWS spells it",
                "AdministratorAccess",
                Some("Provides full access to AWS services and resources."),
            ),
            (
                "the same name in another case",
                "administratoraccess",
                Some("Provides full access to AWS services and resources."),
            ),
            (
                "a policy AWS files under its service-role path",
                "AWSLambdaBasicExecutionRole",
                Some("Provides write permissions to CloudWatch Logs."),
            ),
            (
                "a description AWS writes without a closing period",
                "AWSXrayWriteOnlyAccess",
                Some("AWS X-Ray write only managed policy"),
            ),
            (
                "a catalog policy whose description this project has not read",
                "AmazonAPIGatewayAdministrator",
                None,
            ),
            ("a name no policy carries", "NotAPublishedPolicy", None),
        ];

        for (case, policy_name, expected) in rows {
            let actual = published_description(policy_name);
            assert_eq!(
                actual, expected,
                "case {case:?}: expected the description {expected:?} for {policy_name:?}, got \
                 {actual:?}"
            );
        }
    }

    /// RULE: a description describes a policy AWS publishes, so every described name is
    /// one the catalog carries — asserted over the whole table, not a row of it.
    #[test]
    fn every_described_name_is_a_catalog_entry() {
        for policy_name in described_policy_names() {
            assert!(
                aws_managed_policy_named(policy_name).is_some(),
                "case {policy_name:?}: a description must describe a policy the catalog \
                 carries, and no entry is published under this name"
            );
        }
    }
}
