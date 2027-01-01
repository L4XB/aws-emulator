// SPDX-License-Identifier: CC0-1.0

//! The INSTANCE METADATA SERVICE of one instance's guest, and the programs of that guest
//! which read it.
//!
//! # Why a guest needs one
//!
//! An instance's own facts are published TO its guest, at a link-local address only that
//! guest can reach, and a program inside the guest is how they are read: "this document can
//! be found by running the following command from the instance", followed by a `curl` of
//! that address, is how Amazon ECS's `RegisterContainerInstance` documents obtaining the
//! identity document an agent registers with, and the same address publishes the instance's
//! id, its image, its type, its addresses and the zone it is in. A guest with no metadata
//! service has no way to answer "which machine am I", so every agent inside it — the ECS
//! container agent, cloud-init's own scripts, anything a Run Command sends — is stuck.
//!
//! # What is real here
//!
//! Every value is read off the STORED instance ([`GuestMachine`], the one reading of what a
//! guest knows about its machine): the id, the image, the type, the architecture, the
//! addresses, the zone and the Region of that zone, the instant it was launched, the
//! metadata options its launch chose, and the IAM instance profile it runs as — the profile
//! this store holds for it, the name of the role that profile carries and the CREDENTIALS of
//! that role, which are the facts of the machine another service owns
//! ([`GuestMachine::running_as`]). Nothing is echoed from a request, and nothing is answered
//! for a fact the record does not carry — a path whose value the instance has none of is a
//! `404` rather than an invented value, which is why an instance running as no profile
//! publishes no `iam/` category at all. The credentials published UNDER a role's name are a
//! SESSION of that role minted by the token service ([`super::instance_role_credentials`]),
//! handed to the machine by the caller that reaches its guest: a credential is minted by the
//! credential store, never by a reader, so a machine nothing minted one for publishes none.
//!
//! The identity document is SIGNED: [`identity_document_signature`] is the RSASSA-PKCS1-v1_5
//! signature of the document's own bytes under a 2048-bit key this process generates once
//! (the shared signer in `service_common::jws_signing`, which is also what this workspace's
//! emulated OIDC issuers sign with), base64 as the metadata service publishes it. So the
//! signature really is a signature OF that document — two instances' documents carry
//! different ones, and a document that changes changes it — rather than a constant of the
//! right shape.
//!
//! # No network, no host
//!
//! The client below is a PROGRAM OF THE GUEST, performed by the same bounded, in-process
//! shell session the guest's own boot script runs in
//! ([`super::guest_console`]): it opens no socket, resolves no name and reads no host path.
//! NOTHING HERE DIALS ANYTHING — the emulator SERVES this address to its own emulated guest.
//! The wire itself — the address, the session token, the client's options and the statuses it
//! exits with — is the one every node of this emulator publishes
//! ([`::service_common::instance_metadata_service`]), so this module states only what THIS
//! machine publishes: the categories below, read off the stored instance.

use ::std::sync::OnceLock;

use ::service_common::instance_metadata_service::{
    lines_of, metadata_client, PublishedInstanceMetadata, METADATA_PREFIX,
};
use ::service_common::jws_signing::{SigningKey, RS256};
use ::service_common::posix_shell_session::EnvironmentPrograms;

use super::guest_console::{guest_mac_address, GuestInstanceProfile, GuestMachine};
use super::{iso8601_utc, region_of_zone_name};

pub use ::service_common::instance_metadata_service::{
    metadata_address, METADATA_ADDRESS_OCTETS, METADATA_CLIENT, METADATA_TOKEN_HEADER,
    METADATA_TOKEN_PATH, METADATA_TOKEN_TTL_HEADER,
};

/// The path the instance profile the machine runs as is published at ("information about the
/// IAM instance profile associated with the instance", Amazon EC2 User Guide, "Instance
/// metadata categories").
pub const IAM_INFO_PATH: &str = "/latest/meta-data/iam/info";

/// The path the role whose credentials the guest's agents use is listed at: the category is a
/// LISTING, whose one entry is the name of that role, and the credentials themselves are
/// published under it, one path per role.
pub const IAM_SECURITY_CREDENTIALS_PATH: &str = "/latest/meta-data/iam/security-credentials";

/// The same category named RELATIVE to the metadata root — the prefix under which an
/// instance's profile credentials are published ([`IAM_SECURITY_CREDENTIALS_PATH`] is that
/// category under the service's own root).
///
/// Named once because two readers ask for it: the listing of the categories this machine
/// publishes ([`METADATA_CATEGORIES`]), and the association report that tells a client where
/// the profile's credentials are read from
/// (`IamInstanceProfileAssociation$InstanceMetadataPathPrefix`, which
/// `DisassociateIamInstanceProfile` answers with) — so the member a client derives that path
/// from and the path the metadata service really serves cannot disagree.
pub const IAM_SECURITY_CREDENTIALS_METADATA_PATH: &str = "iam/security-credentials";

/// `Code` of the `iam/info` document for an instance whose profile the metadata service
/// resolved: the word AWS's own document carries.
const IAM_INFO_SUCCESS: &str = "Success";

/// The path the instance's own PURCHASE OPTION is published at: "the purchasing option of this
/// instance" (Amazon EC2 User Guide, "Instance metadata categories"), which is how a program
/// inside the guest learns whether the machine it runs on is a Spot Instance — and so whether
/// it can be interrupted at all.
///
/// Published on EVERY instance, because every instance was purchased somehow: the `spot` member
/// of `InstanceLifecycleType` for a Spot Instance, and the on-demand market for the rest
/// ([`GuestMachine::instance_lifecycle`]).
pub const INSTANCE_LIFECYCLE_PATH: &str = "/latest/meta-data/instance-life-cycle";

/// The path the instance's own USER DATA is published at: "the user data to make available to
/// the instance" (`RunInstancesRequest$UserData`) is served to the guest at `/latest/user-data`,
/// which is where the init system fetches the program it runs from and where any other agent
/// inside the machine reads the bootstrap input the launch carried.
///
/// It sits outside the `meta-data` tree, so it is published on its own rather than as one of the
/// categories under it; an instance launched with no user data publishes nothing at it, which is
/// the `404` such an instance's metadata service answers.
pub const USER_DATA_PATH: &str = "/latest/user-data";

/// The path the placement group the instance is in is published at ("the name of the placement
/// group in which the instance is placed", Amazon EC2 User Guide, "Instance metadata
/// categories"), which is what a program inside the guest reads its own failure domain from.
pub const PLACEMENT_GROUP_NAME_PATH: &str = "/latest/meta-data/placement/group-name";

/// The path the partition of that group the instance was placed in is published at: "the number
/// of the partition that the instance is in", which is "valid only if the placement group
/// strategy is set to `partition`" (`Placement$PartitionNumber`) — so only an instance that
/// really is in a partition publishes one.
pub const PLACEMENT_PARTITION_NUMBER_PATH: &str =
    "/latest/meta-data/placement/partition-number";

/// The prefix the instance's own NETWORK INTERFACES are published under, one category per
/// interface, keyed by the MAC address of that interface: "network/interfaces/macs/mac/local-ipv4s
/// — the private IPv4 addresses associated with the interface" (Amazon EC2 User Guide, "Instance
/// metadata categories"), which is where a program inside the guest reads back the addresses the
/// control plane assigned its interface.
///
/// The MAC is the key because it is the one identity the API and the guest's own kernel share for
/// one interface ([`super::guest_network_devices`]).
pub const NETWORK_INTERFACE_MACS_PREFIX: &str = "/latest/meta-data/network/interfaces/macs";

/// The paths published UNDER one interface's MAC, each read off the device that interface is: the
/// MAC itself, the interface's own id, the addresses it holds, the position it is attached at, and
/// the subnet and VPC it sits in with that subnet's own IPv4 block.
const NETWORK_INTERFACE_DEVICE_NUMBER: &str = "device-number";
const NETWORK_INTERFACE_ID: &str = "interface-id";
const NETWORK_INTERFACE_LOCAL_IPV4S: &str = "local-ipv4s";
const NETWORK_INTERFACE_MAC: &str = "mac";
const NETWORK_INTERFACE_SUBNET_ID: &str = "subnet-id";
const NETWORK_INTERFACE_SUBNET_IPV4_CIDR_BLOCK: &str = "subnet-ipv4-cidr-block";
const NETWORK_INTERFACE_VPC_ID: &str = "vpc-id";

/// Those paths in the order the listing of one interface's category names them (alphabetically, as
/// a directory listing is). A path the interface has no value for is left out of the listing by
/// the reader below, exactly as every other category here is.
const NETWORK_INTERFACE_CATEGORIES: &[&str] = &[
    NETWORK_INTERFACE_DEVICE_NUMBER,
    NETWORK_INTERFACE_ID,
    NETWORK_INTERFACE_LOCAL_IPV4S,
    NETWORK_INTERFACE_MAC,
    NETWORK_INTERFACE_SUBNET_ID,
    NETWORK_INTERFACE_SUBNET_IPV4_CIDR_BLOCK,
    NETWORK_INTERFACE_VPC_ID,
];

/// The path the signed identity document of the instance is published at
/// (`RegisterContainerInstanceRequest$instanceIdentityDocument`).
pub const IDENTITY_DOCUMENT_PATH: &str = "/latest/dynamic/instance-identity/document";

/// The path its signature is published at
/// (`RegisterContainerInstanceRequest$instanceIdentityDocumentSignature`).
pub const IDENTITY_SIGNATURE_PATH: &str = "/latest/dynamic/instance-identity/signature";

/// The prefix of the paths that publish this instance's identity.
const IDENTITY_PREFIX: &str = "/latest/dynamic/instance-identity";

/// The category the SSH public keys PUSHED at the instance are published under (Amazon EC2
/// User Guide, "Instance metadata categories"): the keys EC2 Instance Connect pushed, which
/// is how a program inside the guest — the authorized-keys command the SSH daemon runs —
/// learns which key a connection may present.
pub const MANAGED_SSH_KEYS_PREFIX: &str = "/latest/meta-data/managed-ssh-keys";

/// The path under it that publishes the keys which are still usable, one path per OS user
/// they were pushed for: a key's own lifetime is what makes it one of the ACTIVE keys.
pub const ACTIVE_SSH_KEYS_PATH: &str = "/latest/meta-data/managed-ssh-keys/active-keys";

/// That path's own last segment, which is how the category above LISTS it.
const ACTIVE_SSH_KEYS_SEGMENT: &str = "active-keys";

/// How the listing of a metadata category names a path UNDER it, which is how a published
/// listing names a directory rather than a value.
const CATEGORY_SEPARATOR: char = '/';

/// `version` of the identity document this metadata service publishes: the schema version
/// AWS's own documents carry.
pub const IDENTITY_DOCUMENT_VERSION: &str = "2017-09-30";

/// What one instance's GUEST publishes at the metadata address: the machine's own facts, read
/// off the stored instance.
///
/// Holds the machine and nothing else — no store guard, no engine and no host handle is
/// reachable from a program.
#[derive(Debug)]
pub struct GuestPrograms {
    /// The machine whose metadata these programs publish.
    machine: GuestMachine,
}

/// The programs the guest of `machine` has installed in it, for a session that runs a
/// program of that guest.
///
/// The ONE construction of them, so the boot's own user-data program and a command something
/// later sends the guest read the same machine through the same client.
#[must_use]
pub fn guest_programs(machine: &GuestMachine) -> Box<dyn EnvironmentPrograms> {
    metadata_client(Box::new(GuestPrograms {
        machine: machine.clone(),
    }))
}

impl PublishedInstanceMetadata for GuestPrograms {
    /// "Indicates whether the HTTP metadata endpoint on your instances is enabled or
    /// disabled" (`InstanceMetadataOptionsResponse$HttpEndpoint`): nothing answers at the
    /// address on an instance whose launch turned it off.
    fn endpoint_enabled(&self) -> bool {
        self.machine.metadata_endpoint_enabled
    }

    /// "If the state is `required`, you must send a session token with any instance metadata
    /// retrieval requests" (`InstanceMetadataOptionsResponse$HttpTokens`).
    fn token_required(&self) -> bool {
        self.machine.metadata_token_required
    }

    /// The value this machine's metadata service publishes at `path`, as the lines it
    /// answers with, and `None` for a path it publishes nothing at.
    ///
    /// The paths are the instance-metadata categories AWS publishes (Amazon EC2 User Guide,
    /// "Instance metadata categories"), each answered off the stored instance; a category
    /// whose value this instance has none of is published by neither the listing nor the
    /// path itself.
    fn published(&self, path: &str) -> Option<Vec<String>> {
        let machine = &self.machine;
        let one = |value: String| Some(vec![value]);
        match path {
            METADATA_PREFIX => Some(
                METADATA_CATEGORIES
                    .iter()
                    .filter(|category| {
                        self.published(&format!("{METADATA_PREFIX}/{category}"))
                            .is_some()
                    })
                    .map(|category| (*category).to_string())
                    .collect(),
            ),
            IDENTITY_PREFIX => Some(
                [IDENTITY_DOCUMENT_PATH, IDENTITY_SIGNATURE_PATH]
                    .into_iter()
                    .filter(|published| self.published(published).is_some())
                    .filter_map(|published| published.rsplit('/').next())
                    .map(str::to_string)
                    .collect(),
            ),
            "/latest/meta-data/ami-id" => machine.image_id.clone().map(|id| vec![id]),
            // What the LAUNCH handed the machine, served outside the `meta-data` tree: the bytes
            // the init system fetches the program it runs from ([`USER_DATA_PATH`]). An instance
            // launched with none publishes nothing here.
            USER_DATA_PATH => machine.user_data.as_deref().map(lines_of),
            "/latest/meta-data/instance-id" => one(machine.instance_id.clone()),
            "/latest/meta-data/instance-type" => one(machine.instance_type.clone()),
            // HOW this machine was purchased, read off the stored instance like every other
            // category here: a Spot Instance publishes the `spot` lifecycle, every other
            // instance the on-demand market. The interruption-notice categories under
            // `/latest/meta-data/spot/` are a different fact — whether an interruption has been
            // SCHEDULED — and a healthy machine publishes none of them.
            INSTANCE_LIFECYCLE_PATH => one(machine.instance_lifecycle.clone()),
            "/latest/meta-data/local-ipv4" => one(machine.private_ip.clone()),
            "/latest/meta-data/local-hostname" | "/latest/meta-data/hostname" => {
                one(machine.private_dns_name.clone())
            }
            "/latest/meta-data/public-ipv4" => machine.public_ip.clone().map(|ip| vec![ip]),
            "/latest/meta-data/mac" => one(guest_mac_address(machine)),
            // The interfaces of this instance, keyed by the MAC each of them presents: the
            // listing names one category per interface, as a directory listing names the
            // directories under it.
            NETWORK_INTERFACE_MACS_PREFIX => Some(
                self.interface_devices()
                    .map(|device| format!("{}{CATEGORY_SEPARATOR}", device.mac_address))
                    .collect(),
            ),
            "/latest/meta-data/placement/availability-zone" => {
                one(machine.availability_zone.clone())
            }
            "/latest/meta-data/placement/region" => {
                one(region_of_zone_name(&machine.availability_zone).to_string())
            }
            // WHERE the launch placed the machine, which is what a client spreading instances
            // over failure domains confirms inside the guest rather than only in the instance
            // record. An instance in no placement group is in no partition either, so neither
            // path publishes anything for one — the `404` of a category this machine has no
            // value for, as every other category here answers.
            PLACEMENT_GROUP_NAME_PATH => machine
                .placement_group_name
                .clone()
                .map(|group_name| vec![group_name]),
            PLACEMENT_PARTITION_NUMBER_PATH => machine
                .placement_partition_number
                .map(|partition_number| vec![partition_number.to_string()]),
            // The profile the machine runs as, and the role it carries: an instance that runs
            // as no profile publishes neither, which is what the metadata service of such an
            // instance answers (the category is simply not there).
            IAM_INFO_PATH => machine.instance_profile.as_ref().map(iam_info),
            IAM_SECURITY_CREDENTIALS_PATH => machine
                .instance_profile
                .as_ref()
                .and_then(|profile| profile.role_name.clone())
                .map(|role_name| vec![role_name]),
            IDENTITY_DOCUMENT_PATH => one(identity_document(machine)),
            // The keys pushed at this instance, published as the category under which an
            // authorized-keys command inside the guest reads them. Whether a key is still one
            // of the ACTIVE keys is decided when the read is made, so a machine whose pushed
            // keys have all run out publishes neither the category nor any user under it —
            // exactly as a machine nothing was ever pushed a key at does.
            MANAGED_SSH_KEYS_PREFIX => self
                .active_keys()
                .map(|_| vec![format!("{ACTIVE_SSH_KEYS_SEGMENT}{CATEGORY_SEPARATOR}")]),
            ACTIVE_SSH_KEYS_PATH => self.active_keys().map(|(keys, now)| {
                super::guest_managed_ssh_keys::users_with_keys(&keys, now)
                    .into_iter()
                    .map(|user| format!("{user}{CATEGORY_SEPARATOR}"))
                    .collect()
            }),
            // The published signature is base64 text of the document's signature, which is
            // the form the operations that take one accept.
            IDENTITY_SIGNATURE_PATH => identity_document_signature(&identity_document(machine))
                .map(|signature| vec![signature]),
            // The CREDENTIALS of the role the machine runs as, published UNDER that role's
            // name: "applications on the instance retrieve the security credentials provided
            // by the role from the instance metadata item
            // `iam/security-credentials/<role-name>`" (Amazon EC2 User Guide, "Use an IAM
            // role to grant permissions to applications running on Amazon EC2 instances").
            // The credentials are the ones minted for this machine
            // ([`super::instance_role_credentials`]) — a credential is minted by the token
            // service, never by a reader — so a machine nothing minted one for publishes
            // nothing here, and so does a read under any other name than the role's.
            other => other
                .strip_prefix(IAM_SECURITY_CREDENTIALS_PATH)
                .and_then(|under| under.strip_prefix('/'))
                .and_then(|role_name| role_credentials(machine, role_name))
                // The keys one OS USER has on this machine, which is what the command that
                // answers the SSH daemon's "which keys may this user present" reads: the
                // pushed key material itself, one line per key, newest push first. A user
                // nothing active was pushed for publishes nothing here, so a read of it is
                // the metadata service's own 404 rather than an empty answer.
                .or_else(|| {
                    let os_user = other
                        .strip_prefix(ACTIVE_SSH_KEYS_PATH)?
                        .strip_prefix(CATEGORY_SEPARATOR)?;
                    let (keys, now) = self.active_keys()?;
                    let published =
                        super::guest_managed_ssh_keys::keys_of_user(&keys, os_user, now);
                    (!published.is_empty()).then_some(published)
                })
                // ... and what one INTERFACE of the instance publishes about itself, read under
                // the MAC address that interface presents: a MAC no interface of this machine
                // carries publishes nothing, which is the metadata service's own 404 for a
                // category this machine has no value for.
                .or_else(|| self.published_interface_path(other)),
        }
    }
}

impl GuestPrograms {
    /// The devices of this machine that are INTERFACES OF THE ACCOUNT, which are the ones the
    /// `network/interfaces/macs/` categories are published for: the machine's loopback is a device
    /// of the guest and no interface of the account, so nothing is published for it.
    fn interface_devices(
        &self,
    ) -> impl Iterator<Item = &super::guest_network_devices::GuestNetworkDevice> {
        self.machine
            .network_devices
            .iter()
            .filter(|device| device.is_network_interface())
    }

    /// What `path` publishes about ONE interface of this machine, or `None` when it is no path
    /// under [`NETWORK_INTERFACE_MACS_PREFIX`], names a MAC no interface of this machine carries,
    /// or names a value that interface has none of.
    ///
    /// The category of one interface LISTS the paths under it, and each of those paths is read off
    /// the device that interface is ([`super::guest_network_devices::GuestNetworkDevice`]) — so
    /// the addresses the guest reads back here are the ones the interface record holds and
    /// `DescribeNetworkInterfaces` reports.
    fn published_interface_path(&self, path: &str) -> Option<Vec<String>> {
        let under = path
            .strip_prefix(NETWORK_INTERFACE_MACS_PREFIX)?
            .strip_prefix(CATEGORY_SEPARATOR)?;
        let (mac_address, category) = match under.split_once(CATEGORY_SEPARATOR) {
            Some((mac_address, category)) => (mac_address, Some(category)),
            None => (under, None),
        };
        let device = self
            .interface_devices()
            .find(|device| device.mac_address == mac_address)?;
        let Some(category) = category else {
            // The interface's own category, which LISTS the paths under it: one that this
            // interface has no value for is left out, as it is for every other listing here.
            return Some(
                NETWORK_INTERFACE_CATEGORIES
                    .iter()
                    .filter(|under| {
                        self.published(&format!(
                            "{NETWORK_INTERFACE_MACS_PREFIX}{CATEGORY_SEPARATOR}{mac_address}\
                             {CATEGORY_SEPARATOR}{under}"
                        ))
                        .is_some()
                    })
                    .map(|under| (*under).to_string())
                    .collect(),
            );
        };
        let one = |value: String| Some(vec![value]);
        match category {
            NETWORK_INTERFACE_DEVICE_NUMBER => one(device.device_number.to_string()),
            NETWORK_INTERFACE_ID => one(device.network_interface_id.clone()),
            // "The private IPv4 addresses associated with the interface": one per line, the
            // interface's primary address first, which is the order the device holds them in.
            NETWORK_INTERFACE_LOCAL_IPV4S => {
                (!device.addresses.is_empty()).then(|| device.addresses.clone())
            }
            NETWORK_INTERFACE_MAC => one(device.mac_address.clone()),
            NETWORK_INTERFACE_SUBNET_ID => device.subnet_id.clone().map(|value| vec![value]),
            NETWORK_INTERFACE_SUBNET_IPV4_CIDR_BLOCK => device
                .subnet_ipv4_cidr_block
                .clone()
                .map(|value| vec![value]),
            NETWORK_INTERFACE_VPC_ID => device.vpc_id.clone().map(|value| vec![value]),
            _ => None,
        }
    }

    /// The keys pushed at this machine that are still usable, with the instant they were read
    /// as of — and `None` when the machine has none, which is a category it publishes nothing
    /// of at all.
    ///
    /// The ONE reading every published path above takes, so the category's listing, the users
    /// it names and the keys one of those users has cannot disagree about which keys a machine
    /// still has.
    fn active_keys(
        &self,
    ) -> Option<(
        Vec<super::guest_managed_ssh_keys::ManagedSshKey>,
        ::std::time::SystemTime,
    )> {
        let now = ::std::time::SystemTime::now();
        let active: Vec<_> = self
            .machine
            .managed_ssh_keys
            .iter()
            .filter(|key| key.active_at(now))
            .cloned()
            .collect();
        (!active.is_empty()).then_some((active, now))
    }
}

/// The credentials document the machine publishes under the role name `role_name`, or `None`
/// when it publishes none there: a machine running as no profile, one whose role nothing
/// minted credentials for, and a name that is not the role the credentials belong to.
///
/// The document itself is composed through the ONE statement of that wire this workspace has
/// ([`::service_common::instance_metadata_service::role_credentials_document`]): its members are
/// the ones AWS's own document carries (Amazon EC2 User Guide, "Instance metadata categories"),
/// each read off the minted session — `LastUpdated` is when the session was minted and
/// `Expiration` when it stops being valid, and the three credential members are the token
/// service's own, nothing here constructing an access key id, a secret or a token.
fn role_credentials(machine: &GuestMachine, role_name: &str) -> Option<Vec<String>> {
    let credentials = machine
        .instance_profile
        .as_ref()?
        .role_credentials
        .as_ref()
        .filter(|credentials| credentials.role_name == role_name)?;
    Some(vec![
        ::service_common::instance_metadata_service::role_credentials_document(
            &::service_common::instance_metadata_service::RoleCredentials {
                access_key_id: &credentials.access_key_id,
                secret_access_key: &credentials.secret_access_key,
                session_token: &credentials.session_token,
                issued_at: credentials.issued_at,
                expires_at: Some(credentials.expires_at),
            },
        ),
    ])
}

/// The metadata categories the listing of [`METADATA_PREFIX`] names, in the order the
/// service lists them (alphabetically, as a directory listing is). A category this instance
/// has no value for is left out of the listing by the reader above.
const METADATA_CATEGORIES: &[&str] = &[
    "ami-id",
    "hostname",
    "iam/info",
    IAM_SECURITY_CREDENTIALS_METADATA_PATH,
    "instance-id",
    "instance-life-cycle",
    "instance-type",
    "local-hostname",
    "local-ipv4",
    "mac",
    "managed-ssh-keys",
    "network/interfaces/macs",
    "placement/availability-zone",
    "placement/group-name",
    "placement/partition-number",
    "placement/region",
    "public-ipv4",
];

/// The `iam/info` document of the instance profile a machine runs as: the members AWS's own
/// document carries (Amazon EC2 User Guide, "Instance metadata categories"), each read off
/// the profile this store holds for the instance. A member the profile has no value for is
/// left out rather than written as null, which is what the published document does.
fn iam_info(profile: &GuestInstanceProfile) -> Vec<String> {
    let mut document = ::serde_json::Map::new();
    document.insert(
        "Code".to_string(),
        ::serde_json::Value::String(IAM_INFO_SUCCESS.to_string()),
    );
    if let Some(arn) = profile.arn.clone() {
        document.insert(
            "InstanceProfileArn".to_string(),
            ::serde_json::Value::String(arn),
        );
    }
    if let Some(id) = profile.id.clone() {
        document.insert(
            "InstanceProfileId".to_string(),
            ::serde_json::Value::String(id),
        );
    }
    vec![::serde_json::Value::Object(document).to_string()]
}

/// The identity document of `machine`: the JSON document the metadata service publishes for
/// the instance, with every member read off the stored instance.
///
/// The members are the ones an AWS identity document carries (Amazon EC2 User Guide,
/// "Instance identity documents"); a member the instance has no value for is `null`, which
/// is what AWS writes for one too.
#[must_use]
pub fn identity_document(machine: &GuestMachine) -> String {
    ::serde_json::json!({
        "accountId": ::engine::emulator_account_id(),
        "architecture": machine.architecture,
        "availabilityZone": machine.availability_zone,
        "billingProducts": ::serde_json::Value::Null,
        "devpayProductCodes": ::serde_json::Value::Null,
        "imageId": machine.image_id,
        "instanceId": machine.instance_id,
        "instanceType": machine.instance_type,
        "kernelId": machine.kernel_id,
        "marketplaceProductCodes": ::serde_json::Value::Null,
        "pendingTime": identity_document_instant(machine.launch_time),
        "privateIp": machine.private_ip,
        "ramdiskId": machine.ramdisk_id,
        "region": region_of_zone_name(&machine.availability_zone),
        "version": IDENTITY_DOCUMENT_VERSION,
    })
    .to_string()
}

/// The instant `at` as the identity document renders one: an ISO-8601 UTC timestamp to the
/// SECOND, with no fractional part — the form AWS's own published document carries
/// (`"pendingTime" : "2016-11-19T16:32:11Z"`, Amazon EC2 User Guide, "Instance identity
/// documents"), and the form every reader of that document parses it in.
///
/// The instant itself is the one the store holds, truncated to the second it falls in rather
/// than rounded, so the document names the second the launch was pending in.
fn identity_document_instant(at: ::std::time::SystemTime) -> String {
    let since = at
        .duration_since(::std::time::UNIX_EPOCH)
        .unwrap_or_default();
    iso8601_utc(::std::time::UNIX_EPOCH + ::std::time::Duration::from_secs(since.as_secs()))
}

/// The signature the metadata service publishes for `document`: the RSASSA-PKCS1-v1_5
/// signature of its bytes under [`signing_key`], base64 — the form the published signature
/// takes, which is why the operations that accept one accept base64 text of a signature's
/// length.
///
/// `None` when this process could not produce a key or could not sign, in which case the
/// metadata service publishes no signature at all rather than bytes that are not one.
#[must_use]
pub fn identity_document_signature(document: &str) -> Option<String> {
    let signed = signing_key()?.sign(document.as_bytes())?;
    Some(::aws_smithy_types::base64::encode(&signed))
}

/// The key the identity documents of this emulator's instances are signed under, generated
/// ONCE for this process.
///
/// Its private half never leaves this module: the only thing anything can ask of it is a
/// signature ([`SigningKey::sign`]).
fn signing_key() -> Option<&'static SigningKey> {
    static KEY: OnceLock<Option<SigningKey>> = OnceLock::new();
    KEY.get_or_init(|| SigningKey::generate(RS256)).as_ref()
}

#[cfg(test)]
mod tests {
    use ::std::time::{Duration, SystemTime, UNIX_EPOCH};

    use super::identity_document_instant;

    /// RULE: every instant the identity document names is written as an ISO-8601 UTC timestamp
    /// to the SECOND — four-digit year, `T`, the time of day, `Z` — with no fractional part,
    /// whatever sub-second part the instant the store holds carries.
    ///
    /// The rows differ along what the rule generalises over: the sub-second part of the instant
    /// (none, the smallest there is, the microseconds a clock reading carries, the largest below
    /// a second) and the second it falls in (the epoch itself, and instants decades apart).
    #[test]
    fn the_identity_documents_instants_are_written_to_the_second() {
        // (case, the instant, the text the document carries for it)
        let rows: [(&str, SystemTime, &str); 6] = [
            ("the epoch itself", UNIX_EPOCH, "1970-01-01T00:00:00Z"),
            (
                "a whole second",
                UNIX_EPOCH + Duration::from_secs(1_479_573_131),
                "2016-11-19T16:32:11Z",
            ),
            (
                "the smallest sub-second part there is",
                UNIX_EPOCH + Duration::from_secs(1_479_573_131) + Duration::from_nanos(1),
                "2016-11-19T16:32:11Z",
            ),
            (
                "the microseconds a clock reading carries",
                UNIX_EPOCH + Duration::from_secs(1_767_217_882) + Duration::from_micros(410_079),
                "2025-12-31T21:51:22Z",
            ),
            (
                "the largest sub-second part below a second",
                UNIX_EPOCH + Duration::from_secs(1_767_217_882) + Duration::from_nanos(999_999_999),
                "2025-12-31T21:51:22Z",
            ),
            (
                "an instant decades on",
                UNIX_EPOCH + Duration::from_secs(2_524_608_000),
                "2050-01-01T00:00:00Z",
            ),
        ];

        for (case, at, expected) in rows {
            let written = identity_document_instant(at);
            assert_eq!(
                written, expected,
                "case {case:?}: expected the document to carry {expected:?}, got {written:?}"
            );
            assert!(
                !written.contains('.') && written.ends_with('Z'),
                "case {case:?}: expected an instant to the second ending in Z, got {written:?}"
            );
        }
    }
}
