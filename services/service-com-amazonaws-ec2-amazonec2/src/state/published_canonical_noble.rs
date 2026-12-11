// SPDX-License-Identifier: CC0-1.0

//! Canonical Ubuntu Server 24.04 LTS HVM GP3 publications, build 20261203.

use super::{BOOT_MODE_UEFI, IMDS_SUPPORT_V2, ImageSpec};

const OWNER: &str = "099720109477";

// Canonical's released AWS stream lists both architectures in these Regions for
// this build. The emulator mints its own AMI and snapshot IDs.
// https://cloud-images.ubuntu.com/releases/streams/v1/com.ubuntu.cloud:released:aws.json
const REGIONS: &[&str] = &[
    "af-south-1",
    "ap-east-1",
    "ap-east-2",
    "ap-northeast-1",
    "ap-northeast-2",
    "ap-northeast-3",
    "ap-south-1",
    "ap-south-2",
    "ap-southeast-1",
    "ap-southeast-2",
    "ap-southeast-3",
    "ap-southeast-4",
    "ap-southeast-5",
    "ap-southeast-6",
    "ap-southeast-7",
    "ca-central-1",
    "ca-west-1",
    "eu-central-1",
    "eu-central-2",
    "eu-north-1",
    "eu-south-1",
    "eu-south-2",
    "eu-west-1",
    "eu-west-2",
    "eu-west-3",
    "il-central-1",
    "me-central-1",
    "mx-central-1",
    "sa-east-1",
    "us-east-1",
    "us-east-2",
    "us-west-1",
    "us-west-2",
];

const AMD64_PARAMETER: &str =
    "/aws/service/canonical/ubuntu/server/noble/stable/current/amd64/hvm/ebs-gp3/ami-id";
const ARM64_PARAMETER: &str =
    "/aws/service/canonical/ubuntu/server/noble/stable/current/arm64/hvm/ebs-gp3/ami-id";

// https://documentation.ubuntu.com/aws/aws-how-to/instances/build-cloudformation-templates/
pub(super) const CANONICAL_NOBLE_ALIASES: &[(&str, &str)] = &[
    (
        "/aws/service/canonical/ubuntu/server/24.04/stable/current/amd64/hvm/ebs-gp3/ami-id",
        AMD64_PARAMETER,
    ),
    (
        "/aws/service/canonical/ubuntu/server/24.04/stable/current/arm64/hvm/ebs-gp3/ami-id",
        ARM64_PARAMETER,
    ),
];

pub(super) fn canonical_noble_specs() -> impl Iterator<Item = (&'static str, ImageSpec)> {
    REGIONS.iter().flat_map(|&region| {
        [
            ("amd64", "x86_64", AMD64_PARAMETER),
            ("arm64", "arm64", ARM64_PARAMETER),
        ]
        .into_iter()
        .map(move |(ami_arch, ec2_arch, parameter)| {
            (
                region,
                ImageSpec {
                    name: format!(
                        "ubuntu/images/hvm-ssd-gp3/ubuntu-noble-24.04-{ami_arch}-server-20261203"
                    ),
                    description: format!("Canonical Ubuntu Server 24.04 LTS ({ami_arch})"),
                    architecture: ec2_arch.to_string(),
                    public: true,
                    owner_id: OWNER.to_string(),
                    // The public stream gives the build date, without an EC2 posting time.
                    creation_date: "2026-12-03T00:00:00.000Z".to_string(),
                    public_ssm_parameter_name: Some(parameter.to_string()),
                    root_volume_type: "gp3".to_string(),
                    boot_mode: (ami_arch == "arm64").then(|| BOOT_MODE_UEFI.to_string()),
                    imds_support: Some(IMDS_SUPPORT_V2.to_string()),
                    ..ImageSpec::default()
                },
            )
        })
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::ComAmazonawsEc2Amazonec2State;

    #[test]
    fn canonical_noble_public_aliases_resolve_only_in_published_regions() {
        let state = ComAmazonawsEc2Amazonec2State::default();
        let account = ::engine::emulator_account_id();
        let east = state.public_ssm_parameter_image_ids_in_region(account, "us-east-1");
        let west = state.public_ssm_parameter_image_ids_in_region(account, "us-west-2");
        for (alias, name) in CANONICAL_NOBLE_ALIASES {
            let id = &east[*name];
            assert_eq!(id, &east[*alias]);
            assert_eq!(west[*name], west[*alias]);
            assert_ne!(id, &west[*name]);
            assert!(state.image_is_in_region(id, "us-east-1"));
            assert!(!state.image_is_in_region(id, "us-west-2"));
            let image = &state.images[id];
            assert_eq!(image.owner_id.as_deref(), Some(OWNER));
            assert_eq!(image.public, Some(true));
            assert!(image.name.as_deref().unwrap().ends_with("-server-20261203"));
            assert_eq!(image.public_ssm_parameter_name.as_deref(), Some(*name));
        }
        for region in ["cn-north-1", "us-gov-west-1", "us-iso-east-1"] {
            let params = state.public_ssm_parameter_image_ids_in_region(account, region);
            assert!(!params.contains_key(AMD64_PARAMETER));
            assert!(!params.contains_key(ARM64_PARAMETER));
        }
    }
}
