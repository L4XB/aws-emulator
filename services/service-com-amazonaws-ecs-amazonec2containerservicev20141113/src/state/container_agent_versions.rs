// SPDX-License-Identifier: CC0-1.0

//! The container AGENT a host runs: the version information the host reports for it, and the
//! release an accepted agent update brings it to.
//!
//! # The rules this module implements
//!
//! `ContainerInstance$versionInfo` is "the Docker and Amazon ECS container agent version
//! information about a container instance" — `VersionInfo$agentVersion` "the version number of
//! the Amazon ECS container agent", `$agentHash` "the Git commit hash for the Amazon ECS
//! container agent build" and `$dockerVersion` "the Docker version that's running on the
//! container instance". A host whose agent this emulator provisioned therefore reports ALL
//! THREE, and each is a fact published about the IMAGE that host booted rather than a value
//! written into this service: the ECS-optimized AMI catalogue publishes, beside the id of every
//! image it recommends, the container-agent release and the container runtime that image ships
//! ([`PUBLISHED_AGENT_VERSION_LEAF`] and [`PUBLISHED_RUNTIME_VERSION_LEAF`], the leaves the
//! Amazon EC2 service holds that publication in), so the agent version a host reports and the
//! `ecs.ami-id` attribute it reports beside it cannot name two different builds.
//!
//! `UpdateContainerAgent` "updates the Amazon ECS container agent on a specified container
//! instance", and `NoUpdateAvailableException` is the refusal for an agent with nothing to
//! update to: "the agent is already running the latest version or ... it's so old that there's
//! no update path to the current version". So an update is available exactly where the CURRENT
//! release of the agent ([`LATEST_CONTAINER_AGENT_VERSION`]) is NEWER than the one the host
//! reports, compared as the semantic version the agent's releases are numbered with — and an
//! agent whose version is not one of those at all has no update path to it. The agent is
//! released on its own cadence, and an image bakes in the release that was current when that
//! image was built, so the release a host BOOTS with is at or behind the current one: the
//! update this operation makes is the one that closes that gap.
//!
//! An accepted update brings the agent to the current release: the version it reports and the
//! build identifier that goes with it move, and the DOCKER version does not — "updates the
//! Amazon ECS container agent" is an update of the agent, not of the daemon beside it.

use ::service_com_amazonaws_ec2_amazonec2::state as ec2;
use ::sha2::Digest as _;

use super::*;

/// The CURRENT container-agent release: the release `UpdateContainerAgent` brings an agent to,
/// and the one an agent already running it has nothing to update to.
///
/// The agent is released on its OWN cadence, separately from the ECS-optimized AMI catalogue:
/// each image bakes in the release that was current when that image was built
/// ([`ec2::ECS_AGENT_VERSION`], the release the published catalogue ships), and the agent's
/// releases go on from there. The two are therefore held APART — a host booted from a
/// recommended image reports the release its image baked in and is behind the current one until
/// an update lands, which is the host `UpdateContainerAgent` has an update to make for, while a
/// host already on this release is the `NoUpdateAvailableException` condition exactly ("the
/// agent is already running the latest version"). The identifier that goes with it is derived
/// from it ([`agent_build_hash`]).
pub const LATEST_CONTAINER_AGENT_VERSION: &str = "1.108.3";

/// The leaf the ECS-optimized AMI catalogue publishes the container-agent release of an image
/// under, beside that image's id — "the ECS container agent baked into that image".
const PUBLISHED_AGENT_VERSION_LEAF: &str = "ecs_agent_version";

/// The leaf the same hierarchy publishes the container RUNTIME of the image under, which is the
/// Docker daemon the agent reports beside itself.
const PUBLISHED_RUNTIME_VERSION_LEAF: &str = "ecs_runtime_version";

/// The leaf an image's own id is published under in such a hierarchy, and so the leaf that
/// binds the facts above to the image they are about.
const PUBLISHED_IMAGE_ID_LEAF: &str = "image_id";

/// How many bytes of the digest a published build identifier carries: the SHORT form
/// `VersionInfo$agentHash` is reported in, eight hexadecimal digits of it.
const AGENT_BUILD_HASH_BYTES: usize = 4;

/// What `VersionInfo$dockerVersion` prefixes the daemon's version with, as the agent reports
/// it ("the Docker version that's running on the container instance").
const REPORTED_DOCKER_VERSION_PREFIX: &str = "DockerVersion: ";

/// The build identifier published for the agent release `version`, as
/// `VersionInfo$agentHash` reports it ("the Git commit hash for the Amazon ECS container agent
/// build").
///
/// This emulator builds no agent, so the identifier it publishes for a release is DERIVED from
/// that release: stable across reads, the same for every host running the release, and
/// different for every other release — which is everything the member is read for. Spelled in
/// the short hexadecimal form the field carries ([`AGENT_BUILD_HASH_BYTES`]).
pub fn agent_build_hash(version: &str) -> String {
    let digest = ::sha2::Sha256::digest(version.as_bytes());
    ::hex::encode(&digest[..AGENT_BUILD_HASH_BYTES])
}

/// The `dockerVersion` a host reports for the runtime its image publishes
/// (`ecs_runtime_version`, "Docker version 25.0.8"): the version NUMBER out of that
/// publication, in the spelling the agent reports it in — so the daemon a host reports and the
/// runtime its image publishes cannot name two different versions.
///
/// A publication with no version number in it is reported as it stands: nothing of it is
/// invented, and the member still names the runtime the image ships.
fn reported_docker_version(published_runtime: &str) -> String {
    let number = published_runtime
        .split_whitespace()
        .next_back()
        .filter(|token| token.starts_with(|first: char| first.is_ascii_digit()));
    match number {
        Some(number) => format!("{REPORTED_DOCKER_VERSION_PREFIX}{number}"),
        None => published_runtime.to_string(),
    }
}

/// The container-agent facts the published image catalogue carries, read as the agent version
/// information a host booted from each image reports.
#[derive(Debug, Clone, Default)]
pub struct PublishedAgentCatalog {
    /// What a host booted from an image reports, keyed by that image's id.
    by_image: HashMap<String, VersionInfo>,
    /// What a host whose image publishes nothing reports: the CURRENT recommended build's
    /// agent, the newest release the catalogue publishes. `None` where the catalogue publishes
    /// no container-agent release at all, which is an estate this emulator knows nothing about
    /// the agent of.
    recommended: Option<VersionInfo>,
}

impl PublishedAgentCatalog {
    /// The `versionInfo` a host booted from `image_id` reports: the facts published about that
    /// very image where the catalogue publishes them, and otherwise the release this emulator
    /// reports for a host outside that catalogue
    /// ([`UNPUBLISHED_IMAGE_AGENT_VERSION`]) beside the runtime the recommended build ships.
    ///
    /// An ECS host runs the agent its image ships. For an image AWS publishes the agent facts of,
    /// that is those facts; for one it publishes none of, this emulator reports a host running a
    /// release BEHIND the one the recommended images ship — such an image is not one AWS keeps
    /// current ([`UNPUBLISHED_IMAGE_AGENT_VERSION`]).
    pub fn reported_version_info(&self, image_id: Option<&str>) -> Option<VersionInfo> {
        if let Some(published) = image_id.and_then(|image_id| self.by_image.get(image_id)) {
            return Some(published.clone());
        }
        // The catalogue publishes nothing about the image. A publication carrying no agent
        // release at all is an estate this emulator knows nothing about the agent of, so such a
        // host reports none either.
        let recommended = self.recommended.as_ref()?;
        Some(VersionInfo {
            agent_hash: Some(agent_build_hash(UNPUBLISHED_IMAGE_AGENT_VERSION)),
            agent_version: Some(UNPUBLISHED_IMAGE_AGENT_VERSION.to_string()),
            docker_version: recommended.docker_version.clone(),
        })
    }
}

/// The container-agent release this emulator reports for a host whose image the published
/// catalogue carries no agent facts about.
///
/// EMULATOR-CHOSEN — no publication carries it — and BELOW the release the recommended images
/// ship ([`ec2::ECS_AGENT_VERSION`]) by construction, which is the whole point of it: an image
/// AWS publishes no container-agent facts about is not one it keeps current, so a host booted
/// from one runs an older agent than a host booted from a recommended build does.
pub const UNPUBLISHED_IMAGE_AGENT_VERSION: &str = "1.94.0";

/// Read the published catalogue out of the public Systems Manager parameters the Amazon EC2
/// service publishes beside its images.
///
/// One pass over that publication: each hierarchy's `image_id` leaf names the image, and the
/// `ecs_agent_version`/`ecs_runtime_version` leaves beside it the agent and runtime that image
/// ships. A hierarchy that publishes no agent release is no container host's — the Amazon EKS
/// node images and the plain AMI aliases publish none — so nothing is recorded for it.
pub fn published_agent_catalog(
    published: &BTreeMap<String, ec2::PublicSsmParameterValue>,
) -> PublishedAgentCatalog {
    let mut catalog = PublishedAgentCatalog::default();
    for (name, value) in published {
        let Some(path) = name.strip_suffix(&format!("/{PUBLISHED_IMAGE_ID_LEAF}")) else {
            continue;
        };
        let Some(agent_version) = published
            .get(&format!("{path}/{PUBLISHED_AGENT_VERSION_LEAF}"))
            .map(|published| published.value.clone())
        else {
            continue;
        };
        let version_info = VersionInfo {
            agent_hash: Some(agent_build_hash(&agent_version)),
            agent_version: Some(agent_version),
            docker_version: published
                .get(&format!("{path}/{PUBLISHED_RUNTIME_VERSION_LEAF}"))
                .map(|published| reported_docker_version(&published.value)),
        };
        catalog
            .by_image
            .insert(value.value.clone(), version_info.clone());
        // The CURRENT build of the catalogue: the newest agent release it publishes, which is
        // the release the images it recommends ship.
        let newer = catalog
            .recommended
            .as_ref()
            .and_then(|current| current.agent_version.as_deref())
            .is_none_or(|current| is_newer_agent_version(&version_info, current));
        if newer {
            catalog.recommended = Some(version_info);
        }
    }
    catalog
}

/// How many publications one memo holds the catalogue of at once ([`AgentCatalogMemo`]).
///
/// THIS NUMBER IS THE EMULATOR'S: the publication an account resolves is ONE, and it changes
/// only when the image catalogue it is rendered from does, so a handful of entries spans every
/// publication a process reads while leaving the memo a fixed size. The entry read LAST is the
/// one kept when a further publication arrives.
const MAX_MEMOISED_CATALOGS: usize = 16;

/// The catalogue of each publication already read, so one publication is read ONCE however many
/// passes ask for it.
///
/// A pass that materialises the registrations the clock owes
/// ([`super::ec2_capacity::settle_ec2_capacity`]) runs on every reporting call of this service
/// and on every wake-up of its clock, and the catalogue it reads the agent facts out of is
/// rendered from the WHOLE published image catalogue of the Amazon EC2 service — hundreds of
/// parameters over hundreds of images, built under that service's own lock. Rendering it once
/// per pass would make every pass of this service cost that rendering and hold the other
/// service's lock for it, so every call of THAT service queues behind this one's clock; the
/// publication itself changes only when the image catalogue changes, so it is read once per
/// publication instead.
///
/// The key is a FINGERPRINT of the publication's own members
/// ([`super::ec2_capacity::agent_publication_fingerprint`]), so an entry answers for exactly the
/// publication it was read from: a catalogue is never served for a publication that has since
/// changed, and the memo holds no reference to any store.
#[derive(Debug)]
pub struct AgentCatalogMemo {
    /// The catalogues held, each under the fingerprint of the publication it was read from, the
    /// most recently read last.
    held: ::std::sync::Mutex<Vec<(u64, ::std::sync::Arc<PublishedAgentCatalog>)>>,
}

impl AgentCatalogMemo {
    /// An empty memo, which reads every publication it is first asked about.
    pub const fn new() -> Self {
        Self {
            held: ::std::sync::Mutex::new(Vec::new()),
        }
    }

    /// The catalogue of the publication `fingerprint` identifies, reading it through `read` only
    /// where this memo does not already hold that publication's.
    ///
    /// `read` is called at most once per publication, and not at all for one already held.
    pub fn catalog_of(
        &self,
        fingerprint: u64,
        read: impl FnOnce() -> BTreeMap<String, ec2::PublicSsmParameterValue>,
    ) -> ::std::sync::Arc<PublishedAgentCatalog> {
        if let Some(held) = self.held_catalog(fingerprint) {
            return held;
        }
        let catalog = ::std::sync::Arc::new(published_agent_catalog(&read()));
        if let Ok(mut held) = self.held.lock() {
            held.retain(|(key, _)| *key != fingerprint);
            held.push((fingerprint, ::std::sync::Arc::clone(&catalog)));
            while held.len() > MAX_MEMOISED_CATALOGS {
                held.remove(0);
            }
        }
        catalog
    }

    /// The catalogue held for `fingerprint`, moved to the end as the one read LAST — `None`
    /// where this memo holds none for it.
    fn held_catalog(&self, fingerprint: u64) -> Option<::std::sync::Arc<PublishedAgentCatalog>> {
        let mut held = self.held.lock().ok()?;
        let at = held.iter().position(|(key, _)| *key == fingerprint)?;
        let entry = held.remove(at);
        let catalog = ::std::sync::Arc::clone(&entry.1);
        held.push(entry);
        Some(catalog)
    }
}

impl Default for AgentCatalogMemo {
    fn default() -> Self {
        Self::new()
    }
}

/// The ONE memo the passes of this service share, so a publication read for one pass is not read
/// again for the next.
static PUBLISHED_AGENT_CATALOGS: AgentCatalogMemo = AgentCatalogMemo::new();

/// The catalogue of the publication `fingerprint` identifies, read through `read` only where no
/// earlier pass has already read that same publication ([`AgentCatalogMemo`]).
pub fn memoised_agent_catalog(
    fingerprint: u64,
    read: impl FnOnce() -> BTreeMap<String, ec2::PublicSsmParameterValue>,
) -> ::std::sync::Arc<PublishedAgentCatalog> {
    PUBLISHED_AGENT_CATALOGS.catalog_of(fingerprint, read)
}

/// Whether the agent release `version_info` carries is newer than `than`.
fn is_newer_agent_version(version_info: &VersionInfo, than: &str) -> bool {
    match (
        parsed_agent_version(version_info.agent_version.as_deref().unwrap_or_default()),
        parsed_agent_version(than),
    ) {
        (Some(candidate), Some(held)) => candidate > held,
        (Some(_), None) => true,
        _ => false,
    }
}

/// The agent release `version` names, or `None` for a value that is not one of the semantic
/// versions the agent's releases are numbered with.
fn parsed_agent_version(version: &str) -> Option<::semver::Version> {
    ::semver::Version::parse(version.trim()).ok()
}

/// Whether an agent reporting `reported` has an update to make: the release this emulator
/// publishes is newer than the one it runs.
///
/// Both halves of `NoUpdateAvailableException`'s own condition fall out of that comparison —
/// "the agent is already running the latest version", and "it's so old that there's no update
/// path to the current version", which is any version this service cannot place against the
/// release it publishes.
pub fn agent_update_available(reported: &str) -> bool {
    match (
        parsed_agent_version(reported),
        parsed_agent_version(LATEST_CONTAINER_AGENT_VERSION),
    ) {
        (Some(running), Some(published)) => published > running,
        _ => false,
    }
}

/// The refusal `UpdateContainerAgent` answers for a container instance whose PLATFORM the API
/// does not serve at all, and `None` for one it does.
///
/// The operation's own documentation bounds it by platform: "agent updates with the
/// `UpdateContainerAgent` API operation do not apply to Windows container instances. We recommend
/// that you launch new container instances to update the agent version in your Windows clusters."
/// That is no question about the release the host is running: the API has no update PATH for such
/// a host, so it is refused before its version is weighed at all.
///
/// WHICH platform the host is, is what its registration reported about the machine it runs on —
/// the operating system ([`super::ec2_capacity::ATTRIBUTE_OS_TYPE`]) — so the platform this
/// refusal is read off is the one every other reader of the host sees.
///
/// The same documentation bounds the API by ARCHITECTURE too ("the `UpdateContainerAgent` API
/// isn't supported for container instances using the Amazon ECS-optimized Amazon Linux 2 (arm64)
/// AMI"), which this refusal does NOT answer: the sentence Amazon ECS states for that condition is
/// not among the wording this emulator has, and a refusal worded differently from the service's is
/// a defect of its own, so such a host is still answered by the release it is running.
pub fn agent_update_platform_refusal(instance: &ContainerInstanceRecord) -> Option<&'static str> {
    let reported = |name: &str| {
        instance
            .attributes
            .iter()
            .find(|attribute| attribute.name == name)
            .and_then(|attribute| attribute.value.clone())
    };
    (reported(super::ec2_capacity::ATTRIBUTE_OS_TYPE).as_deref()
        == Some(super::ec2_capacity::OS_TYPE_WINDOWS))
    .then_some(WINDOWS_AGENT_UPDATE_UNSUPPORTED_MESSAGE)
}

/// `ClientException$message` for an agent update asked for on a WINDOWS container instance.
/// RECORDED wording: one fixed sentence naming the platform the update is not supported on,
/// which is the bound the operation's own documentation states ("agent updates with the
/// `UpdateContainerAgent` API operation do not apply to Windows container instances. We recommend
/// that you launch new container instances to update the agent version in your Windows
/// clusters").
pub const WINDOWS_AGENT_UPDATE_UNSUPPORTED_MESSAGE: &str =
    "Update not supported on Windows operating system.";

/// What a host reports for its agent once the update the clock owed has landed: the release
/// this emulator publishes and the build identifier that goes with it.
///
/// The DOCKER version is carried through untouched — the update is of the agent, not of the
/// daemon beside it — and so is everything else the host reported.
pub fn updated_agent_version_info(reported: Option<&VersionInfo>) -> VersionInfo {
    VersionInfo {
        agent_version: Some(LATEST_CONTAINER_AGENT_VERSION.to_string()),
        agent_hash: Some(agent_build_hash(LATEST_CONTAINER_AGENT_VERSION)),
        docker_version: reported.and_then(|reported| reported.docker_version.clone()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// One published parameter, as the catalogue holds it.
    fn published(value: &str) -> ec2::PublicSsmParameterValue {
        ec2::PublicSsmParameterValue {
            value: value.to_string(),
            published_at: None,
        }
    }

    /// RULE: the API serves an agent update only for the platform its own documentation bounds
    /// it to, so a host of the platform it names is refused whatever release it is running.
    #[test]
    fn an_agent_update_is_refused_on_a_platform_the_api_does_not_serve() {
        use super::super::container_instance_records::ContainerInstanceRecord;
        use crate::ops::types::Attribute;
        use crate::state::{container_instance_arn, reported_instant, CONTAINER_INSTANCE_ACTIVE};

        /// A registered host reporting `attributes` about the machine it runs on.
        fn host(attributes: &[(&str, &str)]) -> ContainerInstanceRecord {
            ContainerInstanceRecord {
                arn: container_instance_arn("us-west-2", "agents", "11111111"),
                instance_id: "11111111".to_string(),
                cluster_name: "agents".to_string(),
                ec2_instance_id: "i-0123456789abcdef0".to_string(),
                auto_scaling_group_name: None,
                private_ipv4_address: None,
                status: CONTAINER_INSTANCE_ACTIVE.to_string(),
                status_reason: None,
                agent_connected: true,
                version_info: None,
                agent_update_status: None,
                agent_update_due_at: None,
                agent_connection_lost_due_at: None,
                registered_resources: Vec::new(),
                attributes: attributes
                    .iter()
                    .map(|(name, value)| Attribute {
                        name: (*name).to_string(),
                        value: Some((*value).to_string()),
                        ..Attribute::default()
                    })
                    .collect(),
                platform_devices: Vec::new(),
                tags: Vec::new(),
                registered_at: reported_instant(::std::time::UNIX_EPOCH),
                host_departure_applied: false,
                version: 0,
            }
        }

        /// One row of the table below: the case, the attributes the host reports about the
        /// machine it runs on, and the refusal an agent update of it earns.
        type Row = (&'static str, Vec<(&'static str, &'static str)>, Option<&'static str>);

        let os_type = super::super::ec2_capacity::ATTRIBUTE_OS_TYPE;
        let linux = super::super::ec2_capacity::OS_TYPE_LINUX;
        let windows = super::super::ec2_capacity::OS_TYPE_WINDOWS;
        // The rows span the platforms a host reports: the one the API serves, the one it does
        // not, that one on either architecture, and a host that reported neither fact.
        let rows: [Row; 5] = [
            (
                "a 64-bit x86 Linux host",
                vec![(os_type, linux), (ATTRIBUTE_CPU_ARCHITECTURE, "x86_64")],
                None,
            ),
            (
                "a Windows host",
                vec![(os_type, windows), (ATTRIBUTE_CPU_ARCHITECTURE, "x86_64")],
                Some(WINDOWS_AGENT_UPDATE_UNSUPPORTED_MESSAGE),
            ),
            (
                // The API does not serve this host either, and Amazon ECS words that refusal
                // in a sentence this emulator does not have, so it answers by release instead
                // ([`agent_update_platform_refusal`]).
                "a 64-bit Arm Linux host",
                vec![(os_type, linux), (ATTRIBUTE_CPU_ARCHITECTURE, "arm64")],
                None,
            ),
            (
                "a Windows host on 64-bit Arm, which the operating system answers for",
                vec![(os_type, windows), (ATTRIBUTE_CPU_ARCHITECTURE, "arm64")],
                Some(WINDOWS_AGENT_UPDATE_UNSUPPORTED_MESSAGE),
            ),
            ("a host reporting neither fact", Vec::new(), None),
        ];
        for (case, attributes, refusal) in rows {
            let answer = agent_update_platform_refusal(&host(&attributes));
            assert_eq!(
                answer, refusal,
                "case {case:?}: expected {refusal:?}, got {answer:?}"
            );
        }
    }

    /// RULE: the release a host BOOTS with is behind the current release of the agent, whichever
    /// image it booted, so the update is available for it; the current release itself has nothing
    /// to update to.
    #[test]
    fn every_release_a_host_boots_with_is_behind_the_current_one() {
        // The rows are the two releases a host of this emulator can boot with: the one the
        // published catalogue bakes into a recommended image, and the one reported for an image
        // the catalogue publishes no agent facts about.
        let rows: [(&str, &str); 2] = [
            ("the release a recommended image bakes in", ec2::ECS_AGENT_VERSION),
            (
                "the release a host outside the published catalogue reports",
                UNPUBLISHED_IMAGE_AGENT_VERSION,
            ),
        ];
        for (case, booted) in rows {
            assert!(
                agent_update_available(booted),
                "case {case:?}: expected an update to be available for {booted}, behind the \
                 current release {LATEST_CONTAINER_AGENT_VERSION}"
            );
        }
        assert!(
            !agent_update_available(LATEST_CONTAINER_AGENT_VERSION),
            "expected no update to be available for the current release \
             ({LATEST_CONTAINER_AGENT_VERSION})"
        );
    }

    /// RULE: an update is available exactly where the current release of the agent is newer
    /// than the one the host reports, over the semantic versions the agent's releases are
    /// numbered with — and a value that is not one of those has no update path to it.
    #[test]
    fn an_update_is_available_only_for_an_agent_older_than_the_current_release() {
        // The rows span what the rule generalises over: releases below the current one in each
        // component, the current one itself, releases above it in each component, and the
        // values that are not releases at all. They are stated against the current release of
        // the agent, which is the one the comparison is made against.
        let rows: [(&str, &str, bool); 10] = [
            ("a release far below the current one", "1.0.0", true),
            ("a patch below", "1.108.2", true),
            ("a minor below", "1.107.0", true),
            ("the current release itself", LATEST_CONTAINER_AGENT_VERSION, false),
            ("a patch above", "1.108.4", false),
            ("a minor above", "1.109.0", false),
            ("a major above", "2.0.0", false),
            ("no version at all", "", false),
            ("a version with no patch component", "1.108", false),
            ("a version that is not a number", "custom-build", false),
        ];
        for (case, reported, expected) in rows {
            let available = agent_update_available(reported);
            assert_eq!(
                available, expected,
                "case {case:?}: expected an update available {expected}, got {available}"
            );
        }
    }

    /// RULE: the version information a host reports is the one published about the IMAGE it
    /// booted, complete with the build identifier of that release and the Docker daemon the
    /// image ships; a host whose image publishes none reports a release behind the recommended
    /// one, which is the host an agent update has something to do for.
    #[test]
    fn a_host_reports_the_agent_its_image_publishes() {
        let published_names: BTreeMap<String, ec2::PublicSsmParameterValue> = [
            (
                "/aws/service/ecs/optimized-ami/amazon-linux-2/recommended/image_id",
                published("ami-00000000000000001"),
            ),
            (
                "/aws/service/ecs/optimized-ami/amazon-linux-2/recommended/ecs_agent_version",
                published("1.90.0"),
            ),
            (
                "/aws/service/ecs/optimized-ami/amazon-linux-2/recommended/ecs_runtime_version",
                published("Docker version 24.0.9"),
            ),
            (
                "/aws/service/ecs/optimized-ami/amazon-linux-2023/recommended/image_id",
                published("ami-00000000000000002"),
            ),
            (
                "/aws/service/ecs/optimized-ami/amazon-linux-2023/recommended/ecs_agent_version",
                published("1.97.0"),
            ),
            (
                "/aws/service/ecs/optimized-ami/amazon-linux-2023/recommended/ecs_runtime_version",
                published("Docker version 25.0.8"),
            ),
            // A hierarchy that publishes an image but no agent release: no container host's.
            (
                "/aws/service/eks/optimized-ami/1.33/amazon-linux-2023/recommended/image_id",
                published("ami-00000000000000003"),
            ),
            // And a plain alias, which publishes no hierarchy at all.
            (
                "/aws/service/ami-amazon-linux-latest/al2023-ami-kernel-default-x86_64",
                published("ami-00000000000000004"),
            ),
        ]
        .into_iter()
        .map(|(name, value)| (name.to_string(), value))
        .collect();
        let catalog = published_agent_catalog(&published_names);

        // The rows differ along which image a host booted: one publishing its own agent, the
        // other published build, an image publishing none, and a host reporting no image.
        let rows: [(&str, Option<&str>, &str, &str); 4] = [
            (
                "a host booted from the Amazon Linux 2 build",
                Some("ami-00000000000000001"),
                "1.90.0",
                "DockerVersion: 24.0.9",
            ),
            (
                "a host booted from the Amazon Linux 2023 build",
                Some("ami-00000000000000002"),
                "1.97.0",
                "DockerVersion: 25.0.8",
            ),
            (
                "a host booted from an image publishing no agent release",
                Some("ami-00000000000000003"),
                UNPUBLISHED_IMAGE_AGENT_VERSION,
                "DockerVersion: 25.0.8",
            ),
            (
                "a host reporting no image at all",
                None,
                UNPUBLISHED_IMAGE_AGENT_VERSION,
                "DockerVersion: 25.0.8",
            ),
        ];
        for (case, image_id, agent_version, docker_version) in rows {
            let reported = catalog
                .reported_version_info(image_id)
                .unwrap_or_else(|| panic!("case {case:?}: expected a version to be published"));
            assert_eq!(
                reported.agent_version.as_deref(),
                Some(agent_version),
                "case {case:?}: expected the agent release {agent_version:?}, got {reported:?}"
            );
            assert_eq!(
                reported.docker_version.as_deref(),
                Some(docker_version),
                "case {case:?}: expected the daemon {docker_version:?}, got {reported:?}"
            );
            assert_eq!(
                reported.agent_hash.as_deref(),
                Some(agent_build_hash(agent_version).as_str()),
                "case {case:?}: expected the build identifier of that release, got {reported:?}"
            );
        }

        // A catalogue publishing no agent release at all leaves a host with no version: there
        // is nothing recorded about the agent on it.
        let empty = published_agent_catalog(&BTreeMap::new());
        assert!(
            empty.reported_version_info(Some("ami-00000000000000001")).is_none(),
            "case \"an estate publishing no agent release\": expected no version to be reported"
        );
    }

    /// RULE: the update moves the agent's release and the identifier of its build, and leaves
    /// the Docker daemon beside it where it was.
    #[test]
    fn the_update_moves_the_agent_and_not_the_daemon() {
        let rows: [(&str, Option<VersionInfo>, Option<&str>); 3] = [
            ("a host reporting nothing at all", None, None),
            (
                "a host reporting a daemon",
                Some(VersionInfo {
                    agent_version: Some("1.90.0".to_string()),
                    agent_hash: Some("00000000".to_string()),
                    docker_version: Some("DockerVersion: 24.0.9".to_string()),
                }),
                Some("DockerVersion: 24.0.9"),
            ),
            (
                "a host reporting an agent but no daemon",
                Some(VersionInfo {
                    agent_version: Some("1.90.0".to_string()),
                    ..VersionInfo::default()
                }),
                None,
            ),
        ];
        for (case, reported, docker_version) in rows {
            let updated = updated_agent_version_info(reported.as_ref());
            assert_eq!(
                updated.agent_version.as_deref(),
                Some(LATEST_CONTAINER_AGENT_VERSION),
                "case {case:?}: expected the published release, got {updated:?}"
            );
            assert_eq!(
                updated.agent_hash.as_deref(),
                Some(agent_build_hash(LATEST_CONTAINER_AGENT_VERSION).as_str()),
                "case {case:?}: expected that release's build identifier, got {updated:?}"
            );
            assert_eq!(
                updated.docker_version.as_deref(),
                docker_version,
                "case {case:?}: expected the daemon {docker_version:?}, got {updated:?}"
            );
            // And the release the update lands on has nothing further to update to.
            assert!(
                !agent_update_available(LATEST_CONTAINER_AGENT_VERSION),
                "case {case:?}: expected no update to be available once the update landed"
            );
        }
    }

    /// RULE: the catalogue of ONE publication is read once however many passes ask for it, and a
    /// publication that has CHANGED is read again — so a pass is never served the catalogue of a
    /// publication that no longer stands, and a pass never costs a reading of one already read.
    #[test]
    fn one_publication_is_read_once_and_a_changed_one_is_read_again() {
        /// The publication of one ECS-optimized hierarchy: `image` with `agent_version`
        /// published about it.
        fn publication(
            image: &str,
            agent_version: &str,
        ) -> BTreeMap<String, ec2::PublicSsmParameterValue> {
            [
                (
                    "/aws/service/ecs/optimized-ami/amazon-linux-2/recommended/image_id",
                    published(image),
                ),
                (
                    "/aws/service/ecs/optimized-ami/amazon-linux-2/recommended/ecs_agent_version",
                    published(agent_version),
                ),
            ]
            .into_iter()
            .map(|(name, value)| (name.to_string(), value))
            .collect()
        }

        let memo = AgentCatalogMemo::new();
        let reads = ::std::cell::Cell::new(0usize);
        let image = "ami-00000000000000001";
        // The rows are the passes one process makes, in order: the first over a publication, a
        // second over the very same one, one over a publication that has changed, one back over
        // the first, and one over a publication that publishes no agent release at all.
        let rows: [(&str, u64, &str, usize, Option<&str>); 5] = [
            ("the first pass over a publication", 1, "1.90.0", 1, Some("1.90.0")),
            ("a second pass over the same publication", 1, "1.90.0", 1, Some("1.90.0")),
            ("a pass over a publication that has changed", 2, "1.97.0", 2, Some("1.97.0")),
            ("a pass back over the earlier publication", 1, "1.90.0", 2, Some("1.90.0")),
            ("a pass over a publication with no agent release", 3, "", 3, None),
        ];
        for (case, fingerprint, agent_version, expected_reads, expected) in rows {
            let catalog = memo.catalog_of(fingerprint, || {
                reads.set(reads.get() + 1);
                match agent_version.is_empty() {
                    true => BTreeMap::new(),
                    false => publication(image, agent_version),
                }
            });
            assert_eq!(
                reads.get(),
                expected_reads,
                "case {case:?}: expected the publication to have been read {expected_reads} \
                 times by now, got {}",
                reads.get(),
            );
            let reported = catalog
                .reported_version_info(Some(image))
                .and_then(|reported| reported.agent_version);
            assert_eq!(
                reported.as_deref(),
                expected,
                "case {case:?}: expected the agent release {expected:?}, got {reported:?}"
            );
        }

        // And the memo is BOUNDED: a publication dropped to make room for the ones read since is
        // read again rather than answered from an entry that is no longer there.
        for further in 0..MAX_MEMOISED_CATALOGS {
            let fingerprint = 100 + further as u64;
            memo.catalog_of(fingerprint, || {
                reads.set(reads.get() + 1);
                publication(image, "1.50.0")
            });
        }
        let case = "a publication dropped to make room for later ones";
        let before = reads.get();
        let catalog = memo.catalog_of(1, || {
            reads.set(reads.get() + 1);
            publication(image, "1.90.0")
        });
        assert_eq!(
            reads.get(),
            before + 1,
            "case {case:?}: expected it to be read again, got {} reads against {before}",
            reads.get(),
        );
        let reported = catalog
            .reported_version_info(Some(image))
            .and_then(|reported| reported.agent_version);
        assert_eq!(
            reported.as_deref(),
            Some("1.90.0"),
            "case {case:?}: expected the publication's own agent release, got {reported:?}"
        );
    }
}
