// SPDX-License-Identifier: CC0-1.0

//! What `DeleteFpgaImage` answers for each KIND of value its `FpgaImageId` member can carry,
//! driven over the wire the service actually speaks (`ec2Query`, through the crate's shared
//! [`super::ec2_query`] harness).
//!
//! The rule under test, in one sentence: the delete settles the refusal CLASS from the id's
//! own form before it resolves anything — a value it cannot decode as an AFI identifier is
//! refused 400 `InvalidFpgaImageID.Malformed` with `Image ID '<id>' is invalid.`, a value it
//! CAN decode reaches the lookup and one the account holds no AFI under is refused 400
//! `InvalidFpgaImageID.NotFound` with `Image ID '<id>' not found.`, and one naming a stored
//! AFI deletes it — while the `DryRun` permission probe, a question about the CALLER rather
//! than about the value the request carries, is answered ahead of all three.
//!
//! The two refusal classes carry opposite instructions to a client (a malformed id is a caller
//! bug, a missing one is what makes a delete idempotent), so the suite drives the CROSS
//! PRODUCT the handler's ordering generalises over: every row of the form table, each both as
//! an ordinary call and as a dry run. The rows differ along what the rule generalises over —
//! which published id FORM the value is written in, the hand-written long-form identifier no
//! mint ever counted to, the all-zero placeholder in either form, a suffix of the wrong length
//! or alphabet, another resource kind's prefix, and no prefix at all — so no row is the
//! specification. The expected codes and sentences are written out here, independently of the
//! crate's own id readers, so the suite pins the answers rather than the code that composes
//! them.

use service_com_amazonaws_ec2_amazonec2::state::ComAmazonawsEc2Amazonec2State as Ec2State;
use smithy_server_runtime::MultiServiceRouter;

use super::ec2_query::{emulator, error_code, error_message};
use super::fpga_image_tasks_and_volume_io::seed_fpga_image;
use super::wire::{param, Param};

/// The Region every call here is signed for. An AFI carries no Region member of its own, so
/// nothing in the rule depends on which Region that is.
const REGION: &str = "us-west-2";

/// The status EC2 carries a refusal about the request on.
const REFUSAL_STATUS: u16 = 400;

/// EC2's answer to an authorized dry run: the status, the code and the whole sentence, which
/// names nothing of the request.
const DRY_RUN_STATUS: u16 = 412;
const DRY_RUN_CODE: &str = "DryRunOperation";
const DRY_RUN_MESSAGE: &str = "Request would have succeeded, but DryRun flag is set.";

/// The two codes the delete settles between, written out as the recorded refusals give them.
const MALFORMED: &str = "InvalidFpgaImageID.Malformed";
const NOT_FOUND: &str = "InvalidFpgaImageID.NotFound";

/// How the delete answers one value: the class its form puts it in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Class {
    /// A value the delete cannot decode as an AFI identifier, refused on its FORM alone
    /// before any lookup.
    Malformed,
    /// A value the delete CAN decode that the account holds no AFI under, refused by the
    /// lookup it reached.
    NotFound,
}

impl Class {
    /// The error code this class carries.
    fn code(self) -> &'static str {
        match self {
            Self::Malformed => MALFORMED,
            Self::NotFound => NOT_FOUND,
        }
    }

    /// The whole sentence this class carries for `fpga_image_id`, whose only variable part is
    /// the id the REQUEST sent.
    fn message(self, fpga_image_id: &str) -> String {
        match self {
            Self::Malformed => format!("Image ID '{fpga_image_id}' is invalid."),
            Self::NotFound => format!("Image ID '{fpga_image_id}' not found."),
        }
    }
}

/// `(case, the value, the class its form puts it in)` — every row a distinct kind of value the
/// member can carry, and none of them an id this account holds an AFI under.
fn form_rows() -> Vec<(&'static str, &'static str, Class)> {
    vec![
        // The SHORT form: its eight hexadecimal digits ARE the identifier, so there is nothing
        // to decode and the value reaches the lookup — every suffix but the all-zero
        // placeholder, which no mint counting from one can produce and which the rows below
        // carry in both forms.
        ("the short form", "afi-12345678", Class::NotFound),
        (
            "the short form with a leading zero",
            "afi-0abcdef1",
            Class::NotFound,
        ),
        (
            "the short form at the top of its alphabet",
            "afi-ffffffff",
            Class::NotFound,
        ),
        // The LONG form is an obfuscated identifier the delete decodes ahead of the lookup, so
        // a hand-written one — astronomically above every value this service's mint has
        // counted to — is a value it cannot read at all.
        (
            "a hand-written long-form identifier no mint counted to",
            "afi-0123456789abcdef0",
            Class::Malformed,
        ),
        (
            "a long-form identifier whose leading digit is above zero",
            "afi-1234567890abcdef0",
            Class::Malformed,
        ),
        // The all-zero placeholder every client reaches for, in both published forms: the mint
        // counts from one, so no AFI can ever hold it.
        (
            "the null id in the long form",
            "afi-00000000000000000",
            Class::Malformed,
        ),
        (
            "the null id in the short form",
            "afi-00000000",
            Class::Malformed,
        ),
        // Outside either published form: the two lengths that bracket them, the alphabet, the
        // case, another kind's prefix, a prefix extending this kind's, the prefix alone and no
        // prefix at all.
        (
            "a suffix one digit short of the long form",
            "afi-0123456789abcdef",
            Class::Malformed,
        ),
        (
            "a suffix one digit past the short form",
            "afi-012345678",
            Class::Malformed,
        ),
        (
            "a suffix outside the hexadecimal alphabet",
            "afi-0123456g",
            Class::Malformed,
        ),
        (
            "an upper-case long-form suffix",
            "afi-0123456789ABCDEF0",
            Class::Malformed,
        ),
        (
            "another resource kind's prefix",
            "ami-0123456789abcdef0",
            Class::Malformed,
        ),
        (
            "a prefix extending this kind's",
            "afix-01234567",
            Class::Malformed,
        ),
        ("the prefix alone", "afi-", Class::Malformed),
        (
            "no prefix at all",
            "0123456789abcdef0",
            Class::Malformed,
        ),
    ]
}

/// The parameters of one delete naming `fpga_image_id`, with the flag left off or set.
fn delete_params(fpga_image_id: &str, dry_run: bool) -> Vec<Param> {
    let mut params = vec![param("FpgaImageId", fpga_image_id)];
    if dry_run {
        params.push(param("DryRun", "true"));
    }
    params
}

/// One `DeleteFpgaImage` call signed for the Region the suite works in.
async fn delete(
    router: &MultiServiceRouter,
    fpga_image_id: &str,
    dry_run: bool,
) -> (u16, String) {
    let params = delete_params(fpga_image_id, dry_run);
    super::ec2_query::call(router, REGION, "DeleteFpgaImage", &params).await
}

/// The ids of the AFIs the account holds right now, in the order the store keeps them.
fn stored_afi_ids(engine: &engine::InMemoryEngine) -> Vec<String> {
    let store = engine.state::<Ec2State>();
    let guard = store.lock();
    guard.fpga_images.keys().cloned().collect()
}

/// RULE, first half: the CLASS of a delete's refusal follows the form of the id it was given —
/// a value the delete cannot decode is `InvalidFpgaImageID.Malformed` before any lookup, and
/// one it can decode that names no AFI is `InvalidFpgaImageID.NotFound` — and either refusal
/// takes nothing out of the store.
#[tokio::test]
async fn the_refusal_class_follows_the_form_of_the_afi_id() {
    let (router, engine) = emulator();

    // A stored AFI, so every row below draws its answer from the id it names rather than from
    // an empty store, and so a refusal has something it could have removed.
    let (stored_id, _) = seed_fpga_image(&engine, "refusal-class-by-form");
    let before = stored_afi_ids(&engine);

    for (case, fpga_image_id, class) in form_rows() {
        assert_ne!(
            fpga_image_id, stored_id,
            "case {case:?}: the row must name an id the account holds no AFI under, got the \
             stored {stored_id:?}"
        );
        let (status, body) = delete(&router, fpga_image_id, false).await;
        assert_eq!(
            status, REFUSAL_STATUS,
            "case {case:?}: expected HTTP {REFUSAL_STATUS}, got {status} with body {body}"
        );
        let expected_code = class.code();
        let answered_code = error_code(&body);
        assert_eq!(
            answered_code, expected_code,
            "case {case:?}: expected the code {expected_code:?}, got {answered_code:?} in \
             {body}"
        );
        let expected_message = class.message(fpga_image_id);
        let message = error_message(&body);
        assert_eq!(
            message, expected_message,
            "case {case:?}: expected the message {expected_message:?}, got {message:?}"
        );
    }

    let after = stored_afi_ids(&engine);
    assert_eq!(
        after, before,
        "a refused delete removes nothing: expected the account to hold {before:?}, got \
         {after:?}"
    );
}

/// RULE, second half: the `DryRun` probe is answered AHEAD of both classes — the same verdict
/// for every row of the form table, whichever class an ordinary call would have put it in —
/// and it deletes nothing.
#[tokio::test]
async fn the_dry_run_probe_precedes_both_refusal_classes() {
    let (router, engine) = emulator();
    let (stored_id, _) = seed_fpga_image(&engine, "probe-precedes-the-classes");
    let before = stored_afi_ids(&engine);

    // Every row of the form table, plus the id of an AFI the account DOES hold: the probe is a
    // question about the caller, so none of those three outcomes changes its answer.
    let mut probes: Vec<(&str, String)> = form_rows()
        .into_iter()
        .map(|(case, value, _)| (case, value.to_string()))
        .collect();
    probes.push(("the id of a stored AFI", stored_id.clone()));

    for (case, fpga_image_id) in &probes {
        let (status, body) = delete(&router, fpga_image_id, true).await;
        assert_eq!(
            status, DRY_RUN_STATUS,
            "case {case:?}: expected HTTP {DRY_RUN_STATUS}, got {status} with body {body}"
        );
        let answered_code = error_code(&body);
        assert_eq!(
            answered_code, DRY_RUN_CODE,
            "case {case:?}: expected the code {DRY_RUN_CODE:?}, got {answered_code:?} in \
             {body}"
        );
        let message = error_message(&body);
        assert_eq!(
            message, DRY_RUN_MESSAGE,
            "case {case:?}: expected the message {DRY_RUN_MESSAGE:?}, got {message:?}"
        );
    }

    let after = stored_afi_ids(&engine);
    assert_eq!(
        after, before,
        "a dry run performs nothing: expected the account to hold {before:?}, got {after:?}"
    );
}

/// RULE, the half that keeps the not-found class reachable: an identifier this service ISSUED
/// is one the delete decodes, so it removes the AFI it names and the SAME id then draws the
/// not-found refusal rather than the malformed one.
#[tokio::test]
async fn an_issued_identifier_deletes_its_afi_and_is_then_not_found() {
    let (router, engine) = emulator();
    let (fpga_image_id, _) = seed_fpga_image(&engine, "issued-identifier-deletes");

    let (status, body) = delete(&router, &fpga_image_id, false).await;
    assert_eq!(
        status, 200,
        "case {fpga_image_id:?}: expected HTTP 200 from the delete of a stored AFI, got \
         {status} with body {body}"
    );
    let remaining = stored_afi_ids(&engine);
    assert!(
        !remaining.contains(&fpga_image_id),
        "case {fpga_image_id:?}: the delete takes the AFI out of the store, got {remaining:?}"
    );

    // The id did not change form, so a second delete is answered by the LOOKUP it reaches,
    // which is what tells a client the AFI is gone rather than that the id was never one.
    let (status, body) = delete(&router, &fpga_image_id, false).await;
    assert_eq!(
        status, REFUSAL_STATUS,
        "case {fpga_image_id:?}: expected HTTP {REFUSAL_STATUS} from the second delete, got \
         {status} with body {body}"
    );
    let answered_code = error_code(&body);
    assert_eq!(
        answered_code, NOT_FOUND,
        "case {fpga_image_id:?}: expected the code {NOT_FOUND:?} from the second delete, got \
         {answered_code:?} in {body}"
    );
    let expected_message = Class::NotFound.message(&fpga_image_id);
    let message = error_message(&body);
    assert_eq!(
        message, expected_message,
        "case {fpga_image_id:?}: expected the message {expected_message:?}, got {message:?}"
    );
}
