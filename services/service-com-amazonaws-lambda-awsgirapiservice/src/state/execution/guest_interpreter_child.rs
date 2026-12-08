// SPDX-License-Identifier: CC0-1.0

//! The child that runs this execution environment's OWN interpreter: the Python program a
//! handler started a child for, run in that interpreter.
//!
//! A `python3.x` runtime's execution environment HAS a Python interpreter in it — the one the
//! handler is running in, reported as `sys.executable`
//! ([`super::python_release`]) — so a handler that starts a child to run Python
//! (`subprocess.run([sys.executable, "-c", …])`, which is how a Python program runs Python)
//! has named a program the environment really provides. This module runs it: the program's
//! source is compiled and executed in THIS interpreter, in a module namespace of its own, with
//! its own standard streams and its own `sys.argv`, and what comes back is the exit status and
//! the two streams it produced. Which program a child's call names, and what its arguments
//! come to, is [`super::guest_child_process::interpreter_call`]'s.
//!
//! # Why it is run in this interpreter
//!
//! Because this is the interpreter the program would run in. The child's source is guest code,
//! and so is the handler that started it: running it here gives it exactly the surface and
//! exactly the bounds the handler already has — the narrowed native modules, the modules this
//! runtime supplies, the environment's own filesystem — and no capability the handler did not
//! already hold. Every bound stays the HOST's and stays in force: the trace hook that spends
//! the run's deadline, step budget and memory ceiling is installed on this interpreter, so the
//! child's frames are charged to the invocation exactly as the handler's own are, and a stop
//! the host latched while the child was running is reported as that stop rather than as a
//! child that exited ([`answered`]).
//!
//! # What the program observes
//!
//! What a program run by an interpreter observes: it is the MAIN module (`__name__` is
//! `"__main__"`), its arguments are the ones after the selector, its standard input is what
//! the caller handed the child, and its output goes to streams of its own rather than to its
//! parent's — a child's output is answered to the caller, which then puts it where the call
//! asked for it ([`super::guest_process`]). The files it writes are written through the
//! environment's own storage, because it IS running in that environment.
//!
//! The environment it runs in is this one, whole: the same variables, the same working
//! directory and the same filesystem the handler itself has, which is what running in the
//! environment's own interpreter means. A caller naming a different environment or directory
//! for such a child is naming one this interpreter does not have — the working directory of a
//! run is the environment's own and cannot be changed in it at all — so the program reads this
//! environment's, which is the only one there is.
//!
//! # What it comes to
//!
//! The status an interpreter exits with: zero for a program that ran to its end, the status
//! the program asked to exit with where it asked for one, and [`FAILED_STATUS`] for a program
//! that raised — whose traceback is on the child's standard error, exactly as an interpreter
//! writes one before exiting with that status. What each of its streams ANSWERS is held to the
//! same ceiling a shell child's output is ([`written`]).
//!
//! # The one bound that is this module's own
//!
//! How deep such children NEST ([`MAX_INTERPRETER_NESTING`]). A program run here is guest code
//! like the handler, so it can start a child of its own, and each level stands on the host
//! frames of the level above it: the deadline, the step budget and the memory ceiling are all
//! spent by what the guest executes and none of them bounds the native stack those frames sit
//! on, which a few hundred levels would exhaust — and an exhausted native stack is no
//! exception a run could be answered with. So a child past that depth is not started at all,
//! answered as the resource a host will not hand out
//! ([`super::guest_child_process::unavailable`]), exactly as the per-invocation bound on how
//! many children one run may start is answered.

use std::cell::Cell;
use std::sync::Arc;

use ::rustpython_vm::{AsObject, PyObjectRef, PyResult, VirtualMachine};

use super::guest_child_process::{
    interpreter_call, next_child_id, unavailable, InterpreterCall, MAX_CHILD_OUTPUT_BYTES,
};
use super::python::Session;

/// The status an interpreter exits with when the program it ran raised, which is the status it
/// reports for an unhandled exception and for a program it could not compile.
const FAILED_STATUS: i32 = 1;

/// How deep one invocation's interpreter children may nest: a handler's own child, and a few
/// levels of children those start in turn.
///
/// Far above the nesting a handler that runs a program of its own needs — a tool calling a
/// tool — and far below what the native stack of a run thread holds
/// ([`super::RUN_STACK_BYTES`]).
const MAX_INTERPRETER_NESTING: usize = 8;

thread_local! {
    /// How many interpreter children are running on THIS thread right now.
    ///
    /// Per thread because that is what the bound is about: an execution environment is one
    /// interpreter on one thread, every child of its run is performed on that same thread, and
    /// it is that thread's stack the nesting stands on. Held where no guest code can reach it,
    /// and moved only by [`Nesting`], which gives the level back on every path out.
    static NESTED: Cell<usize> = const { Cell::new(0) };
}

/// One level of interpreter nesting, taken for as long as a child's program runs.
struct Nesting;

impl Nesting {
    /// Take a level, or `None` when [`MAX_INTERPRETER_NESTING`] of them are already taken.
    fn taken() -> Option<Self> {
        NESTED.with(|held| {
            if held.get() >= MAX_INTERPRETER_NESTING {
                return None;
            }
            held.set(held.get() + 1);
            Some(Self)
        })
    }
}

impl Drop for Nesting {
    fn drop(&mut self) {
        NESTED.with(|held| held.set(held.get().saturating_sub(1)));
    }
}

/// Whether this child runs the environment's own interpreter, and the document it came to.
///
/// `None` for every other child, which is one the environment's shell performs
/// ([`super::guest_child_process::answered`]). `Err` carries a stop the HOST decided while the
/// program was running, which is the invocation's end and not a child's status.
pub(super) fn child_of_this_interpreter(
    vm: &VirtualMachine,
    session: &Arc<Session>,
    document: &str,
) -> Option<PyResult<String>> {
    let call = interpreter_call(document)?;
    // The nesting bound, taken before the program is compiled and given back when this level
    // ends, however it ends. Past it nothing is started and nothing about a run is reported.
    let Some(level) = Nesting::taken() else {
        return Some(Ok(unavailable(&format!(
            "one invocation may nest at most {MAX_INTERPRETER_NESTING} interpreter children"
        ))));
    };
    let answered = answered(vm, session, &call);
    drop(level);
    Some(answered)
}

/// Run `call`'s program in this interpreter and answer the document the guest reads: the child
/// that ran, its id, its status and its two streams.
///
/// The document carries no tree of files, because a child performed in THIS environment wrote
/// through that environment's own storage already: there is nothing for the caller to apply,
/// and the caller leaves its storage alone where no tree is answered
/// ([`super::guest_process`]).
///
/// The three standard streams and the arguments of the interpreter are the child's for as long
/// as its program runs and the parent's again afterwards ([`Held`]). Nothing else of the guest
/// observes them in between: everything an invocation runs, runs on the invocation's OWN
/// thread, one thing at a time — a thread the guest starts has its body called on that thread
/// ([`super::guest_thread`]) and so does a work item handed to the executor
/// ([`super::guest_executor`]) — so no other guest frame is live while a child's program is.
fn answered(vm: &VirtualMachine, session: &Arc<Session>, call: &InterpreterCall) -> PyResult<String> {
    let io = vm.import("io", 0)?;
    let out = io.get_attr("StringIO", vm)?.call((), vm)?;
    let err = io.get_attr("StringIO", vm)?.call((), vm)?;
    let fed = io
        .get_attr("StringIO", vm)?
        .call((vm.ctx.new_str(call.input.clone()),), vm)?;
    let system = vm.sys_module.as_object();
    // The streams and the arguments of the PARENT, put back whatever the program did: the
    // handler goes on writing to its own log and reading its own arguments afterwards.
    let held = Held::take(vm, system)?;
    let installed = install(vm, system, call, (&out, &err, &fed));
    let status = match installed {
        Ok(()) => performed(vm, call, &err),
        Err(error) => Err(error),
    };
    held.put_back(vm, system)?;
    let status = status?;
    // A stop the host latched is the invocation's end: it is reported as that rather than as a
    // program that exited, whatever the program did with the error it was raised with.
    if let Some(stop) = session.bounds().stopped() {
        return Err(vm.new_runtime_error(stop.reason().to_owned()));
    }
    Ok(::serde_json::json!({
        "started": true,
        "pid": next_child_id(),
        "status": status,
        "stdout": written(vm, &out)?,
        "stderr": written(vm, &err)?,
    })
    .to_string())
}

/// What the PARENT's own interpreter state was, for the child's run to be undone from.
struct Held {
    stdout: PyObjectRef,
    stderr: PyObjectRef,
    stdin: PyObjectRef,
    argv: PyObjectRef,
}

impl Held {
    /// Read the three streams and the arguments the parent holds.
    fn take(vm: &VirtualMachine, system: &::rustpython_vm::PyObject) -> PyResult<Self> {
        Ok(Self {
            stdout: system.get_attr("stdout", vm)?,
            stderr: system.get_attr("stderr", vm)?,
            stdin: system.get_attr("stdin", vm)?,
            argv: system.get_attr("argv", vm)?,
        })
    }

    /// Put them back, on every path out of the child's run.
    fn put_back(self, vm: &VirtualMachine, system: &::rustpython_vm::PyObject) -> PyResult<()> {
        system.set_attr("stdout", self.stdout, vm)?;
        system.set_attr("stderr", self.stderr, vm)?;
        system.set_attr("stdin", self.stdin, vm)?;
        system.set_attr("argv", self.argv, vm)?;
        Ok(())
    }
}

/// Put the child's own streams and arguments in place of the parent's.
fn install(
    vm: &VirtualMachine,
    system: &::rustpython_vm::PyObject,
    call: &InterpreterCall,
    streams: (&PyObjectRef, &PyObjectRef, &PyObjectRef),
) -> PyResult<()> {
    let (out, err, fed) = streams;
    system.set_attr("stdout", out.clone(), vm)?;
    system.set_attr("stderr", err.clone(), vm)?;
    system.set_attr("stdin", fed.clone(), vm)?;
    let argv: Vec<PyObjectRef> = call
        .argv
        .iter()
        .map(|word| vm.ctx.new_str(word.clone()).into())
        .collect();
    system.set_attr("argv", vm.ctx.new_list(argv), vm)?;
    Ok(())
}

/// Compile and run the program, and answer the status the interpreter exits with.
///
/// A program that could not be compiled, and one that raised, are both the interpreter writing
/// the diagnostic on the child's standard error and exiting with [`FAILED_STATUS`] — which is
/// what an interpreter handed a broken or failing program does.
fn performed(vm: &VirtualMachine, call: &InterpreterCall, err: &PyObjectRef) -> PyResult<i32> {
    let code = match vm.compile(
        &call.source,
        ::rustpython_vm::compiler::Mode::Exec,
        call.origin.clone(),
    ) {
        Ok(code) => code,
        Err(error) => {
            wrote(vm, err, &format!("{error}\n"))?;
            return Ok(FAILED_STATUS);
        }
    };
    let scope = vm.new_scope_with_builtins();
    // The program the interpreter was handed is the MAIN module, which is what a program
    // guarding its own work on that name branches on.
    scope
        .globals
        .set_item("__name__", vm.ctx.new_str("__main__").into(), vm)?;
    match vm.run_code_obj(code, scope) {
        Ok(_) => Ok(0),
        Err(exception) => exited(vm, &exception, err),
    }
}

/// The status a program that did not run to its end exits with: the one it ASKED to exit with
/// where it raised the language's own exit, and [`FAILED_STATUS`] with the traceback on the
/// child's standard error for every other exception.
fn exited(
    vm: &VirtualMachine,
    exception: &::rustpython_vm::builtins::PyBaseExceptionRef,
    err: &PyObjectRef,
) -> PyResult<i32> {
    if exception.class().is(vm.ctx.exceptions.system_exit) {
        let asked = exception.as_object().get_attr("code", vm).ok();
        return Ok(asked.map_or(0, |code| exit_status(vm, &code, err)));
    }
    let rendered = traceback_text(vm, exception)?;
    wrote(vm, err, &rendered)?;
    Ok(FAILED_STATUS)
}

/// The status the language's own exit was asked for: the number it carries, zero for an exit
/// that named none, and [`FAILED_STATUS`] for an exit carrying anything else — whose value is
/// written on the child's standard error, which is what an interpreter does with it.
fn exit_status(vm: &VirtualMachine, code: &PyObjectRef, err: &PyObjectRef) -> i32 {
    if vm.is_none(code) {
        return 0;
    }
    if let Ok(status) = code.clone().try_into_value::<i32>(vm) {
        return status;
    }
    if let Ok(text) = code.str(vm) {
        let _ = wrote(vm, err, &format!("{text}\n"));
    }
    FAILED_STATUS
}

/// The traceback an interpreter writes for an exception that reached it, rendered by the
/// standard library's own renderer so it reads exactly as one of this runtime does.
fn traceback_text(
    vm: &VirtualMachine,
    exception: &::rustpython_vm::builtins::PyBaseExceptionRef,
) -> PyResult<String> {
    let module = vm.import("traceback", 0)?;
    let held = exception.as_object();
    let frames = held.get_attr("__traceback__", vm).unwrap_or_else(|_| vm.ctx.none());
    let lines = module.get_attr("format_exception", vm)?.call(
        (exception.class().to_owned(), held.to_owned(), frames),
        vm,
    )?;
    let joined = vm.ctx.new_str("").as_object().to_owned();
    let text = vm.call_method(&joined, "join", (lines,))?;
    text.try_into_value(vm)
}

/// Write `text` on one of the child's streams.
fn wrote(vm: &VirtualMachine, stream: &PyObjectRef, text: &str) -> PyResult<()> {
    vm.call_method(stream, "write", (vm.ctx.new_str(text),))?;
    Ok(())
}

/// What the child wrote on one of its streams, up to what one of a child's streams keeps
/// ([`MAX_CHILD_OUTPUT_BYTES`]) — past it the first of what the program wrote, which is what a
/// child of the environment's shell is held to as well.
///
/// While the program runs, what it has written is held in the guest like every other object it
/// builds, so what it may hold at once is the run's own MEMORY ceiling
/// ([`super::run_memory`], sampled by the trace hook on this interpreter and by the host's own
/// watch); this is the bound on what one child ANSWERS its caller.
fn written(vm: &VirtualMachine, stream: &PyObjectRef) -> PyResult<String> {
    let mut text: String = vm.call_method(stream, "getvalue", ())?.try_into_value(vm)?;
    if text.len() > MAX_CHILD_OUTPUT_BYTES {
        let mut end = MAX_CHILD_OUTPUT_BYTES;
        while end > 0 && !text.is_char_boundary(end) {
            end -= 1;
        }
        text.truncate(end);
    }
    Ok(text)
}
