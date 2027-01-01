// SPDX-License-Identifier: CC0-1.0

//! The CUSTOM AMI a cluster launch names, wherever it names one, and how Amazon EMR refuses
//! a launch that names one no Amazon EC2 image could be.
//!
//! # The rule this module implements
//!
//! A launch may name a custom image for the cluster (`RunJobFlow$CustomAmiId`), for one
//! instance group (`InstanceGroupConfig$CustomAmiId`) or for one instance type of a fleet
//! (`InstanceTypeConfig$CustomAmiId`) — every one of them an AMI id, every one of them
//! against `XmlStringMaxLen256` (`@length {min: 0, max: 256}`,
//! `smithy_query(query="shape", shape="InstanceTypeConfig,InstanceGroupConfig")`). So each
//! value a launch carries is judged the same way, at the position it was carried on:
//!
//! * the bound the member's target declares applies PER ENTRY, and a value past it is
//!   refused in the framework's counted constraint envelope naming that entry's own request
//!   path ([`custom_ami_id_past_its_bound_message`]) — which is how a multi-fleet,
//!   multi-type request says WHICH entry holds the value;
//! * a value the bound admits then has to be an AMI ID ([`is_ami_id_shaped`]), and one that
//!   is not is refused as the identity it is not ([`invalid_ami_id_message`]);
//! * the repo-upgrade option is an option OF a custom AMI — "applies only when
//!   `CustomAmiID` is used" (`RunJobFlow$RepoUpgradeOnBoot`, Amazon EMR API Reference) — so
//!   a launch naming it while naming no custom AMI at all is refused
//!   ([`REPO_UPGRADE_ON_BOOT_WITHOUT_CUSTOM_AMI_MESSAGE`]).
//!
//! All three are read off the REQUEST, so they are answered before any cluster is minted
//! into state and before the request's other launch-wide numbers are judged: a launch that
//! names an image nothing resolves creates no cluster.
//!
//! The sentences are recorded behavior — `RunJobFlow` models only `InternalServerError`
//! (`smithy_query(query="operation", operation="RunJobFlow")`), so these refusals travel
//! under the request-validation envelope [`crate::scaffolded::Scaffolded::validation`]
//! builds — and what is FIXED text and what comes out of the request is written on each
//! constant or builder below.

use ::smithy_server_runtime::{Violation, ViolationKind};

use super::*;

/// The longest value a `CustomAmiId` member may carry, counted in characters the way the
/// modelled constraint counts them: the `@length` bound of `XmlStringMaxLen256`, which every
/// one of the three members targets.
pub const LONGEST_CUSTOM_AMI_ID: usize = 256;

/// What an Amazon EC2 image id starts with.
const AMI_ID_PREFIX: &str = "ami-";

/// The two widths of the hexadecimal body of an Amazon EC2 resource id: the original
/// eight-character form and the seventeen-character form Amazon EC2 issues now (Amazon EC2
/// User Guide, "Resource IDs").
const AMI_ID_BODY_WIDTHS: [usize; 2] = [8, 17];

/// How Amazon EMR refuses a launch that names the repo-upgrade option without a custom AMI:
/// a WHOLLY FIXED sentence, naming neither the option's value nor anything else of the
/// request.
pub const REPO_UPGRADE_ON_BOOT_WITHOUT_CUSTOM_AMI_MESSAGE: &str =
    "Using repo upgrade on boot option requires custom AMI.";

/// Whether `value` is an Amazon EC2 image id: the `ami-` prefix and a body of lower-case
/// hexadecimal of one of the two widths Amazon EC2 issues resource ids at
/// ([`AMI_ID_BODY_WIDTHS`]).
#[must_use]
pub fn is_ami_id_shaped(value: &str) -> bool {
    let Some(body) = value.strip_prefix(AMI_ID_PREFIX) else {
        return false;
    };
    AMI_ID_BODY_WIDTHS.contains(&body.chars().count())
        && body
            .chars()
            .all(|character| character.is_ascii_hexdigit() && !character.is_ascii_uppercase())
}

/// How Amazon EMR refuses a value that is no AMI id: the fixed text `AMI id: ` and ` is not
/// valid` around the value the request carried.
#[must_use]
pub fn invalid_ami_id_message(value: &str) -> String {
    format!("AMI id: {value} is not valid")
}

/// How a `CustomAmiId` past the bound its target declares is refused: the framework's
/// counted constraint envelope, stating the bound and naming `path` — the request path of
/// the entry that carried the value — and echoing the value as it arrived.
///
/// The envelope is the framework's own ([`crate::service::declared_patterns`]), so a bound
/// this service answers for is stated exactly the way the boundary states the bounds it
/// reaches itself. With one violation to state it always renders; the value being no AMI id
/// either is what a renderless envelope falls back to.
#[must_use]
pub fn custom_ami_id_past_its_bound_message(path: &str, value: &str) -> String {
    let violation = Violation {
        path: path.to_string(),
        kind: ViolationKind::MaxLength(
            i64::try_from(LONGEST_CUSTOM_AMI_ID).unwrap_or(i64::MAX),
        ),
        value: Some(value.to_string()),
        sensitive: false,
    };
    crate::service::declared_patterns::validation_envelope(&[violation])
        .unwrap_or_else(|| invalid_ami_id_message(value))
}

/// The request path of the `CustomAmiId` of the `entry`-th instance group a launch carried,
/// as the validating walk names a position inside a list: the list's member path, the
/// ONE-BASED index of the entry, and `member` for the element itself.
///
/// `pub` so the seam that states this bound in front of the walk names the position exactly
/// the way the walk does ([`crate::service::nested_lengths`]).
#[must_use]
pub fn instance_group_custom_ami_path(entry: usize) -> String {
    format!("instances.instanceGroups.{entry}.member.customAmiId")
}

/// The request path of the `CustomAmiId` of the `instance_type`-th instance type config of
/// the `fleet`-th instance fleet, spelled the same way, one list nested in the other.
#[must_use]
pub fn fleet_instance_type_custom_ami_path(fleet: usize, instance_type: usize) -> String {
    format!(
        "instances.instanceFleets.{fleet}.member.instanceTypeConfigs.{instance_type}.member.\
         customAmiId"
    )
}

/// Every custom AMI a launch NAMES, in the order the request carries them: the request path
/// of the position it was carried on, and the value.
///
/// A member the request left out, and one carrying the empty string, name no image at all —
/// the bound admits the empty string — so neither is judged as one.
fn named_custom_ami_ids(
    custom_ami_id: Option<&str>,
    instances: &JobFlowInstancesConfig,
    groups: &[InstanceGroupConfig],
) -> Vec<(String, String)> {
    let mut named: Vec<(String, String)> = Vec::new();
    if let Some(value) = custom_ami_id.filter(|value| !value.is_empty()) {
        named.push(("customAmiId".to_string(), value.to_string()));
    }
    for (entry, group) in groups.iter().enumerate() {
        if let Some(value) = group
            .custom_ami_id
            .as_deref()
            .filter(|value| !value.is_empty())
        {
            named.push((instance_group_custom_ami_path(entry + 1), value.to_string()));
        }
    }
    for (fleet, config) in instances.instance_fleets.iter().flatten().enumerate() {
        for (instance_type, instance) in config
            .instance_type_configs
            .iter()
            .flatten()
            .enumerate()
        {
            if let Some(value) = instance
                .custom_ami_id
                .as_deref()
                .filter(|value| !value.is_empty())
            {
                named.push((
                    fleet_instance_type_custom_ami_path(fleet + 1, instance_type + 1),
                    value.to_string(),
                ));
            }
        }
    }
    named
}

/// Why a cluster launch cannot be accepted for the custom AMIs it names, if it cannot: the
/// sentence Amazon EMR refuses it with.
///
/// The three rules in this module's order — every named value inside its own bound, then
/// every value inside the bound an AMI id, then the repo-upgrade option paired with an image
/// to upgrade on. `groups` is the instance group list the launch named, which the handler has
/// already taken off the request; the groups a uniform launch IMPLIES name no image, so there
/// is none of theirs to judge.
#[must_use]
pub fn launch_custom_ami_refusal(
    custom_ami_id: Option<&str>,
    repo_upgrade_on_boot: Option<&str>,
    instances: &JobFlowInstancesConfig,
    groups: &[InstanceGroupConfig],
) -> Option<String> {
    let named = named_custom_ami_ids(custom_ami_id, instances, groups);
    if let Some((path, value)) = named
        .iter()
        .find(|(_, value)| value.chars().count() > LONGEST_CUSTOM_AMI_ID)
    {
        return Some(custom_ami_id_past_its_bound_message(path, value));
    }
    if let Some((_, value)) = named.iter().find(|(_, value)| !is_ami_id_shaped(value)) {
        return Some(invalid_ami_id_message(value));
    }
    if repo_upgrade_on_boot.is_some_and(|option| !option.is_empty()) && named.is_empty() {
        return Some(REPO_UPGRADE_ON_BOOT_WITHOUT_CUSTOM_AMI_MESSAGE.to_string());
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A launch naming `custom_ami_id` at the cluster level, `repo_upgrade_on_boot` beside
    /// it, and the fleet entries `fleets` — each fleet a list of its entries' custom AMIs.
    fn refusal(
        custom_ami_id: Option<&str>,
        repo_upgrade_on_boot: Option<&str>,
        fleets: &[Vec<Option<&str>>],
        groups: &[Option<&str>],
    ) -> Option<String> {
        let instances = JobFlowInstancesConfig {
            instance_fleets: Some(
                fleets
                    .iter()
                    .map(|entries| InstanceFleetConfig {
                        instance_fleet_type: "CORE".to_string(),
                        instance_type_configs: Some(
                            entries
                                .iter()
                                .map(|value| InstanceTypeConfig {
                                    instance_type: "m5.xlarge".to_string(),
                                    custom_ami_id: value.map(str::to_string),
                                    ..InstanceTypeConfig::default()
                                })
                                .collect(),
                        ),
                        ..InstanceFleetConfig::default()
                    })
                    .collect(),
            ),
            ..JobFlowInstancesConfig::default()
        };
        let groups: Vec<InstanceGroupConfig> = groups
            .iter()
            .map(|value| InstanceGroupConfig {
                instance_role: "CORE".to_string(),
                instance_type: "m5.xlarge".to_string(),
                instance_count: 1,
                custom_ami_id: value.map(str::to_string),
                ..InstanceGroupConfig::default()
            })
            .collect();
        launch_custom_ami_refusal(custom_ami_id, repo_upgrade_on_boot, &instances, &groups)
    }

    /// The sentence a value past the bound is refused with, written out here rather than read
    /// off the implementation.
    fn past_the_bound(path: &str, value: &str) -> String {
        format!(
            "1 validation error detected: Value '{value}' at '{path}' failed to satisfy \
             constraint: Member must have length less than or equal to 256"
        )
    }

    /// RULE: every custom AMI a launch names is judged at its own position — inside the
    /// 256-character bound its target declares, and then an AMI id — and the repo-upgrade
    /// option needs a launch that names one.
    ///
    /// The rows span: a well-formed id of each width Amazon EC2 issues, a value at the bound,
    /// one past it, one far past it, a bad value on the cluster, on an instance group and on
    /// each entry of each fleet, and the repo-upgrade option with and without an image,
    /// including the enum's other value.
    #[test]
    fn a_custom_ami_is_judged_at_the_position_the_launch_carried_it_on() {
        let at_bound = format!("{AMI_ID_PREFIX}{}", "0".repeat(252));
        let past_bound = format!("{AMI_ID_PREFIX}{}", "0".repeat(253));
        let far_past = format!("{AMI_ID_PREFIX}{}", "0".repeat(4_096));
        let good = "ami-0123456789abcdef0";
        let short = "ami-12345678";
        // (case, cluster AMI, repo upgrade, fleets, groups, expected)
        type Fleets<'a> = Vec<Vec<Option<&'a str>>>;
        /// One row: the case, the cluster's own custom AMI, the repo-upgrade option, the
        /// fleets' entries, the instance groups' values, and the sentence it earns.
        type Row<'a> = (
            &'a str,
            Option<&'a str>,
            Option<&'a str>,
            Fleets<'a>,
            Vec<Option<&'a str>>,
            Option<String>,
        );
        let rows: Vec<Row<'_>> = vec![
            ("no custom AMI and no repo upgrade", None, None, vec![], vec![], None),
            (
                "a seventeen-character id on the cluster",
                Some(good),
                None,
                vec![],
                vec![],
                None,
            ),
            (
                "an eight-character id on the cluster",
                Some(short),
                None,
                vec![],
                vec![],
                None,
            ),
            (
                "well-formed ids on every fleet entry",
                None,
                None,
                vec![vec![Some(good)], vec![Some(short), Some(good)]],
                vec![],
                None,
            ),
            (
                "an empty cluster AMI names no image",
                Some(""),
                None,
                vec![],
                vec![],
                None,
            ),
            (
                "a 256-character value passes the bound and fails as an id",
                Some(at_bound.as_str()),
                None,
                vec![],
                vec![],
                Some(invalid_ami_id_message(&at_bound)),
            ),
            (
                "a 256-character value on the second entry of the second fleet",
                None,
                None,
                vec![vec![Some(good)], vec![Some(good), Some(at_bound.as_str())]],
                vec![],
                Some(invalid_ami_id_message(&at_bound)),
            ),
            (
                "a 257-character value on the second entry of the second fleet",
                None,
                None,
                vec![vec![Some(good)], vec![Some(good), Some(past_bound.as_str())]],
                vec![],
                Some(past_the_bound(
                    "instances.instanceFleets.2.member.instanceTypeConfigs.2.member.customAmiId",
                    &past_bound,
                )),
            ),
            (
                "a value far past the bound on the first fleet's first entry",
                None,
                None,
                vec![vec![Some(far_past.as_str())]],
                vec![],
                Some(past_the_bound(
                    "instances.instanceFleets.1.member.instanceTypeConfigs.1.member.customAmiId",
                    &far_past,
                )),
            ),
            (
                "a value past the bound on the second instance group",
                None,
                None,
                vec![],
                vec![Some(good), Some(past_bound.as_str())],
                Some(past_the_bound(
                    "instances.instanceGroups.2.member.customAmiId",
                    &past_bound,
                )),
            ),
            (
                "a value that is no AMI id at all on an instance group",
                None,
                None,
                vec![],
                vec![Some("my-golden-image")],
                Some(invalid_ami_id_message("my-golden-image")),
            ),
            (
                "an AMI id whose body is the wrong width",
                Some("ami-0123456789"),
                None,
                vec![],
                vec![],
                Some(invalid_ami_id_message("ami-0123456789")),
            ),
            (
                "an AMI id whose body is not hexadecimal",
                Some("ami-0123456789abcdefg"),
                None,
                vec![],
                vec![],
                Some(invalid_ami_id_message("ami-0123456789abcdefg")),
            ),
            (
                "the repo upgrade option with no custom AMI anywhere",
                None,
                Some("NONE"),
                vec![vec![None]],
                vec![],
                Some(REPO_UPGRADE_ON_BOOT_WITHOUT_CUSTOM_AMI_MESSAGE.to_string()),
            ),
            (
                "the repo upgrade option's other value with no custom AMI",
                None,
                Some("SECURITY"),
                vec![],
                vec![],
                Some(REPO_UPGRADE_ON_BOOT_WITHOUT_CUSTOM_AMI_MESSAGE.to_string()),
            ),
            (
                "the repo upgrade option beside a cluster AMI",
                Some(good),
                Some("SECURITY"),
                vec![],
                vec![],
                None,
            ),
            (
                "the repo upgrade option beside a fleet entry's AMI",
                None,
                Some("NONE"),
                vec![vec![Some(good)]],
                vec![],
                None,
            ),
            (
                "the repo upgrade option beside a value that is no AMI id",
                None,
                Some("NONE"),
                vec![],
                vec![Some("golden")],
                Some(invalid_ami_id_message("golden")),
            ),
        ];

        for (case, custom_ami_id, repo_upgrade_on_boot, fleets, groups, expected) in rows {
            let actual = refusal(custom_ami_id, repo_upgrade_on_boot, &fleets, &groups);
            assert_eq!(
                actual, expected,
                "case {case:?}: expected {expected:?}, got {actual:?}"
            );
        }
    }
}
