// SPDX-License-Identifier: CC0-1.0

//! Which instance types a launch may enable Amazon Web Services Nitro Enclaves on, driven over
//! the wire the service actually speaks: `ec2Query` — an `application/x-www-form-urlencoded`
//! POST whose body carries `Action=RunInstances`, answered with XML (README.md / OPERATIONS.md
//! "Wire protocol").
//!
//! RULE: an enclave is an isolated environment the Nitro hypervisor carves out of the instance's
//! OWN vCPUs and memory, so a launch that asks for one (`EnclaveOptions.Enabled`) is admitted
//! only on an instance type whose catalog row reports `NitroEnclavesSupport` `supported`
//! (`DescribeInstanceTypes`); on any other type the launch is refused with EC2's own code and
//! sentence and NOTHING is created. A launch that asks for no enclave is admitted on every type.
//!
//! The rows are read off the catalog rather than written down here: for each case the type's own
//! `nitroEnclavesSupport` is read through `DescribeInstanceTypes` — the operation that owns that
//! fact — and the launch's outcome is asserted against it. They span both answers of that
//! catalog (`supported` and `unsupported`), the kinds of type that reach each answer (a burstable
//! type, types with too few vCPUs to carve an enclave out of, and types with enough), and both
//! settings of `EnclaveOptions.Enabled` on each.

use ec2::state::{ENCLAVE_NOT_SUPPORTED_CODE, ImageSpec};
use service_com_amazonaws_ec2_amazonec2 as ec2;
use smithy_server_runtime::MultiServiceRouter;

use super::ec2_query::{call, element, error_code, error_message, indexed};
use super::wire::{Param, child_text, document, param, set_items};

/// The Region every call here is signed for.
const REGION: &str = "us-west-2";

/// The `NitroEnclavesSupport` value a type that offers an enclave reports — the member of that
/// catalog (`smithy_query(query="shape",shape="NitroEnclavesSupport")`) whose other member is
/// `unsupported`.
const SUPPORTED: &str = "supported";

/// The instance types the rows are driven over: one per kind of type that reaches each answer of
/// the catalog — a burstable type, types with too few vCPUs to carve an enclave out of, and types
/// with enough. Which answer each reaches is NOT written down: it is read off
/// `DescribeInstanceTypes` per row.
const TYPES: [&str; 5] = [
    "t3.micro",
    "c5.large",
    "m5.large",
    "m5.8xlarge",
    "c5.xlarge",
];

/// The `nitroEnclavesSupport` `DescribeInstanceTypes` reports for `instance_type`.
async fn published_support(router: &MultiServiceRouter, instance_type: &str) -> String {
    let (status, body) = call(
        router,
        REGION,
        "DescribeInstanceTypes",
        &indexed("InstanceType", &[instance_type]),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {instance_type:?}: DescribeInstanceTypes must answer, got {status} with body {body}"
    );
    let parsed = document(instance_type, &body);
    let items = set_items(parsed.root_element(), "instanceTypeSet");
    assert_eq!(
        items.len(),
        1,
        "case {instance_type:?}: expected exactly one catalog row, got {} in {body}",
        items.len()
    );
    child_text(items[0], "nitroEnclavesSupport").unwrap_or_else(|| {
        panic!("case {instance_type:?}: the catalog row must report nitroEnclavesSupport: {body}")
    })
}

/// One launch of `instance_type` from `image_id`, with `EnclaveOptions.Enabled` set to `enabled`
/// where the row asks for it at all.
async fn launch(
    router: &MultiServiceRouter,
    image_id: &str,
    instance_type: &str,
    enabled: Option<bool>,
) -> (u16, String) {
    let mut params: Vec<Param> = vec![
        param("ImageId", image_id),
        param("InstanceType", instance_type),
        param("MinCount", "1"),
        param("MaxCount", "1"),
    ];
    if let Some(enabled) = enabled {
        params.push(param(
            "EnclaveOptions.Enabled",
            if enabled { "true" } else { "false" },
        ));
    }
    call(router, REGION, "RunInstances", &params).await
}

/// Every instance id `DescribeInstances` reports, which is what "nothing was created" is read
/// back through.
async fn launched_instances(router: &MultiServiceRouter) -> Vec<String> {
    let (status, body) = call(router, REGION, "DescribeInstances", &[]).await;
    assert_eq!(
        status, 200,
        "DescribeInstances must answer, got {status} with body {body}"
    );
    let mut ids = super::ec2_query::elements(&body, "instanceId");
    ids.sort();
    ids.dedup();
    ids
}

/// The rule, over each type of the catalog and both settings of the member.
#[tokio::test]
async fn an_enclave_is_admitted_only_on_a_type_whose_catalog_row_offers_one() {
    let (router, engine) = super::ec2_query::emulator();
    let image_id = {
        let store = engine.state::<ec2::state::ComAmazonawsEc2Amazonec2State>();
        let mut guard = store.lock();
        guard.insert_image(ImageSpec {
            name: "al2023-ami-2023.6.20241111.0-kernel-6.1-x86_64".to_string(),
            ..ImageSpec::default()
        })
    };

    // Both answers of the catalog have to be covered by the rows, or the table would only be
    // proving one half of the rule.
    let mut seen_supported = false;
    let mut seen_unsupported = false;

    for instance_type in TYPES {
        let support = published_support(&router, instance_type).await;
        let offers_an_enclave = support == SUPPORTED;
        seen_supported |= offers_an_enclave;
        seen_unsupported |= !offers_an_enclave;

        // A launch that asks for NO enclave is admitted whatever the type reports.
        for enabled in [None, Some(false)] {
            let case = format!("{instance_type} ({support}), EnclaveOptions.Enabled {enabled:?}");
            let (status, body) = launch(&router, &image_id, instance_type, enabled).await;
            assert_eq!(
                status, 200,
                "case {case:?}: a launch asking for no enclave is admitted, got {status} with \
                 body {body}"
            );
            assert!(
                element(&body, "instanceId").is_some(),
                "case {case:?}: the launch must report the instance it made: {body}"
            );
        }

        let before = launched_instances(&router).await;
        let case = format!("{instance_type} ({support}), EnclaveOptions.Enabled Some(true)");
        let (status, body) = launch(&router, &image_id, instance_type, Some(true)).await;
        if offers_an_enclave {
            assert_eq!(
                status, 200,
                "case {case:?}: the catalog offers an enclave on this type, got {status} with \
                 body {body}"
            );
            assert!(
                element(&body, "instanceId").is_some(),
                "case {case:?}: the launch must report the instance it made: {body}"
            );
            continue;
        }
        assert_eq!(
            status, 400,
            "case {case:?}: the catalog offers no enclave on this type, got {status} with body \
             {body}"
        );
        let code = error_code(&body);
        assert_eq!(
            code, ENCLAVE_NOT_SUPPORTED_CODE,
            "case {case:?}: expected {ENCLAVE_NOT_SUPPORTED_CODE:?}, got {code:?}"
        );
        let message = error_message(&body);
        // AWS's own sentence for this refusal, written out here rather than read off the
        // service, so the suite pins the wording instead of echoing it.
        let expected = format!(
            "You cannot enable Nitro Enclaves for \"{instance_type}\" instance types. Specify a \
             supported instance type and try again."
        );
        assert_eq!(
            message, expected,
            "case {case:?}: expected {expected:?}, got {message:?}"
        );
        let after = launched_instances(&router).await;
        assert_eq!(
            after, before,
            "case {case:?}: the refusal must create nothing, so the account still holds \
             {before:?}, got {after:?}"
        );
    }

    assert!(
        seen_supported && seen_unsupported,
        "the rows must cover both answers of the catalog, saw supported={seen_supported} \
         unsupported={seen_unsupported}"
    );
}
