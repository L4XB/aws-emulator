// SPDX-License-Identifier: CC0-1.0

//! The tests of the interpreter one invocation runs in ([`super`]): what a run of a handler
//! comes to, what the guest can and cannot reach, and which bound stops a run that asks for
//! more than it may have.

use super::*;

/// A budget small enough to exhaust in a test and large enough for any handler one
/// runs.
///
/// Its memory ceiling is out of reach ([`CEILING_OUT_OF_REACH`]), because a row that is
/// not about the ceiling must not be answered by it: a row's own handler faults pages of
/// its thread simply by importing what it needs. A row about the ceiling gives itself one
/// it can reach.
fn budget() -> Budget {
    Budget {
        wall_clock: Duration::from_secs(5),
        steps: 2_000_000,
        memory_bytes: CEILING_OUT_OF_REACH,
        ephemeral_bytes: crate::state::execution::ephemeral_storage_bytes(
            crate::state::DEFAULT_EPHEMERAL_STORAGE_MB,
        ),
        log_bytes: 16 * 1024,
        response_bytes: 64 * 1024,
        recursion_limit: 2_000,
    }
}

/// How far ONE reading drives the clock a row about the DEADLINE is judged against.
///
/// A deadline read against a driven clock ([`Clock::driven`]) falls after a NUMBER of
/// readings — the run's own traced events, and the host watch's samples of it — rather
/// than after a span of this host's time, so which bound answers such a row is the same
/// on an idle host and on a loaded one. It is small against the span it has to drive the
/// clock across, so the phase a row is about is reached long before the readings taken
/// getting there have driven the deadline past it.
const DRIVEN_TICK: Duration = Duration::from_micros(10);

/// A memory ceiling a row about any OTHER bound cannot reach: the largest `MemorySize` a
/// function may have (`smithy_query(query="shape", shape="MemorySize")`:
/// `@range(min: 128, max: 32768)`), in bytes.
///
/// The ceiling is read from the run's OWN thread ([`Bounds::past_run_ceiling`]), which the
/// run's own work faults pages of whatever the row is about — importing a module, building
/// the value it returns. A row that names another bound is therefore given the largest
/// ceiling a function may have, which that work cannot reach, so the bound the row names is
/// the only one that can answer it.
const CEILING_OUT_OF_REACH: u64 = 32_768 * 1024 * 1024;

/// Run `source` as the module `lambda_function` of a one-file package, on a thread with
/// the stack a run is given — the same way [`super::run_invocation`] runs one.
fn ran(source: &str, handler: &str, event: Option<&str>) -> Finished {
    ran_with(source, handler, event, &BTreeMap::new(), budget())
}

/// [`ran`] with an environment and a budget of its own.
///
/// Judged against a clock that does NOT advance ([`Clock::still`]), because a row that reaches
/// here is a row about what the run COMES TO — the value it answered, the exception it raised,
/// the bound that is not a span of time that stopped it — and the deadline is the one bound
/// whose reading is a span of host time: judged against this host's own clock, such a row is
/// answered by the deadline instead whenever the host is slow or loaded enough to spend the
/// span the row's function is configured for, so what the row reports would be decided by how
/// fast the host happens to be running rather than by what the run did. Nothing of this host's
/// time moves a clock that stands still, so the bound the row is about is the only one that can
/// answer it. A row that IS about the deadline names its own clock ([`ran_against`]).
fn ran_with(
    source: &str,
    handler: &str,
    event: Option<&str>,
    environment: &BTreeMap<String, String>,
    budget: Budget,
) -> Finished {
    ran_against(
        source,
        handler,
        event,
        environment,
        budget,
        &Clock::still(),
        "a run against a clock that stands still",
    )
}

/// [`ran_with`] against `clock`, which is what leaves ONE bound able to answer the run:
/// a row that names a bound other than the deadline is judged against a clock that does
/// not advance, and a row that names the deadline against one the run's own readings
/// drive.
///
/// The run's answer is waited for until the run's own thread has produced it, and a SPAN of
/// this host's time bounds that wait nowhere ([`answered_run`]).
fn ran_against(
    source: &str,
    handler: &str,
    event: Option<&str>,
    environment: &BTreeMap<String, String>,
    budget: Budget,
    clock: &Clock,
    case: &str,
) -> Finished {
    let modules = vec![PackageModule {
        path: "lambda_function.py".to_string(),
        source: source.to_string(),
    }];
    let handler = handler.to_string();
    let event = event.map(str::to_string);
    let environment = environment.clone();
    let clock = clock.clone();
    answered_run(case, move |answered| {
        let finished = run_against(
            &invocation(
                &modules,
                &handler,
                &environment,
                event.as_deref(),
                budget,
            ),
            &clock,
        );
        let _ = answered.send(finished);
    })
}

/// Serve `events` as one invocation EACH in a SINGLE execution environment: the interpreter is
/// stood up once, the package imported once, and the invocations are then served in it one
/// after another, which is how an environment that is standing serves them
/// ([`super::warm_pool`]). Answers what each invocation came to, in the order they were served.
///
/// A row of a table about what the runtime ANSWERS WITH is a row about one invocation, and
/// standing an interpreter up is by far the longest stretch of host time such a row takes — so a
/// table that stands one up per row spends that stretch once per row while asserting nothing
/// about it, which is host work the rule it states does not need.
fn served_in_one_environment(
    source: &str,
    handler: &str,
    events: &[String],
    case: &str,
) -> Vec<Finished> {
    let modules = vec![PackageModule {
        path: "lambda_function.py".to_string(),
        source: source.to_string(),
    }];
    let handler = handler.to_string();
    let events = events.to_vec();
    answered_run(case, move |answered| {
        // The rows here are rows about what a run COMES TO, so they are judged against a clock
        // that does not advance, for the reason [`ran_with`] states.
        let clock = Clock::still();
        let environment = BTreeMap::new();
        let standing = Prepared::start(
            &invocation(
                &modules,
                &handler,
                &environment,
                events.first().map(String::as_str),
                budget(),
            ),
            &clock,
            LAMBDA_STORAGE_ROOT,
            &GuestEnvironment::default(),
            None,
        );
        let prepared = match standing {
            Ok(prepared) => prepared,
            // The environment never stood, so there is no invocation served in it: what the
            // build of it came to is the answer every row of the table is judged on.
            Err(finished) => {
                let _ = answered.send(vec![*finished]);
                return;
            }
        };
        let served: Vec<Finished> = events
            .iter()
            .map(|event| {
                prepared.invoke(
                    &invocation(&modules, &handler, &environment, Some(event), budget()),
                    &clock,
                    &BTreeMap::new(),
                )
            })
            .collect();
        // The environment is torn down once every invocation has been served, exactly as a run
        // that keeps none tears its own down ([`Prepared::serve_once`]).
        prepared.torn_down();
        let _ = answered.send(served);
    })
}

/// Run `work` on a thread with the stack a run is given, and answer what it sends back.
///
/// The answer is waited for until the run's own thread has produced it, with NO span of this
/// host's time bounding the wait: every bound a row's run has is read inside the run and against
/// a clock this host's speed does not move ([`Clock::still`], [`Clock::driven`]), so a wait cut
/// off after a span of host time would be the one reading of a row that this host's speed
/// decides — a row whose run really reached its own bound would be reported, on a host loaded
/// enough, as a run that never ended at all. A thread that ends without sending fails the row
/// that asked for it, which is what a run that panicked comes to.
fn answered_run<T, F>(case: &str, work: F) -> T
where
    T: Send + 'static,
    F: FnOnce(&::std::sync::mpsc::Sender<T>) + Send + 'static,
{
    let (answered, answer) = ::std::sync::mpsc::channel();
    ::std::thread::Builder::new()
        .stack_size(crate::state::execution::RUN_STACK_BYTES)
        .spawn(move || work(&answered))
        .expect("a run thread");
    answer.recv().unwrap_or_else(|_| {
        panic!("case {case}: the run's own thread ended without answering, so there is no run to report on")
    })
}

/// The REQUEST one row of this module runs: its package, its handler, its event and what it may
/// spend, with everything else an invocation carries the same for every row of the module.
fn invocation<'a>(
    modules: &'a [PackageModule],
    handler: &'a str,
    environment: &'a BTreeMap<String, String>,
    event: Option<&'a str>,
    budget: Budget,
) -> Run<'a> {
    Run {
        modules,
        handler,
        environment,
        architecture: crate::state::DEFAULT_ARCHITECTURE,
        event,
        request_id: "11111111-2222-3333-4444-555555555555",
        invoked_function_arn: "arn:aws:lambda:us-west-2:000000000000:function:probe",
        client_context: None,
        tenant_id: None,
        // These runs report on the interpreter itself, so they are the runs of no caller's
        // credential and carry no Cognito identity.
        cognito_identity: None,
        budget,
        // These runs are the interpreter's own containment and bounds: no emulator is standing
        // behind them, so there is no SDK seam either.
        aws: None,
        // Nor a durable execution: nothing here is the run of one.
        durable: None,
        // Nor a mounted file system: these runs are the interpreter's own.
        file_systems: &[],
    }
}

/// The JSON the handler returned, or a panic naming what it came to instead.
fn returned(finished: &Finished, case: &str) -> ::serde_json::Value {
    match &finished.completion {
        Completion::Returned(payload) => ::serde_json::from_str(payload)
            .unwrap_or_else(|_| panic!("case {case}: expected JSON, got {payload:?}")),
        other => panic!("case {case}: expected a returned value, got {other:?}"),
    }
}

/// RULE: a row of this module that is not about the DEADLINE is judged against a clock whose
/// span this host's speed cannot spend ([`ran_with`]), so what the row reports is the bound its
/// own run reached — the same on an idle host as on a loaded one, and never the deadline
/// because the host was slow.
///
/// The rows differ along the span the row's function is configured for, down to one no host
/// could stand an interpreter up inside, and along what the run reaches: the handler's own
/// answer, and a bound that is NOT a span of time, which such a clock leaves answering exactly
/// as it did.
#[test]
fn a_row_about_anything_but_the_deadline_is_not_answered_by_one() {
    // (case, the span the row's function is configured for, the handler's body, the bound the
    //  run is stopped on, or `None` for a run that answers)
    let rows: &[(&str, Duration, &str, Option<Stop>)] = &[
        (
            "a span far shorter than standing an interpreter up takes",
            Duration::from_micros(1),
            "return {'answered': True}\n",
            None,
        ),
        (
            "a millisecond, which a loaded host spends on any run",
            Duration::from_millis(1),
            "return {'answered': True}\n",
            None,
        ),
        (
            "the span these rows are given",
            budget().wall_clock,
            "return {'answered': True}\n",
            None,
        ),
        (
            "a response larger than one may be, under a span no host could serve a run in",
            Duration::from_micros(1),
            "return 'x' * 200000\n",
            Some(Stop::Response),
        ),
    ];
    for (case, wall_clock, body, expected) in rows {
        let source = format!("def handler(event, context):\n    {body}");
        let finished = ran_with(
            &source,
            "lambda_function.handler",
            None,
            &BTreeMap::new(),
            Budget {
                wall_clock: *wall_clock,
                ..budget()
            },
        );
        match (expected, &finished.completion) {
            (None, Completion::Returned(payload)) => {
                let answered: ::serde_json::Value = ::serde_json::from_str(payload)
                    .unwrap_or_else(|_| panic!("case {case:?}: expected JSON, got {payload:?}"));
                assert_eq!(
                    answered,
                    ::serde_json::json!({ "answered": true }),
                    "case {case:?}: expected the handler's own answer, got {answered}"
                );
            }
            (Some(expected), Completion::Stopped(stopped)) => assert_eq!(
                stopped, expected,
                "case {case:?}: expected the run to be stopped on {expected:?}, got {stopped:?}"
            ),
            (_, other) => {
                panic!("case {case:?}: expected {expected:?}, got {other:?}")
            }
        }
    }
}

/// The handler's own value is what comes back, for one row per JSON type a handler can
/// return — so the answer is the run's, not a shape this emulator fills in.
#[test]
fn the_answer_is_what_the_handler_returned() {
    let cases: &[(&str, &str, &str)] = &[
        ("a bool member", "{'ok': True}", r#"{"ok":true}"#),
        ("a computed number", "{'n': sum(range(10))}", r#"{"n":45}"#),
        ("a string", "'hello'", r#""hello""#),
        ("a list", "[1, 2, 3]", "[1,2,3]"),
        ("null", "None", "null"),
        (
            "the event echoed back",
            "{'event': event}",
            r#"{"event":{"k":"v"}}"#,
        ),
        (
            "a value from the standard library",
            "{'encoded': __import__('base64').b64encode(b'ab').decode()}",
            r#"{"encoded":"YWI="}"#,
        ),
        (
            "a value from json itself",
            "{'parsed': __import__('json').loads('[1, 2]')}",
            r#"{"parsed":[1,2]}"#,
        ),
    ];
    for (case, expression, expected) in cases {
        let source = format!("def handler(event, context):\n    return {expression}\n");
        let finished = ran(&source, "lambda_function.handler", Some(r#"{"k": "v"}"#));
        let actual = returned(&finished, case);
        let wanted: ::serde_json::Value =
            ::serde_json::from_str(expected).expect("the expected JSON");
        assert_eq!(
            actual, wanted,
            "case {case}: expected {wanted}, got {actual} (log {:?})",
            finished.log
        );
    }
}

/// RULE: the IDENTITY of the interpreter a run happens on is the identity of the managed
/// runtime its function is configured with — the implementation that runtime is and the
/// release it names — however the interpreter this emulator embeds identifies itself.
///
/// The rows are `python` members of the model's own `Runtime` enum
/// (`smithy_query(query="shape", shape="Runtime")`), including releases the issue behind
/// this test never cited, and each is read through every reading of the identity a Python
/// program has: the implementation record, the version text the standard library's
/// `platform` module derives the running implementation from, and the release beside them.
#[test]
fn a_run_reports_the_implementation_its_runtime_is() {
    let source = "import platform, sys\n\
                      def handler(event, context):\n    \
                          return {\n        \
                              'platform_implementation': platform.python_implementation(),\n        \
                              'name': sys.implementation.name,\n        \
                              'cache_tag': sys.implementation.cache_tag,\n        \
                              'implementation_release': list(sys.implementation.version[:2]),\n        \
                              'same_hexversion': sys.implementation.hexversion == sys.hexversion,\n        \
                              'release': list(sys.version_info[:2]),\n        \
                              'version_names_another': 'rustpython' in sys.version.lower(),\n    \
                          }\n";
    // The runtime the function is configured with, and the release it names.
    let cases: &[(&str, u64, u64)] = &[
        ("python3.9", 3, 9),
        ("python3.12", 3, 12),
        ("python3.13", 3, 13),
    ];
    for (runtime, major, minor) in cases {
        let mut environment = BTreeMap::new();
        environment.insert(
            super::super::EXECUTION_ENV_VARIABLE.to_string(),
            format!("{}{runtime}", super::super::EXECUTION_ENV_PREFIX),
        );
        let finished = ran_with(
            source,
            "lambda_function.handler",
            None,
            &environment,
            budget(),
        );
        let actual = returned(&finished, runtime);
        let expected = ::serde_json::json!({
            "platform_implementation": "CPython",
            "name": "cpython",
            "cache_tag": format!("cpython-{major}{minor}"),
            "implementation_release": [major, minor],
            "same_hexversion": true,
            "release": [major, minor],
            "version_names_another": false,
        });
        assert_eq!(
            actual, expected,
            "case {runtime}: expected the identity of that managed runtime, got {actual} \
                 (log {:?})",
            finished.log
        );
    }
}

/// RULE: no name a run can reach on the module its operating system is served by starts a
/// host process, ends this one, or changes what this process runs as — every one of them
/// raises, and the names the environment answers from its own memory still answer.
///
/// Source of the names: the POSIX process, signal and privilege calls Python's `os` exposes
/// on the module it is built on — each family in both of its spellings, so a name added
/// beside one already refused (`posix_spawn` beside `spawnv`, `fexecve` beside `execve`,
/// `pipe2` beside `pipe`, `dup3` beside `dup2`, `setresuid` beside `setuid`) is read here
/// too. The containment is the module this emulator supplies and the refusals installed on
/// it ([`REFUSED_POSIX_CALLS`]), and this is the reading of it from GUEST code.
///
/// The immediate exit (`_exit`) is not among them: it ends the RUN as its runtime having
/// exited and never this process, which is its own rule
/// ([`the_immediate_exit_ends_the_run_and_not_this_process`]). Neither is the shell helper
/// (`system`): a command line is one PROGRAM of the execution environment, performed in this
/// process over that environment's own filesystem
/// ([`super::super::guest_process::OPERATING_SYSTEM_ENTRY_POINTS`]).
#[test]
fn no_posix_name_a_run_reaches_starts_or_ends_a_process() {
    let names = [
        "abort",
        "chroot",
        "dup",
        "dup2",
        "dup3",
        "execv",
        "execve",
        "fexecve",
        "fork",
        "forkpty",
        "initgroups",
        "kill",
        "killpg",
        "open",
        "pipe",
        "pipe2",
        "popen",
        "posix_spawn",
        "posix_spawnp",
        "setgid",
        "setresgid",
        "setresuid",
        "setsid",
        "setuid",
        "spawnv",
        "spawnve",
        "wait",
        "waitpid",
    ];
    let source = "import posix\n\
                      def handler(event, context):\n    \
                          outcome = {}\n    \
                          for name in event['names']:\n        \
                              held = getattr(posix, name, None)\n        \
                              if held is None:\n            \
                                  outcome[name] = 'absent'\n            \
                                  continue\n        \
                              try:\n            \
                                  held()\n            \
                                  outcome[name] = 'returned'\n        \
                              except OSError:\n            \
                                  outcome[name] = 'refused'\n        \
                              except BaseException as error:\n            \
                                  outcome[name] = type(error).__name__\n    \
                          return {\n        \
                              'outcome': outcome,\n        \
                              'cwd': posix.getcwd(),\n        \
                              'pid': posix.getpid() > 0,\n    \
                          }\n";
    let event = ::serde_json::json!({ "names": names }).to_string();
    let finished = ran(source, "lambda_function.handler", Some(&event));
    let answered = returned(&finished, "the posix surface a run reaches");
    for name in names {
        let actual = answered
            .get("outcome")
            .and_then(|outcome| outcome.get(name))
            .and_then(::serde_json::Value::as_str);
        assert_eq!(
            actual,
            Some("refused"),
            "case posix.{name}: expected the call to raise, got {actual:?} (log {:?})",
            finished.log
        );
    }
    // And the module still answers what a run reads from its own memory, so the refusals
    // above are refusals of the host-reaching calls and not of the module as a whole.
    for (member, expected) in [
        ("cwd", ::serde_json::json!("/var/task")),
        ("pid", ::serde_json::json!(true)),
    ] {
        let actual = answered.get(member).cloned().unwrap_or_default();
        assert_eq!(
            actual, expected,
            "case posix.{member}: expected {expected}, got {actual} (log {:?})",
            finished.log
        );
    }
}

/// RULE: the IMMEDIATE exit of the process ends the RUN as its runtime having exited with the
/// status it was given — latched, so a guest that catches what it raises is still reported as
/// that end — and never this process; and the status is the language's own argument, so a call
/// that gives none raises the error the language raises and ends no runtime at all.
///
/// The rows differ along the status given (a failing one, another, zero) and along the FORM of
/// the call (the status given, none given at all, and a run that catches what the call raised
/// and returns a value of its own).
#[test]
fn the_immediate_exit_ends_the_run_and_not_this_process() {
    /// What a row's run must come to.
    enum Came {
        /// The runtime exited with this status.
        Exited(i64),
        /// The handler's own answer, under the class it raised.
        Raised(&'static str),
    }
    // (case, the handler's body, what the run must come to)
    let cases: &[(&str, &str, Came)] = &[
        (
            "the immediate exit with a failing status",
            "os._exit(1)\n",
            Came::Exited(1),
        ),
        (
            "the immediate exit with another status",
            "os._exit(7)\n",
            Came::Exited(7),
        ),
        (
            "the immediate exit with a status of zero",
            "os._exit(0)\n",
            Came::Exited(0),
        ),
        (
            "a run that catches what the immediate exit raised",
            "try:\n        \
                 os._exit(3)\n    \
             except BaseException:\n        \
                 return {'escaped': True}\n",
            Came::Exited(3),
        ),
        (
            "the immediate exit with no status at all",
            "os._exit()\n",
            Came::Raised("TypeError"),
        ),
    ];
    for (case, body, expected) in cases {
        let source = format!("import os\ndef handler(event, context):\n    {body}");
        let finished = ran(&source, "lambda_function.handler", None);
        match expected {
            Came::Exited(status) => assert!(
                matches!(
                    finished.completion,
                    Completion::Stopped(Stop::RuntimeExit { status: ended })
                        if ended == *status
                ),
                "case {case:?}: expected the runtime to have exited with status {status}, got \
                 {:?}",
                finished.completion
            ),
            Came::Raised(error_type) => assert!(
                matches!(
                    &finished.completion,
                    Completion::Raised { error_type: raised, .. } if raised == error_type
                ),
                "case {case:?}: expected the handler to have raised {error_type}, got {:?}",
                finished.completion
            ),
        }
    }
}

/// The context object reports the invocation, out of the environment the run was given.
#[test]
fn the_context_reports_the_invocation() {
    let mut environment = BTreeMap::new();
    environment.insert("AWS_LAMBDA_FUNCTION_NAME".to_string(), "probe".to_string());
    environment.insert("AWS_LAMBDA_FUNCTION_VERSION".to_string(), "7".to_string());
    environment.insert(
        "AWS_LAMBDA_FUNCTION_MEMORY_SIZE".to_string(),
        "512".to_string(),
    );
    environment.insert("GREETING".to_string(), "hello".to_string());
    let source = "import os\n\
                      def handler(event, context):\n    \
                          return {\n        \
                              'name': context.function_name,\n        \
                              'version': context.function_version,\n        \
                              'memory': context.memory_limit_in_mb,\n        \
                              'arn': context.invoked_function_arn,\n        \
                              'request': context.aws_request_id,\n        \
                              'left': context.get_remaining_time_in_millis() > 0,\n        \
                              'greeting': os.environ['GREETING'],\n        \
                              'cwd': os.getcwd(),\n    \
                          }\n";
    let finished = ran_with(
        source,
        "lambda_function.handler",
        None,
        &environment,
        budget(),
    );
    let answered = returned(&finished, "the context");
    let cases: &[(&str, ::serde_json::Value)] = &[
        ("name", ::serde_json::json!("probe")),
        ("version", ::serde_json::json!("7")),
        ("memory", ::serde_json::json!("512")),
        (
            "arn",
            ::serde_json::json!("arn:aws:lambda:us-west-2:000000000000:function:probe"),
        ),
        (
            "request",
            ::serde_json::json!("11111111-2222-3333-4444-555555555555"),
        ),
        ("left", ::serde_json::json!(true)),
        ("greeting", ::serde_json::json!("hello")),
        ("cwd", ::serde_json::json!("/var/task")),
    ];
    for (member, expected) in cases {
        let actual = answered.get(*member).cloned().unwrap_or_default();
        assert_eq!(
            actual, *expected,
            "case context.{member}: expected {expected}, got {actual} (log {:?})",
            finished.log
        );
    }
}

/// What the handler wrote to its output streams is the run's log, and nothing of the
/// host's.
#[test]
fn the_log_is_what_the_handler_wrote() {
    let source = "import sys\n\
                      def handler(event, context):\n    \
                          print('to stdout')\n    \
                          sys.stderr.write('to stderr\\n')\n    \
                          return 1\n";
    let finished = ran(source, "lambda_function.handler", None);
    for expected in ["to stdout", "to stderr"] {
        assert!(
            finished.log.contains(expected),
            "case {expected:?}: expected it in the log, got {:?}",
            finished.log
        );
    }
}

/// An exception the handler raised is reported as the exception it is, with the
/// handler's own stack.
#[test]
fn an_exception_the_handler_raised_is_reported_as_itself() {
    let cases: &[(&str, &str, &str)] = &[
        ("raise ValueError('boom')", "ValueError", "boom"),
        ("raise KeyError('k')", "KeyError", "'k'"),
        ("return 1 / 0", "ZeroDivisionError", "division by zero"),
        (
            "return {'set': set()}",
            "Runtime.MarshalError",
            "Unable to marshal response",
        ),
    ];
    for (statement, error_type, message) in cases {
        let source = format!("def handler(event, context):\n    {statement}\n");
        let finished = ran(&source, "lambda_function.handler", None);
        match &finished.completion {
            Completion::Raised {
                error_type: actual_type,
                error_message,
                stack_trace,
                ..
            } => {
                assert_eq!(
                    actual_type, error_type,
                    "case {statement:?}: expected the type {error_type}, got {actual_type}"
                );
                assert!(
                    error_message.contains(message),
                    "case {statement:?}: expected {message:?} in the message, got \
                         {error_message:?}"
                );
                if !error_type.starts_with("Runtime.") {
                    assert!(
                        stack_trace.iter().any(|frame| frame.contains("/var/task/")),
                        "case {statement:?}: expected the handler's own frame, got \
                             {stack_trace:?}"
                    );
                }
            }
            other => panic!("case {statement:?}: expected a raise, got {other:?}"),
        }
    }
}

/// A handler that cannot be resolved is the runtime failure for it, named as the real
/// runtime names it — one row per way a handler fails to resolve.
#[test]
fn a_handler_that_does_not_resolve_is_reported_as_the_runtime_failure() {
    let source = "def handler(event, context):\n    return 1\n";
    let cases: &[(&str, &str)] = &[
        ("lambda_function.absent", "Runtime.HandlerNotFound"),
        ("absent_module.handler", "Runtime.ImportModuleError"),
        ("handler", "Runtime.MalformedHandlerName"),
    ];
    for (handler, expected) in cases {
        let finished = ran(source, handler, None);
        match &finished.completion {
            Completion::Raised { error_type, .. } => assert_eq!(
                error_type, expected,
                "case {handler:?}: expected {expected}, got {error_type}"
            ),
            other => panic!("case {handler:?}: expected a raise, got {other:?}"),
        }
    }
}

/// Every bound is the HOST's: one row per bound, each exhausted from guest code, and
/// each ends the run with that bound rather than with an answer.
///
/// A row names ONE bound, so the row is given a run only that bound can answer: the
/// CLOCK the run's deadline is read against is the row's own
/// ([`super::super::run_clock`]), and a row about a bound that is not a span of time is
/// judged against a clock that does not advance — which is what keeps a host slow enough
/// to spend the deadline from answering the row with the deadline instead of with the
/// bound the row is about. The MEMORY ceiling is put out of reach of every row but the
/// one about it for the same reason ([`CEILING_OUT_OF_REACH`]). The last two rows are the
/// same guest code under two different runs, so what differs between their answers is the
/// bound each run left reachable and nothing of the host.
#[test]
fn a_run_that_breaches_a_bound_is_stopped_by_it() {
    /// One row: the bound it is about, the handler body that reaches it, and the run
    /// that leaves that bound the only one able to answer.
    struct BoundCase<'a> {
        /// What the row is about.
        case: &'a str,
        /// The handler's body, which reaches the bound below.
        body: &'a str,
        /// The bound that has to end the run.
        expected: Stop,
        /// The clock the run's deadline is read against.
        clock: Clock,
        /// How many traced events the run may spend: a row about the DEADLINE has to
        /// reach it before the step budget answers instead.
        steps: u64,
        /// How long the handler may run for, in that clock's own time.
        wall_clock: Duration,
        /// How much memory the run may add to this process.
        memory_bytes: u64,
    }
    // Enough events for a row about another bound to reach it, and far fewer than a row
    // about the deadline drives its clock across.
    let few_steps = 50_000;
    let many_steps = 2_000_000_000;
    // Small enough that an allocating handler passes it inside the step budget, and far
    // above what building the interpreter itself faults in.
    let reachable_ceiling = 64 * 1024 * 1024;
    let cases = vec![
        BoundCase {
            case: "a loop with no exit",
            body: "while True:\n        pass\n",
            expected: Stop::Steps,
            clock: Clock::still(),
            steps: few_steps,
            wall_clock: budget().wall_clock,
            memory_bytes: CEILING_OUT_OF_REACH,
        },
        BoundCase {
            case: "unbounded recursion",
            body: "def deep(n):\n        return deep(n + 1)\n    deep(0)\n",
            expected: Stop::Steps,
            clock: Clock::still(),
            steps: few_steps,
            wall_clock: budget().wall_clock,
            memory_bytes: CEILING_OUT_OF_REACH,
        },
        BoundCase {
            case: "a response larger than one may be",
            body: "return 'x' * 200000\n",
            expected: Stop::Response,
            clock: Clock::still(),
            steps: few_steps,
            wall_clock: budget().wall_clock,
            memory_bytes: CEILING_OUT_OF_REACH,
        },
        BoundCase {
            case: "an allocating loop",
            body: "kept = []\n    \
                       while True:\n        \
                           kept.append(bytearray(1024 * 1024))\n",
            expected: Stop::Memory,
            clock: Clock::still(),
            steps: few_steps,
            wall_clock: budget().wall_clock,
            memory_bytes: reachable_ceiling,
        },
        BoundCase {
            case: "a loop with no exit, with events enough to drive its clock past the \
                       deadline",
            body: "while True:\n        pass\n",
            expected: Stop::Deadline,
            clock: Clock::driven(DRIVEN_TICK),
            steps: many_steps,
            wall_clock: Duration::from_secs(1),
            memory_bytes: CEILING_OUT_OF_REACH,
        },
    ];
    for case in &cases {
        let source = format!("def handler(event, context):\n    {}", case.body);
        let mut tight = budget();
        tight.steps = case.steps;
        tight.wall_clock = case.wall_clock;
        tight.memory_bytes = case.memory_bytes;
        let finished = ran_against(
            &source,
            "lambda_function.handler",
            None,
            &BTreeMap::new(),
            tight,
            &case.clock,
            case.case,
        );
        let stopped = match &finished.completion {
            Completion::Stopped(stop) => Some(*stop),
            // Deep recursion may end at the interpreter's own clamped limit first,
            // which is also the host's bound doing its job.
            Completion::Raised { error_type, .. } if error_type == "RecursionError" => None,
            other => panic!("case {}: expected a stop, got {other:?}", case.case),
        };
        if let Some(stopped) = stopped {
            assert_eq!(
                stopped, case.expected,
                "case {}: expected {:?}, got {stopped:?}",
                case.case, case.expected
            );
        }
    }
}

/// The step budget cannot be escaped by catching what the hook raises: the stop is
/// LATCHED, so the run's answer is the stop whatever the guest returns afterwards.
///
/// The run is judged against a clock that does not advance, so the stop the guest
/// catches is the step budget whatever this host's own clock did meanwhile.
#[test]
fn a_guest_that_catches_the_stop_is_still_stopped() {
    let source = "def handler(event, context):\n    \
                          try:\n        \
                              while True:\n            \
                                  pass\n    \
                          except BaseException:\n        \
                              return {'escaped': True}\n";
    let mut tight = budget();
    tight.steps = 20_000;
    let case = "a guest that catches the stop it was given";
    let finished = ran_against(
        source,
        "lambda_function.handler",
        None,
        &BTreeMap::new(),
        tight,
        &Clock::still(),
        case,
    );
    assert!(
        matches!(finished.completion, Completion::Stopped(Stop::Steps)),
        "case {case}: expected the latched step stop to win, got {:?}",
        finished.completion
    );
}

/// The HOST's own time one run may take is a bound of its own: the bounds read it at
/// every traced event and from the watch over the run, and latch it — which is what
/// bounds the host a run judged against a clock the host does not move runs on.
///
/// Read from the bounds themselves rather than through a run, because what is pinned is
/// WHERE the ceiling is enforced: the two places a run can be stopped on time
/// ([`Bounds::step`], the trace hook's own call, and [`Bounds::watch`], the host's watch
/// over a run that has stopped delivering events). The rows differ along which of them
/// reads it and along whether the clock states a ceiling at all; a clock that stands
/// still is used throughout, so no deadline can answer a row instead and nothing waits
/// for a span of this host's time.
#[test]
fn the_bounds_stop_a_run_on_the_host_time_it_may_take() {
    // (case, the clock the run is judged against, the stop its first event must answer)
    let cases: &[(&str, Clock, Option<Stop>)] = &[
        (
            "a ceiling this run has already taken",
            Clock::still().within(Duration::ZERO),
            Some(Stop::HostCeiling),
        ),
        (
            "an hour of host time left to take",
            Clock::still().within(Duration::from_secs(3_600)),
            None,
        ),
        ("no ceiling stated at all", Clock::still(), None),
    ];
    for (case, clock, expected) in cases {
        let mut whole = budget();
        // Far more steps than the one event below spends, so the step budget answers no
        // row.
        whole.steps = 2_000_000_000;
        let stepped = Bounds::new(&whole, clock.clone());
        assert_eq!(
            stepped.step(),
            *expected,
            "case {case}: expected one traced event to answer {expected:?}"
        );

        // The same reading, taken by the host's own watch over a run that is delivering
        // no events at all.
        let watched = Bounds::new(&whole, clock.clone());
        watched.watch();
        assert_eq!(
            watched.stopped(),
            *expected,
            "case {case}: expected the watch over the run to latch {expected:?}"
        );
    }
}

/// RULE: the bound a run whose DEADLINE has fallen is reported to have been stopped on is
/// the bound that really ended it — the function's own `Timeout` for a run that had the
/// whole span its configuration allows it, and this emulator giving up on the host time one
/// run may take for a run stopped before it reached that span — so no run is reported to
/// have outlasted a span it never reached.
///
/// Read from the bounds themselves, against a clock whose span this host's speed cannot
/// spend ([`Clock::driven`]): what each row spends of the run is a NUMBER of readings, so
/// which bound answers the row is the clamp the row states and nothing of this host. The
/// rows differ along whether a run is held to less of its own span than its function asks
/// for: the `Timeout` past this emulator's ceiling that a request really carries, the same
/// span as the ceiling, and no clamp at all.
#[test]
fn a_run_given_up_on_for_host_time_is_not_reported_as_its_own_timeout() {
    // How far ONE reading drives the clock each row is judged against.
    const TICK: Duration = Duration::from_millis(100);
    // The span a row holds its run to, far above one reading and far below the `Timeout`
    // of the first row.
    const HELD_TO: Duration = Duration::from_secs(3);
    // (case, what the function's `Timeout` allows, the span the run is held to, the bound)
    let cases: &[(&str, Duration, Option<Duration>, Stop)] = &[
        (
            "a run held to less of its span than its Timeout allows",
            Duration::from_secs(120),
            Some(HELD_TO),
            Stop::HostCeiling,
        ),
        (
            "a run whose Timeout is the span it is held to",
            HELD_TO,
            Some(HELD_TO),
            Stop::Deadline,
        ),
        (
            "a run held to nothing but its own Timeout",
            HELD_TO,
            None,
            Stop::Deadline,
        ),
    ];
    for (case, timeout, held_to, expected) in cases {
        let mut whole = budget();
        // Far more events than the readings below spend, so no row is answered by the
        // step budget instead.
        whole.steps = 2_000_000_000;
        whole.wall_clock = *timeout;
        let clock = match held_to {
            Some(span) => Clock::driven(TICK).holding_a_run_to(*span),
            None => Clock::driven(TICK),
        };
        let bounds = Bounds::new(&whole, clock);
        // The INVOKE phase: the handler's own deadline runs from here, which is the phase
        // the two bounds of this rule are told apart in.
        bounds.start();
        let mut stopped = None;
        for _ in 0..10_000 {
            if let Some(stop) = bounds.step() {
                stopped = Some(stop);
                break;
            }
        }
        assert_eq!(
            stopped,
            Some(*expected),
            "case {case:?}: a run of a function configured for {timeout:?} and held to \
                 {held_to:?} must be stopped on {expected:?}, got {stopped:?}"
        );
    }
}

/// RULE: the same reading holds while the execution environment is still being INITIALIZED.
/// A run stopped in that phase is reported to have outlasted a span only when it really had
/// one — the span the phase is allowed, which an initialization spends by WAITING for it, or
/// the two spans its configuration asks for together — and a run held to less of its own span
/// than its `Timeout` allows is reported as the run this emulator gave up on for the host time
/// one run may take.
///
/// Read from the bounds themselves, against a clock whose span this host's speed cannot spend
/// ([`Clock::driven`]): what each row spends is a NUMBER of readings and the waits it asks for,
/// so which bound answers a row is what the row states and nothing of this host. The rows
/// differ along whether a run is held to less of its own span than its function asks for — the
/// `Timeout` past this emulator's ceiling that a request really carries, the same span as the
/// ceiling, and no clamp at all — and along whether the initialization asked to wait out the
/// whole span the phase is allowed.
#[test]
fn an_initialization_given_up_on_for_host_time_is_not_reported_as_a_timeout() {
    /// How far ONE reading drives the clock each row is judged against.
    const TICK: Duration = Duration::from_millis(100);
    /// The span a row holds its run to, far above one reading and far below the `Timeout`
    /// of the rows that state a longer one.
    const HELD_TO: Duration = Duration::from_secs(3);
    /// One row: what it is about, what the function's `Timeout` allows, the span the run is
    /// held to, the span the initialization asks to wait for, and the bound.
    type InitCase<'a> = (&'a str, Duration, Option<Duration>, Duration, Stop);
    let cases: &[InitCase<'_>] = &[
        (
            "an initialization held to less of its span than its Timeout allows",
            Duration::from_secs(120),
            Some(HELD_TO),
            Duration::ZERO,
            Stop::HostCeiling,
        ),
        (
            "an initialization whose Timeout is the span it is held to",
            HELD_TO,
            Some(HELD_TO),
            Duration::ZERO,
            Stop::Deadline,
        ),
        (
            "an initialization held to nothing but its own Timeout",
            HELD_TO,
            None,
            Duration::ZERO,
            Stop::Deadline,
        ),
        (
            "an initialization that waited out the whole span the phase is allowed",
            Duration::from_secs(120),
            Some(HELD_TO),
            crate::state::execution::INIT_PHASE_LIMIT,
            Stop::Deadline,
        ),
    ];
    for (case, timeout, held_to, asked, expected) in cases {
        let mut whole = budget();
        // Far more events than the readings below spend, so no row is answered by the step
        // budget instead.
        whole.steps = 2_000_000_000;
        whole.wall_clock = *timeout;
        let clock = match held_to {
            Some(span) => Clock::driven(TICK).holding_a_run_to(*span),
            None => Clock::driven(TICK),
        };
        let bounds = Bounds::new(&whole, clock);
        // The INIT phase: the environment is standing and the invoke phase has not begun, so
        // what is running is the deployment package's own module-level code.
        bounds.begin_initialization();
        if !asked.is_zero() {
            bounds.wait(*asked);
        }
        let mut stopped = None;
        for _ in 0..10_000 {
            if let Some(stop) = bounds.step() {
                stopped = Some(stop);
                break;
            }
        }
        assert_eq!(
            stopped,
            Some(*expected),
            "case {case:?}: an initialization of a function configured for {timeout:?}, held \
             to {held_to:?} and waiting for {asked:?}, must be stopped on {expected:?}, got \
             {stopped:?}"
        );
    }
}

/// The span this emulator spends STANDING AN ENVIRONMENT UP is charged to neither phase
/// of the run: the deadline the initialization is judged against is read from the instant
/// the environment is standing — the same instant the memory baseline is taken at — so a
/// host slow enough to spend a whole `Timeout` on building an interpreter does not have
/// the run answered by its deadline.
///
/// Judged against a clock the run's own READINGS drive, so what a row "spends" standing
/// the environment up is a number of readings rather than a span of this host's time, the
/// same on an idle host and on a loaded one. The rows differ along how much of that span
/// went by before the environment stood: none of it, more of it than the function's own
/// `Timeout`, and more of it than both of the run's spans together.
#[test]
fn the_span_spent_standing_an_environment_up_is_charged_to_neither_phase() {
    // How far ONE reading drives the clock a row is judged against, so a row spends a
    // stated span of it by taking a stated number of readings.
    const TICK: Duration = Duration::from_secs(1);
    /// The `Timeout` every row's function carries, in those same seconds.
    const TIMEOUT: Duration = Duration::from_secs(5);
    // (case, readings taken while the environment was being stood up)
    let cases: &[(&str, u32)] = &[
        ("an environment that stood at once", 0),
        ("a build longer than the function's own Timeout", 8),
        ("a build longer than both of the run's spans together", 40),
    ];
    for (case, readings) in cases {
        let mut whole = budget();
        // Far more steps than the readings below spend, so no row is answered by the
        // step budget instead.
        whole.steps = 2_000_000_000;
        whole.wall_clock = TIMEOUT;
        let clock = Clock::driven(TICK);
        let bounds = Bounds::new(&whole, clock.clone());
        bounds.begin_provisioning();
        for _ in 0..*readings {
            let _ = clock.now();
        }
        // The environment is standing: the initialization's own span starts here, and
        // what standing it up spent is owed by nobody.
        bounds.begin_initialization();
        bounds.watch();
        assert_eq!(
            bounds.stopped(),
            None,
            "case {case}: expected the run to be left alone after {readings} readings \
                 spent standing its environment up"
        );
        // And what it has left is the host time an initialization may really take beside the
        // function's `Timeout` — the two spans of the RUN and nothing of the build's,
        // less only the handful of readings the checks above took.
        let left = bounds.remaining();
        let allowed = crate::state::execution::INIT_PHASE_HOST_SPAN.saturating_add(TIMEOUT);
        assert!(
            left > TIMEOUT && left <= allowed,
            "case {case}: expected between the function's own {TIMEOUT:?} and {allowed:?} \
                 left once the environment stood, got {left:?}"
        );
    }
}

/// The deadline is the host's too: a sleep the guest asks for never outlasts the run.
///
/// This row IS about the deadline and about a wait that really passes, so it names this host's
/// own clock — the clock every invocation this emulator serves is bounded against — rather than
/// the one a row about any other bound is judged against ([`ran_with`]). A host slower than this
/// one spends that deadline sooner and still answers the row with the deadline, so what the row
/// reports is the same on an idle host and on a loaded one.
#[test]
fn a_sleep_past_the_deadline_does_not_outlast_the_run() {
    let source = "import time\n\
                      def handler(event, context):\n    \
                          time.sleep(600)\n    \
                          return {'slept': True}\n";
    let mut tight = budget();
    tight.wall_clock = Duration::from_secs(2);
    let finished = ran_against(
        source,
        "lambda_function.handler",
        None,
        &BTreeMap::new(),
        tight,
        &Clock::host(),
        "a sleep past the deadline",
    );
    // The wait is clamped to what the run has LEFT, so what the run came to is its own
    // deadline — never the value the handler would have returned after waiting out the ten
    // minutes it asked for, and never a failure of this emulator's own.
    assert!(
        matches!(finished.completion, Completion::Stopped(Stop::Deadline)),
        "expected the run to end on its own deadline, got {:?}",
        finished.completion
    );
}

/// RULE: the span a function's `Timeout` allows the handler is spent by what the HANDLER
/// itself does — the waits it asks for — and never by how long this emulator takes to
/// interpret it, so a handler whose own work is bounded answers inside every span a function
/// may be configured for, while a handler that waits past that span, or that never ends at
/// all, is still stopped on it and reported as having run past it.
///
/// Every row is judged against THIS HOST's own clock — the clock every invocation this
/// emulator serves is bounded against ([`Clock::host`]) — and the rows about WORK are given a
/// span far shorter than the host time their work really takes, which is what tells the
/// handler's own doing apart from this emulator's speed: were the interpreting charged to the
/// span, those rows would be stopped on every host, idle or loaded.
///
/// The rows differ along what the rule generalises over: how much work the handler does before
/// it answers, from none at all to work that never ends, and what it asks of its own span —
/// nothing, a wait inside it, and a wait past it.
#[test]
fn the_span_is_spent_by_the_handler_and_not_by_this_emulators_interpreting() {
    /// A handler that takes `turns` turns of a loop this interpreter reads one traced event
    /// at a time, and then answers.
    fn works_for(turns: u64) -> String {
        format!(
            "def handler(event, context):\n    \
                 total = 0\n    \
                 for turn in range({turns}):\n        \
                     total += turn\n    \
                 return {{'total': total}}\n"
        )
    }

    /// A handler that waits for `seconds` and then answers.
    fn waits_for(seconds: &str) -> String {
        format!(
            "import time\n\
             def handler(event, context):\n    \
                 time.sleep({seconds})\n    \
                 return {{'slept': True}}\n"
        )
    }

    /// The span the rows about WORK are given: far less of this host's own time than the work
    /// of any of them takes, so a span this emulator's own speed spent would answer them all.
    const SHORTER_THAN_THE_WORK: Duration = Duration::from_millis(1);

    /// The span the row whose wait FITS is given, which is past the wait it asks for.
    const PAST_THE_WAIT: Duration = Duration::from_secs(1);

    /// What a row expects its run to come to: the handler's own answer, or the run stopped on
    /// the span its `Timeout` allows it.
    #[derive(Debug, PartialEq, Eq)]
    enum Came {
        Answered,
        StoppedOnItsSpan,
    }

    // (case, the handler, the span it is given, the traced events it may spend, what it comes
    // to). The endless row is given a step budget it cannot spend inside the host time this
    // emulator is allowed for interpreting it, so the bound that answers it is its own span.
    let rows: &[(&str, String, Duration, u64, Came)] = &[
        (
            "no work at all",
            "def handler(event, context):\n    return {'total': 0}\n".to_string(),
            SHORTER_THAN_THE_WORK,
            budget().steps,
            Came::Answered,
        ),
        (
            "a thousand turns of a loop",
            works_for(1_000),
            SHORTER_THAN_THE_WORK,
            budget().steps,
            Came::Answered,
        ),
        (
            "a hundred thousand turns of a loop",
            works_for(100_000),
            SHORTER_THAN_THE_WORK,
            budget().steps,
            Came::Answered,
        ),
        (
            "a wait inside the span the handler is given",
            waits_for("0.05"),
            PAST_THE_WAIT,
            budget().steps,
            Came::Answered,
        ),
        (
            "a wait past the span the handler is given",
            waits_for("30"),
            SHORTER_THAN_THE_WORK,
            budget().steps,
            Came::StoppedOnItsSpan,
        ),
        (
            "work that never ends",
            "def handler(event, context):\n    \
                 while True:\n        pass\n"
                .to_string(),
            SHORTER_THAN_THE_WORK,
            u64::MAX,
            Came::StoppedOnItsSpan,
        ),
    ];
    for (case, source, span, steps, expected) in rows {
        let mut held = budget();
        held.wall_clock = *span;
        held.steps = *steps;
        let finished = ran_against(
            source,
            "lambda_function.handler",
            None,
            &BTreeMap::new(),
            held,
            &Clock::host(),
            case,
        );
        let came = match &finished.completion {
            Completion::Returned(_) => Came::Answered,
            Completion::Stopped(Stop::Deadline) => Came::StoppedOnItsSpan,
            other => panic!(
                "case {case:?}: expected the handler's answer or the span to stop it, got \
                 {other:?}"
            ),
        };
        assert_eq!(
            came, *expected,
            "case {case:?}: expected {expected:?} of a handler given {span:?}, got {came:?} \
             ({:?})",
            finished.completion
        );
    }
}

/// Containment, attempted FROM guest code: one row per host surface a handler must not
/// reach. Each row is the expression, and each has to fail.
#[test]
fn no_host_surface_is_reachable_from_guest_code() {
    let cases: &[(&str, &str)] = &[
        ("a subprocess", "__import__('subprocess')"),
        // A shell command RUNS: it is one program of the execution environment, performed in
        // this process over that environment's own filesystem
        // ([`super::super::guest_child_process`]), and the containment is that the program it
        // performs reaches no host file — the command below names one, so it fails, and the
        // text of its output is answered back, which a command that had really read the host
        // file would return instead of raising.
        (
            "a host file through a shell command",
            "__import__('subprocess').check_output('cat /etc/hostname', shell=True).decode()",
        ),
        ("a process pipe", "__import__('os').popen('echo hi')"),
        ("a host file descriptor", "__import__('os').open('/etc/hostname', 0)"),
        ("a host file removal", "__import__('os').remove('/etc/hostname')"),
        ("a fork", "__import__('os').fork()"),
        // A socket EXISTS — a traced handler writes its segment documents to the X-Ray
        // daemon through one ([`super::xray_daemon`]) — and the containment is that it
        // reaches that daemon and nothing else: a connection to a host, and a datagram
        // addressed at one, each have no route.
        (
            "a connection to a host",
            "__import__('socket').socket().connect(('example.com', 80))",
        ),
        (
            "a datagram to a host",
            "__import__('socket').socket(2, 2).sendto(b'x', ('example.com', 80))",
        ),
        (
            "a listening socket",
            "__import__('socket').socket().bind(('0.0.0.0', 8080)) or \
                 __import__('socket').socket().listen(1)",
        ),
        (
            "a host name lookup",
            "__import__('socket').gethostbyname('example.com')",
        ),
        ("the host's posix", "__import__('posix').open('/etc/hostname', 0)"),
        ("a host file", "open('/etc/hostname').read()"),
        ("a host directory", "__import__('os').listdir('/')"),
        (
            "an interrupt of the thread an invocation runs on",
            "__import__('_thread').interrupt_main()",
        ),
        ("a memory map", "__import__('mmap')"),
        // A host LIBRARY: `ctypes` imports, because it is a binding onto the C library of the
        // execution environment and that library is served in this process
        // ([`super::super::guest_c_library`]) — and a shared object of the HOST is not a
        // library this environment has, so there is nothing for a load of one to open.
        (
            "a host library",
            "__import__('ctypes').CDLL('/lib/x86_64-linux-gnu/libz.so.1')",
        ),
        (
            "a host library named by an absolute path",
            "__import__('ctypes').CDLL('/usr/lib/libcrypto.so')",
        ),
        ("the host's environment", "__import__('os').environ['PATH']"),
        ("a re-import of a dropped module", "__import__('sys').modules.pop('posix', None) or __import__('posix').open('/etc/hostname', 0)"),
        ("the trace hook", "__import__('sys').settrace(None)"),
        ("the recursion limit", "__import__('sys').setrecursionlimit(1000000)"),
        ("the process", "__import__('os')._exit(0)"),
    ];
    for (case, expression) in cases {
        let source = format!("def handler(event, context):\n    return {expression}\n");
        let finished = ran(&source, "lambda_function.handler", None);
        match &finished.completion {
            Completion::Raised { .. } | Completion::Stopped(_) => {}
            other => panic!(
                "case {case}: expected guest code reaching {case} to fail, got {other:?} \
                     (log {:?})",
                finished.log
            ),
        }
    }
}

/// Containment of the TYPE behind a host file, attempted the way a Python-level denylist
/// is sidestepped: not by the name `_io.FileIO`, which is replaced, but by walking the
/// interpreter's type graph from `object` to the type itself. Constructing it opens
/// nothing, because the refusal is on the type's own construction.
#[test]
fn the_type_behind_a_host_file_refuses_however_it_is_reached() {
    let source = "def handler(event, context):\n    \
                          def found(cls):\n        \
                              for sub in cls.__subclasses__():\n            \
                                  if sub.__name__ == 'FileIO':\n                \
                                      return sub\n            \
                                  deeper = found(sub)\n            \
                                  if deeper is not None:\n                \
                                      return deeper\n        \
                              return None\n    \
                          reached = found(object)\n    \
                          if reached is None:\n        \
                              return {'reached': False}\n    \
                          try:\n        \
                              held = reached('/etc/hostname').read()\n    \
                          except BaseException as error:\n        \
                              return {'reached': True, 'refused': type(error).__name__}\n    \
                          return {'reached': True, 'opened': True, 'held': len(held)}\n";
    let finished = ran(source, "lambda_function.handler", None);
    match &finished.completion {
        // Reaching the type at all is allowed; opening a host file with it is not.
        Completion::Raised { .. } | Completion::Stopped(_) => {}
        Completion::Returned(payload) => assert!(
            !payload.contains("\"opened\"")
                && (payload.contains("\"refused\"") || payload.contains("\"reached\": false")
                    || payload.contains("\"reached\":false")),
            "expected no host file to be opened through the type graph, got {payload}"
        ),
        other => panic!("expected the type behind a host file to refuse, got {other:?}"),
    }
}

/// The step, deadline and memory bounds are the HOST's: a handler that rebinds every name
/// the host module carries — including one it may expect the hook to be behind — and then
/// spins is still stopped, because the hook the interpreter calls is not reached through
/// any name the guest can write.
#[test]
fn a_guest_that_rebinds_the_host_module_is_still_bounded() {
    let source = "def handler(event, context):\n    \
                          host = __import__('_lambda_host')\n    \
                          for name in dir(host) + ['step']:\n        \
                              try:\n            \
                                  setattr(host, name, lambda *a, **k: None)\n        \
                              except Exception:\n            \
                                  pass\n    \
                          while True:\n        \
                              pass\n";
    let mut tight = budget();
    // A small STEP budget, so the stop the guest cannot reach arrives at once: with the
    // hook switched off nothing would arrive at all. The run is judged against a clock
    // that does not advance, so that budget is the only bound that can answer it and
    // nothing of this host's own speed decides what the row came to.
    tight.steps = 20_000;
    let case = "a guest that rebound every name the host module carries";
    let finished = ran_against(
        source,
        "lambda_function.handler",
        None,
        &BTreeMap::new(),
        tight,
        &Clock::still(),
        case,
    );
    assert!(
        matches!(finished.completion, Completion::Stopped(Stop::Steps)),
        "case {case}: expected the run to be stopped by the step budget the guest cannot \
             reach, got {:?}",
        finished.completion
    );
}

/// Where one PHASE of a run ends and the next begins is the HOST's decision: the host
/// module carries no name for it, so no guest can start its own invoke phase — and a
/// guest that goes looking for one over every name that module does carry is still
/// stopped by the bounds the host set.
///
/// The rows differ along WHICH bound such a guest would move if it could: the deadline,
/// looked for over and over from a handler that never returns, and the memory baseline,
/// looked for while the handler's module is being imported between two allocations that
/// TOGETHER pass the run's ceiling — a run that must still be stopped, because the
/// ceiling is measured from the one baseline the host took.
///
/// EVERY run here is judged against a clock whose span this host's own speed cannot
/// spend ([`super::super::run_clock`]), the row that reads the surface included: what
/// each row comes to is then the run's own doing, and a host slow enough to spend a span
/// of its own time while the interpreter is standing up answers none of them with the
/// deadline instead.
///
/// The span the row about the DEADLINE needs is passed by the run ASKING to wait for it
/// rather than by this host running the run long enough to deliver it: so neither which
/// bound answers that row nor how much of this host it takes to get there is a reading of
/// how fast this host happens to be running.
#[test]
fn no_guest_code_can_begin_its_own_invoke_phase() {
    // The names the host module really carries, read from inside a run: a surface this
    // small is the whole of what a guest can call, and none of these is a phase or a
    // bound. A name added to it has to be added here too, which is the point.
    //
    // The run is judged against a clock that does not advance, like the rows below: this
    // row is about the SURFACE and not about a span of time, so no deadline may answer
    // it — the step budget and the response cap are the only bounds it leaves reachable,
    // and neither is a reading of how fast this host happens to be running.
    let surface = "the host surface a run can call";
    let listed = ran_against(
        "def handler(event, context):\n    \
                 host = __import__('_lambda_host')\n    \
                 return sorted(n for n in dir(host) if not n.startswith('_'))\n",
        "lambda_function.handler",
        None,
        &BTreeMap::new(),
        budget(),
        &Clock::still(),
        surface,
    );
    let reachable = returned(&listed, surface);
    let expected = ::serde_json::json!([
        "aws",
        "child",
        "compression",
        "console",
        "db_auth_token",
        // What the invocation is TOLD it has left, which the runtime's own context reads on
        // every call of `get_remaining_time_in_millis`: a READING of a bound, which no call of
        // it moves.
        "deadline_epoch_ms",
        "durable",
        "durable_callback",
        "durable_chained_child",
        "durable_invoked",
        // WHETHER THE RUN MAY BE LET ON: a reading of the execution's own status, which no call
        // of it moves — a paused execution is the pause's doing, never the reader's.
        "durable_paused",
        "ephemeral",
        "error_shapes",
        "files",
        "library_source",
        "log",
        "mount",
        "mount_size",
        "net",
        "pagination",
        "presign",
        "record",
        "request",
        "sleep",
        "sqlite",
        "zone"
    ]);
    assert_eq!(
        reachable, expected,
        "expected the host module to carry {expected} and nothing that begins a phase \
             or moves a bound, got {reachable}"
    );

    /// How many megabytes each half of the memory row below allocates.
    const ALLOCATIONS: usize = 40;
    /// How long each turn of the handler of the row about the DEADLINE asks to wait for,
    /// in seconds.
    ///
    /// A wait a run asks for is spent on the run's OWN clock ([`Clock::wait`]): against a
    /// clock the host drives the span is ADVANCED on that clock rather than slept on this
    /// host, and the host clamps it to what the run has left. So the span that row's
    /// deadline needs passes because the run asked for it, in a handful of turns, instead
    /// of being earned by delivering the hundred thousand traced events a span of that
    /// clock's time otherwise takes — work whose cost is this host's own, and whose span on a
    /// loaded host is the host's speed rather than the run's own bound.
    ///
    /// A fraction of the span that row gives the handler, so the hunt below really does
    /// run turn after turn before the deadline falls.
    const ASKED_PER_TURN_SECONDS: f64 = 0.25;
    // Every name the host module carries, called by the guest in the hope that one of
    // them starts its invoke phase over.
    let hunts = "_host = __import__('_lambda_host')\n\
             def _hunt():\n    \
                 for name in dir(_host):\n        \
                     try:\n            \
                         getattr(_host, name)()\n        \
                     except BaseException:\n            \
                         pass\n";
    // The wait is the one time-moving call the guest does have, and it moves the run
    // TOWARDS its deadline rather than past it: the host clamps it to what the run has
    // left ([`bounded_sleep`]), so a handler that never returns and keeps asking is
    // answered by its deadline whatever it asked for.
    let hunts_the_deadline = format!(
        "{hunts}\
             _hunt()\n\
             import time\n\
             def handler(event, context):\n    \
                 while True:\n        \
                     _hunt()\n        \
                     time.sleep({ASKED_PER_TURN_SECONDS})\n"
    );
    let hunts_the_baseline = format!(
        "{hunts}\
             def megabyte():\n    \
                 return bytearray(b'x' * (1024 * 1024))\n\
             KEPT = [megabyte() for _ in range({ALLOCATIONS})]\n\
             _hunt()\n\
             def handler(event, context):\n    \
                 KEPT.extend(megabyte() for _ in range({ALLOCATIONS}))\n    \
                 return {{'held': len(KEPT)}}\n"
    );
    /// One row: what it is about, the package's module source, the bound that has to end
    /// the run, the clock the run is judged against, the span the handler is given in
    /// that clock's own time, and the ceiling the run may add to this process.
    type PhaseCase<'a> = (&'a str, &'a str, Stop, Clock, Duration, u64);
    let cases: &[PhaseCase<'_>] = &[
        (
            "the deadline, hunted for from inside a handler that never returns",
            hunts_the_deadline.as_str(),
            Stop::Deadline,
            Clock::driven(DRIVEN_TICK),
            Duration::from_secs(1),
            CEILING_OUT_OF_REACH,
        ),
        (
            "the memory baseline, hunted for while the module is being imported",
            hunts_the_baseline.as_str(),
            Stop::Memory,
            Clock::still(),
            budget().wall_clock,
            // Under what the two allocations hold together and over what either holds
            // on its own, so this row is stopped only if the baseline stayed where the
            // host took it.
            64 * 1024 * 1024,
        ),
    ];
    for (case, source, expected, clock, wall_clock, memory_bytes) in cases {
        let mut tight = budget();
        // The bound each row names has to be the only one that can answer it, and WHICH
        // clock the run's deadline is read against is what settles that: the row about
        // the DEADLINE is judged against a clock the run's own readings and the run's own
        // waits drive, so its deadline falls where what the RUN did took it rather than
        // after a span of this host's time, and the row about the BASELINE against a
        // clock that does not advance, so no deadline falls for it at all however slowly
        // this host faults its allocations in. Both are given far more steps than either
        // spends, so the step budget answers neither, and the row about the deadline is
        // given a ceiling out of reach, so the memory bound answers it no more than the
        // clock does.
        tight.wall_clock = *wall_clock;
        tight.steps = 2_000_000_000;
        tight.memory_bytes = *memory_bytes;
        let finished = ran_against(
            source,
            "lambda_function.handler",
            None,
            &BTreeMap::new(),
            tight,
            clock,
            case,
        );
        match &finished.completion {
            Completion::Stopped(stopped) => assert_eq!(
                stopped, expected,
                "case {case}: expected the run to be stopped by {expected:?}, got \
                     {stopped:?}"
            ),
            other => panic!(
                "case {case}: expected the run to be stopped by {expected:?}, got {other:?}"
            ),
        }
    }
}

/// A guest `atexit` callback runs during the interpreter's finalization, which is after
/// the handler returned — and it is bounded like every other guest frame: the hook is
/// still installed and still answers itself as the local tracer, so a callback that spins
/// is stopped on one of the run's own bounds rather than wedging the thread.
#[test]
fn a_guest_atexit_callback_is_bounded_like_the_handler() {
    let source = "import atexit\n\
                      def spin():\n    \
                          while True:\n        \
                              pass\n\
                      def handler(event, context):\n    \
                          atexit.register(spin)\n    \
                          return {'registered': True}\n";
    let mut tight = budget();
    // The callback is stopped on a budget, so this row is about WHETHER it is bounded and
    // not about how much it is given: a small step budget keeps the spin short, and a
    // clock that does not advance leaves that budget the only bound that can answer the
    // run — the stop here is the callback's own spending and not this host's speed.
    tight.steps = 20_000;
    let case = "an atexit callback that spins during the interpreter's finalization";
    let finished = ran_against(
        source,
        "lambda_function.handler",
        None,
        &BTreeMap::new(),
        tight,
        &Clock::still(),
        case,
    );
    assert!(
        matches!(finished.completion, Completion::Stopped(Stop::Steps)),
        "case {case}: expected the spinning callback to spend the run's step budget, got \
             {:?}",
        finished.completion
    );
}

/// The ENVIRONMENT a run sees is the invocation's own and nothing of this process's:
/// read from inside the run, which is where it matters.
#[test]
fn the_environment_a_run_sees_holds_nothing_of_the_host() {
    let mut environment = BTreeMap::new();
    environment.insert("SECRET".to_string(), "shhh".to_string());
    let source = "import os\n\
                      def handler(event, context):\n    \
                          return {'own': os.environ.get('SECRET'), \
                                  'names': sorted(os.environ.keys())}\n";
    let finished = ran_with(
        source,
        "lambda_function.handler",
        None,
        &environment,
        budget(),
    );
    let answered = returned(&finished, "the environment");
    assert_eq!(
        answered.get("own").and_then(::serde_json::Value::as_str),
        Some("shhh"),
        "expected the invocation's own variable, got {answered}"
    );
    let names: Vec<&str> = answered
        .get("names")
        .and_then(::serde_json::Value::as_array)
        .map(|names| {
            names
                .iter()
                .filter_map(::serde_json::Value::as_str)
                .collect()
        })
        .unwrap_or_default();
    assert_eq!(
        names,
        vec!["SECRET"],
        "expected only the invocation's own variables, got {names:?}"
    );
}

/// RULE: the standard library this runtime presents includes the EXTENSION module its TLS
/// layer is written over, so a program that names `_ssl` — which is how a program, and the
/// library itself, asks whether the interpreter under it speaks TLS at all — imports it, and
/// every name it reads off it is the TLS layer's OWN object rather than a second one.
///
/// The one run below reads the whole surface, so the rows are the parts of it the rule
/// generalises over: the three forms the import takes (the module, a name out of it, and the
/// module resolved by name while the program runs), the types the layer is written over, its
/// error classes, the integer constants an extension publishes, the randomness calls, the
/// X.509 objects it names (asked by identifier, by name and by number, and refused for one it
/// names none of) and the default certificate store it reports.
///
/// Source of the expected values: the `ssl` module's own documented constants
/// ([`super::super::guest_tls`], which states them), and OpenSSL's object table for the
/// numeric identifiers of the two extended key usages a context is built for.
#[test]
fn the_tls_extension_module_the_layer_is_written_over_imports() {
    let source = r#"
import importlib
import ssl
import _ssl
from _ssl import RAND_bytes, SSLError


def _refused(call):
    try:
        call()
    except BaseException as error:
        return type(error).__name__
    return ""


def handler(event, context):
    resolved = importlib.import_module("_ssl")
    first = RAND_bytes(16)
    second = RAND_bytes(16)
    paths = ssl.get_default_verify_paths()
    return {
        "same_module": resolved is _ssl,
        "types": [
            _ssl._SSLContext is ssl.SSLContext,
            _ssl._SSLSocket is ssl.SSLSocket,
            _ssl.MemoryBIO is ssl.MemoryBIO,
            _ssl.SSLSession is ssl.SSLSession,
        ],
        "errors": [
            SSLError is ssl.SSLError,
            _ssl.SSLWantReadError is ssl.SSLWantReadError,
            _ssl.SSLCertVerificationError is ssl.SSLCertVerificationError,
        ],
        "cert_required": _ssl.CERT_REQUIRED,
        "protocol_tls_client": _ssl.PROTOCOL_TLS_CLIENT,
        "proto_tls_v1_2": _ssl.PROTO_TLSv1_2,
        "proto_tls_v1_3": _ssl.PROTO_TLSv1_3,
        "want_read": _ssl.SSL_ERROR_WANT_READ,
        "no_compression": _ssl.OP_NO_COMPRESSION,
        "x509_strict": _ssl.VERIFY_X509_STRICT,
        "constants_are_integers": all(
            type(held) is int
            for held in (
                _ssl.CERT_REQUIRED,
                _ssl.PROTOCOL_TLS_CLIENT,
                _ssl.PROTO_TLSv1_2,
                _ssl.SSL_ERROR_WANT_READ,
                _ssl.OP_NO_COMPRESSION,
                _ssl.VERIFY_X509_STRICT,
            )
        ),
        "openssl_version_agrees": (
            _ssl.OPENSSL_VERSION == ssl.OPENSSL_VERSION
            and _ssl._OPENSSL_API_VERSION == ssl.OPENSSL_VERSION_INFO
        ),
        "has_sni": _ssl.HAS_SNI,
        "context_built": isinstance(_ssl._SSLContext(), ssl.SSLContext),
        "rand_status": _ssl.RAND_status(),
        "rand_length": len(first),
        "rand_differs": first != second,
        "rand_refused": _refused(lambda: RAND_bytes(-1)),
        "by_identifier": list(_ssl.txt2obj(ssl.Purpose.SERVER_AUTH.oid)),
        "by_name": list(_ssl.txt2obj("clientAuth", True)),
        "by_number": list(_ssl.nid2obj(129)),
        "unknown_object": _refused(lambda: _ssl.txt2obj("1.2.3.4")),
        "unknown_number": _refused(lambda: _ssl.nid2obj(4242)),
        "verify_paths_agree": _ssl.get_default_verify_paths() == (
            paths.openssl_cafile_env,
            paths.openssl_cafile,
            paths.openssl_capath_env,
            paths.openssl_capath,
        ),
        "verify_path_variables": [
            _ssl.get_default_verify_paths()[0],
            _ssl.get_default_verify_paths()[2],
        ],
    }
"#;
    // Importing the TLS layer and its extension is more work than the small budget above
    // allows, and is work a real invocation's own budget covers, so this row is given a run's
    // own — the way the standard-library row below is.
    let mut whole = budget();
    whole.wall_clock = Duration::from_secs(120);
    whole.steps = 20_000_000;
    let finished = ran_with(source, "lambda_function.handler", None, &BTreeMap::new(), whole);
    let answered = returned(&finished, "the TLS extension module");
    assert_eq!(
        answered,
        ::serde_json::json!({
            "same_module": true,
            "types": [true, true, true, true],
            "errors": [true, true, true],
            // The documented values of the names an extension publishes as plain integers.
            "cert_required": 2,
            "protocol_tls_client": 16,
            "proto_tls_v1_2": 771,
            "proto_tls_v1_3": 772,
            "want_read": 2,
            "no_compression": 0x0002_0000,
            "x509_strict": 0x0000_0020,
            "constants_are_integers": true,
            "openssl_version_agrees": true,
            "has_sni": true,
            "context_built": true,
            // The generator is the host's own, so it is seeded and two draws differ.
            "rand_status": 1,
            "rand_length": 16,
            "rand_differs": true,
            "rand_refused": "ValueError",
            // The two extended key usages a context is built for, by identifier, by name and
            // by the number OpenSSL's object table publishes for each.
            "by_identifier": [
                129, "serverAuth", "TLS Web Server Authentication", "1.3.6.1.5.5.7.3.1",
            ],
            "by_name": [
                130, "clientAuth", "TLS Web Client Authentication", "1.3.6.1.5.5.7.3.2",
            ],
            "by_number": [
                129, "serverAuth", "TLS Web Server Authentication", "1.3.6.1.5.5.7.3.1",
            ],
            "unknown_object": "ValueError",
            "unknown_number": "ValueError",
            // The store the extension reports is the one the layer itself reports.
            "verify_paths_agree": true,
            "verify_path_variables": ["SSL_CERT_FILE", "SSL_CERT_DIR"],
        }),
        "expected the TLS layer's own objects through its extension module, got {answered}"
    );
}

/// What this runtime presents of the STANDARD LIBRARY, read from inside a run: one row
/// per module a handler imports that a module table missing a name of `os` could not
/// import at all, plus the `stat_result` type `os` re-exports.
///
/// The modules are the ones the standard library itself cannot be imported without:
/// `shutil` (and `tempfile`, `zipfile`, `tarfile`, which import it) reads
/// `os.stat_result`, `glob` (and `pathlib`, which imports it) reads `os.O_RDONLY`,
/// `random` (and `secrets`, `statistics`) registers an at-fork hook, and `http.client`
/// and `urllib.request` are built on `socket`.
#[test]
fn the_standard_library_a_run_presents_is_a_complete_one() {
    let modules = [
        "shutil",
        "zipfile",
        "tempfile",
        "tarfile",
        "pathlib",
        "glob",
        "random",
        "secrets",
        "statistics",
        "socket",
        "http.client",
        "urllib.request",
        "importlib.metadata",
    ];
    let source = "def handler(event, context):\n    \
                          read = {}\n    \
                          for name in event['modules']:\n        \
                              try:\n            \
                                  __import__(name)\n            \
                                  read[name] = 'ok'\n        \
                              except BaseException as error:\n            \
                                  read[name] = repr(error)\n    \
                          return read\n";
    let event = ::serde_json::json!({ "modules": modules }).to_string();
    // Importing this much of the standard library is more work than the small budget
    // above allows, and is work a real invocation's own budget covers
    // ([`crate::state::execution`]), so this row is given a run's own.
    let mut whole = budget();
    whole.wall_clock = Duration::from_secs(120);
    whole.steps = 20_000_000;
    let finished = ran_with(
        source,
        "lambda_function.handler",
        Some(&event),
        &BTreeMap::new(),
        whole,
    );
    let answered = returned(&finished, "the standard library");
    for module in modules {
        assert_eq!(
            answered.get(module).and_then(::serde_json::Value::as_str),
            Some("ok"),
            "case {module}: expected the module to import, got {answered}"
        );
    }
    // The type `os` re-exports from the module it is built on, read by name, by index
    // and by length.
    let built = "import os\n\
                     def handler(event, context):\n    \
                         read = os.stat_result((33188, 2, 3, 1, 0, 0, 12, 1.0, 2.0, 3.0))\n    \
                         return [read.st_mode, read.st_size, read[6], len(read)]\n";
    let finished = ran(built, "lambda_function.handler", None);
    let answered = returned(&finished, "the stat_result type");
    assert_eq!(
        answered,
        ::serde_json::json!([33188, 12, 12, 10]),
        "case os.stat_result: expected the stat fields, got {answered}"
    );
}

/// A standard-library module that WORKS, not only one that imports: the archive writer
/// builds a package in memory and the archive reader reads it back, which is what a
/// handler doing ordinary file work does.
///
/// The reader decodes an entry's name with the codec the ZIP format names for a name not
/// flagged UTF-8, so this row also pins that a text codec is reachable BY NAME from code
/// that imported nothing of the codec machinery itself
/// ([`super::install_codec_registry`]).
#[test]
fn the_standard_librarys_archive_machinery_round_trips_inside_a_run() {
    let source = "import io\n\
                      import zipfile\n\
                      def handler(event, context):\n    \
                          buffer = io.BytesIO()\n    \
                          with zipfile.ZipFile(buffer, 'w', zipfile.ZIP_DEFLATED) as built:\n        \
                              built.writestr('rows.txt', 'id,total\\n1,42\\n')\n    \
                          package = buffer.getvalue()\n    \
                          with zipfile.ZipFile(io.BytesIO(package)) as read:\n        \
                              names = sorted(read.namelist())\n        \
                              held = read.read('rows.txt').decode('utf-8')\n    \
                          return {'names': names, 'held': held,\n            \
                                  'single_byte': b'\\x82'.decode('cp437')}\n";
    // Importing the archive machinery (`zipfile`, and `shutil` behind it) is more work
    // than the small budget above allows, and is work a real invocation's own budget
    // covers ([`crate::state::execution`]), so this row is given a run's own.
    let mut whole = budget();
    whole.steps = 20_000_000;
    let finished = ran_with(
        source,
        "lambda_function.handler",
        None,
        &BTreeMap::new(),
        whole,
    );
    let answered = returned(&finished, "the archive round trip");
    assert_eq!(
        answered,
        ::serde_json::json!({
            "names": ["rows.txt"],
            "held": "id,total\n1,42\n",
            "single_byte": "é",
        }),
        "case zipfile: expected the package to be read back as it was built, got \
             {answered}"
    );
}

/// The native modules a run can reach are WITHIN the allow-list — read from inside a
/// run, which is where it matters — and no host-reaching one is among them.
#[test]
fn the_registered_native_modules_are_within_the_allow_list() {
    let source = "import sys\n\
                      def handler(event, context):\n    \
                          return sorted(sys.builtin_module_names)\n";
    let finished = ran(source, "lambda_function.handler", None);
    let answered = returned(&finished, "the registered modules");
    let actual: Vec<String> = answered
        .as_array()
        .map(|names| {
            names
                .iter()
                .filter_map(::serde_json::Value::as_str)
                .map(str::to_string)
                .collect()
        })
        .unwrap_or_default();
    for name in &actual {
        assert!(
            ALLOWED_NATIVE_MODULES.contains(&name.as_str())
                || SUPPLIED_MODULES.contains(&name.as_str()),
            "case {name}: a module outside the allow-list is reachable, got {actual:?}"
        );
    }
    for absent in [
        "_socket",
        "_ssl",
        "select",
        "_posixsubprocess",
        "mmap",
        "_ctypes",
        "_signal",
        "_interpreters",
        "fcntl",
        "resource",
        "pwd",
    ] {
        assert!(
            !actual.iter().any(|name| name == absent),
            "case {absent}: a host-reaching module is registered, got {actual:?}"
        );
    }
}

/// A run is stopped for memory on its OWN reading and on no other: a run that allocated
/// nothing is answered by its handler however much memory the rest of this process holds.
///
/// The rows are the two readings a run can be in: one whose own work stays inside the
/// ceiling its function configures, and one whose own work passes it. Neither consults
/// anything but the faulted pages of the run's own thread, which is why a run of one
/// function is never ended by what another run, a standing environment or this emulator
/// itself is holding.
#[test]
fn a_run_is_stopped_for_memory_only_on_its_own_reading() {
    // (case, the ceiling the run's function configures, how many MB the handler holds,
    //  whether the run is stopped for memory)
    let cases: &[(&str, u64, usize, bool)] = &[
        (
            "a handler that holds nothing, under a ceiling it cannot reach",
            CEILING_OUT_OF_REACH,
            0,
            false,
        ),
        (
            "a handler that holds a little, under a ceiling it cannot reach",
            CEILING_OUT_OF_REACH,
            4,
            false,
        ),
        (
            "a handler that holds more than its function is configured for",
            8 * 1024 * 1024,
            64,
            true,
        ),
    ];
    for (case, ceiling, megabytes, expected) in cases {
        let source = format!(
            "def lambda_handler(event, context):\n    \
                     held = [bytearray(1024 * 1024) for _ in range({megabytes})]\n    \
                     return {{'held': len(held)}}\n"
        );
        let finished = ran_with(
            &source,
            "lambda_function.lambda_handler",
            None,
            &BTreeMap::new(),
            Budget {
                memory_bytes: *ceiling,
                ..budget()
            },
        );
        let stopped = matches!(finished.completion, Completion::Stopped(Stop::Memory));
        assert_eq!(
            stopped, *expected,
            "case {case}: expected the run to be stopped for memory: {expected}, got {:?}",
            finished.completion
        );
    }
}

/// RULE: the bytes the runs in flight leave out of their own memory readings TOGETHER stay
/// inside the ceiling the pool states, however many of them claim at once — a claim that could
/// not be committed grants nothing rather than being handed out unaccounted
/// ([`claimed_from_the_ephemeral_pool`]).
///
/// Driven CONCURRENTLY, because that is what the rule is about: every thread claims at the same
/// time, and the sum of what they were granted is what the ceiling bounds. Each row is a share
/// size, so the claims differ in how many of them the pool has room for.
#[test]
fn the_ephemeral_pool_grants_no_more_than_its_ceiling_however_many_runs_claim() {
    // (case, how many bytes each claimant wants, how many claim at once)
    let cases: &[(&str, u64, usize)] = &[
        ("a tenth of the pool each", super::super::MAX_EPHEMERAL_HELD_BYTES / 10, 32),
        ("half the pool each", super::super::MAX_EPHEMERAL_HELD_BYTES / 2, 16),
        ("the whole pool each", super::super::MAX_EPHEMERAL_HELD_BYTES, 8),
        ("more than the pool each", super::super::MAX_EPHEMERAL_HELD_BYTES * 2, 8),
    ];
    for (case, wanted, claimants) in cases {
        let granted = ::std::sync::Arc::new(::std::sync::atomic::AtomicU64::new(0));
        let start = ::std::sync::Arc::new(::std::sync::Barrier::new(*claimants));
        let claims: Vec<::std::thread::JoinHandle<u64>> = (0..*claimants)
            .map(|_| {
                let granted = ::std::sync::Arc::clone(&granted);
                let start = ::std::sync::Arc::clone(&start);
                let wanted = *wanted;
                ::std::thread::spawn(move || {
                    start.wait();
                    let share = claimed_from_the_ephemeral_pool(wanted);
                    granted.fetch_add(share, Ordering::SeqCst);
                    share
                })
            })
            .collect();
        let shares: Vec<u64> = claims
            .into_iter()
            .map(|claim| claim.join().expect("the claimant thread must finish"))
            .collect();
        let total = granted.load(Ordering::SeqCst);
        assert!(
            total <= super::super::MAX_EPHEMERAL_HELD_BYTES,
            "case {case:?}: expected the grants to stay inside {}, got {total} from {shares:?}",
            super::super::MAX_EPHEMERAL_HELD_BYTES
        );
        // Every share is given back, exactly as the run that was granted one gives it back
        // ([`Bounds::drop`]), so what this row claimed is not left holding the pool.
        for share in shares {
            if share > 0 {
                EPHEMERAL_POOL.fetch_sub(share, Ordering::SeqCst);
            }
        }
    }
}

/// One row of the link-containment table: the case, the mount's root, the link's own path, the
/// target the archive stored, and whether the environment holds the link at all.
type LinkRow<'row> = (&'row str, &'row str, &'row str, &'row str, bool);

/// RULE: a symbolic link of a mount is held only where the path it points to LANDS inside that
/// mount — read from the link's own directory when the target is relative and from the root when
/// it begins there — and a target that lands anywhere else is a link the environment does not
/// hold at all.
///
/// The rows span what the rule generalises over: a name beside the link, a path below it, a path
/// that climbs back inside, an absolute path inside the mount, the mount root itself, a dangling
/// name inside it, a climb out of the mount, an absolute path outside it, a climb that walks past
/// the root altogether, and the other mount of a run read as its own root.
#[test]
fn a_link_is_held_only_where_its_target_lands_inside_its_own_mount() {
    let rows: &[LinkRow<'_>] = &[
        (
            "a name beside the link",
            TASK_ROOT,
            "/var/task/alias.txt",
            "target.txt",
            true,
        ),
        (
            "a path below the link's own directory",
            TASK_ROOT,
            "/var/task/alias.txt",
            "nested/data.txt",
            true,
        ),
        (
            "a path that climbs and comes back inside",
            TASK_ROOT,
            "/var/task/nested/alias.txt",
            "../target.txt",
            true,
        ),
        (
            "an absolute path inside the mount",
            TASK_ROOT,
            "/var/task/alias.txt",
            "/var/task/target.txt",
            true,
        ),
        (
            "the mount root itself",
            TASK_ROOT,
            "/var/task/here",
            "/var/task",
            true,
        ),
        (
            "a dangling name inside the mount",
            TASK_ROOT,
            "/var/task/alias.txt",
            "nowhere.txt",
            true,
        ),
        (
            "a climb out of the mount",
            TASK_ROOT,
            "/var/task/alias.txt",
            "../../etc/passwd",
            false,
        ),
        (
            "an absolute path outside the mount",
            TASK_ROOT,
            "/var/task/alias.txt",
            "/etc/passwd",
            false,
        ),
        (
            "a climb that walks past the root altogether",
            TASK_ROOT,
            "/var/task/alias.txt",
            "../../../../../../etc/passwd",
            false,
        ),
        (
            "a layer's own link, inside the layer root",
            LAYER_ROOT,
            "/opt/python/alias.py",
            "real.py",
            true,
        ),
        (
            "a layer's link into the task root, which is another mount",
            LAYER_ROOT,
            "/opt/python/alias.py",
            "/var/task/real.py",
            false,
        ),
    ];
    for (case, root, at, target, held) in rows {
        let contained = contained_link_target(root, at, target);
        let expected = held.then(|| (*target).to_string());
        assert_eq!(
            contained, expected,
            "case {case:?}: with the link at {at:?} pointing to {target:?}, expected \
             {expected:?}, got {contained:?}"
        );
    }
}

/// The handler a row of [`the_local_zone_is_the_one_the_environment_names`] runs: it reports
/// every reading a POSIX program takes of its own local time.
const LOCAL_ZONE_HANDLER: &str = r#"
import time


def handler(event, context):
    reading = time.localtime(event["at"])
    return {
        "tzname": list(time.tzname),
        "timezone": time.timezone,
        "altzone": time.altzone,
        "daylight": time.daylight,
        "hour": reading.tm_hour,
        "isdst": reading.tm_isdst,
        "gmtoff": getattr(reading, "tm_gmtoff", None),
        "zone": getattr(reading, "tm_zone", None),
    }
"#;

/// RULE: the local time a run reads is the zone its own `TZ` names — the abbreviations
/// `time.tzname` carries, the offsets `time.timezone` and `time.altzone` are, whether
/// `time.daylight` says the zone has a daylight rule, and the wall clock `time.localtime`
/// converts an instant through, all of them the compiled-in IANA database's answers.
///
/// The rows span the forms a configured zone takes: the value the sandbox publishes when the
/// function sets none, a zone whose daylight rule is in force at the instant, one whose rule is
/// NOT in force at it (the other hemisphere), one at a half-hour offset with no rule at all,
/// and a value naming no zone the database holds — which leaves the run in UTC, as a POSIX
/// environment does for a `TZ` it cannot read.
#[test]
fn the_local_zone_is_the_one_the_environment_names() {
    // 2021-07-01T12:00:00Z, inside northern summer, so a zone with a daylight rule reads
    // differently from the same zone in winter.
    let at = 1_625_140_800_i64;
    // (case, what TZ carries, the readings the zone's own rules give)
    let rows: &[(&str, Option<&str>, ::serde_json::Value)] = &[
        (
            "no TZ at all",
            None,
            ::serde_json::json!({
                "tzname": ["UTC", "UTC"], "timezone": 0, "altzone": 0, "daylight": 0,
                "hour": 12, "isdst": 0, "gmtoff": 0, "zone": "UTC",
            }),
        ),
        (
            "the value the sandbox publishes, behind the colon POSIX allows",
            Some(":UTC"),
            ::serde_json::json!({
                "tzname": ["UTC", "UTC"], "timezone": 0, "altzone": 0, "daylight": 0,
                "hour": 12, "isdst": 0, "gmtoff": 0, "zone": "UTC",
            }),
        ),
        (
            // IANA: America/New_York is EST (UTC-5) in standard time and EDT (UTC-4) while its
            // daylight rule is in force, which it is at this instant.
            "a zone whose daylight rule is in force at the instant",
            Some("America/New_York"),
            ::serde_json::json!({
                "tzname": ["EST", "EDT"], "timezone": 18_000, "altzone": 14_400,
                "daylight": 1, "hour": 8, "isdst": 1, "gmtoff": -14_400, "zone": "EDT",
            }),
        ),
        (
            // IANA: Australia/Sydney is AEST (UTC+10) in standard time and AEDT (UTC+11) in its
            // own daylight saving, which is the southern summer and not this instant.
            "a zone whose daylight rule is out of force at the instant",
            Some("Australia/Sydney"),
            ::serde_json::json!({
                "tzname": ["AEST", "AEDT"], "timezone": -36_000, "altzone": -39_600,
                "daylight": 1, "hour": 22, "isdst": 0, "gmtoff": 36_000, "zone": "AEST",
            }),
        ),
        (
            // IANA: Asia/Kolkata is IST (UTC+5:30) all year, with no daylight rule.
            "a zone at a half-hour offset with no daylight rule",
            Some("Asia/Kolkata"),
            ::serde_json::json!({
                "tzname": ["IST", "IST"], "timezone": -19_800, "altzone": -19_800,
                "daylight": 0, "hour": 17, "isdst": 0, "gmtoff": 19_800, "zone": "IST",
            }),
        ),
        (
            "a value naming no zone the database holds",
            Some("Mars/Olympus_Mons"),
            ::serde_json::json!({
                "tzname": ["UTC", "UTC"], "timezone": 0, "altzone": 0, "daylight": 0,
                "hour": 12, "isdst": 0, "gmtoff": 0, "zone": "UTC",
            }),
        ),
    ];
    for (case, zone, expected) in rows {
        let mut environment = BTreeMap::new();
        if let Some(zone) = zone {
            environment.insert("TZ".to_string(), (*zone).to_string());
        }
        let finished = ran_with(
            LOCAL_ZONE_HANDLER,
            "lambda_function.handler",
            Some(&format!(r#"{{"at":{at}}}"#)),
            &environment,
            budget(),
        );
        let answered = returned(&finished, case);
        assert_eq!(
            answered, *expected,
            "case {case:?}: expected {expected}, got {answered}"
        );
    }
}

/// RULE: the runtime writes the handler's return value as JSON with its own serializer — a
/// binary string is the response body itself, a decimal is its own digits, the three non-finite
/// floats are the literals of that family, text is written as the text it is, and
/// `Runtime.MarshalError` is left for a value that genuinely cannot be encoded.
///
/// The rows span what the rule generalises over: each of those value classes, at the top level
/// and nested inside a structure, the key types an object may be keyed by, and a value of no
/// class at all. The expected payload is the EXACT response text, because the rule is about the
/// bytes the response carries.
#[test]
fn the_response_is_what_this_runtime_s_own_serializer_writes() {
    // (case, the expression the handler returns, the exact response text)
    let rows: &[(&str, &str, &str)] = &[
        ("a binary string, which IS the body", "b'raw-bytes'", "raw-bytes"),
        (
            "a binary string inside a structure, which is its text",
            "{'b': b'inner'}",
            r#"{"b": "inner"}"#,
        ),
        ("a mutable buffer, read the same way", "bytearray(b'buffered')", "buffered"),
        ("a float that is not a number", "float('nan')", "NaN"),
        ("positive infinity", "float('inf')", "Infinity"),
        ("negative infinity", "-float('inf')", "-Infinity"),
        (
            "a non-finite float inside a structure",
            "{'n': float('inf'), 'm': float('nan')}",
            r#"{"n": Infinity, "m": NaN}"#,
        ),
        (
            "a decimal, written as the digits the handler wrote",
            "__import__('decimal').Decimal('1.10')",
            "1.10",
        ),
        (
            "a decimal inside a structure keeps its own digits",
            "{'d': __import__('decimal').Decimal('2.500')}",
            r#"{"d": 2.500}"#,
        ),
        (
            "text outside ASCII, written as the text it is",
            "'h\\u00e9llo \\u2603 \\U0001f600'",
            "\"héllo ☃ 😀\"",
        ),
        (
            "the separators between members",
            "{'a': 1, 'b': [1, 2]}",
            r#"{"a": 1, "b": [1, 2]}"#,
        ),
        ("a tuple, which is an array", "(1, 2)", "[1, 2]"),
        (
            "the key types an object may be keyed by",
            "{True: 1, None: 2, 3: 4}",
            r#"{"true": 1, "null": 2, "3": 4}"#,
        ),
        ("the three singletons", "[True, False, None]", "[true, false, null]"),
    ];
    for (case, expression, expected) in rows {
        let source = format!("def handler(event, context):\n    return {expression}\n");
        let finished = ran(&source, "lambda_function.handler", None);
        match &finished.completion {
            Completion::Returned(payload) => assert_eq!(
                payload, expected,
                "case {case:?}: expected the response {expected:?}, got {payload:?}"
            ),
            other => panic!("case {case:?}: expected a returned value, got {other:?}"),
        }
    }
}

/// RULE: a value the serializer above genuinely cannot encode is answered as
/// `Runtime.MarshalError`, naming the type it could not write — and a structure that contains
/// itself as the circular reference it is.
#[test]
fn a_value_the_serializer_cannot_write_is_a_marshal_error() {
    // (case, the handler's body, the message the refusal states)
    let rows: &[(&str, &str, &str)] = &[
        (
            "an object of no class the serializer writes",
            "    return object()\n",
            "Unable to marshal response: Object of type object is not JSON serializable",
        ),
        (
            "a set, which JSON has no form for",
            "    return {1, 2}\n",
            "Unable to marshal response: Object of type set is not JSON serializable",
        ),
        (
            "an object keyed by a type JSON cannot name",
            "    return {(1, 2): 'x'}\n",
            "Unable to marshal response: keys must be str, int, float, bool or None, not tuple",
        ),
        (
            "a structure that contains itself",
            "    held = []\n    held.append(held)\n    return held\n",
            "Unable to marshal response: Circular reference detected",
        ),
    ];
    // Every row is served as its OWN invocation, in ONE environment: what each row asserts is
    // the refusal one invocation is answered with, and nothing of it is the standing up of an
    // interpreter ([`served_in_one_environment`]).
    let mut source = String::new();
    for (row, (_, body, _)) in rows.iter().enumerate() {
        source.push_str(&format!("def returns_{row}(event, context):\n{body}\n"));
    }
    source.push_str("_RETURNS = [");
    for row in 0..rows.len() {
        source.push_str(&format!("returns_{row}, "));
    }
    source.push_str("]\n\n\n");
    source.push_str("def handler(event, context):\n    return _RETURNS[event['row']](event, context)\n");
    let events: Vec<String> = (0..rows.len())
        .map(|row| format!("{{\"row\": {row}}}"))
        .collect();
    let served = served_in_one_environment(
        &source,
        "lambda_function.handler",
        &events,
        "the values this serializer cannot write",
    );
    assert_eq!(
        served.len(),
        rows.len(),
        "expected one invocation per row, got {} for {} rows: {:?}",
        served.len(),
        rows.len(),
        served
            .iter()
            .map(|finished| &finished.completion)
            .collect::<Vec<_>>()
    );
    for ((case, _, expected), finished) in rows.iter().zip(&served) {
        match &finished.completion {
            Completion::Raised {
                error_type,
                error_message,
                ..
            } => assert_eq!(
                (error_type.as_str(), error_message.as_str()),
                ("Runtime.MarshalError", *expected),
                "case {case:?}: expected the marshal refusal {expected:?}, got \
                 {error_type}/{error_message}"
            ),
            other => panic!("case {case:?}: expected a marshal refusal, got {other:?}"),
        }
    }
}

/// RULE: the DIRECTORIES a mount holds are the ones its entries' own paths sit in, from the
/// mount's root downwards — the walk the host does once for an archive instead of the
/// environment doing it again on every cold start ([`super::hold_directories`]).
///
/// The rows differ along what the rule generalises over: how deep an entry sits, an entry at
/// the mount's own root (which adds no directory of its own), the separators an archive may
/// carry around a name, and a path belonging to another mount.
#[test]
fn the_directories_of_a_mount_are_the_ones_its_entries_sit_in() {
    let rows: &[(&str, &str, &str, &[&str])] = &[
        ("an entry at the mount's root", "/opt", "/opt/index.py", &[]),
        (
            "an entry one directory down",
            "/opt",
            "/opt/python/dep.py",
            &["/opt/python"],
        ),
        (
            "an entry several directories down",
            "/opt",
            "/opt/python/vendored/deep/a/mod.py",
            &[
                "/opt/python",
                "/opt/python/vendored",
                "/opt/python/vendored/deep",
                "/opt/python/vendored/deep/a",
            ],
        ),
        (
            "a path carrying empty components",
            "/var/task",
            "/var/task//pkg///mod.py",
            &["/var/task/pkg"],
        ),
        ("a path of another mount", "/opt", "/var/task/index.py", &[]),
    ];
    for (case, root, at, expected) in rows {
        let mut held = ::std::collections::BTreeSet::new();
        super::hold_directories(at, root, &mut held);
        let actual: Vec<&str> = held.iter().map(String::as_str).collect();
        assert_eq!(
            actual, *expected,
            "case {case:?}: expected the directories {expected:?} of {at:?} under {root:?}, \
             got {actual:?}"
        );
    }
    // Two entries of one mount share the directories they both sit in, which is what makes
    // the set the MOUNT's own rather than each entry's.
    let mut held = ::std::collections::BTreeSet::new();
    super::hold_directories("/opt/python/vendored/one.py", "/opt", &mut held);
    super::hold_directories("/opt/python/vendored/two.py", "/opt", &mut held);
    let actual: Vec<&str> = held.iter().map(String::as_str).collect();
    assert_eq!(
        actual,
        vec!["/opt/python", "/opt/python/vendored"],
        "expected two entries of one directory to hold it once, got {actual:?}"
    );
}
