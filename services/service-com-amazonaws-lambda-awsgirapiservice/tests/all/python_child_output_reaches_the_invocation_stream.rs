// SPDX-License-Identifier: CC0-1.0

//! What a CHILD PROCESS a `python3.x` handler starts, and what the handler itself writes as
//! BYTES, leave in the invocation's log.
//!
//! RULE: a child process a handler starts is started with the streams its caller left it
//! pointing at — a pipe is read back off the child, a stream folded into the other travels
//! with it, a stream thrown away is thrown away, a stream of the caller's own is written, and
//! a stream the caller named nothing for is the one the PARENT holds, because a child inherits
//! its parent's standard output and standard error. On a managed runtime the parent's two
//! streams are the invocation's own log, so everything such a child writes reaches that log
//! exactly as the handler's own `print` does — and that holds for every way a handler starts
//! such a child, the child-process module's entry points and the shell helper of the
//! operating-system module alike, and for every way the handler writes to those streams
//! itself, through the text stream or through its binary layer.
//!
//! The rows differ along what the rule generalises over: WHICH entry point starts the child
//! (the one-shot run, the explicit child object, the shell helper, the process pipe), what the
//! caller named for each stream (nothing, a pipe, the other stream, the void, a stream of its
//! own, the stream's own descriptor), WHICH stream the program writes, and how the handler
//! writes itself (text, bytes, a record through the logging facility).
//!
//! Every test here RUNS handlers, so each takes the target's one invocation stream
//! ([`crate::invoke_request_id::one_invocation_stream_at_a_time`]).

use serde_json::{json, Value};

use crate::invocation_log_delivery::{
    create_function, emulator, invoke, Created, PYTHON_RUNTIME,
};
use crate::invoke_request_id::one_invocation_stream_at_a_time;

/// A well-formed execution role ARN. Nothing is known about the role here, so no log write is
/// withheld.
const ROLE: &str = "arn:aws:iam::000000000000:role/service-role/lambda-exec";

/// The handler every row below drives: it writes on both of its own streams, through the
/// binary layer of one of them, starts one child per entry point and emits one record through
/// the logging facility — and reports what each call answered, so a row that fails says which
/// call came to something other than the program running.
///
/// `echo` is a utility of the sandbox and `exit <status>` a command of its shell, so each
/// child names only what that environment provides
/// (`state::execution::guest_child_process`).
const SOURCE: &str = r##"
import logging
import os
import subprocess
import sys

LOGGER = logging.getLogger()
LOGGER.setLevel(logging.INFO)


def lambda_handler(event, context):
    report = {}
    # The handler's own two streams, as text and as bytes.
    print("probe-own-stdout")
    sys.stderr.write("probe-own-stderr\n")
    sys.stdout.buffer.write(b"probe-own-bytes\n")
    # A child whose streams the caller named nothing for: it inherits the handler's.
    report["inherited"] = subprocess.run(["echo", "probe-child-inherited"]).returncode
    # One that writes on the stream a program reports diagnostics on, through the shell.
    report["inherited_stderr"] = subprocess.run(
        "echo probe-child-stderr 1>&2", shell=True
    ).returncode
    # One whose output the caller asked to be handed back instead, which reaches no log.
    report["piped"] = subprocess.run(
        ["echo", "probe-child-piped"], capture_output=True, text=True
    ).stdout
    # One whose output the caller threw away, which reaches no log either.
    report["void"] = subprocess.run(
        ["echo", "probe-child-void"], stdout=subprocess.DEVNULL
    ).returncode
    # One handed a stream of the caller's own, and one handed that stream's own number.
    report["to_stream"] = subprocess.Popen(
        ["echo", "probe-child-to-stream"], stdout=sys.stdout
    ).wait()
    report["to_descriptor"] = subprocess.Popen(
        ["echo", "probe-child-to-descriptor"], stdout=1
    ).wait()
    # The shell helper of the operating-system module: the status it answers is a wait
    # status, which the module's own helper reads back.
    report["shell_helper"] = os.system("echo probe-child-shell-helper")
    report["shell_helper_status"] = os.waitstatus_to_exitcode(os.system("exit 3"))
    # The process pipe, whose output its caller reads off the child itself.
    with os.popen("echo probe-child-popen") as reading:
        report["popen"] = reading.read()
    # A record through the logging facility.
    LOGGER.info("probe-own-record")
    return report
"##;

/// What the handler must report for each call it made: every child ran, the two it was asked
/// to hand back came back, and the wait status of a program that exited with one reads back as
/// that status.
fn expected_report() -> Value {
    json!({
        "inherited": 0,
        "inherited_stderr": 0,
        "piped": "probe-child-piped\n",
        "void": 0,
        "to_stream": 0,
        "to_descriptor": 0,
        "shell_helper": 0,
        "shell_helper_status": 3,
        "popen": "probe-child-popen\n",
    })
}

/// Every line the run must have left in the invocation's log: the handler's own writes, and
/// the output of every child whose streams went to the handler's.
const LOGGED: &[&str] = &[
    "probe-own-stdout",
    "probe-own-stderr",
    "probe-own-bytes",
    "probe-child-inherited",
    "probe-child-stderr",
    "probe-child-to-stream",
    "probe-child-to-descriptor",
    "probe-child-shell-helper",
    "probe-own-record",
];

/// What the log must NOT carry: the output of a child whose caller asked for it itself, and of
/// one whose caller threw it away. A stream the caller redirected does not reach the parent's.
const WITHHELD: &[&str] = &[
    "probe-child-piped",
    "probe-child-void",
    "probe-child-popen",
];

#[tokio::test]
async fn a_childs_output_and_the_handlers_own_bytes_reach_the_invocations_log() {
    let _stream = one_invocation_stream_at_a_time().await;
    let router = emulator();
    let case = "a handler that writes on both streams and starts children";
    let name = "python-child-output-stream";
    create_function(
        &router,
        &Created {
            case,
            name,
            source: SOURCE,
            runtime: PYTHON_RUNTIME,
            role: ROLE,
            log_group: None,
        },
    )
    .await;

    let (log, payload) = invoke(&router, case, name).await;
    assert_eq!(
        payload,
        expected_report(),
        "case {case:?}: expected every child to run and report what it came to, got {payload} \
         (log {log:?})"
    );
    for line in LOGGED {
        assert!(
            log.contains(line),
            "case {line:?}: expected the invocation's log to carry it, got {log:?}"
        );
    }
    for line in WITHHELD {
        assert!(
            !log.contains(line),
            "case {line:?}: expected the invocation's log NOT to carry it, because its caller \
             redirected that stream, got {log:?}"
        );
    }
    // The child's line sits where the run wrote it: after the handler's own writes that
    // preceded it and before the record it emitted last, so the output of a child is part of
    // the one ordered stream rather than appended to it.
    let at = |needle: &str| {
        log.find(needle)
            .unwrap_or_else(|| panic!("case {needle:?}: expected the log to carry it, got {log:?}"))
    };
    assert!(
        at("probe-own-bytes") < at("probe-child-inherited")
            && at("probe-child-inherited") < at("probe-own-record"),
        "case {case:?}: expected the child's line between the writes the run made before and \
         after it, got {log:?}"
    );
}
