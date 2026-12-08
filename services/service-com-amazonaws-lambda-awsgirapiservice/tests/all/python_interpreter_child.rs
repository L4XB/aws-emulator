// SPDX-License-Identifier: CC0-1.0

//! The child a `python3.x` handler starts on the execution environment's OWN interpreter.
//!
//! RULE: a `python3.x` runtime's execution environment has a Python interpreter in it — the one
//! the handler is running in, at the path `sys.executable` reports, which is that runtime's own
//! language installation and never a path of the host this emulator runs on — so a child a
//! handler starts on it RUNS the Python program it was handed, read the way an interpreter reads
//! its own command line (`-c` hands the program over, a bare `-` and an empty command line read
//! it from standard input, anything else is the script at that path), and answers the exit status
//! and the two streams that program produced: zero for a program that ran to its end, the status
//! a program that asked to exit named, and one with the traceback on standard error for a program
//! that raised.
//!
//! The rows differ along what the rule generalises over: HOW the interpreter is named (the path
//! it reports for itself, the bare name every release of it answers to, the release-qualified
//! name), HOW the program is handed over (on the command line, as a script of the environment,
//! on standard input), WHAT
//! the program does (writes its standard output, writes its standard error, reads its own
//! arguments, reads its standard input, writes the writable storage, exits with a status of its
//! own, raises, starts a child of its own, starts a chain of them past the depth this host
//! nests them to), and whether the caller took the child's streams itself or left them going to
//! its own.
//!
//! Two rows are the CONFINEMENT: the program runs in the interpreter the handler is running in,
//! so it is held to exactly what the handler is held to — a host file is not there for it, and
//! the hook that spends the run's bounds cannot be switched off from it — and each of those is
//! the child's own failure rather than a reach that succeeded.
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

/// The path a managed `python3.x` runtime's own interpreter is at, for the runtime these
/// functions are created with: the release-named program of that runtime's language
/// installation.
const INTERPRETER: &str = "/var/lang/bin/python3.12";

/// The handler the table drives: one child per row, each started on the environment's own
/// interpreter, reporting what the program it was handed came to.
const SOURCE: &str = r##"
import subprocess
import sys


def _ran(argv, **keywords):
    """What one child came to: its status and the two streams it produced."""
    done = subprocess.run(argv, capture_output=True, text=True, **keywords)
    return {"status": done.returncode, "stdout": done.stdout, "stderr": done.stderr}


def lambda_handler(event, context):
    report = {"executable": sys.executable}
    # The interpreter named by the path it reports for itself, and by the bare name every
    # release of it answers to.
    report["by_path"] = _ran([sys.executable, "-c", "print('by the path')"])
    report["by_name"] = _ran(["python3", "-c", "print('by the name')"])
    report["by_release"] = _ran(["python3.12", "-c", "print('by the release')"])
    # Which stream the program writes.
    report["on_stderr"] = _ran(
        [sys.executable, "-c", "import sys; sys.stderr.write('on stderr\\n')"]
    )
    # The program's own arguments, which are the words after the one that handed it over.
    report["arguments"] = _ran(
        [sys.executable, "-c", "import sys; print(sys.argv)", "first", "second"]
    )
    # An option of the interpreter is a setting of the interpreter and not the program.
    report["option"] = _ran([sys.executable, "-u", "-c", "print('unbuffered')"])
    # What the caller handed the child on standard input is what the program reads.
    report["on_stdin"] = _ran(
        [sys.executable, "-c", "import sys; print(sys.stdin.read().strip().upper())"],
        input="fed in",
    )
    # The program read FROM standard input, which is what a bare `-` asks for.
    report["from_stdin"] = _ran([sys.executable, "-"], input="print('read in')")
    # A SCRIPT of the environment, written by the handler itself.
    with open("/tmp/probe_child.py", "w") as writing:
        writing.write("print('from the script')\n")
    report["script"] = _ran([sys.executable, "/tmp/probe_child.py"])
    # The status a program that asked to exit named, and the one a program that raised exits
    # with — whose traceback is on its standard error.
    report["exited"] = _ran([sys.executable, "-c", "raise SystemExit(3)"])
    raised = _ran([sys.executable, "-c", "raise ValueError('from the child')"])
    report["raised"] = {
        "status": raised["status"],
        "stdout": raised["stdout"],
        "named": "ValueError: from the child" in raised["stderr"],
        "traced": "Traceback" in raised["stderr"],
    }
    # What a child wrote on the writable storage is there for the handler afterwards, and the
    # file the handler wrote before it is still there too.
    subprocess.run([sys.executable, "-c", "open('/tmp/probe_left.txt','w').write('kept')"])
    with open("/tmp/probe_left.txt") as reading:
        report["wrote"] = reading.read()
    with open("/tmp/probe_child.py") as reading:
        report["kept"] = reading.read().strip()
    # A child whose streams the caller left going to its own: its output is the handler's own
    # output, so it reaches the invocation's log.
    report["inherited"] = subprocess.run(
        [sys.executable, "-c", "import sys; print('inherited out'); \
print('inherited err', file=sys.stderr)"]
    ).returncode
    # The program runs IN this interpreter, so it is held to everything the handler is held to:
    # a host file is no more there for it than for the handler, and the hook that spends the
    # run's bounds cannot be switched off from it either. Each is the child's own failure — its
    # status and its traceback — and the handler goes on.
    host = _ran([sys.executable, "-c", "open('/etc/hostname').read()"])
    report["host_file"] = {
        "status": host["status"],
        "refused": "Error" in host["stderr"],
    }
    hook = _ran([sys.executable, "-c", "import sys; sys.settrace(None)"])
    report["trace_hook"] = {
        "status": hook["status"],
        "refused": "Error" in hook["stderr"],
    }
    # A child of the child: the same program search and the same bounds, one level down — and
    # past the depth this host nests them to, no child is started at all, which is the
    # resource a system will not hand out.
    nested_program = (
        "import subprocess, sys\n"
        "done = subprocess.run([sys.executable, '-c', 'print(42)'], capture_output=True,"
        " text=True)\n"
        "print('inner', done.stdout.strip())\n"
    )
    report["nested"] = _ran([sys.executable, "-c", nested_program])
    deep_program = (
        "import subprocess, sys\n"
        "program = open('/tmp/deep.py').read()\n"
        "try:\n"
        "    done = subprocess.run([sys.executable, '-c', program], capture_output=True,"
        " text=True)\n"
        "    print(done.stdout.strip() or 'bottom')\n"
        "except OSError as error:\n"
        "    print('refused', error.errno)\n"
    )
    with open("/tmp/deep.py", "w") as writing:
        writing.write(deep_program)
    deep = _ran([sys.executable, "-c", deep_program])
    report["deep"] = {
        "status": deep["status"],
        "refused": "refused" in deep["stdout"],
        "quiet": deep["stderr"] == "",
    }
    return report
"##;

/// What each row must report: the status and the two streams the program it handed over
/// produced.
fn expected() -> Value {
    json!({
        "executable": INTERPRETER,
        "by_path": ran(0, "by the path\n", ""),
        "by_name": ran(0, "by the name\n", ""),
        "by_release": ran(0, "by the release\n", ""),
        "on_stderr": ran(0, "", "on stderr\n"),
        // The interpreter lays a program's own arguments out with the word that handed the
        // program over in the first position.
        "arguments": ran(0, "['-c', 'first', 'second']\n", ""),
        "option": ran(0, "unbuffered\n", ""),
        "on_stdin": ran(0, "FED IN\n", ""),
        "from_stdin": ran(0, "read in\n", ""),
        "script": ran(0, "from the script\n", ""),
        "exited": ran(3, "", ""),
        "raised": {
            "status": 1,
            "stdout": "",
            "named": true,
            "traced": true,
        },
        "wrote": "kept",
        "kept": "print('from the script')",
        "inherited": 0,
        // The child is held to the handler's own containment and the handler's own bounds, so
        // each of these is the child failing rather than reaching anything.
        "host_file": { "status": 1, "refused": true },
        "trace_hook": { "status": 1, "refused": true },
        "nested": ran(0, "inner 42\n", ""),
        // A chain of children that re-runs itself reaches the depth this host nests them to
        // and is refused there, so the chain ends by itself: the deepest child that was
        // started reports the refusal and every level above it ran to its end.
        "deep": { "status": 0, "refused": true, "quiet": true },
    })
}

/// One child's reported outcome.
fn ran(status: i64, stdout: &str, stderr: &str) -> Value {
    json!({ "status": status, "stdout": stdout, "stderr": stderr })
}

/// The lines the run must have left in the invocation's log: the output of the one child whose
/// streams its caller left going to the handler's own, on both of them.
const LOGGED: &[&str] = &["inherited out", "inherited err"];

/// What the log must NOT carry: the output of a child whose caller took the streams itself.
const WITHHELD: &[&str] = &["by the path", "from the script", "from the child"];

#[tokio::test]
async fn a_child_started_on_this_environments_interpreter_runs_the_python_it_was_handed() {
    let _stream = one_invocation_stream_at_a_time().await;
    let router = emulator();
    let case = "a handler that starts children on its own interpreter";
    let name = "python-interpreter-child";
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
        expected(),
        "case {case:?}: expected every child to run the program it was handed, got {payload} \
         (log {log:?})"
    );
    for line in LOGGED {
        assert!(
            log.contains(line),
            "case {line:?}: expected the invocation's log to carry it, because the child's \
             caller left that stream going to the handler's own, got {log:?}"
        );
    }
    for line in WITHHELD {
        assert!(
            !log.contains(line),
            "case {line:?}: expected the invocation's log NOT to carry it, because the child's \
             caller took that stream itself, got {log:?}"
        );
    }
}
