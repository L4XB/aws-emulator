// SPDX-License-Identifier: CC0-1.0

//! The POPULATION of the AWS-managed catalogs this endpoint serves, end to end over the front
//! door.
//!
//! RULE under test: a read of a hierarchy AWS publishes its own data in enumerates EXACTLY the
//! names its publisher publishes there — every family that publisher publishes, and nothing it
//! does not — and each name resolves to a value held by the service that owns the published
//! data. A name of the published form that its publisher does not publish names nothing: it is
//! the modelled miss, and a hierarchy read of its level never reports it.
//!
//! The rows span the forms the Windows AMI alias namespace publishes rather than the base
//! family a launch tutorial names: each installation option, the localizations a release is
//! published in, the preinstalled SQL Server editions, the STIG-hardened builds, the builds
//! published under a prefix of their own (NitroTPM, legacy BIOS, EC2Launch v2) and the
//! container-host families, which publish a metadata document at the family's own name and the
//! image's id under it. Beside them are the names of that same form their publisher does NOT
//! publish, and both halves of the Global Infrastructure catalogue — its Regions and the
//! services it lists, which a client pages through.
//!
//! SOURCES: the name forms Amazon publishes under `/aws/service/ami-windows-latest/` (Amazon
//! EC2 User Guide, "Find a Windows AMI"), the ECS and EKS metadata documents published inside
//! that namespace (Amazon ECS Developer Guide, "Retrieve Windows ECS-optimized AMI metadata",
//! and Amazon EKS User Guide, "Retrieve recommended Windows AMI IDs"), the Ubuntu hierarchy
//! Canonical publishes, and the Region properties the AWS Systems Manager User Guide names in
//! "Calling AWS Region, service, and endpoint public parameters". WHICH releases, editions and
//! Regions each publisher publishes is service-published data no model describes, so these are
//! the catalogues this emulator publishes.
//!
//! Every case goes through the wire a client uses: `POST /` with
//! `X-Amz-Target: AmazonSSM.<Operation>` and an `awsJson1_1` body for Parameter Store, and an
//! `ec2Query` form POST for the Amazon EC2 read that proves the reported id names an image this
//! account can really describe. Nothing reaches into a state struct.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use super::parameter_store::{call, error_code};
use super::public_parameter_catalog::{
    describe_image, emulator, is_ami_id, listing, names, read_published, WINDOWS_NAMESPACE,
};

/// The hierarchy the Region half of the Global Infrastructure catalogue is published at.
const REGIONS_PATH: &str = "/aws/service/global-infrastructure/regions";

/// The hierarchy its SERVICE half is published at — the level AWS publishes one parameter per
/// service under, whose value is that service's own namespace.
const SERVICES_PATH: &str = "/aws/service/global-infrastructure/services";

/// Services the catalogue publishes, used to check the level is the published listing and not
/// a page of whatever happens to sort first: one that answers the data plane of this very
/// service, one of a different letter, and two whose namespace is not the word a client knows
/// the service by.
///
/// Source: the service half of the published Global Infrastructure catalogue (AWS Systems
/// Manager User Guide, "Calling AWS Region, service, and endpoint public parameters"), whose
/// leaf for a service is the service's own namespace.
const PUBLISHED_SERVICE_SAMPLE: &[&str] = &["ssm", "ec2", "monitoring", "elasticfilesystem"];

/// The largest page a hierarchy read may be asked for (`MaxResults` @range 1..10 on
/// `GetParametersByPath`), which is what a client pages the services level with.
const MAX_PAGE: usize = 10;

/// The hierarchy Canonical publishes its Ubuntu Server image ids in.
const UBUNTU_NAMESPACE: &str = "/aws/service/canonical/ubuntu";

/// The hierarchy Amazon publishes its Amazon Linux image ids in.
const AMAZON_LINUX_NAMESPACE: &str = "/aws/service/ami-amazon-linux-latest";

/// The leaf a container-host family publishes its image's id under.
const IMAGE_ID_LEAF: &str = "image_id";

/// The Windows families the namespace publishes, one per FORM it publishes: the base builds in
/// both installation options, a localized base build of an older release and of the newest one,
/// a preinstalled SQL Server build in English and in each localization that publishes one, the
/// STIG-hardened builds, and the builds published under a prefix of their own.
const PUBLISHED_WINDOWS_FAMILIES: &[&str] = &[
    "Windows_Server-2022-English-Full-Base",
    "Windows_Server-2022-English-Core-Base",
    "Windows_Server-2019-Russian-Full-Base",
    "Windows_Server-2016-Portuguese_Portugal-Full-Base",
    "Windows_Server-2025-Korean-Full-Base",
    "Windows_Server-2022-English-Full-SQL_2019_Web",
    "Windows_Server-2016-Japanese-Full-SQL_2017_Standard",
    "Windows_Server-2025-Korean-Full-SQL_2025_Enterprise",
    "Windows_Server-2019-English-STIG-Core",
    "TPM-Windows_Server-2022-English-STIG-Full",
    "TPM-Windows_Server-2025-English-Full-SQL_2025_Standard",
    "TPM-Windows_Server-2016-English-Core-Base",
    "BIOS-Windows_Server-2025-English-Core-Base",
    "EC2LaunchV2-Windows_Server-2019-English-Core-Base",
];

/// One container-host family of that namespace: what it is recommended for decides the facts
/// its metadata document publishes beside the image.
struct ContainerFamily {
    /// The family's name, which is the leaf the document is published at.
    family: &'static str,
    /// The members the document carries beyond the image's own id and name.
    facts: &'static [&'static str],
}

/// The members an Amazon ECS metadata document publishes about a container host.
const ECS_FACTS: &[&str] = &["ecs_agent_version", "ecs_runtime_version", "os", "schema_version"];

/// The members an Amazon EKS node-image document publishes.
const EKS_FACTS: &[&str] = &["release_version", "schema_version"];

/// The container-host families the suites read: an ECS-optimized build of the oldest and the
/// newest release the namespace publishes one of, and an EKS-optimized node image of a
/// Kubernetes minor of each release that publishes one.
const PUBLISHED_CONTAINER_FAMILIES: &[ContainerFamily] = &[
    ContainerFamily {
        family: "Windows_Server-2016-English-Full-ECS_Optimized",
        facts: ECS_FACTS,
    },
    ContainerFamily {
        family: "Windows_Server-2025-English-Core-ECS_Optimized",
        facts: ECS_FACTS,
    },
    ContainerFamily {
        family: "Windows_Server-2019-English-Full-EKS_Optimized-1.33",
        facts: EKS_FACTS,
    },
    ContainerFamily {
        family: "Windows_Server-2025-English-Core-EKS_Optimized-1.36",
        facts: EKS_FACTS,
    },
];

/// Names of the published form that their publisher does NOT publish: a root-device form a
/// release is not published in, the kernel-pinned names of a family published under its
/// version-independent name alone, SQL Server editions a release or a localization publishes
/// no build of, a Kubernetes minor outside the set a release is given node images for, and an
/// installation option a release publishes no container host in.
const UNPUBLISHED_NAMES: &[&str] = &[
    "/aws/service/canonical/ubuntu/server/22.04/stable/current/amd64/hvm/ebs-gp3/ami-id",
    "/aws/service/canonical/ubuntu/server/jammy/stable/current/arm64/hvm/ebs-gp3/ami-id",
    "/aws/service/ami-amazon-linux-latest/al2027-preview-ami-kernel-7.2-x86_64",
    "/aws/service/ami-amazon-linux-latest/al2027-preview-ami-minimal-kernel-7.2-arm64",
    "/aws/service/ami-windows-latest/Windows_Server-2025-English-Full-SQL_2025_Web",
    "/aws/service/ami-windows-latest/Windows_Server-2016-Japanese-Full-SQL_2017_Express",
    "/aws/service/ami-windows-latest/Windows_Server-2019-English-Core-EKS_Optimized-1.30",
    "/aws/service/ami-windows-latest/Windows_Server-2016-English-Core-ECS_Optimized",
];

/// One Region of the Global Infrastructure catalogue: the code its own parameter publishes, and
/// the properties published under it.
struct PublishedRegion {
    /// The Region code, which is the leaf and the value of the Region's own parameter.
    code: &'static str,
    /// "The long name of a Region", as the guide section names the property.
    long_name: &'static str,
    /// The partition the Region belongs to, as an ARN's partition field spells it.
    partition: &'static str,
    /// The domain the Region's service endpoints are served from.
    domain: &'static str,
}

/// The Regions the suite reads: one of each partition the catalogue publishes Regions of, so
/// the properties are read over the whole catalogue rather than over the commercial half.
const PUBLISHED_REGIONS: &[PublishedRegion] = &[
    PublishedRegion {
        code: "sa-west-1",
        long_name: "South America (Chile)",
        partition: "aws",
        domain: "amazonaws.com",
    },
    PublishedRegion {
        code: "eusc-de-east-1",
        long_name: "Europe (Brandenburg)",
        partition: "aws-eusc",
        domain: "amazonaws.eu",
    },
    PublishedRegion {
        code: "mx-central-1",
        long_name: "Mexico (Central)",
        partition: "aws",
        domain: "amazonaws.com",
    },
    PublishedRegion {
        code: "cn-northwest-1",
        long_name: "China (Ningxia)",
        partition: "aws-cn",
        domain: "amazonaws.com.cn",
    },
    PublishedRegion {
        code: "us-gov-east-1",
        long_name: "AWS GovCloud (US-East)",
        partition: "aws-us-gov",
        domain: "amazonaws.com",
    },
];

/// A Region code the catalogue publishes nothing for, so a read of its parameter is the
/// modelled miss: a Region of an isolated partition, which AWS publishes no Global
/// Infrastructure data for.
const UNPUBLISHED_REGION: &str = "us-iso-east-1";

/// The published name of one Windows family.
fn windows_name(family: &str) -> String {
    format!("{WINDOWS_NAMESPACE}/{family}")
}

/// The value `name` resolves to, asserted to have been served.
async fn published_value(router: &MultiServiceRouter, name: &str) -> String {
    read_published(router, name).await["Value"]
        .as_str()
        .unwrap_or_else(|| panic!("case {name}: a published parameter carries a Value"))
        .to_string()
}

/// RULE: every family the Windows AMI alias namespace publishes resolves to the id of an image
/// Amazon EC2 itself describes as a Windows build — whichever installation option,
/// localization, preinstalled edition or prefix its name carries.
#[tokio::test]
async fn every_published_windows_family_resolves_to_an_image_ec2_describes() {
    let router = emulator();

    for family in PUBLISHED_WINDOWS_FAMILIES {
        let name = windows_name(family);
        let case = format!("the family published as {name}");
        let image_id = published_value(&router, &name).await;
        assert!(
            is_ami_id(&image_id),
            "case {case}: expected the family to resolve to an AMI id, got {image_id:?}"
        );
        let (status, body) = describe_image(&router, &image_id).await;
        assert_eq!(
            status, 200,
            "case {case}: expected HTTP 200 from DescribeImages for {image_id}, got {status} \
             with {body}"
        );
        assert!(
            body.contains("<platform>windows</platform>"),
            "case {case}: expected the image to report the Windows platform, got {body}"
        );
        // The build the alias resolves to is a build OF that family: its name is the family's
        // own, with the build date it was published on after it.
        assert!(
            body.contains(&format!("<name>{family}-")),
            "case {case}: expected a build of the family {family}, got {body}"
        );
    }
}

/// RULE: a container-host family of that namespace publishes its metadata DOCUMENT at the
/// family's own name and the image's id under it, and the document names that very image.
#[tokio::test]
async fn a_container_host_family_publishes_its_document_and_the_image_it_names() {
    let router = emulator();

    for row in PUBLISHED_CONTAINER_FAMILIES {
        let name = windows_name(row.family);
        let case = format!("the container-host family published as {name}");
        let image_id = published_value(&router, &format!("{name}/{IMAGE_ID_LEAF}")).await;
        assert!(
            is_ami_id(&image_id),
            "case {case}: expected the image_id leaf to resolve to an AMI id, got {image_id:?}"
        );
        let document: Value = serde_json::from_str(&published_value(&router, &name).await)
            .unwrap_or_else(|error| {
                panic!("case {case}: expected the family to publish a JSON document: {error}")
            });
        assert_eq!(
            document[IMAGE_ID_LEAF].as_str(),
            Some(image_id.as_str()),
            "case {case}: expected the document to name the image its leaf resolves to, got \
             {document}"
        );
        assert_eq!(
            document["image_name"]
                .as_str()
                .map(|name| name.starts_with(row.family)),
            Some(true),
            "case {case}: expected the document to carry the build's own name, got {document}"
        );
        for fact in row.facts {
            assert!(
                !document[*fact].is_null(),
                "case {case}: expected the document to publish {fact}, got {document}"
            );
        }
        // The id the document names is an image this account can describe, so a client that
        // reads the document rather than the leaf launches the same build.
        let (status, body) = describe_image(&router, &image_id).await;
        assert_eq!(
            status, 200,
            "case {case}: expected HTTP 200 from DescribeImages for {image_id}, got {status} \
             with {body}"
        );
    }
}

/// RULE (the other half): a name of the published form that its publisher does not publish
/// names nothing — the modelled `ParameterNotFound` — and a hierarchy read of the namespace it
/// would lie in never reports it.
#[tokio::test]
async fn a_name_its_publisher_does_not_publish_is_a_miss_and_is_enumerated_nowhere() {
    let router = emulator();

    for name in UNPUBLISHED_NAMES {
        let case = format!("the unpublished name {name}");
        let (status, body) = call(&router, "GetParameter", &json!({ "Name": name })).await;
        assert_eq!(
            status, 400,
            "case {case}: expected HTTP 400 for a name nothing publishes, got {status} with \
             {body}"
        );
        assert_eq!(
            error_code(&body),
            "ParameterNotFound",
            "case {case}: expected the modelled miss, got {body}"
        );
    }

    // And no read of a namespace enumerates one of them: the population a client discovers is
    // the population its publisher publishes.
    for namespace in [WINDOWS_NAMESPACE, UBUNTU_NAMESPACE, AMAZON_LINUX_NAMESPACE] {
        let case = format!("the recursive read of {namespace}");
        let enumerated = names(&listing(&router, &case, namespace, true).await);
        assert!(
            !enumerated.is_empty(),
            "case {case}: expected the namespace to publish a population, got an empty page"
        );
        for name in UNPUBLISHED_NAMES {
            assert!(
                !enumerated.iter().any(|held| held == name),
                "case {case}: expected the read not to report {name}, got {enumerated:?}"
            );
        }
    }

    // The published families of the same namespaces ARE enumerated, so the miss above is the
    // name missing rather than the namespace being empty.
    let enumerated = names(&listing(&router, WINDOWS_NAMESPACE, WINDOWS_NAMESPACE, true).await);
    for family in PUBLISHED_WINDOWS_FAMILIES {
        let wanted = windows_name(family);
        assert!(
            enumerated.contains(&wanted),
            "case {wanted}: expected the namespace read to report it, got {enumerated:?}"
        );
    }
}

/// RULE: the Region half of the Global Infrastructure catalogue publishes one parameter per
/// published Region, whose value is the Region code, with the long name, partition and domain
/// published under it — and nothing for a Region AWS publishes no Global Infrastructure data
/// for. The SERVICE half is a level AWS publishes in that this endpoint holds no data for, so
/// a read of it reports the nothing it holds rather than refusing the namespace.
#[tokio::test]
async fn the_region_catalogue_publishes_every_region_it_holds_with_its_properties() {
    let router = emulator();
    let enumerated = names(&listing(&router, "the Regions level", REGIONS_PATH, false).await);

    for row in PUBLISHED_REGIONS {
        let name = format!("{REGIONS_PATH}/{}", row.code);
        let case = format!("the Region published as {name}");
        assert!(
            enumerated.contains(&name),
            "case {case}: expected the Regions level to enumerate it, got {enumerated:?}"
        );
        let code = published_value(&router, &name).await;
        assert_eq!(
            code, row.code,
            "case {case}: expected the Region's own parameter to publish its code, got {code:?}"
        );
        for (property, expected) in [
            ("longName", row.long_name),
            ("partition", row.partition),
            ("domain", row.domain),
        ] {
            let property_name = format!("{name}/{property}");
            let served = published_value(&router, &property_name).await;
            assert_eq!(
                served, expected,
                "case {case}: expected {property_name} to publish {expected:?}, got {served:?}"
            );
        }
    }

    let name = format!("{REGIONS_PATH}/{UNPUBLISHED_REGION}");
    let case = format!("the unpublished Region {name}");
    let (status, body) = call(&router, "GetParameter", &json!({ "Name": name })).await;
    assert_eq!(
        status, 400,
        "case {case}: expected HTTP 400 for a Region the catalogue publishes nothing for, got \
         {status} with {body}"
    );
    assert_eq!(
        error_code(&body),
        "ParameterNotFound",
        "case {case}: expected the modelled miss, got {body}"
    );

    // The service half of the same catalogue: a level AWS publishes one parameter per service
    // in, so the read is SERVED with those names — each publishing the service's own namespace
    // — and a page is filled to `MaxResults` and carries a continuation token while rows
    // remain, rather than reporting the level as empty.
    let case = "the service half of the catalogue";
    let mut served: std::collections::BTreeMap<String, String> = std::collections::BTreeMap::new();
    let mut token: Option<String> = None;
    let mut pages = 0_usize;
    loop {
        let mut body = json!({ "Path": SERVICES_PATH, "MaxResults": MAX_PAGE });
        if let Some(resume) = token.clone() {
            body["NextToken"] = json!(resume);
        }
        let (status, page) = call(&router, "GetParametersByPath", &body).await;
        assert_eq!(
            status, 200,
            "case {case}: expected the read of {SERVICES_PATH} to be served, got {status} with \
             {page}"
        );
        let rows = page["Parameters"].as_array().cloned().unwrap_or_default();
        token = page["NextToken"]
            .as_str()
            .filter(|resume| !resume.is_empty())
            .map(str::to_string);
        if token.is_some() {
            assert_eq!(
                rows.len(),
                MAX_PAGE,
                "case {case}: a page handed back with a continuation token is filled to \
                 MaxResults, got {} rows in {page}",
                rows.len()
            );
        }
        for row in rows {
            let name = row["Name"].as_str().unwrap_or_default().to_string();
            let value = row["Value"].as_str().unwrap_or_default().to_string();
            assert_eq!(
                (row["Type"].as_str(), row["DataType"].as_str()),
                (Some("String"), Some("text")),
                "case {case}: a published service row is a text String parameter, got {row}"
            );
            served.insert(name, value);
        }
        pages += 1;
        assert!(
            pages < 200,
            "case {case}: the walk of {SERVICES_PATH} must end, got {pages} pages"
        );
        if token.is_none() {
            break;
        }
    }
    assert!(
        served.len() > MAX_PAGE,
        "case {case}: expected the published services listing, got {served:?}"
    );
    for service in PUBLISHED_SERVICE_SAMPLE {
        let name = format!("{SERVICES_PATH}/{service}");
        assert_eq!(
            served.get(&name).map(String::as_str),
            Some(*service),
            "case {service}: expected {name} to publish the service's own namespace, got {:?}",
            served.get(&name)
        );
    }
}
