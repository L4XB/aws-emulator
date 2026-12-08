// SPDX-License-Identifier: CC0-1.0

//! A published control is served under the catalog's own identity for it, designators and
//! parameter requirement included.
//!
//! The rule under test: **for a given `Implementation` the Control Catalog serves the
//! catalog's OWN record of the control — the opaque identifier its `Arn` carries, every
//! designator it is published under in `Aliases`, the `Name` and `Description` worded by
//! the surface that publishes it, and a `ParameterRequirementSummary` that summarises the
//! parameters the implementing surface takes — and never a locally minted identity beside
//! it or instead of it**. `ControlSummary$Arn` is `@required` and targets `ControlArn`
//! (`@pattern ^arn:(aws(?:[-a-z]*)?):(controlcatalog|controltower):[a-zA-Z0-9-]*::control/\
//! [0-9a-zA-Z_\-]+$`), `Aliases` is "[a] list of alternative identifiers for the control …
//! These are human-readable designators, such as SH.S3.1", `CreateTime` "notes the time
//! when the control was released (start of its life) as a governance capability" and
//! `ParameterRequirementSummary` "indicates whether the control requires parameters,
//! accepts optional parameters, or does not support parameters"
//! (`smithy_query(query="shape", shape="ControlSummary,GetControlResponse",
//! model_path="services/service-com-amazonaws-controlcatalog-controlcatalog/smithy-model/\
//! com-amazonaws-controlcatalog-controlcatalog.json")`); `GetControl` "accepts controltower
//! or controlcatalog control ARNs as input" and answers that same record
//! (`smithy_query(query="operation", operation="GetControl,ListControls")`). The catalog
//! carries neither account nor Region in its ARNs, so one control has one such identity for
//! every caller and on every run.
//!
//! The rows below span what the rule generalises over: the designator family the control is
//! published under (a `CONFIG.{SERVICE}.DT.{N}` designator of the catalog's own, and the
//! `AWS-GR_{RULE}` identifier Control Tower publishes a control by), the publishing surface
//! the text comes from (the implementing AWS Config managed rule's own title and criterion
//! against Control Tower's own wording), the relation between the two published strings (a
//! description that restates the name verbatim, and one whose conjunction differs from the
//! name's because each string is published on its own), whether the implementing rule takes
//! an input parameter (`OPTIONAL`) or none (`NONE`), whether this project holds the
//! catalog's release instant for the control, and the governed service. Beside the rows, the
//! last test reads a designator as the lookup key it is over the WHOLE published catalog.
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
/// Source: the Control Catalog's own published control list — the identifier the ARN
/// `arn:{PARTITION}:controlcatalog:::control/{identifier}` names the control by, the
/// designators it is published under, the display name and console description published for
/// it, and the summary of the parameters the implementing surface takes. `rule` is the AWS
/// Config managed rule identifier that implements the control, which is also the value the
/// implementation filter selects it by. `release_time` is the instant the catalog publishes
/// as the control's release time, in seconds since the Unix epoch, where this project holds
/// it: the identifier and the instant are separate published facts, so a row records the
/// identifier whether or not the instant is held.
struct PublishedControl {
    identifier: &'static str,
    aliases: &'static [&'static str],
    name: &'static str,
    description: &'static str,
    /// `ControlParameterRequirement` summary: `OPTIONAL` where the implementing rule takes
    /// an input parameter, `NONE` where it takes none.
    parameter_requirement_summary: &'static str,
    release_time: Option<i64>,
    rule: &'static str,
}

/// The published controls this suite pins, over the services whose encryption, logging and
/// public-exposure controls the catalog publishes under a designator of its own or under
/// Control Tower's.
const PUBLISHED_CONTROLS: &[PublishedControl] = &[
    PublishedControl {
        identifier: "2qk419909irkwq4l3uistcphn",
        aliases: &["CONFIG.ATHENA.DT.1"],
        name: "Checks if an Amazon Athena workgroup is encrypted at rest",
        description: "Checks if an Amazon Athena workgroup is encrypted at rest. The rule is \
                      NON_COMPLIANT if encryption of data at rest is not enabled for an \
                      Athena workgroup.",
        parameter_requirement_summary: "NONE",
        release_time: Some(1_686_873_600),
        rule: "ATHENA_WORKGROUP_ENCRYPTED_AT_REST",
    },
    PublishedControl {
        identifier: "9msdhdahlvjr0j2jj6kguvzyn",
        aliases: &["CONFIG.DAX.DT.2"],
        // The published name reads "Checks if …" where the description below reads "Checks
        // that …": two published strings, neither rewritten to match the other.
        name: "Checks if Amazon DynamoDB Accelerator (DAX) clusters are encrypted",
        description: "Checks that Amazon DynamoDB Accelerator (DAX) clusters are encrypted. \
                      The rule is NON_COMPLIANT if a DAX cluster is not encrypted.",
        parameter_requirement_summary: "NONE",
        release_time: None,
        rule: "DAX_ENCRYPTION_ENABLED",
    },
    PublishedControl {
        identifier: "6u0kww8esj0lcjf72i3duupeu",
        aliases: &["CONFIG.KINESIS.DT.2"],
        name: "Checks if Amazon Kinesis streams are encrypted at rest with server-side \
               encryption",
        description: "Checks if Amazon Kinesis streams are encrypted at rest with server-side \
                      encryption. The rule is NON_COMPLIANT for a Kinesis stream if \
                      'StreamEncryption' is not present.",
        parameter_requirement_summary: "NONE",
        release_time: None,
        rule: "KINESIS_STREAM_ENCRYPTED",
    },
    PublishedControl {
        identifier: "6qg13kdauc354l7fv9aowjnkk",
        aliases: &["CONFIG.ELASTICACHE.DT.6"],
        name: "Checks if Amazon ElastiCache replication groups have encryption-at-rest \
               enabled",
        description: "Checks if Amazon ElastiCache replication groups have \
                      encryption-at-rest enabled. The rule is NON_COMPLIANT for an \
                      ElastiCache replication group if 'AtRestEncryptionEnabled' is disabled \
                      or if the KMS key ARN does not match the approvedKMSKeyArns parameter.",
        // The implementing rule takes the approved key ARNs as its input parameter, so the
        // control accepts a parameter and requires none.
        parameter_requirement_summary: "OPTIONAL",
        release_time: None,
        rule: "ELASTICACHE_REPL_GRP_ENCRYPTED_AT_REST",
    },
    PublishedControl {
        identifier: "bp9l5hn2iig6rjuabn3xvwkf1",
        aliases: &["CONFIG.ELASTICACHE.DT.8"],
        name: "Checks if Amazon ElastiCache replication groups have encryption-in-transit \
               enabled",
        description: "Checks if Amazon ElastiCache replication groups have \
                      encryption-in-transit enabled. The rule is NON_COMPLIANT for an \
                      ElastiCache replication group if 'TransitEncryptionEnabled' is \
                      disabled.",
        parameter_requirement_summary: "NONE",
        release_time: None,
        rule: "ELASTICACHE_REPL_GRP_ENCRYPTED_IN_TRANSIT",
    },
    PublishedControl {
        identifier: "ld3b6fk2215jn9op0jlk15e2",
        aliases: &["CONFIG.MSK.DT.5"],
        name: "Checks if an Amazon MSK cluster enforces encryption in transit using HTTPS \
               (TLS) with the broker nodes of the cluster",
        description: "Checks if an Amazon MSK cluster enforces encryption in transit using \
                      HTTPS (TLS) with the broker nodes of the cluster. The rule is \
                      NON_COMPLIANT if plain text communication is enabled for in-cluster \
                      broker node connections.",
        parameter_requirement_summary: "NONE",
        release_time: None,
        rule: "MSK_IN_CLUSTER_NODE_REQUIRE_TLS",
    },
    PublishedControl {
        identifier: "b11dsp1kbt9r0e3wbju3sayip",
        aliases: &["CONFIG.OPENSEARCH.DT.12"],
        name: "Checks whether connections to OpenSearch domains are using HTTPS",
        description: "Checks whether connections to OpenSearch domains are using HTTPS. The \
                      rule is NON_COMPLIANT if the Amazon OpenSearch domain 'EnforceHTTPS' \
                      is not 'true' or is 'true' and 'TLSSecurityPolicy' is not in \
                      'tlsPolicies'.",
        // The implementing rule takes the admitted TLS security policies as its input
        // parameter.
        parameter_requirement_summary: "OPTIONAL",
        release_time: None,
        rule: "OPENSEARCH_HTTPS_REQUIRED",
    },
    PublishedControl {
        identifier: "1m3wi9y66gi199vwyqmu4lm4l",
        aliases: &["CONFIG.CLOUDTRAIL.DT.5"],
        name: "Checks if at least one AWS CloudTrail trail is logging Amazon Simple Storage \
               Service (Amazon S3) data events for all S3 buckets",
        description: "Checks if at least one AWS CloudTrail trail is logging Amazon Simple \
                      Storage Service (Amazon S3) data events for all S3 buckets. The rule \
                      is NON_COMPLIANT if there are trails or if no trails record S3 data \
                      events.",
        // The implementing rule takes the buckets whose data events a trail has to log.
        parameter_requirement_summary: "OPTIONAL",
        release_time: None,
        rule: "CLOUDTRAIL_S3_DATAEVENTS_ENABLED",
    },
    PublishedControl {
        identifier: "n761ztipe2x0pp5mgaid4dnn",
        aliases: &["CONFIG.EKS.DT.4"],
        name: "Checks if an Amazon Elastic Kubernetes Service (Amazon EKS) cluster is \
               configured with logging enabled",
        description: "Checks if an Amazon Elastic Kubernetes Service (Amazon EKS) cluster is \
                      configured with logging enabled. The rule is NON_COMPLIANT if logging \
                      for Amazon EKS clusters is not enabled for all log types.",
        parameter_requirement_summary: "NONE",
        release_time: None,
        rule: "EKS_CLUSTER_LOGGING_ENABLED",
    },
    PublishedControl {
        identifier: "5cnql6so7p7bs0khdjodjr9e2",
        // Control Tower publishes this control, so the designator it is published under is
        // Control Tower's own identifier for it, and the text is Control Tower's own.
        aliases: &["AWS-GR_EMR_MASTER_NO_PUBLIC_IP"],
        name: "Detect whether any Amazon EMR cluster master nodes have public IP addresses",
        description: "Detects whether any Amazon EMR cluster master nodes have public IP \
                      addresses. The rule is NON_COMPLIANT if the master node has a public \
                      IP address.",
        parameter_requirement_summary: "NONE",
        release_time: None,
        rule: "EMR_MASTER_NO_PUBLIC_IP",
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

/// The designators a served control carries, in the order served.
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
        "case {case}: expected a whole-second release instant after the epoch, got {seconds}"
    );
    seconds as i64
}

/// A served control carries the published identity `row` records for it.
fn assert_published_identity(case: &str, control: &Value, row: &PublishedControl) {
    let expected_aliases: Vec<String> =
        row.aliases.iter().map(|&alias| alias.to_string()).collect();
    let served_aliases = aliases(case, control);
    assert_eq!(
        served_aliases, expected_aliases,
        "case {case}: expected the designators the catalog publishes the control under \
         {expected_aliases:?}, got {served_aliases:?}"
    );
    for (member, expected) in [("Name", row.name), ("Description", row.description)] {
        assert_eq!(
            control.get(member).and_then(Value::as_str),
            Some(expected),
            "case {case}: expected the published {member} {expected:?}, got {:?}",
            control.get(member)
        );
    }
    assert_eq!(
        control
            .get("ParameterRequirementSummary")
            .and_then(Value::as_str),
        Some(row.parameter_requirement_summary),
        "case {case}: expected ParameterRequirementSummary {}, got {:?}",
        row.parameter_requirement_summary,
        control.get("ParameterRequirementSummary")
    );
    let served_release = create_time(case, control);
    if let Some(release_time) = row.release_time {
        assert_eq!(
            served_release, release_time,
            "case {case}: expected the control's published release instant {release_time}, \
             got {served_release}"
        );
    }
    for (member, expected) in [("Identifier", row.rule), ("Type", CONFIG_RULE)] {
        assert_eq!(
            control
                .get("Implementation")
                .and_then(|implementation| implementation.get(member))
                .and_then(Value::as_str),
            Some(expected),
            "case {case}: expected Implementation.{member} {expected}, got {:?}",
            control.get("Implementation")
        );
    }
}

/// Every published control is listed under its published ARN, with its published
/// designators, text and parameter requirement — and under no second, locally minted ARN
/// beside it — whatever page size the listing is walked with and whether the implementation
/// filter narrowed it.
#[tokio::test]
async fn a_published_control_is_listed_under_its_published_identity() {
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
/// designator it publishes — one release instant included, whichever form resolved it and
/// whether or not this project holds the catalog's own value for that instant.
#[tokio::test]
async fn a_published_control_resolves_by_every_arn_form_it_publishes() {
    let router = emulator();
    let listed = controls(&router, None, "{}", "whole catalog").await;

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
        let listed_release = create_time(
            &format!("{} listed", row.rule),
            listed.get(&arn).unwrap_or_else(|| {
                panic!("case {}: the catalog must publish {arn}", row.rule);
            }),
        );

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
            // One control, one release instant: the read and the listing date the control
            // alike, so the instant belongs to the control rather than to the call that
            // reported it.
            let read_release = create_time(&case, &control);
            assert_eq!(
                read_release, listed_release,
                "case {case}: expected the release instant the listing reports \
                 ({listed_release}), got {read_release}"
            );
        }
    }
}

/// A designator is a LOOKUP KEY, so it names one control across the whole published catalog:
/// no two listed controls share a designator, and the catalog ARN a designator leads to is
/// the one its control is listed under.
///
/// This reads the rule off every control the catalog publishes rather than off the rows
/// above, so a designator recorded twice is caught wherever the two rows live.
#[tokio::test]
async fn a_designator_names_one_published_control() {
    let router = emulator();
    let case = "whole catalog";
    let whole = controls(&router, None, "{}", case).await;
    assert!(
        !whole.is_empty(),
        "case {case}: ListControls must publish the catalog's controls"
    );

    let mut owner: BTreeMap<String, String> = BTreeMap::new();
    let mut designators = 0usize;
    for (arn, control) in &whole {
        for alias in aliases(case, control) {
            designators += 1;
            if let Some(held) = owner.insert(alias.clone(), arn.clone()) {
                panic!(
                    "case {case}: the designator {alias} must name one control, got {held} \
                     and {arn}"
                );
            }
        }
    }
    assert!(
        designators >= PUBLISHED_CONTROLS.len(),
        "case {case}: expected at least the {} designators this suite pins, got {designators}",
        PUBLISHED_CONTROLS.len()
    );

    // Every designator the rows pin leads to the control the rows name, so the key a client
    // joins on is the one the listing serves.
    for row in PUBLISHED_CONTROLS {
        let arn = catalog_arn("control", row.identifier);
        for alias in row.aliases {
            assert_eq!(
                owner.get(*alias),
                Some(&arn),
                "case {}: expected the designator {alias} on {arn}, got {:?}",
                row.rule,
                owner.get(*alias)
            );
        }
    }
}
