// SPDX-License-Identifier: CC0-1.0

//! The REMOTE COMMAND protocol of a Kubernetes API server: the connection upgrade a
//! client asks for to run a command inside a container, and the channels the command's
//! descriptors travel on once the connection has been switched.
//!
//! # The rule this module implements
//!
//! A subresource that carries a command's descriptors is not served by an ordinary
//! request/response exchange: the client asks for the connection to be SWITCHED to
//! another protocol and the server either switches it — `101 Switching Protocols`, the
//! status RFC 9110 §15.2.2 gives "the server understands and is willing to comply with
//! the client's request ... for a change in the application protocol" — or refuses the
//! request, because there is nowhere else for the descriptors to go. On the switched
//! connection the two sides speak ONE message per write, each prefixed by the byte that
//! says WHICH descriptor it belongs to: `0` is the command's standard input, `1` its
//! standard output, `2` its standard error, `3` the stream the server reports the
//! command's own outcome on and `4` the terminal size a client with a terminal sends.
//! The newest of those protocols adds `255`, the channel a side states that it will
//! write no more on one of the others.
//!
//! The outcome itself is a `Status` object on the error channel, which is what makes a
//! command that FAILED distinguishable from one that wrote nothing: a command that ran
//! to completion with a zero status reports the `Success` status, and one that exited
//! non-zero reports a `Failure` whose cause carries the exit code — the sentence a
//! client prints for one, and the status it exits with itself, come out of that object.
//! A client reading nothing at all on that channel cannot tell the two apart, which is
//! why the object is always written.
//!
//! # What is real here
//!
//! The framing is [`::tokio_tungstenite`]'s — the maintained RFC 6455 implementation
//! this workspace serves every other WebSocket data plane with — over the connection
//! the HTTP server hands back once it has written the `101`. Nothing here decides what
//! a command did: the bytes written on each channel are the ones the command's own
//! session produced ([`super::kubernetes_pod_exec`]), and a connection whose command
//! produced nothing writes nothing on it.

use ::bytes::Bytes;
use ::futures_util::{SinkExt as _, StreamExt as _};
use ::http_body_util::Full;
use ::tokio::io::{AsyncRead, AsyncWrite};
use ::tokio_tungstenite::tungstenite::protocol::frame::coding::CloseCode;
use ::tokio_tungstenite::tungstenite::protocol::{CloseFrame, Role, WebSocketConfig};
use ::tokio_tungstenite::tungstenite::Message;
use ::tokio_tungstenite::WebSocketStream;

/// The channel the command's STANDARD INPUT travels on, and the three it writes on:
/// its standard output, its standard error, and the stream the server reports the
/// command's own outcome on.
const STANDARD_INPUT_CHANNEL: u8 = 0;
/// See [`STANDARD_INPUT_CHANNEL`].
const STANDARD_OUTPUT_CHANNEL: u8 = 1;
/// See [`STANDARD_INPUT_CHANNEL`].
const STANDARD_ERROR_CHANNEL: u8 = 2;
/// See [`STANDARD_INPUT_CHANNEL`].
const OUTCOME_CHANNEL: u8 = 3;

/// The channel a side states on that it will write no more on another one, in the
/// newest of the protocols below — which is how a client that has sent all of its
/// standard input says so without closing the whole connection.
const CLOSE_CHANNEL: u8 = 255;

/// The remote-command protocols this server speaks, newest FIRST: a client offers the
/// ones it can speak and the server selects the first of its own that the client
/// offered, which is how the two agree on a version at all.
///
/// Every one of them frames a message as a channel byte followed by that channel's
/// bytes; the two newest carry the command's outcome as a `Status` object on the error
/// channel ([`OUTCOME_CHANNEL`]), while the older two carry only a sentence there.
const PROTOCOLS: [&str; 4] = [
    "v5.channel.k8s.io",
    "v4.channel.k8s.io",
    "v3.channel.k8s.io",
    "v2.channel.k8s.io",
];

/// The protocols whose error channel carries the command's outcome as a `Status`
/// object rather than as a sentence.
const STATUS_PROTOCOLS: [&str; 2] = ["v5.channel.k8s.io", "v4.channel.k8s.io"];

/// The protocol upgrade RFC 6455 §4.1 names, and the `Connection` option that asks for
/// one.
const WEBSOCKET_PROTOCOL: &str = "websocket";
/// See [`WEBSOCKET_PROTOCOL`].
const UPGRADE_OPTION: &str = "upgrade";

/// The WebSocket version this server speaks, which RFC 6455 §4.1 has the client state.
const WEBSOCKET_VERSION: &str = "13";

/// How many bytes ONE message of this protocol carries, in either direction.
///
/// EMULATOR ceiling, under the rule every bound of this service's data plane follows:
/// the bytes are a caller's program's, so what one message can make this process hold
/// is stated here. What a command wrote is written as as many messages as it takes
/// ([`CommandChannels::write`]), so nothing of its output is lost to this bound — a
/// write is one message per this many bytes, which is what a server writing a
/// descriptor as it fills does anyway.
const MAX_MESSAGE_BYTES: usize = 256 * 1024;

/// What the client asked for and what it is to be answered with: the protocol the two
/// sides agreed on, and the value RFC 6455 §4.2.2 has the server derive from the
/// client's own key.
#[derive(Debug, Clone)]
pub struct AgreedUpgrade {
    /// The remote-command protocol the connection will speak ([`PROTOCOLS`]).
    pub protocol: &'static str,
    /// `Sec-WebSocket-Accept`, as the maintained implementation derives it from the
    /// key the client offered — never computed here.
    accept: String,
}

impl AgreedUpgrade {
    /// Whether this protocol carries the command's outcome as a `Status` object
    /// ([`STATUS_PROTOCOLS`]).
    #[must_use]
    fn carries_status_object(&self) -> bool {
        STATUS_PROTOCOLS.contains(&self.protocol)
    }
}

/// What `headers` ask for, and `None` for a request that asks for no WebSocket upgrade
/// of a remote-command protocol at all: one carrying no upgrade fields, one asking to
/// be switched to another protocol, one stating another WebSocket version, one carrying
/// no key, and one offering only protocols this server does not speak.
#[must_use]
pub fn agreed_upgrade(headers: &::http::HeaderMap) -> Option<AgreedUpgrade> {
    let field = |name: ::http::header::HeaderName| {
        headers
            .get(&name)
            .and_then(|value| value.to_str().ok())
            .map(str::trim)
    };
    // RFC 6455 §4.1: the `Connection` field carries the `Upgrade` option — as one of a
    // list of options, which is how a client that also asks to keep the connection
    // alive states it.
    let asks_to_upgrade = field(::http::header::CONNECTION).is_some_and(|value| {
        value
            .split(',')
            .any(|option| option.trim().eq_ignore_ascii_case(UPGRADE_OPTION))
    });
    let to_websocket = field(::http::header::UPGRADE)
        .is_some_and(|value| value.eq_ignore_ascii_case(WEBSOCKET_PROTOCOL));
    if !asks_to_upgrade || !to_websocket {
        return None;
    }
    if field(::http::header::SEC_WEBSOCKET_VERSION) != Some(WEBSOCKET_VERSION) {
        return None;
    }
    let key = headers.get(::http::header::SEC_WEBSOCKET_KEY)?;
    let offered = field(::http::header::SEC_WEBSOCKET_PROTOCOL).unwrap_or_default();
    let protocol = selected_protocol(offered)?;
    Some(AgreedUpgrade {
        protocol,
        accept: ::tokio_tungstenite::tungstenite::handshake::derive_accept_key(
            key.as_bytes(),
        ),
    })
}

/// The protocol this server selects out of the ones `offered` carries: the first of its
/// own ([`PROTOCOLS`], newest first) that the client offered, and `None` when the client
/// offered none of them — a connection this server cannot speak on is not switched.
#[must_use]
fn selected_protocol(offered: &str) -> Option<&'static str> {
    let offered: Vec<&str> = offered.split(',').map(str::trim).collect();
    PROTOCOLS
        .into_iter()
        .find(|protocol| offered.contains(protocol))
}

/// The `101 Switching Protocols` this server answers an upgrade it agreed to with,
/// carrying the fields RFC 6455 §4.2.2 has it state: the protocol the connection is
/// switched to, the `Connection` option that says it was, the value derived from the
/// client's key, and the remote-command protocol the two sides agreed on.
#[must_use]
pub fn switching_protocols(agreed: &AgreedUpgrade) -> ::http::Response<Full<Bytes>> {
    let built = ::http::Response::builder()
        .status(::http::StatusCode::SWITCHING_PROTOCOLS)
        .header(::http::header::CONNECTION, UPGRADE_OPTION)
        .header(::http::header::UPGRADE, WEBSOCKET_PROTOCOL)
        .header(::http::header::SEC_WEBSOCKET_ACCEPT, &agreed.accept)
        .header(::http::header::SEC_WEBSOCKET_PROTOCOL, agreed.protocol)
        .body(Full::new(Bytes::new()));
    built.unwrap_or_else(|_| {
        let mut answer = ::http::Response::new(Full::new(Bytes::new()));
        *answer.status_mut() = ::http::StatusCode::SWITCHING_PROTOCOLS;
        answer
    })
}

/// What ONE command inside a container wrote and what it came to: the bytes of each of
/// its two descriptors, and the outcome the error channel reports.
#[derive(Debug, Clone)]
pub struct CommandStreams {
    pub standard_output: Vec<u8>,
    pub standard_error: Vec<u8>,
    pub outcome: CommandOutcome,
}

/// What a command run inside a container came to.
#[derive(Debug, Clone)]
pub enum CommandOutcome {
    /// It ran to completion and exited with this status.
    Exited(i32),
    /// It was never STARTED, and this is the runtime's own account of why — a program
    /// the container has none of. No exit status is claimed for a command nothing ran.
    NotStarted(String),
}

impl CommandOutcome {
    /// The `Status` object the error channel carries for this outcome: the `Success`
    /// status of a command that ran to completion with a zero status, and the
    /// `Failure` whose cause carries the exit code for every other one — which is
    /// what a client reports and exits with.
    #[must_use]
    fn to_status_json(&self) -> ::serde_json::Value {
        match self {
            Self::Exited(0) => ::serde_json::json!({
                "metadata": {},
                "status": "Success",
            }),
            Self::Exited(code) => ::serde_json::json!({
                "metadata": {},
                "status": "Failure",
                "message": format!("command terminated with exit code {code}"),
                "reason": "NonZeroExitCode",
                "details": {
                    // A cause states WHAT it is in `reason`, which is the member a
                    // `StatusCause`'s type is carried in: a client reads the exit code off
                    // the cause whose reason is `ExitCode`, and reports a protocol error
                    // for an outcome whose causes name none.
                    "causes": [{ "reason": "ExitCode", "message": code.to_string() }],
                },
            }),
            Self::NotStarted(detail) => ::serde_json::json!({
                "metadata": {},
                "status": "Failure",
                "message": detail,
                "reason": "InternalError",
            }),
        }
    }

    /// The same outcome as the SENTENCE the older protocols carry on that channel,
    /// which have no object to carry: nothing at all for a command that succeeded —
    /// those protocols report success by writing nothing — and the sentence itself
    /// for every other outcome.
    #[must_use]
    fn to_sentence(&self) -> Option<String> {
        match self {
            Self::Exited(0) => None,
            Self::Exited(code) => Some(format!("command terminated with exit code {code}")),
            Self::NotStarted(detail) => Some(detail.clone()),
        }
    }
}

/// The connection a command's descriptors travel on, once the HTTP server has switched
/// it: the agreed protocol and the framing over the switched connection.
#[derive(Debug)]
pub struct CommandChannels<S> {
    socket: WebSocketStream<S>,
    agreed: AgreedUpgrade,
}

impl<S> CommandChannels<S>
where
    S: AsyncRead + AsyncWrite + Unpin,
{
    /// The channels over `stream`, which is the connection the HTTP server handed back
    /// after it wrote the `101` this upgrade was agreed with.
    pub async fn over(stream: S, agreed: AgreedUpgrade) -> Self {
        // The explicit size bounds this connection is read and written under
        // ([`MAX_MESSAGE_BYTES`]).
        let limits = WebSocketConfig::default()
            .max_message_size(Some(MAX_MESSAGE_BYTES))
            .max_frame_size(Some(MAX_MESSAGE_BYTES));
        Self {
            socket: WebSocketStream::from_raw_socket(stream, Role::Server, Some(limits)).await,
            agreed,
        }
    }

    /// The command's STANDARD INPUT, read off the connection until the client states
    /// that it will write no more of it — on the close channel of the newest protocol,
    /// or by closing the connection — or until `deadline` passes.
    ///
    /// At most `ceiling` bytes are kept: the input is a caller's, so what one command
    /// can be handed is stated by its caller ([`super::kubernetes_pod_exec`]).
    pub async fn standard_input(
        &mut self,
        ceiling: usize,
        deadline: ::tokio::time::Instant,
    ) -> String {
        let mut collected: Vec<u8> = Vec::new();
        loop {
            let message = ::tokio::time::timeout_at(deadline, self.socket.next()).await;
            let Ok(Some(Ok(message))) = message else {
                // The deadline passed, the client closed the connection, or it sent a
                // frame this implementation could not read: what it had sent by then is
                // the whole of the command's input.
                break;
            };
            match message {
                Message::Binary(bytes) => match channelled(&bytes) {
                    Some((STANDARD_INPUT_CHANNEL, payload)) => {
                        let room = ceiling.saturating_sub(collected.len());
                        collected.extend_from_slice(&payload[..payload.len().min(room)]);
                    }
                    // The client states on this channel that it will write no more of
                    // the channel it names, so an input it has closed is complete.
                    Some((CLOSE_CHANNEL, payload))
                        if payload.first() == Some(&STANDARD_INPUT_CHANNEL) =>
                    {
                        break;
                    }
                    // Every other channel — the terminal size a client with a terminal
                    // sends, a close of a channel the server writes — says nothing
                    // about the command's input.
                    _ => {}
                },
                Message::Close(_) => break,
                // A ping is answered by the implementation itself, and a text frame
                // carries no channel: neither is input.
                _ => {}
            }
        }
        // The bytes a client sent as the command's input are its own; what is not text
        // is not an input any program of this session reads, so the readable prefix is
        // what it is handed.
        String::from_utf8_lossy(&collected).into_owned()
    }

    /// Write what the command wrote on each of its descriptors, report the outcome on
    /// the error channel, and END the connection — the close RFC 6455 §7.4.1 states for
    /// a connection whose purpose has been fulfilled, which is what a client reads as
    /// the end of the command's output.
    ///
    /// A descriptor the command wrote nothing on is written nothing: no message is sent
    /// for output nothing produced.
    pub async fn finished(mut self, streams: &CommandStreams, merged: bool) {
        // A client with a TERMINAL asked for ONE stream: both descriptors reach the same
        // terminal, so what the command wrote on either travels on the output channel,
        // in the order it wrote them.
        let written: [(u8, &[u8]); 2] = if merged {
            [
                (STANDARD_OUTPUT_CHANNEL, &streams.standard_output),
                (STANDARD_OUTPUT_CHANNEL, &streams.standard_error),
            ]
        } else {
            [
                (STANDARD_OUTPUT_CHANNEL, &streams.standard_output),
                (STANDARD_ERROR_CHANNEL, &streams.standard_error),
            ]
        };
        for (channel, bytes) in written {
            if bytes.is_empty() {
                continue;
            }
            if !self.write(channel, bytes).await {
                return;
            }
        }
        let reported = if self.agreed.carries_status_object() {
            Some(streams.outcome.to_status_json().to_string().into_bytes())
        } else {
            streams
                .outcome
                .to_sentence()
                .map(String::into_bytes)
        };
        if let Some(reported) = reported {
            if !self.write(OUTCOME_CHANNEL, &reported).await {
                return;
            }
        }
        let _ = self
            .socket
            .send(Message::Close(Some(CloseFrame {
                code: CloseCode::Normal,
                reason: String::new().into(),
            })))
            .await;
        let _ = self.socket.close(None).await;
    }

    /// Write `bytes` on `channel` as the messages of this protocol they travel in —
    /// one per [`MAX_MESSAGE_BYTES`], each carrying the channel byte — answering
    /// whether every one of them reached the connection: one the rest of a command's
    /// output cannot be written to is a connection this command is done with.
    async fn write(&mut self, channel: u8, bytes: &[u8]) -> bool {
        for piece in bytes.chunks(MAX_MESSAGE_BYTES) {
            let mut message = Vec::with_capacity(piece.len().saturating_add(1));
            message.push(channel);
            message.extend_from_slice(piece);
            if self
                .socket
                .send(Message::Binary(Bytes::from(message)))
                .await
                .is_err()
            {
                return false;
            }
        }
        true
    }
}

/// One message of this protocol read apart: the channel its first byte names and the
/// bytes of that channel after it. `None` for an empty message, which names no channel.
#[must_use]
fn channelled(message: &[u8]) -> Option<(u8, &[u8])> {
    message
        .split_first()
        .map(|(channel, payload)| (*channel, payload))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The protocol selected out of what a client offers is the NEWEST both sides
    /// speak, whatever order the client offered them in — and a client offering none
    /// of them agrees on nothing.
    #[test]
    fn the_newest_protocol_both_sides_speak_is_selected() {
        let cases = [
            ("v5.channel.k8s.io", Some("v5.channel.k8s.io")),
            (
                "v4.channel.k8s.io, v3.channel.k8s.io, v2.channel.k8s.io",
                Some("v4.channel.k8s.io"),
            ),
            (
                "v2.channel.k8s.io,v5.channel.k8s.io",
                Some("v5.channel.k8s.io"),
            ),
            ("v3.channel.k8s.io", Some("v3.channel.k8s.io")),
            ("base64.channel.k8s.io", None),
            ("", None),
        ];
        for (offered, expected) in cases {
            let selected = selected_protocol(offered);
            assert_eq!(
                selected, expected,
                "case {offered:?}: expected {expected:?}, got {selected:?}"
            );
        }
    }

    /// The outcome a command that ran to completion reports is the `Success` status for
    /// a zero exit and a `Failure` whose cause carries the code for every other one —
    /// which is what a client exits with.
    #[test]
    fn the_outcome_object_carries_the_exit_code() {
        let succeeded = CommandOutcome::Exited(0).to_status_json();
        assert_eq!(
            succeeded["status"],
            ::serde_json::json!("Success"),
            "case \"a zero exit\": expected the Success status, got {succeeded:?}"
        );
        let failed = CommandOutcome::Exited(7).to_status_json();
        assert_eq!(
            failed["details"]["causes"][0],
            ::serde_json::json!({ "reason": "ExitCode", "message": "7" }),
            "case \"a non-zero exit\": expected the cause to carry the code, got {failed:?}"
        );
        assert_eq!(
            failed["message"],
            ::serde_json::json!("command terminated with exit code 7"),
            "case \"a non-zero exit\": expected the sentence a client prints, got {failed:?}"
        );
    }
}
