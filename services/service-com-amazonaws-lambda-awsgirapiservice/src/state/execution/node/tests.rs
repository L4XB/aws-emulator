// SPDX-License-Identifier: CC0-1.0

//! The tests of this runtime, moved out of the module root so each file stays inside this
//! project's own length limit: every item here is exactly as it was written there, and the
//! parent's glob import (`use super::*;`) keeps every path resolving. No behaviour is stated
//! here that was not stated there.

use super::*;

/// The allocation ceiling every run of this suite's engine is given, which is also what
/// [`ran_against`] installs on the engine it builds.
const ENGINE_HEAP_BYTES: u64 = 128 * 1024 * 1024;

/// A budget small enough to exhaust in a test and large enough for any handler one
/// runs.
fn budget() -> Budget {
    Budget {
        wall_clock: Duration::from_secs(5),
        steps: 2_000_000,
        memory_bytes: 256 * 1024 * 1024,
        ephemeral_bytes: crate::state::execution::ephemeral_storage_bytes(
            crate::state::DEFAULT_EPHEMERAL_STORAGE_MB,
        ),
        log_bytes: 16 * 1024,
        response_bytes: 64 * 1024,
        recursion_limit: 2_000,
    }
}

/// Run `entries` as a package, on a thread with the stack a run is given — the same
/// way [`super::super::run_invocation`] runs one.
fn ran_package(entries: &[(&str, &str)], handler: &str, event: Option<&str>) -> Finished {
    ran_with(entries, handler, event, &BTreeMap::new(), budget())
}

/// Run `source` as `index.js` of a one-file package.
fn ran(source: &str, handler: &str, event: Option<&str>) -> Finished {
    ran_package(&[("index.js", source)], handler, event)
}

/// [`ran_package`] with an environment and a budget of its own.
///
/// Judged against a clock that does NOT advance ([`Clock::still`]), because a row that
/// reaches here is a row about what the run COMES TO — the value it answered, the error it
/// raised, the bound that is not a span of time that stopped it — and the deadline is the
/// one bound whose reading is a span of host time: judged against this host's own clock,
/// such a row is answered by the deadline instead whenever the host is slow or loaded
/// enough to spend the span the row's function is configured for, so what the row reports
/// would be decided by how fast the host happens to be running rather than by what the run
/// did. Nothing of this host's time moves a clock that stands still, so the bound the row
/// is about is the only one that can answer it. A row that IS about the deadline names its
/// own clock ([`ran_against`]).
fn ran_with(
    entries: &[(&str, &str)],
    handler: &str,
    event: Option<&str>,
    environment: &BTreeMap<String, String>,
    budget: Budget,
) -> Finished {
    ran_against(
        entries,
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
/// not advance, so no span of this host's time can answer it instead.
///
/// The run's answer is waited for until the run's own thread has produced it, with NO span
/// of this host's time bounding the wait: every bound a row's run has is read inside the run
/// ([`Bounds`]) and against a clock this host's speed does not move, so a wait cut off after
/// a span of host time would be the one reading of a row this host's speed decides — a row
/// whose run really reached its own bound would be reported, on a host loaded enough, as a
/// run that never ended at all. A thread that ends without answering fails the row that
/// asked for it, which is what a run that panicked comes to.
fn ran_against(
    entries: &[(&str, &str)],
    handler: &str,
    event: Option<&str>,
    environment: &BTreeMap<String, String>,
    budget: Budget,
    clock: &Clock,
    case: &str,
) -> Finished {
    ran_on_release(
        DEFAULT_RELEASE,
        entries,
        handler,
        event,
        environment,
        budget,
        clock,
        case,
    )
}

/// The managed release line every row that does not state one of its own runs on.
const DEFAULT_RELEASE: &str = "nodejs22.x";

/// [`ran_with`] on the managed release line `runtime`, which is what a row about the HANDLER
/// CONTRACT states: the line decides which of the non-async forms the runtime carries.
fn ran_on(
    runtime: &str,
    entries: &[(&str, &str)],
    handler: &str,
    event: Option<&str>,
    environment: &BTreeMap<String, String>,
) -> Finished {
    ran_on_release(
        runtime,
        entries,
        handler,
        event,
        environment,
        budget(),
        &Clock::still(),
        "a run against a clock that stands still",
    )
}

/// [`ran_against`] with the release line the run names stated.
#[allow(clippy::too_many_arguments)]
fn ran_on_release(
    runtime: &str,
    entries: &[(&str, &str)],
    handler: &str,
    event: Option<&str>,
    environment: &BTreeMap<String, String>,
    budget: Budget,
    clock: &Clock,
    case: &str,
) -> Finished {
    let runtime = runtime.to_string();
    let modules: Vec<PackageModule> = entries
        .iter()
        .map(|(path, source)| PackageModule {
            path: (*path).to_string(),
            source: (*source).to_string(),
        })
        .collect();
    let handler = handler.to_string();
    let event = event.map(str::to_string);
    let environment = environment.clone();
    let clock = clock.clone();
    let (answered, answer) = ::std::sync::mpsc::channel();
    ::std::thread::Builder::new()
        .stack_size(crate::state::execution::RUN_STACK_BYTES)
        .spawn(move || {
            let finished = run_against(
                &Run {
                    modules: &modules,
                    handler: &handler,
                    runtime: &runtime,
                    architecture: "x86_64",
                    environment: &environment,
                    event: event.as_deref(),
                    request_id: "11111111-2222-3333-4444-555555555555",
                    invoked_function_arn:
                        "arn:aws:lambda:us-west-2:000000000000:function:probe",
                    client_context: None,
                    tenant_id: None,
                    // These runs report on the engine itself, so they are the runs of no
                    // caller's credential and carry no Cognito identity.
                    cognito_identity: None,
                    budget,
                    heap_bytes: usize::try_from(ENGINE_HEAP_BYTES).unwrap_or(usize::MAX),
                    aws: None,
                    // Nothing reads these answers while they are being written.
                    live: None,
                    // And no other program of this environment left anything in its `/tmp`.
                    ephemeral_entries: &::std::collections::BTreeMap::new(),
                },
                &clock,
            );
            let _ = answered.send(finished);
        })
        .expect("a run thread");
    answer.recv().unwrap_or_else(|_| {
        panic!(
            "case {case}: the run's own thread ended without answering, so there is no run \
                 to report on"
        )
    })
}

/// The JSON the handler returned, or a panic naming what it came to instead.
fn returned(finished: &Finished, case: &str) -> ::serde_json::Value {
    match &finished.completion {
        Completion::Returned(payload) => ::serde_json::from_str(payload)
            .unwrap_or_else(|_| panic!("case {case}: expected JSON, got {payload:?}")),
        other => panic!("case {case}: expected a returned value, got {other:?}"),
    }
}

/// The handler's own value is what comes back, for one row per JSON type a handler can
/// return and one per way of returning it — so the answer is the run's, not a shape
/// this emulator fills in.
#[test]
fn the_answer_is_what_the_handler_returned() {
    let cases: &[(&str, &str, &str)] = &[
        (
            "an async arrow handler",
            "exports.handler = async (event) => ({ ok: true });",
            r#"{"ok":true}"#,
        ),
        (
            "a promise the handler returned",
            "exports.handler = function () { return Promise.resolve([1, 2, 3]); };",
            "[1,2,3]",
        ),
        (
            "a value computed from the event",
            "exports.handler = async (event) => ({ doubled: event.n * 2 });",
            r#"{"doubled":42}"#,
        ),
        (
            "a string",
            "exports.handler = async () => 'hello';",
            r#""hello""#,
        ),
        ("null", "exports.handler = async () => null;", "null"),
        (
            "a value from the engine's own library",
            "exports.handler = async () => ({ parsed: JSON.parse('[1,2]') });",
            r#"{"parsed":[1,2]}"#,
        ),
        (
            "a module.exports handler",
            "module.exports.handler = async () => ({ exported: true });",
            r#"{"exported":true}"#,
        ),
    ];
    for (case, source, expected) in cases {
        let finished = ran(source, "index.handler", Some(r#"{"n":21}"#));
        let actual = returned(&finished, case);
        let wanted: ::serde_json::Value =
            ::serde_json::from_str(expected).expect("the expected JSON");
        assert_eq!(
            actual, wanted,
            "case {case}: expected {wanted}, got {actual}"
        );
    }
}

/// One row of a module table: the case, the package's entries, and the JSON the
/// handler is expected to answer with.
type ModuleCase<'a> = (&'a str, &'a [(&'a str, &'a str)], &'a str);

/// A handler written as an ES MODULE runs too, under each rule by which Node decides a
/// file is one — one row per form, and one importing another module of the package.
#[test]
fn an_es_module_handler_runs() {
    let cases: &[ModuleCase<'_>] = &[
        (
            "an .mjs handler",
            &[("index.mjs", "export const handler = async () => ({ esm: 'mjs' });")],
            r#"{"esm":"mjs"}"#,
        ),
        (
            "a .js handler of a package declared a module",
            &[
                ("package.json", r#"{"type":"module"}"#),
                ("index.js", "export const handler = async () => ({ esm: 'type' });"),
            ],
            r#"{"esm":"type"}"#,
        ),
        (
            "a .js handler of a nested directory of a package declared a module",
            &[
                ("package.json", r#"{"type":"module"}"#),
                (
                    "src/index.js",
                    "export const handler = async () => ({ esm: 'detected' });",
                ),
            ],
            r#"{"esm":"detected"}"#,
        ),
        (
            "an export the handler string addresses by path",
            &[(
                "index.mjs",
                "export const nested = { handler: async () => ({ esm: 'nested' }) };",
            )],
            r#"{"esm":"nested"}"#,
        ),
        (
            "an es module importing the package's own modules",
            &[
                (
                    "index.mjs",
                    "import { value } from './lib/sibling.mjs';\n\
                         import { join } from 'node:path';\n\
                         import data from './data.json';\n\
                         export const handler = async () => ({\n\
                             esm: value, joined: join('a', 'b'), data: data.value });\n",
                ),
                ("lib/sibling.mjs", "export const value = 'imported';"),
                ("data.json", r#"{"value":"json"}"#),
            ],
            r#"{"esm":"imported","joined":"a/b","data":"json"}"#,
        ),
    ];
    for (case, entries, expected) in cases {
        let handler = match *case {
            "an export the handler string addresses by path" => "index.nested.handler",
            "a .js handler of a nested directory of a package declared a module" => {
                "src/index.handler"
            }
            _ => "index.handler",
        };
        let finished = ran_package(entries, handler, None);
        let actual = returned(&finished, case);
        let wanted: ::serde_json::Value =
            ::serde_json::from_str(expected).expect("the expected JSON");
        assert_eq!(
            actual, wanted,
            "case {case}: expected {wanted}, got {actual}"
        );
    }
}

/// A manifest whose `main` leads back to a directory already being resolved does not
/// make the resolution recurse without end: the chain is bounded, so the require
/// resolves to nothing and the invocation is answered — one row per shape of cycle a
/// package can hold.
#[test]
fn a_cyclic_package_manifest_resolves_to_nothing() {
    let cases: &[ModuleCase<'_>] = &[
        (
            "a manifest whose main is its own directory",
            &[
                ("index.js", "require('dep');"),
                ("node_modules/dep/package.json", r#"{"main":"."}"#),
            ],
            "Runtime.ImportModuleError",
        ),
        (
            "two manifests naming each other",
            &[
                ("index.js", "require('first');"),
                (
                    "node_modules/first/package.json",
                    r#"{"main":"../second"}"#,
                ),
                (
                    "node_modules/second/package.json",
                    r#"{"main":"../first"}"#,
                ),
            ],
            "Runtime.ImportModuleError",
        ),
    ];
    for (case, entries, expected) in cases {
        let finished = ran_package(entries, "index.handler", None);
        match &finished.completion {
            Completion::Raised { error_type, .. } => assert_eq!(
                error_type, expected,
                "case {case}: expected {expected}, got {error_type}"
            ),
            other => panic!("case {case}: expected a raised error, got {other:?}"),
        }
    }
}

/// A callback-style handler answers with what it passed its callback, and a handler
/// that never calls it answers `null` once the event loop is empty.
#[test]
fn a_callback_handler_answers_with_what_it_passed_the_callback() {
    let cases: &[(&str, &str, &str)] = &[
        (
            "a callback called at once",
            "exports.handler = function (event, context, callback) { \
                 callback(null, { called: true }); };",
            r#"{"called":true}"#,
        ),
        (
            "a callback called from a timer",
            "exports.handler = function (event, context, callback) { \
                 setTimeout(function () { callback(null, { late: true }); }, 10); };",
            r#"{"late":true}"#,
        ),
        (
            "a callback with the wait switched off",
            "exports.handler = function (event, context, callback) { \
                 context.callbackWaitsForEmptyEventLoop = false; \
                 callback(null, { prompt: true }); };",
            r#"{"prompt":true}"#,
        ),
        (
            "a handler that never calls it",
            "exports.handler = function (event, context, callback) { return 1; };",
            "null",
        ),
    ];
    for (case, source, expected) in cases {
        let finished = ran(source, "index.handler", None);
        let actual = returned(&finished, case);
        let wanted: ::serde_json::Value =
            ::serde_json::from_str(expected).expect("the expected JSON");
        assert_eq!(
            actual, wanted,
            "case {case}: expected {wanted}, got {actual}"
        );
    }
}

/// An error the handler raised is reported as the error it is, with the engine's own
/// trace — one row per way a handler fails.
#[test]
fn a_handler_that_raised_is_reported_as_raised() {
    let cases: &[(&str, &str, &str, &str)] = &[
        (
            "a thrown Error",
            "exports.handler = async () => { throw new Error('boom'); };",
            "Error",
            "boom",
        ),
        (
            "a thrown TypeError",
            "exports.handler = async () => { null.member; };",
            "TypeError",
            "",
        ),
        (
            "a rejected promise",
            "exports.handler = () => Promise.reject(new RangeError('out of range'));",
            "RangeError",
            "out of range",
        ),
        (
            "an error passed to the callback",
            "exports.handler = function (event, context, callback) { \
                 callback(new Error('callback error')); };",
            "Error",
            "callback error",
        ),
        (
            "a handler the module does not export",
            "exports.other = async () => 1;",
            "Runtime.HandlerNotFound",
            "index.handler is undefined or not exported",
        ),
        (
            "an export that is not a function",
            "exports.handler = 'not callable';",
            "Runtime.HandlerNotFound",
            "index.handler is not a function",
        ),
        (
            "a module that does not load",
            "require('./absent-module');",
            "Runtime.ImportModuleError",
            "Cannot find module './absent-module'",
        ),
        (
            "source that does not compile",
            "exports.handler = async () => { this is not javascript };",
            "Runtime.UserCodeSyntaxError",
            "",
        ),
        (
            "a value that cannot be serialized",
            "exports.handler = async () => { const held = {}; held.self = held; return held; };",
            "Error",
            "Unable to stringify response body",
        ),
    ];
    for (case, source, error_type, message) in cases {
        let finished = ran(source, "index.handler", None);
        match &finished.completion {
            Completion::Raised {
                error_type: actual_type,
                error_message,
                ..
            } => {
                assert_eq!(
                    actual_type, error_type,
                    "case {case}: expected the error type {error_type}, got {actual_type}"
                );
                assert!(
                    error_message.to_lowercase().contains(&message.to_lowercase()),
                    "case {case}: expected {message:?} in the message, got {error_message:?}"
                );
            }
            other => panic!("case {case}: expected a raised error, got {other:?}"),
        }
    }
}

/// A handler named by a malformed `Handler` string is the runtime's own failure, not a
/// run — one row per way the string names nothing callable.
#[test]
fn a_malformed_handler_name_is_reported_as_one() {
    for handler in ["index", "", ".handler", "index."] {
        let finished = ran("exports.handler = async () => 1;", handler, None);
        match &finished.completion {
            Completion::Raised { error_type, .. } => assert_eq!(
                error_type, "Runtime.MalformedHandlerName",
                "case {handler:?}: expected the malformed-name failure, got {error_type}"
            ),
            other => panic!("case {handler:?}: expected a raised error, got {other:?}"),
        }
    }
}

/// A package's own modules resolve the way Node resolves them — one row per form a
/// `require` takes — and nothing outside the package resolves at all.
#[test]
fn require_resolves_the_packages_own_files_and_the_core_modules() {
    let entries: &[(&str, &str)] = &[
        (
            "index.js",
            "const sibling = require('./sibling');\n\
                 const nested = require('./lib/nested.js');\n\
                 const data = require('./data.json');\n\
                 const dep = require('dependency');\n\
                 const path = require('path');\n\
                 const util = require('node:util');\n\
                 exports.handler = async () => ({\n\
                     sibling: sibling.value,\n\
                     nested: nested.value,\n\
                     data: data.value,\n\
                     dep: dep.value,\n\
                     joined: path.join('a', 'b', '..', 'c'),\n\
                     formatted: util.format('%s=%d', 'n', 7),\n\
                 });\n",
        ),
        ("sibling.js", "exports.value = 'sibling';\n"),
        ("lib/nested.js", "exports.value = 'nested';\n"),
        ("data.json", r#"{"value":"data"}"#),
        (
            "node_modules/dependency/package.json",
            r#"{"name":"dependency","main":"main.js"}"#,
        ),
        (
            "node_modules/dependency/main.js",
            "module.exports = { value: 'dependency' };\n",
        ),
    ];
    let finished = ran_package(entries, "index.handler", None);
    let answered = returned(&finished, "a package that requires its own files");
    let expected = ::serde_json::json!({
        "sibling": "sibling",
        "nested": "nested",
        "data": "data",
        "dep": "dependency",
        "joined": "a/c",
        "formatted": "n=7",
    });
    assert_eq!(
        answered, expected,
        "expected {expected}, got {answered}"
    );
}

/// Nothing of the HOST is reachable from guest code: one row per thing a Node program
/// could otherwise reach the host with, each of which resolves to nothing here. The
/// traversal rows are the point of the one resolution helper: a specifier is
/// normalised before it is looked up, so no form of `..` — written relatively, under
/// the task root, or inside a bare package name — names anything outside the package.
#[test]
fn no_host_module_or_path_resolves_for_a_run() {
    let cases: &[(&str, &str)] = &[
        ("a host file", "require('fs').readFileSync('/etc/passwd')"),
        (
            "a host file outside the mounts, read as a module",
            "require('/etc/passwd')",
        ),
        (
            "a write outside the writable directory",
            "require('fs').writeFileSync('/var/task/written.txt', 'x')",
        ),
        (
            "a host file through a child process",
            "require('child_process').execSync('cat /etc/passwd')",
        ),
        ("a native binding", "process.binding('fs')"),
        ("a host path above the task root", "require('../../../etc/passwd')"),
        (
            "a traversal under the task root",
            "require('/var/task/../../../etc/passwd')",
        ),
        (
            "a traversal dressed as the task root itself",
            "require('/var/task/../task/../../etc/passwd')",
        ),
        (
            "a traversal through a package name",
            "require('../node_modules/../../../etc/passwd')",
        ),
        ("the task root itself", "require('/var/task/')"),
        // The loader itself IS a module of the standard library (`node:module`), and
        // what it hands out is the `require` a module of this package already has: so
        // the rows are what that require can be asked for, each of which names
        // nothing outside this function's own mounts.
        (
            "a host file through a created require",
            "require('module').createRequire('/var/task/index.js')('/etc/passwd')",
        ),
        (
            "a traversal through a created require",
            "require('module').createRequire('/var/task/index.js')('../../../etc/passwd')",
        ),
        (
            "a created require rooted at a host path",
            "require('module').createRequire('/etc/passwd')('./shadow')",
        ),
        (
            "a created require rooted at a relative path",
            "require('module').createRequire('index.js')('./other')",
        ),
    ];
    for (case, reach) in cases {
        let source = format!(
            "exports.handler = async () => {{ {reach}; return {{ reached: true }}; }};"
        );
        let finished = ran(&source, "index.handler", None);
        assert!(
            matches!(finished.completion, Completion::Raised { .. }),
            "case {case}: expected the run to be refused the host, got {:?}",
            finished.completion
        );
    }
}

/// RULE: a module of the standard library whose own capability this runtime has none of is
/// importable all the same, and what is refused is the CALL that needs the capability — in
/// the platform's own failure, through that entry point's own channel.
///
/// LISTENING is that capability: nothing accepts a connection in this execution environment,
/// so a `listen` reports the number a system call that is not there answers with. A client
/// CONNECTION is not refused that way — it is carried by the host seam
/// ([`super::super::guest_socket`]) — so a run given no seam at all is answered as a run with
/// no network to reach anything over, which is what the two client rows assert.
#[test]
fn a_call_that_would_hold_a_socket_is_refused() {
    // Each row: the case, the call the handler makes on the module it imported, and the code
    // the failure carries.
    let cases: &[(&str, &str, &str)] = &[
        (
            "a client connection",
            "require('net').connect(443, 'example.com')",
            "ENETDOWN",
        ),
        (
            "a secure client connection",
            "require('tls').connect(443, 'example.com')",
            "ENETDOWN",
        ),
        (
            "a listening server",
            "require('net').createServer().listen(8080)",
            "ENOSYS",
        ),
    ];
    for (case, call, code) in cases {
        let source = format!(
            "exports.handler = async () => new Promise((resolve) => {{ const held = \
                 {call}; held.on('error', (error) => resolve({{ code: error.code, syscall: \
                 error.syscall }})); }});"
        );
        let finished = ran(&source, "index.handler", None);
        match &finished.completion {
            Completion::Returned(payload) => assert!(
                payload.contains(&format!("\"{code}\"")),
                "case {case}: expected the call to be refused with {code}, got {payload}"
            ),
            other => panic!("case {case}: expected the refusal to be reported, got {other:?}"),
        }
    }
}

/// A `Handler` whose module part leaves the package names no module at all: it is
/// normalised and contained the same way a `require` is.
#[test]
fn a_handler_module_that_leaves_the_package_resolves_to_nothing() {
    for handler in [
        "../../../etc/passwd.handler",
        "/var/task/../../etc/passwd.handler",
        "...handler",
    ] {
        let finished = ran("exports.handler = async () => 1;", handler, None);
        match &finished.completion {
            Completion::Raised { error_type, .. } => assert!(
                error_type == "Runtime.ImportModuleError"
                    || error_type == "Runtime.MalformedHandlerName",
                "case {handler:?}: expected the module not to resolve, got {error_type}"
            ),
            other => panic!("case {handler:?}: expected a raised error, got {other:?}"),
        }
    }
}

/// The host functions the runtime was built on are not reachable from guest code, and
/// the protocol object the host calls cannot be replaced by it.
#[test]
fn the_host_functions_are_not_reachable_from_guest_code() {
    let finished = ran(
        "exports.handler = async () => {\n\
                 const replace = function () {\n\
                     try {\n\
                         globalThis.__lambdaRuntime.poll = null;\n\
                         return globalThis.__lambdaRuntime.poll !== null;\n\
                     } catch (error) {\n\
                         return true;\n\
                     }\n\
                 };\n\
                 return {\n\
                     log: typeof globalThis.__hostLog,\n\
                     source: typeof globalThis.__hostModuleSource,\n\
                     core: typeof globalThis.__hostCoreSource,\n\
                     frozen: Object.isFrozen(globalThis.__lambdaRuntime),\n\
                     kept: replace(),\n\
                 };\n\
             };\n",
        "index.handler",
        None,
    );
    let answered = returned(&finished, "the host surface a run can reach");
    let expected = ::serde_json::json!({
        "log": "undefined",
        "source": "undefined",
        "core": "undefined",
        "frozen": true,
        "kept": true,
    });
    assert_eq!(answered, expected, "expected {expected}, got {answered}");
}

/// The protocol object's own `requireId` is no second route to a lookup key: an id this
/// runtime did not produce — one that would leave a mount through `..`, an absolute host
/// path, an empty string, a value that is not a string at all — resolves to nothing,
/// because every lookup re-normalises its id against the mount and tail it names.
///
/// The rows differ along the FORM the id is written in, which is what the normalisation
/// generalises over, and each must come back as the resolution failure a node runtime
/// reports for a module it cannot find.
#[test]
fn a_require_id_the_runtime_did_not_produce_resolves_to_nothing() {
    let finished = ran(
        "exports.handler = async () => {\n\
                 const ids = [\n\
                     '../../../etc/passwd',\n\
                     './../../etc/passwd',\n\
                     '/etc/passwd',\n\
                     'layer:../../etc/passwd',\n\
                     'runtime:../../../etc/passwd',\n\
                     '',\n\
                     7,\n\
                 ];\n\
                 return ids.map(function (id) {\n\
                     try {\n\
                         globalThis.__lambdaRuntime.requireId(id);\n\
                         return 'resolved';\n\
                     } catch (error) {\n\
                         return (error && error.code) || String(error);\n\
                     }\n\
                 });\n\
             };\n",
        "index.handler",
        None,
    );
    let answered = returned(&finished, "an id this runtime did not produce");
    let refused = ::serde_json::json!("MODULE_NOT_FOUND");
    let outcomes = answered
        .as_array()
        .unwrap_or_else(|| panic!("expected one outcome per id, got {answered}"))
        .clone();
    assert_eq!(
        outcomes.len(),
        7,
        "expected one outcome per id, got {answered}"
    );
    for (index, outcome) in outcomes.iter().enumerate() {
        assert_eq!(
            outcome, &refused,
            "id {index}: expected {refused} for an id the runtime did not produce, got \
                 {outcome} in {answered}"
        );
    }
}

/// The environment a handler reads is the invocation's own, and the context is the one
/// the runtime reports.
#[test]
fn the_handler_reads_the_invocations_environment_and_context() {
    let mut environment = BTreeMap::new();
    environment.insert("SECRET".to_string(), "shhh".to_string());
    environment.insert("AWS_LAMBDA_FUNCTION_NAME".to_string(), "probe".to_string());
    environment.insert("AWS_LAMBDA_FUNCTION_VERSION".to_string(), "7".to_string());
    environment.insert(
        "AWS_LAMBDA_FUNCTION_MEMORY_SIZE".to_string(),
        "256".to_string(),
    );
    let finished = ran_with(
        &[(
            "index.js",
            "exports.handler = async (event, context) => ({\n\
                     secret: process.env.SECRET,\n\
                     host: process.env.PATH === undefined,\n\
                     name: context.functionName,\n\
                     version: context.functionVersion,\n\
                     memory: context.memoryLimitInMB,\n\
                     request: context.awsRequestId,\n\
                     remaining: context.getRemainingTimeInMillis() > 0,\n\
                 });\n",
        )],
        "index.handler",
        None,
        &environment,
        budget(),
    );
    let answered = returned(&finished, "the environment and the context");
    let expected = ::serde_json::json!({
        "secret": "shhh",
        "host": true,
        "name": "probe",
        "version": "7",
        "memory": "256",
        "request": "11111111-2222-3333-4444-555555555555",
        "remaining": true,
    });
    assert_eq!(answered, expected, "expected {expected}, got {answered}");
}

/// What the handler wrote to the console is the run's log, capped at the budget.
#[test]
fn the_console_writes_into_the_invocations_log() {
    let finished = ran(
        "exports.handler = async () => { \
             console.log('handler says', { n: 1 }); \
             console.error('and warns'); \
             return 1; };",
        "index.handler",
        None,
    );
    for expected in ["handler says { n: 1 }", "and warns"] {
        assert!(
            finished.log.contains(expected),
            "expected {expected:?} in the log, got {:?}",
            finished.log
        );
    }
}

/// A handler that never stops is stopped by the deadline, and the stop is LATCHED: the
/// run's answer is the stop whatever the guest catches.
///
/// These rows ARE about the deadline, so they name this host's own clock — the clock every
/// invocation this emulator serves is bounded against — rather than the one a row about any
/// other bound is judged against ([`ran_with`]). A host slower than this one spends that
/// deadline sooner and is answered by it just the same.
#[test]
fn a_handler_that_never_stops_is_stopped_by_its_deadline() {
    let cases: &[(&str, &str)] = &[
        (
            "a loop with no exit",
            "exports.handler = async () => { for (;;) {} };",
        ),
        (
            "a loop that catches what the engine raises",
            "exports.handler = async () => { try { for (;;) {} } catch (error) { \
                 return { escaped: true }; } };",
        ),
    ];
    for (case, source) in cases {
        let mut tight = budget();
        tight.wall_clock = Duration::from_millis(500);
        let finished = ran_against(
            &[("index.js", source)],
            "index.handler",
            None,
            &BTreeMap::new(),
            tight,
            &Clock::host(),
            case,
        );
        assert!(
            matches!(finished.completion, Completion::Stopped(Stop::Deadline)),
            "case {case}: expected the deadline stop, got {:?}",
            finished.completion
        );
    }
}

/// RULE: the span a function's `Timeout` allows the handler is spent by what the HANDLER
/// itself does — the waits it asks for — and never by how long this emulator takes to run
/// its code, so a handler whose own work is bounded answers inside every span a function
/// may be configured for, while one that waits past that span is still stopped on it.
///
/// The rows are judged against THIS HOST's own clock and given a span far shorter than the
/// host time their work really takes, so a span this emulator's own speed spent would stop
/// every one of them. They differ along how much work the handler does before it answers
/// and along what it asks of its own span.
#[test]
fn the_span_is_spent_by_the_handler_and_not_by_this_emulators_own_speed() {
    /// A handler that takes `turns` turns of a loop and then answers.
    fn works_for(turns: u64) -> String {
        format!(
            "exports.handler = async () => {{ let total = 0; \
                 for (let turn = 0; turn < {turns}; turn += 1) {{ total += turn; }} \
                 return {{ total: total }}; }};"
        )
    }
    // (case, the handler, the span it is given, whether it answers)
    let rows: &[(&str, String, Duration, bool)] = &[
        (
            "no work at all",
            "exports.handler = async () => ({ total: 0 });".to_string(),
            Duration::from_millis(1),
            true,
        ),
        (
            "a thousand turns of a loop",
            works_for(1_000),
            Duration::from_millis(1),
            true,
        ),
        (
            "a hundred thousand turns of a loop",
            works_for(100_000),
            Duration::from_millis(1),
            true,
        ),
        (
            "a timer past the span the handler is given",
            "exports.handler = async () => new Promise((settle) => \
                 setTimeout(() => settle({ late: true }), 600000));"
                .to_string(),
            Duration::from_millis(1),
            false,
        ),
    ];
    for (case, source, span, answers) in rows {
        let mut held = budget();
        held.wall_clock = *span;
        let finished = ran_against(
            &[("index.js", source.as_str())],
            "index.handler",
            None,
            &BTreeMap::new(),
            held,
            &Clock::host(),
            case,
        );
        let answered = match &finished.completion {
            Completion::Returned(_) => true,
            Completion::Stopped(Stop::Deadline) => false,
            other => panic!(
                "case {case}: expected the handler's answer or the span to stop it, got \
                     {other:?}"
            ),
        };
        assert_eq!(
            answered, *answers,
            "case {case}: expected answered={answers} of a handler given {span:?}, got \
                 {:?}",
            finished.completion
        );
    }
}

/// A blocking wait the guest asks for is the HOST's to make, and never outlasts the
/// run: a timer far in the future does not hold the caller open.
///
/// About the deadline and about a wait that really passes, so it names this host's own clock
/// for the same reason the row above does.
#[test]
fn a_timer_past_the_deadline_does_not_outlast_the_run() {
    let mut tight = budget();
    tight.wall_clock = Duration::from_millis(500);
    let finished = ran_against(
        &[(
            "index.js",
            "exports.handler = function (event, context, callback) { \
                 setTimeout(function () { callback(null, { late: true }); }, 600000); };",
        )],
        "index.handler",
        None,
        &BTreeMap::new(),
        tight,
        &Clock::host(),
        "a timer past the deadline",
    );
    assert!(
        matches!(finished.completion, Completion::Stopped(Stop::Deadline)),
        "expected the deadline stop, got {:?}",
        finished.completion
    );
}

/// RULE: a row of this module that is not about the DEADLINE is judged against a clock whose
/// span this host's speed cannot spend ([`ran_with`]), so what the row reports is the bound
/// its own run reached — the same on an idle host as on a loaded one, and never the deadline
/// because the host was slow.
///
/// The sibling of the python engine's row of the same name. The rows differ along the span
/// the row's function is configured for, down to one no host could stand an engine up
/// inside, and along what the run reaches: the handler's own answer, and a bound that is NOT
/// a span of time, which such a clock leaves answering exactly as it did.
#[test]
fn a_row_about_anything_but_the_deadline_is_not_answered_by_one() {
    // (case, the span the row's function is configured for, the handler's module, the bound
    //  the run is stopped on, or `None` for a run that answers)
    let rows: &[(&str, Duration, &str, Option<Stop>)] = &[
        (
            "a span far shorter than standing an engine up takes",
            Duration::from_micros(1),
            "exports.handler = async () => ({ answered: true });",
            None,
        ),
        (
            "a millisecond, which a loaded host spends on any run",
            Duration::from_millis(1),
            "exports.handler = async () => ({ answered: true });",
            None,
        ),
        (
            "the span these rows are given",
            budget().wall_clock,
            "exports.handler = async () => ({ answered: true });",
            None,
        ),
        (
            "a response larger than one may be, under a span no host could serve a run in",
            Duration::from_micros(1),
            "exports.handler = async () => 'x'.repeat(200000);",
            Some(Stop::Response),
        ),
    ];
    for (case, wall_clock, source, expected) in rows {
        let finished = ran_with(
            &[("index.js", source)],
            "index.handler",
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
                "case {case:?}: expected the run to be stopped on {expected:?}, got \
                     {stopped:?}"
            ),
            (_, other) => {
                panic!("case {case:?}: expected {expected:?}, got {other:?}")
            }
        }
    }
}

/// A response larger than one may be is stopped rather than answered.
#[test]
fn a_response_past_the_cap_is_stopped() {
    let mut tight = budget();
    tight.response_bytes = 1_024;
    let finished = ran_with(
        &[(
            "index.js",
            "exports.handler = async () => 'x'.repeat(4096);",
        )],
        "index.handler",
        None,
        &BTreeMap::new(),
        tight,
    );
    assert!(
        matches!(finished.completion, Completion::Stopped(Stop::Response)),
        "expected the response stop, got {:?}",
        finished.completion
    );
}

/// RULE: a handler that WROTE its answer answers under the quota of the delivery it used
/// — the response-streaming one — however the invocation that reached it was made, while
/// one that RETURNED a value stays held to the bound its caller's delivery set.
///
/// The rows differ along how much the handler writes relative to the caller's own bound:
/// a stream under it, one over it, and a returned value over it for the control.
#[test]
fn a_streamed_answer_is_held_to_the_streaming_quota_and_a_returned_one_to_its_callers() {
    // (case, the handler, how much it answers, whether the run is stopped)
    type Row = (&'static str, &'static str, usize, bool);
    let rows: &[Row] = &[
        (
            "a stream under the caller's own bound",
            "exports.handler = awslambda.streamifyResponse(async (event, stream) => { \
                 stream.write('x'.repeat(event.bytes)); });",
            512,
            false,
        ),
        (
            "a stream well past the caller's own bound",
            "exports.handler = awslambda.streamifyResponse(async (event, stream) => { \
                 stream.write('x'.repeat(event.bytes)); });",
            64 * 1_024,
            false,
        ),
        (
            "a returned value past the caller's own bound",
            "exports.handler = async (event) => 'x'.repeat(event.bytes);",
            64 * 1_024,
            true,
        ),
    ];
    for (case, source, bytes, stopped) in rows {
        let mut tight = budget();
        tight.response_bytes = 1_024;
        let finished = ran_with(
            &[("index.js", source)],
            "index.handler",
            Some(&format!(r#"{{"bytes":{bytes}}}"#)),
            &BTreeMap::new(),
            tight,
        );
        let was_stopped =
            matches!(finished.completion, Completion::Stopped(Stop::Response));
        assert_eq!(
            was_stopped, *stopped,
            "case {case:?}: expected the response stop {stopped}, got {:?}",
            finished.completion
        );
    }
}

/// A run that reaches the memory ceiling the function's `MemorySize` sets is stopped
/// by it: the ceiling is the engine's own allocation limit, so the run cannot grow
/// past it.
///
/// The run is judged against a clock that does not advance, so the ceiling is the only
/// bound that can answer it: a host slow enough to spend the deadline while the engine
/// is faulting those allocations in would otherwise answer the row with the deadline
/// instead of with the ceiling the row is about.
#[test]
fn a_run_past_the_memory_ceiling_is_stopped() {
    let case = "a handler allocating past the engine's own ceiling";
    // The function's `MemorySize` IS the engine's ceiling for a run whose `NODE_OPTIONS`
    // asks for no smaller heap ([`engine_heap_bytes`]), so the budget states the same
    // figure the engine is given: reaching it is the sandbox's out-of-memory kill rather
    // than a runtime that exhausted a heap of its own ([`Stop::HeapExhausted`]).
    let mut held = budget();
    held.memory_bytes = ENGINE_HEAP_BYTES;
    let finished = ran_against(
        &[(
            "index.js",
            "exports.handler = async () => { const held = []; \
                 for (;;) { held.push(new Array(100000).fill(7)); } };",
        )],
        "index.handler",
        None,
        &BTreeMap::new(),
        held,
        &Clock::still(),
        case,
    );
    assert!(
        matches!(finished.completion, Completion::Stopped(Stop::Memory)),
        "case {case}: expected the memory stop, got {:?}",
        finished.completion
    );
}

/// RULE: a run whose engine could not allocate against a ceiling the FUNCTION narrowed —
/// its `NODE_OPTIONS` asking for an old generation smaller than its `MemorySize` — is the
/// runtime aborting on a heap it cannot grow, which is a different end from the sandbox
/// killing a run that held more than the function was given.
#[test]
fn a_run_past_a_narrowed_heap_exhausts_the_runtime() {
    let case = "a handler allocating past a heap NODE_OPTIONS narrowed";
    // The function is given far more memory than its own options tell the engine to hold,
    // which is what `--max-old-space-size` does to a run.
    let mut held = budget();
    held.memory_bytes = 8 * ENGINE_HEAP_BYTES;
    let mut environment = BTreeMap::new();
    environment.insert(
        NODE_OPTIONS_VARIABLE.to_string(),
        format!("--max-old-space-size={}", ENGINE_HEAP_BYTES / (1024 * 1024)),
    );
    let finished = ran_against(
        &[(
            "index.js",
            "exports.handler = async () => { const held = []; \
                 for (;;) { held.push(new Array(100000).fill(7)); } };",
        )],
        "index.handler",
        None,
        &environment,
        held,
        &Clock::still(),
        case,
    );
    assert!(
        matches!(
            finished.completion,
            Completion::Stopped(Stop::RuntimeExit {
                status: ABORT_EXIT_STATUS
            })
        ),
        "case {case}: expected the runtime to have aborted on its own heap, got {:?}",
        finished.completion
    );
}

/// RULE: a run reads its own heap LIMIT as the figure its engine is really held to — the
/// narrower of the memory its `MemorySize` gives it and the old-generation size its
/// `NODE_OPTIONS` states — through the process object and through `v8.getHeapStatistics`.
#[test]
fn a_run_reads_the_heap_limit_its_engine_is_held_to() {
    let case = "a handler reading its own heap limit";
    let narrowed = 64 * 1024 * 1024_u64;
    let mut environment = BTreeMap::new();
    environment.insert(
        NODE_OPTIONS_VARIABLE.to_string(),
        format!("--max-old-space-size={}", narrowed / (1024 * 1024)),
    );
    let finished = ran_with(
        &[(
            "index.js",
            "exports.handler = async () => ({ \
                 constrained: require('process').constrainedMemory(), \
                 limit: require('v8').getHeapStatistics().heap_size_limit });",
        )],
        "index.handler",
        None,
        &environment,
        budget(),
    );
    let answered = returned(&finished, case);
    // The engine of this suite is given less than the option asks for, so the narrower of
    // the two is the suite's own ceiling ([`ran_against`]).
    let expected = ::serde_json::json!({
        "constrained": ENGINE_HEAP_BYTES.min(narrowed),
        "limit": ENGINE_HEAP_BYTES.min(narrowed),
    });
    assert_eq!(
        answered, expected,
        "case {case}: expected {expected}, got {answered}"
    );
}

/// RULE: the heap one run's engine may allocate is the memory its `MemorySize` allows,
/// narrowed by the old-generation size its own `NODE_OPTIONS` states.
///
/// The rows span what the rule generalises over: no options at all, an option naming no
/// size, each spelling node accepts the size under, a size above and a size below what the
/// function was given, a repeated statement (the last of which node reads), and a value
/// that is no size at all.
#[test]
fn the_engine_heap_is_the_narrower_of_the_two_ceilings() {
    let configured = 512 * 1024 * 1024_usize;
    // (case, what NODE_OPTIONS carries, the heap the engine is given)
    let rows: &[(&str, Option<&str>, usize)] = &[
        ("no options at all", None, configured),
        ("an option naming no heap size", Some("--trace-warnings"), configured),
        (
            "the hyphenated spelling, below what the function was given",
            Some("--max-old-space-size=64"),
            64 * 1024 * 1024,
        ),
        (
            "the underscored spelling node also accepts",
            Some("--max_old_space_size=64"),
            64 * 1024 * 1024,
        ),
        (
            "a size above what the function was given",
            Some("--max-old-space-size=4096"),
            configured,
        ),
        (
            "the last of two statements, which is the one node reads",
            Some("--max-old-space-size=256 --max-old-space-size=32"),
            32 * 1024 * 1024,
        ),
        (
            "an option beside the size, in either order",
            Some("--trace-warnings --max-old-space-size=16"),
            16 * 1024 * 1024,
        ),
        ("a value that is no size", Some("--max-old-space-size=none"), configured),
        ("a size of nothing", Some("--max-old-space-size=0"), configured),
    ];
    for (case, options, expected) in rows {
        let mut environment = BTreeMap::new();
        if let Some(options) = options {
            environment.insert(NODE_OPTIONS_VARIABLE.to_string(), (*options).to_string());
        }
        let request = Run {
            modules: &[],
            handler: "index.handler",
            runtime: "nodejs20.x",
            architecture: "x86_64",
            environment: &environment,
            event: None,
            request_id: "request",
            invoked_function_arn: "arn",
            client_context: None,
            tenant_id: None,
            cognito_identity: None,
            budget: budget(),
            heap_bytes: configured,
            aws: None,
            live: None,
            ephemeral_entries: &::std::collections::BTreeMap::new(),
        };
        let given = engine_heap_bytes(&request);
        assert_eq!(
            given, *expected,
            "case {case:?}: expected the engine to be given {expected} bytes, got {given}"
        );
    }
}

/// Each bound the engine's interrupt handler spends is latched, and a spent budget is
/// the run's answer however often it is asked again.
#[test]
fn a_spent_bound_is_latched() {
    let cases: &[(&str, Budget, Stop)] = &[
        (
            "a spent step ceiling",
            Budget {
                wall_clock: Duration::from_secs(60),
                ..budget()
            },
            Stop::Steps,
        ),
        (
            "a spent deadline",
            Budget {
                wall_clock: Duration::ZERO,
                ..budget()
            },
            Stop::Deadline,
        ),
    ];
    for (case, held, expected) in cases {
        let bounds = Bounds::new(held, Clock::host(), ENGINE_HEAP_BYTES);
        if *expected == Stop::Steps {
            // Spend every check, so the next one is the one that stops.
            bounds.checks.store(0, Ordering::Relaxed);
        }
        bounds.start();
        let first = bounds.step();
        assert_eq!(
            first,
            Some(*expected),
            "case {case}: expected {expected:?}, got {first:?}"
        );
        for again in 0..4 {
            assert_eq!(
                bounds.step(),
                Some(*expected),
                "case {case}: ask {again} must still report the latched {expected:?}"
            );
        }
        assert_eq!(
            bounds.stopped(),
            Some(*expected),
            "case {case}: the latched stop is the run's answer"
        );
    }
}

/// The span this emulator spends STANDING AN ENVIRONMENT UP is charged to neither phase
/// of the run: the deadline the initialization is judged against is read from the instant
/// the engine is standing with this emulator's own runtime on it — the same instant the
/// memory baseline is taken at — so a host slow enough to spend a whole `Timeout` on
/// building that engine does not have the run answered by its deadline.
///
/// Judged against a clock the run's own READINGS drive, so what a row "spends" standing
/// the environment up is a number of readings rather than a span of this host's time, the
/// same on an idle host and on a loaded one. The rows differ along how much of that span
/// went by before the engine stood: none of it, more of it than the function's own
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
        let held = Budget {
            wall_clock: TIMEOUT,
            ..budget()
        };
        let clock = Clock::driven(TICK);
        let bounds = Bounds::new(&held, clock.clone(), ENGINE_HEAP_BYTES);
        bounds.begin_provisioning();
        for _ in 0..*readings {
            let _ = clock.now();
        }
        // The engine is standing: the initialization's own span starts here, and what
        // standing it up spent is owed by nobody.
        bounds.begin_initialization();
        assert_eq!(
            bounds.step(),
            None,
            "case {case}: expected the run to be left alone after {readings} readings \
                 spent standing its environment up"
        );
        // And what it has left is the host time an initialization may really take beside
        // the function's `Timeout` — the two spans of the RUN and nothing of the build's,
        // less only the handful of readings the check above took.
        let left = bounds.remaining();
        let allowed = crate::state::execution::INIT_PHASE_HOST_SPAN.saturating_add(TIMEOUT);
        assert!(
            left > TIMEOUT && left <= allowed,
            "case {case}: expected between the function's own {TIMEOUT:?} and {allowed:?} \
                 left once the engine stood, got {left:?}"
        );
    }
}

/// RULE: the bound a run whose DEADLINE has fallen is reported to have been stopped on is
/// the bound that really ended it — the function's own `Timeout` for a run that had the
/// whole span its configuration allows it, and this emulator giving up on the host time one
/// run may take for a run held to less than that — in the INIT phase as in the handler's
/// own, so no run is reported to have outlasted a span it never reached.
///
/// Judged against a clock the run's own READINGS drive, so what a row spends is a number of
/// readings rather than a span of this host's time. The rows differ along whether the run
/// is held to less of its own span than its function asks for: the `Timeout` past this
/// emulator's ceiling that a request really carries, the same span as the ceiling, and no
/// clamp at all.
#[test]
fn an_initialization_given_up_on_for_host_time_is_not_reported_as_a_timeout() {
    /// How far ONE reading drives the clock each row is judged against.
    const TICK: Duration = Duration::from_millis(100);
    /// The span a row holds its run to, far below the `Timeout` of the first row.
    const HELD_TO: Duration = Duration::from_secs(3);
    // (case, what the function's `Timeout` allows, the span the run is held to, the bound)
    let cases: &[(&str, Duration, Option<Duration>, Stop)] = &[
        (
            "an initialization held to less of its span than its Timeout allows",
            Duration::from_secs(120),
            Some(HELD_TO),
            Stop::HostCeiling,
        ),
        (
            "an initialization whose Timeout is the span it is held to",
            HELD_TO,
            Some(HELD_TO),
            Stop::Deadline,
        ),
        (
            "an initialization held to nothing but its own Timeout",
            HELD_TO,
            None,
            Stop::Deadline,
        ),
    ];
    for (case, timeout, held_to, expected) in cases {
        let held = Budget {
            wall_clock: *timeout,
            ..budget()
        };
        let clock = match held_to {
            Some(span) => Clock::driven(TICK).holding_a_run_to(*span),
            None => Clock::driven(TICK),
        };
        let bounds = Bounds::new(&held, clock, ENGINE_HEAP_BYTES);
        // The INIT phase: the engine is standing and the invoke phase has not begun, so
        // what is running is the deployment package's own module-level code.
        bounds.begin_initialization();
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
            "case {case:?}: an initialization of a function configured for {timeout:?} and \
                 held to {held_to:?} must be stopped on {expected:?}, got {stopped:?}"
        );
    }
}

/// A run whose bounds are not spent carries on: the step hook is not a stop in itself.
#[test]
fn an_unspent_bound_lets_the_run_carry_on() {
    let bounds = Bounds::new(&budget(), Clock::host(), ENGINE_HEAP_BYTES);
    bounds.start();
    for step in 0..8 {
        assert_eq!(
            bounds.step(),
            None,
            "step {step}: an unspent budget must let the run carry on"
        );
    }
    assert_eq!(
        bounds.stopped(),
        None,
        "an unspent budget latches no stop at all"
    );
}

/// The CORE MODULES a managed runtime supplies resolve and compute: one row per module
/// this emulator serves, each exercised through the operation a handler reaches it for,
/// under both the bare and the `node:` spelling of its name.
#[test]
fn a_handler_reaches_every_core_module_this_runtime_supplies() {
    let cases: &[(&str, &str, &str)] = &[
        ("path", "require('path').join('a', 'b', '../c')", r#""a/c""#),
        (
            "util",
            "require('node:util').format('%s=%d', 'n', 7)",
            r#""n=7""#,
        ),
        (
            "events",
            "(() => { const E = require('events'); const e = new E(); let seen = null; \
                 e.on('x', (v) => { seen = v; }); e.emit('x', 5); return seen; })()",
            "5",
        ),
        (
            "buffer",
            "require('buffer').Buffer.from('hi', 'utf8').toString('base64')",
            r#""aGk=""#,
        ),
        // The command of a child is performed by the ONE bounded, in-process POSIX shell
        // session this workspace performs caller-supplied shell programs with
        // (`service_common::posix_shell_session`, reached through
        // [`super::super::guest_child_process`]): its grammar reads the program and runs it
        // over a tree held in this process's memory, so the arithmetic expansion below is
        // evaluated THERE. No host process is started and no host path is opened by it —
        // which is why the row beside this one, reaching for a host file through the same
        // entry point, comes back with nothing of the host.
        (
            "child_process",
            "require('child_process').execSync('echo $((6*7))').toString().trim()",
            r#""42""#,
        ),
        (
            "crypto",
            "require('node:crypto').createHash('sha256').update('abc').digest('hex')",
            r#""ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad""#,
        ),
        (
            "fs",
            "(() => { const fs = require('fs'); fs.writeFileSync('/tmp/x.txt', 'kept'); \
                 return fs.readFileSync('/tmp/x.txt', 'utf8'); })()",
            r#""kept""#,
        ),
        (
            "fs/promises",
            "typeof require('fs/promises').readFile",
            r#""function""#,
        ),
        ("timers", "typeof require('timers').setTimeout", r#""function""#),
        (
            "stream",
            "(() => { const { PassThrough } = require('stream'); \
                 return typeof new PassThrough().write; })()",
            r#""function""#,
        ),
        (
            "string_decoder",
            "(() => { const { StringDecoder } = require('string_decoder'); \
                 const d = new StringDecoder('utf8'); \
                 return d.write(Buffer.from([0xe2, 0x82])) + d.end(Buffer.from([0xac])); })()",
            r#""€""#,
        ),
        ("os", "require('node:os').tmpdir()", r#""/tmp""#),
        (
            "assert",
            "(() => { try { require('assert').strictEqual(1, 2); return 'no'; } \
                 catch (error) { return error.code; } })()",
            r#""ERR_ASSERTION""#,
        ),
        (
            "querystring",
            "require('querystring').stringify({ a: 1, b: 'x y' })",
            r#""a=1&b=x+y""#,
        ),
        (
            "url",
            "require('url').fileURLToPath('file:///var/task/index.mjs')",
            r#""/var/task/index.mjs""#,
        ),
        // The two spellings of the ONE HTTP client: what a request that states no
        // protocol of its own is sent under is the only thing they differ in.
        (
            "http",
            "require('node:http').request({ hostname: 'example.test', path: '/x' }).protocol",
            r#""http:""#,
        ),
        (
            "https",
            "require('https').request({ hostname: 'example.test', path: '/x' }).protocol",
            r#""https:""#,
        ),
    ];
    for (case, expression, expected) in cases {
        let source =
            format!("exports.handler = async () => ({{ value: {expression} }});");
        let finished = ran(&source, "index.handler", None);
        let actual = returned(&finished, case);
        let wanted: ::serde_json::Value = ::serde_json::from_str(&format!(
            "{{\"value\":{expected}}}"
        ))
        .expect("the expected JSON");
        assert_eq!(
            actual, wanted,
            "case {case}: expected {wanted}, got {actual}"
        );
    }
}

/// A request a handler sends where there is no seam to send one on is reported to that
/// handler as a request that was NOT MADE — the failure a node program reads off its own
/// request — rather than as an answer nothing ever sent.
#[test]
fn the_http_client_reports_a_request_no_seam_carried() {
    let finished = ran(
        "exports.handler = async () => new Promise((resolve) => {\n\
             const sent = require('https').request(\n\
                 { hostname: 's3.us-east-1.amazonaws.com', path: '/b/k', method: 'PUT' },\n\
                 (answer) => resolve({ status: answer.statusCode })\n\
             );\n\
             sent.on('error', (error) => resolve({ failed: error.message, code: error.code }));\n\
             sent.write('the bytes');\n\
             sent.end();\n\
             });",
        "index.handler",
        None,
    );
    let actual = returned(&finished, "a request with no seam to carry it");
    assert_eq!(
        actual.get("status"),
        None,
        "a request nothing carried answers no status, got {actual}"
    );
    let failed = actual
        .get("failed")
        .and_then(::serde_json::Value::as_str)
        .unwrap_or_default();
    assert!(
        failed.contains("no seam"),
        "expected the reason the request was not made, got {actual}"
    );
}

/// `timers/promises` really waits and then settles, which is what a handler awaiting it
/// depends on — the queue is the host's, so this is the whole round trip.
#[test]
fn a_handler_awaits_the_promise_form_of_the_timer_queue() {
    let finished = ran(
        "const { setTimeout: wait } = require('timers/promises');\n\
             exports.handler = async () => ({ waited: await wait(5, 'done') });",
        "index.handler",
        None,
    );
    let actual = returned(&finished, "timers/promises");
    assert_eq!(
        actual,
        ::serde_json::json!({"waited": "done"}),
        "expected the awaited value back, got {actual}"
    );
}

/// The GLOBALS a managed runtime defines, each read the way a handler reads it.
#[test]
fn the_globals_a_managed_runtime_defines_are_defined() {
    let cases: &[(&str, &str, &str)] = &[
        ("Buffer", "typeof Buffer", r#""function""#),
        (
            "a Buffer round trip",
            "Buffer.from(Buffer.from('ünïcødé').toString('base64'), 'base64')\
                 .toString('utf8')",
            r#""ünïcødé""#,
        ),
        ("process.versions.node", "process.versions.node", r#""22.0.0""#),
        ("process.version", "process.version", r#""v22.0.0""#),
        ("process.platform", "typeof process.platform", r#""string""#),
        ("process.arch", "typeof process.arch", r#""string""#),
        ("process.cwd", "process.cwd()", r#""/var/task""#),
        ("URL", "new URL('https://h/p?q=1').pathname", r#""/p""#),
        (
            "URLSearchParams",
            "new URLSearchParams('a=1&a=2').getAll('a').join(',')",
            r#""1,2""#,
        ),
        ("TextEncoder", "new TextEncoder().encode('ab').length", "2"),
        (
            "TextDecoder",
            "new TextDecoder().decode(new Uint8Array([104, 105]))",
            r#""hi""#,
        ),
        ("btoa", "btoa('hi')", r#""aGk=""#),
        ("Error.stackTraceLimit", "Error.stackTraceLimit", "10"),
        (
            "crypto.randomUUID",
            "globalThis.crypto.randomUUID().length",
            "36",
        ),
        (
            "AbortController",
            "(() => { const c = new AbortController(); c.abort(); \
                 return c.signal.aborted; })()",
            "true",
        ),
    ];
    for (case, expression, expected) in cases {
        let source =
            format!("exports.handler = async () => ({{ value: {expression} }});");
        let finished = ran(&source, "index.handler", None);
        let actual = returned(&finished, case);
        let wanted: ::serde_json::Value =
            ::serde_json::from_str(&format!("{{\"value\":{expected}}}"))
                .expect("the expected JSON");
        assert_eq!(
            actual, wanted,
            "case {case}: expected {wanted}, got {actual}"
        );
    }
}

/// An ES module knows its own url: `import.meta.url` is the `file:` URL of the module
/// that is running, one row per place in the package a module can live.
#[test]
fn an_es_module_reports_its_own_url() {
    let cases: &[(&str, &str, &str)] = &[
        ("a module at the root", "index.mjs", "index.handler"),
        (
            "a module in a nested directory",
            "src/handlers/api.mjs",
            "src/handlers/api.handler",
        ),
    ];
    for (case, path, handler) in cases {
        let finished = ran_package(
            &[(
                path,
                "export const handler = async () => ({ file: import.meta.url });",
            )],
            handler,
            None,
        );
        let actual = returned(&finished, case);
        assert_eq!(
            actual,
            ::serde_json::json!({"file": format!("file:///var/task/{path}")}),
            "case {case}: expected the module's own file url, got {actual}"
        );
    }
}

/// The legacy completion API a node context carries: each of the three ends the
/// invocation with what it was given, so a handler written against it answers.
#[test]
fn the_legacy_context_completion_api_answers_the_invocation() {
    let cases: &[(&str, &str, &str)] = &[
        (
            "context.succeed",
            "exports.handler = function (event, context) { context.succeed({ via: 'succeed' }); };",
            r#"{"via":"succeed"}"#,
        ),
        (
            "context.done with a result",
            "exports.handler = function (event, context) { context.done(null, { via: 'done' }); };",
            r#"{"via":"done"}"#,
        ),
        (
            "the callback with a result",
            "exports.handler = function (event, context, callback) { callback(null, { via: 'callback' }); };",
            r#"{"via":"callback"}"#,
        ),
    ];
    for (case, source, expected) in cases {
        let finished = ran(source, "index.handler", None);
        let actual = returned(&finished, case);
        let wanted: ::serde_json::Value =
            ::serde_json::from_str(expected).expect("the expected JSON");
        assert_eq!(
            actual, wanted,
            "case {case}: expected {wanted}, got {actual}"
        );
    }
}

/// `context.fail` and the callback's error argument each report the error the handler
/// gave them, with the trace head a node runtime reports.
#[test]
fn a_failing_completion_reports_the_error_it_was_given() {
    for (case, source) in [
        (
            "context.fail",
            "exports.handler = function (event, context) { \
                 context.fail(new RangeError('out of range')); };",
        ),
        (
            "the callback's error",
            "exports.handler = function (event, context, callback) { \
                 callback(new RangeError('out of range')); };",
        ),
    ] {
        let finished = ran(source, "index.handler", None);
        match &finished.completion {
            Completion::Raised {
                error_type,
                error_message,
                stack_trace,
                ..
            } => {
                assert_eq!(
                    (error_type.as_str(), error_message.as_str()),
                    ("RangeError", "out of range"),
                    "case {case}: expected the thrown error's class and message, got \
                         {error_type}/{error_message}"
                );
                assert_eq!(
                    stack_trace.first().map(String::as_str),
                    Some("RangeError: out of range"),
                    "case {case}: the trace's head line is the error's own line, got \
                         {stack_trace:?}"
                );
            }
            other => panic!("case {case}: expected a raised error, got {other:?}"),
        }
    }
}

/// One row of the unfinished-invocation table: the case, the package's entries, the
/// environment the invocation runs with, and the error type it is expected to report.
type UnfinishedCase<'a> = (
    &'a str,
    &'a [(&'a str, &'a str)],
    &'a BTreeMap<String, String>,
    &'a str,
);

/// What a run that AWS fails is reported as, one row per way a node invocation fails
/// without the handler raising: module syntax in a CommonJS file, which is a failure of
/// the runtime's own. A handler whose promise never settles is NOT such a failure — the
/// node process simply runs out of work and ends — so it is reported as the runtime's exit
/// instead ([`a_handler_that_never_settles_ends_the_runtime`]).
#[test]
fn an_invocation_that_cannot_answer_reports_the_failure_it_is() {
    let cases: &[UnfinishedCase<'_>] = &[(
        "module syntax in a CommonJS .js file",
        &[("index.js", "export const handler = async () => 1;")],
        &BTreeMap::new(),
        "Runtime.UserCodeSyntaxError",
    )];
    for (case, entries, environment, expected) in cases {
        let finished = ran_with(entries, "index.handler", None, environment, budget());
        match &finished.completion {
            Completion::Raised { error_type, .. } => assert_eq!(
                error_type, expected,
                "case {case}: expected the failure to be reported as {expected}, got \
                     {error_type}"
            ),
            other => panic!("case {case}: expected a reported failure, got {other:?}"),
        }
    }
}

/// RULE: an invocation nothing left in the event loop can settle is the node process
/// running out of work, which ends it with no error status — so the run is reported as the
/// node runtime having exited, with what the platform states about a runtime that gave no
/// reason and with no stack, because nothing raised it.
///
/// The rows span the ways a handler leaves its own answer pending: a promise nothing ever
/// settles, one awaiting another of the same kind, and a chain built on one. Each must come
/// back as the same exit, because each leaves the process with nothing to run.
#[test]
fn a_handler_that_never_settles_ends_the_runtime() {
    // (case, the handler's module)
    let rows: &[(&str, &str)] = &[
        (
            "a promise nothing settles",
            "exports.handler = () => new Promise(() => {});",
        ),
        (
            "an await on a promise nothing settles",
            "exports.handler = async () => { await new Promise(() => {}); return 1; };",
        ),
        (
            "a chain of promises none of which settles",
            "exports.handler = () => new Promise(() => {}).then(() => 1);",
        ),
    ];
    for (case, source) in rows {
        let finished = ran_with(
            &[("index.js", source)],
            "index.handler",
            None,
            &BTreeMap::new(),
            budget(),
        );
        match &finished.completion {
            Completion::Raised {
                error_type,
                error_message,
                stack_trace,
                ..
            } => {
                assert_eq!(
                    (error_type.as_str(), error_message.as_str()),
                    (
                        "Runtime.NodeJsExit",
                        "Runtime exited without providing a reason"
                    ),
                    "case {case:?}: expected the node runtime's exit, got \
                         {error_type}/{error_message}"
                );
                assert!(
                    stack_trace.is_empty(),
                    "case {case:?}: expected no stack, got {stack_trace:?}"
                );
            }
            other => panic!("case {case:?}: expected the runtime's exit, got {other:?}"),
        }
    }
}

/// `NODE_OPTIONS` is applied: a module it names is preloaded before the handler's own
/// module, the stack depth it sets is the one an error carries, and a flag the runtime
/// does not know makes the invocation report the runtime's exit.
#[test]
fn node_options_is_applied_before_the_handler_is_loaded() {
    let entries: &[(&str, &str)] = &[
        ("preload.js", "globalThis.preloaded = 'yes';"),
        (
            "index.js",
            "exports.handler = async () => ({ preloaded: globalThis.preloaded || null, \
                 stackTraceLimit: Error.stackTraceLimit });",
        ),
    ];
    let mut applied = BTreeMap::new();
    applied.insert(
        "NODE_OPTIONS".to_string(),
        "--require /var/task/preload.js --stack-trace-limit=3".to_string(),
    );
    let finished = ran_with(entries, "index.handler", None, &applied, budget());
    let actual = returned(&finished, "NODE_OPTIONS applied");
    assert_eq!(
        actual,
        ::serde_json::json!({"preloaded": "yes", "stackTraceLimit": 3}),
        "expected the preloaded module and the stack depth the options set, got {actual}"
    );

    let mut refused = BTreeMap::new();
    refused.insert("NODE_OPTIONS".to_string(), "--not-a-node-flag".to_string());
    let finished = ran_with(entries, "index.handler", None, &refused, budget());
    match &finished.completion {
        Completion::Raised {
            error_type,
            error_message,
            ..
        } => assert_eq!(
            (error_type.as_str(), error_message.as_str()),
            ("Runtime.NodeJsExit", "node: bad option: --not-a-node-flag"),
            "an option the runtime does not know ends the run before the handler, got \
                 {error_type}/{error_message}"
        ),
        other => panic!("expected the runtime's exit, got {other:?}"),
    }
}

/// `Intl` and the local clock a run reads: the zone `TZ` names decides every local
/// reading, one row per class of zone a function can be configured with (a fixed zone,
/// one with daylight saving, one named as an offset) at a fixed instant.
#[test]
fn the_local_clock_is_the_zone_the_environment_names() {
    // 2021-07-01T12:00:00Z, chosen inside northern summer so a zone with daylight
    // saving reads differently from the same zone in winter.
    let instant = 1_625_140_800_000_i64;
    let cases: &[(&str, i64, &str)] = &[
        ("UTC", 0, "12"),
        // IANA: America/New_York is UTC-4 while daylight saving is in force.
        ("America/New_York", -240, "8"),
        // IANA: Asia/Kolkata is UTC+5:30 all year.
        ("Asia/Kolkata", 330, "17"),
        // IANA: Australia/Sydney is UTC+10 outside its own daylight saving.
        ("Australia/Sydney", 600, "22"),
    ];
    for (zone, offset_minutes, hour) in cases {
        let mut environment = BTreeMap::new();
        environment.insert("TZ".to_string(), (*zone).to_string());
        let source = format!(
            "exports.handler = async () => {{ const at = new Date({instant}); return {{ \
                 hour: String(at.getHours()), offset: -at.getTimezoneOffset(), zone: \
                 Intl.DateTimeFormat().resolvedOptions().timeZone }}; }};"
        );
        let finished = ran_with(
            &[("index.js", source.as_str())],
            "index.handler",
            None,
            &environment,
            budget(),
        );
        let actual = returned(&finished, zone);
        assert_eq!(
            actual,
            ::serde_json::json!({
                "hour": hour,
                "offset": offset_minutes,
                "zone": zone,
            }),
            "case {zone:?}: expected the local reading of that zone, got {actual}"
        );
    }
}

/// A zone no database holds is not a zone: `Intl` reports it as invalid rather than
/// formatting in another one.
#[test]
fn a_zone_the_database_does_not_hold_is_refused() {
    let finished = ran(
        "exports.handler = async () => { try { \
             new Intl.DateTimeFormat('en-US', { timeZone: 'Mars/Olympus_Mons' }); \
             return { refused: null }; } catch (error) { \
             return { refused: error.name + ': ' + error.message }; } };",
        "index.handler",
        None,
    );
    let actual = returned(&finished, "an unknown zone");
    assert_eq!(
        actual,
        ::serde_json::json!({
            "refused": "RangeError: Invalid time zone specified: Mars/Olympus_Mons"
        }),
        "expected the zone to be refused as invalid, got {actual}"
    );
}

/// A run that resolves MANY distinct runtime-supplied specifiers answers inside its own
/// budget, and nothing a specifier names is held past it: the names a client package
/// exports are read from one cell per service this emulator can call
/// (`node_sdk_guest::exports`), so a handler naming tokens no service answers to grows
/// nothing outside the engine's own ceiling.
#[test]
fn a_run_that_names_many_runtime_specifiers_answers_inside_its_budget() {
    let finished = ran(
        "exports.handler = async () => {\n\
             let bound = 0;\n\
             for (let at = 0; at < 100; at += 1) {\n\
                 const held = require('@aws-sdk/client-absentservice' + at);\n\
                 bound += typeof held['AbsentService' + at + 'Client'] === 'function' ? 1 : 0;\n\
             }\n\
             return { bound };\n\
             };",
        "index.handler",
        None,
    );
    let actual = returned(&finished, "a hundred distinct client packages");
    assert_eq!(
        actual,
        ::serde_json::json!({ "bound": 100 }),
        "expected every specifier to resolve inside the run's budget, got {actual}"
    );
}

/// The AWS SDK packages this runtime BUNDLES are importable as ES modules by the names
/// they export, with nothing in the deployment package — one row per package, each
/// binding what that package exports and reading its own manifest subpath.
#[test]
fn an_es_module_imports_the_bundled_sdk_packages_by_name() {
    let cases: &[(&str, &str, ::serde_json::Value)] = &[
        (
            "a service client, its commands and its error classes",
            "import { SQSClient, GetQueueUrlCommand, QueueDoesNotExist, \
                 SQSServiceException } from '@aws-sdk/client-sqs';\n\
                 import manifest from '@aws-sdk/client-sqs/package.json' with { type: 'json' \
                 };\n\
                 export const handler = async () => ({\n\
                 client: SQSClient.name,\n\
                 command: new GetQueueUrlCommand({}).operation,\n\
                 error: new QueueDoesNotExist({ message: 'gone' }).name,\n\
                 modelled: new QueueDoesNotExist({}) instanceof SQSServiceException,\n\
                 package: manifest.name,\n\
                 });\n",
            ::serde_json::json!({
                "client": "SQSClient",
                "command": "GetQueueUrl",
                "error": "QueueDoesNotExist",
                "modelled": true,
                "package": "@aws-sdk/client-sqs",
            }),
        ),
        (
            "another service's client package, with its own commands and error classes",
            "import { S3Client, PutObjectCommand, NoSuchKey } from '@aws-sdk/client-s3';\n\
                 export const handler = async () => ({\n\
                 client: S3Client.name,\n\
                 command: new PutObjectCommand({}).operation,\n\
                 error: new NoSuchKey({}).name,\n\
                 });\n",
            ::serde_json::json!({
                "client": "S3Client",
                "command": "PutObject",
                "error": "NoSuchKey",
            }),
        ),
        (
            "a client package for a service this emulator makes no call to",
            "import { KinesisClient } from '@aws-sdk/client-kinesis';\n\
                 export const handler = async () => ({ client: KinesisClient.name });\n",
            ::serde_json::json!({ "client": "KinesisClient" }),
        ),
        (
            "the document client and its commands",
            "import { DynamoDBDocumentClient, PutCommand } from '@aws-sdk/lib-dynamodb';\n\
                 export const handler = async () => ({\n\
                 from: typeof DynamoDBDocumentClient.from,\n\
                 command: new PutCommand({}).operation,\n\
                 });\n",
            ::serde_json::json!({ "from": "function", "command": "PutItem" }),
        ),
        (
            "the value conversions",
            "import { marshall, unmarshall } from '@aws-sdk/util-dynamodb';\n\
                 export const handler = async () => ({\n\
                 round: unmarshall(marshall({ n: 1, s: 'x' })),\n\
                 });\n",
            ::serde_json::json!({ "round": { "n": 1, "s": "x" } }),
        ),
    ];
    for (case, source, expected) in cases {
        let finished = ran_package(&[("index.mjs", source)], "index.handler", None);
        let actual = returned(&finished, case);
        assert_eq!(
            &actual, expected,
            "case {case:?}: expected {expected}, got {actual}"
        );
    }
}

/// An `import` specifier this runtime cannot resolve fails the way node's own ES module
/// resolver reports it: a BARE specifier names the package that is nowhere, a PATH
/// specifier names the file that was looked for, a `node:` name no runtime supplies is
/// reported as the built-in that does not exist, and each names the module the import was
/// written in. None of them is the class a failed `require` is reported under, because an
/// import resolution is not a require.
#[test]
fn an_import_that_resolves_to_nothing_is_the_module_resolver_failure() {
    // (case, the handler's module, the errorType owed, the errorMessage owed)
    let cases: &[(&str, &str, &str, &str)] = &[
        (
            "an ES module importing a scoped package no runtime supplies",
            "import held from '@aws-sdk/lib-absent';\n\
                 export const handler = async () => held;\n",
            "Error",
            "Cannot find package '@aws-sdk/lib-absent' imported from /var/task/index.mjs",
        ),
        (
            "an ES module importing a bare package the package does not hold",
            "import held from 'left-pad';\nexport const handler = async () => held;\n",
            "Error",
            "Cannot find package 'left-pad' imported from /var/task/index.mjs",
        ),
        (
            "an ES module importing a subpath of a package that is nowhere",
            "import held from 'left-pad/inner.js';\n\
                 export const handler = async () => held;\n",
            "Error",
            "Cannot find package 'left-pad' imported from /var/task/index.mjs",
        ),
        (
            "an ES module importing a relative module the package does not hold",
            "import held from './absent.mjs';\nexport const handler = async () => held;\n",
            "Error",
            "Cannot find module '/var/task/absent.mjs' imported from /var/task/index.mjs",
        ),
        (
            "an ES module importing a core module this runtime does not supply",
            "import held from 'node:absent';\nexport const handler = async () => held;\n",
            "Error",
            "No such built-in module: node:absent",
        ),
    ];
    for (case, source, expected_type, expected_message) in cases {
        let finished = ran_package(&[("index.mjs", source)], "index.handler", None);
        match &finished.completion {
            Completion::Raised {
                error_type,
                error_message,
                ..
            } => {
                assert_eq!(
                    error_type, expected_type,
                    "case {case:?}: expected the class node reports a resolution failure \
                         under, got {error_type} ({error_message})"
                );
                assert_eq!(
                    error_message, expected_message,
                    "case {case:?}: expected {expected_message:?}, got {error_message:?}"
                );
            }
            other => panic!("case {case:?}: expected a raised error, got {other:?}"),
        }
    }
}

/// A `require` of a specifier this runtime cannot resolve fails the way the node runtime
/// reports a module it cannot find — the class of the INITIALIZATION phase, naming the
/// specifier and the chain of files that were requiring.
#[test]
fn a_required_specifier_that_resolves_to_nothing_is_a_module_not_found() {
    let cases: &[(&str, &str, &str)] = &[
        (
            "a CommonJS module requiring a scoped package no runtime supplies",
            "const held = require('@aws-sdk/lib-absent');\nexports.handler = async () => held;\n",
            "@aws-sdk/lib-absent",
        ),
        (
            "a CommonJS module requiring a bare package the package does not hold",
            "const held = require('left-pad');\nexports.handler = async () => held;\n",
            "left-pad",
        ),
        (
            "a CommonJS module requiring a relative module the package does not hold",
            "const held = require('./absent.js');\nexports.handler = async () => held;\n",
            "./absent.js",
        ),
    ];
    for (case, source, specifier) in cases {
        let finished = ran_package(&[("index.js", source)], "index.handler", None);
        match &finished.completion {
            Completion::Raised {
                error_type,
                error_message,
                ..
            } => {
                assert_eq!(
                    error_type, "Runtime.ImportModuleError",
                    "case {case:?}: expected the class of a module that would not import, \
                         got {error_type} ({error_message})"
                );
                assert!(
                    error_message
                        .starts_with(&format!("Error: Cannot find module '{specifier}'")),
                    "case {case:?}: expected the specifier to be named as the module that \
                         was not found, got {error_message}"
                );
            }
            other => panic!("case {case:?}: expected a raised error, got {other:?}"),
        }
    }
}

/// A package the runtime BUNDLES is a directory of files of the execution environment:
/// resolving it answers the entry FILE inside its own directory, that directory is a
/// directory, and the package's own manifest sits in it where a program that locates a
/// dependency's metadata reads one — one row per package this runtime supplies.
#[test]
fn a_bundled_package_is_a_directory_of_files_at_the_path_it_resolves_to() {
    // The packages the runtime supplies, spanning the forms one takes: a service client,
    // a second service's client, and the two packages that are not a client at all.
    let packages: &[&str] = &[
        "@aws-sdk/client-dynamodb",
        "@aws-sdk/client-s3",
        "@aws-sdk/lib-dynamodb",
        "@aws-sdk/util-dynamodb",
    ];
    let source = "const fs = require('fs');\n\
             const path = require('path');\n\
             exports.handler = async (event) => {\n\
                 const resolved = require.resolve(event.package);\n\
                 const directory = path.dirname(resolved);\n\
                 // Where a program that reads a dependency's own metadata looks for it: up\n\
                 // from the file the package resolved to, until a manifest is found.\n\
                 let walked = null;\n\
                 for (let at = directory; walked === null; at = path.dirname(at)) {\n\
                     const candidate = path.join(at, 'package.json');\n\
                     if (fs.existsSync(candidate)) { walked = candidate; break; }\n\
                     if (at === '/') { break; }\n\
                 }\n\
                 return {\n\
                     resolved,\n\
                     directory,\n\
                     walked,\n\
                     manifest: JSON.parse(fs.readFileSync(walked, 'utf8')),\n\
                     isDirectory: fs.statSync(directory).isDirectory(),\n\
                     isFile: fs.statSync(resolved).isFile(),\n\
                     listed: fs.readdirSync(directory).sort(),\n\
                 };\n\
             };";
    for package in packages {
        let event = ::serde_json::json!({ "package": package }).to_string();
        let finished = ran(source, "index.handler", Some(&event));
        let actual = returned(&finished, package);
        let directory = format!("/var/runtime/node_modules/{package}");
        let expected = ::serde_json::json!({
            "resolved": format!("{directory}/index.js"),
            "directory": directory,
            "walked": format!("{directory}/package.json"),
            "manifest": {
                "name": package,
                "version": "3.0.0",
                "main": "index.js",
            },
            "isDirectory": true,
            "isFile": true,
            "listed": ["index.js", "package.json"],
        });
        assert_eq!(
            actual, expected,
            "case {package:?}: expected the bundled package to be a directory holding its \
                 manifest and the entry that manifest names, got {actual}"
        );
    }
}

/// The MAJOR version and the release a `Runtime` identifier names — one row per form
/// the identifier takes in the model's own value set (`smithy_query(query="shape",
/// shape="Runtime")`).
#[test]
fn a_runtime_identifier_names_the_release_the_run_reports() {
    let cases: &[(&str, &str, &str)] = &[
        ("nodejs22.x", "22", "22.0.0"),
        ("nodejs20.x", "20", "20.0.0"),
        ("nodejs18.x", "18", "18.0.0"),
        ("nodejs8.10", "8", "8.10.0"),
        ("nodejs4.3-edge", "4", "4.3.0"),
        ("nodejs", "", "0.0.0"),
    ];
    for (runtime, major, version) in cases {
        let actual = (node_major(runtime), node_version(runtime));
        assert_eq!(
            (actual.0.as_str(), actual.1.as_str()),
            (*major, *version),
            "case {runtime:?}: expected major {major:?} and version {version:?}, got \
                 {actual:?}"
        );
    }
}

/// RULE: a core module this runtime supplies states the NAMES the managed Node release
/// documents it exports, so an `import { X } from 'node:<module>'` of a documented binding
/// LINKS and `X` is the value the module holds under that name — including for a module whose
/// whole capability this runtime has none of, where only the CALL that needs the capability is
/// refused.
///
/// The rows differ along what the rule generalises over: which module the bindings come from
/// (a PURE one and one of the absent-capability group), whether they are functions or classes,
/// how many modules one handler imports from at once, and the form the import takes (named
/// bindings, a namespace, the default object). The names asserted are the ones Node's own
/// documentation lists for `util` ("util.debuglog(section[, callback])", "util.debug" — "an
/// alias for util.debuglog", "util.format", "util.isDeepStrictEqual", "util.promisify") and
/// for `http2` ("Class: Http2ServerRequest", "Class: Http2ServerResponse", "Class:
/// Http2Stream", "Class: Http2SecureServer", "http2.connect"), none of which the module
/// registry derives: a name a module does not export cannot be imported, which the last row
/// pins.
#[test]
fn a_documented_core_module_binding_is_importable_by_name() {
    let cases: &[ModuleCase<'_>] = &[
        (
            "the diagnostic logger and its documented alias, beside the formatter",
            &[(
                "index.mjs",
                "import { debuglog, debug, format, isDeepStrictEqual } from 'node:util';\n\
                 export const handler = async () => ({\n\
                     debuglog: typeof debuglog,\n\
                     sectionLogger: typeof debug,\n\
                     logger: typeof debuglog('probe'),\n\
                     enabled: debuglog('probe').enabled,\n\
                     formatted: format('%s=%d', 'n', 7),\n\
                     equal: isDeepStrictEqual({ a: [1, 2] }, { a: [1, 2] }),\n\
                     unequal: isDeepStrictEqual({ a: [1, 2] }, { a: [1, 3] }) });\n",
            )],
            r#"{"debuglog":"function","sectionLogger":"function","logger":"function",
                "enabled":false,"formatted":"n=7","equal":true,"unequal":false}"#,
        ),
        (
            "the classes of a module whose capability this runtime has none of",
            &[(
                "index.mjs",
                "import { Http2ServerRequest, Http2ServerResponse, Http2Stream, \
                 Http2SecureServer, connect } from 'node:http2';\n\
                 export const handler = async () => ({\n\
                     serverRequest: typeof Http2ServerRequest,\n\
                     serverResponse: typeof Http2ServerResponse,\n\
                     stream: typeof Http2Stream,\n\
                     secureServer: typeof Http2SecureServer,\n\
                     connect: typeof connect });\n",
            )],
            r#"{"serverRequest":"function","serverResponse":"function","stream":"function",
                "secureServer":"function","connect":"function"}"#,
        ),
        (
            "both modules imported by one handler, as the reported run does",
            &[(
                "index.mjs",
                "import { debuglog, debug } from 'node:util';\n\
                 import { Http2ServerRequest, Http2ServerResponse } from 'node:http2';\n\
                 export const handler = async () => ({\n\
                     debuglog: typeof debuglog,\n\
                     sectionLogger: typeof debug,\n\
                     serverRequest: typeof Http2ServerRequest,\n\
                     serverResponse: typeof Http2ServerResponse });\n",
            )],
            r#"{"debuglog":"function","sectionLogger":"function",
                "serverRequest":"function","serverResponse":"function"}"#,
        ),
        (
            "the same bindings reached through the namespace and the default object",
            &[(
                "index.mjs",
                "import * as http2 from 'node:http2';\n\
                 import util from 'node:util';\n\
                 export const handler = async () => ({\n\
                     serverRequest: typeof http2.Http2ServerRequest,\n\
                     serverResponse: typeof http2.Http2ServerResponse,\n\
                     debuglog: typeof util.debuglog,\n\
                     sectionLogger: typeof util.debug });\n",
            )],
            r#"{"serverRequest":"function","serverResponse":"function",
                "debuglog":"function","sectionLogger":"function"}"#,
        ),
        (
            // The import LOADS and the object reports what it was built with; what needs the
            // session this runtime holds none of is the write, which is refused as the system
            // call that is not there.
            "an instance of one of those classes, whose write is the refused call",
            &[(
                "index.mjs",
                "import { Http2ServerResponse } from 'node:http2';\n\
                 export const handler = async () => {\n\
                     const response = new Http2ServerResponse(null);\n\
                     response.setHeader('content-type', 'application/json');\n\
                     let refused = null;\n\
                     try { response.write('{}'); } catch (error) { refused = error.code; }\n\
                     return { header: response.getHeader('content-type'),\n\
                         status: response.statusCode, refused };\n\
                 };\n",
            )],
            r#"{"header":"application/json","status":200,"refused":"ENOSYS"}"#,
        ),
    ];
    for (case, entries, expected) in cases {
        let finished = ran_package(entries, "index.handler", None);
        let actual = returned(&finished, case);
        let wanted: ::serde_json::Value =
            ::serde_json::from_str(expected).expect("the expected JSON");
        assert_eq!(
            actual, wanted,
            "case {case}: expected {wanted}, got {actual}"
        );
    }

    // The control: a name no module of this runtime exports cannot be imported, so the row
    // above is about the names the modules really hold rather than about an import that
    // resolves anything.
    let undocumented = ran_package(
        &[(
            "index.mjs",
            "import { aNameNoCoreModuleExports } from 'node:util';\n\
             export const handler = async () => ({ linked: true });\n",
        )],
        "index.handler",
        None,
    );
    assert!(
        !matches!(undocumented.completion, Completion::Returned(_)),
        "case {:?}: expected the import of a name the module does not export to fail, got {:?}",
        "an undocumented binding",
        undocumented.completion
    );
}

/// RULE: a readable stream is PULLED — `_read` is called again after each value its source
/// pushes — so a source that hands over one value per call runs to its end and the stream's
/// `end` is emitted.
///
/// The rows differ along how the program takes what the source produces: the event, the
/// asynchronous iteration over it, and the pipe into a sink. Each row's source is the shape
/// every node guide writes, one `push` per `_read`, which is what the pull model is for.
#[test]
fn a_readable_source_is_pulled_until_it_ends() {
    let cases: &[(&str, &str, &str)] = &[
        (
            "a source taken by the data event",
            r#"
const util = require('util');
const stream = require('stream');
function Counter(options) { stream.Readable.call(this, options); this.left = 3; }
util.inherits(Counter, stream.Readable);
Counter.prototype._read = function () {
    if (this.left === 0) { this.push(null); return; }
    this.left -= 1;
    this.push(String(this.left));
};
exports.handler = async () => {
    const seen = [];
    const held = new Counter();
    await new Promise((resolve, reject) => {
        held.on('data', (chunk) => seen.push(String(chunk)));
        held.on('end', resolve);
        held.on('error', reject);
    });
    return { seen };
};
"#,
            r#"{"seen":["2","1","0"]}"#,
        ),
        (
            "a source taken by asynchronous iteration",
            r#"
const util = require('util');
const stream = require('stream');
function Counter(options) { stream.Readable.call(this, options); this.left = 2; }
util.inherits(Counter, stream.Readable);
Counter.prototype._read = function () {
    if (this.left === 0) { this.push(null); return; }
    this.left -= 1;
    this.push('x' + String(this.left));
};
exports.handler = async () => {
    const seen = [];
    for await (const chunk of new Counter()) { seen.push(String(chunk)); }
    return { seen };
};
"#,
            r#"{"seen":["x1","x0"]}"#,
        ),
        (
            "a source piped into a sink",
            r#"
const util = require('util');
const stream = require('stream');
function Counter(options) { stream.Readable.call(this, options); this.left = 4; }
util.inherits(Counter, stream.Readable);
Counter.prototype._read = function () {
    if (this.left === 0) { this.push(null); return; }
    this.left -= 1;
    this.push(String(this.left));
};
exports.handler = async () => {
    const written = [];
    const sink = new stream.Writable({
        write(chunk, encoding, done) { written.push(String(chunk)); done(); }
    });
    await new Promise((resolve, reject) => {
        sink.on('finish', resolve);
        sink.on('error', reject);
        new Counter().pipe(sink);
    });
    return { written };
};
"#,
            r#"{"written":["3","2","1","0"]}"#,
        ),
        (
            // The control: a source that pushes NOTHING when asked is not asked again until
            // something is pushed, so a stream waiting on its source is not a spin.
            "a source that pushes its values on a later turn",
            r#"
const stream = require('stream');
exports.handler = async () => {
    const seen = [];
    const held = new stream.Readable();
    let asked = 0;
    held._read = function () {
        asked += 1;
        if (asked > 1) { return; }
        Promise.resolve().then(() => { held.push('one'); held.push('two'); held.push(null); });
    };
    await new Promise((resolve, reject) => {
        held.on('data', (chunk) => seen.push(String(chunk)));
        held.on('end', resolve);
        held.on('error', reject);
    });
    return { seen };
};
"#,
            r#"{"seen":["one","two"]}"#,
        ),
    ];
    for (case, source, expected) in cases {
        let finished = ran(source, "index.handler", None);
        let actual = returned(&finished, case);
        let wanted: ::serde_json::Value =
            ::serde_json::from_str(expected).expect("the expected JSON");
        assert_eq!(
            actual, wanted,
            "case {case}: expected {wanted}, got {actual}"
        );
    }
}

/// What a run came to, as the class and the message it reports — or a panic naming what it
/// came to instead.
fn raised_as(finished: &Finished, case: &str) -> (String, String) {
    match &finished.completion {
        Completion::Raised {
            error_type,
            error_message,
            ..
        } => (error_type.clone(), error_message.clone()),
        other => panic!("case {case:?}: expected a raised error, got {other:?}"),
    }
}

/// One row of the handler-signature table: the case, the release line, the package's entries
/// and the class and message a refusal reports — `None` for a signature the line serves.
type SignatureCase<'a> = (
    &'a str,
    &'a str,
    &'a [(&'a str, &'a str)],
    Option<(&'a str, &'a str)>,
);

/// A release line that has REMOVED the callback contract refuses a handler WRITTEN against it
/// — one declaring the callback as its third parameter — rather than calling it: the refusal
/// states that the support is gone and that the handler has to be rewritten, and it is the
/// same whatever the handler would have done with the callback.
///
/// One row per form the signature is written in (CommonJS and ES module, arrow and function,
/// a handler that declares more parameters still), per release line, and per signature the
/// line does serve — a handler that returns its answer, and a response-streaming one, whose
/// third parameter is the context rather than a callback.
#[test]
fn a_release_line_that_removed_the_callback_contract_refuses_a_callback_handler() {
    let refused = Some((
        "Runtime.CallbackHandlerDeprecated",
        "ERROR: AWS Lambda has removed support for callback-based function handlers starting \
         with Node.js 24. You need to modify this function to use a supported handler \
         signature to use Node.js 24 or later. For more information see \
         https://docs.aws.amazon.com/lambda/latest/dg/nodejs-handler.html.",
    ));
    let cases: &[SignatureCase<'_>] = &[
        (
            "an arrow handler declaring the callback, on a line that removed it",
            "nodejs24.x",
            &[(
                "index.js",
                "exports.handler = (event, context, callback) => \
                 callback(null, { product: event.x * event.y });",
            )],
            refused,
        ),
        (
            "an ES module handler declaring the callback, on a line that removed it",
            "nodejs24.x",
            &[(
                "index.mjs",
                "export const handler = (event, context, callback) => \
                 callback(null, { ok: true });\n",
            )],
            refused,
        ),
        (
            "a function handler declaring the callback and never calling it",
            "nodejs24.x",
            &[(
                "index.js",
                "exports.handler = function (event, context, callback) { return; };",
            )],
            refused,
        ),
        (
            "a handler declaring a fourth parameter beside the callback",
            "nodejs24.x",
            &[(
                "index.js",
                "exports.handler = function (event, context, callback, extra) { \
                 callback(null, {}); };",
            )],
            refused,
        ),
        (
            "the same signature on a line that still carries the callback",
            "nodejs20.x",
            &[(
                "index.js",
                "exports.handler = (event, context, callback) => \
                 callback(null, { via: 'callback' });",
            )],
            None,
        ),
        (
            "a handler that returns its answer, on the line that removed the callback",
            "nodejs24.x",
            &[(
                "index.js",
                "exports.handler = async (event) => ({ via: 'return' });",
            )],
            None,
        ),
        (
            // Such a handler is called with the stream BETWEEN the event and the context, so
            // its third parameter is the context and the signature is not a callback one.
            "a response-streaming handler of three parameters",
            "nodejs24.x",
            &[(
                "index.js",
                "exports.handler = awslambda.streamifyResponse(\
                 async (event, responseStream, context) => { \
                 responseStream.write('streamed'); responseStream.end(); });",
            )],
            None,
        ),
    ];
    for (case, runtime, entries, refusal) in cases {
        let finished = ran_on(runtime, entries, "index.handler", None, &BTreeMap::new());
        let Some((owed_type, owed_message)) = refusal else {
            assert!(
                !matches!(finished.completion, Completion::Raised { .. }),
                "case {case:?}: a signature the line serves must run, got {:?}",
                finished.completion
            );
            continue;
        };
        let (error_type, error_message) = raised_as(&finished, case);
        assert_eq!(
            (error_type.as_str(), error_message.as_str()),
            (*owed_type, *owed_message),
            "case {case:?}: expected the refusal {owed_type}/{owed_message}, got \
             {error_type}/{error_message}"
        );
    }
}

/// A call of a member an object does not carry names the EXPRESSION the call was written as in
/// front of the failure, whatever the member and whatever module system the file is in: the
/// completion methods a release line that dropped the non-async contract no longer puts on the
/// context are such members, and so is any other.
///
/// One row per member called, per module system the caller is written in, and per line of the
/// file the call is written on.
#[test]
fn a_call_of_a_member_that_is_not_there_names_the_expression_it_was_written_as() {
    // (the case, the handler's file, its source, the message owed)
    let cases: &[(&str, &str, &str, &str)] = &[
        (
            "context.succeed from a CommonJS handler",
            "index.js",
            "exports.handler = async (event, context) => { context.succeed({ ok: true }); };",
            "context.succeed is not a function",
        ),
        (
            "context.done from a CommonJS handler",
            "index.js",
            "exports.handler = async (event, context) => { context.done(null, {}); };",
            "context.done is not a function",
        ),
        (
            "context.fail from a CommonJS handler, handed an error it constructs",
            "index.js",
            "exports.handler = async (event, context) => { context.fail(new Error('x')); };",
            "context.fail is not a function",
        ),
        (
            "context.succeed awaited, which is how the engine names the list and not the call",
            "index.mjs",
            "export const handler = async (event, context) => {\n    await context.succeed({});\n};\n",
            "context.succeed is not a function",
        ),
        (
            "context.done handed an object literal, from an ES module handler",
            "index.mjs",
            "export const handler = async (event, context) => {\n\
             \x20   context.done(null, { ok: true, deep: { nested: [1, 2] } });\n};\n",
            "context.done is not a function",
        ),
        (
            "context.succeed from an ES module handler",
            "index.mjs",
            "export const handler = async (event, context) => { context.succeed({}); };\n",
            "context.succeed is not a function",
        ),
        (
            "context.done from an ES module handler, called on its second line",
            "index.mjs",
            "export const handler = async (event, context) => {\n    context.done(null, {});\n};\n",
            "context.done is not a function",
        ),
        (
            "a member of the event, which no runtime puts there either",
            "index.mjs",
            "export const handler = async (event) => event.notThere();\n",
            "event.notThere is not a function",
        ),
    ];
    for (case, file, source, owed) in cases {
        let finished = ran_on(
            "nodejs24.x",
            &[(file, source)],
            "index.handler",
            None,
            &BTreeMap::new(),
        );
        let (error_type, error_message) = raised_as(&finished, case);
        assert_eq!(
            (error_type.as_str(), error_message.as_str()),
            ("TypeError", *owed),
            "case {case:?}: expected TypeError/{owed}, got {error_type}/{error_message}"
        );
    }
}

/// One row of the named-import table: the case, the entries beside the handler, the specifier
/// the import writes, the name it asks for, and the refusal owed.
type ImportCase<'a> = (&'a str, &'a [(&'a str, &'a str)], &'a str, &'a str, String);

/// A name an imported COMMONJS module does not bind is refused the way a node runtime words
/// that refusal for a CommonJS module: such a module states no exports, so the names an
/// `import { name } from` of one binds are read off its source, and a name no reading of the
/// source can find is reported as the limit it is — naming the module as the import WROTE it
/// and the default import that always works. A module the loader links as an ES module states
/// its exports, so a name missing from one is reported as the missing export it is.
///
/// One row per way the name is unstated, per form the specifier is written in, and per kind of
/// module the import names.
#[test]
fn a_named_import_a_commonjs_module_does_not_bind_is_refused_as_node_words_it() {
    /// The refusal a node runtime words for a name a COMMONJS module does not bind.
    fn commonjs_refusal(name: &str, specifier: &str) -> String {
        format!(
            "Named export '{name}' not found. The requested module '{specifier}' is a CommonJS \
             module, which may not support all module.exports as named exports.\nCommonJS \
             modules can always be imported via the default export, for example using:\n\n\
             import pkg from '{specifier}';\nconst {{ {name} }} = pkg;\n"
        )
    }
    /// And the one it words for a module that STATES its exports.
    fn module_refusal(name: &str, specifier: &str) -> String {
        format!("The requested module '{specifier}' does not provide an export named '{name}'")
    }
    // (the case, the entries beside the handler, the specifier, the name imported, the refusal)
    let cases: &[ImportCase<'_>] = &[
        (
            "a bare dependency whose export is copied from another object",
            &[(
                "node_modules/cjs-opaque/index.js",
                "module.exports = Object.assign({}, { greet: () => 'hi' });\n",
            )],
            "cjs-opaque",
            "greet",
            commonjs_refusal("greet", "cjs-opaque"),
        ),
        (
            "a bare dependency whose export is a key it computes while it runs",
            &[(
                "node_modules/cjs-opaque/index.js",
                "var name = 'hid' + 'den';\nexports[name] = function () { return 'x'; };\n",
            )],
            "cjs-opaque",
            "hidden",
            commonjs_refusal("hidden", "cjs-opaque"),
        ),
        (
            "a CommonJS file imported by a relative path",
            &[(
                "beside.cjs",
                "Object.assign(exports, { opaque: function () { return 'x'; } });\n",
            )],
            "./beside.cjs",
            "opaque",
            commonjs_refusal("opaque", "./beside.cjs"),
        ),
        (
            "a name no CommonJS dependency mentions at all",
            &[(
                "node_modules/cjs-opaque/index.js",
                "exports.present = function () { return 'x'; };\n",
            )],
            "cjs-opaque",
            "absent",
            commonjs_refusal("absent", "cjs-opaque"),
        ),
        (
            "a core module, whose exports the runtime states",
            &[],
            "node:util",
            "aNameNoCoreModuleExports",
            module_refusal("aNameNoCoreModuleExports", "node:util"),
        ),
    ];
    for (case, extra, specifier, imported, owed) in cases {
        let dependent =
            format!("import {{ {imported} }} from '{specifier}';\nexport const read = {imported};\n");
        let mut entries: Vec<(&str, &str)> = vec![
            ("index.mjs", IMPORTING_HANDLER),
            ("dependent.mjs", dependent.as_str()),
        ];
        entries.extend_from_slice(extra);
        let finished = ran_on(
            "nodejs22.x",
            &entries,
            "index.handler",
            None,
            &BTreeMap::new(),
        );
        let actual = returned(&finished, case);
        assert_eq!(
            actual,
            ::serde_json::json!({ "name": "SyntaxError", "message": owed }),
            "case {case:?}: expected the refusal {owed:?}, got {actual}"
        );
    }

    // And the control: a module that only MENTIONS such an import — in a comment and in a
    // template literal, where no statement is stated — binds nothing from it and is linked,
    // because the names a module binds are the ones its statements bind.
    const MENTIONING: &str = "// import { greet } from 'cjs-opaque';\n\
         /*\nimport { greet } from 'cjs-opaque';\n*/\n\
         export const read = () => `\nimport { greet } from 'cjs-opaque';\n`;\n";
    let finished = ran_on(
        "nodejs22.x",
        &[
            ("index.mjs", IMPORTING_HANDLER),
            ("dependent.mjs", MENTIONING),
            (
                "node_modules/cjs-opaque/index.js",
                "module.exports = Object.assign({}, { greet: () => 'hi' });\n",
            ),
        ],
        "index.handler",
        None,
        &BTreeMap::new(),
    );
    let actual = returned(&finished, "an import named only in a comment and a template");
    assert_eq!(
        actual,
        ::serde_json::json!({ "linked": "function" }),
        "case {:?}: expected the module to link, got {actual}",
        "an import named only in a comment and a template"
    );
}

/// The handler the named-import rows run: it imports the module whose own import is the one
/// under test, and reports the class and the message that import failed with — or, where the
/// import links, that the module's export is there.
const IMPORTING_HANDLER: &str = "export const handler = async () => {\n\
     \x20   try {\n\
     \x20       const held = await import('./dependent.mjs');\n\
     \x20       return { linked: typeof held.read };\n\
     \x20   } catch (error) {\n\
     \x20       return { name: error.name, message: error.message };\n\
     \x20   }\n\
     };\n";

/// A `require` of a file the module system states is an ES MODULE loads that module and
/// answers its NAMESPACE, where the function's own `NODE_OPTIONS` asks for such a require to be
/// served; a runtime that was not asked refuses the call instead, because a module is not a
/// script the CommonJS loader compiles.
///
/// One row per what makes the file a module (its suffix, the nearest manifest's `type`), per
/// what the requiring code reads off it (a named export, the default, the namespace itself),
/// and per whether the option was given.
#[test]
fn a_require_of_an_es_module_is_served_where_the_function_asked_for_it() {
    /// The module the rows require, stating a named export and a default.
    const SHAPES: &str = "export function perimeter(side) { return 4 * side; }\n\
         export default { kind: 'shapes' };\n";
    // (the case, the entries, the answer owed)
    let cases: &[ModuleCase<'_>] = &[
        (
            "a .mjs file required for a named export",
            &[
                (
                    "index.js",
                    "const shapes = require('./shapes.mjs');\n\
                     exports.handler = async (event) => ({ perimeter: shapes.perimeter(5) });\n",
                ),
                ("shapes.mjs", SHAPES),
            ],
            r#"{"perimeter":20}"#,
        ),
        (
            "the namespace a require of one answers with",
            &[
                (
                    "index.js",
                    "const shapes = require('./shapes.mjs');\n\
                     exports.handler = async () => ({ kind: shapes.default.kind, \
                     named: typeof shapes.perimeter });\n",
                ),
                ("shapes.mjs", SHAPES),
            ],
            r#"{"kind":"shapes","named":"function"}"#,
        ),
        (
            "a .js file a manifest declares to be a module",
            &[
                (
                    "index.cjs",
                    "const shapes = require('./module/shapes.js');\n\
                     exports.handler = async () => ({ perimeter: shapes.perimeter(3) });\n",
                ),
                ("module/package.json", "{ \"type\": \"module\" }"),
                ("module/shapes.js", SHAPES),
            ],
            r#"{"perimeter":12}"#,
        ),
        (
            "the one module instance, reached by both a require and an import",
            &[
                (
                    "index.js",
                    "const counter = require('./counter.mjs');\n\
                     exports.handler = async () => {\n\
                     counter.bump();\n\
                     const imported = await import('./counter.mjs');\n\
                     imported.bump();\n\
                     return { count: counter.count() };\n\
                     };\n",
                ),
                (
                    "counter.mjs",
                    "let seen = 0;\nexport function bump() { seen += 1; }\n\
                     export function count() { return seen; }\n",
                ),
            ],
            r#"{"count":2}"#,
        ),
    ];
    let mut asked = BTreeMap::new();
    asked.insert(
        "NODE_OPTIONS".to_string(),
        "--experimental-require-module".to_string(),
    );
    for (case, entries, expected) in cases {
        let finished = ran_on("nodejs24.x", entries, "index.handler", None, &asked);
        let actual = returned(&finished, case);
        let wanted: ::serde_json::Value =
            ::serde_json::from_str(expected).expect("the expected JSON");
        assert_eq!(
            actual, wanted,
            "case {case:?}: expected {wanted}, got {actual}"
        );
    }

    // And the control: the same package, with the option the function did not give. The call
    // is refused naming the module, the file it was made in and the import that does load one.
    let unasked: &[(&str, &str)] = &[
        (
            "index.js",
            "const shapes = require('./shapes.mjs');\n\
             exports.handler = async () => ({ perimeter: shapes.perimeter(5) });\n",
        ),
        ("shapes.mjs", SHAPES),
    ];
    let finished = ran_on(
        "nodejs24.x",
        unasked,
        "index.handler",
        None,
        &BTreeMap::new(),
    );
    let (error_type, error_message) = raised_as(&finished, "no option");
    assert_eq!(
        (error_type.as_str(), error_message.as_str()),
        (
            "Error",
            "require() of ES Module /var/task/shapes.mjs from /var/task/index.js not \
             supported.\nInstead change the require of /var/task/shapes.mjs to a dynamic \
             import() which is available in all CommonJS modules."
        ),
        "case {:?}: expected the refusal node words for a require of a module, got \
         {error_type}/{error_message}",
        "a require of an ES module the function did not ask to be served"
    );
}

/// RULE: a program that installs `Error.prepareStackTrace` is handed the error's frames as
/// CALL SITES carrying every reading a node runtime defines on one, and a program that saves
/// the property and puts it back installs the same hook again rather than a wrapper around it.
#[test]
fn a_prepared_stack_hands_over_whole_call_sites() {
    let source = r#"
const READINGS = ['getThis', 'getTypeName', 'getFunction', 'getFunctionName',
    'getMethodName', 'getFileName', 'getLineNumber', 'getColumnNumber', 'getEvalOrigin',
    'isToplevel', 'isEval', 'isNative', 'isConstructor', 'isAsync', 'isPromiseAll',
    'getPromiseIndex', 'getScriptNameOrSourceURL', 'toString'];

const framesOf = () => {
    try {
        function inner() { throw new Error('boom'); }
        inner();
    } catch (error) { return error.stack; }
    return null;
};

exports.handler = async () => {
    Error.prepareStackTrace = function (error, frames) { return frames; };
    let read = null;
    let restored = null;
    try {
        read = framesOf();
        // Saved and put back, which is what a program that installs a hook of its own around
        // another one does: the frames must still be whole.
        const held = Error.prepareStackTrace;
        Error.prepareStackTrace = held;
        restored = framesOf();
    } finally { Error.prepareStackTrace = undefined; }
    const describe = (frames) => {
        const first = Array.isArray(frames) && frames.length > 0 ? frames[0] : null;
        return {
            structured: Array.isArray(frames),
            missing: first === null
                ? READINGS
                : READINGS.filter((name) => typeof first[name] !== 'function'),
            // Every reading is CALLED, so a frame answering one with a failure is not
            // reported as a frame that carries it.
            called: first === null ? null : READINGS.map((name) => typeof first[name]()).length,
            named: first === null ? null : first.getFunctionName(),
            line: first === null ? null : typeof first.getLineNumber(),
            text: first === null ? null : typeof String(first)
        };
    };
    return { read: describe(read), restored: describe(restored) };
};
"#;
    let finished = ran(source, "index.handler", None);
    let answered = returned(&finished, "a prepared stack");
    for taken in ["read", "restored"] {
        let held = &answered[taken];
        assert_eq!(
            held["structured"],
            ::serde_json::json!(true),
            "case {taken:?}: expected the frames as objects, got {answered}"
        );
        assert_eq!(
            held["missing"],
            ::serde_json::json!([]),
            "case {taken:?}: every reading a node call site carries must be there, got \
             {answered}"
        );
        assert_eq!(
            held["called"],
            ::serde_json::json!(18),
            "case {taken:?}: every reading must answer when called, got {answered}"
        );
        assert_eq!(
            held["named"],
            ::serde_json::json!("inner"),
            "case {taken:?}: the innermost frame is the function that threw, got {answered}"
        );
        assert_eq!(
            held["line"],
            ::serde_json::json!("number"),
            "case {taken:?}: a frame states the line it is at, got {answered}"
        );
        assert_eq!(
            held["text"],
            ::serde_json::json!("string"),
            "case {taken:?}: a frame writes itself as the line of a stack, got {answered}"
        );
    }
}

/// RULE: a formatter asked for a locale this runtime carries data for RESOLVES to that locale
/// and renders with that locale's own conventions — its grouping and decimal separators, the
/// order its numeric date writes its fields in, the symbol it writes a currency with and the
/// fraction digits that currency carries, whether the number is read whole or part by part —
/// and `supportedLocalesOf` reports every requested locale the data covers.
///
/// The rows differ along the locale, which is what the rule generalises over: the default one,
/// a locale whose currency has no minor unit and whose date is written year first, two whose
/// separators are the other way round, one whose currency symbol follows the amount, one whose
/// integer groups are not all three digits, a tag naming no region of its own, and a tag naming
/// a region the catalog does not carry — which resolves to the default rather than being
/// rendered under another region's conventions. The last rows are locales no part of the defect
/// cited.
#[test]
fn a_formatter_renders_the_locale_it_was_asked_for() {
    /// One row: the locale asked for, the currency, and what that locale's own conventions
    /// write — the resolved tag, the grouped amount, the currency amount, the numeric date,
    /// and the parts the currency amount is made of.
    struct Row {
        locale: &'static str,
        currency: &'static str,
        resolved: &'static str,
        grouped: &'static str,
        amount: &'static str,
        dated: &'static str,
        parts: ::serde_json::Value,
        supported: bool,
    }
    let cases: &[Row] = &[
        Row {
            locale: "en-US",
            currency: "USD",
            resolved: "en-US",
            grouped: "1,234,567.89",
            amount: "$1,234.00",
            dated: "1/2/2026",
            parts: ::serde_json::json!([
                ["currency", "$"],
                ["integer", "1"],
                ["group", ","],
                ["integer", "234"],
                ["decimal", "."],
                ["fraction", "00"]
            ]),
            supported: true,
        },
        Row {
            locale: "ja-JP",
            currency: "JPY",
            resolved: "ja-JP",
            grouped: "1,234,567.89",
            amount: "￥1,234",
            dated: "2026/1/2",
            parts: ::serde_json::json!([
                ["currency", "￥"],
                ["integer", "1"],
                ["group", ","],
                ["integer", "234"]
            ]),
            supported: true,
        },
        Row {
            locale: "de-DE",
            currency: "EUR",
            resolved: "de-DE",
            grouped: "1.234.567,89",
            amount: "1.234,00\u{a0}€",
            dated: "2.1.2026",
            parts: ::serde_json::json!([
                ["integer", "1"],
                ["group", "."],
                ["integer", "234"],
                ["decimal", ","],
                ["fraction", "00"],
                ["literal", "\u{a0}"],
                ["currency", "€"]
            ]),
            supported: true,
        },
        Row {
            locale: "fr-FR",
            currency: "EUR",
            resolved: "fr-FR",
            grouped: "1\u{202f}234\u{202f}567,89",
            amount: "1\u{202f}234,00\u{a0}€",
            dated: "2/1/2026",
            parts: ::serde_json::json!([
                ["integer", "1"],
                ["group", "\u{202f}"],
                ["integer", "234"],
                ["decimal", ","],
                ["fraction", "00"],
                ["literal", "\u{a0}"],
                ["currency", "€"]
            ]),
            supported: true,
        },
        Row {
            locale: "pt-BR",
            currency: "BRL",
            resolved: "pt-BR",
            grouped: "1.234.567,89",
            amount: "R$\u{a0}1.234,00",
            dated: "2/1/2026",
            parts: ::serde_json::json!([
                ["currency", "R$"],
                ["literal", "\u{a0}"],
                ["integer", "1"],
                ["group", "."],
                ["integer", "234"],
                ["decimal", ","],
                ["fraction", "00"]
            ]),
            supported: true,
        },
        Row {
            locale: "en-IN",
            currency: "INR",
            resolved: "en-IN",
            grouped: "12,34,567.89",
            amount: "₹1,234.00",
            dated: "2/1/2026",
            parts: ::serde_json::json!([
                ["currency", "₹"],
                ["integer", "1"],
                ["group", ","],
                ["integer", "234"],
                ["decimal", "."],
                ["fraction", "00"]
            ]),
            supported: true,
        },
        // A tag naming no region of its own is answered by the catalog's locale of that
        // language, and resolves to the tag that was asked for.
        Row {
            locale: "ja",
            currency: "JPY",
            resolved: "ja",
            grouped: "1,234,567.89",
            amount: "￥1,234",
            dated: "2026/1/2",
            parts: ::serde_json::json!([
                ["currency", "￥"],
                ["integer", "1"],
                ["group", ","],
                ["integer", "234"]
            ]),
            supported: true,
        },
        // ... and a tag naming a REGION the catalog does not carry resolves to the default
        // rather than to another region of its language, and is not reported as supported.
        Row {
            locale: "en-AU",
            currency: "AUD",
            resolved: "en-US",
            grouped: "1,234,567.89",
            amount: "A$1,234.00",
            dated: "1/2/2026",
            parts: ::serde_json::json!([
                ["currency", "A$"],
                ["integer", "1"],
                ["group", ","],
                ["integer", "234"],
                ["decimal", "."],
                ["fraction", "00"]
            ]),
            supported: false,
        },
    ];
    for row in cases {
        let Row {
            locale,
            currency,
            resolved,
            grouped,
            amount,
            dated,
            parts,
            supported,
        } = row;
        let source = format!(
            "exports.handler = async () => ({{\n\
                 resolved: new Intl.NumberFormat('{locale}').resolvedOptions().locale,\n\
                 grouped: new Intl.NumberFormat('{locale}').format(1234567.89),\n\
                 amount: new Intl.NumberFormat('{locale}', {{ style: 'currency', \
                     currency: '{currency}' }}).format(1234),\n\
                 parts: new Intl.NumberFormat('{locale}', {{ style: 'currency', \
                     currency: '{currency}' }}).formatToParts(1234)\n\
                     .map((part) => [part.type, part.value]),\n\
                 dated: new Intl.DateTimeFormat('{locale}', {{ timeZone: 'UTC' }})\n\
                     .format(new Date('2026-01-02T03:04:05Z')),\n\
                 supported: Intl.NumberFormat.supportedLocalesOf(['{locale}', 'zz-ZZ'])\n\
             }});"
        );
        let finished = ran(&source, "index.handler", None);
        let answered = returned(&finished, locale);
        assert_eq!(
            answered["resolved"],
            ::serde_json::json!(resolved),
            "case {locale:?}: expected the request to resolve to {resolved:?}, got {answered}"
        );
        assert_eq!(
            answered["grouped"],
            ::serde_json::json!(grouped),
            "case {locale:?}: expected {grouped:?}, got {answered}"
        );
        assert_eq!(
            answered["amount"],
            ::serde_json::json!(amount),
            "case {locale:?}: expected {amount:?}, got {answered}"
        );
        assert_eq!(
            &answered["parts"], parts,
            "case {locale:?}: expected the amount's own parts {parts}, got {answered}"
        );
        assert_eq!(
            answered["dated"],
            ::serde_json::json!(dated),
            "case {locale:?}: expected {dated:?}, got {answered}"
        );
        assert_eq!(
            answered["supported"],
            if *supported {
                ::serde_json::json!([locale])
            } else {
                ::serde_json::json!([])
            },
            "case {locale:?}: expected the locale the data covers and no other, got {answered}"
        );
    }
}

/// RULE: the `crypto` core module GENERATES an asymmetric key pair and signs and verifies with
/// it, so a handler doing signing or verification with the core module alone runs: the pair's
/// two halves are the encodings the node interface publishes them in, a signature over a
/// message verifies under the public half, and one over another message does not.
///
/// The rows differ along the kind of pair, which is what the rule generalises over: the
/// Edwards curve, whose scheme hashes the message within itself, and two prime curves, whose
/// signature is made over a digest.
#[test]
fn the_crypto_module_generates_a_key_pair_and_signs_with_it() {
    const PROBE: &str = r#"
const crypto = require('crypto');

exports.handler = async (event) => {
    const { publicKey, privateKey } = crypto.generateKeyPairSync(event.type, event.options);
    const digest = event.digest === '' ? null : event.digest;
    const signature = crypto.sign(digest, Buffer.from(event.message, 'utf8'), privateKey);
    const exported = publicKey.export({ type: 'spki', format: 'pem' });
    return {
        keyType: privateKey.asymmetricKeyType,
        halves: [privateKey.type, publicKey.type],
        pem: exported.indexOf('-----BEGIN PUBLIC KEY-----') === 0,
        der: Buffer.isBuffer(publicKey.export({ type: 'spki', format: 'der' })),
        signed: signature.length > 0,
        verified: crypto.verify(digest, Buffer.from(event.message, 'utf8'), publicKey,
            signature),
        other: crypto.verify(digest, Buffer.from('another message entirely', 'utf8'),
            publicKey, signature),
        // The streaming interface over the same computation signs and verifies the same way.
        streamed: crypto.createVerify(event.digest === '' ? 'sha256' : event.digest)
            .update(Buffer.from(event.message, 'utf8'))
            .verify(publicKey, crypto.createSign(event.digest === '' ? 'sha256' : event.digest)
                .update(Buffer.from(event.message, 'utf8'))
                .sign(privateKey)),
        // The pair's own halves, read back from the TEXT they were exported as: a key the
        // handler brought is the key the library parses, in both encodings.
        imported: crypto.createPrivateKey(privateKey.export({ type: 'pkcs8', format: 'pem' }))
            .export({ type: 'pkcs8', format: 'der' })
            .equals(privateKey.export({ type: 'pkcs8', format: 'der' })),
        importedType: crypto.createPublicKey(exported).asymmetricKeyType,
        // The public half is derived from the private one by the library that implements the
        // algorithm, so the pair's own public half is what a caller derives.
        derived: crypto.createPublicKey(privateKey).export({ type: 'spki', format: 'pem' })
            === exported
    };
};
"#;
    // Each row: the key type, the options the call carries, the digest a signature is made
    // over, and the kind the pair reports itself as.
    let cases: &[(&str, &str, &str, &str)] = &[
        ("ed25519", "{}", "", "ed25519"),
        ("ec", r#"{"namedCurve":"prime256v1"}"#, "sha256", "ec"),
        ("ec", r#"{"namedCurve":"secp384r1"}"#, "sha384", "ec"),
    ];
    for (kind, options, digest, named) in cases {
        let event = format!(
            r#"{{"type":"{kind}","options":{options},"digest":"{digest}",
                 "message":"the message this run signed"}}"#
        );
        let finished = ran(PROBE, "index.handler", Some(&event));
        let case = format!("{kind} {options}");
        let answered = returned(&finished, &case);
        for (reading, expected) in [
            ("keyType", ::serde_json::json!(named)),
            ("halves", ::serde_json::json!(["private", "public"])),
            ("pem", ::serde_json::json!(true)),
            ("der", ::serde_json::json!(true)),
            ("signed", ::serde_json::json!(true)),
            ("verified", ::serde_json::json!(true)),
            ("other", ::serde_json::json!(false)),
            ("streamed", ::serde_json::json!(true)),
            ("imported", ::serde_json::json!(true)),
            ("importedType", ::serde_json::json!(named)),
            ("derived", ::serde_json::json!(true)),
        ] {
            assert_eq!(
                answered[reading], expected,
                "case {case}/{reading}: expected {expected}, got {answered}"
            );
        }
    }
}

/// RULE: the `Temporal` global is defined by the release lines whose own Node build defines
/// it, and a handler on such a line reaches its calendar arithmetic — a date moved across a
/// month boundary, a field outside its month clamped under `constrain` and refused under
/// `reject`. A line that defines no such global has the name undefined.
#[test]
fn the_temporal_global_is_what_the_release_line_defines() {
    const PROBE: &str = r#"
exports.handler = async () => {
    if (typeof Temporal === 'undefined') {
        return { defined: false };
    }
    const impossible = (overflow) => {
        try {
            return Temporal.PlainDate.from({ year: 2026, month: 2, day: 30 }, { overflow })
                .toString();
        } catch (error) { return error.name; }
    };
    const lastOfFebruary = Temporal.PlainDate.from({ year: 2026, month: 2, day: 30 },
        { overflow: 'constrain' });
    return {
        defined: true,
        acrossAMonth: Temporal.PlainDate.from('2026-01-31').add({ days: 1 }).toString(),
        acrossAYear: Temporal.PlainDate.from('2026-12-31').add({ days: 1 }).toString(),
        constrained: impossible('constrain'),
        rejected: impossible('reject'),
        lastDayPlusOne: lastOfFebruary.add({ days: 1 }).toString(),
        monthsOn: Temporal.PlainDate.from('2026-01-31').add({ months: 1 }).toString(),
        daysInMonth: Temporal.PlainDate.from('2028-02-01').daysInMonth,
        dayOfWeek: Temporal.PlainDate.from('2026-01-02').dayOfWeek,
        duration: Temporal.Duration.from({ hours: 1, minutes: 30 }).toString(),
        total: Temporal.Duration.from({ hours: 1, minutes: 30 }).total('minutes'),
        instant: Temporal.Instant.from('2026-01-02T03:04:05Z').epochMilliseconds,
        dateTime: Temporal.PlainDateTime.from('2026-01-02T23:30:00')
            .add({ minutes: 45 }).toString(),
        zone: typeof Temporal.Now.timeZoneId()
    };
};
"#;
    // Each row: the `Runtime` identifier, and whether that line's own build defines the global.
    let cases: &[(&str, bool)] = &[
        ("nodejs18.x", false),
        ("nodejs20.x", false),
        ("nodejs22.x", false),
        ("nodejs24.x", false),
        ("nodejs26.x", true),
    ];
    for (runtime, defined) in cases {
        let finished = ran_on(
            runtime,
            &[("index.js", PROBE)],
            "index.handler",
            None,
            &BTreeMap::new(),
        );
        let answered = returned(&finished, runtime);
        assert_eq!(
            answered["defined"],
            ::serde_json::json!(defined),
            "case {runtime:?}: expected the global to be defined: {defined}, got {answered}"
        );
        if !defined {
            continue;
        }
        // Each reading: what the arithmetic answers, which is the calendar's own answer.
        let readings: &[(&str, ::serde_json::Value)] = &[
            ("acrossAMonth", ::serde_json::json!("2026-02-01")),
            ("acrossAYear", ::serde_json::json!("2027-01-01")),
            ("constrained", ::serde_json::json!("2026-02-28")),
            ("rejected", ::serde_json::json!("RangeError")),
            ("lastDayPlusOne", ::serde_json::json!("2026-03-01")),
            ("monthsOn", ::serde_json::json!("2026-02-28")),
            ("daysInMonth", ::serde_json::json!(29)),
            ("dayOfWeek", ::serde_json::json!(5)),
            ("duration", ::serde_json::json!("PT1H30M")),
            ("total", ::serde_json::json!(90)),
            ("instant", ::serde_json::json!(1_767_323_045_000_i64)),
            ("dateTime", ::serde_json::json!("2026-01-03T00:15:00")),
            ("zone", ::serde_json::json!("string")),
        ];
        for (named, expected) in readings {
            assert_eq!(
                &answered[*named], expected,
                "case {runtime:?}/{named}: expected {expected}, got {answered}"
            );
        }
    }
}

/// RULE: the `http` module a managed runtime supplies publishes the METHOD TABLE its HTTP
/// parser recognises — `http.METHODS`, the sorted array of method names — so a handler or a
/// library that builds its verb set from that table reads an array of names rather than an
/// undefined member.
///
/// The rows differ along the KIND of name probed: a method every HTTP caller sends, one the
/// table carries beyond those, one whose name is not a bare word, one the table does not carry
/// at all, and a name whose only difference from a member is its case — a table that is read
/// case-sensitively, as the names are registered.
#[test]
fn the_http_module_publishes_the_method_table_its_parser_recognises() {
    const PROBE: &str = r#"
const http = require('http');
exports.handler = async () => {
    const names = http.METHODS;
    return {
        isArray: Array.isArray(names),
        // What a router builds its verb table from, read exactly as such a library reads it.
        methods: names,
        sorted: names.every((name, at) => at === 0 || names[at - 1] < name),
        uppercase: names.every((name) => name === name.toUpperCase()),
        underNodeName: require('node:http').METHODS.join(',') === names.join(','),
        hasGet: names.includes('GET'),
        hasPatch: names.includes('PATCH')
    };
};
"#;
    // Each row: the name probed, and whether the table a managed runtime publishes carries it.
    let probes: &[(&str, bool)] = &[
        ("GET", true),
        ("PATCH", true),
        ("HEAD", true),
        ("PROPFIND", true),
        ("UNSUBSCRIBE", true),
        ("M-SEARCH", true),
        ("get", false),
        ("Patch", false),
        ("BREW", false),
        ("", false),
    ];
    for runtime in ["nodejs20.x", "nodejs22.x", "nodejs24.x"] {
        let finished = ran_on(
            runtime,
            &[("index.js", PROBE)],
            "index.handler",
            None,
            &BTreeMap::new(),
        );
        let answered = returned(&finished, runtime);
        for reading in [
            "isArray",
            "sorted",
            "uppercase",
            "underNodeName",
            "hasGet",
            "hasPatch",
        ] {
            assert_eq!(
                answered[reading],
                ::serde_json::json!(true),
                "case {runtime:?}/{reading}: expected the method table to be published, \
                 got {answered}"
            );
        }
        let listed: Vec<String> = answered["methods"]
            .as_array()
            .unwrap_or_else(|| {
                panic!("case {runtime:?}: expected an array of methods, got {answered}")
            })
            .iter()
            .map(|name| name.as_str().unwrap_or_default().to_string())
            .collect();
        for (name, carried) in probes {
            assert_eq!(
                listed.iter().any(|held| held == name),
                *carried,
                "case {runtime:?}/{name:?}: expected the table to carry it: {carried}, \
                 got {listed:?}"
            );
        }
        assert!(
            listed.len() > 20,
            "case {runtime:?}: expected the parser's whole table, got {listed:?}"
        );
    }
}

/// RULE: a managed runtime's `process` object reports the identity of the ONE process the
/// execution environment runs the function's own code as — a `pid` that is a positive integer,
/// the same id every runtime of this environment answers for it, beside the parent id a first
/// process reports — so a program that logs, correlates or keys a lock by process id reads a
/// number rather than an undefined member.
///
/// The rows differ along the release line the environment is of, which is what the identity is
/// NOT decided by: one environment runs one process whichever build serves it.
#[test]
fn the_process_reports_the_identity_of_the_environments_own_process() {
    const PROBE: &str = r#"
exports.handler = async () => ({
    pid: process.pid,
    pidType: typeof process.pid,
    whole: Number.isInteger(process.pid),
    positive: process.pid > 0,
    ppidType: typeof process.ppid,
    // The module a program imports the process object as, which is that same object.
    throughTheModule: require('process').pid
});
"#;
    let owed = ::serde_json::json!(
        crate::state::execution::guest_child_process::ENVIRONMENT_PROCESS_ID
    );
    for runtime in ["nodejs18.x", "nodejs22.x", "nodejs26.x"] {
        let finished = ran_on(
            runtime,
            &[("index.js", PROBE)],
            "index.handler",
            None,
            &BTreeMap::new(),
        );
        let answered = returned(&finished, runtime);
        // Each reading: what the process reports about its own identity, and what is owed.
        let readings: &[(&str, ::serde_json::Value)] = &[
            ("pid", owed.clone()),
            ("pidType", ::serde_json::json!("number")),
            ("whole", ::serde_json::json!(true)),
            ("positive", ::serde_json::json!(true)),
            ("ppidType", ::serde_json::json!("number")),
            ("throughTheModule", owed.clone()),
        ];
        for (named, expected) in readings {
            assert_eq!(
                &answered[*named], expected,
                "case {runtime:?}/{named}: expected {expected}, got {answered}"
            );
        }
    }
}

/// RULE: the processor time a managed runtime reports is the work the INVOCATION's own code
/// really did, measured from the instant the handler's phase begins — so a reading taken after
/// the handler has done real work is a positive whole number of microseconds, through every
/// surface the runtime publishes it on, and a reading never falls below an earlier one.
///
/// The rows differ along the surface the figure is read through (the processor reading, the
/// same reading as a difference against an earlier one, the resource report), and along when it
/// is taken — before the work and after it.
#[test]
fn the_processor_reading_is_the_work_the_handler_really_did() {
    const PROBE: &str = r#"
const crypto = require('crypto');
exports.handler = async () => {
    const before = process.cpuUsage();
    // Work the run really performs, rather than a span of anything waited for: a key pair
    // generated and a signature made with it.
    const pair = crypto.generateKeyPairSync('rsa', { modulusLength: 2048 });
    const signature = crypto.sign('sha256', Buffer.from('a payload to sign'), pair.privateKey);
    const after = process.cpuUsage();
    const spent = process.cpuUsage(before);
    return {
        signed: signature.length > 0,
        before: before.user,
        after: after.user,
        spent: spent.user,
        reported: process.resourceUsage().userCPUTime,
        afterType: typeof after.user,
        spentType: typeof spent.user,
        reportedType: typeof process.resourceUsage().userCPUTime,
        whole: Number.isInteger(after.user) && Number.isInteger(spent.user)
    };
};
"#;
    let runtime = "nodejs22.x";
    let finished = ran_on(
        runtime,
        &[("index.js", PROBE)],
        "index.handler",
        None,
        &BTreeMap::new(),
    );
    let answered = returned(&finished, runtime);
    // The work really happened, which is what makes a figure of zero a defect rather than an
    // honest reading of a handler that did nothing.
    for (named, expected) in [
        ("signed", ::serde_json::json!(true)),
        ("whole", ::serde_json::json!(true)),
        ("afterType", ::serde_json::json!("number")),
        ("spentType", ::serde_json::json!("number")),
        ("reportedType", ::serde_json::json!("number")),
    ] {
        assert_eq!(
            answered[named], expected,
            "case {named}: expected {expected}, got {answered}"
        );
    }
    let read = |named: &str| -> i64 {
        answered[named].as_i64().unwrap_or_else(|| {
            panic!("case {named}: expected a figure in microseconds, got {answered}")
        })
    };
    // Each row: the surface the figure is read through, and the figure it answered.
    for named in ["after", "spent", "reported"] {
        assert!(
            read(named) > 0,
            "case {named}: expected the work the handler really did, got {} ({answered})",
            read(named)
        );
    }
    assert!(
        read("after") >= read("before"),
        "case a reading never falls: expected at least the earlier {}, got {} ({answered})",
        read("before"),
        read("after")
    );
    assert!(
        read("spent") >= read("after") - read("before"),
        "case the difference against an earlier reading: expected at least the span between \
         the two readings ({}), got {} ({answered})",
        read("after") - read("before"),
        read("spent")
    );
}

/// RULE: a Temporal refusal is worded as the runtime words it — a fixed reason sentence
/// naming the field that is out of range, never the value refused — and a field READ OFF TEXT
/// is refused as that field rather than as text that could not be read, so a written date
/// naming a day its month does not have is a day-range refusal and only text whose FORM the
/// reader does not know is a reading failure.
///
/// The rows differ along the form the value arrives in (written text, fields handed over),
/// which field is out of range (month, day, hour, minute, second), which way it is out (below
/// the range, above it, above the length of the month it names, above February's length in a
/// year that is not a leap year), and what is asked of an out-of-range field handed over
/// (`reject` refuses, `constrain` clamps).
#[test]
fn a_temporal_refusal_names_the_field_that_is_out_of_range() {
    const PROBE: &str = r#"
exports.handler = async (event) => {
    const attempt = (run) => {
        try { return { value: run() }; }
        catch (error) { return { name: error.name, message: error.message }; }
    };
    return {
        fromString: event.dates.map((text) => attempt(
            () => Temporal.PlainDate.from(text).toString())),
        fromFields: event.fields.map((given) => attempt(
            () => Temporal.PlainDate.from(
                { year: given.year, month: given.month, day: given.day },
                { overflow: given.overflow }).toString())),
        fromTimeString: event.times.map((text) => attempt(
            () => Temporal.PlainTime.from(text).toString()))
    };
};
"#;
    /// The refusal a field read off text earns, by the field it names.
    fn parsed(field: &str) -> String {
        format!("Temporal error: Parsed {field} value not in a valid range.")
    }
    /// The refusal a field handed over earns, by the field it names.
    fn handed(field: &str) -> String {
        format!("Temporal error: {field} value is not in a valid range.")
    }
    // Each row: the written date, the date it names when the calendar has it, and the refusal
    // it earns otherwise (empty for a row that is answered rather than refused; the one row
    // whose FORM cannot be read states no message of its own, which is asserted as a refusal
    // that is not one of the field refusals).
    let dates: &[(&str, &str, String)] = &[
        ("2026-02-28", "2026-02-28", String::new()),
        ("2024-02-29", "2024-02-29", String::new()),
        ("2026-02-30", "", parsed("day")),
        ("2026-04-31", "", parsed("day")),
        ("2025-02-29", "", parsed("day")),
        ("2026-01-32", "", parsed("day")),
        ("2026-03-00", "", parsed("day")),
        ("2026-13-01", "", parsed("month")),
        ("2026-00-10", "", parsed("month")),
        ("20260230", "", String::new()),
    ];
    // Each row: the fields handed over, what is asked of a field outside its range, the date
    // that comes back, and the refusal it earns instead.
    let fields: &[(i64, i64, i64, &str, &str, String)] = &[
        (2026, 2, 30, "reject", "", handed("day")),
        (2026, 2, 30, "constrain", "2026-02-28", String::new()),
        (2026, 4, 31, "reject", "", handed("day")),
        (2025, 2, 29, "reject", "", handed("day")),
        (2026, 13, 1, "reject", "", handed("month")),
        (2026, 13, 1, "constrain", "2026-12-01", String::new()),
        (2026, 2, 28, "reject", "2026-02-28", String::new()),
    ];
    // Each row: the written time, the time it names, and the refusal it earns instead.
    let times: &[(&str, &str, String)] = &[
        ("23:59:59", "23:59:59", String::new()),
        ("25:00", "", parsed("hour")),
        ("12:60", "", parsed("minute")),
        ("12:30:61", "", parsed("second")),
    ];
    let event = ::serde_json::json!({
        "dates": dates.iter().map(|(text, _, _)| *text).collect::<Vec<_>>(),
        "fields": fields
            .iter()
            .map(|(year, month, day, overflow, _, _)| ::serde_json::json!({
                "year": year, "month": month, "day": day, "overflow": overflow
            }))
            .collect::<Vec<_>>(),
        "times": times.iter().map(|(text, _, _)| *text).collect::<Vec<_>>(),
    });
    // The release line whose own Node build defines `Temporal` ([`super::temporal`]).
    let runtime = "nodejs26.x";
    let finished = ran_on(
        runtime,
        &[("index.js", PROBE)],
        "index.handler",
        Some(&event.to_string()),
        &BTreeMap::new(),
    );
    let answered = returned(&finished, runtime);
    // Each case: where the answers are, the case's own name, the value owed and the refusal
    // owed — one row of each table above.
    let mut cases: Vec<(&str, usize, String, String, String)> = Vec::new();
    for (at, (text, value, refusal)) in dates.iter().enumerate() {
        cases.push((
            "fromString",
            at,
            (*text).to_string(),
            (*value).to_string(),
            refusal.clone(),
        ));
    }
    for (at, (year, month, day, overflow, value, refusal)) in fields.iter().enumerate() {
        cases.push((
            "fromFields",
            at,
            format!("{year}-{month}-{day} {overflow}"),
            (*value).to_string(),
            refusal.clone(),
        ));
    }
    for (at, (text, value, refusal)) in times.iter().enumerate() {
        cases.push((
            "fromTimeString",
            at,
            (*text).to_string(),
            (*value).to_string(),
            refusal.clone(),
        ));
    }
    for (reading, at, case, value, refusal) in cases {
        let held = &answered[reading][at];
        if !value.is_empty() {
            assert_eq!(
                held["value"],
                ::serde_json::json!(value),
                "case {reading}/{case}: expected {value:?}, got {held}"
            );
            continue;
        }
        assert_eq!(
            held["name"],
            ::serde_json::json!("RangeError"),
            "case {reading}/{case}: expected a RangeError, got {held}"
        );
        if refusal.is_empty() {
            // A form the reader does not know is a READING failure, so it is worded as none of
            // the field refusals: that distinction is the whole of what a handler reads off the
            // message.
            for named in ["day", "month", "hour", "minute", "second"] {
                for worded in [parsed(named), handed(named)] {
                    assert_ne!(
                        held["message"],
                        ::serde_json::json!(worded),
                        "case {reading}/{case}: expected a refusal of the text's form rather \
                         than of a field, got {held}"
                    );
                }
            }
            continue;
        }
        assert_eq!(
            held["message"],
            ::serde_json::json!(refusal),
            "case {reading}/{case}: expected {refusal:?}, got {held}"
        );
    }
}

/// The LEGACY `url.resolve` is reference resolution over URI references: a target that states
/// a path of its own is merged onto the base's DIRECTORY — everything up to the last separator
/// of the base's path — so a base that states no path at all contributes nothing to merge onto
/// and the target is the whole of the answer, relative exactly as it was written. Only a base
/// that states an AUTHORITY roots the path it carries.
///
/// The rows differ along what the base states (nothing, a root, a relative path, an absolute
/// path, an authority) and what the target states (a path, a fragment, a walk out of the
/// base's directory, an absolute path of its own) — the pairs a handler joining paths writes.
#[test]
fn the_legacy_url_resolve_merges_a_relative_reference_onto_the_bases_directory() {
    // (the base, the target, the reference they resolve to)
    let pairs: &[(&str, &str, &str)] = &[
        ("", "x", "x"),
        ("/", "#/definitions/a", "/#/definitions/a"),
        ("/schema", "#a", "/schema#a"),
        ("/a/b", "../c", "/c"),
        ("a/b", "c", "a/c"),
        ("a", "b", "b"),
        ("", "/x", "/x"),
        ("/one/two/three", "four", "/one/two/four"),
        ("http://example.com", "x", "http://example.com/x"),
        ("http://example.com/a/b", "c", "http://example.com/a/c"),
        ("http://example.com/a/b", "/c", "http://example.com/c"),
    ];
    let event = ::serde_json::json!({
        "pairs": pairs
            .iter()
            .map(|(base, target, _)| ::serde_json::json!([base, target]))
            .collect::<Vec<_>>()
    })
    .to_string();
    let finished = ran(
        "exports.handler = async (event) => \
         event.pairs.map(([base, target]) => require('url').resolve(base, target));",
        "index.handler",
        Some(&event),
    );
    let actual = returned(&finished, "the legacy url.resolve");
    let resolved = actual
        .as_array()
        .unwrap_or_else(|| panic!("expected one answer per pair, got {actual}"));
    for (index, (base, target, expected)) in pairs.iter().enumerate() {
        assert_eq!(
            resolved.get(index),
            Some(&::serde_json::json!(expected)),
            "case {base:?} + {target:?}: expected {expected:?}, got {:?}",
            resolved.get(index)
        );
    }
}
