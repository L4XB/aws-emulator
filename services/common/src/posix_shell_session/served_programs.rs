// SPDX-License-Identifier: CC0-1.0

//! A server one of the session's PROGRAMS is: the port such a program bound, and what it
//! answers a request to that port with.
//!
//! # Why this seam exists
//!
//! A machine's workload is not always one of the servers a distribution packages. The
//! documented way to deploy anything of one's own is to write a program that binds a port and
//! answers requests on it, and to start that program — so the status, the media type and the
//! bytes a client reads back are the ones the PROGRAM's own request handler produced, not
//! something a static reading of a directory could invent.
//!
//! The component that OWNS the machine is not always the one that can RUN such a program: an
//! interpreter is installed in a session by whichever component brought it
//! ([`super::EnvironmentPrograms`], whose programs are layered), while the ports a machine is
//! listening on are state of the machine's owner. So a program that bound a port hands the
//! owner this handle: the owner records the port, and asks the handle for the answer whenever a
//! request for that port arrives — from inside the machine, or from a load balancer in front of
//! it.
//!
//! # What is here and what is not
//!
//! Types, one trait, the PYTHON SERVING LAYER every service that runs such a program supplies
//! under it ([`SERVING_LAYER_MODULE`]), and the one place a run of it is taken off an
//! asynchronous worker ([`answered_off_the_runtime`]). Nothing here runs a program, opens a
//! socket or reaches a host path: the component that supplied the interpreter is what performs
//! the program, over the FILES it is handed, and a handle that cannot answer at all answers
//! `None` — which is a server that produced no response rather than a response nothing produced.

use super::ProgramFiles;

/// ONE request made to a server a program of the session is listening with.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ServedProgramRequest {
    /// The request's method, as the client wrote it.
    pub method: String,
    /// The request's target, as the client wrote it — the path and the query after it.
    pub path: String,
    /// The PORT the request was made to, which is the port the program bound: a program may
    /// serve several, and what it answers can depend on which of them was asked.
    pub port: i32,
}

/// What such a server ANSWERED one request with.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ServedProgramAnswer {
    /// The status the program's own handler set.
    pub status: u16,
    /// The media type it declared, and `None` for an answer declaring none.
    pub content_type: Option<String>,
    /// The bytes of the body it wrote.
    pub body: Vec<u8>,
    /// How long the handler STATED it took before answering: the waits the program itself
    /// asked for while serving this request, which is what makes a handler that holds a
    /// request observably slower than one that answers at once.
    pub took: ::std::time::Duration,
}

/// A server a PROGRAM of the session is listening with, as the component that owns the machine
/// holds it.
///
/// Held as a handle rather than as the program's text, because answering a request means
/// RUNNING that program: the component that supplied the interpreter is what can do that, and
/// what it needs for it — the engine, the bounds it holds a run to, the identity the program
/// calls with — is that component's own.
pub trait ServedProgram: ::std::fmt::Debug + Send + Sync {
    /// What this server answers `request` with, out of `files` — the machine's own storage as
    /// it stands at the instant the request arrives, so a program that reads a file of it
    /// answers out of what the machine holds NOW.
    ///
    /// `None` is a server that produced no answer at all: a program this component can no
    /// longer run, or one whose run produced no response. The caller then answers for a server
    /// that did not respond rather than inventing one.
    fn answer(
        &self,
        request: &ServedProgramRequest,
        files: &dyn ProgramFiles,
    ) -> Option<ServedProgramAnswer>;
}

/// One port a program of the session BOUND, with the program that answers requests to it.
#[derive(Debug, Clone)]
pub struct BoundServedProgram {
    /// The port the program bound.
    pub port: i32,
    /// The program listening on it.
    pub program: ::std::sync::Arc<dyn ServedProgram>,
}

/// Run `answer` — which PERFORMS a caller-supplied program and waits for it — without holding an
/// asynchronous worker while it does.
///
/// A program that answers a request is work of this host and the thread that waits for it is
/// blocked for as long as the run's own bounds allow. A request served on an asynchronous
/// runtime reaches this seam from ordinary synchronous code deep inside a handler, so the move
/// off the worker is made HERE rather than asked of each caller: on a multi-thread runtime the
/// worker is handed back to the scheduler for the duration ([`::tokio::task::block_in_place`]),
/// so every other task on it — a timeout, a health check, the graceful shutdown — keeps running.
/// Off such a runtime, and on the single-threaded one a test drives, the work is simply done
/// here: there is no other task on this thread to hand anything to.
pub fn answered_off_the_runtime<T>(answer: impl FnOnce() -> T) -> T {
    let on_a_worker = ::tokio::runtime::Handle::try_current().is_ok_and(|handle| {
        handle.runtime_flavor() == ::tokio::runtime::RuntimeFlavor::MultiThread
    });
    if on_a_worker {
        return ::tokio::task::block_in_place(answer);
    }
    answer()
}

/// The PYTHON module every service that runs a program which binds a port supplies under it:
/// the bind that reaches no operating system, the accept loop the program is STOPPED at, and the
/// connection one request is handed to the server on.
///
/// Ordinary Python, supplied to the interpreter as a module of the run under
/// [`SERVING_LAYER_MODULE_PATH`] — ONE copy for every service that needs it, because what it
/// implements is one rule: a program that serves binds no socket of this host, the call that
/// would run its accept loop for the life of the process is where it stops, and a request is
/// then handed to the server it started THROUGH THAT SERVER'S OWN accept path. Everything above
/// this layer is the standard library's own `http.server` and the program's own handler, run as
/// written, so the status, the headers and the bytes a client reads back are the ones that
/// handler produced.
///
/// It is NOT the containment and it is NOT the bounds: those are the engine's, in host code the
/// program cannot reach, and what one run may spend is each service's own.
pub const SERVING_LAYER_MODULE: &str = r#"
"""The serving layer under a program that binds a port and answers requests on it."""

import io

# Every server the program has bound, in the order it bound them.
_SERVING = []

# The client of one request as the program's own server sees it: the machine the request
# arrived at, which is the only interface there is.
CLIENT_ADDRESS = ("127.0.0.1", 0)

# The name a server reports for the host it runs on, where the runtime resolves none.
HOST_NAME = "localhost"

# The headers of a request that are NOT handed to the program's server as the sender wrote
# them: the length and the transfer encoding describe the BODY, and the body handed over is the
# one framed below — so a length is written from what is really carried rather than from what
# the sender declared.
_HEADERS_NOT_FORWARDED = ("content-length", "transfer-encoding")


class Serving(BaseException):
    """Where the program hands its socket to its own accept loop.

    A program that starts serving does not return: the call it is stopped at here is the one
    that runs for the life of the process. Not an `Exception`, so the program's own error
    handling does not catch the point at which it started serving.
    """


def _no_bind(self):
    """`server_bind`: NO socket is bound, so the address the program asked for stays the
    address its server reports — no operating system lent it one."""


def _no_activate(self):
    """`server_activate`: nothing is listened on, for the same reason."""


def _started_serving(self, *arguments, **keywords):
    """The accept loop: the server is kept and the program stops exactly here."""
    if self not in _SERVING:
        _SERVING.append(self)
    raise Serving()


def _hostname(name=""):
    """The name of the host the server runs on, where this runtime resolves none itself."""
    return str(name) if name else HOST_NAME


def install():
    """Put this layer under the program, before a line of it runs."""
    try:
        import socket
        import socketserver
    except ImportError:
        return
    socketserver.TCPServer.server_bind = _no_bind
    socketserver.TCPServer.server_activate = _no_activate
    socketserver.BaseServer.serve_forever = _started_serving
    socketserver.BaseServer.handle_request = _started_serving
    try:
        socket.getfqdn("")
    except Exception:
        socket.getfqdn = _hostname


def port_of(server):
    """The port `server` bound, or zero for one that bound none this reading can name."""
    address = getattr(server, "server_address", None)
    if isinstance(address, tuple) and len(address) >= 2:
        try:
            return int(address[1])
        except (TypeError, ValueError):
            return 0
    return 0


def bound_ports():
    """The ports the program's servers bound, in the order it bound them."""
    return [port for port in [port_of(server) for server in _SERVING] if port]


def first_server():
    """The first server the program bound, for a caller whose address is the one the program
    was reached at — `None` for a program that bound none."""
    return _SERVING[0] if _SERVING else None


def server_on(port):
    """The server a request addressing `port` is handed to: the one that bound that port, and
    otherwise the first one the program bound."""
    for server in _SERVING:
        if port_of(server) == port:
            return server
    return first_server()


class Connection(object):
    """The connection one request arrived on, as the program's own server reads and writes it.

    The bytes it reads are the request the machine received and the bytes it writes are the
    answer the client is given: there is no socket underneath it.
    """

    def __init__(self, received):
        self._received = io.BytesIO(received)
        self._sent = bytearray()

    def sent(self):
        return bytes(self._sent)

    def makefile(self, mode="rb", bufsize=-1, *arguments, **keywords):
        if "r" in mode:
            return self._received
        return self

    def recv(self, size=-1):
        return self._received.read(size)

    def sendall(self, data):
        self._sent.extend(data)

    def send(self, data):
        self._sent.extend(data)
        return len(data)

    def write(self, data):
        self._sent.extend(data)
        return len(data)

    def flush(self):
        return None

    def close(self):
        return None

    @property
    def closed(self):
        return False

    def settimeout(self, timeout):
        return None

    def gettimeout(self):
        return None

    def setsockopt(self, *arguments, **keywords):
        return None

    def getsockopt(self, *arguments, **keywords):
        return 0

    def shutdown(self, how=0):
        return None

    def fileno(self):
        return -1

    def getpeername(self):
        return CLIENT_ADDRESS

    def getsockname(self):
        return (CLIENT_ADDRESS[0], 0)


def framed(name, value):
    """Whether a header can be handed over as it stands: one carrying a line ending, the
    separator or a space is one no request could carry."""
    for character in ("\r", "\n", "\x00"):
        if character in name or character in value:
            return False
    return name != "" and ":" not in name and " " not in name


def requested(request):
    """The request bytes the program's server is handed: the request line, the headers and the
    body, as HTTP frames them — and `None` for a request that cannot be framed at all."""
    import base64

    method = str(request.get("method") or "GET").upper()
    target = str(request.get("path") or "") or "/"
    if not framed(method, target):
        return None
    # The bytes the sender sent with it, which the server reads off the connection after the
    # headers: a request carrying none is framed with none.
    body = base64.b64decode(request.get("body") or "")
    lines = ["%s %s HTTP/1.1" % (method, target)]
    host = None
    for name, value in (request.get("headers") or {}).items():
        name = str(name)
        value = str(value)
        if name.lower() in _HEADERS_NOT_FORWARDED or not framed(name, value):
            continue
        if name.lower() == "host":
            host = value
        lines.append("%s: %s" % (name, value))
    if host is None:
        lines.append("Host: %s" % HOST_NAME)
    # The length of the body REALLY carried, so the server reads exactly those bytes and no
    # read of it blocks on bytes that are not coming.
    if body:
        lines.append("Content-Length: %d" % len(body))
    lines.append("")
    lines.append("")
    return "\r\n".join(lines).encode("iso-8859-1", "replace") + body


def answered(sent):
    """The response the server wrote, read as a client reads it: the status it set, the headers
    it wrote and the body after them. A server that wrote no status line answered nothing."""
    import base64
    import http.client

    head, separator, body = sent.partition(b"\r\n\r\n")
    status_line, _, header_lines = head.partition(b"\r\n")
    stated = status_line.decode("iso-8859-1", "replace").split(" ")
    if len(stated) < 2 or not stated[1].isdigit():
        return None
    headers = http.client.parse_headers(io.BytesIO(header_lines + b"\r\n\r\n"))
    return {
        "status": int(stated[1]),
        "headers": [[str(name), str(value)] for name, value in headers.items()],
        # The body travels BASE64-encoded, because a server answers BYTES.
        "body": base64.b64encode(bytes(body)).decode("ascii"),
    }


def answer(server, request):
    """Hand ONE request to the server the program started, the way its own accept loop does —
    `None` for a request that cannot be framed, and for a server that wrote no response.

    Beside what it answered: how long the handler STATED it took, which is the waits it asked
    for while serving this one request, read off the clock of the run it happened in.
    """
    import time

    received = requested(request)
    if server is None or received is None:
        return None
    connection = Connection(received)
    began = time.monotonic()
    try:
        server.finish_request(connection, CLIENT_ADDRESS)
    except Exception:
        # The server's own error handling, which is what a real run does with a request its
        # handler raised on: the account of it goes to the program's own log.
        server.handle_error(connection, CLIENT_ADDRESS)
    finally:
        server.shutdown_request(connection)
    written = answered(connection.sent())
    if written is not None:
        written["tookSeconds"] = max(0.0, time.monotonic() - began)
    return written
"#;

/// The module path [`SERVING_LAYER_MODULE`] is supplied under, which is the name a run's own
/// kernel imports it by.
pub const SERVING_LAYER_MODULE_PATH: &str = "_served_program.py";

/// The name that module is IMPORTED under.
pub const SERVING_LAYER_MODULE_NAME: &str = "_served_program";
