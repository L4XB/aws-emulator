// SPDX-License-Identifier: CC0-1.0

//! An extension program the execution environment's own INTERPRETER performs: the Python
//! program an external extension is, run as the MAIN module it is.
//!
//! A `python3.x` runtime's execution environment HAS a Python interpreter in it — it is the
//! interpreter the handler itself runs in ([`super::super::python`]) — so a program under
//! `/opt/extensions` whose own interpreter line names it is a program that environment really
//! performs. It is run HERE, in that very interpreter: the extension's source is executed as
//! `__main__`, with the environment's variables, the mounts of the invocation on its import path
//! and the same contained surface and host bounds a handler of this emulator runs under. Nothing
//! of a run is synthesised — what the program does is what the interpreter did.
//!
//! The program addresses the Extensions API with the HTTP client of the standard library, which
//! reaches the runtime API of its own sandbox through the seam every request a run of this
//! emulator makes goes through ([`super::super::guest_http`]): the register endpoint and the
//! event pump of the environment are answered there, so an extension of this kind takes event
//! after event exactly as one of the environment's shell does.
//!
//! # How the program is run as `__main__`
//!
//! Through the runtime's own INIT phase, which is what imports a module of the deployment into a
//! standing environment ([`super::super::python`]): the environment is handed ONE module of this
//! emulator's own making ([`MAIN_MODULE`]) whose whole body runs the extension's source under
//! the name `__main__`, and that module is what the initialization imports. So the program runs
//! inside the phase an extension really runs in — the initialization of the execution
//! environment — and under its bounds, rather than through a second way of starting a program.

use ::std::collections::BTreeMap;

use super::super::package::PackageModule;
use super::super::python;
use super::{Context, Program};

/// The module this emulator hands the environment to run the extension's program as `__main__`,
/// and the attribute the initialization looks for in it once its body has run.
///
/// The body does not RETURN for a program that keeps taking events — an extension runs for as
/// long as the environment stands — so the attribute is never read; it is named because the
/// phase that imports a module of the deployment is the one that imports a HANDLER, and a
/// handler is named `module.attribute`.
const MAIN_MODULE: &str = "_lambda_extension_main";

/// See [`MAIN_MODULE`].
const MAIN_ATTRIBUTE: &str = "main";

/// PERFORM `program` in this execution environment's own interpreter.
pub(super) fn performed(program: &Program, context: &Context) {
    let path = format!("{}/{}", super::EXTENSIONS_ROOT, program.name);
    let mut modules = context.modules.clone();
    modules.push(PackageModule {
        path: format!("{MAIN_MODULE}.py"),
        source: main_module(&program.source, &path),
    });
    let handler = format!("{MAIN_MODULE}.{MAIN_ATTRIBUTE}");
    let environment: BTreeMap<String, String> = context.environment.clone();
    let ephemeral = context.ephemeral.entries();
    let finished = python::run_against_rooted_within(
        &python::Run {
            modules: &modules,
            handler: &handler,
            environment: &environment,
            architecture: &context.architecture,
            // An extension is handed no invocation payload: what it is handed are the lifecycle
            // events of the environment, which it takes over the Extensions API.
            event: None,
            request_id: &context.request_id,
            invoked_function_arn: &context.invoked_function_arn,
            client_context: None,
            tenant_id: None,
            cognito_identity: None,
            budget: context.budget,
            aws: context.aws.as_ref(),
            durable: None,
            file_systems: &[],
        },
        &super::super::run_clock::Clock::host(),
        python::LAMBDA_STORAGE_ROOT,
        // The `/tmp` of the execution environment this extension runs in, which every program
        // of that environment shares ([`super::super::environment_ephemeral`]): a file the
        // program that started the runtime left there is one this extension reads.
        &python::GuestEnvironment::default().holding(ephemeral),
    );
    ::tracing::debug!(
        extension = %program.name,
        completion = ?finished.completion,
        "an external extension of this execution environment ran to its end in the \
         environment's own interpreter"
    );
}

/// The MODULE that runs `source` as `__main__`, at the path `path` names.
///
/// It is the two lines a program is run as the main module by: the source is compiled under its
/// own path — so a traceback of it names the file the layer ships — and executed in a namespace
/// whose `__name__` is `__main__`, which is what a program guarding its own work on that name
/// branches on. The arguments are the program's own, as an interpreter started on a file leaves
/// them.
///
/// The two values travel as JSON string literals, which are Python string literals: the program
/// is the layer's own text and nothing of it is read as code by anything but the compile below.
fn main_module(source: &str, path: &str) -> String {
    format!(
        "import sys\n\
         _PATH = {path}\n\
         _PROGRAM = {source}\n\
         sys.argv = [_PATH]\n\
         exec(compile(_PROGRAM, _PATH, \"exec\"), {{\"__name__\": \"__main__\", \
         \"__file__\": _PATH}})\n",
        path = ::serde_json::Value::from(path),
        source = ::serde_json::Value::from(source),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: the module that runs an extension's program runs it as the MAIN module, under the
    /// path the layer ships it at — so a program guarding its own work on `__name__` performs
    /// it, and a traceback of it names its own file.
    ///
    /// The rows differ along what the rule generalises over: the quoting and the line endings of
    /// the program's own text.
    #[test]
    fn the_main_module_runs_the_programs_own_text() {
        // (case, the program's text)
        let rows: &[(&str, &str)] = &[
            ("a program of one line", "print('ready')\n"),
            (
                "one carrying both kinds of quote",
                "print(\"ready\")\nprint('ready')\n",
            ),
            ("one carrying a backslash", "print('a\\tb')\n"),
            ("one carrying no line ending at all", "print('ready')"),
        ];
        for (case, source) in rows {
            let module = main_module(source, "/opt/extensions/probe");
            assert!(
                module.contains("\"__name__\": \"__main__\""),
                "case {case:?}: expected the program run as the main module, got {module}"
            );
            // The program travels as ONE literal, so the module's own lines are the five it is
            // made of whatever the program's text carries.
            assert_eq!(
                module.lines().count(),
                5,
                "case {case:?}: expected the program held in one literal, got {module}"
            );
            assert!(
                module.contains(&::serde_json::Value::from(*source).to_string()),
                "case {case:?}: expected the program's own text held verbatim, got {module}"
            );
        }
    }
}
