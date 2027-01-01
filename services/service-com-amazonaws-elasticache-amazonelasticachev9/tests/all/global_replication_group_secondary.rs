// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for `CreateReplicationGroup` as the SECONDARY of a Global datastore.
//!
//! The rules under test:
//!
//! * `CreateReplicationGroup$GlobalReplicationGroupId` is "the name of the Global datastore"
//!   the new group JOINS: the create is accepted and the group becomes a member of that
//!   datastore in the Region the request was addressed to, so
//!   `DescribeGlobalReplicationGroups` reports it beside the primary and
//!   `DescribeReplicationGroups` reports the datastore and the group's role in it — the two
//!   records cannot disagree, because the membership is one write;
//! * a datastore gains a secondary, so it is no longer `primary-only`: it answers the
//!   transient status while ElastiCache works the association through and the clock settles
//!   it at `available`;
//! * a datastore this account does not hold is the modelled `GlobalReplicationGroupNotFound`
//!   (404), and one that cannot take a change is the modelled state fault — neither leaves a
//!   group that joined nothing behind a 200.
//!
//! The tests are tables: the rows span the Region the secondary is created in, how its own
//! keyspace is partitioned, and each way the request can be wrong, so no single recorded
//! request is what makes them pass.
//!
//! Every assertion goes over the wire through the same router the production emulator
//! mounts, with the shared `harness` request builder and XML reader.

use std::time::{Duration, SystemTime};

use service_com_amazonaws_elasticache_amazonelasticachev9::state;

use crate::harness::{params, poll_until, Emulator, Reply, REGION};

/// A span far longer than any transition this service publishes, for a datastore a row holds
/// in a non-terminal status on purpose — so what the row asserts does not depend on how fast
/// the host runs.
const NEVER_SETTLES: Duration = Duration::from_secs(60 * 60);

/// The role the wire reports for each member of a Global datastore: UPPER case, whatever
/// the member's prose ("Indicates the role of the replication group, primary or secondary")
/// spells them as. Written out here rather than read off the constant the handler carries,
/// so the test pins the wire value.
const PRIMARY_ROLE: &str = "PRIMARY";
const SECONDARY_ROLE: &str = "SECONDARY";

/// The primary the datastore of every row is built around, and the datastore's own suffix.
const PRIMARY: &str = "global-primary";
const SUFFIX: &str = "secondaries";

/// Create one replication group, in `region`, with the pairs a row adds, and let the clock
/// settle it at `available`.
async fn create_settled_group(
    emulator: &Emulator,
    case: &str,
    region: &str,
    id: &str,
    extra: &[(&str, &str)],
) -> Reply {
    let mut pairs = params(&[
        ("ReplicationGroupId", id),
        ("ReplicationGroupDescription", "a global datastore member"),
        ("Engine", state::DEFAULT_ENGINE),
        ("CacheNodeType", "cache.m7g.large"),
    ]);
    pairs.extend(params(extra));
    let created = emulator
        .call_in(region, "CreateReplicationGroup", &pairs)
        .await;
    assert_eq!(
        created.status, 200,
        "case {case:?}: the create must answer 200, got {} {}",
        created.status, created.body
    );
    // The create leaves the group `creating`; the suite waits for the status the clock owes
    // it rather than for a fixed time.
    poll_until(
        emulator,
        region,
        case,
        &format!("the replication group {id} settling at available"),
        "DescribeReplicationGroups",
        &params(&[("ReplicationGroupId", id)]),
        |reply| reply.text("Status") == Some(state::STATUS_AVAILABLE),
    )
    .await;
    created
}

/// Mint the Global datastore every row joins, around a settled primary, and answer the id it
/// is stored under.
async fn create_datastore(emulator: &Emulator, case: &str) -> String {
    create_datastore_with_settings(emulator, case, &[]).await
}

async fn create_datastore_with_settings(
    emulator: &Emulator,
    case: &str,
    settings: &[(&str, &str)],
) -> String {
    create_settled_group(emulator, case, REGION, PRIMARY, settings).await;
    let created = emulator
        .call(
            "CreateGlobalReplicationGroup",
            &params(&[
                ("GlobalReplicationGroupIdSuffix", SUFFIX),
                ("PrimaryReplicationGroupId", PRIMARY),
            ]),
        )
        .await;
    assert_eq!(
        created.status, 200,
        "case {case:?}: the datastore must be creatable, got {} {}",
        created.status, created.body
    );
    let id = created
        .text("GlobalReplicationGroupId")
        .unwrap_or_else(|| panic!("case {case:?}: the create must report the stored id"))
        .to_string();
    // A datastore with only its primary settles at `primary-only`, which is the status it
    // has to be in to take a member — so that is the condition the suite waits for.
    poll_until(
        emulator,
        REGION,
        case,
        &format!("the Global datastore {id} settling"),
        "DescribeGlobalReplicationGroups",
        &params(&[("GlobalReplicationGroupId", id.as_str())]),
        |reply| reply.text("Status") == Some(state::STATUS_PRIMARY_ONLY),
    )
    .await;
    id
}

/// `DescribeReplicationGroups` for one group by id, in `region`.
async fn describe_group(emulator: &Emulator, region: &str, id: &str) -> Reply {
    emulator
        .call_in(
            region,
            "DescribeReplicationGroups",
            &params(&[("ReplicationGroupId", id)]),
        )
        .await
}

/// One row of the secondary table: the case, the Region the secondary is created in, its
/// id, the form pairs it adds, and how many shards its own keyspace is partitioned over.
type SecondaryCase = (
    &'static str,
    &'static str,
    &'static str,
    &'static [(&'static str, &'static str)],
    usize,
);

/// A group created with a Global datastore named joins it as a secondary, and both records
/// report the membership.
#[tokio::test]
async fn a_group_created_with_a_global_datastore_joins_it_as_a_secondary() {
    // The axis: the Region the secondary is created in — a Global datastore replicates
    // across Regions, so the member's own Region is what the datastore reports for it — and
    // how the secondary's own keyspace is partitioned.
    let rows: &[SecondaryCase] = &[
        (
            "a secondary in another Region",
            "us-west-2",
            "secondary-west",
            &[],
            1,
        ),
        (
            "a sharded secondary in a third Region",
            "eu-west-1",
            "secondary-europe",
            &[("NumNodeGroups", "2"), ("ReplicasPerNodeGroup", "1")],
            2,
        ),
        (
            "a secondary in the datastore's own Region",
            REGION,
            "secondary-home",
            &[],
            1,
        ),
    ];

    for (case, region, id, extra, shards) in rows {
        let emulator = Emulator::new();
        let datastore = create_datastore(&emulator, case).await;

        let mut extra_pairs: Vec<(&str, &str)> =
            vec![("GlobalReplicationGroupId", datastore.as_str())];
        extra_pairs.extend(extra.iter().copied());
        let created = create_settled_group(&emulator, case, region, id, &extra_pairs).await;

        // THE RULE: the create is served, and the group it answers with reports the
        // datastore it joined and its role in it.
        assert_eq!(
            (
                created.text("GlobalReplicationGroupId"),
                created.text("GlobalReplicationGroupMemberRole"),
            ),
            (Some(datastore.as_str()), Some(SECONDARY_ROLE)),
            "case {case:?}: expected the create to report the datastore and the secondary \
             role, got {}",
            created.body
        );

        // The group a later read reports is the same one: the membership is persisted.
        let described = describe_group(&emulator, region, id).await;
        assert_eq!(
            (
                described.text("GlobalReplicationGroupId"),
                described.text("GlobalReplicationGroupMemberRole"),
                described.text("Status"),
            ),
            (
                Some(datastore.as_str()),
                Some(SECONDARY_ROLE),
                Some(state::STATUS_AVAILABLE),
            ),
            "case {case:?}: expected a later read to report the membership, got {}",
            described.body
        );
        assert_eq!(
            described.all("NodeGroups/NodeGroup/NodeGroupId").len(),
            *shards,
            "case {case:?}: expected the secondary's own shards, got {}",
            described.body
        );

        // And the datastore reports the member beside its primary, in the Region the
        // secondary was created in, with the datastore no longer primary-only: it settles at
        // `available` once it has a secondary, which is the condition the suite waits for.
        let datastore_read = poll_until(
            &emulator,
            REGION,
            case,
            &format!("the Global datastore {datastore} settling at available"),
            "DescribeGlobalReplicationGroups",
            &params(&[
                ("GlobalReplicationGroupId", datastore.as_str()),
                ("ShowMemberInfo", "true"),
            ]),
            |reply| reply.text("GlobalReplicationGroup/Status") == Some(state::STATUS_AVAILABLE),
        )
        .await;
        assert_eq!(
            datastore_read.status, 200,
            "case {case:?}: expected the datastore to be readable, got {} {}",
            datastore_read.status, datastore_read.body
        );
        assert_eq!(
            datastore_read.all("Members/GlobalReplicationGroupMember/ReplicationGroupId"),
            vec![PRIMARY, id],
            "case {case:?}: expected the primary and the secondary as members, got {}",
            datastore_read.body
        );
        assert_eq!(
            datastore_read.all("Members/GlobalReplicationGroupMember/Role"),
            vec![PRIMARY_ROLE, SECONDARY_ROLE],
            "case {case:?}: expected the two roles, got {}",
            datastore_read.body
        );
        assert_eq!(
            datastore_read.all("Members/GlobalReplicationGroupMember/ReplicationGroupRegion"),
            vec![REGION, *region],
            "case {case:?}: expected each member's own Region, got {}",
            datastore_read.body
        );
        assert_eq!(
            datastore_read.text("GlobalReplicationGroup/Status"),
            Some(state::STATUS_AVAILABLE),
            "case {case:?}: a datastore with a secondary settles at available, got {}",
            datastore_read.body
        );

        // The membership is one write, so the secondary can be taken out of the datastore
        // again — the pair the disassociation clears is the pair the create wrote.
        let disassociated = emulator
            .call(
                "DisassociateGlobalReplicationGroup",
                &params(&[
                    ("GlobalReplicationGroupId", datastore.as_str()),
                    ("ReplicationGroupId", id),
                    ("ReplicationGroupRegion", region),
                ]),
            )
            .await;
        assert_eq!(
            disassociated.status, 200,
            "case {case:?}: expected the secondary to be removable, got {} {}",
            disassociated.status, disassociated.body
        );
    }
}

/// A create naming a Global datastore it cannot join is refused with the datastore's own
/// modelled fault, and no group is stored.
#[tokio::test]
async fn a_create_that_cannot_join_the_named_datastore_is_refused() {
    let emulator = Emulator::new();
    let datastore = create_datastore(&emulator, "the refusal table's datastore").await;

    // Each row: the case, the datastore the request names, the status and the wire code.
    let rows: &[(&str, &str, u16, &str)] = &[
        (
            "a datastore this account does not hold",
            "ldgnf-never-created",
            404,
            "GlobalReplicationGroupNotFoundFault",
        ),
        (
            "a datastore named in another case, which no datastore is stored under",
            "LDGNF-NEVER-CREATED",
            404,
            "GlobalReplicationGroupNotFoundFault",
        ),
        (
            "a datastore busy with a change of its own",
            datastore.as_str(),
            400,
            "InvalidGlobalReplicationGroupState",
        ),
    ];

    for (index, (case, named, status, code)) in rows.iter().enumerate() {
        if *status == 400 {
            // Hold the datastore in the status a change of its own leaves it in, so the row
            // does not depend on how fast the host runs.
            emulator.with_state(|store| {
                let held = store
                    .global_replication_groups
                    .get_mut(&datastore)
                    .unwrap_or_else(|| panic!("case {case:?}: the datastore must be stored"));
                held.status = state::STATUS_MODIFYING.to_string();
                held.pending_status = Some(state::PendingTransition {
                    due: SystemTime::now() + NEVER_SETTLES,
                    status: state::STATUS_AVAILABLE.to_string(),
                });
            });
        }
        let id = format!("refused-secondary-{index}");
        let refused = emulator
            .call(
                "CreateReplicationGroup",
                &params(&[
                    ("ReplicationGroupId", id.as_str()),
                    ("ReplicationGroupDescription", "a group that joins nothing"),
                    ("Engine", state::DEFAULT_ENGINE),
                    ("CacheNodeType", "cache.m7g.large"),
                    ("GlobalReplicationGroupId", named),
                ]),
            )
            .await;
        assert_eq!(
            (refused.status, refused.error_code()),
            (*status, *code),
            "case {case:?}: expected {status} {code}, got {} {}",
            refused.status,
            refused.body
        );
        // Nothing was stored: a refused create leaves no group behind.
        let described = describe_group(&emulator, REGION, &id).await;
        assert_eq!(
            (described.status, described.error_code()),
            (404, "ReplicationGroupNotFoundFault"),
            "case {case:?}: a refused create must store no group, got {} {}",
            described.status,
            described.body
        );
    }
}

/// The regional client may supply MultiAZEnabled while leaving automatic failover
/// and the primary's cache settings to the global datastore. Exercise the wire
/// request without filling those fields in the test helper.
#[tokio::test]
async fn global_secondaries_resolve_omitted_primary_settings_before_regional_validation() {
    for multi_az in [Some("true"), None] {
        let emulator = Emulator::new();
        let case = "inherit a two-node global primary";
        let datastore = create_datastore_with_settings(
            &emulator,
            case,
            &[
                ("NumCacheClusters", "2"),
                ("AutomaticFailoverEnabled", "true"),
                ("MultiAZEnabled", "true"),
                ("EngineVersion", "7.1"),
                ("AtRestEncryptionEnabled", "true"),
                ("TransitEncryptionEnabled", "true"),
                ("TransitEncryptionMode", "required"),
            ],
        )
        .await;
        let region = "us-west-2";
        let id = "secondary-inherits";
        let mut pairs = params(&[
            ("ReplicationGroupId", id),
            (
                "ReplicationGroupDescription",
                "join using inherited settings",
            ),
            ("NumCacheClusters", "2"),
            ("GlobalReplicationGroupId", datastore.as_str()),
        ]);
        if let Some(value) = multi_az {
            pairs.extend(params(&[("MultiAZEnabled", value)]));
        }
        let reply = emulator
            .call_in(region, "CreateReplicationGroup", &pairs)
            .await;
        assert_eq!(reply.status, 200, "join failed: {}", reply.body);
        poll_until(
            &emulator,
            region,
            case,
            "the secondary becoming available",
            "DescribeReplicationGroups",
            &params(&[("ReplicationGroupId", id)]),
            |reply| reply.text("Status") == Some(state::STATUS_AVAILABLE),
        )
        .await;
        let group = describe_group(&emulator, region, id).await;
        for (field, expected) in [
            ("GlobalReplicationGroupMemberRole", SECONDARY_ROLE),
            ("MultiAZ", "enabled"),
            ("AutomaticFailover", "enabled"),
            ("CacheNodeType", "cache.m7g.large"),
            ("AtRestEncryptionEnabled", "true"),
            ("TransitEncryptionEnabled", "true"),
            ("TransitEncryptionMode", "required"),
        ] {
            assert_eq!(group.text(field), Some(expected), "{field}: {}", group.body);
        }
        let nodes = emulator
            .call_in(region, "DescribeCacheClusters", &params(&[]))
            .await;
        assert_eq!(nodes.status, 200, "{}", nodes.body);
        for suffix in ["001", "002"] {
            let node_id = format!("{id}-{suffix}");
            let node = emulator
                .call_in(
                    region,
                    "DescribeCacheClusters",
                    &params(&[("CacheClusterId", &node_id)]),
                )
                .await;
            assert_eq!(node.status, 200, "{}", node.body);
            for (field, expected) in [
                ("EngineVersion", "7.1.0"),
                ("CacheNodeType", "cache.m7g.large"),
                ("AtRestEncryptionEnabled", "true"),
                ("TransitEncryptionEnabled", "true"),
                ("TransitEncryptionMode", "required"),
            ] {
                assert_eq!(node.text(field), Some(expected), "{field}: {}", node.body);
            }
        }
        // An explicit contradiction must still be rejected. Missing and false
        // are different requests, even for the same global datastore.
        let invalid = emulator
            .call_in(
                region,
                "CreateReplicationGroup",
                &params(&[
                    ("ReplicationGroupId", "secondary-contradiction"),
                    (
                        "ReplicationGroupDescription",
                        "explicitly contradictory settings",
                    ),
                    ("NumCacheClusters", "2"),
                    ("GlobalReplicationGroupId", datastore.as_str()),
                    ("MultiAZEnabled", "true"),
                    ("AutomaticFailoverEnabled", "false"),
                ]),
            )
            .await;
        assert_eq!(invalid.status, 400, "{}", invalid.body);
        assert_eq!(invalid.text("Code"), Some("InvalidParameterCombination"));
    }
}

use crate::cache_data_plane::{command, endpoint_of, open_tls_in_vpc, Resp, Session};

async fn tls_endpoint(emulator: &Emulator, group: &Reply, role: &str) -> Session {
    let (address, port) = endpoint_of(
        group,
        &format!("NodeGroup/{role}Endpoint/Address"),
        &format!("NodeGroup/{role}Endpoint/Port"),
        role,
    );
    open_tls_in_vpc(emulator, role, &address, &port).await
}

async fn replicated(reader: &mut Session, expected: Resp) {
    let deadline = tokio::time::Instant::now() + Duration::from_secs(3);
    loop {
        let reply = command("secondary read", reader, &["GET", "dispatch:42"]).await;
        if reply == expected {
            return;
        }
        assert!(
            tokio::time::Instant::now() < deadline,
            "expected {expected:?}, last reply {reply:?}"
        );
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
}

#[tokio::test]
async fn global_secondary_copies_existing_and_new_data_and_stays_read_only_over_tls() {
    let emulator = Emulator::new();
    let case = "regional replication over TLS";
    let global = create_datastore_with_settings(
        &emulator,
        case,
        &[
            ("EngineVersion", "7.1"),
            ("NumCacheClusters", "2"),
            ("MultiAZEnabled", "true"),
            ("AutomaticFailoverEnabled", "true"),
            ("TransitEncryptionEnabled", "true"),
            ("TransitEncryptionMode", "required"),
            ("AtRestEncryptionEnabled", "true"),
        ],
    )
    .await;
    let east = describe_group(&emulator, REGION, PRIMARY).await;
    let mut writer = tls_endpoint(&emulator, &east, "Primary").await;
    let ok = Resp::Status("OK".into());
    let key = "dispatch:42";
    assert_eq!(
        command(case, &mut writer, &["SET", key, "before-join"]).await,
        ok
    );
    let region = "us-west-2";
    let id = "global-replica";
    // A real secondary request omits the primary-only fields. A convenience
    // helper that fills them in would conceal a regression in the join itself.
    let joined = emulator
        .call_in(
            region,
            "CreateReplicationGroup",
            &params(&[
                ("ReplicationGroupId", id),
                (
                    "ReplicationGroupDescription",
                    "read-only replication target",
                ),
                ("NumCacheClusters", "2"),
                ("MultiAZEnabled", "true"),
                ("GlobalReplicationGroupId", global.as_str()),
            ]),
        )
        .await;
    assert_eq!(joined.status, 200, "join failed: {}", joined.body);
    poll_until(
        &emulator,
        region,
        case,
        "secondary ready",
        "DescribeReplicationGroups",
        &params(&[("ReplicationGroupId", id)]),
        |reply| reply.text("Status") == Some(state::STATUS_AVAILABLE),
    )
    .await;
    let west = describe_group(&emulator, region, id).await;
    let mut reader = tls_endpoint(&emulator, &west, "Reader").await;
    let mut regional_primary = tls_endpoint(&emulator, &west, "Primary").await;
    replicated(&mut reader, Resp::Bulk("before-join".into())).await;
    let marker = format!("replicated-{global}");
    assert_eq!(command(case, &mut writer, &["SET", key, &marker]).await, ok);
    let current = Resp::Bulk(marker.clone());
    replicated(&mut reader, current.clone()).await;
    for client in [&mut reader, &mut regional_primary] {
        assert_eq!(
            command(case, client, &["SET", key, "refused"])
                .await
                .error_code(),
            Some("READONLY")
        );
        assert_eq!(command(case, client, &["GET", key]).await, current);
    }
    assert_eq!(command(case, &mut writer, &["GET", key]).await, current);
    assert_eq!(
        command(case, &mut writer, &["DEL", key]).await,
        Resp::Integer(1)
    );
    replicated(&mut reader, Resp::Nil).await;
    poll_until(
        &emulator,
        REGION,
        case,
        "both global members available",
        "DescribeGlobalReplicationGroups",
        &params(&[
            ("GlobalReplicationGroupId", &global),
            ("ShowMemberInfo", "true"),
        ]),
        |reply| reply.text("GlobalReplicationGroup/Status") == Some(state::STATUS_AVAILABLE),
    )
    .await;
    let detached = emulator
        .call(
            "DisassociateGlobalReplicationGroup",
            &params(&[
                ("GlobalReplicationGroupId", &global),
                ("ReplicationGroupId", id),
                ("ReplicationGroupRegion", region),
            ]),
        )
        .await;
    assert_eq!(detached.status, 200, "{}", detached.body);
    assert_eq!(
        command(case, &mut regional_primary, &["SET", key, "independent"]).await,
        ok
    );
    assert_eq!(
        command(case, &mut writer, &["SET", key, "east-only"]).await,
        ok
    );
    tokio::time::sleep(Duration::from_millis(125)).await;
    assert_eq!(
        command(case, &mut reader, &["GET", key]).await,
        Resp::Bulk("independent".into())
    );
    assert_eq!(
        command(case, &mut writer, &["GET", key]).await,
        Resp::Bulk("east-only".into())
    );
}
