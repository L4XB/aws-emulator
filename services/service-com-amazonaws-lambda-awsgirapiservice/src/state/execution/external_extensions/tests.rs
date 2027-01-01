// SPDX-License-Identifier: CC0-1.0

//! What this module decides on its own: WHICH entries of a layer are external extensions, which
//! engine of the environment performs each of those programs, what the event pump of one
//! environment owes each extension, and what one program really does when it is performed.

use super::*;

/// The facts of the execution environment the extensions below run in.
fn facts() -> crate::state::execution::runtime_api::FunctionFacts {
    crate::state::execution::runtime_api::FunctionFacts {
        function_name: "probe".to_string(),
        function_version: "$LATEST".to_string(),
        handler: "lambda_function.lambda_handler".to_string(),
        account_id: "000000000000".to_string(),
        region: "us-east-1".to_string(),
        architecture: "x86_64".to_string(),
        restored_from_a_snapshot: false,
        layers: vec!["arn:aws:lambda:us-east-1:000000000000:layer:probe:1".to_string()],
        variables: BTreeMap::new(),
    }
}

/// The environment such an environment publishes to its extensions, of which the one an
/// extension needs is the address of the runtime API.
fn environment() -> BTreeMap<String, String> {
    BTreeMap::from([(
        "AWS_LAMBDA_RUNTIME_API".to_string(),
        super::super::runtime_api::RUNTIME_API_ADDRESS.to_string(),
    )])
}

/// What a program of this environment is performed with, for a program whose engine is the
/// environment's own shell: the files it runs over are the program itself, at the path the
/// environment holds it.
fn context(program: &Program) -> Context {
    context_with_storage(program, Arc::new(super::super::environment_ephemeral::EphemeralFiles::default()))
}

/// [`context`], against the `/tmp` of an execution environment the caller reads back.
fn context_with_storage(
    program: &Program,
    ephemeral: Arc<super::super::environment_ephemeral::EphemeralFiles>,
) -> Context {
    Context {
        environment: environment(),
        files: BTreeMap::from([(
            format!("{EXTENSIONS_ROOT}/{}", program.name),
            program.source.clone(),
        )]),
        modules: Vec::new(),
        architecture: "x86_64".to_string(),
        request_id: "8476a536-e9f4-11e8-9739-2dfe598c3fcd".to_string(),
        invoked_function_arn: "arn:aws:lambda:us-east-1:000000000000:function:probe".to_string(),
        budget: Budget {
            wall_clock: Duration::from_secs(5),
            steps: 2_000_000,
            memory_bytes: 128 * 1024 * 1024,
            ephemeral_bytes: 512 * 1024 * 1024,
            log_bytes: 4 * 1024,
            response_bytes: 6 * 1024 * 1024,
            recursion_limit: 1_000,
        },
        aws: None,
        ephemeral,
    }
}

/// The extension the AWS documentation itself writes, verbatim but for the lines that name the
/// example's own paths: the program every published external extension is a copy of, which is
/// therefore what an extension this emulator is handed really looks like.
const DOCUMENTED_EXTENSION: &str = r#"#!/bin/bash
set -euo pipefail

OWN_FILENAME="$(basename $0)"
LAMBDA_EXTENSION_NAME="$OWN_FILENAME"
TMPFILE=/tmp/$OWN_FILENAME

# Graceful Shutdown
_term() {
  echo "[${LAMBDA_EXTENSION_NAME}] Received SIGTERM, exiting"
  exit 0
}
trap _term SIGTERM

# Initialization - register extension
HEADERS="$(mktemp)"
echo "[${LAMBDA_EXTENSION_NAME}] Registering at http://${AWS_LAMBDA_RUNTIME_API}/2020-01-01/extension/register"
curl -sS -LD "$HEADERS" -XPOST "http://${AWS_LAMBDA_RUNTIME_API}/2020-01-01/extension/register" --header "Lambda-Extension-Name: ${LAMBDA_EXTENSION_NAME}" -d "{ \"events\": [\"INVOKE\", \"SHUTDOWN\"]}" > $TMPFILE
EXTENSION_ID=$(grep -Fi Lambda-Extension-Identifier "$HEADERS" | tr -d '[:space:]' | cut -d: -f2)
echo "[${LAMBDA_EXTENSION_NAME}] Registration response: $(cat $TMPFILE) with EXTENSION_ID $EXTENSION_ID"

# Event processing
while true
do
  echo "[${LAMBDA_EXTENSION_NAME}] Waiting for event. Get /next event from http://${AWS_LAMBDA_RUNTIME_API}/2020-01-01/extension/event/next"

  EVENT_DATA=$(curl -sS -L -XGET -H "Lambda-Extension-Identifier: ${EXTENSION_ID}" "http://${AWS_LAMBDA_RUNTIME_API}/2020-01-01/extension/event/next")
  echo "[${LAMBDA_EXTENSION_NAME}] Received event: ${EVENT_DATA}"
  sleep 0.2

  if [[ $EVENT_DATA == *"SHUTDOWN"* ]]; then
    echo "[${LAMBDA_EXTENSION_NAME}] Received SHUTDOWN event. Exiting." 1>&2;
    exit 0
  fi
done
"#;

/// RULE: an external extension is an entry directly under a layer's own `extensions/`
/// directory. Nothing else is one: an entry elsewhere in the layer, the directory itself and an
/// entry deeper under it are files of the mount rather than programs the environment starts.
///
/// The rows differ along what the rule generalises over: where in the archive the entry is, how
/// deep, how the archive wrote the path, and whether the name is empty.
#[test]
fn an_extension_is_an_entry_directly_under_the_layers_extensions_directory() {
    // (case, the path the layer holds the entry at, the extension it names)
    let rows: &[(&str, &str, Option<&str>)] = &[
        ("an extension of the layer", "extensions/telemetry", Some("telemetry")),
        ("one whose name carries a suffix", "extensions/agent.sh", Some("agent.sh")),
        (
            "one in an archive written from a directory walk",
            "./extensions/agent",
            Some("agent"),
        ),
        ("the directory itself", "extensions/", None),
        ("one deeper in that directory", "extensions/nested/agent", None),
        ("a library the layer ships", "python/lib/agent.py", None),
        ("a program under another directory", "bin/agent", None),
        ("an entry at the layer's root", "agent", None),
    ];
    for (case, path, expected) in rows {
        let named = extension_name(path);
        assert_eq!(
            named.as_deref(),
            *expected,
            "case {case:?}: expected {expected:?}, got {named:?}"
        );
    }
}

/// RULE: WHICH engine performs an extension program is read off the program's own interpreter
/// line against the interpreters THIS execution environment has — the environment's shell for a
/// program that names it or names none, and the environment's own Python interpreter for one
/// that names a name that installation carries it under — and a program written for an
/// interpreter this environment does not have is one nothing starts.
///
/// The rows differ along what the rule generalises over: which interpreter the line names,
/// whether it is written with the interpreter's own path or through the environment's resolver,
/// which release of it is named against the release the function's runtime is, and a program
/// with no such line.
#[test]
fn the_engine_that_performs_a_program_is_read_off_its_interpreter_line() {
    // The interpreter names an environment of a `python3.12` runtime carries, read the way the
    // environment itself reads them ([`python_interpreters`]).
    let interpreters = python_interpreters(Some("python3.12"));
    // (case, the program's text, the engine that performs it)
    let rows: &[(&str, &str, Option<Engine>)] = &[
        (
            "a program of the environment's shell",
            "#!/bin/sh\necho ready\n",
            Some(Engine::Shell),
        ),
        (
            "one naming the shell by another name",
            "#!/bin/bash\necho ready\n",
            Some(Engine::Shell),
        ),
        (
            "one naming it through the environment's resolver",
            "#!/usr/bin/env bash\necho ready\n",
            Some(Engine::Shell),
        ),
        ("one with no interpreter line", "echo ready\n", Some(Engine::Shell)),
        (
            "a program of the environment's own interpreter",
            "#!/usr/bin/python3\nprint(1)\n",
            Some(Engine::Python),
        ),
        (
            "the same through the environment's resolver",
            "#!/usr/bin/env python3\nprint(1)\n",
            Some(Engine::Python),
        ),
        (
            "one naming the release of it this environment is",
            "#!/var/lang/bin/python3.12\nprint(1)\n",
            Some(Engine::Python),
        ),
        (
            "one naming a release this environment does not have",
            "#!/usr/bin/python3.9\nprint(1)\n",
            None,
        ),
        (
            "one naming the interpreter of an earlier language",
            "#!/usr/bin/python\nprint 1\n",
            None,
        ),
        (
            "one written for an interpreter this environment has none of",
            "#!/usr/bin/ruby\nputs 1\n",
            None,
        ),
        ("one written for a compiled language's runtime", "#!/usr/bin/node\n", None),
    ];
    for (case, source, expected) in rows {
        let engine = engine_for(source, &interpreters);
        assert_eq!(
            engine, *expected,
            "case {case:?}: expected {expected:?}, got {engine:?}"
        );
    }

    // An environment that is no managed Python runtime's has no such interpreter at all, so a
    // program written for one is a program nothing starts there.
    let node = python_interpreters(Some("nodejs22.x"));
    let engine = engine_for("#!/usr/bin/env python3\nprint(1)\n", &node);
    assert_eq!(
        engine, None,
        "case \"an interpreted program in an environment with no such interpreter\": expected \
         nothing started, got {engine:?}"
    );
}

/// RULE: the event pump of an execution environment owes every registered extension each event
/// the environment published and has not handed it yet, whenever it registered; polling for the
/// event after one is what says the extension has FINISHED the one before it; and a poll made
/// after the environment has gone is answered by no event at all.
#[test]
fn the_pump_owes_each_extension_every_event_it_has_not_taken() {
    let names = vec!["first".to_string(), "second".to_string()];
    let pump = Pump::holding(&names);
    assert!(
        !pump.any_program_registered() && !pump.every_program_registered(),
        "case \"an environment whose extensions have not registered\": expected the \
         initialization still waiting"
    );
    pump.registered("first", "first-identifier");
    pump.registered("second", "second-identifier");
    assert!(
        pump.every_program_registered() && pump.any_program_registered(),
        "case \"both extensions registered\": expected the initialization over"
    );

    // The invocation's event is published to the environment, so each extension is owed it.
    pump.publish(&json!({ "eventType": INVOKE_EVENT }));
    assert!(
        !pump.every_program_idle(),
        "case \"an event nothing has taken\": expected the extensions not finished"
    );
    let taken = pump
        .taken_event("first-identifier")
        .expect("the first extension is owed the event the environment published");
    assert!(
        taken.contains(INVOKE_EVENT),
        "case \"the event one extension took\": expected the published event, got {taken}"
    );
    assert!(
        pump.taken_event("first-identifier").is_none(),
        "case \"a second take of the same event\": expected nothing owed"
    );
    assert!(
        pump.taken_event("not-an-identifier").is_none(),
        "case \"an identifier this environment registered nothing for\": expected nothing owed"
    );
    assert!(
        !pump.every_program_idle(),
        "case \"one extension still to take it\": expected the extensions not finished"
    );
    pump.taken_event("second-identifier")
        .expect("the second extension is owed the same event");
    assert!(
        !pump.every_program_idle(),
        "case \"both took it and neither polled again\": expected the extensions not finished"
    );

    // Polling for the next event is what says each has finished the one before it.
    pump.awaiting("first-identifier");
    pump.awaiting("second-identifier");
    assert!(
        pump.every_program_idle(),
        "case \"both polled again\": expected the extensions finished"
    );

    // An extension that registers AFTER an event was published is still owed it: the events
    // belong to the environment rather than to one poll.
    let late = Pump::holding(&names);
    late.publish(&json!({ "eventType": INVOKE_EVENT }));
    late.registered("first", "late-identifier");
    assert!(
        late.taken_event("late-identifier").is_some(),
        "case \"an extension that registered after the event\": expected the event it was owed"
    );

    // And once the environment has gone, a poll is answered by no event at all.
    let closed = Pump::holding(&names);
    closed.registered("first", "closed-identifier");
    closed.close();
    assert!(
        closed
            .awaited_event("closed-identifier", Duration::from_millis(5))
            .is_none(),
        "case \"a poll made after the environment has gone\": expected no event"
    );
}

/// RULE: the extension the AWS documentation itself writes — the shell program every published
/// example of an external extension is a copy of — is a program this execution environment
/// PERFORMS: it registers under its own file name, reads its identifier out of the header block
/// the client saved, takes event after event, and exits on the `SHUTDOWN` event.
///
/// The events are published BEFORE the program is performed, so the whole lifecycle happens
/// inside one synchronous run and what the program came to is read off its own streams.
#[test]
fn the_extension_the_documentation_writes_is_performed_by_this_environment() {
    let program = Program {
        name: "documented-extension".to_string(),
        source: DOCUMENTED_EXTENSION.to_string(),
        engine: Engine::Shell,
    };
    let pump = Arc::new(Pump::holding(::std::slice::from_ref(&program.name)));
    let sandbox = crate::state::execution::runtime_api::Sandbox::new(facts())
        .with_events(Arc::clone(&pump) as Arc<dyn ExtensionEvents>);
    pump.publish(&json!({
        "eventType": INVOKE_EVENT,
        "deadlineMs": 0,
        "requestId": "8476a536-e9f4-11e8-9739-2dfe598c3fcd",
        "invokedFunctionArn": "arn:aws:lambda:us-east-1:000000000000:function:probe",
    }));
    pump.publish(&json!({
        "eventType": SHUTDOWN_EVENT,
        "shutdownReason": SHUTDOWN_REASON,
        "deadlineMs": 0,
    }));
    let ran = shell_program::run(&program, &sandbox, &context(&program));
    assert!(
        pump.any_program_registered(),
        "case \"the documented extension\": expected it to register, got status {} wrote {:?} \
         said {:?}",
        ran.status,
        ran.output,
        ran.errors
    );
    let taken = pump
        .held
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .programs
        .first()
        .map_or(0, |program| program.taken);
    assert_eq!(
        taken, 2,
        "case \"the documented extension\": expected it to take both events, got status {} wrote \
         {:?} said {:?}",
        ran.status, ran.output, ran.errors
    );
}

/// RULE: `/tmp` belongs to the EXECUTION ENVIRONMENT rather than to one program of it, so what
/// an external extension writes there is kept for the environment's other programs — its
/// handler among them — and a program of the environment starts out reading what the programs
/// before it left there.
///
/// The rows differ along what the rule generalises over: where under the writable root the
/// extension wrote, whether it had to make the directory first, and whether it read a file an
/// earlier program of the environment had left.
#[test]
fn what_an_extension_writes_in_tmp_is_the_environments() {
    // (case, what the extension's program does, the path it leaves, what that path then holds)
    let rows: &[(&str, &str, &str, &str)] = &[
        (
            "a log of its own name",
            "#!/bin/sh\necho started \"$(basename $0)\" > /tmp/agent.log\n",
            "/tmp/agent.log",
            "started probe\n",
        ),
        (
            "a file in a directory it made",
            "#!/bin/sh\nmkdir -p /tmp/agent\necho ready > /tmp/agent/state\n",
            "/tmp/agent/state",
            "ready\n",
        ),
        (
            "a copy of what an earlier program of the environment left",
            "#!/bin/sh\ncat /tmp/left-earlier > /tmp/copied\n",
            "/tmp/copied",
            "by the wrapper\n",
        ),
    ];
    for (case, source, path, expected) in rows {
        let program = Program {
            name: "probe".to_string(),
            source: (*source).to_string(),
            engine: Engine::Shell,
        };
        let storage = Arc::new(super::super::environment_ephemeral::EphemeralFiles::default());
        // What the program that started this environment's runtime left there before the
        // extension ran, which the extension of the third row reads.
        let mut earlier = ::service_common::posix_shell_volume::ShellVolume::new(
            ::service_common::posix_shell_volume::VolumeLimits::default(),
        );
        earlier.make_directories(super::super::environment_ephemeral::EPHEMERAL_ROOT);
        earlier.write("/tmp/left-earlier", "by the wrapper\n", false);
        storage.left_behind(Some(&earlier));
        let pump = Arc::new(Pump::holding(::std::slice::from_ref(&program.name)));
        let sandbox = crate::state::execution::runtime_api::Sandbox::new(facts())
            .with_events(Arc::clone(&pump) as Arc<dyn ExtensionEvents>);
        let ran = shell_program::run(
            &program,
            &sandbox,
            &context_with_storage(&program, Arc::clone(&storage)),
        );
        let held = storage.entries();
        assert_eq!(
            held.get(*path).map(String::as_str),
            Some(*expected),
            "case {case:?}: expected the environment to hold {expected:?} at {path}, got {:?} \
             after status {} wrote {:?} said {:?}",
            held.get(*path),
            ran.status,
            ran.output,
            ran.errors
        );
    }
}
