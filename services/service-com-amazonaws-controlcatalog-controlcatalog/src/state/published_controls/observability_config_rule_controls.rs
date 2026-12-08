// SPDX-License-Identifier: CC0-1.0

//! The controls the catalog publishes over the AWS Config managed rules that govern what
//! an account can SEE: the records a service delivers for review, the monitoring that
//! reports how a resource behaves, the threat detection that reads those records, and the
//! inventory that says what is deployed at all.
//!
//! One concern, one file: these rows are the observability half of the catalog's AWS
//! Config surface, in the same [`super::ControlSeed`] form as every other table of rows
//! and read through the same [`super::published_controls`] iterator, so the published
//! table grows by concern rather than by growing one file without bound. Nothing here is
//! a special case — the handler and the seeder treat these rows exactly like the rows
//! beside them.
//!
//! Where the values come from, as the parent module's header states for every row:
//!
//! * `implementation_identifier` is the AWS Config managed rule identifier that
//!   implements the control, which is also the value an `Implementations.Identifiers`
//!   filter selects the control by.
//! * `name` and `description` are the control's PUBLISHED text: the implementing managed
//!   rule's own published title and description for a control the catalog publishes under
//!   a `CONFIG.…` designator — the first sentence is the control's published name,
//!   followed by the rule's own compliance criterion — and Amazon Web Services Control
//!   Tower's own control name and description for a control Control Tower publishes (a row
//!   carrying a `control_tower_identifier`). Either way they are reproduced and never
//!   re-worded.
//! * `designators` is empty on a row whose published `CONFIG.…` designator this crate
//!   does not record, because a designator is catalog content and a lookup key a client
//!   joins on, so one the catalog publishes but this crate does not record is left ABSENT
//!   rather than invented.
//! * `parameters` is empty on every row, because the parameters of a control an AWS Config
//!   managed rule implements are the RULE's input parameters, read through
//!   [`super::CONFIG_RULE_PARAMETERS`].
//! * `governed_resources` names the resource types the catalog publishes for the control,
//!   including for a rule that evaluates an account-wide service setting the available
//!   resource types DO represent (the Security Hub hub, the GuardDuty detector); it is
//!   left empty only where no available resource type represents what the control governs:
//!   "If GovernedResources cannot be represented by available resource types, it's
//!   returned as an empty list."
//! * `implements` names the common control in `super::super::published_ontology` the
//!   control implements, which is the COMMON_CONTROL mapping the catalog publishes for it
//!   and the objective whose framework cross-walk it inherits
//!   (`super::OBJECTIVE_FRAMEWORKS`).
//!
//! A control whose published catalog record — the opaque identifier its ARN carries and
//! the instant the catalog publishes as its release time — this crate records is listed in
//! [`PUBLISHED_OBSERVABILITY_CATALOG_RECORDS`], read beside the parent table's records; one
//! it does not is served under an identifier minted from its slug and dated from that same
//! slug, which is all a control whose published record this crate does not hold can be
//! served under.

use super::*;

/// The controls the catalog publishes over the observability AWS Config managed rules
/// named here.
pub(super) const PUBLISHED_OBSERVABILITY_CONTROLS: &[ControlSeed] = &[
    // --- the records a service delivers for review ---------------------------
    ControlSeed {
        slug: "cloudtrail-s3-dataevents-enabled",
        name: "Checks if at least one AWS CloudTrail trail is logging Amazon Simple \
               Storage Service (Amazon S3) data events for all S3 buckets",
        // The implementing rule's own criterion, which the catalog publishes as written:
        // it is stated over the trails that exist rather than over a missing
        // configuration.
        description: "Checks if at least one AWS CloudTrail trail is logging Amazon Simple \
                      Storage Service (Amazon S3) data events for all S3 buckets. The rule \
                      is NON_COMPLIANT if there are trails or if no trails record S3 data \
                      events.",
        behavior: DETECTIVE,
        severity: MEDIUM,
        implementation_type: CONFIG_RULE,
        implementation_identifier: Some("CLOUDTRAIL_S3_DATAEVENTS_ENABLED"),
        control_tower_identifier: None,
        // The catalog publishes this control as the fifth of its detective controls over
        // AWS CloudTrail.
        designators: &["CONFIG.CLOUDTRAIL.DT.5"],
        scope: REGIONAL,
        deployable_regions: GENERALLY_AVAILABLE_REGIONS,
        parameters: NO_PARAMETERS,
        governed_resources: &["AWS::CloudTrail::Trail"],
        governed_providers: AWS,
        implements: "enable-centralized-logging",
        frameworks: NO_FRAMEWORK_ITEMS,
    },
    ControlSeed {
        slug: "redshift-cluster-audit-logging-enabled",
        name: "Checks if Amazon Redshift clusters are logging audits to a specific bucket",
        description: "Checks if Amazon Redshift clusters are logging audits to a specific \
                      bucket. The rule is NON_COMPLIANT if audit logging is not enabled \
                      for a Redshift cluster or if the 'bucketNames' parameter is provided \
                      but audit logging destination does not match.",
        behavior: DETECTIVE,
        severity: MEDIUM,
        implementation_type: CONFIG_RULE,
        implementation_identifier: Some("REDSHIFT_CLUSTER_AUDIT_LOGGING_ENABLED"),
        control_tower_identifier: None,
        designators: NO_DESIGNATORS,
        scope: REGIONAL,
        deployable_regions: GENERALLY_AVAILABLE_REGIONS,
        parameters: NO_PARAMETERS,
        governed_resources: &["AWS::Redshift::Cluster"],
        governed_providers: AWS,
        implements: "enable-centralized-logging",
        frameworks: NO_FRAMEWORK_ITEMS,
    },
    ControlSeed {
        slug: "opensearch-logs-to-cloudwatch",
        name: "Checks if Amazon OpenSearch Service domains are configured to send logs to \
               Amazon CloudWatch Logs",
        description: "Checks if Amazon OpenSearch Service domains are configured to send \
                      logs to Amazon CloudWatch Logs. The rule is NON_COMPLIANT if \
                      logging is not configured.",
        behavior: DETECTIVE,
        severity: MEDIUM,
        implementation_type: CONFIG_RULE,
        implementation_identifier: Some("OPENSEARCH_LOGS_TO_CLOUDWATCH"),
        control_tower_identifier: None,
        // The catalog publishes this control as the tenth of its detective controls over
        // Amazon OpenSearch Service.
        designators: &["CONFIG.OPENSEARCH.DT.10"],
        scope: REGIONAL,
        deployable_regions: GENERALLY_AVAILABLE_REGIONS,
        parameters: NO_PARAMETERS,
        governed_resources: &["AWS::OpenSearchService::Domain"],
        governed_providers: AWS,
        implements: "enable-centralized-logging",
        frameworks: NO_FRAMEWORK_ITEMS,
    },
    ControlSeed {
        slug: "wafv2-logging-enabled",
        name: "Checks if logging is enabled on AWS WAFv2 regional and global web access \
               control lists (web ACLs)",
        description: "Checks if logging is enabled on AWS WAFv2 regional and global web \
                      access control lists (web ACLs). The rule is NON_COMPLIANT if the \
                      logging is enabled but the logging destination does not match the \
                      value of the parameter.",
        behavior: DETECTIVE,
        severity: MEDIUM,
        implementation_type: CONFIG_RULE,
        implementation_identifier: Some("WAFV2_LOGGING_ENABLED"),
        control_tower_identifier: None,
        // The catalog publishes this control as the first of its detective controls over
        // AWS WAFv2.
        designators: &["CONFIG.WAFV2.DT.1"],
        scope: REGIONAL,
        deployable_regions: GENERALLY_AVAILABLE_REGIONS,
        parameters: NO_PARAMETERS,
        governed_resources: &["AWS::WAFv2::WebACL"],
        governed_providers: AWS,
        implements: "enable-centralized-logging",
        frameworks: NO_FRAMEWORK_ITEMS,
    },
    ControlSeed {
        slug: "eks-cluster-logging-enabled",
        name: "Checks if an Amazon Elastic Kubernetes Service (Amazon EKS) cluster is \
               configured with logging enabled",
        description: "Checks if an Amazon Elastic Kubernetes Service (Amazon EKS) cluster \
                      is configured with logging enabled. The rule is NON_COMPLIANT if \
                      logging for Amazon EKS clusters is not enabled for all log types.",
        behavior: DETECTIVE,
        severity: MEDIUM,
        implementation_type: CONFIG_RULE,
        implementation_identifier: Some("EKS_CLUSTER_LOGGING_ENABLED"),
        control_tower_identifier: None,
        // The catalog publishes this control as the fourth of its detective controls over
        // Amazon Elastic Kubernetes Service.
        designators: &["CONFIG.EKS.DT.4"],
        scope: REGIONAL,
        deployable_regions: GENERALLY_AVAILABLE_REGIONS,
        parameters: NO_PARAMETERS,
        governed_resources: &["AWS::EKS::Cluster"],
        governed_providers: AWS,
        implements: "enable-centralized-logging",
        frameworks: NO_FRAMEWORK_ITEMS,
    },
    // --- the detection that reads those records ------------------------------
    ControlSeed {
        slug: "security-hub-enabled",
        name: "Checks if AWS Security Hub is enabled for an AWS account",
        description: "Checks if AWS Security Hub is enabled for an AWS account. The rule \
                      is NON_COMPLIANT if AWS Security Hub is not enabled.",
        behavior: DETECTIVE,
        severity: HIGH,
        implementation_type: CONFIG_RULE,
        implementation_identifier: Some("SECURITYHUB_ENABLED"),
        control_tower_identifier: None,
        // The catalog publishes this control as the first of its detective controls over
        // AWS Security Hub.
        designators: &["CONFIG.SECURITYHUB.DT.1"],
        scope: REGIONAL,
        deployable_regions: GENERALLY_AVAILABLE_REGIONS,
        parameters: NO_PARAMETERS,
        // The hub that represents the account's Security Hub enablement, which is the
        // resource type the catalog publishes for this control.
        governed_resources: &["AWS::SecurityHub::Hub"],
        governed_providers: AWS,
        implements: "intrusion-detection-deployment",
        frameworks: NO_FRAMEWORK_ITEMS,
    },
    ControlSeed {
        slug: "guardduty-non-archived-findings",
        name: "Checks whether Amazon GuardDuty has findings that are non-archived",
        description: "Checks whether Amazon GuardDuty has findings that are non-archived. \
                      The rule is NON_COMPLIANT if Amazon GuardDuty has non-archived low, \
                      medium or high severity findings older than the specified number in \
                      the daysLowSev, daysMediumSev or daysHighSev parameter.",
        behavior: DETECTIVE,
        severity: MEDIUM,
        implementation_type: CONFIG_RULE,
        implementation_identifier: Some("GUARDDUTY_NON_ARCHIVED_FINDINGS"),
        control_tower_identifier: None,
        // The catalog publishes this control as the first of its detective controls over
        // Amazon GuardDuty.
        designators: &["CONFIG.GUARDDUTY.DT.1"],
        scope: REGIONAL,
        deployable_regions: GENERALLY_AVAILABLE_REGIONS,
        parameters: NO_PARAMETERS,
        // The detector that holds the account's findings, which is the resource type the
        // catalog publishes for a control over Amazon GuardDuty.
        governed_resources: &["AWS::GuardDuty::Detector"],
        governed_providers: AWS,
        implements: "intrusion-detection-deployment",
        frameworks: NO_FRAMEWORK_ITEMS,
    },
    // --- what is deployed, and how it is behaving ----------------------------
    ControlSeed {
        slug: "ec2-volume-inuse-check",
        // Control Tower's own published control name and description, which is what the
        // catalog publishes for the control it publishes under an `AWS-GR_…` designator —
        // not the implementing AWS Config managed rule's wording: the name states the
        // posture the control enforces and the description the outcome of enforcing it, as
        // the other controls Control Tower publishes under a "Disallow …" name are worded.
        name: "Disallow EBS volumes that are unattached to an EC2 instance",
        description: "Reduce unnecessary cost by disallowing Amazon EBS volumes that are \
                      unattached to an EC2 instance.",
        behavior: DETECTIVE,
        severity: HIGH,
        implementation_type: CONFIG_RULE,
        implementation_identifier: Some("EC2_VOLUME_INUSE_CHECK"),
        control_tower_identifier: Some("AWS-GR_EC2_VOLUME_INUSE_CHECK"),
        designators: NO_DESIGNATORS,
        scope: REGIONAL,
        deployable_regions: GENERALLY_AVAILABLE_REGIONS,
        parameters: NO_PARAMETERS,
        governed_resources: &["AWS::EC2::Volume"],
        governed_providers: AWS,
        implements: "maintain-an-asset-inventory",
        frameworks: NO_FRAMEWORK_ITEMS,
    },
    ControlSeed {
        slug: "rds-enhanced-monitoring-enabled",
        name: "Checks if enhanced monitoring is enabled for Amazon RDS instances",
        description: "Checks if enhanced monitoring is enabled for Amazon RDS instances. \
                      This rule is NON_COMPLIANT if 'monitoringInterval' is '0' in the \
                      configuration item of the RDS instance, or if 'monitoringInterval' \
                      does not match the rule parameter value.",
        behavior: DETECTIVE,
        severity: LOW,
        implementation_type: CONFIG_RULE,
        implementation_identifier: Some("RDS_ENHANCED_MONITORING_ENABLED"),
        control_tower_identifier: None,
        // The catalog publishes this control as the forty-ninth of its detective controls
        // over Amazon RDS.
        designators: &["CONFIG.RDS.DT.49"],
        scope: REGIONAL,
        deployable_regions: GENERALLY_AVAILABLE_REGIONS,
        parameters: NO_PARAMETERS,
        governed_resources: &["AWS::RDS::DBInstance"],
        governed_providers: AWS,
        implements: "asset-performance-management",
        frameworks: NO_FRAMEWORK_ITEMS,
    },
];

/// The published catalog record of every control in this file that this catalog records
/// one for, read together with [`super::PUBLISHED_CATALOG_RECORDS`].
///
/// Source and rule are the parent table's: the opaque identifier the control's published
/// ARN carries and the instant the catalog publishes as its release time are the catalog's
/// own published facts, derivable from neither the request nor the row, and one identifier
/// names the control for every caller, in every partition and on every run. The identifier
/// and the instant are SEPARATE published facts, so a row records the identifier whether or
/// not this crate holds the instant; a row this table does not name at all is served under
/// an identifier minted from its slug.
pub(super) const PUBLISHED_OBSERVABILITY_CATALOG_RECORDS: &[PublishedCatalogRecord] = &[
    PublishedCatalogRecord {
        slug: "cloudtrail-s3-dataevents-enabled",
        identifier: "1m3wi9y66gi199vwyqmu4lm4l",
        release_time: None,
    },
    PublishedCatalogRecord {
        slug: "eks-cluster-logging-enabled",
        identifier: "n761ztipe2x0pp5mgaid4dnn",
        release_time: None,
    },
    PublishedCatalogRecord {
        slug: "security-hub-enabled",
        identifier: "1klk5z4sby5l0cfx65dmq2dsk",
        release_time: None,
    },
    PublishedCatalogRecord {
        slug: "guardduty-non-archived-findings",
        identifier: "dapfipucxch2ujdmluzeiunbb",
        release_time: None,
    },
    PublishedCatalogRecord {
        slug: "ec2-volume-inuse-check",
        identifier: "8c3i4catfgmyy1e19476v06rr",
        release_time: None,
    },
    PublishedCatalogRecord {
        slug: "opensearch-logs-to-cloudwatch",
        identifier: "busl8v9ammpova2fu55ho38xr",
        release_time: Some(1_635_897_600),
    },
    PublishedCatalogRecord {
        slug: "wafv2-logging-enabled",
        identifier: "e2295tj5r7h3b8s220ma33bxd",
        release_time: Some(1_594_166_400),
    },
    // The catalog dates this control with the instant it also dates its control over the
    // ports a security group may open (`vpc-sg-open-only-to-authorized-ports`, recorded in
    // `super::access_exposure_config_rule_controls`): one instant for one release.
    PublishedCatalogRecord {
        slug: "rds-enhanced-monitoring-enabled",
        identifier: "do409wxz0xclk1rdfnmfnvshi",
        release_time: Some(1_779_840_000),
    },
];
