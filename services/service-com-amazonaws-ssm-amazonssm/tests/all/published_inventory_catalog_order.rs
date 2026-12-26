// SPDX-License-Identifier: CC0-1.0

//! The ORDER and the content of the inventory catalog `GetInventorySchema` discovers, read the
//! way a client reads it.
//!
//! RULE under test: **`GetInventorySchema` "return[s] a list of inventory type names for the
//! account, or … a list of attribute names for a specific Inventory item type"
//! (`smithy_query(query="operation", operation="GetInventorySchema")`), so it reports one
//! `InventoryItemSchema` per type Systems Manager publishes, in the order the published
//! catalog states them — which is a fact of that catalog and NOT a sort of the type names —
//! each with that type's own published attribute list, schema version and per-attribute data
//! type, the account's own `Custom:` types following the published ones.**
//!
//! So a read is positional: the Nth entry a client reads is the Nth type the catalog
//! publishes, with every attribute of it, which is what a client composing an inventory query
//! or validating an item of a type against its attributes resolves.
//!
//! Every case goes through the front door a client uses — the shared harness in
//! `all/parameter_store.rs` dispatches `POST /` with `X-Amz-Target: AmazonSSM.<Operation>`
//! through the router; nothing reaches into the state struct.
//!
//! The rows differ along what the rule generalises over: both type families whose published
//! position is out of type-name order, types the issue's reproduction never named beside the
//! one it did, the largest and the smallest published attribute lists, both wire data types,
//! and the narrowed read of each type beside the whole-catalog walk.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::parameter_store::{call, router};

/// The inventory types Systems Manager publishes, in the order the published catalog states
/// them, written out here independently of the service.
///
/// Source: AWS's published inventory catalog — the five names the model's own doc gives
/// (`smithy_query(query="doc", shape="InventoryItemSchema", member="TypeName")`: "Default
/// inventory item types include the following: AWS:AWSComponent, AWS:Application,
/// AWS:InstanceInformation, AWS:Network, and AWS:WindowsUpdate") and the rest of the catalog
/// the AWS Systems Manager User Guide tabulates under "Metadata collected by Systems Manager
/// Inventory", in the order Systems Manager publishes them: the patch ROLL-UP before the
/// per-patch records, which is not where a sort of the names would put it.
const PUBLISHED_CATALOG: [&str; 15] = [
    "AWS:AWSComponent",
    "AWS:Application",
    "AWS:ComplianceItem",
    "AWS:File",
    "AWS:InstanceDetailedInformation",
    "AWS:InstanceInformation",
    "AWS:Network",
    "AWS:PatchSummary",
    "AWS:PatchCompliance",
    "AWS:ResourceGroup",
    "AWS:Service",
    "AWS:Tag",
    "AWS:WindowsRegistry",
    "AWS:WindowsRole",
    "AWS:WindowsUpdate",
];

/// The two wire data types an attribute is reported with, in the uppercase form the service
/// puts on the wire.
const STRING: &str = "STRING";
const NUMBER: &str = "NUMBER";

/// The `Schemas` a `GetInventorySchema` read reports, asserting it was served.
async fn schemas(router: &MultiServiceRouter, case: &str, body: &Value) -> Vec<Value> {
    let (status, reported) = call(router, "GetInventorySchema", body).await;
    assert_eq!(
        status, 200,
        "case {case:?}: GetInventorySchema {body} must be served, got {status} with {reported}"
    );
    reported["Schemas"]
        .as_array()
        .cloned()
        .unwrap_or_else(|| panic!("case {case:?}: a schema read reports Schemas, got {reported}"))
}

/// The type names a read reports, in the order it reports them.
fn type_names(schemas: &[Value]) -> Vec<String> {
    schemas
        .iter()
        .map(|schema| schema["TypeName"].as_str().unwrap_or_default().to_string())
        .collect()
}

/// The `(Name, DataType)` pairs one reported schema carries, in order.
fn attributes(case: &str, schema: &Value) -> Vec<(String, String)> {
    schema["Attributes"]
        .as_array()
        .unwrap_or_else(|| panic!("case {case:?}: a schema carries Attributes, got {schema}"))
        .iter()
        .map(|attribute| {
            (
                attribute["Name"].as_str().unwrap_or_default().to_string(),
                attribute["DataType"]
                    .as_str()
                    .unwrap_or_default()
                    .to_string(),
            )
        })
        .collect()
}

/// RULE: the whole-catalog read reports every published type ONCE, at the position the
/// published catalog gives it — so the two families the catalog publishes out of type-name
/// order are reported out of type-name order too, and a client reading the Nth entry reads the
/// Nth published type.
#[tokio::test]
async fn a_schema_read_reports_the_published_types_in_the_catalogs_own_order() {
    let router = router();
    let case = "the whole catalog";
    let reported = type_names(&schemas(&router, case, &json!({})).await);

    assert_eq!(
        reported,
        PUBLISHED_CATALOG.map(String::from).to_vec(),
        "case {case:?}: expected the published catalog in its own order, got {reported:?}"
    );

    // The guard that the order is the catalog's rather than a sort of the names: the pair
    // the catalog publishes with the alphabetically later name first.
    let (first, second) = ("AWS:PatchSummary", "AWS:PatchCompliance");
    let at = |name: &str| {
        reported
            .iter()
            .position(|held| held == name)
            .unwrap_or_else(|| panic!("case {name}: the catalog publishes it, got {reported:?}"))
    };
    assert!(
        at(first) < at(second) && first > second,
        "case {first:?} before {second:?}: the published order is the catalog's own, not a \
         sort of the names, got {reported:?}"
    );
}

/// RULE: each published type carries ITS OWN attribute list, schema version and per-attribute
/// data type — a count attribute is reported as a number and every other attribute as text —
/// and the read a client narrows to one type reports exactly what the catalog walk does for
/// it.
#[tokio::test]
async fn each_published_type_carries_its_own_attributes_and_data_types() {
    /// One row: a published type, the position the catalog gives it, the schema version it is
    /// published at, its attributes in order, and the ones of them reported as numbers.
    struct Row {
        type_name: &'static str,
        position: usize,
        version: &'static str,
        attributes: &'static [&'static str],
        numeric: &'static [&'static str],
    }

    // Source for each list: the AWS Systems Manager User Guide's "Metadata collected by Systems
    // Manager Inventory" table for that type. The patch roll-up reports the node's patch state
    // (`smithy_query(query="shape", shape="InstancePatchState")`, every member but the node id
    // the item is already about, the operation under the OperationType name), beside the
    // execution that produced it, the severity the baseline treats as non-compliant and whether
    // the node's operating system has reached the end of its vendor support; its counters are
    // the attributes reported as numbers.
    let rows = [
        Row {
            type_name: "AWS:PatchSummary",
            position: 7,
            version: "1.0",
            attributes: &[
                "PatchGroup",
                "BaselineId",
                "SnapshotId",
                "OwnerInformation",
                "InstalledCount",
                "InstalledPendingRebootCount",
                "InstalledOtherCount",
                "InstalledRejectedCount",
                "NotApplicableCount",
                "UnreportedNotApplicableCount",
                "MissingCount",
                "FailedCount",
                "AvailableSecurityUpdateCount",
                "OperationType",
                "OperationStartTime",
                "OperationEndTime",
                "InstallOverrideList",
                "RebootOption",
                "LastNoRebootInstallOperationTime",
                "ExecutionId",
                "NonCompliantSeverity",
                "SecurityNonCompliantCount",
                "CriticalNonCompliantCount",
                "OtherNonCompliantCount",
                "OperatingSystemEndOfLife",
            ],
            numeric: &[
                "InstalledCount",
                "InstalledPendingRebootCount",
                "InstalledOtherCount",
                "InstalledRejectedCount",
                "NotApplicableCount",
                "UnreportedNotApplicableCount",
                "MissingCount",
                "FailedCount",
                "AvailableSecurityUpdateCount",
                "SecurityNonCompliantCount",
                "CriticalNonCompliantCount",
                "OtherNonCompliantCount",
            ],
        },
        // The per-patch records the roll-up is published beside, which a sort of the names
        // would put before it.
        Row {
            type_name: "AWS:PatchCompliance",
            position: 8,
            version: "1.0",
            attributes: &[
                "Title",
                "KBId",
                "Classification",
                "Severity",
                "State",
                "InstalledTime",
            ],
            numeric: &[],
        },
        // The Windows pair, published registry-first with the role inventory after it.
        Row {
            type_name: "AWS:WindowsRegistry",
            position: 12,
            version: "1.0",
            attributes: &["KeyPath", "ValueName", "ValueType", "Value"],
            numeric: &[],
        },
        Row {
            type_name: "AWS:WindowsRole",
            position: 13,
            version: "1.0",
            attributes: &[
                "Name",
                "DisplayName",
                "Path",
                "FeatureType",
                "DependsOn",
                "Description",
                "Installed",
                "InstalledState",
                "SubFeatures",
                "ServerComponentDescriptor",
                "Parent",
            ],
            numeric: &[],
        },
        // Types the issue's reproduction never named: the processor detail, whose counts and
        // clock speed are numbers, and the smallest published list of all.
        Row {
            type_name: "AWS:InstanceDetailedInformation",
            position: 4,
            version: "1.0",
            attributes: &[
                "CPUModel",
                "CPUCores",
                "CPUs",
                "CPUSpeedMHz",
                "CPUSockets",
                "CPUHyperThreadEnabled",
                "OSServicePack",
                "KernelVersion",
            ],
            numeric: &["CPUCores", "CPUs", "CPUSpeedMHz", "CPUSockets"],
        },
        Row {
            type_name: "AWS:Tag",
            position: 11,
            version: "1.0",
            attributes: &["Key", "Value"],
            numeric: &[],
        },
    ];

    let router = router();
    let catalog = schemas(&router, "the whole catalog", &json!({})).await;

    for row in rows {
        let case = row.type_name;
        let expected: Vec<(String, String)> = row
            .attributes
            .iter()
            .map(|name| {
                let data_type = if row.numeric.contains(name) {
                    NUMBER
                } else {
                    STRING
                };
                ((*name).to_string(), data_type.to_string())
            })
            .collect();

        let walked = catalog.get(row.position).unwrap_or_else(|| {
            panic!(
                "case {case}: the catalog publishes {} entries, so position {} is one of them",
                PUBLISHED_CATALOG.len(),
                row.position
            )
        });
        assert_eq!(
            (
                walked["TypeName"].as_str(),
                walked["Version"].as_str(),
                attributes(case, walked)
            ),
            (Some(row.type_name), Some(row.version), expected.clone()),
            "case {case}: expected the published schema at position {}, got {walked}",
            row.position
        );

        let narrowed = schemas(&router, case, &json!({ "TypeName": case })).await;
        assert_eq!(
            narrowed.len(),
            1,
            "case {case}: a read naming one type reports that one schema, got {narrowed:?}"
        );
        assert_eq!(
            (
                narrowed[0]["Version"].as_str(),
                attributes(case, &narrowed[0])
            ),
            (Some(row.version), expected),
            "case {case}: the narrowed read reports what the catalog walk does, got {}",
            narrowed[0]
        );
    }
}
