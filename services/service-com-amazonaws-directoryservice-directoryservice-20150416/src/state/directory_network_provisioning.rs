// SPDX-License-Identifier: CC0-1.0

//! THE NETWORK A DIRECTORY'S SERVERS ANSWER ON, BUILT IN THE WINDOW THE CLOCK OWES.
//!
//! A directory create is ANSWERED BEFORE the directory exists: the request is accepted
//! ([`super::STAGE_REQUESTED`]), the servers it is made of then come up
//! ([`super::STAGE_CREATING`]) and only then is it in service ([`super::STAGE_ACTIVE`]). The
//! resources those servers HOLD in the services that own them
//! belong to that build and not to the call that started it: the domain controller security
//! group they sit behind ([`super::ec2_security_groups`]) and the network interface each one
//! answers on ([`super::ec2_network_interfaces`]) exist because the servers do.
//!
//! So the call that starts a build does not wait for them. It resolves the placement it needs
//! to answer at all — which subnets the account holds, which zone and block each one carries
//! ([`super::ec2_subnets`]) — stores the record, and hands this module the work the build
//! owes; the answer that work brings back lands on the record while the directory is still
//! walking its stage chain, so a client that polls the create reads the group and the
//! addresses by the time the directory reports itself in service. The teardown is the same
//! rule read backwards: `DeleteDirectory` is accepted rather than finished
//! ([`super::directory_deletion`]), so what the directory held in those services is released
//! in the window its teardown reports, not inside the call.
//!
//! What this module owns, in one place for every directory type that places servers:
//!
//! * the work runs with NO store guard held and off the request that ordered it, so a hop
//!   into another service never holds this service's store and never holds up an answer;
//! * it is a BOUNDED sequence and nothing of it is caller-sized: one group, then at most one
//!   interface per subnet of the placement the create already bounded, then one short write —
//!   no loop, no wait and no retry, so it finishes on its own, and how many such tasks run at
//!   once is capped too ([`MAX_CONCURRENT_DIRECTORY_NETWORK_TASKS`]);
//! * what it brings back is written onto the record under ONE short lock
//!   ([`ComAmazonawsDirectoryserviceDirectoryservice20150416State::record_provisioned_network`]),
//!   and the addresses the owner of network interfaces ASSIGNED become the addresses the
//!   directory's servers report, so what this service reports and what that owner holds are
//!   one value;
//! * a directory whose teardown began, or whose record is already gone, while the build was
//!   still running has those resources RELEASED again instead of recorded — nothing is left
//!   behind in the services that own them, and no record names a resource that was released.

use std::collections::BTreeMap;
use std::sync::Arc;

use smithy_server_runtime::EmbeddedEmulator;

use super::*;

/// How many directory builds, and how many directory teardowns, this process has in flight AT
/// ONCE.
///
/// Each one makes a bounded number of in-process calls into the services that own the
/// directory's network and ends — it neither loops nor waits — but nothing else bounds how
/// many of them exist at a time, since that grows with the rate the creates and deletes arrive
/// at. The figure is above every directory a Region's own quotas admit at all
/// ([`MAX_CLOUD_ONLY_MICROSOFT_AD_DIRECTORIES`], [`MAX_CLOUD_ONLY_DIRECTORIES`] and
/// [`MAX_CONNECTED_DIRECTORIES`] together), so a caller working inside those quotas never meets
/// it.
pub const MAX_CONCURRENT_DIRECTORY_NETWORK_TASKS: usize = 64;

/// The slots the BUILDS take, one each, held until the task ends.
static BUILD_SLOTS: ::tokio::sync::Semaphore =
    ::tokio::sync::Semaphore::const_new(MAX_CONCURRENT_DIRECTORY_NETWORK_TASKS);

/// The slots the TEARDOWNS take, counted apart from the builds' so a burst of creates can
/// never be what stops a teardown from releasing what its directory held.
static RELEASE_SLOTS: ::tokio::sync::Semaphore =
    ::tokio::sync::Semaphore::const_new(MAX_CONCURRENT_DIRECTORY_NETWORK_TASKS);

/// The network one directory's build owes in the services that own it: where the servers were
/// placed, and in which Region they are being built.
#[derive(Debug, Clone)]
pub struct DirectoryNetworkBuild {
    /// The directory the build belongs to, as this service minted the id.
    pub directory_id: String,
    /// The Region the create was signed for, which the hops are made in.
    pub region: String,
    /// The VPC the directory's servers really sit on, as the owner of subnets reported it
    /// ([`super::placement_vpc_id`]); `None` for a placement that resolved to no network, which
    /// has no group to provision.
    pub vpc_id: Option<String>,
    /// The subnets those servers were placed in, as the owner of subnets reported them: one
    /// network interface per entry.
    pub subnet_networks: BTreeMap<String, SubnetNetwork>,
}

/// Start the work the build of `build.directory_id` owes in the services that own its
/// network, and answer at once.
///
/// The hops run on their own, so the create that ordered them is answered while the directory
/// is still being built — which is what the stage chain it owes already says
/// ([`super::directory_stage_chain`]) — and the group and interfaces land on the record
/// before the stage it settles on. `engine` is the shared engine the record lives in and
/// `callback` the emulator this service runs within, both of which outlive the request.
pub fn start_directory_network_build<Eng: Send + Sync + 'static>(
    engine: &Arc<Eng>,
    callback: &EmbeddedEmulator,
    build: DirectoryNetworkBuild,
) {
    let Ok(slot) = BUILD_SLOTS.try_acquire() else {
        ::tracing::warn!(
            directory_id = %build.directory_id,
            "this process is already building the network of \
             {MAX_CONCURRENT_DIRECTORY_NETWORK_TASKS} directories, so this one's network is not \
             provisioned"
        );
        return;
    };
    let engine = Arc::clone(engine);
    let callback = callback.clone();
    ::tokio::spawn(async move {
        // Held for the whole run and given back when this task ends, however it ends, so the
        // cap above counts what is really in flight.
        let _slot = slot;
        // The group FIRST: each interface is created carrying it, so the one group really
        // governs the directory's traffic.
        let security_group_id = ec2_security_groups::provision_controllers_group(
            &callback,
            &build.region,
            &build.directory_id,
            build.vpc_id.as_deref(),
        )
        .await;
        let interfaces = ec2_network_interfaces::provision_server_interfaces(
            &callback,
            &build.region,
            &build.directory_id,
            &build.subnet_networks,
            security_group_id.as_deref(),
        )
        .await;
        let unwanted = match service_state(&*engine) {
            Some(state) => state.lock().record_provisioned_network(
                &build.directory_id,
                security_group_id,
                interfaces,
            ),
            // No store to record it on — the whole build then has nothing to hold these
            // resources for, so they are released rather than left behind.
            None => Some(DirectoryTeardown {
                directory_id: build.directory_id.clone(),
                security_group_id,
                network_interface_ids: interfaces
                    .values()
                    .map(|interface| interface.interface_id.clone())
                    .collect(),
            }),
        };
        if let Some(unwanted) = unwanted {
            release_directory_network(&callback, &build.region, &unwanted).await;
        }
    });
}

/// Start releasing what the teardown of a directory took out of service, and answer at once.
///
/// `DeleteDirectory` is accepted rather than finished, so the releases belong to the window
/// its teardown reports ([`super::directory_deletion`]) exactly as the provisioning belongs to
/// the build window above: the delete is answered while the directory reports
/// [`super::STAGE_DELETING`], and what it held in the services that own those resources is
/// gone by the time that chain has run out.
pub fn start_directory_network_release(
    callback: &EmbeddedEmulator,
    region: &str,
    teardown: DirectoryTeardown,
) {
    if teardown.security_group_id.is_none() && teardown.network_interface_ids.is_empty() {
        // Nothing was ever provisioned for this directory's servers, so there is nothing to
        // release and no hop to make.
        return;
    }
    let Ok(slot) = RELEASE_SLOTS.try_acquire() else {
        // Loudly, and at the level a developer sees: a teardown that could not release leaves
        // the group and the interfaces behind in the services that own them.
        ::tracing::warn!(
            directory_id = %teardown.directory_id,
            "this process is already releasing the network of \
             {MAX_CONCURRENT_DIRECTORY_NETWORK_TASKS} directories, so this one's network is not \
             released"
        );
        return;
    };
    let callback = callback.clone();
    let region = region.to_string();
    ::tokio::spawn(async move {
        // Held for the whole run, as the build's slot is.
        let _slot = slot;
        release_directory_network(&callback, &region, &teardown).await;
    });
}

/// Release the interfaces and then the group `teardown` names, in the services that own them.
///
/// THE one order either caller releases them in: EC2 refuses to delete a security group an
/// interface still holds, so the interfaces go first.
async fn release_directory_network(
    callback: &EmbeddedEmulator,
    region: &str,
    teardown: &DirectoryTeardown,
) {
    ec2_network_interfaces::release_server_interfaces(
        callback,
        region,
        &teardown.network_interface_ids,
    )
    .await;
    if let Some(group_id) = teardown.security_group_id.as_deref() {
        ec2_security_groups::release_controllers_group(callback, region, group_id).await;
    }
}

impl ComAmazonawsDirectoryserviceDirectoryservice20150416State {
    /// Record the network a build provisioned for the directory `directory_id`'s servers — or
    /// answer what has to be RELEASED instead, because there is no directory left to hold it.
    ///
    /// The directory the build belongs to may have been deleted while that build was still
    /// running: a record whose teardown has begun has already released everything it was given
    /// ([`Self::tear_down_directory`]) and reports no network while it reports the rest of its
    /// teardown, and a record that has left the store reports nothing at all. Recording onto
    /// either would name a resource no teardown would ever release again, so this answers the
    /// resources themselves and the caller releases them in the services that own them.
    ///
    /// What is recorded for a directory that is still there: the group goes on whichever
    /// settings block its type reports its placement as (the same two this service reads it
    /// back from, [`Directory::provisioned_security_group_id`]), the interfaces go on the
    /// record keyed by the subnet each one sits in, and the addresses the owner of network
    /// interfaces ASSIGNED become the addresses the directory's servers report
    /// ([`Self::refresh_server_addresses`]).
    pub fn record_provisioned_network(
        &mut self,
        directory_id: &str,
        security_group_id: Option<String>,
        interfaces: BTreeMap<String, ServerInterface>,
    ) -> Option<DirectoryTeardown> {
        let unwanted = || DirectoryTeardown {
            directory_id: directory_id.to_string(),
            security_group_id: security_group_id.clone(),
            network_interface_ids: interfaces
                .values()
                .map(|interface| interface.interface_id.clone())
                .collect(),
        };
        // A record that has left the store holds nothing and reports nothing, so there is
        // nothing to record onto and nothing that would ever release these resources again:
        // they are answered back for the caller to release, exactly as they are for a record
        // whose teardown has begun.
        let Some(directory) = self.directories.get_mut(directory_id) else {
            return Some(unwanted());
        };
        if DIRECTORY_TEARDOWN_STAGES.contains(&directory.stage.as_str()) {
            return Some(unwanted());
        }
        if let Some(group_id) = security_group_id {
            if let Some(settings) = directory.vpc_settings.as_mut() {
                settings.security_group_id = Some(group_id.clone());
            } else if let Some(settings) = directory.connect_settings.as_mut() {
                settings.security_group_id = Some(group_id);
            }
        }
        directory.provisioned_network_interfaces = interfaces;
        self.refresh_server_addresses(directory_id);
        None
    }

    /// Re-read the addresses the directory `directory_id`'s domain controllers answer at off
    /// its own placement record.
    ///
    /// The same derivation a placement makes ([`Self::place_domain_controllers`]): the server
    /// in a subnet holds the address of the interface placed there, counted on for a second
    /// server of that same subnet, so re-reading it once the interfaces have landed is what
    /// makes the address a controller reports and the address its interface really holds one
    /// value. A controller whose subnet no interface was placed in keeps the address counted
    /// out of that subnet's own block, which is the same answer as before.
    fn refresh_server_addresses(&mut self, directory_id: &str) {
        let Some(directory) = self.directories.get(directory_id) else {
            return;
        };
        // Counted in PLACEMENT order, one round per subnet, so each controller is given the
        // address of its own position in its own subnet — the position the placement counted
        // it at.
        let mut ordinals: BTreeMap<String, u32> = BTreeMap::new();
        let mut addressed: Vec<(String, Option<String>, Option<String>)> = Vec::new();
        for controller in directory.domain_controllers_in_placement_order() {
            let subnet_id = controller.subnet_id.clone();
            let ordinal = match subnet_id.as_deref() {
                Some(subnet) => {
                    let ordinal = ordinals.entry(subnet.to_string()).or_default();
                    let at = *ordinal;
                    *ordinal = ordinal.saturating_add(1);
                    at
                }
                None => 0,
            };
            addressed.push((
                controller.domain_controller_id.clone(),
                directory.server_address_in(subnet_id.as_deref(), ordinal),
                directory.server_ipv6_address_in(subnet_id.as_deref(), ordinal),
            ));
        }
        let Some(directory) = self.directories.get_mut(directory_id) else {
            return;
        };
        for (domain_controller_id, address, address_v6) in addressed {
            if let Some(controller) = directory.domain_controllers.get_mut(&domain_controller_id) {
                controller.dns_ip_addr = address;
                controller.dns_ipv6_addr = address_v6;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// One interface a build placed, as the owner of network interfaces answered it.
    fn placed(subnet_id: &str, interface_id: &str) -> (String, ServerInterface) {
        (
            subnet_id.to_string(),
            ServerInterface {
                interface_id: interface_id.to_string(),
                private_ip: Some("10.0.0.4".to_string()),
            },
        )
    }

    /// One row of the table below: what a build had made in the services that own the
    /// directory's network by the time it landed.
    struct Row {
        case: &'static str,
        /// The group the owner of security groups minted for it, if it minted one.
        group_id: Option<&'static str>,
        /// The interfaces the owner of network interfaces placed, keyed by subnet.
        interfaces: Vec<(String, ServerInterface)>,
    }

    /// RULE: a build that lands on a directory the store NO LONGER HOLDS answers back
    /// everything it made in the services that own it, so the caller releases it there —
    /// nothing a build created for a directory that is gone is left behind.
    ///
    /// The rows differ along what the build had made by the time it landed: a group and its
    /// interfaces, a group alone (a placement the owner of subnets resolved nothing for), and
    /// interfaces alone (a group the owner of security groups did not mint).
    #[test]
    fn a_build_landing_on_a_directory_the_store_no_longer_holds_answers_it_back_for_release() {
        let rows: [Row; 3] = [
            Row {
                case: "a group and one interface per subnet",
                group_id: Some("sg-00000000000000001"),
                interfaces: vec![
                    placed("subnet-00000000000000001", "eni-00000000000000001"),
                    placed("subnet-00000000000000002", "eni-00000000000000002"),
                ],
            },
            Row {
                case: "a group alone",
                group_id: Some("sg-00000000000000003"),
                interfaces: Vec::new(),
            },
            Row {
                case: "interfaces alone",
                group_id: None,
                interfaces: vec![placed("subnet-00000000000000004", "eni-00000000000000004")],
            },
        ];

        for Row {
            case,
            group_id,
            interfaces,
        } in rows
        {
            // A store that holds no directory at all, which is what a build landing after the
            // teardown chain has run out finds.
            let mut store = ComAmazonawsDirectoryserviceDirectoryservice20150416State::default();
            let expected_interfaces: Vec<String> = interfaces
                .iter()
                .map(|(_, interface)| interface.interface_id.clone())
                .collect();
            let answered = store.record_provisioned_network(
                "d-0123456789",
                group_id.map(str::to_string),
                interfaces.into_iter().collect(),
            );
            let unwanted = answered.unwrap_or_else(|| {
                panic!(
                    "case {case:?}: expected the build to answer what it made back for release, \
                     got nothing to release"
                )
            });
            assert_eq!(
                unwanted.security_group_id.as_deref(),
                group_id,
                "case {case:?}: expected the group the build made to be released, got {unwanted:?}"
            );
            assert_eq!(
                unwanted.network_interface_ids, expected_interfaces,
                "case {case:?}: expected every interface the build placed to be released, got \
                 {unwanted:?}"
            );
            assert_eq!(
                unwanted.directory_id, "d-0123456789",
                "case {case:?}: expected the release to name the directory the build was for, \
                 got {unwanted:?}"
            );
            assert!(
                store.directories.is_empty(),
                "case {case:?}: expected a store that holds no directory to stay that way, got \
                 {:?}",
                store.directories.keys().collect::<Vec<_>>()
            );
        }
    }
}
