// SPDX-License-Identifier: CC0-1.0

//! The Control Catalog serves a published control under the catalog's OWN identity for it.
//!
//! The rule under test: **a control the Control Catalog publishes is reported under the
//! identity the publication holds for it — the opaque identifier its `Arn` carries, every
//! designator it is published under as `Aliases`, the `Name` and `Description` worded by
//! the surface that publishes it, and the instant it was released as `CreateTime` — and
//! never under a locally minted identity, beside it or instead of it**. `ControlSummary$Arn`
//! is `@required`, `Aliases` is "a list of alternative identifiers for the control …
//! human-readable designators", `Name` is the `@required` "display name of the control",
//! `Description` the `@required` "description of the control, as it may appear in the
//! console" and `CreateTime` "notes the time when the control was released (start of its
//! life)" (`smithy_query(query="shape", shape="ControlSummary", model_path="services/\
//! service-com-amazonaws-controlcatalog-controlcatalog/smithy-model/\
//! com-amazonaws-controlcatalog-controlcatalog.json")`); `ListControls` is `@readonly` and
//! its `Filter` only "narrows the results", while `GetControl` "accepts controltower or
//! controlcatalog control ARNs as input" and answers that same record
//! (`smithy_query(query="operation", operation="ListControls,GetControl")`). The catalog
//! carries neither account nor Region in its ARNs, so one control has one such identity for
//! every caller and on every run.
//!
//! The rows below span what the rule generalises over: the designator family a control is
//! published under (a `CONFIG.…` designator of the catalog's own, and the `AWS-GR_…`
//! identifier Control Tower publishes a control by), the publishing surface the text comes
//! from (the implementing AWS Config managed rule's own title and description against
//! Control Tower's own wording for the control it publishes), the shape of that text (a
//! description restating the name and adding one criterion, one adding both the compliant
//! and the non-compliant criterion, and one that is the name alone), a release instant a
//! control holds alone and one it shares with another control, and the governed service.
//! Each row is asserted through the unfiltered listing, through the implementation filter
//! that narrows to its rule, at three page sizes, and through the `GetControl` read of every
//! ARN form the control publishes.
//!
//! This suite lives here, beside the other suites of the assembled emulator, because the
//! owning crate declares its suites in a hand-written `tests/all.rs`, which a fix may not
//! edit; the router's `tests/all/` picks a new suite up with nothing to declare. The
//! session, the ARN form, the signed POST and the paginated walk come from the sibling
//! `controlcatalog_published_asset_library` suite rather than a second copy of them.

use std::collections::BTreeMap;

use serde_json::Value;
use smithy_server_runtime::MultiServiceRouter;

use crate::controlcatalog_published_asset_library::{
    catalog_arn, emulator, listed_by_arn, post_ok, PAGE_SIZES,
};

/// The AWS Config implementation type, as the catalog spells it.
const CONFIG_RULE: &str = "AWS::Config::ConfigRule";

/// The designator prefix of a control Amazon Web Services Control Tower publishes, which is
/// also the opaque identifier of that control's `controltower` ARN form.
const CONTROL_TOWER_PREFIX: &str = "AWS-GR_";

/// One control whose published catalog record this project holds.
///
/// Source: the Control Catalog's own published control list, as a recorded `ListControls`
/// response carries it — the ARN `arn:{PARTITION}:controlcatalog:::control/{identifier}` the
/// control is named by, the designators it is published under, the display name and console
/// description published for it, and the instant it records as the control's release time,
/// in seconds since the Unix epoch. `rule` is the AWS Config managed rule identifier that
/// implements the control, which is also the value the implementation filter selects it by.
struct PublishedControl {
    identifier: &'static str,
    aliases: &'static [&'static str],
    name: &'static str,
    description: &'static str,
    release_time: i64,
    rule: &'static str,
}

/// The published controls this project records the catalog's own record for, over the
/// services whose networking, key-management, database, storage and secret controls the
/// catalog publishes.
const PUBLISHED_CONTROLS: &[PublishedControl] = &[
    PublishedControl {
        identifier: "1d908j9c0qtyr5vq7mora1ht2",
        aliases: &["CONFIG.EC2.DT.17"],
        name: "Checks if internet gateways are attached to an authorized virtual private \
               cloud (Amazon VPC)",
        description: "Checks if internet gateways are attached to an authorized virtual \
                      private cloud (Amazon VPC). The rule is NON_COMPLIANT if internet \
                      gateways are attached to a VPC not listed in AuthorizedVpcIds.",
        release_time: 1_558_310_400,
        rule: "INTERNET_GATEWAY_AUTHORIZED_VPC_ONLY",
    },
    PublishedControl {
        identifier: "4kbh6euysu0ufxhdzh76kq6rd",
        aliases: &["CONFIG.KMS.DT.1"],
        name: "Checks if AWS KMS keys are not scheduled for deletion in AWS Key Management \
               Service (AWS KMS)",
        description: "Checks if AWS KMS keys are not scheduled for deletion in AWS Key \
                      Management Service (AWS KMS). The rule is NON_COMPLIANT if KMS keys \
                      are scheduled for deletion.",
        release_time: 1_559_174_400,
        rule: "KMS_CMK_NOT_SCHEDULED_FOR_DELETION",
    },
    PublishedControl {
        identifier: "3a7k1z5o943itc77t9ekmnykr",
        aliases: &["CONFIG.RDS.DT.27"],
        name: "Checks if respective logs of Amazon Relational Database Service (Amazon RDS) \
               are enabled",
        description: "Checks if respective logs of Amazon Relational Database Service \
                      (Amazon RDS) are enabled. The rule is NON_COMPLIANT if any log types \
                      are not enabled.",
        // Released with the controls over CloudWatch log-group retention, CloudFront default
        // root objects and Application Load Balancer web ACLs: one release, one instant.
        release_time: 1_594_166_400,
        rule: "RDS_LOGGING_ENABLED",
    },
    PublishedControl {
        identifier: "uoq8qmmfrrflt27ud1nb5cc7",
        aliases: &["CONFIG.RDS.DT.33"],
        name: "Checks whether high availability is enabled for your RDS DB instances",
        // The published description of this control is its name alone: the implementing rule
        // publishes no compliance clause beside it.
        description: "Checks whether high availability is enabled for your RDS DB instances.",
        release_time: 1_474_416_000,
        rule: "RDS_MULTI_AZ_SUPPORT",
    },
    PublishedControl {
        identifier: "b8a1se57djwbr7y1vmk45gs4e",
        aliases: &["CONFIG.S3.DT.16"],
        name: "Checks if Amazon Simple Storage Service (Amazon S3) Buckets allow user \
               permissions through access control lists (ACLs)",
        description: "Checks if Amazon Simple Storage Service (Amazon S3) Buckets allow user \
                      permissions through access control lists (ACLs). The rule is \
                      NON_COMPLIANT if ACLs are configured for user access in Amazon S3 \
                      Buckets.",
        release_time: 1_637_193_600,
        rule: "S3_BUCKET_ACL_PROHIBITED",
    },
    PublishedControl {
        identifier: "cyhjhc3mpovjzguuvlzsneso3",
        aliases: &["CONFIG.SECRETSMANAGER.DT.3"],
        name: "Checks if AWS Secrets Manager secrets have been accessed within 90 days",
        description: "Checks if AWS Secrets Manager secrets have been accessed within 90 \
                      days. The rule is NON_COMPLIANT if a secret has not been accessed in \
                      90 days.",
        // Released with the control over certificate transparency logging: one instant.
        release_time: 1_779_840_000,
        rule: "SECRETSMANAGER_SECRET_UNUSED",
    },
    PublishedControl {
        identifier: "cvyb00yl82opa9octif63s9b1",
        aliases: &["CONFIG.SECRETSMANAGER.DT.1"],
        name: "Checks if all secrets in AWS Secrets Manager are encrypted using an AWS Key \
               Management Service (AWS KMS) customer master key (CMK)",
        description: "Checks if all secrets in AWS Secrets Manager are encrypted using an \
                      AWS Key Management Service (AWS KMS) customer master key (CMK). This \
                      rule is NON_COMPLIANT if a secret is encrypted using the default AWS \
                      KMS key",
        // Released with the control over API Gateway stage SSL certificates: one instant.
        release_time: 1_594_771_200,
        rule: "SECRETSMANAGER_USING_CMK",
    },
    PublishedControl {
        identifier: "50z1ot237wl8u1lv5ufau6qqo",
        // Control Tower publishes this control, so the designator it is published under is
        // Control Tower's own identifier for it, and the text is Control Tower's own.
        aliases: &["AWS-GR_SUBNET_AUTO_ASSIGN_PUBLIC_IP_DISABLED"],
        name: "Detect whether any Amazon VPC subnets are assigned a public IP address",
        description: "Detects whether any Amazon VPC subnets are assigned a public IP \
                      address. The rule is COMPLIANT if Amazon VPC subnets do not have a \
                      public IP address assigned. The rule is NON_COMPLIANT if Amazon VPC \
                      has subnets that are assigned a public IP address.",
        release_time: 1_638_230_400,
        rule: "SUBNET_AUTO_ASSIGN_PUBLIC_IP_DISABLED",
    },
];

/// Walk `/list-controls` to its end and return every control it served, keyed by `Arn`.
async fn controls(
    router: &MultiServiceRouter,
    page_size: Option<u32>,
    body: &str,
    case: &str,
) -> BTreeMap<String, Value> {
    listed_by_arn(router, "/list-controls", "Controls", page_size, body, case).await
}

/// The whole-second instant a served control carries as its `CreateTime`.
fn create_time(case: &str, control: &Value) -> i64 {
    let seconds = control
        .get("CreateTime")
        .and_then(Value::as_f64)
        .unwrap_or_else(|| {
            panic!(
                "case {case}: CreateTime must be a timestamp, got {:?}",
                control.get("CreateTime")
            )
        });
    assert!(
        seconds > 0.0 && seconds.fract() == 0.0,
        "case {case}: expected a whole-second instant after the epoch, got {seconds}"
    );
    seconds as i64
}

/// The `Aliases` a served control carries, in the order served.
fn aliases(case: &str, control: &Value) -> Vec<String> {
    control
        .get("Aliases")
        .and_then(Value::as_array)
        .unwrap_or_else(|| {
            panic!(
                "case {case}: expected an Aliases list, got {:?}",
                control.get("Aliases")
            )
        })
        .iter()
        .map(|alias| {
            alias
                .as_str()
                .unwrap_or_else(|| panic!("case {case}: a designator is a string, got {alias}"))
                .to_string()
        })
        .collect()
}

/// A served control carries the published identity `row` records for it.
fn assert_published_identity(case: &str, control: &Value, row: &PublishedControl) {
    let expected_aliases: Vec<String> = row.aliases.iter().map(|&alias| alias.to_string()).collect();
    let served_aliases = aliases(case, control);
    assert_eq!(
        served_aliases, expected_aliases,
        "case {case}: expected the designators the catalog publishes the control under \
         {expected_aliases:?}, got {served_aliases:?}"
    );
    assert_eq!(
        control.get("Name").and_then(Value::as_str),
        Some(row.name),
        "case {case}: expected the published Name {:?}, got {:?}",
        row.name,
        control.get("Name")
    );
    assert_eq!(
        control.get("Description").and_then(Value::as_str),
        Some(row.description),
        "case {case}: expected the published Description {:?}, got {:?}",
        row.description,
        control.get("Description")
    );
    assert_eq!(
        create_time(case, control),
        row.release_time,
        "case {case}: expected the control's published release instant {}, got {:?}",
        row.release_time,
        control.get("CreateTime")
    );
    assert_eq!(
        control
            .get("Implementation")
            .and_then(|implementation| implementation.get("Identifier"))
            .and_then(Value::as_str),
        Some(row.rule),
        "case {case}: expected the implementing rule {}, got {:?}",
        row.rule,
        control.get("Implementation")
    );
    assert_eq!(
        control
            .get("Implementation")
            .and_then(|implementation| implementation.get("Type"))
            .and_then(Value::as_str),
        Some(CONFIG_RULE),
        "case {case}: expected the implementation type {CONFIG_RULE}, got {:?}",
        control.get("Implementation")
    );
}

/// Every published control is listed under its published ARN, with its published
/// designators, text and release instant — and under no second, locally minted ARN beside
/// it — whatever page size the listing is walked with and whether the implementation filter
/// narrowed it.
#[tokio::test]
async fn every_published_control_is_listed_under_its_published_identity() {
    let router = emulator();

    for page_size in PAGE_SIZES {
        let case = format!("catalog maxResults={page_size:?}");
        let whole = controls(&router, page_size, "{}", &case).await;
        assert!(
            !whole.is_empty(),
            "case {case}: ListControls must publish the catalog's controls"
        );

        for row in PUBLISHED_CONTROLS {
            let arn = catalog_arn("control", row.identifier);
            // `ImplementationIdentifierFilterList` admits exactly one identifier
            // (`smithy_query(query="shape", shape="ImplementationFilter")`).
            let filter = format!(
                r#"{{"Filter":{{"Implementations":{{"Identifiers":["{}"]}}}}}}"#,
                row.rule
            );
            let case = format!("{} maxResults={page_size:?}", row.rule);
            let filtered = controls(&router, page_size, &filter, &case).await;

            for (listing, served) in [("implementation filter", &filtered), ("unfiltered", &whole)]
            {
                let case = format!("{case} {listing}");
                let control = served.get(&arn).unwrap_or_else(|| {
                    panic!(
                        "case {case}: the catalog must publish {arn}, got {:?}",
                        served.keys()
                    )
                });
                assert_published_identity(&case, control, row);

                // The catalog publishes ONE control over each of these rules, so the rule's
                // identifier appears under its published ARN and under no other: a second
                // element carrying it is a substitute served beside the published control.
                let carrying: Vec<&String> = served
                    .iter()
                    .filter(|(_, candidate)| {
                        candidate
                            .get("Implementation")
                            .and_then(|implementation| implementation.get("Identifier"))
                            .and_then(Value::as_str)
                            == Some(row.rule)
                    })
                    .map(|(candidate_arn, _)| candidate_arn)
                    .collect();
                assert_eq!(
                    carrying,
                    vec![&arn],
                    "case {case}: expected {} to be reported under {arn} alone, got {carrying:?}",
                    row.rule
                );
            }

            assert_eq!(
                filtered.get(&arn),
                whole.get(&arn),
                "case {case}: the filtered and the unfiltered listing must report one record"
            );
        }
    }
}

/// The published identity is what a read RESOLVES: `GetControl` answers the same record for
/// the control's catalog ARN and for the `controltower` ARN form of every Control Tower
/// designator it publishes.
#[tokio::test]
async fn a_published_control_resolves_by_every_arn_form_it_publishes() {
    let router = emulator();

    for row in PUBLISHED_CONTROLS {
        let arn = catalog_arn("control", row.identifier);
        let mut forms = vec![arn.clone()];
        for alias in row.aliases {
            if let Some(identifier) = alias.strip_prefix(CONTROL_TOWER_PREFIX) {
                forms.push(format!(
                    "arn:aws:controltower:us-east-1::control/{CONTROL_TOWER_PREFIX}{identifier}"
                ));
            }
        }

        for requested in &forms {
            let case = format!("{} read as {requested}", row.rule);
            let control = post_ok(
                &router,
                "/get-control",
                &format!(r#"{{"ControlArn":"{requested}"}}"#),
                &case,
            )
            .await;
            assert_eq!(
                control.get("Arn").and_then(Value::as_str),
                Some(arn.as_str()),
                "case {case}: a read reports the control's own catalog ARN, got {:?}",
                control.get("Arn")
            );
            assert_published_identity(&case, &control, row);
        }
    }
}
