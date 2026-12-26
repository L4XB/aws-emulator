// SPDX-License-Identifier: CC0-1.0

//! The AWS Global Infrastructure reference data AWS publishes as public parameters: the
//! `/aws/service/global-infrastructure` hierarchy every account can read in every Region.
//!
//! "You can call the Parameter Store `GetParametersByPath` API operation to view a list of
//! all active Regions" and "to find the long name of a Region, call `GetParameter` on
//! `/aws/service/global-infrastructure/regions/<region>/longName`" (AWS Systems Manager
//! User Guide, "Calling AWS Region, service, and endpoint public parameters") — so this
//! hierarchy is READABLE reference data rather than a namespace an account is kept out of:
//! Region discovery through it is a bootstrap step for a CLI or an installer, not an
//! authorization decision.
//!
//! Nothing here is the account's and nothing writes it: it is AWS's own catalogue, which
//! `PutParameter` cannot write into (the `/aws` prefix is reserved,
//! [`super::RESERVED_NAME_PREFIXES`]), so a read of one of these names reports what AWS
//! publishes under it and a later read reports the same value.
//!
//! The catalogue has two halves, and this endpoint holds both.
//!
//! Its REGION half is one parameter per Region whose value is the Region code, and, under
//! each, the Region's long name, the partition it belongs to and the domain its endpoints are
//! served from ([`REGION_PROPERTIES`]). None of those values is restated here: the long name
//! is read from the catalogue of published Region display data the service that owns Region
//! facts holds (`ComAmazonawsEc2Amazonec2State`'s `region_display`), so the two surfaces that
//! publish a Region's name cannot drift apart, and the partition and the domain FOLLOW from
//! the Region code, the way an ARN's partition does.
//!
//! Its SERVICE half ([`SERVICES_PATH`]) is one parameter per AWS service, whose value is the
//! service's own namespace — "to view a list of all AWS services" is the read that discovers
//! them, and what it discovers is the token each service is named by ([`PUBLISHED_SERVICES`]).
//! A level AWS publishes in that answers an EMPTY page is indistinguishable from a level that
//! holds nothing, so a client walking the tree to discover what AWS offers silently discovers
//! nothing; the names are therefore published here, the way the Region codes are.

use std::time::SystemTime;

use ::service_com_amazonaws_ec2_amazonec2::state as ec2;

/// The path AWS publishes its Global Infrastructure catalogue under, canonical (no leading
/// `/`), as the guide section above spells it.
pub const GLOBAL_INFRASTRUCTURE_PATH: &str = "aws/service/global-infrastructure";

/// The level of that catalogue the Regions are published at: "`GetParametersByPath` …
/// `--path /aws/service/global-infrastructure/regions`" (same section).
pub const REGIONS_PATH: &str = "aws/service/global-infrastructure/regions";

/// The level of that catalogue the SERVICES are published at, canonical: AWS publishes one
/// parameter per service under it, beside the Regions each of them is offered in ("to view a
/// list of all AWS services", same section).
///
/// Every name under it is one of [`PUBLISHED_SERVICES`], and its value is that service's own
/// namespace — the leaf and the value are the same token, which is what makes the level a
/// LISTING of the services rather than a hierarchy a client has to walk twice.
pub const SERVICES_PATH: &str = "aws/service/global-infrastructure/services";

/// The property name whose value is "the long name of a Region", e.g. `US East (N.
/// Virginia)` (same section).
pub const PROPERTY_LONG_NAME: &str = "longName";

/// The property name whose value is the partition a Region belongs to, as the partition
/// field of an ARN spells it ([`PARTITION_AWS`] and the two partitions of their own).
pub const PROPERTY_PARTITION: &str = "partition";

/// The property name whose value is the domain the Region's service endpoints are served
/// from (`amazonaws.com`, and `amazonaws.com.cn` in the China partition).
pub const PROPERTY_DOMAIN: &str = "domain";

/// The partition the commercial Regions belong to.
pub const PARTITION_AWS: &str = "aws";

/// The partition the China Regions belong to, whose Region codes are the ones that start
/// with [`CHINA_REGION_PREFIX`].
pub const PARTITION_CHINA: &str = "aws-cn";

/// The partition the AWS GovCloud (US) Regions belong to, whose Region codes are the ones
/// that start with [`GOV_CLOUD_REGION_PREFIX`].
pub const PARTITION_GOV_CLOUD: &str = "aws-us-gov";

/// The partition the AWS European Sovereign Cloud Regions belong to, whose Region codes are
/// the ones that start with [`EU_SOVEREIGN_REGION_PREFIX`].
pub const PARTITION_EU_SOVEREIGN: &str = "aws-eusc";

/// The Region-code prefix of the China partition.
pub const CHINA_REGION_PREFIX: &str = "cn-";

/// The Region-code prefix of the AWS GovCloud (US) partition.
pub const GOV_CLOUD_REGION_PREFIX: &str = "us-gov-";

/// The Region-code prefix of the AWS European Sovereign Cloud partition.
pub const EU_SOVEREIGN_REGION_PREFIX: &str = "eusc-";

/// The endpoint domain of the commercial and GovCloud partitions.
pub const DOMAIN_AWS: &str = "amazonaws.com";

/// The endpoint domain of the China partition.
pub const DOMAIN_CHINA: &str = "amazonaws.com.cn";

/// The endpoint domain of the AWS European Sovereign Cloud partition, which serves its
/// endpoints from a domain of its own the way the China partition does.
pub const DOMAIN_EU_SOVEREIGN: &str = "amazonaws.eu";

/// The properties published UNDER each Region, in the order this catalogue publishes them.
///
/// The names are the ones the guide section above names for a Region; the value of each is
/// derived from the Region itself ([`published_property`]), so no property is stated twice.
pub const REGION_PROPERTIES: &[&str] = &[PROPERTY_DOMAIN, PROPERTY_LONG_NAME, PROPERTY_PARTITION];

/// The Regions AWS publishes in its Global Infrastructure catalogue, in Region-code order:
/// the commercial Regions, and those of the China and AWS GovCloud (US) partitions, which
/// that catalogue publishes beside them.
///
/// The codes alone: everything published about a Region is derived from the code and from
/// the published display data of that Region ([`published_property`]), so this is a list of
/// which Regions are published and not a second copy of what is published about them. Every
/// code here is one that display catalogue holds, which the suite covering this catalogue
/// checks Region by Region.
pub const PUBLISHED_REGIONS: &[&str] = &[
    "af-south-1",
    "ap-east-1",
    "ap-east-2",
    "ap-northeast-1",
    "ap-northeast-2",
    "ap-northeast-3",
    "ap-south-1",
    "ap-south-2",
    "ap-southeast-1",
    "ap-southeast-2",
    "ap-southeast-3",
    "ap-southeast-4",
    "ap-southeast-5",
    "ap-southeast-6",
    "ap-southeast-7",
    "ca-central-1",
    "ca-west-1",
    "cn-north-1",
    "cn-northwest-1",
    "eu-central-1",
    "eu-central-2",
    "eu-north-1",
    "eu-south-1",
    "eu-south-2",
    "eu-west-1",
    "eu-west-2",
    "eu-west-3",
    "eusc-de-east-1",
    "il-central-1",
    "me-central-1",
    "me-south-1",
    "mx-central-1",
    "sa-east-1",
    "sa-west-1",
    "us-east-1",
    "us-east-2",
    "us-gov-east-1",
    "us-gov-west-1",
    "us-west-1",
    "us-west-2",
];

/// The AWS services the Global Infrastructure catalogue publishes, in namespace order: one
/// parameter is published per entry, under [`SERVICES_PATH`], whose value is the entry itself.
///
/// Source: the service half of the published catalogue ("to view a list of all AWS services",
/// AWS Systems Manager User Guide, "Calling AWS Region, service, and endpoint public
/// parameters"), whose leaf for a service is the service's own namespace — the token that
/// names it in an endpoint, in the `Service` field of an ARN and in the service principal it
/// signs with. The namespace is the published datum: it is not derived from a Region, an
/// account or anything a request carries, so a read of this level reports the same names at
/// every endpoint and in every run.
///
/// This is its OWN published set, not the one another service's catalogue publishes: the
/// action-prefix catalogue AWS Identity and Access Management publishes
/// (`service-com-amazonaws-iam-awsidentitymanagementv20100508`'s `reported_services`) and the
/// resource-type catalogue the tagging API publishes hold the services each of THOSE surfaces
/// reports, which is neither this set nor a subset of it — a service with no taggable resource
/// and no action prefix is still offered in a Region and still published here. So the sets are
/// not to be reconciled by hand; each is the datum its own publisher publishes.
pub const PUBLISHED_SERVICES: &[&str] = &[
    "accessanalyzer",
    "account",
    "acm",
    "acm-pca",
    "airflow",
    "amplify",
    "amplifybackend",
    "apigateway",
    "appconfig",
    "appflow",
    "application-autoscaling",
    "applicationinsights",
    "appmesh",
    "apprunner",
    "appstream2",
    "appsync",
    "aps",
    "athena",
    "auditmanager",
    "autoscaling",
    "autoscaling-plans",
    "backup",
    "batch",
    "bedrock",
    "billingconductor",
    "braket",
    "budgets",
    "cassandra",
    "ce",
    "chime",
    "cloud9",
    "clouddirectory",
    "cloudformation",
    "cloudfront",
    "cloudhsmv2",
    "cloudsearch",
    "cloudtrail",
    "cloudwatch",
    "codeartifact",
    "codebuild",
    "codecommit",
    "codedeploy",
    "codeguru-profiler",
    "codeguru-reviewer",
    "codepipeline",
    "codestar-connections",
    "cognito-identity",
    "cognito-idp",
    "comprehend",
    "comprehendmedical",
    "config",
    "connect",
    "controltower",
    "databrew",
    "dataexchange",
    "datapipeline",
    "datasync",
    "datazone",
    "dax",
    "detective",
    "devicefarm",
    "devops-guru",
    "directconnect",
    "discovery",
    "dlm",
    "dms",
    "docdb",
    "drs",
    "ds",
    "dynamodb",
    "ebs",
    "ec2",
    "ecr",
    "ecs",
    "eks",
    "elasticache",
    "elasticbeanstalk",
    "elasticfilesystem",
    "elasticloadbalancing",
    "elasticmapreduce",
    "elastictranscoder",
    "email",
    "emr-containers",
    "emr-serverless",
    "es",
    "events",
    "evidently",
    "finspace",
    "firehose",
    "fis",
    "fms",
    "forecast",
    "frauddetector",
    "fsx",
    "gamelift",
    "glacier",
    "globalaccelerator",
    "glue",
    "grafana",
    "greengrass",
    "groundstation",
    "guardduty",
    "health",
    "healthlake",
    "iam",
    "identitystore",
    "imagebuilder",
    "inspector",
    "inspector2",
    "iot",
    "iotanalytics",
    "iotevents",
    "iotsitewise",
    "iotthingsgraph",
    "iottwinmaker",
    "iotwireless",
    "ivs",
    "kafka",
    "kafkaconnect",
    "kendra",
    "kinesis",
    "kinesisanalytics",
    "kinesisvideo",
    "kms",
    "lakeformation",
    "lambda",
    "lex",
    "license-manager",
    "lightsail",
    "logs",
    "lookoutequipment",
    "lookoutmetrics",
    "lookoutvision",
    "m2",
    "machinelearning",
    "macie2",
    "managedblockchain",
    "mediaconnect",
    "mediaconvert",
    "medialive",
    "mediapackage",
    "mediastore",
    "mediatailor",
    "memorydb",
    "mgh",
    "mgn",
    "monitoring",
    "mq",
    "neptune",
    "network-firewall",
    "networkmanager",
    "oam",
    "omics",
    "opensearch",
    "opsworks",
    "opsworks-cm",
    "organizations",
    "outposts",
    "panorama",
    "personalize",
    "pi",
    "pinpoint",
    "polly",
    "pricing",
    "proton",
    "qldb",
    "quicksight",
    "ram",
    "rbin",
    "rds",
    "redshift",
    "redshift-serverless",
    "rekognition",
    "resiliencehub",
    "resource-explorer-2",
    "resource-groups",
    "robomaker",
    "route53",
    "route53domains",
    "route53resolver",
    "rum",
    "s3",
    "s3-control",
    "s3outposts",
    "sagemaker",
    "savingsplans",
    "scheduler",
    "schemas",
    "sdb",
    "secretsmanager",
    "securityhub",
    "serverlessrepo",
    "servicecatalog",
    "servicediscovery",
    "servicequotas",
    "ses",
    "shield",
    "signer",
    "simspaceweaver",
    "sms",
    "snowball",
    "sns",
    "sqs",
    "ssm",
    "ssm-contacts",
    "ssm-incidents",
    "sso",
    "states",
    "storagegateway",
    "sts",
    "support",
    "swf",
    "synthetics",
    "textract",
    "timestream",
    "transcribe",
    "transfer",
    "translate",
    "voiceid",
    "waf",
    "wafv2",
    "wellarchitected",
    "wisdom",
    "workdocs",
    "workmail",
    "workspaces",
    "workspaces-web",
    "xray",
];

/// The partition the Region `code` belongs to, from the code itself: an ARN's partition is
/// `aws-cn` for a China Region, `aws-us-gov` for an AWS GovCloud (US) one and `aws-eusc` for
/// a Region of the AWS European Sovereign Cloud, and `aws` everywhere else.
pub fn partition_of(code: &str) -> &'static str {
    if code.starts_with(CHINA_REGION_PREFIX) {
        PARTITION_CHINA
    } else if code.starts_with(GOV_CLOUD_REGION_PREFIX) {
        PARTITION_GOV_CLOUD
    } else if code.starts_with(EU_SOVEREIGN_REGION_PREFIX) {
        PARTITION_EU_SOVEREIGN
    } else {
        PARTITION_AWS
    }
}

/// The domain the service endpoints of the Region `code` are served from, which follows
/// from its partition: the China partition and the AWS European Sovereign Cloud each serve
/// their endpoints from a domain of their own, and every other partition from AWS's.
pub fn domain_of(code: &str) -> &'static str {
    match partition_of(code) {
        PARTITION_CHINA => DOMAIN_CHINA,
        PARTITION_EU_SOVEREIGN => DOMAIN_EU_SOVEREIGN,
        _ => DOMAIN_AWS,
    }
}

/// The value published for the property `property` of the Region `code`, or `None` when
/// the catalogue publishes no such property of it ([`REGION_PROPERTIES`]) — or, for the long
/// name, when the published display data holds none for that Region.
pub fn published_property(code: &str, property: &str) -> Option<String> {
    match property {
        // The one property that is a NAME rather than a consequence of the code: read from
        // the catalogue of published Region display data, so the long name this parameter
        // reports and the one a Region's own facts report are one value.
        PROPERTY_LONG_NAME => ec2::region_display(code).map(|display| display.long_name.to_string()),
        PROPERTY_PARTITION => Some(partition_of(code).to_string()),
        PROPERTY_DOMAIN => Some(domain_of(code).to_string()),
        _ => None,
    }
}

/// When the catalogue was last published, which is what a read reports as the parameter's
/// `LastModifiedDate`.
///
/// Reference data, not a resource: nothing at this endpoint holds the instant AWS last
/// published it, so the instant reported is the epoch rather than one that would move
/// between two reads of the same name.
pub const PUBLISHED_AT: SystemTime = SystemTime::UNIX_EPOCH;

/// Every name this catalogue publishes, with the value published under it: the Region
/// itself (whose value is the Region code) and each property of it
/// ([`REGION_PROPERTIES`]), then one name per published service (whose value is the
/// service's namespace, [`PUBLISHED_SERVICES`]) — each with the leading `/` a parameter name
/// is addressed by.
pub fn published_names() -> Vec<(String, String)> {
    let mut names = Vec::with_capacity(
        PUBLISHED_REGIONS.len() * (1 + REGION_PROPERTIES.len()) + PUBLISHED_SERVICES.len(),
    );
    for code in PUBLISHED_REGIONS {
        names.push((format!("/{REGIONS_PATH}/{code}"), (*code).to_string()));
        for property in REGION_PROPERTIES {
            let Some(value) = published_property(code, property) else {
                continue;
            };
            names.push((format!("/{REGIONS_PATH}/{code}/{property}"), value));
        }
    }
    for service in PUBLISHED_SERVICES {
        names.push((
            format!("/{SERVICES_PATH}/{service}"),
            (*service).to_string(),
        ));
    }
    names
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every Region of the catalogue publishes every property the catalogue says it does —
    /// which includes the long name, so a Region published here is one the display
    /// catalogue holds — and the Region's own parameter publishes its code.
    #[test]
    fn every_region_publishes_every_property() {
        let names = published_names();
        for code in PUBLISHED_REGIONS {
            let own = format!("/{REGIONS_PATH}/{code}");
            assert!(
                names
                    .iter()
                    .any(|(name, value)| name == &own && value == code),
                "case {code:?}: expected the Region's own parameter to publish its code, got {:?}",
                names.iter().find(|(name, _)| name == &own),
            );
            for property in REGION_PROPERTIES {
                let name = format!("/{REGIONS_PATH}/{code}/{property}");
                assert!(
                    names.iter().any(|(held, _)| *held == name),
                    "case {code:?}: expected {name} to be published, got none",
                );
            }
        }
    }

    /// A Region's partition and endpoint domain follow from its code, for each of the three
    /// partitions the catalogue publishes Regions of.
    #[test]
    fn the_partition_and_the_domain_follow_from_the_region_code() {
        let rows = [
            ("us-east-1", PARTITION_AWS, DOMAIN_AWS),
            ("eu-west-1", PARTITION_AWS, DOMAIN_AWS),
            ("cn-north-1", PARTITION_CHINA, DOMAIN_CHINA),
            ("cn-northwest-1", PARTITION_CHINA, DOMAIN_CHINA),
            ("us-gov-west-1", PARTITION_GOV_CLOUD, DOMAIN_AWS),
            ("us-gov-east-1", PARTITION_GOV_CLOUD, DOMAIN_AWS),
            ("eusc-de-east-1", PARTITION_EU_SOVEREIGN, DOMAIN_EU_SOVEREIGN),
            ("sa-west-1", PARTITION_AWS, DOMAIN_AWS),
        ];
        for (code, partition, domain) in rows {
            assert_eq!(
                partition_of(code),
                partition,
                "case {code:?}: expected the partition {partition}, got {:?}",
                partition_of(code),
            );
            assert_eq!(
                domain_of(code),
                domain,
                "case {code:?}: expected the domain {domain}, got {:?}",
                domain_of(code),
            );
        }
    }

    /// No name is published twice, since a parameter name addresses one parameter.
    #[test]
    fn no_name_is_published_twice() {
        let mut names: Vec<String> = published_names().into_iter().map(|(name, _)| name).collect();
        let held = names.len();
        names.sort();
        names.dedup();
        assert_eq!(
            names.len(),
            held,
            "expected every published name to be distinct, got {} of {held}",
            names.len(),
        );
    }

    /// Every service of the catalogue is published under the services level, and the value
    /// published under it is that service's own namespace — the leaf and the value being the
    /// same token.
    #[test]
    fn every_service_publishes_its_own_namespace() {
        let names = published_names();
        assert!(
            !PUBLISHED_SERVICES.is_empty(),
            "the catalogue publishes the services AWS offers, got none",
        );
        for service in PUBLISHED_SERVICES {
            let name = format!("/{SERVICES_PATH}/{service}");
            assert!(
                names
                    .iter()
                    .any(|(held, value)| *held == name && value == service),
                "case {service:?}: expected {name} to publish {service:?}, got {:?}",
                names.iter().find(|(held, _)| *held == name),
            );
        }
    }

    /// A service namespace is a token a parameter name can carry a level of: no entry of the
    /// catalogue is empty or carries a separator, so no published service name reads as a
    /// hierarchy of its own, no namespace is published twice, and the table is held in the
    /// namespace order the const's doc states — the order a hierarchy read walks it in.
    #[test]
    fn every_published_service_namespace_is_one_level_and_published_once() {
        let mut seen = std::collections::BTreeSet::new();
        for service in PUBLISHED_SERVICES {
            assert!(
                !service.is_empty() && !service.contains('/'),
                "case {service:?}: expected one level of the services hierarchy, got {service:?}",
            );
            assert!(
                seen.insert(*service),
                "case {service:?}: expected each service namespace once, got it twice",
            );
        }
        for pair in PUBLISHED_SERVICES.windows(2) {
            let [before, after] = pair else { continue };
            assert!(
                before < after,
                "case {before:?} before {after:?}: expected the catalogue in namespace order",
            );
        }
    }
}
