// SPDX-License-Identifier: CC0-1.0

//! The per-domain data-node ceiling `DescribeElasticsearchInstanceTypeLimits` publishes for
//! the data role, driven as real restJson1 requests through the router.
//!
//! The rule under test: the `MaximumInstanceCount` the data role publishes is the service's
//! per-domain data-node quota for the hardware CLASS the request names — the quota caps the
//! burstable class separately and far lower than every other class — so the figure is the
//! class's and neither the size's inside that class nor the engine release's, which decides
//! only whether the pairing is offered at all.
//!
//! The rows span what the rule generalises over: every instance type this surface admits, at
//! every size each family is offered in, asked on several releases of both engine lines, so
//! the class a type belongs to is the only thing the published ceiling varies with. The roles
//! a type does not serve publish nothing, and the master quorum's own range is asserted
//! beside the data ceiling so a class-wide figure is not read as one handed to every role.
//!
//! The modelled surface each assertion is about:
//!
//! ```text
//! smithy_query(query="operation",operation="DescribeElasticsearchInstanceTypeLimits",model_path="services/service-com-amazonaws-elasticsearchservice-amazonelasticsearchservice2015/smithy-model/com-amazonaws-elasticsearchservice-amazonelasticsearchservice2015.json")
//! smithy_query(query="shape",shape="ESPartitionInstanceType,Limits,InstanceLimits,InstanceCountLimits",model_path="services/service-com-amazonaws-elasticsearchservice-amazonelasticsearchservice2015/smithy-model/com-amazonaws-elasticsearchservice-amazonelasticsearchservice2015.json")
//! ```

use serde_json::Value;
use service_com_amazonaws_elasticsearchservice_amazonelasticsearchservice2015::ops::types::E_S_PARTITION_INSTANCE_TYPE_VALUES;
use service_com_amazonaws_elasticsearchservice_amazonelasticsearchservice2015::state as es;
use smithy_server_runtime::MultiServiceRouter;

use crate::harness::{router, Answer};
// The read itself, the Region it is signed for and the role keys come from the sibling that
// publishes them ([`super::instance_type_limits`]), so this suite adds no second copy.
use super::instance_type_limits::{limits as limits_read, ROLE_DATA, ROLE_MASTER};

/// This suite's OWN statement of the per-domain data-node quota, restated here rather than
/// imported from the service so that changing the service's figure fails this suite instead
/// of being asserted against itself: a domain runs up to eighty data nodes.
const DATA_NODE_QUOTA: i64 = 80;

/// The same quota for the BURSTABLE class, which the service caps separately: a burstable
/// domain runs up to ten data nodes.
const BURSTABLE_DATA_NODE_QUOTA: i64 = 10;

/// The fewest data nodes a domain runs: one node is a whole domain.
const DATA_NODE_FLOOR: i64 = 1;

/// A dedicated master quorum's published range, which is the ROLE's and not the class's.
const MASTER_RANGE: (i64, i64) = (2, 5);

/// The instance families the service's burstable class is made of, named here by this suite
/// so the class membership an assertion uses is not read off the code under test. Source for
/// the families and the sizes each is offered in:
/// `smithy_query(query="shape",shape="ESPartitionInstanceType")`.
const BURSTABLE_FAMILIES: [&str; 3] = ["t2", "t3", "t4g"];

/// The releases the whole admitted value set is asked on: two of the Elasticsearch line and
/// one of the OpenSearch line under each of the two prefixes this surface's
/// `ElasticsearchVersionString` pattern admits for it. Asking one pairing on several
/// releases is what holds the published ceiling to the class rather than to the release.
const RELEASES: [&str; 5] = ["2.3", "5.6", "7.10", "OpenSearch_1.3", "OS_2.3"];

/// The family token of an instance type: the leading `<family>` of
/// `<family>.<size>.elasticsearch`.
fn family(instance_type: &str) -> &str {
    instance_type.split('.').next().unwrap_or(instance_type)
}

/// The ceiling the data role publishes for the class `instance_type` belongs to.
fn published_ceiling(instance_type: &str) -> i64 {
    if BURSTABLE_FAMILIES.contains(&family(instance_type)) {
        BURSTABLE_DATA_NODE_QUOTA
    } else {
        DATA_NODE_QUOTA
    }
}

/// Whether `version` offers `instance_type` at all — an unoffered pairing has no limits to
/// publish, and that refusal is [`super::instance_type_limits`]'s own rule.
fn offered(version: &str, instance_type: &str) -> bool {
    es::catalog_engine_version(version)
        .is_some_and(|release| es::offers_instance_type(release, instance_type))
}

/// The limits read for one pairing, through the sibling's reader.
async fn limits(router: &MultiServiceRouter, version: &str, instance_type: &str) -> Answer {
    limits_read(router, version, instance_type, None).await
}

/// One role's published instance-count range, or `None` for a role the type does not serve.
fn counts(answer: &Answer, role: &str, case: &str) -> Option<(i64, i64)> {
    let block = answer
        .body
        .pointer(&format!(
            "/LimitsByRole/{role}/InstanceLimits/InstanceCountLimits"
        ))?
        .clone();
    let minimum = block
        .pointer("/MinimumInstanceCount")
        .and_then(Value::as_i64)
        .unwrap_or_else(|| panic!("case {case}: expected a MinimumInstanceCount, got {block}"));
    let maximum = block
        .pointer("/MaximumInstanceCount")
        .and_then(Value::as_i64)
        .unwrap_or_else(|| panic!("case {case}: expected a MaximumInstanceCount, got {block}"));
    Some((minimum, maximum))
}

/// RULE: for every instance type this surface admits, on every release that offers it, the
/// data role's published range runs from one node to the per-domain data-node quota of the
/// type's CLASS — the burstable class's own figure for a burstable family, the quota's figure
/// for every other — while the master quorum publishes its own range whatever the class.
#[tokio::test]
async fn the_data_ceiling_is_the_classes_published_node_quota() {
    let router = router();

    let mut asked_burstable = 0;
    let mut asked_standard = 0;
    for instance_type in E_S_PARTITION_INSTANCE_TYPE_VALUES {
        for version in RELEASES {
            if !offered(version, instance_type) {
                continue;
            }
            let case = format!("{version} {instance_type}");
            let answer = limits(&router, version, instance_type).await;
            assert_eq!(
                answer.status, 200,
                "case {case}: an offered pairing publishes limits, got {} {}",
                answer.status, answer.body
            );

            // A type of the warm tier serves no data role at all, so it publishes no data
            // block to hold to the quota; the roles a type serves are
            // [`super::instance_type_limits`]'s rule.
            if let Some(published) = counts(&answer, ROLE_DATA, &case) {
                let expected = (DATA_NODE_FLOOR, published_ceiling(instance_type));
                assert_eq!(
                    published, expected,
                    "case {case}: expected the data role's published count range, got \
                     {published:?}"
                );
                if BURSTABLE_FAMILIES.contains(&family(instance_type)) {
                    asked_burstable += 1;
                } else {
                    asked_standard += 1;
                }
            }
            if let Some(published) = counts(&answer, ROLE_MASTER, &case) {
                assert_eq!(
                    published, MASTER_RANGE,
                    "case {case}: expected the master quorum's own range, got {published:?}"
                );
            }
        }
    }

    // Both classes were actually exercised, so the table cannot pass by asking about none of
    // one of them.
    assert!(
        asked_burstable > 0 && asked_standard > 0,
        "case \"the two classes\": expected pairings of both classes to be asked about, got \
         {asked_burstable} burstable and {asked_standard} other"
    );
}

/// RULE, the other half: the ceiling belongs to the CLASS, so every size of every burstable
/// family publishes the same figure, it is below what every other class publishes, and it is
/// the same on each release that offers the pairing.
#[tokio::test]
async fn the_ceiling_is_the_classes_and_not_one_sizes_or_one_releases() {
    let router = router();

    let burstable: Vec<&&str> = E_S_PARTITION_INSTANCE_TYPE_VALUES
        .iter()
        .filter(|instance_type| BURSTABLE_FAMILIES.contains(&family(instance_type)))
        .collect();
    assert!(
        burstable.len() > 1,
        "case \"the burstable class\": expected several sizes of the class, got {burstable:?}"
    );

    let mut seen: Vec<(String, i64)> = Vec::new();
    for instance_type in burstable {
        for version in RELEASES {
            if !offered(version, instance_type) {
                continue;
            }
            let case = format!("{version} {instance_type}");
            let answer = limits(&router, version, instance_type).await;
            let published = counts(&answer, ROLE_DATA, &case).unwrap_or_else(|| {
                panic!("case {case}: a burstable type serves the data role, got {}", answer.body)
            });
            seen.push((case, published.1));
        }
    }

    for (case, ceiling) in &seen {
        assert_eq!(
            *ceiling, BURSTABLE_DATA_NODE_QUOTA,
            "case {case}: every size of the burstable class publishes one ceiling, got {ceiling}"
        );
        assert!(
            *ceiling < DATA_NODE_QUOTA,
            "case {case}: the burstable ceiling is below every other class's, got {ceiling} and \
             {DATA_NODE_QUOTA}"
        );
    }
    assert!(
        seen.len() > 2,
        "case \"the burstable class\": expected several pairings to be asked about, got {seen:?}"
    );
}

/// RULE: the published ceiling is reference data — this read reports it and changes nothing —
/// so the same pairing publishes the same figure however often it is asked, and asking about
/// another class in between moves neither.
#[tokio::test]
async fn the_published_ceiling_is_the_same_on_every_call() {
    let router = router();

    for instance_type in ["t3.small.elasticsearch", "m5.large.elasticsearch"] {
        let case = format!("7.10 {instance_type}");
        let first = limits(&router, "7.10", instance_type).await;
        let _ = limits(&router, "7.10", "t4g.medium.elasticsearch").await;
        let again = limits(&router, "7.10", instance_type).await;
        assert_eq!(
            first.body, again.body,
            "case {case}: expected the same published limits on a second read, got {} and {}",
            first.body, again.body
        );
        let published = counts(&again, ROLE_DATA, &case)
            .unwrap_or_else(|| panic!("case {case}: expected a data role, got {}", again.body));
        assert_eq!(
            published,
            (DATA_NODE_FLOOR, published_ceiling(instance_type)),
            "case {case}: expected the class's published count range, got {published:?}"
        );
    }
}
