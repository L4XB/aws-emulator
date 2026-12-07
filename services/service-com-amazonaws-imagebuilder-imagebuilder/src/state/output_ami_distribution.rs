// SPDX-License-Identifier: CC0-1.0

//! What a distribution configuration DOES with the AMI a build produced: the copy of it each
//! other target Region gets.
//!
//! "Each entry defines how output images are distributed in one target Amazon Web Services
//! Region" (`DistributionConfiguration`'s `distributions`), and an image's output resources
//! are "the Amazon EC2 AMIs created by this image. The list contains one entry per AMI,
//! including copies that distribution created in each target Amazon Web Services Region and
//! account" (`smithy_query(query="shape",shape="OutputResources")`). So a build does not stop
//! at the AMI it registered where it ran: EVERY entry of the configuration it referenced is
//! executed, and the AMI of a target Region other than the build's is a COPY of that AMI in
//! that Region — `ec2:CopyImage`, which "initiates an AMI copy operation" and whose copy
//! "must be initiated in the destination Region", so the copy is asked of the TARGET Region's
//! endpoint and names the build's Region as its source.
//!
//! What the entry decides about its copy is the entry's own
//! `amiDistributionConfiguration`, read exactly as that structure documents it:
//!
//! * the NAME is the one that entry configures, with its build-date tag expanded
//!   ([`super::output_ami_name`]) — the same reading the build Region's AMI gets, applied per
//!   entry, which is what makes each target's AMI named the way that target asked;
//! * the DESCRIPTION is the one that entry configures and nothing else: "if you don't specify
//!   a description, the AMI in the build Region uses the image recipe's description … copies
//!   distributed to other Regions and accounts don't receive a default description"
//!   (`smithy_query(query="doc",shape="AmiDistributionConfiguration",member="description")`);
//! * the TAGS are "the tags to apply to AMIs distributed to this Region" (`amiTags`), beside
//!   the two tags this service marks what it creates with. A recipe's own `amiTags` are not
//!   among them — those are "tags that are applied to the AMI that Image Builder creates
//!   during the Build phase prior to image distribution"
//!   (`smithy_query(query="doc",shape="CreateImageRecipeRequest",member="amiTags")`), which is
//!   the AMI of the build Region — and `ec2:CopyImage` carries no tag of the source over of
//!   its own accord ("default: your user-defined AMI tags are not copied").
//!
//! An AMI of a target Region is EC2's resource there, exactly as the build Region's is
//! ([`super::build_output_ami_on_an_instance`]): what this module records is what EC2 answered
//! about the copy it made, read back once the copy has finished registering, and a target whose
//! copy EC2 did not make records nothing — no id EC2 would not resolve is invented here, and
//! the image reports one entry per target that really has an AMI.

use std::collections::BTreeMap;
use std::time::SystemTime;

use ::smithy_server_runtime::EmbeddedEmulator;

use crate::ops::types::Distribution;

use super::{OutputAmiRecord, PlannedImageBuild};

/// One target Region a build DISTRIBUTES its output AMI to: everything the entry configuring
/// that target decides about the copy EC2 makes there.
///
/// The build's OWN Region is not one of these: its AMI is the image the build made of its
/// build instance rather than a copy of anything ([`super::PlannedImageBuild`]).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PlannedDistribution {
    /// "The target Region" of the entry (`Distribution`'s `region`), which is the Region the
    /// copy is made in and the Region the recorded AMI reports.
    pub region: String,
    /// The name the AMI distributed to this target carries ([`super::output_ami_name`]).
    pub ami_name: String,
    /// The description it carries, when this entry configures one.
    pub ami_description: Option<String>,
    /// "The tags to apply to AMIs distributed to this Region", as this entry asked for them.
    pub ami_tags: BTreeMap<String, String>,
}

/// The targets the build of the image `image_name`, run in `build_region` and queued at
/// `queued_at`, distributes its AMI to: one per entry of `distributions` naming another Region.
///
/// The entries are read in the order the configuration holds them, so the AMIs an image reports
/// follow the configuration a client wrote. An entry naming the build Region itself describes
/// the AMI the build registers where it runs, which is not a copy, so it is not among these.
#[must_use]
pub fn planned_distributions(
    distributions: &[Distribution],
    build_region: &str,
    image_name: &str,
    queued_at: SystemTime,
) -> Vec<PlannedDistribution> {
    distributions
        .iter()
        .filter(|entry| entry.region != build_region)
        .map(|entry| {
            let configured = entry.ami_distribution_configuration.as_ref();
            PlannedDistribution {
                region: entry.region.clone(),
                ami_name: super::output_ami_name(
                    configured.and_then(|settings| settings.name.as_deref()),
                    image_name,
                    queued_at,
                ),
                ami_description: configured.and_then(|settings| settings.description.clone()),
                // The modelled `TagMap` is unordered, and the tags a copy carries are handed to
                // EC2 as a list, so they are held in key order here: one target's tags reach
                // EC2 the same way however the map was iterated.
                ami_tags: configured
                    .and_then(|settings| settings.ami_tags.clone())
                    .unwrap_or_default()
                    .into_iter()
                    .collect(),
            }
        })
        .collect()
}

/// Distribute the AMI `produced` of the build `planned` to every target Region that build's
/// distribution configuration names, and answer what EC2 answered about the copy it made in
/// each — one record per target an AMI really exists in, in the order the configuration named
/// them.
///
/// Called by the task that images the build instance, once the AMI the copies are copies OF has
/// been registered: a copy cannot be made of an image that does not exist yet.
///
/// Every copy is STARTED before any of them is waited for, and the waits share ONE deadline:
/// the targets are independent of one another, so none of them waits out another's registration
/// and the work this leaves behind is bounded by that single wait however many targets there
/// are. How many there can be is bounded where the configuration is created — "a region may
/// appear in a distribution configuration at most once" ([`super::refused_distributions`]), so a
/// configuration names at most one entry per Region of the partition.
pub async fn distributed_output_amis(
    callback: &EmbeddedEmulator,
    planned: &PlannedImageBuild,
    produced: &OutputAmiRecord,
) -> Vec<OutputAmiRecord> {
    let mut started = Vec::new();
    for target in &planned.distributions {
        let Some(client) = super::ec2_client_for(callback, &target.region) else {
            // At `warn`: a target no endpoint can be addressed in has no AMI, which is why the
            // image reports none for it, exactly as a refused copy does. The target is rendered
            // in its escaped `Debug` form, so a label carrying a newline cannot forge a log
            // line.
            ::tracing::warn!(
                region = ?target.region,
                "a target Region of a distribution configuration names no Region an endpoint \
                 can be addressed in, so the build distributed no AMI to it"
            );
            continue;
        };
        if let Some(image_id) = copy_the_output_ami(&client, planned, produced, target).await {
            started.push((target, client, image_id));
        }
    }
    let deadline = super::readiness_deadline();
    let mut distributed = Vec::with_capacity(started.len());
    for (target, client, image_id) in started {
        if let Some(copied) =
            super::registered_output_ami_by(&client, &target.region, &image_id, deadline).await
        {
            distributed.push(copied);
        }
    }
    distributed
}

/// Ask EC2 for the copy of `produced` that `target` configures and answer the AMI id EC2
/// minted, or `None` when EC2 made no copy.
///
/// The call is made against the TARGET Region's endpoint and names the Region the AMI it copies
/// lives in, which is how "the copy operation must be initiated in the destination Region"
/// (`ec2:CopyImage`) reads. The copy carries the name, description and tags the entry decided
/// (see the module docs) beside the two tags this service marks what it creates with, so a
/// client can see which build the AMI of a target Region belongs to.
async fn copy_the_output_ami(
    client: &::aws_sdk_ec2::Client,
    planned: &PlannedImageBuild,
    produced: &OutputAmiRecord,
    target: &PlannedDistribution,
) -> Option<String> {
    let tags = super::output_ami_tags(&planned.build_version_arn, &target.ami_tags);
    let copied = client
        .copy_image()
        .source_region(&produced.region)
        .source_image_id(&produced.image)
        .name(&target.ami_name)
        .set_description(target.ami_description.clone())
        .tag_specifications(
            ::aws_sdk_ec2::types::TagSpecification::builder()
                .resource_type(::aws_sdk_ec2::types::ResourceType::Image)
                .set_tags(Some(tags))
                .build(),
        )
        .send()
        .await;
    match copied {
        Ok(answer) => answer.image_id,
        Err(error) => {
            // At `warn`: a target whose copy EC2 refused has no AMI, which is why the image
            // reports none for it, and EC2's own refusal is the reason. The target Region is
            // rendered in its escaped `Debug` form, so a label carrying a newline cannot forge
            // a log line.
            ::tracing::warn!(
                region = ?target.region,
                error = %::aws_smithy_types::error::display::DisplayErrorContext(&error),
                "the output AMI of an image build could not be copied to a target Region of \
                 its distribution configuration with the emulator's EC2"
            );
            None
        }
    }
}

#[cfg(test)]
mod tests {
    //! What the targets of a distribution configuration are planned as, asserted without an EC2
    //! to copy anything in. The wire behaviour — that a build registers one AMI per target
    //! Region and that a read of the image reports them all — is asserted through the router in
    //! `tests/all/distributed_output_amis.rs`.

    use std::time::Duration;

    use super::*;
    use crate::ops::types::AmiDistributionConfiguration;

    /// The instant a case's build was queued at, with microseconds in it so an expanded
    /// build-date tag is asserted on a sub-second instant.
    fn queued() -> SystemTime {
        SystemTime::UNIX_EPOCH + Duration::from_micros(1_666_823_405_912_619)
    }

    /// The build timestamp [`queued`] renders as, which an expanded name carries.
    const TIMESTAMP: &str = "2022-10-26T22-30-05.912619Z";

    /// One entry of a distribution configuration.
    fn entry(region: &str, settings: Option<AmiDistributionConfiguration>) -> Distribution {
        Distribution {
            region: region.to_string(),
            ami_distribution_configuration: settings,
            ..Distribution::default()
        }
    }

    /// RULE: every entry of a distribution configuration naming a Region other than the build's
    /// is a target the build distributes its AMI to, in the order the configuration holds them,
    /// each carrying the name that entry configured with its build-date tag expanded, that
    /// entry's own description and that entry's own tags.
    #[test]
    fn every_entry_of_another_region_is_a_target_the_build_distributes_to() {
        let distributions = vec![
            entry(
                "us-east-1",
                Some(AmiDistributionConfiguration {
                    name: Some("home-{{ imagebuilder:buildDate }}".to_string()),
                    ..AmiDistributionConfiguration::default()
                }),
            ),
            entry(
                "us-east-2",
                Some(AmiDistributionConfiguration {
                    name: Some("away-{{ imagebuilder:buildDate }}".to_string()),
                    description: Some("the copy in the second Region".to_string()),
                    ami_tags: Some(
                        [("DistributionRegion".to_string(), "us-east-2".to_string())]
                            .into_iter()
                            .collect(),
                    ),
                    ..AmiDistributionConfiguration::default()
                }),
            ),
            entry("eu-west-1", None),
        ];
        let planned = planned_distributions(&distributions, "us-east-1", "my-image", queued());
        let regions: Vec<&str> = planned
            .iter()
            .map(|target| target.region.as_str())
            .collect();
        assert_eq!(
            regions,
            vec!["us-east-2", "eu-west-1"],
            "case \"the targets other than the build Region\": got {planned:?}"
        );
        let away = &planned[0];
        assert_eq!(
            away.ami_name,
            format!("away-{TIMESTAMP}"),
            "case \"the name an entry configured\": got {away:?}"
        );
        assert_eq!(
            away.ami_description.as_deref(),
            Some("the copy in the second Region"),
            "case \"the description an entry configured\": got {away:?}"
        );
        assert_eq!(
            away.ami_tags.get("DistributionRegion").map(String::as_str),
            Some("us-east-2"),
            "case \"the tags an entry configured\": got {away:?}"
        );
        // "If you don't specify a name, Image Builder names the output AMI with the image name
        // followed by the build timestamp", and a copy receives no default description.
        let default = &planned[1];
        assert_eq!(
            default.ami_name,
            format!("my-image {TIMESTAMP}"),
            "case \"an entry that configures no name\": got {default:?}"
        );
        assert!(
            default.ami_description.is_none() && default.ami_tags.is_empty(),
            "case \"an entry that configures nothing else\": expected no description and no \
             tags, got {default:?}"
        );
    }

    /// RULE: a configuration that names no Region other than the build's distributes to no
    /// target at all — the AMI the build registered where it ran is the only one it produces.
    #[test]
    fn a_configuration_of_the_build_region_alone_has_no_target_to_distribute_to() {
        // (case, the entries the configuration holds)
        let rows = [
            ("no entry at all", Vec::new()),
            ("the build Region alone", vec![entry("us-west-2", None)]),
        ];
        for (case, distributions) in &rows {
            let planned = planned_distributions(distributions, "us-west-2", "my-image", queued());
            assert!(
                planned.is_empty(),
                "case {case:?}: expected no target, got {planned:?}"
            );
        }
    }
}
