// SPDX-License-Identifier: CC0-1.0

//! The extension catalog: the released extensions this service publishes, and the rules
//! that read a version out of one.
//!
//! An extension is "a released, immutable extension package … a versioned unit of
//! compute" (the `Extension` resource), and the resource binds only `GetExtension`,
//! `ListExtensions` and `ListExtensionVersions` — a `read` and two `list`s. There is no
//! operation that publishes one, so the catalog is service DATA: seeded once with the
//! store ([`seeded_catalog`]) and only ever read.
//!
//! Everything a profile entry reports about its extension is read from here through these
//! accessors, so an entry and a catalog listing can never disagree about a display name,
//! a released version or a declared capability.

use std::collections::BTreeMap;

use crate::ops::types::*;

use super::ComAmazonawsCloudextensionsControlplaneState;

/// A released extension: its identity, and every version of it this service publishes.
#[derive(Debug, Clone)]
pub struct Extension {
    /// The `ExtensionId`, "its namespace and name joined by a colon".
    pub id: String,
    /// The `DisplayName` every reader reports for this extension.
    pub display_name: String,
    /// The long description `GetExtension` reports (`Description_2048`).
    pub description: Option<String>,
    /// Every released version, in ascending semantic-version order.
    pub versions: Vec<ExtensionVersion>,
}

/// One released version of an extension.
#[derive(Debug, Clone)]
pub struct ExtensionVersion {
    /// The `SemanticVersion` of this release.
    pub version: String,
    /// "A short summary of what the extension does, suitable for a catalog listing."
    pub overview: Option<String>,
    /// "A link to external documentation for this extension": the address the published
    /// documentation of this release is served at — `None` for a release that publishes no
    /// documentation at all.
    ///
    /// Published content, so the whole URL is held HERE and no part of it is read off the
    /// request that reports it: the documentation of a release is served by whoever
    /// published it, at one address, and a reader of the catalog is handed that address
    /// whichever endpoint it reached this service on.
    pub documentation_link: Option<String>,
    /// "Author-provided notes describing what changed in this release."
    pub release_notes: Option<String>,
    /// "The timestamp when this version was released", as epoch milliseconds.
    pub released_at_millis: i64,
    /// The configuration schema this release declares: the settings a deployer may set
    /// and the capabilities it asks the host for.
    pub configuration: Option<ExtensionConfiguration>,
}

impl Extension {
    /// The newest release this extension published, whatever any entry tracks.
    ///
    /// The highest version the catalog holds for it, compared numerically rather than by
    /// the order the records are held in. An extension with no release at all has none,
    /// which is why this answers an `Option` rather than asserting one.
    pub fn latest(&self) -> Option<&ExtensionVersion> {
        self.versions
            .iter()
            .max_by_key(|release| semantic_version(&release.version))
    }

    /// The version policy the SERVICE applies to an entry whose create states none of its
    /// own, or `None` for an extension with no release at all — there is then no line for
    /// such an entry to be placed on.
    ///
    /// `versionPolicy` "Controls which extension version this entry tracks and how it adopts
    /// new releases", and an entry is always tracking something, so a request that states no
    /// policy is served one: automatic updates ("Automatically update to newer versions that
    /// match the versionSelector", `UpdateStrategy$AUTOMATIC`) bounded to the LOWEST major
    /// line this extension publishes. An entry that asked for nothing is therefore placed on
    /// the extension's earliest published line — the conservative one, whose configuration
    /// schema and capability set are the ones the binding was written against — and adopts
    /// every later release inside it, rather than being moved onto a major line the deployer
    /// never named.
    pub fn default_version_policy(&self) -> Option<VersionPolicy> {
        Some(VersionPolicy {
            update_strategy: Some(super::UPDATE_STRATEGY_AUTOMATIC.to_string()),
            version_selector: Some(major_selector(self.lowest_published_major()?)),
        })
    }

    /// The lowest major line this extension publishes a release in, or `None` when it
    /// publishes no release whose version is readable at all.
    fn lowest_published_major(&self) -> Option<u64> {
        self.versions
            .iter()
            .filter_map(|release| semantic_version(&release.version))
            .map(|version| version.major)
            .min()
    }

    /// The release carrying exactly `version`, or `None` when this extension never
    /// published it.
    pub fn version(&self, version: &str) -> Option<&ExtensionVersion> {
        self.versions
            .iter()
            .find(|release| release.version == version)
    }

    /// The releases this extension published, NEWEST FIRST — the order a version listing
    /// reports them in — limited to the ones `selector` admits when a request carried one,
    /// and starting at the release `start` names (inclusive) when a page resumes there.
    ///
    /// Ordered by the version each release spells rather than by the order the records are
    /// held in, so `1.10.1` is reported ahead of `1.2.0`; a release whose text the version
    /// crate cannot read sorts below every readable one, so the order is total.
    ///
    /// A page resumes at the newest release no newer than `start`, which is the descending
    /// counterpart of resuming an ascending walk at a key: a position whose release the
    /// catalog no longer published would still resume at the next one rather than at the
    /// top. Text that is no selector at all admits no release, the same reading
    /// [`Self::highest_matching`] gives it.
    pub fn releases_from(
        &self,
        selector: Option<&str>,
        start: Option<&str>,
    ) -> Vec<&ExtensionVersion> {
        let prefix = match selector {
            Some(selector) => match selector_prefix(selector) {
                Some(prefix) => Some(prefix),
                None => return Vec::new(),
            },
            None => None,
        };
        let resume_at = start.map(semantic_version);
        let mut releases: Vec<&ExtensionVersion> = self
            .versions
            .iter()
            .filter(|release| {
                prefix.is_none_or(|prefix| {
                    semantic_version(&release.version)
                        .is_some_and(|version| prefix.admits(&version))
                })
            })
            .filter(|release| match &resume_at {
                None => true,
                Some(at) => semantic_version(&release.version).as_ref() <= at.as_ref(),
            })
            .collect();
        releases.sort_by_key(|release| {
            ::std::cmp::Reverse(semantic_version(&release.version))
        });
        releases
    }

    /// The highest release the selector `selector` admits, or `None` when no release
    /// matches it.
    ///
    /// A `SemanticVersionSelector` is a version PREFIX, with the segments it leaves out
    /// — or spells `x`, `X` or `*` — matching any value: `2` and `2.x` and `2.x.x` all
    /// admit every 2.y.z, `1.4` and `1.4.x` admit every 1.4.z, and `1.4.2` admits exactly
    /// one release. "If the strategy is AUTOMATIC, this allows limiting updates to patches
    /// within a minor version."
    pub fn highest_matching(&self, selector: &str) -> Option<&ExtensionVersion> {
        let prefix = selector_prefix(selector)?;
        self.versions
            .iter()
            .filter(|release| {
                semantic_version(&release.version)
                    .is_some_and(|version| prefix.admits(&version))
            })
            .max_by_key(|release| semantic_version(&release.version))
    }
}

impl ExtensionVersion {
    /// The settings this release declares, in declaration order.
    pub fn settings(&self) -> &[Setting] {
        self.configuration
            .as_ref()
            .and_then(|configuration| configuration.settings.as_deref())
            .unwrap_or_default()
    }

    /// The capabilities this release declares at its top level, in declaration order.
    pub fn capabilities(&self) -> &[Capability] {
        self.configuration
            .as_ref()
            .and_then(|configuration| configuration.capabilities.as_deref())
            .unwrap_or_default()
    }

    /// The interfaces this release declares, in declaration order: "The interfaces this
    /// extension serves to clients."
    pub fn interfaces(&self) -> &[Interface] {
        self.configuration
            .as_ref()
            .and_then(|configuration| configuration.interfaces.as_deref())
            .unwrap_or_default()
    }

    /// The approved specification of the capability at `path`, or `None` when this release
    /// declares no capability there.
    ///
    /// A `CapabilityPath` is dotted, so a path's last segment names a capability and the
    /// segments before it name the group settings it is declared inside (`GroupSetting`
    /// carries its own `capabilities`).
    pub fn capability_at(&self, path: &str) -> Option<&CapabilityDefinition> {
        let mut segments = path.split('.').peekable();
        let mut settings: &[Setting] = self.settings();
        let mut capabilities: &[Capability] = self.capabilities();
        while let Some(segment) = segments.next() {
            if segments.peek().is_none() {
                return capabilities
                    .iter()
                    .find(|capability| capability.id == segment)
                    .map(|capability| &capability.definition);
            }
            let group = settings
                .iter()
                .find(|setting| setting.id == segment)
                .and_then(|setting| match &setting.definition {
                    SettingDefinition::Group(group) => Some(group),
                    _ => None,
                })?;
            settings = &group.settings;
            capabilities = group.capabilities.as_deref().unwrap_or_default();
        }
        None
    }

    /// The dotted paths of every capability this release declares as MANDATORY — "Whether
    /// this capability is mandatory for the extension to function. Defaults to false." —
    /// that `approved` does not name, in declaration order.
    ///
    /// A capability "must be explicitly approved by the deployer before the extension can
    /// use them", so a mandatory one the approvals leave out is a capability the extension
    /// cannot function without and was never granted. The path of each is the one
    /// [`Self::capability_at`] resolves: the capability's own id, prefixed by the ids of the
    /// group settings it is declared inside.
    pub fn unapproved_required_capabilities(&self, approved: &[String]) -> Vec<String> {
        let mut missing = Vec::new();
        collect_required_capabilities(self.capabilities(), self.settings(), "", &mut missing);
        missing.retain(|path| !approved.iter().any(|granted| granted == path));
        missing
    }

    /// This release as the `ExtensionSummary` the list operations report.
    pub fn summary(&self, extension: &Extension) -> ExtensionSummary {
        ExtensionSummary {
            id: extension.id.clone(),
            display_name: extension.display_name.clone(),
            arn: super::extension_arn(&extension.id),
            version: self.version.clone(),
            overview: self.overview.clone(),
            documentation_link: self.documentation_link.clone(),
            release_notes: self.release_notes.clone(),
            released_at: super::timestamp(self.released_at_millis),
        }
    }
}

/// Appends the dotted path of every MANDATORY capability declared among `capabilities`, and
/// among the capabilities of every group setting beneath `settings`, under `prefix`.
///
/// The walk mirrors [`ExtensionVersion::capability_at`]: a capability's path is its id, and
/// a capability declared inside a group setting carries that group's id ahead of it, joined
/// by dots.
fn collect_required_capabilities(
    capabilities: &[Capability],
    settings: &[Setting],
    prefix: &str,
    paths: &mut Vec<String>,
) {
    for capability in capabilities
        .iter()
        .filter(|capability| capability.required.unwrap_or(false))
    {
        paths.push(format!("{prefix}{}", capability.id));
    }
    for setting in settings {
        if let SettingDefinition::Group(group) = &setting.definition {
            collect_required_capabilities(
                group.capabilities.as_deref().unwrap_or_default(),
                &group.settings,
                &format!("{prefix}{}.", setting.id),
                paths,
            );
        }
    }
}

impl ComAmazonawsCloudextensionsControlplaneState {
    /// The catalog entry for `id`, or `None` when this service publishes no such
    /// extension.
    pub fn extension(&self, id: &str) -> Option<&Extension> {
        self.extensions.get(id)
    }

    /// The catalog in `ExtensionId` order, starting at `start` (inclusive) when a page
    /// resumes there — the order every `ListExtensions` page walks.
    pub fn extensions_from<'store>(
        &'store self,
        start: Option<&str>,
    ) -> impl Iterator<Item = &'store Extension> + 'store {
        let start = start.unwrap_or_default().to_string();
        self.extensions
            .range(start..)
            .map(|(_, extension)| extension)
    }

    /// How many extensions the catalog publishes: the bound a page of a catalog listing is
    /// allocated against, so no allocation is sized by the request.
    pub fn extension_count(&self) -> usize {
        self.extensions.len()
    }
}

/// The NAME part of an `ExtensionId` — "its namespace and name joined by a colon" — which
/// is written in the same production a profile entry's `Name` is.
///
/// It is what an entry's `name` defaults to ("Defaults to the name in the extension's id")
/// and the prefix the service serves that extension's interfaces under, so both are read
/// from the catalog id here rather than spelled out twice.
pub fn extension_name(extension_id: &str) -> &str {
    extension_id
        .split_once(':')
        .map_or(extension_id, |(_, name)| name)
}


/// `version` as the comparable semantic version it spells, read by the crate this
/// workspace already orders versions with.
///
/// Ordering through it is what makes `0.10.0` a LATER release than `0.9.0`, which a text
/// comparison gets backwards. Text the crate cannot read answers `None`, which sorts below
/// every readable version, so a comparison is total over arbitrary text and nothing here
/// panics on a value from the catalog or from a request.
fn semantic_version(version: &str) -> Option<::semver::Version> {
    ::semver::Version::parse(version).ok()
}

/// The `SemanticVersionSelector` that pins the major line `major` and leaves its minor and
/// patch open — `1.x.x` for major 1.
///
/// The selector a profile entry created under no policy of its own is given
/// ([`Extension::default_version_policy`]): under the `AUTOMATIC` strategy a selector names
/// the releases that are "eligible" (`VersionPolicy$versionSelector`), and a major line's
/// prefix keeps the entry tracking every release inside that line. A selector is a version
/// PREFIX, with every segment it leaves open spelled as the wildcard its own expression admits
/// ([`VersionPrefix`]).
fn major_selector(major: u64) -> String {
    format!("{major}.x.x")
}

/// A `SemanticVersionSelector` as the version prefix it is: the segments it pins, with
/// the rest left open.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct VersionPrefix {
    major: u64,
    minor: Option<u64>,
    patch: Option<u64>,
}

impl VersionPrefix {
    /// Whether `version` carries every segment this prefix pins.
    fn admits(&self, version: &::semver::Version) -> bool {
        version.major == self.major
            && self.minor.is_none_or(|minor| version.minor == minor)
            && self.patch.is_none_or(|patch| version.patch == patch)
    }

    /// Whether this prefix pins all three segments, so it names ONE release: what
    /// `versionPolicy.versionSelector` has to be under the `MANUAL` update strategy
    /// ("When MANUAL, the value must correspond to a specific Extension version").
    pub fn is_exact(&self) -> bool {
        self.minor.is_some() && self.patch.is_some()
    }
}

/// The prefix `selector` names, or `None` for text that is not a selector at all.
///
/// Read here rather than through the version crate's own requirement type, because a
/// SELECTOR is not a requirement: a requirement of `1.2` admits every later minor
/// (caret semantics), while this selector pins the minor it names and admits only the
/// patches inside it. The modelled pattern already refuses anything that is not a
/// selector before a handler runs, so the `None` is the total reading this function owes
/// its callers rather than a case a request can reach.
pub fn selector_prefix(selector: &str) -> Option<VersionPrefix> {
    let mut segments = selector.split('.');
    let major = segments.next()?.parse::<u64>().ok()?;
    let minor = selector_segment(segments.next())?;
    let patch = selector_segment(segments.next())?;
    if segments.next().is_some() {
        return None;
    }
    Some(VersionPrefix {
        major,
        minor,
        patch,
    })
}

/// One segment of a selector: `Some(None)` for a segment the selector leaves out or
/// spells as a wildcard (`x`, `X`, `*`), `Some(Some(n))` for one it pins, and `None` for
/// text that is neither.
fn selector_segment(segment: Option<&str>) -> Option<Option<u64>> {
    match segment {
        None | Some("x" | "X" | "*") => Some(None),
        Some(number) => number.parse::<u64>().ok().map(Some),
    }
}

/// `2026-01-15T00:00:00Z`, as epoch milliseconds. See [`seeded_catalog`].
const RELEASED_2026_01_15: i64 = 1_768_435_200_000;
/// `2026-02-10T00:00:00Z`, as epoch milliseconds.
const RELEASED_2026_02_10: i64 = 1_770_681_600_000;
/// `2026-03-02T00:00:00Z`, as epoch milliseconds.
const RELEASED_2026_03_02: i64 = 1_772_409_600_000;
/// `2026-05-20T00:00:00Z`, as epoch milliseconds.
const RELEASED_2026_05_20: i64 = 1_779_235_200_000;
/// `2026-07-08T00:00:00Z`, as epoch milliseconds.
const RELEASED_2026_07_08: i64 = 1_783_468_800_000;
/// `2026-09-01T00:00:00Z`, as epoch milliseconds.
const RELEASED_2026_09_01: i64 = 1_788_220_800_000;
/// `2026-06-03T00:00:00Z`, as epoch milliseconds.
const RELEASED_2026_06_03: i64 = 1_780_444_800_000;
/// `2026-11-02T00:00:00Z`, as epoch milliseconds.
const RELEASED_2026_11_02: i64 = 1_793_577_600_000;
/// `2026-12-01T00:00:00Z`, as epoch milliseconds.
const RELEASED_2026_12_01: i64 = 1_796_083_200_000;

/// The `ExtensionId` of each extension [`seeded_catalog`] publishes, named here so a
/// release's record cannot name an id the catalog does not publish.
const SECRETSMANAGER_EXTENSION: &str = "aws:secretsmanager";
/// The second extension the catalog publishes. See [`SECRETSMANAGER_EXTENSION`].
const PARAMETERSTORE_EXTENSION: &str = "aws:parameterstore";
/// The third extension the catalog publishes. See [`SECRETSMANAGER_EXTENSION`].
const LOCALCACHE_EXTENSION: &str = "community:localcache";
/// The AppConfig extension the catalog publishes: the one whose HTTP interface this
/// emulator SERVES, through the AppConfig cloud-extension service that answers
/// `GetConfiguration` and `GetFlag` under this extension's own base path
/// ([`extension_name`]). See [`SECRETSMANAGER_EXTENSION`].
const APPCONFIG_EXTENSION: &str = "aws:appconfig";

/// The address the document of ONE extension is published at: its own
/// `cloud-extensions-ext-<extension>` page in this feature's published documentation, which is
/// served under one user guide for every extension of the catalog rather than under the guide
/// of whichever service an extension reads from.
///
/// Published content held as catalog DATA: the address is the one its publisher serves the
/// document at, so it is written here once, in the production the `Url` the member targets
/// states — `https`, a DNS host, no port — and never composed from the request that reports
/// it. Writing the production once is what keeps an entry from drifting onto the documentation
/// of a different feature: an extension names only its own document here.
macro_rules! cloud_extension_documentation {
    ($extension:literal) => {
        concat!(
            "https://docs.aws.amazon.com/systems-manager/latest/userguide/cloud-extensions-ext-",
            $extension,
            ".html"
        )
    };
}

/// The page the AppConfig extension's documentation is published at. See
/// [`cloud_extension_documentation`].
const APPCONFIG_DOCUMENTATION: &str = cloud_extension_documentation!("appconfig");
/// The page the Secrets Manager extension's documentation is published at. See
/// [`APPCONFIG_DOCUMENTATION`].
const SECRETSMANAGER_DOCUMENTATION: &str = cloud_extension_documentation!("secrets-manager");
/// The page the Parameter Store extension's documentation is published at. See
/// [`APPCONFIG_DOCUMENTATION`].
const PARAMETERSTORE_DOCUMENTATION: &str = cloud_extension_documentation!("parameter-store");

/// The catalog overview the Parameter Store extension publishes: "A short summary of what the
/// extension does, suitable for a catalog listing."
///
/// One string for every release of it, because the summary is what the EXTENSION does, which
/// its releases do not each restate; a release that changed it would carry its own.
const PARAMETERSTORE_OVERVIEW: &str = "Retrieve parameters stored in Parameter Store and use \
                                       them in your application for environment variables and \
                                       other use-cases.";

/// The extensions this service publishes.
///
/// Service data, not a response: `ListExtensions` pages over these records,
/// `CreateProfileEntry` resolves an `extensionIdentifier` against them, and every derived
/// member a profile entry reports — its extension's display name, its latest version, the
/// version its policy selects, its settings' defaults, the specification of a capability
/// it approves — is read back out of them.
///
/// Each value sits inside the constraints its member models: an `ExtensionId` of
/// `namespace:name`, a `DisplayName` without leading or trailing whitespace, a
/// `SemanticVersion` of three numbers, a `ConfigurationId` of a lowercase letter then
/// 2..31 alphanumerics, and an `AccessModeType`/`CreateModeType` value from the enum the
/// model declares.
pub(super) fn seeded_catalog() -> BTreeMap<String, Extension> {
    [
        Extension {
            id: APPCONFIG_EXTENSION.to_string(),
            display_name: "AWS AppConfig".to_string(),
            description: Some(
                "Serves AWS AppConfig configurations and feature flags to the extensions \
                 running in a profile, from a local cache it keeps current by polling AWS \
                 AppConfig in the background."
                    .to_string(),
            ),
            versions: vec![
                ExtensionVersion {
                    version: "1.0.0".to_string(),
                    overview: Some(
                        "Serves AWS AppConfig configurations from a local cache.".to_string(),
                    ),
                    documentation_link: Some(APPCONFIG_DOCUMENTATION.to_string()),
                    release_notes: Some("First released version of the extension.".to_string()),
                    released_at_millis: RELEASED_2026_02_10,
                    configuration: Some(appconfig_configuration()),
                },
                ExtensionVersion {
                    version: "1.3.0".to_string(),
                    overview: Some(
                        "Serves AWS AppConfig configurations from a local cache.".to_string(),
                    ),
                    documentation_link: Some(APPCONFIG_DOCUMENTATION.to_string()),
                    release_notes: Some(
                        "Evaluates a feature flag's variant rules against the request context."
                            .to_string(),
                    ),
                    released_at_millis: RELEASED_2026_06_03,
                    configuration: Some(appconfig_configuration()),
                },
                ExtensionVersion {
                    version: "2.0.0".to_string(),
                    overview: Some(
                        "Serves AWS AppConfig configurations from a local cache.".to_string(),
                    ),
                    documentation_link: Some(APPCONFIG_DOCUMENTATION.to_string()),
                    release_notes: Some(
                        "Serves a feature flag profile's flags as one rendered document."
                            .to_string(),
                    ),
                    released_at_millis: RELEASED_2026_12_01,
                    configuration: Some(appconfig_configuration()),
                },
            ],
        },
        Extension {
            id: SECRETSMANAGER_EXTENSION.to_string(),
            display_name: "AWS Secrets Manager".to_string(),
            description: Some(
                "Resolves secrets from AWS Secrets Manager and serves their current \
                 values to the extensions running in a profile."
                    .to_string(),
            ),
            versions: vec![
                ExtensionVersion {
                    version: "1.0.0".to_string(),
                    overview: Some("Reads secret values from AWS Secrets Manager.".to_string()),
                    documentation_link: Some(SECRETSMANAGER_DOCUMENTATION.to_string()),
                    release_notes: Some("First released version of the extension.".to_string()),
                    released_at_millis: RELEASED_2026_01_15,
                    configuration: Some(secretsmanager_configuration()),
                },
                ExtensionVersion {
                    version: "1.2.0".to_string(),
                    overview: Some("Reads secret values from AWS Secrets Manager.".to_string()),
                    documentation_link: Some(SECRETSMANAGER_DOCUMENTATION.to_string()),
                    release_notes: Some(
                        "Adds the cacheTtlSeconds setting and caches resolved values.".to_string(),
                    ),
                    released_at_millis: RELEASED_2026_03_02,
                    configuration: Some(secretsmanager_configuration()),
                },
                ExtensionVersion {
                    version: "1.10.1".to_string(),
                    overview: Some("Reads secret values from AWS Secrets Manager.".to_string()),
                    documentation_link: Some(SECRETSMANAGER_DOCUMENTATION.to_string()),
                    release_notes: Some(
                        "Refreshes a cached value when the secret is rotated.".to_string(),
                    ),
                    released_at_millis: RELEASED_2026_07_08,
                    configuration: Some(secretsmanager_configuration()),
                },
                ExtensionVersion {
                    version: "2.0.0".to_string(),
                    overview: Some("Reads secret values from AWS Secrets Manager.".to_string()),
                    documentation_link: Some(SECRETSMANAGER_DOCUMENTATION.to_string()),
                    release_notes: Some(
                        "Serves secrets over the http interface instead of the filesystem."
                            .to_string(),
                    ),
                    released_at_millis: RELEASED_2026_11_02,
                    configuration: Some(secretsmanager_configuration()),
                },
            ],
        },
        Extension {
            id: PARAMETERSTORE_EXTENSION.to_string(),
            display_name: "AWS Systems Manager Parameter Store".to_string(),
            description: Some(
                "The Parameter Store extension caches parameters from AWS Systems Manager \
                 Parameter Store in memory. The extension returns cached values while they \
                 are fresh, and calls the Parameter Store GetParameter or GetParameters \
                 operation only when the TTL is expired."
                    .to_string(),
            ),
            versions: vec![ExtensionVersion {
                version: "1.0.0".to_string(),
                overview: Some(PARAMETERSTORE_OVERVIEW.to_string()),
                documentation_link: Some(PARAMETERSTORE_DOCUMENTATION.to_string()),
                release_notes: Some("Initial version of extension".to_string()),
                released_at_millis: RELEASED_2026_05_20,
                configuration: Some(parameterstore_configuration()),
            }],
        },
        Extension {
            id: LOCALCACHE_EXTENSION.to_string(),
            display_name: "Local Cache".to_string(),
            description: Some(
                "Caches the values other extensions resolve on the host's filesystem."
                    .to_string(),
            ),
            versions: vec![ExtensionVersion {
                version: "0.9.0".to_string(),
                overview: Some("Caches resolved values on the host.".to_string()),
                documentation_link: None,
                release_notes: Some("First preview release of the extension.".to_string()),
                released_at_millis: RELEASED_2026_09_01,
                configuration: Some(localcache_configuration()),
            }],
        },
    ]
    .into_iter()
    .map(|extension| (extension.id.clone(), extension))
    .collect()
}

/// The configuration schema every released `aws:appconfig` version declares: the poll the
/// extension keeps its local cache current with, the capability it reads AWS AppConfig
/// through, and the HTTP interface it serves those reads on.
///
/// The capability is the one a deployer approves to let the extension fill its cache, and
/// its definition names the AppConfig data-plane calls the poll makes; the interface is the
/// one the extension's `GetConfiguration` and `GetFlag` are reached at, served under the
/// base path the service assigns from this extension's name.
fn appconfig_configuration() -> ExtensionConfiguration {
    ExtensionConfiguration {
        settings: Some(vec![
            Setting {
                id: "pollIntervalSeconds".to_string(),
                display_name: "Poll interval".to_string(),
                description: "How often the extension polls AWS AppConfig for a new \
                              deployed configuration, in seconds."
                    .to_string(),
                required: Some(false),
                active_when: None,
                definition: SettingDefinition::Integer(IntegerSetting {
                    default: Some(45),
                    min: Some(1),
                    max: Some(86_400),
                }),
            },
            Setting {
                id: "prefetchList".to_string(),
                display_name: "Prefetch list".to_string(),
                description: "The configurations the extension loads into its cache before \
                              the first read, as application/environment/profile paths \
                              separated by commas."
                    .to_string(),
                required: Some(false),
                active_when: None,
                definition: SettingDefinition::String(StringSetting {
                    default: None,
                    format: None,
                    pattern: None,
                    r#enum: None,
                    min_length: Some(1),
                    max_length: Some(2048),
                }),
            },
            Setting {
                id: "backupDirectory".to_string(),
                display_name: "Backup directory".to_string(),
                description: "The directory the extension writes its last served \
                              configuration to, so a restart serves it before the first \
                              poll returns."
                    .to_string(),
                required: Some(false),
                active_when: None,
                definition: SettingDefinition::String(StringSetting {
                    default: None,
                    format: Some("filepath".to_string()),
                    pattern: None,
                    r#enum: None,
                    min_length: Some(1),
                    max_length: Some(255),
                }),
            },
        ]),
        capabilities: Some(vec![Capability {
            id: "appconfigdata".to_string(),
            purpose: "Reads the deployed configurations this extension caches and serves."
                .to_string(),
            required: Some(true),
            definition: CapabilityDefinition::Aws(AwsServiceCapability {
                services: [(
                    "appconfigdata".to_string(),
                    vec![
                        "StartConfigurationSession".to_string(),
                        "GetLatestConfiguration".to_string(),
                    ],
                )]
                .into_iter()
                .collect(),
            }),
        }]),
        interfaces: Some(vec![Interface {
            id: "httpApi".to_string(),
        }]),
    }
}

/// The configuration schema every released `aws:secretsmanager` version declares: the secret
/// it resolves, the cache it keeps, the `security` group holding the token a client presents
/// to the interface it serves, and the capability a deployer approves to let it read secret
/// values — declared at the path `secretsmanager`, the path the release publishes and the one
/// an `approve` entry names.
fn secretsmanager_configuration() -> ExtensionConfiguration {
    ExtensionConfiguration {
        settings: Some(vec![
            Setting {
                id: "secretId".to_string(),
                display_name: "Secret".to_string(),
                description: "The ARN or name of the secret this extension resolves."
                    .to_string(),
                required: Some(false),
                active_when: None,
                definition: SettingDefinition::String(StringSetting {
                    default: None,
                    format: Some("arn".to_string()),
                    pattern: None,
                    r#enum: None,
                    min_length: Some(1),
                    max_length: Some(2048),
                }),
            },
            Setting {
                id: "cacheTtlSeconds".to_string(),
                display_name: "Cache TTL".to_string(),
                description: "How long a resolved secret value is cached, in seconds."
                    .to_string(),
                required: Some(false),
                active_when: None,
                definition: SettingDefinition::Integer(IntegerSetting {
                    default: Some(300),
                    min: Some(0),
                    max: Some(3600),
                }),
            },
            Setting {
                id: "refreshOnStart".to_string(),
                display_name: "Refresh on start".to_string(),
                description: "Whether cached values are discarded when the extension starts."
                    .to_string(),
                required: Some(false),
                active_when: None,
                definition: SettingDefinition::Boolean(BooleanSetting {
                    default: Some(true),
                }),
            },
            Setting {
                id: "security".to_string(),
                display_name: "Security".to_string(),
                description: "Settings that control which callers the extension serves a \
                              resolved secret to."
                    .to_string(),
                required: Some(false),
                active_when: None,
                definition: SettingDefinition::Group(GroupSetting {
                    settings: vec![Setting {
                        id: "ssrfToken".to_string(),
                        display_name: "SSRF token".to_string(),
                        description: "The token a caller presents with a read, so a request \
                                      the host did not make is not served a secret value."
                            .to_string(),
                        required: Some(false),
                        active_when: None,
                        // No default: the token is the deployer's own secret, so a release
                        // that shipped one would serve every profile the same token.
                        definition: SettingDefinition::String(StringSetting {
                            default: None,
                            format: None,
                            pattern: None,
                            r#enum: None,
                            min_length: Some(1),
                            max_length: Some(256),
                        }),
                    }],
                    capabilities: None,
                }),
            },
        ]),
        capabilities: Some(vec![Capability {
            id: "secretsmanager".to_string(),
            purpose: "Reads the secret values this extension serves.".to_string(),
            required: Some(true),
            definition: CapabilityDefinition::Aws(AwsServiceCapability {
                services: [(
                    "secretsmanager".to_string(),
                    vec![
                        "GetSecretValue".to_string(),
                        "DescribeSecret".to_string(),
                    ],
                )]
                .into_iter()
                .collect(),
            }),
        }]),
        interfaces: Some(vec![Interface {
            id: "httpApi".to_string(),
        }]),
    }
}

/// The configuration schema every released `aws:parameterstore` version declares: the two
/// cache settings a deployer tunes, the read capability it asks the host for, and the
/// interface it serves.
///
/// Published content, so the settings are exactly the ones the release declares and each
/// carries the published label, description and bounds — the description of a bounded
/// setting states the rule its bounds encode (what a `0` does, what the ceiling and the
/// default are), because that rule is what a deployer reading the catalog learns the setting
/// from.
///
/// Only a setting the published release declares a DEFAULT for is in force without being
/// submitted, so a release that defaults nothing reports exactly the values a deployer gave
/// as its settings in force.
fn parameterstore_configuration() -> ExtensionConfiguration {
    ExtensionConfiguration {
        settings: Some(vec![
            Setting {
                id: "ttlSeconds".to_string(),
                display_name: "Cache TTL (seconds)".to_string(),
                description: "How long a cached parameter is served before Parameter Store is \
                              checked again. The default is 120 seconds."
                    .to_string(),
                required: Some(false),
                active_when: None,
                definition: SettingDefinition::Integer(IntegerSetting {
                    default: Some(120),
                    min: Some(0),
                    max: Some(3600),
                }),
            },
            Setting {
                id: "maxCacheEntries".to_string(),
                display_name: "Cache size (entries)".to_string(),
                description: "The most parameters the cache holds, counting cached errors; the \
                              least recently read is dropped first. 0 turns the cache off. Max \
                              is 4000 and default is 3000."
                    .to_string(),
                required: Some(false),
                active_when: None,
                definition: SettingDefinition::Integer(IntegerSetting {
                    default: Some(3000),
                    min: Some(0),
                    max: Some(4000),
                }),
            },
        ]),
        capabilities: Some(vec![Capability {
            id: "parameterStoreRead".to_string(),
            purpose: "Makes HTTPS calls to Parameter Store to read parameter values by name, \
                      one or up to 10 at a time."
                .to_string(),
            required: Some(true),
            definition: CapabilityDefinition::Aws(AwsServiceCapability {
                services: [(
                    "ssm".to_string(),
                    vec![
                        "GetParameter".to_string(),
                        "GetParameters".to_string(),
                    ],
                )]
                .into_iter()
                .collect(),
            }),
        }]),
        interfaces: Some(vec![Interface {
            id: "serviceSdk".to_string(),
        }]),
    }
}

/// The configuration schema the released `community:localcache` version declares.
fn localcache_configuration() -> ExtensionConfiguration {
    ExtensionConfiguration {
        settings: Some(vec![Setting {
            id: "cacheDirectory".to_string(),
            display_name: "Cache directory".to_string(),
            description: "The directory cached values are written under.".to_string(),
            required: Some(false),
            active_when: None,
            definition: SettingDefinition::String(StringSetting {
                default: Some("/var/cache/cloudextensions".to_string()),
                format: Some("filepath".to_string()),
                pattern: None,
                r#enum: None,
                min_length: Some(1),
                max_length: Some(255),
            }),
        }]),
        capabilities: Some(vec![Capability {
            id: "cacheFiles".to_string(),
            purpose: "Writes the cached values this extension serves.".to_string(),
            required: Some(true),
            definition: CapabilityDefinition::Filesystem(FileSystemCapability {
                directory: Some("/var/cache/cloudextensions".to_string()),
                paths: None,
                access_mode: "READ_WRITE".to_string(),
                create_mode: Some("PRIVATE".to_string()),
            }),
        }]),
        interfaces: None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A capability named `id`, mandatory when `required`, asking for one AWS call.
    fn capability(id: &str, required: bool) -> Capability {
        Capability {
            id: id.to_string(),
            purpose: "Reads what this capability is declared for.".to_string(),
            required: Some(required),
            definition: CapabilityDefinition::Aws(AwsServiceCapability {
                services: [("ssm".to_string(), vec!["GetParameter".to_string()])]
                    .into_iter()
                    .collect(),
            }),
        }
    }

    /// A release declaring one capability at its top level, one inside a group setting, and
    /// a setting that is NOT a group — the three shapes a `CapabilityPath` can address.
    ///
    /// Built here rather than taken from the seeded catalog, because what the catalog
    /// PUBLISHES is the released content of each extension and the path rules hold for any
    /// release, whatever the catalog happens to publish today.
    fn release_declaring_a_group_capability() -> ExtensionVersion {
        ExtensionVersion {
            version: "1.0.0".to_string(),
            overview: None,
            documentation_link: None,
            release_notes: None,
            released_at_millis: RELEASED_2026_01_15,
            configuration: Some(ExtensionConfiguration {
                settings: Some(vec![
                    Setting {
                        id: "plainSetting".to_string(),
                        display_name: "Plain".to_string(),
                        description: "A setting that is not a group.".to_string(),
                        required: Some(false),
                        active_when: None,
                        definition: SettingDefinition::Boolean(BooleanSetting { default: None }),
                    },
                    Setting {
                        id: "groupSetting".to_string(),
                        display_name: "Group".to_string(),
                        description: "A group setting holding a capability.".to_string(),
                        required: Some(false),
                        active_when: None,
                        definition: SettingDefinition::Group(GroupSetting {
                            settings: vec![Setting {
                                id: "innerSetting".to_string(),
                                display_name: "Inner".to_string(),
                                description: "A setting inside the group.".to_string(),
                                required: Some(false),
                                active_when: None,
                                definition: SettingDefinition::Boolean(BooleanSetting {
                                    default: None,
                                }),
                            }],
                            capabilities: Some(vec![
                                capability("nestedRequired", true),
                                capability("nestedOptional", false),
                            ]),
                        }),
                    },
                ]),
                capabilities: Some(vec![capability("topRequired", true)]),
                interfaces: None,
            }),
        }
    }

    /// A `CapabilityPath` is dotted: its last segment names a capability and the segments
    /// before it name the group settings it is declared inside, so a capability resolves at
    /// exactly that path and at no other.
    #[test]
    fn a_capability_resolves_at_the_dotted_path_the_release_declares_it_at() {
        let release = release_declaring_a_group_capability();
        for (case, path, declared) in [
            ("a capability at the top level", "topRequired", true),
            (
                "a capability inside a group setting",
                "groupSetting.nestedRequired",
                true,
            ),
            (
                "a second capability of the same group",
                "groupSetting.nestedOptional",
                true,
            ),
            (
                "a capability the group does not declare",
                "groupSetting.nosuch",
                false,
            ),
            (
                "a nested path under a setting that is not a group",
                "plainSetting.nestedRequired",
                false,
            ),
            (
                "a nested path under a setting the release does not declare",
                "nosuch.nestedRequired",
                false,
            ),
            (
                "a group capability named without its group",
                "nestedRequired",
                false,
            ),
            ("a group setting named as a capability", "groupSetting", false),
        ] {
            assert_eq!(
                release.capability_at(path).is_some(),
                declared,
                "case {case:?}: path {path:?} resolves to {:?}",
                release.capability_at(path).is_some()
            );
        }
    }

    /// A capability the release declares as MANDATORY that the approvals leave out is
    /// reported by the path it is declared at — the dotted one for a capability inside a
    /// group — and an optional one is never reported however the approvals read.
    #[test]
    fn a_mandatory_capability_left_unapproved_is_reported_at_its_declared_path() {
        let release = release_declaring_a_group_capability();
        for (case, approved, missing) in [
            (
                "nothing approved: both mandatory paths are missing",
                vec![],
                vec!["topRequired", "groupSetting.nestedRequired"],
            ),
            (
                "the top-level one approved",
                vec!["topRequired"],
                vec!["groupSetting.nestedRequired"],
            ),
            (
                "the nested one approved by its dotted path",
                vec!["groupSetting.nestedRequired"],
                vec!["topRequired"],
            ),
            (
                "the nested one approved without its group approves nothing",
                vec!["nestedRequired"],
                vec!["topRequired", "groupSetting.nestedRequired"],
            ),
            (
                "both mandatory paths approved, the optional one left out",
                vec!["topRequired", "groupSetting.nestedRequired"],
                vec![],
            ),
        ] {
            let approved: Vec<String> =
                approved.into_iter().map(ToString::to_string).collect();
            assert_eq!(
                release.unapproved_required_capabilities(&approved),
                missing,
                "case {case:?}: approved {approved:?}"
            );
        }
    }

    /// An extension publishing exactly `versions`, in the order given, with none of the
    /// content a version rule does not read.
    ///
    /// Built here rather than taken from the seeded catalog, because the rule below holds
    /// for any release history, whatever the catalog happens to publish today.
    fn extension_publishing(versions: &[&str]) -> Extension {
        Extension {
            id: "test:extension".to_string(),
            display_name: "Extension".to_string(),
            description: None,
            versions: versions
                .iter()
                .map(|version| ExtensionVersion {
                    version: (*version).to_string(),
                    overview: None,
                    documentation_link: None,
                    release_notes: None,
                    released_at_millis: RELEASED_2026_01_15,
                    configuration: None,
                })
                .collect(),
        }
    }

    /// The policy the service applies to an entry that states none is automatic updates
    /// inside the extension's LOWEST published major line, and the release it then selects is
    /// the newest one inside that line.
    ///
    /// The rows differ along the number of published lines, the number of releases inside the
    /// lowest one, whether the lowest line is a pre-1.0 one, whether the line numbers run
    /// consecutively, and the order the records are held in — and an extension publishing
    /// nothing has no line to track at all.
    #[test]
    fn the_service_default_policy_tracks_the_lowest_published_major_line() {
        for (case, published, selector, selected) in [
            ("one release", vec!["1.0.0"], Some("1.x.x"), Some("1.0.0")),
            (
                "a later major line published beside the first",
                vec!["1.0.0", "2.1.0"],
                Some("1.x.x"),
                Some("1.0.0"),
            ),
            (
                "several releases inside the lowest line, ordered numerically",
                vec!["1.0.0", "1.2.0", "1.10.1", "2.0.0"],
                Some("1.x.x"),
                Some("1.10.1"),
            ),
            (
                "a pre-1.0 line is the lowest one",
                vec!["0.9.0", "0.11.0", "1.0.0"],
                Some("0.x.x"),
                Some("0.11.0"),
            ),
            (
                "lines that do not run consecutively, held newest first",
                vec!["7.0.0", "3.10.0", "3.4.5"],
                Some("3.x.x"),
                Some("3.10.0"),
            ),
            ("no release at all", vec![], None, None),
        ] {
            let extension = extension_publishing(&published);
            let policy = extension.default_version_policy();
            assert_eq!(
                policy
                    .as_ref()
                    .and_then(|policy| policy.version_selector.as_deref()),
                selector,
                "case {case:?}: published {published:?}"
            );
            assert_eq!(
                policy
                    .as_ref()
                    .and_then(|policy| policy.update_strategy.as_deref()),
                selector.map(|_| super::super::UPDATE_STRATEGY_AUTOMATIC),
                "case {case:?}: an entry that asked for nothing adopts new releases \
                 automatically, published {published:?}"
            );
            assert_eq!(
                policy
                    .as_ref()
                    .and_then(|policy| policy.version_selector.as_deref())
                    .and_then(|selector| extension.highest_matching(selector))
                    .map(|release| release.version.as_str()),
                selected,
                "case {case:?}: the release the default policy selects, published \
                 {published:?}"
            );
        }
    }
}
