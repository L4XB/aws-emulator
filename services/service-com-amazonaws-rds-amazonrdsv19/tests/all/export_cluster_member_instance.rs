// SPDX-License-Identifier: CC0-1.0

//! Whether `StartExportTask` can read a DB CLUSTER source at all: the member DB instance the
//! cluster is read THROUGH.
//!
//! RULE under test: an export whose `SourceArn` names a DB CLUSTER reads that cluster where it
//! stands, through one of its member DB instances, so a cluster whose `DBClusterMembers` is
//! empty is a source in a state no export can read — the modelled `InvalidExportSourceState`
//! (HTTP 400), carrying the sentence that states THAT condition with the cluster's own ARN as
//! its only variable part. It is decided as the source resolves, so it is answered ahead of
//! anything the destination bucket, the export role or the grant on the encryption key would be
//! reported for, each of which the request DID supply. The same request is SERVED once the
//! cluster holds a member, and a source that carries its own COPY of the data — a DB snapshot or
//! a DB cluster snapshot — is read through no instance at all, so it is exported whatever
//! members its cluster holds.
//!
//! The rows differ along what the rule generalises over: the ENGINE family of the cluster
//! (Aurora MySQL and Aurora PostgreSQL), how MANY members it gains, the destination prefix given
//! and omitted, the SPELLING the request names its encryption key by (the key id and the key
//! ARN of the same enabled customer-managed key, two of the forms `KmsKeyId` publishes — a key
//! this account holds enabled is accessible under either, so neither row is refused for the
//! key), and — for the ordering half — which OTHER input of the same request is also broken (a
//! role this account's IAM holds nothing under, a destination the object store holds nothing
//! under, a destination name no bucket can carry, and all three at once). The controls keep the
//! neighbouring rules where they are: once the member exists, each of those requests is refused
//! for the parameter that is now the broken one, and the cluster's own snapshot exports from the
//! very cluster whose own ARN is refused.
//!
//! Sources: `smithy_query(query="operation", operation="StartExportTask")` for the faults, their
//! HTTP statuses and their awsQuery codes, and
//! `smithy_query(query="doc", shape="StartExportTaskMessage", member="SourceArn")` for what the
//! member names.
//!
//! Every call goes over the wire as a real awsQuery form POST, with Amazon S3, IAM and KMS
//! mounted beside this service on ONE engine exactly as the assembled router mounts them, so the
//! key is one KMS really holds, the role one IAM really holds and the destination one Amazon S3
//! really holds. Every wait is on the CONDITION the next step needs, looked at again until it
//! holds, so no outcome here depends on how fast the host runs.

use service_com_amazonaws_rds_amazonrdsv19::state as st;
use smithy_server_runtime::MultiServiceRouter;

use crate::db_instances::{call, expect_error, expect_ok, subtrees, text, texts, REGION};
use crate::lifecycle_poll_loops::poll_until;
use crate::rds_s3_integration::{create_bucket, emulator, export_role_policy, kms, role};

/// The canonical account id every generated emulator presents.
const ACCOUNT: &str = "000000000000";

/// The master user every cluster below is created with, and its password — test credentials, and
/// the only place in this suite they appear.
const MASTER_USER: &str = "emuadmin";
const MASTER_PASSWORD: &str = "emu-Secret-99";

/// The DB instance class a member of an Aurora cluster is created with.
const MEMBER_CLASS: &str = "db.r6g.large";

/// `[(name, value.to_string()), ..]` — the query parameters of one call.
macro_rules! params {
    ($($name:expr => $value:expr),* $(,)?) => {
        [$(($name, $value.to_string())),*]
    };
}

/// The sentence `InvalidExportSourceStateFault` carries for a cluster that holds no member DB
/// instance, spelled out here so this table pins the wording rather than the code under test:
/// the fixed text is `The source cluster ` and
/// ` can't be exported because it doesn't have an instance.`, and the cluster's ARN is the only
/// variable part.
fn without_an_instance(cluster_arn: &str) -> String {
    format!("The source cluster {cluster_arn} can't be exported because it doesn't have an instance.")
}

/// The sentence the export's key fault carries where its GRANT could not be created at all,
/// because the `IamRoleArn` resolves to no role of this account — the answer the ordering rows
/// earn once their source can be read.
fn grant_not_created(key: &str) -> String {
    format!(
        "The specified KMS key [{key}] does not exist, is not enabled or you do not have \
         permissions to access it."
    )
}

/// The sentence `InvalidS3BucketFault` carries for a destination the export cannot be run to.
fn invalid_bucket(bucket: &str) -> String {
    format!(
        "The S3 bucket {bucket} isn't valid. Either it isn't located in the current AWS Region \
         or it doesn't exist."
    )
}

/// The destination every export here writes to, and the key and role it names.
struct Fixture {
    router: MultiServiceRouter,
    bucket: String,
    role_arn: String,
    /// The key id of an ENABLED customer-managed key this emulator's KMS really holds.
    key_id: String,
    /// The same key's ARN, which the grant's own fault names.
    key_arn: String,
}

impl Fixture {
    /// Stand up the destination: a bucket of this Region, an enabled KMS key, and a role the
    /// export principal may assume that is granted the export's calls on that bucket.
    async fn new(slug: &str) -> Self {
        let (router, _engine) = emulator();
        let bucket = format!("emu-{slug}-bucket");
        create_bucket(&router, &bucket, REGION).await;
        let created = kms(&router)
            .create_key()
            .description("the export's encryption key")
            .send()
            .await
            .expect("the emulated KMS creates the export key");
        let metadata = created
            .key_metadata()
            .expect("the created key reports its metadata")
            .clone();
        let role_arn = role(
            &router,
            &format!("emu-{slug}-role"),
            st::EXPORT_SERVICE_PRINCIPAL,
            Some(export_role_policy(&bucket)),
        )
        .await;
        Self {
            router,
            bucket,
            role_arn,
            key_id: metadata.key_id().to_string(),
            key_arn: metadata
                .arn()
                .expect("the created key reports its ARN")
                .to_string(),
        }
    }

    /// `CreateDBCluster` for `identifier` of `engine`, with no member DB instance.
    async fn create_cluster(&self, case: &str, identifier: &str, engine: &str) {
        expect_ok(
            case,
            call(
                &self.router,
                "CreateDBCluster",
                &params![
                    "DBClusterIdentifier" => identifier,
                    "Engine" => engine,
                    "MasterUsername" => MASTER_USER,
                    "MasterUserPassword" => MASTER_PASSWORD,
                    "BackupRetentionPeriod" => 1,
                ],
            )
            .await,
        );
    }

    /// The cluster `identifier` once it reports `available`, as a client waits for it.
    async fn settled_cluster(&self, case: &str, identifier: &str) -> String {
        let request = params!["DBClusterIdentifier" => identifier];
        let (body, _polls) = poll_until(
            case,
            &format!("the DB cluster {identifier} reaching available"),
            || call(&self.router, "DescribeDBClusters", &request),
            |status, body| status == 200 && text(body, "Status") == "available",
        )
        .await;
        body
    }

    /// `CreateDBInstance` for a member of `cluster`, which is what a cluster export reads
    /// through.
    async fn create_member(&self, case: &str, cluster: &str, identifier: &str, engine: &str) {
        expect_ok(
            case,
            call(
                &self.router,
                "CreateDBInstance",
                &params![
                    "DBInstanceIdentifier" => identifier,
                    "Engine" => engine,
                    "DBInstanceClass" => MEMBER_CLASS,
                    "DBClusterIdentifier" => cluster,
                ],
            )
            .await,
        );
    }

    /// How many members `DescribeDBClusters` reports for `identifier` right now.
    async fn reported_members(&self, case: &str, identifier: &str) -> usize {
        let described = expect_ok(
            case,
            call(
                &self.router,
                "DescribeDBClusters",
                &params!["DBClusterIdentifier" => identifier],
            )
            .await,
        );
        subtrees(&described, "DBClusterMember").len()
    }

    /// One `StartExportTask`, naming the destination, the role and the key reference a row
    /// carries.
    async fn start_export(
        &self,
        identifier: &str,
        source_arn: &str,
        prefix: Option<&str>,
        bucket: &str,
        role_arn: &str,
        key: &str,
    ) -> (u16, String) {
        let mut request: Vec<(&str, String)> = params![
            "ExportTaskIdentifier" => identifier,
            "SourceArn" => source_arn,
            "S3BucketName" => bucket,
            "IamRoleArn" => role_arn,
            "KmsKeyId" => key,
        ]
        .to_vec();
        if let Some(prefix) = prefix {
            request.push(("S3Prefix", prefix.to_string()));
        }
        call(&self.router, "StartExportTask", &request).await
    }

    /// The same, with this fixture's own resolvable destination and role, and the key named by
    /// the reference `key` — one of the spellings `KmsKeyId` publishes.
    async fn start_export_well_formed(
        &self,
        identifier: &str,
        source_arn: &str,
        prefix: Option<&str>,
        key: &str,
    ) -> (u16, String) {
        let bucket = self.bucket.clone();
        let role_arn = self.role_arn.clone();
        self.start_export(identifier, source_arn, prefix, &bucket, &role_arn, key)
            .await
    }

    /// The export task identifiers `DescribeExportTasks` reports right now.
    async fn reported_tasks(&self, case: &str) -> Vec<String> {
        let listed = expect_ok(
            case,
            call(
                &self.router,
                "DescribeExportTasks",
                &params!["MaxRecords" => 100],
            )
            .await,
        );
        texts(&listed, "ExportTaskIdentifier")
    }
}

/// The ARN a request names the DB cluster `identifier` by.
fn cluster_arn(identifier: &str) -> String {
    format!("arn:aws:rds:{REGION}:{ACCOUNT}:cluster:{identifier}")
}

/// One row of the member table: the cluster's engine, how many members it gains, and the
/// destination prefix the request names.
struct Row {
    case: &'static str,
    slug: &'static str,
    /// An Aurora engine, the family whose clusters an export reads where they stand.
    engine: &'static str,
    /// How many member DB instances the cluster gains before the retry — one writer, or a
    /// writer and a reader.
    members: usize,
    prefix: Option<&'static str>,
    /// Whether the request names its encryption key by the key ARN rather than by the key id —
    /// two of the spellings `KmsKeyId` publishes ("the key ARN, key ID, alias ARN, or alias
    /// name"), both of which name the same enabled customer-managed key this emulator's KMS
    /// holds, so neither is a key the export cannot be encrypted under.
    key_by_arn: bool,
}

const ROWS: &[Row] = &[
    Row {
        case: "an Aurora MySQL cluster that gains one member, at the root of the bucket",
        slug: "mysql-one",
        engine: "aurora-mysql",
        members: 1,
        prefix: None,
        key_by_arn: false,
    },
    Row {
        case: "an Aurora PostgreSQL cluster that gains one member, under a prefix",
        slug: "postgres-one",
        engine: "aurora-postgresql",
        members: 1,
        prefix: Some("nightly/exports"),
        key_by_arn: true,
    },
    Row {
        case: "an Aurora MySQL cluster that gains two members, under a prefix",
        slug: "mysql-two",
        engine: "aurora-mysql",
        members: 2,
        prefix: Some("live"),
        key_by_arn: false,
    },
];

/// Rule: a DB cluster source with NO member DB instance is refused the modelled
/// `InvalidExportSourceState` naming that cluster, and the SAME request is served once the
/// cluster holds a member — whatever the cluster's engine, however many members it gains and
/// whichever destination prefix the request names.
#[tokio::test]
async fn an_export_of_a_cluster_needs_a_member_db_instance() {
    let fixture = Fixture::new("cluster-member").await;

    // Every cluster is created first and then waited for, so the rows' provisioning spans run
    // alongside one another instead of one after the other.
    for row in ROWS {
        fixture
            .create_cluster(row.case, &format!("emu-member-{}", row.slug), row.engine)
            .await;
    }

    for row in ROWS {
        let cluster = format!("emu-member-{}", row.slug);
        let settled = fixture.settled_cluster(row.case, &cluster).await;
        let arn = text(&settled, "DBClusterArn");
        assert_eq!(
            arn,
            cluster_arn(&cluster),
            "case {:?}: expected the cluster's own ARN {:?}, got {arn:?}",
            row.case,
            cluster_arn(&cluster)
        );
        // The source really holds no member: the refusal below is about that and nothing else.
        let before = fixture.reported_members(row.case, &cluster).await;
        assert_eq!(
            before, 0,
            "case {:?}: a cluster nobody added an instance to holds no member, got {before}",
            row.case
        );

        let task = format!("emu-member-export-{}", row.slug);
        let key = match row.key_by_arn {
            true => fixture.key_arn.clone(),
            false => fixture.key_id.clone(),
        };
        let refused = expect_error(
            row.case,
            fixture
                .start_export_well_formed(&task, &arn, row.prefix, &key)
                .await,
            400,
            "InvalidExportSourceState",
        );
        let message = text(&refused, "Message");
        let expected = without_an_instance(&arn);
        assert_eq!(
            message, expected,
            "case {:?}: expected the refusal sentence {expected:?}, got {message:?}",
            row.case
        );
        // A refused export records no task at all.
        let after_refusal = fixture.reported_tasks(row.case).await;
        assert!(
            !after_refusal.contains(&task),
            "case {:?}: a refused export records no task, got {after_refusal:?}",
            row.case
        );

        // The one thing that changes is the member the cluster is read through.
        for member in 0..row.members {
            fixture
                .create_member(
                    row.case,
                    &cluster,
                    &format!("{cluster}-member-{member}"),
                    row.engine,
                )
                .await;
        }
        let now = fixture.reported_members(row.case, &cluster).await;
        assert_eq!(
            now, row.members,
            "case {:?}: expected the cluster to report {} members, got {now}",
            row.case, row.members
        );

        let started = expect_ok(
            row.case,
            fixture
                .start_export_well_formed(&task, &arn, row.prefix, &key)
                .await,
        );
        for (member, expected) in [
            ("ExportTaskIdentifier", task.clone()),
            ("SourceArn", arn.clone()),
            ("SourceType", st::EXPORT_SOURCE_TYPE_CLUSTER.to_string()),
            ("S3Bucket", fixture.bucket.clone()),
            ("IamRoleArn", fixture.role_arn.clone()),
            ("KmsKeyId", key.clone()),
            ("Status", st::EXPORT_TASK_STATUS_STARTING.to_string()),
        ] {
            let reported = text(&started, member);
            assert_eq!(
                reported, expected,
                "case {:?}: expected {member} {expected:?}, got {reported:?}",
                row.case
            );
        }
        // And the task that export recorded is the one `DescribeExportTasks` then reports.
        let reported = fixture.reported_tasks(row.case).await;
        assert!(
            reported.contains(&task),
            "case {:?}: expected the accepted export's task {task:?} to be reported, got \
             {reported:?}",
            row.case
        );
    }
}

/// What ELSE one ordering row's request gets wrong, beside the source that holds no member.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum AlsoBroken {
    /// An `IamRoleArn` this account's IAM holds no role under.
    RoleAbsent,
    /// A well-formed destination name the object store holds no bucket under.
    BucketAbsent,
    /// A destination name no Amazon S3 bucket can carry.
    BucketMalformed,
    /// All three at once.
    Everything,
}

/// One ordering row.
struct Order {
    case: &'static str,
    slug: &'static str,
    broken: AlsoBroken,
}

const ORDERS: &[Order] = &[
    Order {
        case: "a role IAM holds nothing under",
        slug: "role",
        broken: AlsoBroken::RoleAbsent,
    },
    Order {
        case: "a destination the object store holds nothing under",
        slug: "bucket",
        broken: AlsoBroken::BucketAbsent,
    },
    Order {
        case: "a destination name no bucket can carry",
        slug: "name",
        broken: AlsoBroken::BucketMalformed,
    },
    Order {
        case: "a role, a destination and a destination name that are all broken",
        slug: "all",
        broken: AlsoBroken::Everything,
    },
];

/// A well-formed destination name this Region's object store holds no bucket under.
const ABSENT_BUCKET: &str = "emu-member-order-absent-bucket";

/// A value no Amazon S3 general-purpose bucket name may take (upper case and an underscore).
const MALFORMED_BUCKET: &str = "Emu_Member_Order";

/// Rule: the source's own state is judged as the source resolves, so a cluster with no member is
/// refused `InvalidExportSourceState` whatever ELSE the same request gets wrong — and once that
/// member exists the SAME request is refused for the parameter that is now the broken one.
#[tokio::test]
async fn the_missing_member_is_reported_before_the_destination_and_the_role() {
    let fixture = Fixture::new("member-order").await;
    let absent_role = format!("arn:aws:iam::{ACCOUNT}:role/emu-member-order-absent-role");

    for order in ORDERS {
        fixture
            .create_cluster(
                order.case,
                &format!("emu-order-{}", order.slug),
                "aurora-mysql",
            )
            .await;
    }

    for order in ORDERS {
        let cluster = format!("emu-order-{}", order.slug);
        let settled = fixture.settled_cluster(order.case, &cluster).await;
        let arn = text(&settled, "DBClusterArn");
        let bucket = match order.broken {
            AlsoBroken::RoleAbsent => fixture.bucket.clone(),
            AlsoBroken::BucketAbsent => ABSENT_BUCKET.to_string(),
            AlsoBroken::BucketMalformed | AlsoBroken::Everything => MALFORMED_BUCKET.to_string(),
        };
        let role_arn = match order.broken {
            AlsoBroken::RoleAbsent | AlsoBroken::Everything => absent_role.clone(),
            _ => fixture.role_arn.clone(),
        };

        let task = format!("emu-order-export-{}", order.slug);
        let key = fixture.key_id.clone();
        let refused = expect_error(
            order.case,
            fixture
                .start_export(&task, &arn, None, &bucket, &role_arn, &key)
                .await,
            400,
            "InvalidExportSourceState",
        );
        let message = text(&refused, "Message");
        let expected = without_an_instance(&arn);
        assert_eq!(
            message, expected,
            "case {:?}: expected the source's own refusal {expected:?}, got {message:?}",
            order.case
        );

        // With the member in place the source can be read, and the refusal moves to whatever
        // the request still gets wrong: the grant that cannot be created for a role IAM holds
        // nothing under, else the destination the export cannot be run to.
        fixture
            .create_member(
                order.case,
                &cluster,
                &format!("{cluster}-member"),
                "aurora-mysql",
            )
            .await;
        let (code, expected_message) = match order.broken {
            AlsoBroken::RoleAbsent => (
                "KMSKeyNotAccessibleFault",
                grant_not_created(&fixture.key_arn),
            ),
            AlsoBroken::BucketAbsent => ("InvalidS3BucketFault", invalid_bucket(ABSENT_BUCKET)),
            // A destination name no bucket can carry is read off the request alone, so it
            // outranks the grant the role the same request names would be created for.
            AlsoBroken::BucketMalformed | AlsoBroken::Everything => {
                ("InvalidS3BucketFault", invalid_bucket(MALFORMED_BUCKET))
            }
        };
        let moved = expect_error(
            order.case,
            fixture
                .start_export(&task, &arn, None, &bucket, &role_arn, &key)
                .await,
            400,
            code,
        );
        let message = text(&moved, "Message");
        assert_eq!(
            message, expected_message,
            "case {:?}: expected the refusal of the remaining broken parameter \
             {expected_message:?}, got {message:?}",
            order.case
        );
        // Neither refusal recorded a task.
        let reported = fixture.reported_tasks(order.case).await;
        assert!(
            !reported.contains(&task),
            "case {:?}: a refused export records no task, got {reported:?}",
            order.case
        );
    }
}

/// Rule (the scope of the one above): a source that carries its own COPY of the data is read
/// through no DB instance, so a DB CLUSTER SNAPSHOT exports from the very cluster whose own ARN
/// the export refuses for want of a member.
#[tokio::test]
async fn a_cluster_snapshot_of_an_instance_less_cluster_is_still_exportable() {
    let case = "a snapshot of a cluster that holds no member DB instance";
    let fixture = Fixture::new("member-snapshot").await;
    let cluster = "emu-member-snapshot-cluster";
    fixture.create_cluster(case, cluster, "aurora-mysql").await;
    let settled = fixture.settled_cluster(case, cluster).await;
    let arn = text(&settled, "DBClusterArn");

    let snapshot = "emu-member-snapshot-cluster-snapshot";
    expect_ok(
        case,
        call(
            &fixture.router,
            "CreateDBClusterSnapshot",
            &params![
                "DBClusterIdentifier" => cluster,
                "DBClusterSnapshotIdentifier" => snapshot,
            ],
        )
        .await,
    );
    let read = params!["DBClusterSnapshotIdentifier" => snapshot];
    let (described, _polls) = poll_until(
        case,
        "the DB cluster snapshot reaching available",
        || call(&fixture.router, "DescribeDBClusterSnapshots", &read),
        |status, body| status == 200 && text(body, "Status") == "available",
    )
    .await;
    let snapshot_arn = text(&described, "DBClusterSnapshotArn");

    // The snapshot exports.
    let key = fixture.key_arn.clone();
    let started = expect_ok(
        case,
        fixture
            .start_export_well_formed("emu-member-snapshot-export", &snapshot_arn, None, &key)
            .await,
    );
    let source_type = text(&started, "SourceType");
    assert_eq!(
        source_type,
        st::EXPORT_SOURCE_TYPE_SNAPSHOT,
        "case {case:?}: expected SourceType {}, got {source_type:?}",
        st::EXPORT_SOURCE_TYPE_SNAPSHOT
    );

    // And the cluster it was taken of does not, which is what makes this a statement about
    // reading the CLUSTER rather than about the data either source holds.
    let refused = expect_error(
        case,
        fixture
            .start_export_well_formed("emu-member-snapshot-cluster-export", &arn, None, &key)
            .await,
        400,
        "InvalidExportSourceState",
    );
    let message = text(&refused, "Message");
    let expected = without_an_instance(&arn);
    assert_eq!(
        message, expected,
        "case {case:?}: expected the refusal sentence {expected:?}, got {message:?}"
    );
}
