// SPDX-License-Identifier: CC0-1.0

//! What the INIT of an execution environment does with the program a function names in
//! `AWS_LAMBDA_EXEC_WRAPPER`.

use super::*;

/// The runtime identifier the rows of this module use, and the interpreter path its own
/// language installation keeps that release's interpreter at.
const PYTHON_RUNTIME: &str = "python3.12";

/// See [`PYTHON_RUNTIME`].
const PYTHON_INTERPRETER: &str = "/var/lang/bin/python3.12";

/// A .zip archive holding `entries`, written in memory: how a deployment package and a layer
/// archive reach an invocation.
fn archive(entries: &[(&str, &str)]) -> Vec<u8> {
    let mut buffer = ::std::io::Cursor::new(Vec::new());
    {
        let mut writer = ::zip::ZipWriter::new(&mut buffer);
        let options: ::zip::write::FileOptions<'_, '_, ()> =
            ::zip::write::FileOptions::default();
        for (path, text) in entries {
            writer
                .start_file(*path, options)
                .expect("the entry starts");
            ::std::io::Write::write_all(&mut writer, text.as_bytes())
                .expect("the entry's bytes");
        }
        writer.finish().expect("a finished archive");
    }
    buffer.into_inner()
}

/// The environment of an invocation whose function names `wrapper` as the program its runtime
/// is started through, plus the variables such a function has.
fn environment(wrapper: Option<&str>) -> BTreeMap<String, String> {
    let mut held = BTreeMap::new();
    held.insert("PATH".to_string(), "/usr/local/bin:/usr/bin/:/bin:/opt/bin".to_string());
    held.insert("LAMBDA_TASK_ROOT".to_string(), TASK_ROOT.to_string());
    held.insert("CONFIGURED".to_string(), "from-the-function".to_string());
    if let Some(wrapper) = wrapper {
        held.insert(EXEC_WRAPPER_VARIABLE.to_string(), wrapper.to_string());
    }
    held
}

/// Start the runtime of an invocation whose LAYER ships `entries` and whose environment names
/// `wrapper`.
fn started_with_a_layer(
    wrapper: Option<&str>,
    entries: &[(&str, &str)],
) -> Option<Started> {
    start_the_runtime(
        Engine::Python,
        Some(PYTHON_RUNTIME),
        &environment(wrapper),
        Some(&archive(&[("index.py", "def handler(event, context):\n    return {}\n")])),
        &[Arc::new(archive(entries))],
        "11111111-2222-3333-4444-555555555555",
        &EphemeralFiles::default(),
    )
}

/// RULE: a function that names NO program in that variable has its runtime started by the
/// initialization itself, so nothing about its environment is decided here.
#[test]
fn a_function_naming_no_wrapper_starts_its_runtime_directly() {
    for named in [None, Some(""), Some("   ")] {
        let answered = started_with_a_layer(named, &[("wrapper", "#!/bin/sh\nexec \"$@\"\n")]);
        assert!(
            answered.is_none(),
            "case {named:?}: a function naming no wrapper has its runtime started by the \
             initialization itself, got {answered:?}"
        );
    }
}

/// One row of the table below: the program the wrapper is, the variables the runtime must then
/// hold, and the command it must have been started with.
type StartRow<'a> = (&'a str, &'a str, &'a [(&'a str, &'a str)], Vec<String>);

/// RULE: the variables the wrapper exported before it started the runtime ARE the runtime's
/// environment, and the command it passed on is the command the runtime was started with.
///
/// The rows differ along what the rule generalises over: how many variables the wrapper
/// exports, whether it replaces one the function configured, how it starts the runtime
/// (`exec "$@"`, the command written out in full, an extra operand added, a condition around
/// it, no `exec` at all), where the program is shipped (a layer under the layer root, the
/// deployment package under the task root), and how the variable names it (an absolute path, a
/// path relative to the task root).
#[test]
fn the_runtime_is_started_with_the_environment_and_the_command_the_wrapper_gave_it() {
    // Each row: see [`StartRow`].
    let rows: &[StartRow<'_>] = &[
        (
            "one exported variable, then the runtime",
            "#!/bin/bash\nexport WRAPPED=set-by-wrapper\nexec \"$@\"\n",
            &[("WRAPPED", "set-by-wrapper")],
            vec![
                PYTHON_INTERPRETER.to_string(),
                PYTHON_RUNTIME_ENTRY.to_string(),
            ],
        ),
        (
            "three of them",
            "#!/bin/sh\nexport ONE=1\nexport TWO=2\nexport THREE=3\nexec \"$@\"\n",
            &[("ONE", "1"), ("TWO", "2"), ("THREE", "3")],
            vec![
                PYTHON_INTERPRETER.to_string(),
                PYTHON_RUNTIME_ENTRY.to_string(),
            ],
        ),
        (
            "a variable the function itself configured, replaced",
            "#!/bin/sh\nexport CONFIGURED=set-by-wrapper\nexec \"$@\"\n",
            &[("CONFIGURED", "set-by-wrapper")],
            vec![
                PYTHON_INTERPRETER.to_string(),
                PYTHON_RUNTIME_ENTRY.to_string(),
            ],
        ),
        (
            "a value it computed from the environment it was given",
            "#!/bin/sh\nexport WRAPPED=\"wrapped-$CONFIGURED\"\nexec \"$@\"\n",
            &[("WRAPPED", "wrapped-from-the-function")],
            vec![
                PYTHON_INTERPRETER.to_string(),
                PYTHON_RUNTIME_ENTRY.to_string(),
            ],
        ),
        (
            "the runtime's command written out in full",
            &format!(
                "#!/bin/sh\nexport WRAPPED=set-by-wrapper\nexec {PYTHON_INTERPRETER} \
                 {PYTHON_RUNTIME_ENTRY}\n"
            ),
            &[("WRAPPED", "set-by-wrapper")],
            vec![
                PYTHON_INTERPRETER.to_string(),
                PYTHON_RUNTIME_ENTRY.to_string(),
            ],
        ),
        (
            "an extra operand added to the command",
            "#!/bin/sh\nexport WRAPPED=set-by-wrapper\nexec \"$1\" -X importtime \"$2\"\n",
            &[("WRAPPED", "set-by-wrapper")],
            vec![
                PYTHON_INTERPRETER.to_string(),
                "-X".to_string(),
                "importtime".to_string(),
                PYTHON_RUNTIME_ENTRY.to_string(),
            ],
        ),
        (
            "the runtime started inside a condition the wrapper took",
            "#!/bin/sh\nif [ -n \"$CONFIGURED\" ]; then\nexport WRAPPED=set-by-wrapper\nexec \
             \"$@\"\nfi\n",
            &[("WRAPPED", "set-by-wrapper")],
            vec![
                PYTHON_INTERPRETER.to_string(),
                PYTHON_RUNTIME_ENTRY.to_string(),
            ],
        ),
        (
            "started without exec, which holds the program that started it all the same",
            "#!/bin/sh\nexport WRAPPED=set-by-wrapper\n\"$@\"\nexport AFTER=never\n",
            &[("WRAPPED", "set-by-wrapper")],
            vec![
                PYTHON_INTERPRETER.to_string(),
                PYTHON_RUNTIME_ENTRY.to_string(),
            ],
        ),
    ];

    for (case, program, expected, command) in rows {
        for (where_from, named, entries) in [
            (
                "a layer, named absolutely",
                "/opt/wrapper".to_string(),
                vec![("wrapper", *program)],
            ),
            (
                "a layer under a directory of its own",
                "/opt/agent/instrument".to_string(),
                vec![("agent/instrument", *program)],
            ),
        ] {
            let answered = started_with_a_layer(Some(&named), &entries)
                .unwrap_or_else(|| panic!("case {case} from {where_from}: a wrapper is named"));
            let Started::Runtime(startup) = answered else {
                panic!("case {case} from {where_from}: expected the runtime to be started, got {answered:?}");
            };
            for (name, value) in *expected {
                assert_eq!(
                    startup.environment.get(*name).map(String::as_str),
                    Some(*value),
                    "case {case} from {where_from}: expected the runtime to be started with \
                     {name}={value:?}, got {:?}",
                    startup.environment.get(*name)
                );
            }
            assert_eq!(
                &startup.command, command,
                "case {case} from {where_from}: expected the runtime to be started with \
                 {command:?}, got {:?}",
                startup.command
            );
            // Nothing the wrapper wrote after starting the runtime reached it: a runtime does
            // not return to the program that started it.
            assert_eq!(
                startup.environment.get("AFTER"),
                None,
                "case {case} from {where_from}: nothing written after the runtime started is \
                 performed, got {:?}",
                startup.environment.get("AFTER")
            );
        }
    }
}

/// RULE: the same holds for a wrapper the DEPLOYMENT PACKAGE ships, named relative to the
/// directory the function's own code is at.
#[test]
fn a_wrapper_the_package_ships_is_resolved_against_the_task_root() {
    for named in ["/var/task/wrap.sh", "wrap.sh", "./wrap.sh"] {
        let answered = start_the_runtime(
            Engine::Python,
            Some(PYTHON_RUNTIME),
            &environment(Some(named)),
            Some(&archive(&[
                ("index.py", "def handler(event, context):\n    return {}\n"),
                ("wrap.sh", "#!/bin/sh\nexport WRAPPED=from-the-package\nexec \"$@\"\n"),
            ])),
            &[],
            "11111111-2222-3333-4444-555555555555",
            &EphemeralFiles::default(),
        )
        .unwrap_or_else(|| panic!("case {named:?}: a wrapper is named"));
        let Started::Runtime(startup) = answered else {
            panic!("case {named:?}: expected the runtime to be started, got {answered:?}");
        };
        assert_eq!(
            startup.environment.get("WRAPPED").map(String::as_str),
            Some("from-the-package"),
            "case {named:?}: expected the package's own wrapper to have started the runtime, \
             got {:?}",
            startup.environment.get("WRAPPED")
        );
    }
}

/// RULE: a node runtime's environment starts ITS own runtime through the same hook, with the
/// command that environment's runtime is started by.
#[test]
fn a_node_environment_starts_its_own_runtime_through_the_wrapper() {
    let answered = start_the_runtime(
        Engine::Node,
        Some("nodejs20.x"),
        &environment(Some("/opt/wrapper")),
        Some(&archive(&[("index.mjs", "export const handler = async () => ({});\n")])),
        &[Arc::new(archive(&[(
            "wrapper",
            "#!/bin/bash\nexport WRAPPED=set-by-wrapper\nexec \"$@\"\n",
        )]))],
        "11111111-2222-3333-4444-555555555555",
        &EphemeralFiles::default(),
    )
    .expect("a wrapper is named");
    let Started::Runtime(startup) = answered else {
        panic!("expected the runtime to be started, got {answered:?}");
    };
    assert_eq!(
        startup.environment.get("WRAPPED").map(String::as_str),
        Some("set-by-wrapper"),
        "expected the wrapper's export to be the node runtime's own, got {:?}",
        startup.environment.get("WRAPPED")
    );
    assert_eq!(
        startup.command,
        vec![
            NODE_INTERPRETER.to_string(),
            NODE_RUNTIME_ENTRY.to_string()
        ],
        "expected the node runtime's own command, got {:?}",
        startup.command
    );
}

/// RULE: a value naming a file the deployment does not hold is a program that cannot be
/// executed, so no runtime is started and the invocation fails as the entrypoint that could
/// not be started — naming the path exactly as the variable named it.
///
/// The rows differ along WHY nothing is there: no file at that path at all, a path under a
/// directory the deployment does hold, a path in the package rather than the layer, and a
/// deployment holding no archive this emulator can read.
#[test]
fn a_wrapper_naming_a_file_the_deployment_does_not_hold_starts_no_runtime() {
    let request_id = "11111111-2222-3333-4444-555555555555";
    for named in [
        "/opt/absent",
        "/opt/agent/absent",
        "/var/task/absent.sh",
        "absent.sh",
    ] {
        let answered = started_with_a_layer(Some(named), &[("wrapper", "#!/bin/sh\nexec \"$@\"\n")])
            .unwrap_or_else(|| panic!("case {named:?}: a wrapper is named"));
        let Started::Nothing(failure) = answered else {
            panic!("case {named:?}: expected no runtime to be started, got {answered:?}");
        };
        assert_eq!(
            failure.stop,
            Stop::Entrypoint,
            "case {named:?}: expected the end the platform reports for an entrypoint it could \
             not start, got {:?}",
            failure.stop
        );
        assert_eq!(
            failure.message,
            format!("RequestId: {request_id} Error: fork/exec {named}: no such file or directory"),
            "case {named:?}: expected the platform's own sentence about the program it could \
             not execute, got {:?}",
            failure.message
        );
    }
}

/// RULE: a wrapper that ENDS without starting the runtime leaves the invocation with no runtime
/// to answer it, which the platform reports as a runtime that exited — stating the status that
/// program ended with.
///
/// The rows differ along how it ended: an explicit non-zero exit, a failing command under
/// `set -e`, a successful end that simply never started anything, and a program that started
/// something else instead.
#[test]
fn a_wrapper_that_never_starts_the_runtime_leaves_the_invocation_without_one() {
    let request_id = "11111111-2222-3333-4444-555555555555";
    // (case, the program, the status the platform states it ended with)
    let rows: &[(&str, &str, i64)] = &[
        ("an explicit failing exit", "#!/bin/sh\nexit 7\n", 7),
        (
            "an end with no error status at all",
            "#!/bin/sh\nexport WRAPPED=set-by-wrapper\n",
            0,
        ),
        (
            "a wrapper that started another program of the layer instead",
            "#!/bin/sh\nexec /opt/other\n",
            0,
        ),
    ];
    for (case, program, status) in rows {
        let answered = started_with_a_layer(
            Some("/opt/wrapper"),
            &[("wrapper", *program), ("other", "#!/bin/sh\necho elsewhere\n")],
        )
        .unwrap_or_else(|| panic!("case {case}: a wrapper is named"));
        let Started::Nothing(failure) = answered else {
            panic!("case {case}: expected no runtime to be started, got {answered:?}");
        };
        assert_eq!(
            failure.stop,
            Stop::RuntimeExit { status: *status },
            "case {case}: expected the platform to report a runtime that exited with {status}, \
             got {:?}",
            failure.stop
        );
        assert_eq!(
            failure.message,
            format!(
                "RequestId: {request_id} Error: {}",
                super::super::runtime_exit_reason(*status)
            ),
            "case {case}: expected the platform's own sentence about how the runtime ended, got \
             {:?}",
            failure.message
        );
    }
}

/// RULE: a wrapper written for an interpreter this emulator has no engine for is reported as
/// the capability that is missing — never as a run that happened or an AWS failure it did not
/// cause. The same holds for a file the deployment DOES hold whose bytes are no text at all: it
/// is there, so it is not the file that is not there.
#[test]
fn a_wrapper_this_emulator_cannot_perform_is_reported_as_that() {
    for program in [
        "#!/usr/bin/env python3\nprint('hi')\n",
        "#!/usr/bin/perl\nprint \"hi\";\n",
    ] {
        let answered = started_with_a_layer(Some("/opt/wrapper"), &[("wrapper", program)])
            .unwrap_or_else(|| panic!("case {program:?}: a wrapper is named"));
        let Started::Unperformable(why) = answered else {
            panic!("case {program:?}: expected the missing capability, got {answered:?}");
        };
        assert!(
            why.contains("/opt/wrapper"),
            "case {program:?}: the sentence must name the program, got {why:?}"
        );
    }
    // A layer whose wrapper entry is no text at all — a native program, which is how a layer
    // ships one — is a file the deployment holds, so it is answered as the capability this
    // emulator is missing rather than as a path nothing holds.
    let packed: &[u8] = &[0x7f, b'E', b'L', b'F', 0x02, 0x00, 0xff, 0xfe];
    let mut buffer = ::std::io::Cursor::new(Vec::new());
    {
        let mut writer = ::zip::ZipWriter::new(&mut buffer);
        let options: ::zip::write::FileOptions<'_, '_, ()> = ::zip::write::FileOptions::default();
        writer.start_file("native", options).expect("the entry starts");
        ::std::io::Write::write_all(&mut writer, packed).expect("the entry's bytes");
        writer.finish().expect("a finished archive");
    }
    let answered = start_the_runtime(
        Engine::Python,
        Some(PYTHON_RUNTIME),
        &environment(Some("/opt/native")),
        Some(&archive(&[("index.py", "def handler(event, context):\n    return {}\n")])),
        &[Arc::new(buffer.into_inner())],
        "11111111-2222-3333-4444-555555555555",
        &EphemeralFiles::default(),
    )
    .expect("a wrapper is named");
    let Started::Unperformable(why) = answered else {
        panic!("a native program a layer ships must be the missing capability, got {answered:?}");
    };
    assert!(
        why.contains("/opt/native"),
        "the sentence must name the program, got {why:?}"
    );
}

/// RULE: `/tmp` belongs to the EXECUTION ENVIRONMENT rather than to one program of it, so what
/// the program that starts the runtime writes there is kept for the other programs of that
/// environment — the handler among them — while everything else it could reach is a read-only
/// mount it cannot write to at all.
///
/// The rows differ along what the rule generalises over: where under the writable root the
/// program wrote, how it wrote it (a redirection, an append, a utility), and how many files it
/// left.
#[test]
fn what_the_program_that_starts_the_runtime_leaves_in_tmp_is_the_environments() {
    // (case, the wrapper's program, the files the environment keeps)
    type Row<'a> = (&'a str, &'a str, &'a [(&'a str, &'a str)]);
    let rows: &[Row<'_>] = &[
        (
            "a record of its own arguments",
            "#!/bin/sh\necho \"$@\" > /tmp/wrapper-argv\nexec \"$@\"\n",
            &[("/tmp/wrapper-argv", "")],
        ),
        (
            "one in a directory it made",
            "#!/bin/sh\nmkdir -p /tmp/agent\necho ready > /tmp/agent/state\nexec \"$@\"\n",
            &[("/tmp/agent/state", "ready\n")],
        ),
        (
            "two files, one appended to",
            "#!/bin/sh\necho one > /tmp/first\necho two >> /tmp/second\necho three >> \
             /tmp/second\nexec \"$@\"\n",
            &[("/tmp/first", "one\n"), ("/tmp/second", "two\nthree\n")],
        ),
        (
            "nothing at all",
            "#!/bin/sh\nexec \"$@\"\n",
            &[],
        ),
    ];
    for (case, program, kept) in rows {
        let storage = EphemeralFiles::default();
        let answered = start_the_runtime(
            Engine::Python,
            Some(PYTHON_RUNTIME),
            &environment(Some("/opt/wrapper")),
            Some(&archive(&[(
                "index.py",
                "def handler(event, context):\n    return {}\n",
            )])),
            &[Arc::new(archive(&[("wrapper", program)]))],
            "11111111-2222-3333-4444-555555555555",
            &storage,
        )
        .unwrap_or_else(|| panic!("case {case:?}: a wrapper is named"));
        assert!(
            matches!(answered, Started::Runtime(_)),
            "case {case:?}: expected the wrapper to have started the runtime, got {answered:?}"
        );
        let held = storage.entries();
        for (path, contents) in *kept {
            let written = held.get(*path);
            assert!(
                written.is_some(),
                "case {case:?}: expected the environment to keep {path}, got {held:?}"
            );
            if !contents.is_empty() {
                assert_eq!(
                    written.map(String::as_str),
                    Some(*contents),
                    "case {case:?}: expected {path} to hold {contents:?}, got {written:?}"
                );
            }
        }
        assert_eq!(
            held.len(),
            kept.len(),
            "case {case:?}: expected exactly the files the program left, got {held:?}"
        );
    }
}

/// RULE: and a program of that environment STARTS OUT reading what the programs before it left
/// there, because the directory is the environment's own.
#[test]
fn a_program_of_the_environment_reads_what_the_programs_before_it_left() {
    let storage = EphemeralFiles::default();
    let mut seeded = ShellVolume::new(wrapper_volume_limits());
    seeded.make_directories(EPHEMERAL_ROOT);
    assert!(
        seeded.write("/tmp/left-earlier", "by an extension", false),
        "the earlier program's own write did not happen"
    );
    storage.left_behind(Some(&seeded));
    let answered = start_the_runtime(
        Engine::Python,
        Some(PYTHON_RUNTIME),
        &environment(Some("/opt/wrapper")),
        Some(&archive(&[(
            "index.py",
            "def handler(event, context):\n    return {}\n",
        )])),
        &[Arc::new(archive(&[(
            "wrapper",
            "#!/bin/sh\nexport CARRIED=\"$(cat /tmp/left-earlier)\"\nexec \"$@\"\n",
        )]))],
        "11111111-2222-3333-4444-555555555555",
        &storage,
    )
    .expect("a wrapper is named");
    let Started::Runtime(startup) = answered else {
        panic!("expected the runtime to be started, got {answered:?}");
    };
    assert_eq!(
        startup.environment.get("CARRIED").map(String::as_str),
        Some("by an extension"),
        "case \"a file an earlier program of the environment left\": expected the wrapper to \
         have read it, got {:?}",
        startup.environment.get("CARRIED")
    );
}
