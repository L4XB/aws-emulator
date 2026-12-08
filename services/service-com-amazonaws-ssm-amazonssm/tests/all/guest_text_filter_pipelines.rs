// SPDX-License-Identifier: CC0-1.0

//! The TEXT UTILITIES a Run Command script pipes through inside a managed node's guest, driven
//! end to end with Systems Manager, Amazon EC2 and IAM on one engine.
//!
//! RULE under test: a script an invocation delivers to a node is performed against the standard
//! text utilities of the node's image, so a pipeline built out of them answers out of the bytes
//! that went in — `rev` ("reverse lines characterwise", util-linux `rev(1)`) among them, which
//! is the utility a program reaches for where the END of each line is what it needs to read
//! first. A script naming only utilities the image carries runs to its end: it writes what the
//! pipeline computed and the invocation reports the zero exit code that means the step
//! succeeded.
//!
//! Every case goes through the front door: `AmazonSSM.SendCommand` and
//! `AmazonSSM.GetCommandInvocation` over `awsJson1_1`, with the instance launched over EC2's
//! `ec2Query` wire and its role, policy and instance profile created over IAM's `awsQuery`
//! wire. The node is never seeded: it is the managed node the launched instance became
//! (`ec2_instance_managed_nodes`).
//!
//! The rows span what the rule generalises over: how many lines the pipeline computes over,
//! which characters they hold, which stage of the pipeline the utility sits at, and whether the
//! script reads a file of the machine's storage or what an earlier stage wrote.

use super::ec2_instance_managed_nodes::{
    launched_long_enough_ago, Emulator, Grant, AL2023_NAME_PATTERN, REGION, SSM_CORE_POLICY_ARN,
};
use super::run_command_in_the_guest::{finish_due, finished, send};

/// Launch an instance that becomes a managed node and answer its id.
async fn node(emulator: &Emulator, case: &str) -> String {
    let image = emulator.image(case, AL2023_NAME_PATTERN).await;
    let profile = emulator
        .profile(case, "text-filter-role", &Grant::Attached(SSM_CORE_POLICY_ARN))
        .await;
    let instance = emulator.launch(case, &image, Some(&profile)).await;
    emulator.launched_ago(&instance, launched_long_enough_ago());
    let reported = emulator.nodes(case, REGION).await;
    assert!(
        reported.contains_key(&instance),
        "case {case:?}: the launched instance must become a managed node first, got {:?}",
        reported.keys().collect::<Vec<_>>()
    );
    instance
}

/// RULE: a pipeline whose stages are the image's own text utilities writes what it computed
/// over the bytes that went in, and the invocation reports the step as having succeeded.
#[tokio::test]
async fn a_pipeline_of_the_guests_text_utilities_writes_what_it_computed() {
    let case = "the pipeline table";
    let emulator = Emulator::new();
    let instance = node(&emulator, case).await;

    // (case, the script, what it writes on standard output)
    let rows: [(&str, &[&str], &str); 8] = [
        (
            "one line read backwards",
            &["echo abcdef | rev"],
            "fedcba\n",
        ),
        (
            "every line of several read backwards on its own",
            &["printf 'abc\\nde\\nf\\n' | rev"],
            "cba\ned\nf\n",
        ),
        (
            // The utility reverses CHARACTERS, so a line outside the ASCII range reads back as
            // those same characters in the opposite order.
            "a line whose characters are outside the ASCII range",
            &["echo 'héllo' | rev"],
            "olléh\n",
        ),
        (
            // Reversing twice is the input again, which is what makes the stage a computation
            // over the bytes rather than a rewrite of them.
            "the same line read backwards twice",
            &["echo abcdef | rev | rev"],
            "abcdef\n",
        ),
        (
            // The utility at the END of a pipeline, over what the stage before it wrote.
            "the field another utility selected, read backwards",
            &["echo 'left:right' | cut -d: -f2 | rev"],
            "thgir\n",
        ),
        (
            // And at the START of one, with the stage after it computing over what it wrote.
            "the bytes of what it wrote, counted by the stage after it",
            &["echo abcd | rev | wc -c"],
            "5\n",
        ),
        (
            // Over a file of the machine's own storage rather than over a pipe.
            "a file of the machine's storage read backwards",
            &["printf 'one\\ntwo\\n' > /tmp/lines", "rev /tmp/lines"],
            "eno\nowt\n",
        ),
        (
            // The utility writes back the line terminator its input gave it, so a stage fed by
            // one that closed its output with no newline writes none either.
            "a value whose stage wrote no closing newline",
            &["printf '%s' abcdef | rev"],
            "fedcba",
        ),
    ];

    for (row, script, expected) in rows {
        let command_id = send(&emulator, row, &instance, script).await;
        finish_due(&emulator, &command_id);
        let answered = finished(&emulator, row, &command_id, &instance).await;
        assert_eq!(
            answered["Status"].as_str(),
            Some("Success"),
            "case {row:?}: a script naming only utilities the image carries runs to its end, \
             got {answered}"
        );
        assert_eq!(
            answered["ResponseCode"].as_i64(),
            Some(0),
            "case {row:?}: expected the zero exit code that means the step succeeded, got \
             {answered}"
        );
        assert_eq!(
            answered["StandardErrorContent"].as_str(),
            Some(""),
            "case {row:?}: expected no diagnostic, got {answered}"
        );
        let written = answered["StandardOutputContent"].as_str().unwrap_or_default();
        assert_eq!(
            written, expected,
            "case {row:?}: expected {expected:?}, got {written:?}"
        );
    }
}
