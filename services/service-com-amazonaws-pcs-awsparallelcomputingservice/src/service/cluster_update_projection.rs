// SPDX-License-Identifier: CC0-1.0

//! The cluster projection PCS answers a CLUSTER UPDATE with: the cluster's identity, status
//! and configuration, and not the two instants its lifecycle is reported at.
//!
//! # The rule this module implements
//!
//! The answer to a cluster update reports the cluster as the service holds it — its name, id,
//! ARN, status, scheduler, size, networking, Slurm options, endpoints and errors — and
//! reports NO creation or modification instant for it: those two are reported by the cluster
//! READS (`GetCluster`, `ListClusters`) and by the create, which is where a client reads when
//! the resource was made and when it last changed. A client that diffs the update's answer
//! against the service's therefore sees the same member set, and one that needs the instant
//! the change was recorded at reads the cluster back.
//!
//! The rule is about the ANSWER TO ONE OPERATION, not about the `Cluster` shape and not about
//! a timestamp member in general: every other response of this service that reports a
//! cluster, a compute node group or a queue carries both instants, in the `date-time` form
//! [`super::wire`] renders every instant of this service in, and the operation whose answer
//! reports neither is named here once ([`projects_the_update_view`]).
//!
//! # Why it is written here
//!
//! The model declares `Cluster$createdAt` and `Cluster$modifiedAt` `@required`
//! (`smithy_query(query="shape",shape="Cluster")`), and
//! `#[smithy_macros::smithy(shape = ..)]` derives a member's Rust optionality from the model:
//! a `@required` member must be a NON-`Option` field, and the serializer it emits writes
//! every such field unconditionally. So no handler can hand the framework a `Cluster` without
//! them, and the one generated shape is shared by the create, the reads and the update. The
//! member set of the UPDATE's answer is therefore chosen at the one seam this service renders
//! a success body through — its own protocol's `serialize_output` ([`super::wire`]) — by
//! wrapping the output the handler returned, so the handler keeps answering from the STORED
//! record and the two cannot disagree about any member either of them reports.
//!
//! Nothing else about the rendering changes: the status, the headers, every other member and
//! every nested structure are the framework's own bytes, and a request is read by the model's
//! own codec.

use aws_smithy_schema::serde::{SerdeError, SerializableStruct, ShapeSerializer};
use aws_smithy_schema::Schema;
use aws_smithy_types::{BigDecimal, BigInteger, DateTime, Document};

/// The operation whose answer carries this projection.
const UPDATE_CLUSTER: &str = "UpdateCluster";

/// The member an update's answer carries the cluster in (`UpdateClusterResponse$cluster`).
const CLUSTER_MEMBER: &str = "cluster";

/// The cluster members such an answer does not report: the instant the resource was created
/// and the instant it was last modified (`Cluster$createdAt`, `Cluster$modifiedAt`).
const UNREPORTED_INSTANTS: [&str; 2] = ["createdAt", "modifiedAt"];

/// Whether the answer to `operation_name` is the one this projection is the member set of.
///
/// Public so the suites can name the operation through this module rather than restating it.
#[must_use]
pub fn projects_the_update_view(operation_name: &str) -> bool {
    operation_name == UPDATE_CLUSTER
}

/// Which structure's members are being written, and so whether this projection leaves one
/// out.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Level {
    /// The operation's own output structure: the projection reaches the cluster its member
    /// carries and leaves out nothing of its own.
    Output,
    /// The `Cluster` that output reports.
    Cluster,
}

/// One structure, serialized with this projection's member set.
///
/// This is what the service's protocol hands the framework's `serialize_output` in place of
/// the output it was given, so the status, the headers and every member the projection keeps
/// stay exactly what the framework renders.
pub struct UpdatedCluster<'a> {
    inner: &'a dyn SerializableStruct,
    level: Level,
}

impl<'a> UpdatedCluster<'a> {
    /// Wrap the output structure a cluster update's answer is about to be rendered from.
    #[must_use]
    pub fn new(inner: &'a dyn SerializableStruct) -> Self {
        Self {
            inner,
            level: Level::Output,
        }
    }

    /// Wrap the cluster NESTED in that output.
    fn cluster(inner: &'a dyn SerializableStruct) -> Self {
        Self {
            inner,
            level: Level::Cluster,
        }
    }
}

impl SerializableStruct for UpdatedCluster<'_> {
    fn serialize_members(&self, s: &mut dyn ShapeSerializer) -> Result<(), SerdeError> {
        self.inner.serialize_members(&mut Projecting {
            inner: s,
            level: self.level,
        })
    }
}

/// The serializer one structure's members are written through: the framework's own, except
/// the two instants a cluster reported by an update does not carry.
struct Projecting<'a> {
    inner: &'a mut dyn ShapeSerializer,
    level: Level,
}

impl ShapeSerializer for Projecting<'_> {
    fn write_struct(
        &mut self,
        schema: &Schema,
        value: &dyn SerializableStruct,
    ) -> Result<(), SerdeError> {
        match (self.level, schema.member_name()) {
            // Descend into the cluster the output carries, so the member set below applies
            // to the cluster rather than to the output.
            (Level::Output, Some(CLUSTER_MEMBER)) => self
                .inner
                .write_struct(schema, &UpdatedCluster::cluster(value)),
            // A structure NESTED in the cluster — its scheduler, networking or Slurm options
            // — is the framework's own: this projection is about the cluster's own members.
            _ => self.inner.write_struct(schema, value),
        }
    }

    fn write_list(
        &mut self,
        schema: &Schema,
        write_elements: &dyn Fn(&mut dyn ShapeSerializer) -> Result<(), SerdeError>,
    ) -> Result<(), SerdeError> {
        self.inner.write_list(schema, write_elements)
    }

    fn write_map(
        &mut self,
        schema: &Schema,
        write_entries: &dyn Fn(&mut dyn ShapeSerializer) -> Result<(), SerdeError>,
    ) -> Result<(), SerdeError> {
        self.inner.write_map(schema, write_entries)
    }

    fn write_boolean(&mut self, schema: &Schema, value: bool) -> Result<(), SerdeError> {
        self.inner.write_boolean(schema, value)
    }

    fn write_byte(&mut self, schema: &Schema, value: i8) -> Result<(), SerdeError> {
        self.inner.write_byte(schema, value)
    }

    fn write_short(&mut self, schema: &Schema, value: i16) -> Result<(), SerdeError> {
        self.inner.write_short(schema, value)
    }

    fn write_integer(&mut self, schema: &Schema, value: i32) -> Result<(), SerdeError> {
        self.inner.write_integer(schema, value)
    }

    fn write_long(&mut self, schema: &Schema, value: i64) -> Result<(), SerdeError> {
        self.inner.write_long(schema, value)
    }

    fn write_float(&mut self, schema: &Schema, value: f32) -> Result<(), SerdeError> {
        self.inner.write_float(schema, value)
    }

    fn write_double(&mut self, schema: &Schema, value: f64) -> Result<(), SerdeError> {
        self.inner.write_double(schema, value)
    }

    fn write_big_integer(&mut self, schema: &Schema, value: &BigInteger) -> Result<(), SerdeError> {
        self.inner.write_big_integer(schema, value)
    }

    fn write_big_decimal(&mut self, schema: &Schema, value: &BigDecimal) -> Result<(), SerdeError> {
        self.inner.write_big_decimal(schema, value)
    }

    fn write_string(&mut self, schema: &Schema, value: &str) -> Result<(), SerdeError> {
        self.inner.write_string(schema, value)
    }

    fn write_blob(&mut self, schema: &Schema, value: &[u8]) -> Result<(), SerdeError> {
        self.inner.write_blob(schema, value)
    }

    /// The one omission: an instant the CLUSTER's own member list carries that an update's
    /// answer does not report. An instant written anywhere else — inside a nested structure,
    /// as a collection element, or in any other operation's answer — is the codec's own.
    fn write_timestamp(&mut self, schema: &Schema, value: &DateTime) -> Result<(), SerdeError> {
        if self.level == Level::Cluster
            && schema
                .member_name()
                .is_some_and(|member| UNREPORTED_INSTANTS.contains(&member))
        {
            return Ok(());
        }
        self.inner.write_timestamp(schema, value)
    }

    fn write_document(&mut self, schema: &Schema, value: &Document) -> Result<(), SerdeError> {
        self.inner.write_document(schema, value)
    }

    fn write_null(&mut self, schema: &Schema) -> Result<(), SerdeError> {
        self.inner.write_null(schema)
    }
}

#[cfg(test)]
mod tests {
    use super::{projects_the_update_view, UNREPORTED_INSTANTS};
    use crate::ops::types::{
        Cluster, GetClusterOutput, Networking, Scheduler, UpdateClusterOutput,
        GET_CLUSTER_OUTPUT_SCHEMA, UPDATE_CLUSTER_OUTPUT_SCHEMA,
    };
    use aws_smithy_schema::serde::SerializableStruct;
    use aws_smithy_schema::Schema;
    use aws_smithy_schema_server::protocol::ServerProtocol;
    use aws_smithy_types::DateTime;
    use serde_json::Value;

    /// A stored cluster as a handler answers one, reported in `status` and holding `slurm`
    /// options when the case gives it any.
    fn cluster(status: &str, slurm: Option<crate::ops::types::ClusterSlurmConfiguration>) -> Cluster {
        Cluster {
            name: "projection-cluster".to_string(),
            id: "pcs_0123456789abcdef".to_string(),
            arn: "arn:aws:pcs:us-east-1:000000000000:cluster/pcs_0123456789abcdef".to_string(),
            status: status.to_string(),
            created_at: DateTime::from_millis(1_700_000_000_000),
            modified_at: DateTime::from_millis(1_700_000_123_000),
            scheduler: Scheduler {
                r#type: "SLURM".to_string(),
                version: "25.05".to_string(),
            },
            size: "SMALL".to_string(),
            slurm_configuration: slurm,
            networking: Networking {
                subnet_ids: Some(vec!["subnet-0123456789abcdef0".to_string()]),
                security_group_ids: Some(vec!["sg-0123456789abcdef0".to_string()]),
                network_type: Some("IPV4".to_string()),
            },
            endpoints: None,
            error_info: None,
        }
    }

    /// The body this service renders `output` as for `operation`, through the protocol every
    /// response of this service goes out through.
    fn rendered(operation: &str, output: &dyn SerializableStruct, schema: &Schema) -> Value {
        let protocol = crate::service::wire::PcsJsonProtocol::new();
        let response = protocol
            .serialize_output(output, schema, operation, 200)
            .expect("the output must render");
        serde_json::from_slice(response.body().bytes().expect("an in-memory body"))
            .expect("the body is JSON")
    }

    /// RULE: a cluster reported by a cluster UPDATE carries every member of the cluster
    /// projection except the two lifecycle instants; a cluster reported by a READ carries
    /// them. The rows differ along what the rule generalises over — the status the cluster is
    /// reported in and whether it carries the optional configuration block — and each row is
    /// rendered through both answers, so the difference is the operation and nothing else.
    #[test]
    fn a_cluster_update_reports_no_lifecycle_instant() {
        let rows = [
            ("a cluster applying a change", "UPDATING", None),
            (
                "a cluster that asked for no change",
                "ACTIVE",
                Some(crate::ops::types::ClusterSlurmConfiguration {
                    scale_down_idle_time_in_seconds: Some(600),
                    ..Default::default()
                }),
            ),
            ("a suspended cluster", "SUSPENDED", None),
        ];
        for (case, status, slurm) in rows {
            let reported = cluster(status, slurm);
            let updated = rendered(
                "UpdateCluster",
                &UpdateClusterOutput {
                    cluster: Some(reported.clone()),
                },
                UPDATE_CLUSTER_OUTPUT_SCHEMA,
            );
            let read = rendered(
                "GetCluster",
                &GetClusterOutput {
                    cluster: Some(reported),
                },
                GET_CLUSTER_OUTPUT_SCHEMA,
            );

            for member in UNREPORTED_INSTANTS {
                assert_eq!(
                    updated["cluster"].get(member),
                    None,
                    "case {case:?}: expected the update to report no {member}, got {updated}"
                );
                assert!(
                    read["cluster"].get(member).is_some_and(Value::is_string),
                    "case {case:?}: expected the read to report {member} as a date-time, got \
                     {read}"
                );
            }

            // Every other member is reported identically by the two answers, so the
            // projection leaves out those two and nothing else.
            let mut expected = read["cluster"].clone();
            if let Some(object) = expected.as_object_mut() {
                for member in UNREPORTED_INSTANTS {
                    object.remove(member);
                }
            }
            assert_eq!(
                updated["cluster"], expected,
                "case {case:?}: expected the update to report the read's other members, got \
                 {updated}"
            );
        }
    }

    /// RULE: the member set is keyed on the ANSWER, so only the cluster update's carries it.
    #[test]
    fn only_the_cluster_update_projects_the_update_view() {
        let updated = "UpdateCluster";
        assert!(
            projects_the_update_view(updated),
            "case {updated:?}: expected the update projection"
        );
        for operation in [
            "CreateCluster",
            "GetCluster",
            "ListClusters",
            "UpdateComputeNodeGroup",
            "UpdateQueue",
        ] {
            assert!(
                !projects_the_update_view(operation),
                "case {operation:?}: expected the full projection"
            );
        }
    }
}
