// SPDX-License-Identifier: CC0-1.0

//! What a published parameter's `DataType` reports, end to end over the front door.
//!
//! RULE under test: "the data type of the parameter, such as `text`, `aws:ec2:image`, or
//! `json`. The default is `text`" (`smithy_query(query="doc", shape="Parameter",
//! member="DataType")`) — a parameter's data type is the one DECLARED for its version by whoever
//! wrote it, reported back unchanged, and the default when nothing declared one; it is never
//! read off the value or off the name's spelling, so a value in the required format of some data
//! type is not evidence that the record declares it. For a name of the hierarchy AWS publishes
//! its own parameters in, that writer is the PUBLISHER of the hierarchy the name lies in: the
//! publishers that declare none report the default, image-valued aliases included, and one that
//! declares a data type reports that one for every name it publishes.
//!
//! Every case goes through the wire a client uses: `POST /` with
//! `X-Amz-Target: AmazonSSM.<Operation>` and an `awsJson1_1` body for Parameter Store, and an
//! `ec2Query` form POST for the Amazon EC2 read that proves an alias's value names an image that
//! service really serves (`OPERATIONS.md`, "Wire protocol"). Nothing reaches into a state
//! struct; the harness is this crate's own ([`super::public_parameter_catalog`]).
//!
//! The rows span what the rule generalises over: which service publishes the name (the Amazon
//! Linux and Windows AMI aliases, a container host's recommended-image hierarchy, a
//! Bottlerocket build, a Canonical Ubuntu build, the Global Infrastructure reference data),
//! which name form it publishes it under (an alias leaf, an `image_id` leaf, an `ami-id` leaf, a
//! fact leaf), whether the value is an identifier or a fact, and which data type the publisher
//! records — and the catalog-wide suite reads the rule off the WHOLE published hierarchy rather
//! than off this table, so the two cannot disagree about what is published.

use serde_json::json;

use super::parameter_store::call;
use super::public_parameter_catalog::{
    describe_image, element, emulator, is_ami_id, names, published_data_type, read_published,
    recursive_listing, PUBLISHED_DATA_TYPE, PUBLISHED_IMAGE_DATA_TYPE, PUBLISHED_TYPE,
};

/// The hierarchy AWS publishes its own parameters in, as a client writes it.
const PUBLISHED_ROOT: &str = "/aws";

/// One published name to read, and what its value IS.
struct Published {
    /// What it is, for a case label.
    case: &'static str,
    /// The published name.
    name: &'static str,
    /// Whether its value is the identifier of an image rather than a fact published beside
    /// one — which the rule says does not decide the reported data type.
    names_an_image: bool,
    /// The data type the publisher of the name records with it.
    data_type: &'static str,
}

/// The published names the table below reads.
///
/// SOURCE: the namespaces this emulator's published catalog holds — the AMI aliases AWS
/// publishes an operating system's current build under (Amazon EC2 User Guide, "Use a Systems
/// Manager parameter instead of an AMI ID"), the `image_id` leaf and the facts published beside
/// it in a service's recommended-image hierarchy (Amazon ECS Developer Guide, "Retrieve Amazon
/// ECS-optimized AMI metadata"), and the Global Infrastructure reference data published in the
/// same hierarchy by nothing that owns an image at all.
const PUBLISHED: &[Published] = &[
    Published {
        case: "the Amazon Linux 2023 alias for 64-bit x86",
        name: "/aws/service/ami-amazon-linux-latest/al2023-ami-kernel-default-x86_64",
        names_an_image: true,
        data_type: PUBLISHED_DATA_TYPE,
    },
    Published {
        case: "the same family on 64-bit Arm",
        name: "/aws/service/ami-amazon-linux-latest/al2023-ami-kernel-default-arm64",
        names_an_image: true,
        data_type: PUBLISHED_DATA_TYPE,
    },
    Published {
        case: "a Windows Server alias",
        name: "/aws/service/ami-windows-latest/Windows_Server-2022-English-Full-Base",
        names_an_image: true,
        data_type: PUBLISHED_DATA_TYPE,
    },
    Published {
        case: "the image_id leaf of a container host's recommended-image hierarchy",
        name: "/aws/service/ecs/optimized-ami/amazon-linux-2023/recommended/image_id",
        names_an_image: true,
        data_type: PUBLISHED_DATA_TYPE,
    },
    Published {
        case: "a Bottlerocket build's image_id leaf",
        name: "/aws/service/bottlerocket/aws-ecs-2/arm64/latest/image_id",
        names_an_image: true,
        data_type: PUBLISHED_DATA_TYPE,
    },
    // The publisher that DOES record a data type: the same kind of value as the aliases above,
    // reported under the data type its own records declare.
    Published {
        case: "the ami-id leaf of a Canonical Ubuntu build",
        name: "/aws/service/canonical/ubuntu/server/22.04/stable/current/amd64/hvm/ebs-gp2/\
               ami-id",
        names_an_image: true,
        data_type: PUBLISHED_IMAGE_DATA_TYPE,
    },
    // The contrast: published values that are FACTS, in a hierarchy that publishes an image
    // beside them and in one that publishes no image at all.
    Published {
        case: "the operating system a recommended image is built on",
        name: "/aws/service/ecs/optimized-ami/amazon-linux-2023/recommended/os",
        names_an_image: false,
        data_type: PUBLISHED_DATA_TYPE,
    },
    Published {
        case: "the long name of a Region, published by nothing that owns an image",
        name: "/aws/service/global-infrastructure/regions/us-west-2/longName",
        names_an_image: false,
        data_type: PUBLISHED_DATA_TYPE,
    },
];

/// RULE: every published name reports the data type ITS PUBLISHER records — the default where
/// the publisher declares none, whether the value is an image id or a fact — through the single
/// read, and the metadata read of the same name reports that very data type, so the two readers
/// cannot disagree.
#[tokio::test]
async fn a_published_name_reports_the_data_type_its_publisher_records() {
    let router = emulator();
    assert!(
        PUBLISHED
            .iter()
            .any(|row| row.data_type == PUBLISHED_IMAGE_DATA_TYPE)
            && PUBLISHED
                .iter()
                .any(|row| row.data_type == PUBLISHED_DATA_TYPE),
        "the table must span both the publishers that declare a data type and those that \
         declare none"
    );

    for row in PUBLISHED {
        let case = row.case;
        let expected = row.data_type;
        let parameter = read_published(&router, row.name).await;
        let value = parameter["Value"].as_str().unwrap_or_default().to_string();
        assert_eq!(
            is_ami_id(&value),
            row.names_an_image,
            "case {case:?}: expected {} an AMI id, got {value:?}",
            if row.names_an_image {
                "the value to be"
            } else {
                "the value not to be"
            }
        );
        assert_eq!(
            parameter["DataType"].as_str(),
            Some(expected),
            "case {case:?}: expected DataType {expected}, got {parameter}"
        );
        assert_eq!(
            parameter["Type"].as_str(),
            Some(PUBLISHED_TYPE),
            "case {case:?}: expected Type {PUBLISHED_TYPE}, got {parameter}"
        );

        // The metadata read reports no value, so its data type is the only thing it says about
        // what the name resolves to: it must be the same one.
        let (status, described) = call(
            &router,
            "DescribeParameters",
            &json!({
                "ParameterFilters": [
                    { "Key": "Name", "Option": "Equals", "Values": [row.name] }
                ]
            }),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected HTTP 200 from DescribeParameters, got {status} with \
             {described}"
        );
        let entries = described["Parameters"].as_array().cloned().unwrap_or_default();
        assert_eq!(
            entries.len(),
            1,
            "case {case:?}: expected the published name to be described once, got {described}"
        );
        assert_eq!(
            entries[0]["DataType"].as_str(),
            Some(expected),
            "case {case:?}: expected the metadata read to report DataType {expected}, got {}",
            entries[0]
        );
    }
}

/// RULE, read off the CATALOG rather than off the table above: every published parameter carries
/// the data type its publisher records — so no published name of any namespace is reported under
/// a data type its record never declared, and the catalog publishes identifiers under BOTH data
/// types, which is what shows the shape of the value does not decide the member.
#[tokio::test]
async fn the_whole_catalog_reports_what_each_publisher_records() {
    let router = emulator();
    let catalog = recursive_listing(&router, "the whole published catalog", PUBLISHED_ROOT).await;
    assert!(
        catalog.len() > 1,
        "the catalog must publish more than one name for this to span, got {:?}",
        names(&catalog)
    );

    let mut default_typed_identifiers = 0_usize;
    let mut image_typed_identifiers = 0_usize;
    let mut facts = 0_usize;
    for parameter in &catalog {
        let name = parameter["Name"].as_str().unwrap_or_default().to_string();
        let value = parameter["Value"].as_str().unwrap_or_default().to_string();
        let case = format!("published name {name}");
        let expected = published_data_type(&name);
        if !is_ami_id(&value) {
            facts += 1;
        } else if expected == PUBLISHED_IMAGE_DATA_TYPE {
            image_typed_identifiers += 1;
        } else {
            default_typed_identifiers += 1;
        }
        assert_eq!(
            parameter["DataType"].as_str(),
            Some(expected),
            "case {case:?}: expected DataType {expected} for value {value:?}, got \
             {parameter}"
        );
    }
    assert!(
        default_typed_identifiers > 0 && image_typed_identifiers > 0 && facts > 0,
        "the catalog must publish identifiers under both data types and facts beside them for \
         this to be a contrast, got {default_typed_identifiers} default-typed identifiers, \
         {image_typed_identifiers} image-typed identifiers and {facts} facts"
    );
}

/// RULE (the backed outcome the data type says nothing about): a published name whose value is an
/// image id names an image Amazon EC2 itself serves, read through that service's own front door
/// — under either data type a publisher records it, so the member is shown not to decide what
/// the value is.
#[tokio::test]
async fn every_published_image_id_names_an_image_ec2_serves() {
    let router = emulator();

    for row in PUBLISHED.iter().filter(|row| row.names_an_image) {
        let case = row.case;
        let parameter = read_published(&router, row.name).await;
        let image_id = parameter["Value"].as_str().unwrap_or_default().to_string();
        assert_eq!(
            parameter["DataType"].as_str(),
            Some(row.data_type),
            "case {case:?}: expected DataType {}, got {parameter}",
            row.data_type
        );

        let (status, body) = describe_image(&router, &image_id).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected HTTP 200 from DescribeImages for {image_id}, got {status} \
             with {body}"
        );
        assert_eq!(
            element(&body, "imageId").as_deref(),
            Some(image_id.as_str()),
            "case {case:?}: expected the described image to be {image_id}, got {body}"
        );
    }
}
