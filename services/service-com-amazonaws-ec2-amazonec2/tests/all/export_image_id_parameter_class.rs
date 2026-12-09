// SPDX-License-Identifier: CC0-1.0

//! WHICH CLASS `ExportImage` refuses an `ImageId` it cannot read with.
//!
//! The RULE asserted here, over a table of values: **`ExportImage` validates its `ImageId` with
//! EC2's GENERIC request-parameter id parser — a value outside the AMI ids EC2 issues is
//! refused `InvalidParameter` (HTTP 400) with the quoted-id sentence `Invalid id: "<value>"`,
//! before any image is looked up — while an id it CAN read that the account can see no image
//! for is the resource-specific `InvalidAMIID.NotFound`.** Nothing is recorded for either.
//!
//! Why it matters: a client that tells a malformed or unknown export ARGUMENT from a missing
//! AMI RESOURCE branches on the code, so answering the resource class for a value the parser
//! never read sends it down the wrong branch — and the message it parses differs too.
//!
//! The rows differ along what the rule generalises over — the ways a value falls outside the
//! AMI ids EC2 issues: the all-zero placeholder in each of the two published id forms, a long
//! form whose leading digit is above zero (that form carries 68 bits for a 64-bit identifier, so
//! an issued id always reads `ami-0…`), a suffix one digit short of and one past each published
//! length, a non-hexadecimal and an upper-case digit, another resource kind's prefix, and a bare
//! name. The served rows are the other side of the rule: the retired SHORT form, which this
//! service CAN read as an id and therefore answers about the image it names, an id of the form
//! EC2 issues that no image has, and an AMI the account really holds.
//!
//! The echoed value is read out of the request, so each row's expected message is computed here
//! from the value that row sent rather than from the answer being checked.

use ec2::state::{
    ComAmazonawsEc2Amazonec2State as Ec2State, INVALID_AMI_ID_NOT_FOUND, INVALID_PARAMETER,
    ImageSpec, MISSING_PARAMETER,
};
use service_com_amazonaws_ec2_amazonec2 as ec2;
use smithy_server_runtime::MultiServiceRouter;

use super::ec2_query::{call, element, error_code, error_message};

/// The Region every call here is signed for.
const REGION: &str = "us-west-2";

/// The destination every export below names: a bucket name inside Amazon S3's naming rules, so
/// no row is refused for the destination instead.
const BUCKET: &str = "vm-exports";

/// The disk image format every export below asks for — a member of the modelled
/// `DiskImageFormat` enum.
const FORMAT: &str = "VMDK";

/// An AMI id of the form EC2 ISSUES (`ami-` plus 17 hexadecimal digits under a leading `0`)
/// that no image of this account is stored under: the id this operation CAN read.
const READABLE_UNKNOWN_IMAGE_ID: &str = "ami-0ffffffffffffffff";

/// The sentence EC2's generic id parser refuses a value it cannot read as an id of the kind the
/// parameter names with: the fixed prefix and the offending value from the REQUEST, in DOUBLE
/// quotes. Spelled here rather than taken from the emulator's own helper, so this suite pins
/// AWS's template.
fn invalid_id_sentence(value: &str) -> String {
    format!("Invalid id: \"{value}\"")
}

/// One `ExportImage` call naming `image_id`, with every other member a value EC2 accepts.
async fn export(router: &MultiServiceRouter, image_id: &str) -> (u16, String) {
    call(
        router,
        REGION,
        "ExportImage",
        &[
            ("ImageId".to_string(), image_id.to_string()),
            ("DiskImageFormat".to_string(), FORMAT.to_string()),
            ("S3ExportLocation.S3Bucket".to_string(), BUCKET.to_string()),
        ],
    )
    .await
}

/// How many export image tasks this service holds.
fn stored_tasks(engine: &engine::InMemoryEngine) -> usize {
    engine.state::<Ec2State>().lock().export_image_tasks.len()
}

/// RULE: every value outside the AMI ids EC2 issues is refused with the generic parameter
/// class and the quoted-id sentence, and no task is stored for it.
#[tokio::test]
async fn an_image_id_outside_the_issued_form_is_refused_as_a_parameter() {
    let (router, engine) = super::ec2_query::emulator();

    let rows: [(&str, &str); 11] = [
        ("the all-zero long form", "ami-00000000000000000"),
        ("the all-zero short form", "ami-00000000"),
        ("a leading digit above zero", "ami-1234567890abcdef0"),
        ("one digit short of the long form", "ami-0123456789abcde"),
        ("one digit past the long form", "ami-0123456789abcdef01"),
        ("one digit short of the short form", "ami-0abc123"),
        ("one digit past the short form", "ami-0abc12345"),
        ("a non-hexadecimal digit", "ami-0g23456789abcdef0"),
        ("an upper-case digit", "ami-0123456789ABCDEF0"),
        ("another resource kind's prefix", "i-0a1b2c3d4e5f60001"),
        ("a bare name", "not-an-image"),
    ];

    for (case, image_id) in rows {
        let (status, body) = export(&router, image_id).await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected HTTP 400 for ImageId {image_id:?}, got {status} with {body}"
        );
        assert_eq!(
            error_code(&body),
            INVALID_PARAMETER,
            "case {case:?}: expected {INVALID_PARAMETER} for ImageId {image_id:?}, got {body}"
        );
        let expected = invalid_id_sentence(image_id);
        let message = error_message(&body);
        assert_eq!(
            message, expected,
            "case {case:?}: expected {expected:?}, got {message:?}"
        );
        assert_eq!(
            stored_tasks(&engine),
            0,
            "case {case:?}: a refused export must store no task"
        );
    }
}

/// RULE, the other side: an id this operation CAN read is answered about the AMI — the
/// resource class for one the account can see no image for, whether it is of the long form EC2
/// issues or the retired short form, and a served export for an AMI it holds — so the parameter
/// class above is not the answer to every absent image.
#[tokio::test]
async fn an_image_id_the_parser_reads_is_answered_about_the_image() {
    let (router, engine) = super::ec2_query::emulator();
    let image_id = engine.state::<Ec2State>().lock().insert_image(ImageSpec {
        name: "export-image-id-class".to_string(),
        ..ImageSpec::default()
    });

    // Both forms this service can READ, neither of which names an image of the account: the long
    // form it issues, and the retired short form, which carries no identifier to decode.
    for (case, absent) in [
        (
            "an id of the issued form the account has no image for",
            READABLE_UNKNOWN_IMAGE_ID,
        ),
        ("a short-form id the account has no image for", "ami-0abc1234"),
    ] {
        let (status, body) = export(&router, absent).await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected HTTP 400, got {status} with {body}"
        );
        assert_eq!(
            error_code(&body),
            INVALID_AMI_ID_NOT_FOUND,
            "case {case:?}: expected {INVALID_AMI_ID_NOT_FOUND}, got {body}"
        );
        let message = error_message(&body);
        let expected = format!("The image id '[{absent}]' does not exist");
        assert_eq!(
            message, expected,
            "case {case:?}: expected {expected:?}, got {message:?}"
        );
        assert_eq!(
            stored_tasks(&engine),
            0,
            "case {case:?}: a refused export must store no task"
        );
    }

    // An `ImageId` the request did not supply at all is the parameter it did not send, which is
    // neither of the two classes above.
    let case = "an ImageId the request left empty";
    let (status, body) = export(&router, "").await;
    assert_eq!(
        status, 400,
        "case {case:?}: expected HTTP 400, got {status} with {body}"
    );
    assert_eq!(
        error_code(&body),
        MISSING_PARAMETER,
        "case {case:?}: expected {MISSING_PARAMETER}, got {body}"
    );

    let case = "an AMI the account holds";
    let (status, body) = export(&router, &image_id).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected the export to be served, got {status} with {body}"
    );
    let reported = element(&body, "imageId").unwrap_or_default();
    assert_eq!(
        reported, image_id,
        "case {case:?}: the served export names the AMI it exports, got {body}"
    );
    assert_eq!(
        stored_tasks(&engine),
        1,
        "case {case:?}: a served export records its task"
    );
}
