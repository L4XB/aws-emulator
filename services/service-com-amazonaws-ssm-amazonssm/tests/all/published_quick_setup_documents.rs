// SPDX-License-Identifier: CC0-1.0

//! The Quick Setup family of the published catalogue (`AWSQuickSetupType-*`), as a client
//! discovers it through `ListDocuments`.
//!
//! The rule under test: a catalogue entry's `DocumentType` is what the document IS rather
//! than what the family its name belongs to is for — the entries Quick Setup RUNS to apply
//! a configuration are Automation runbooks, while the definition a configuration type is
//! created from and the CloudFormation template that type deploys are documents of a
//! TEMPLATE type — and everything a read derives from the type follows: a document Systems
//! Manager runs is reported compatible with every platform the model's `PlatformType` enum
//! lists and at the schema version its type is published at, while a template type runs
//! nothing and so is reported compatible with no platform at all. A `PlatformTypes` or
//! `DocumentType` filter therefore selects the runbooks of the family and not the templates
//! beside them.
//!
//! Every case goes through the front door a client uses — the shared harness in
//! `all/parameter_store.rs` dispatches `POST /` with `X-Amz-Target: AmazonSSM.<Operation>`
//! through the multi-service router — and nothing reaches into the state struct, so a
//! projection that is not computed from the one catalogue the store holds cannot pass.
//!
//! The suites are tables whose rows span the three kinds of entry the family holds, every
//! platform the enum declares and every document type the family is published under, rather
//! than the one entry a recorded unit happened to report.

use std::collections::BTreeMap;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::parameter_store::{call, router};

/// The catalogue the service serves (`crate::state::PUBLISHED_DOCUMENTS`), so the table
/// below can be checked to classify EVERY entry of this family rather than a few.
const CATALOGUE: &[service_com_amazonaws_ssm_amazonssm::state::PublishedDocument] =
    service_com_amazonaws_ssm_amazonssm::state::PUBLISHED_DOCUMENTS;

/// The name prefix every entry of this family carries, which is what a `Name` filter
/// narrows a listing to ("you can use a name prefix to return a list of documents").
const FAMILY_PREFIX: &str = "AWSQuickSetupType-";

/// The `PlatformType` values the model's enum declares, in the order it declares them
/// (`smithy_query(query="shape", shape="PlatformType")`): what a document whose body
/// restricts it to no platform, and whose TYPE is one Systems Manager runs, is compatible
/// with.
const EVERY_PLATFORM: &[&str] = &["Windows", "Linux", "MacOS"];

/// The `DocumentType` of a runbook Systems Manager Automation runs.
const AUTOMATION: &str = "Automation";

/// The `DocumentType` of the definition a Quick Setup configuration type is created from.
const QUICK_SETUP: &str = "QuickSetup";

/// The `DocumentType` of a document whose content is a CloudFormation template.
const CLOUD_FORMATION: &str = "CloudFormation";

/// Every entry of the `AWSQuickSetupType-*` family with the `DocumentType` it is published
/// under: `Automation` for the runbooks Quick Setup runs to APPLY a configuration — each
/// named for the action it performs — `QuickSetup` for the definition of a configuration
/// type, and `CloudFormation` for the `-CFN-*` template a type deploys.
const FAMILY: &[(&str, &str)] = &[
    ("AWSQuickSetupType-CFGCPacks", QUICK_SETUP),
    ("AWSQuickSetupType-CFGCPacks-CFN-DA", CLOUD_FORMATION),
    ("AWSQuickSetupType-CFGRecording", QUICK_SETUP),
    ("AWSQuickSetupType-CFGRecording-CFN-TA", CLOUD_FORMATION),
    ("AWSQuickSetupType-CWASetup", QUICK_SETUP),
    ("AWSQuickSetupType-CWASetup-CFN-TA", CLOUD_FORMATION),
    ("AWSQuickSetupType-ConfigureDevOpsGuru", AUTOMATION),
    ("AWSQuickSetupType-DHMC", QUICK_SETUP),
    ("AWSQuickSetupType-DHMC-CFN-TA", CLOUD_FORMATION),
    ("AWSQuickSetupType-DeployConformancePack", AUTOMATION),
    ("AWSQuickSetupType-DevOpsGuru", QUICK_SETUP),
    ("AWSQuickSetupType-DevOpsGuru-CFN-TA", CLOUD_FORMATION),
    ("AWSQuickSetupType-Distributor", QUICK_SETUP),
    ("AWSQuickSetupType-Distributor-CFN-TA", CLOUD_FORMATION),
    ("AWSQuickSetupType-EnableAREX", AUTOMATION),
    ("AWSQuickSetupType-EnableConfigRecording", AUTOMATION),
    ("AWSQuickSetupType-EnableDHMC", AUTOMATION),
    ("AWSQuickSetupType-InstallAndManageCloudWatchAgent", QUICK_SETUP),
    ("AWSQuickSetupType-JITNA", QUICK_SETUP),
    ("AWSQuickSetupType-JITNA-CFN-DA", CLOUD_FORMATION),
    ("AWSQuickSetupType-JITNA-CFN-TA", CLOUD_FORMATION),
    ("AWSQuickSetupType-ManageInstanceProfile", AUTOMATION),
    ("AWSQuickSetupType-PatchPolicy", QUICK_SETUP),
    ("AWSQuickSetupType-PatchPolicy-CFN-MA", CLOUD_FORMATION),
    ("AWSQuickSetupType-PatchPolicy-CFN-TA", CLOUD_FORMATION),
    (
        "AWSQuickSetupType-PropagateJustInTimeNodeAccessPolicies",
        AUTOMATION,
    ),
    ("AWSQuickSetupType-ResourceExplorer", QUICK_SETUP),
    ("AWSQuickSetupType-ResourceExplorer-CFN-TA", CLOUD_FORMATION),
    ("AWSQuickSetupType-SSM", QUICK_SETUP),
    ("AWSQuickSetupType-SSM-CFN-DA", CLOUD_FORMATION),
    ("AWSQuickSetupType-SSM-CFN-TA", CLOUD_FORMATION),
    ("AWSQuickSetupType-SSM-ManageResources", AUTOMATION),
    ("AWSQuickSetupType-SSMChangeMgr", QUICK_SETUP),
    ("AWSQuickSetupType-SSMChangeMgr-CFN-DA", CLOUD_FORMATION),
    ("AWSQuickSetupType-SSMChangeMgr-CFN-TA", CLOUD_FORMATION),
    ("AWSQuickSetupType-SSMHostMgmt", QUICK_SETUP),
    ("AWSQuickSetupType-SSMHostMgmt-CFN-TA", CLOUD_FORMATION),
    ("AWSQuickSetupType-SSMOpsCenter", QUICK_SETUP),
    ("AWSQuickSetupType-SSMOpsCenter-CFN-DA", CLOUD_FORMATION),
    ("AWSQuickSetupType-SSMOpsCenter-CFN-TA", CLOUD_FORMATION),
    ("AWSQuickSetupType-Scheduler", QUICK_SETUP),
    ("AWSQuickSetupType-Scheduler-ApplyInstanceState", AUTOMATION),
    ("AWSQuickSetupType-Scheduler-CFN-TA", CLOUD_FORMATION),
    ("AWSQuickSetupType-Scheduler-ChangeCalendarState", AUTOMATION),
    ("AWSQuickSetupType-SetupJITNAResources", AUTOMATION),
];

/// The upper bound of the modelled `MaxResults` of a document listing
/// (`ListDocumentsRequest$MaxResults`, range 1..50).
const MAX_PAGE_SIZE: i64 = 50;

/// How many pages a walk may take before the test calls the resume token broken: generous,
/// because this family is a few dozen documents and a page holds up to [`MAX_PAGE_SIZE`].
const MAX_PAGES: usize = 50;

/// Every `DocumentIdentifier` the listing narrowed by `filters` reports, keyed by name,
/// walked page by page — so a family larger than one page is still reported whole.
async fn listed(
    router: &MultiServiceRouter,
    case: &str,
    filters: &Value,
) -> BTreeMap<String, Value> {
    let mut reported: BTreeMap<String, Value> = BTreeMap::new();
    let mut token: Option<String> = None;
    for _ in 0..MAX_PAGES {
        let mut body = json!({ "Filters": filters, "MaxResults": MAX_PAGE_SIZE });
        if let Some(token) = &token {
            body["NextToken"] = json!(token);
        }
        let (status, page) = call(router, "ListDocuments", &body).await;
        assert_eq!(
            status, 200,
            "case {case}: ListDocuments {body} must succeed, got {status} {page}"
        );
        for identifier in page["DocumentIdentifiers"]
            .as_array()
            .cloned()
            .unwrap_or_default()
        {
            let name = identifier["Name"].as_str().unwrap_or_default().to_string();
            assert!(
                reported.insert(name.clone(), identifier).is_none(),
                "case {case}: {name} must be reported once by the walk"
            );
        }
        token = page["NextToken"]
            .as_str()
            .filter(|token| !token.is_empty())
            .map(str::to_string);
        if token.is_none() {
            break;
        }
    }
    assert!(
        token.is_none(),
        "case {case}: the walk must end within {MAX_PAGES} pages, got a token after {} \
         documents",
        reported.len()
    );
    reported
}

/// The whole family, reported by a listing narrowed to its name prefix.
async fn family(router: &MultiServiceRouter) -> BTreeMap<String, Value> {
    listed(
        router,
        FAMILY_PREFIX,
        &json!([{ "Key": "Name", "Values": [FAMILY_PREFIX] }]),
    )
    .await
}

/// A reported string list as owned strings, EMPTY for a member the report omits.
fn string_list(identifier: &Value, member: &str) -> Vec<String> {
    identifier[member]
        .as_array()
        .map(|values| {
            values
                .iter()
                .map(|value| value.as_str().unwrap_or_default().to_string())
                .collect()
        })
        .unwrap_or_default()
}

/// The platforms a document of `document_type` is compatible with when its body restricts
/// it to none: every platform the enum lists for a type Systems Manager runs, and none for
/// a template type, which runs nothing
/// (`crate::state::document_platforms::DOCUMENT_TYPES_WITHOUT_PLATFORMS`).
fn expected_platforms(document_type: &str) -> Vec<String> {
    if service_com_amazonaws_ssm_amazonssm::state::document_platforms::DOCUMENT_TYPES_WITHOUT_PLATFORMS
        .contains(&document_type)
    {
        return Vec::new();
    }
    EVERY_PLATFORM
        .iter()
        .map(|platform| (*platform).to_string())
        .collect()
}

/// RULE: the table below classifies every entry of the family the catalogue holds, so an
/// entry added to or renamed in the catalogue cannot go unclassified.
#[test]
fn the_table_classifies_every_entry_of_the_family() {
    let mut held: Vec<&str> = CATALOGUE
        .iter()
        .map(|entry| entry.name)
        .filter(|name| name.starts_with(FAMILY_PREFIX))
        .collect();
    held.sort_unstable();
    let mut classified: Vec<&str> = FAMILY.iter().map(|(name, _)| *name).collect();
    classified.sort_unstable();
    assert_eq!(
        classified, held,
        "the table must name exactly the catalogue entries of the {FAMILY_PREFIX} family"
    );
}

/// RULE: each entry of the family is reported under the `DocumentType` the document IS, and
/// the platforms reported for it follow that type — every platform the enum lists for the
/// runbooks Quick Setup runs, none for the definitions and templates beside them.
#[tokio::test]
async fn each_entry_is_reported_under_the_type_the_document_is() {
    let router = router();
    let reported = family(&router).await;

    for (name, document_type) in FAMILY {
        let identifier = reported
            .get(*name)
            .unwrap_or_else(|| panic!("case {name}: the listing must report {name}"));
        assert_eq!(
            identifier["DocumentType"].as_str(),
            Some(*document_type),
            "case {name}: expected DocumentType {document_type:?}, got {identifier}"
        );
        assert_eq!(
            string_list(identifier, "PlatformTypes"),
            expected_platforms(document_type),
            "case {name}: a document of type {document_type:?} is compatible with {:?}, got \
             {identifier}",
            expected_platforms(document_type)
        );
    }
}

/// RULE: a read of an entry of the family resolves it without a create and agrees with the
/// listing member by member — the type, the schema version its type is published at, the
/// format and the platforms — so the two reads of one document cannot disagree.
#[tokio::test]
async fn a_read_of_each_entry_agrees_with_the_listing() {
    let router = router();
    let reported = family(&router).await;

    for (name, document_type) in FAMILY {
        let identifier = reported
            .get(*name)
            .unwrap_or_else(|| panic!("case {name}: the listing must report {name}"));
        let (status, response) = call(&router, "DescribeDocument", &json!({ "Name": name })).await;
        assert_eq!(
            status, 200,
            "case {name}: DescribeDocument must resolve the entry without a create, got \
             {status} {response}"
        );
        let document = &response["Document"];
        for member in ["Name", "Owner", "DocumentType", "SchemaVersion", "DocumentFormat"] {
            assert_eq!(
                identifier[member], document[member],
                "case {name}: the listing's {member} must be the read's, got {identifier} and \
                 {document}"
            );
        }
        assert_eq!(
            string_list(identifier, "PlatformTypes"),
            string_list(document, "PlatformTypes"),
            "case {name}: the listing's PlatformTypes must be the read's, got {identifier} \
             and {document}"
        );
        // A runbook is published at the schema version Automation runs, which is what both
        // reads report of it; a template type carries no Systems Manager document schema.
        if *document_type == AUTOMATION {
            assert_eq!(
                identifier["SchemaVersion"].as_str(),
                Some("0.3"),
                "case {name}: an Automation runbook is published at schema 0.3, got \
                 {identifier}"
            );
        }
    }
}

/// RULE: a `PlatformTypes` filter selects the documents compatible with the platform it
/// names, which among this family is exactly the runbooks Quick Setup runs — for each of the
/// platforms the enum declares.
#[tokio::test]
async fn a_platform_filter_selects_the_runbooks_of_the_family() {
    let router = router();

    let mut runbooks: Vec<&str> = FAMILY
        .iter()
        .filter(|(_, document_type)| *document_type == AUTOMATION)
        .map(|(name, _)| *name)
        .collect();
    runbooks.sort_unstable();

    for platform in EVERY_PLATFORM {
        let reported = listed(
            &router,
            platform,
            &json!([
                { "Key": "Name", "Values": [FAMILY_PREFIX] },
                { "Key": "PlatformTypes", "Values": [platform] },
            ]),
        )
        .await;
        assert_eq!(
            reported.keys().map(String::as_str).collect::<Vec<&str>>(),
            runbooks,
            "case {platform}: a PlatformTypes filter must report the runbooks of the family"
        );
    }
}

/// RULE: a `DocumentType` filter selects the entries of the family published under the type
/// it names — and a type the family holds none of reports an empty page rather than the
/// family.
#[tokio::test]
async fn a_type_filter_selects_the_entries_published_under_it() {
    let router = router();

    // Every type the family is published under, and one it holds none of.
    let mut types: Vec<&str> = FAMILY.iter().map(|(_, held)| *held).collect();
    types.sort_unstable();
    types.dedup();
    types.push("Session");

    for document_type in types {
        let mut expected: Vec<&str> = FAMILY
            .iter()
            .filter(|(_, held)| *held == document_type)
            .map(|(name, _)| *name)
            .collect();
        expected.sort_unstable();
        let reported = listed(
            &router,
            document_type,
            &json!([
                { "Key": "Name", "Values": [FAMILY_PREFIX] },
                { "Key": "DocumentType", "Values": [document_type] },
            ]),
        )
        .await;
        assert_eq!(
            reported.keys().map(String::as_str).collect::<Vec<&str>>(),
            expected,
            "case {document_type}: a DocumentType filter must report the entries of that type"
        );
    }
}
