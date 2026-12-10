// SPDX-License-Identifier: CC0-1.0

//! WHICH member of a replication group a connection to the name of a ROLE reaches.
//!
//! A cluster mode disabled group placed in a VPC of the account publishes its writer and its
//! reader endpoint as DNS hostnames of the group's own ([`super::super::vpc_cache_node_names`]),
//! each beside the port the group's engine accepts connections on — so the two names differ in
//! their first label and in nothing else, and neither of them names a member. WHICH member answers
//! there is the role the member holds at the instant the connection is opened: that is what a
//! client resolving the writer name is pointed at, and what makes a failover move the writer
//! endpoint onto the promoted member without the published value changing.
//!
//! So the plane recorded under a role's name is not a member's own: it is this router, which reads
//! the member holding the role out of the store on every connection and opens the connection to
//! THAT member's own plane ([`::service_common::dialable_data_planes`], where each member's
//! published pair is recorded). A role whose holder this emulator serves no plane for — a group
//! whose members are gone — refuses the connection, as a host does where nothing is listening.
//!
//! One pair of records per group, held for as long as the group's planes are
//! ([`super::CacheDataPlanes`]), because a role name belongs to the GROUP and not to any member:
//! a replica added or dropped changes which member answers and never whether the name resolves.
//!
//! LOCK ORDER: this service's own store is taken and RELEASED before the register of in-process
//! planes is asked, and no connection is opened with either held.

use ::std::future::Future;
use ::std::net::SocketAddr;
use ::std::pin::Pin;
use ::std::sync::Arc;

use ::emulator_server::ListenerConn;
use ::service_common::data_plane_addressing as addressing;
use ::service_common::dialable_data_planes::{DialablePlane, DialablePlanes, OpenedPlanes};

use crate::state::{
    vpc_cache_node_names, ComAmazonawsElasticacheAmazonelasticachev9State, ROLE_PRIMARY,
};

use super::SIGNING_NAME;

/// One of the two roles a cluster mode disabled replication group publishes an endpoint for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Role {
    /// Where a client WRITES: the member holding the primary role.
    Writer,
    /// Where a client READS: one of the replicas, or the member holding the primary role for a
    /// shard that has none — which is where its reads are served from, exactly as the control
    /// plane publishes it (`NodeGroupRecord::reader_endpoint`).
    Reader,
}

/// The plane the name of ONE role answers at: the member holding that role now.
struct RoleRouted {
    /// This service's own records, where the role a member holds is read on every connection.
    state: ::engine::ServiceState<ComAmazonawsElasticacheAmazonelasticachev9State>,
    /// The register the member's own plane is recorded in, which is what a connection to its
    /// published pair is served by.
    planes: DialablePlanes,
    /// The group whose role this is.
    replication_group_id: String,
    /// Which role.
    role: Role,
}

/// Written by hand rather than derived: the handles inside carry no `Debug`, and what is
/// diagnosable here is which role of which group this routes.
impl ::std::fmt::Debug for RoleRouted {
    fn fmt(&self, formatter: &mut ::std::fmt::Formatter<'_>) -> ::std::fmt::Result {
        formatter
            .debug_struct("RoleRouted")
            .field("replication_group_id", &self.replication_group_id)
            .field("role", &self.role)
            .finish()
    }
}

impl RoleRouted {
    /// The pair the member holding this role publishes, or `None` where no member holds it and
    /// for a member this emulator serves no plane for.
    fn holder(&self) -> Option<(String, u16)> {
        let store = self.state.lock();
        let group = store.replication_groups.get(&self.replication_group_id)?;
        let shard = group.node_groups.first()?;
        let primary = shard
            .members
            .iter()
            .find(|member| member.current_role == ROLE_PRIMARY);
        let member = match self.role {
            Role::Writer => primary?,
            Role::Reader => shard
                .members
                .iter()
                .find(|member| member.current_role != ROLE_PRIMARY)
                .or(primary)?,
        };
        let served = store
            .cache_clusters
            .get(&member.cache_cluster_id)?
            .served_endpoint
            .as_ref()?;
        Some((served.host.clone(), u16::try_from(served.port).ok()?))
    }
}

impl DialablePlane for RoleRouted {
    fn dial(
        &self,
        from: Option<SocketAddr>,
    ) -> Pin<Box<dyn Future<Output = ::std::io::Result<ListenerConn>> + Send>> {
        // The holder is resolved, and the register asked, with no guard held across the dial.
        let dialed = self
            .holder()
            .and_then(|(host, port)| self.planes.dialable(&host, port));
        Box::pin(async move {
            match dialed {
                Some(dialed) => dialed.plane.dial(from).await,
                None => Err(::std::io::Error::new(
                    ::std::io::ErrorKind::ConnectionRefused,
                    "no member of the replication group holds this role",
                )),
            }
        })
    }
}

/// Record the two role names of the group `replication_group_id` as addresses this emulator
/// answers at, each routed to the member holding that role ([`RoleRouted`]).
///
/// Called once the group's members are served ([`super::serve_replication_group_holding`]), and
/// only for a group placed in a VPC of the account: a group in no VPC of it publishes no name for
/// either role — its role endpoints carry the address of the member holding the role — so there is
/// no name to answer at. A group whose names are already recorded keeps the records it has, since
/// a member added or dropped changes neither name.
pub(super) fn publish_role_planes<Eng: Send + Sync + 'static>(
    engine: &Eng,
    state: &::engine::ServiceState<ComAmazonawsElasticacheAmazonelasticachev9State>,
    replication_group_id: &str,
) {
    let Some(planes) = DialablePlanes::of(engine) else {
        return;
    };
    // The zone the group's names sit under and the port its endpoints carry, read under one
    // guard that is released before the register is written.
    let named = {
        let store = state.lock();
        if store
            .cache_data_planes
            .group_roles(replication_group_id)
            .is_some()
        {
            return;
        }
        store
            .replication_groups
            .get(replication_group_id)
            .filter(|group| group.cache_subnet_group_name.is_some())
            .and_then(|group| {
                let port = u16::try_from(group.port).ok()?;
                Some((vpc_cache_node_names::group_zone(group), port))
            })
    };
    let Some((zone, port)) = named else {
        return;
    };
    let records: Vec<OpenedPlanes> = [
        (Role::Writer, vpc_cache_node_names::WRITER_LABEL),
        (Role::Reader, vpc_cache_node_names::READER_LABEL),
    ]
    .into_iter()
    .map(|(role, label)| {
        let routed: Arc<dyn DialablePlane> = Arc::new(RoleRouted {
            state: state.clone(),
            planes: planes.clone(),
            replication_group_id: replication_group_id.to_string(),
            role,
        });
        let host = vpc_cache_node_names::role_host_in(&zone, label);
        let authority = addressing::host_port_authority(&host, port);
        planes.opening([authority], SIGNING_NAME, &routed)
    })
    .collect();
    state
        .lock()
        .cache_data_planes
        .set_group_roles(replication_group_id, records);
}
