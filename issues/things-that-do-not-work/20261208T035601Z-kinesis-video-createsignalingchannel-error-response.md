Issue-Severity: LOW
Issue-Gap-Class: error-response
Issue-Commit: a5c033dec3b7e657018e3d31e708d6e8b80b96a3

# CreateSignalingChannel answers an unservable signaling registry with 501 NotImplemented ("scaffolded but not implemented"), the one status this crate says it never answers — the same handler answers a missing store of its OWN service with the modelled ClientLimitExceededException

_Filed: 2026-12-08T03:56:01Z_
_Operation: CreateSignalingChannel | Class: error-response_

> _Note: this issue was identified against the code base at commit `a5c033dec3b7e657018e3d31e708d6e8b80b96a3`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`CreateSignalingChannel` is fully implemented. After it has inserted the channel record it hands the channel to the signaling crate's registry; when that call answers `ChannelRegistration::Unservable` — "This emulator carries no store for the signaling service (it was mounted on an engine that has none), or the ARN is not a signaling-channel ARN" — the handler rolls the record back and answers the SCAFFOLD signal, `CreateSignalingChannelError::not_implemented(Self::NAME)`. That renders as HTTP 501 with the wire code `NotImplemented` and the message "operation CreateSignalingChannel is scaffolded but not implemented in this emulator", i.e. the response claims nobody has written this handler, for a request whose handler just ran, created a record and undid it.

Three statements in THIS crate contradict that branch:

1. `src/service.rs` takes the `override_routing_error` seam precisely because "the framework's `rest` default (`501 NotImplemented`) is a status this service never answers" — yet an operation this same service mounts answers 501 on this path. It is the ONLY `not_implemented(..)` call site left in the crate's whole `src/ops/` tree (every one of the 32 operations is implemented).
2. The SAME handler, 180 lines earlier, meets the structurally identical condition — a store this emulator was assembled without — and answers it with a MODELLED error: `ClientLimitExceededException` "The signaling channel store is unavailable. Try again later." The sibling arm of the very same `match` answers the registry's other failure (`AtCapacity`) with the modelled `AccountChannelLimitExceededException`. So of the three outcomes of one call, two are modelled and one is the scaffold signal.
3. `src/scaffolded.rs` states the semantics the branch violates: a 501 "says 'nobody has written this yet', which is a different claim and is counted as one".

The crate's other two writers of the same registry do not answer 501 for the same outcome either: `UpdateSignalingChannel` discards it (`let _restated = ...`) and `DeleteSignalingChannel` discards `forget_channel_of`'s outcome, so one condition is handled three different ways inside one crate and only this one mislabels an implemented handler as unwritten.

## Evidence

The branch, in the implemented handler — services/service-com-amazonaws-kinesisvideo-kinesisvideo-20170930/src/ops/create_signaling_channel.rs:351-355:
```
                // No signaling store on this engine at all: the channel's data plane is
                // not something this emulator can serve here, which is the scaffold's
                // answer rather than a modelled client error.
                _ => CreateSignalingChannelError::not_implemented(Self::NAME),
```

The SAME handler's answer for a missing store of its own service — src/ops/create_signaling_channel.rs:171-183:
```
        let Some(state) = crate::state::service_state(&*self.engine) else {
            return Err(
                CreateSignalingChannelErrorModeled::ClientLimitExceededException(
                    ClientLimitExceededException {
                        message: Some(
                            "The signaling channel store is unavailable. Try again later."
                                .to_string(),
                        ),
                    },
                )
                .into(),
            );
        };
```

The sibling arm of the same `match`, which IS modelled — src/ops/create_signaling_channel.rs:337-349:
```
                signaling::ChannelRegistration::AtCapacity => {
                    CreateSignalingChannelErrorModeled::AccountChannelLimitExceededException(
```

What the scaffold signal renders as — src/scaffolded.rs:287 (`Self::NotImplemented(_) => 501,`), src/scaffolded.rs:275 (`Self::NotImplemented(_) => "NotImplemented",`) and src/scaffolded.rs:96:
```
                "operation {operation} is scaffolded but not implemented in this emulator"
```

This crate's own statement that it never answers that status — src/service.rs:56-58:
```
//! ([`unknown_operation`]), which is the one wording every endpoint of it states an
//! unroutable request in — the framework's `rest` default (`501 NotImplemented`) is a
//! status this service never answers.
```
restated at src/service.rs:196-198:
```
        // routing table resolved it. The framework's `rest` default is `501
        // NotImplemented`, which this family's endpoints never answer: a request whose
```

The semantics an implemented operation must not claim — src/scaffolded.rs:212-213:
```
    /// together. Answer it INSTEAD of `not_implemented` — a 501 says "nobody has
    /// written this yet", which is a different claim and is counted as one.
```

The condition the outcome names — services/service-com-amazonaws-kinesisvideosignaling-awsacuitysignalingservice/src/state.rs:200-203:
```
    /// This emulator carries no store for the signaling service (it was mounted on an
    /// engine that has none), or the ARN is not a signaling-channel ARN — in neither case
    /// is there a registry entry to make.
    Unservable,
```

The two writers that discard the same outcome — src/ops/update_signaling_channel.rs:271-275 (`let _restated = ...register_channel_of(...)`) and src/ops/delete_signaling_channel.rs:288-291 (`forget_channel_of(...)`, result unused).

Test coverage: grepping the crate for `501|NotImplemented|not_implemented` finds this one call site in `src/ops/`, the comments in `src/service.rs`, `src/scaffolded.rs` itself, the unit-test fixtures in `src/service/refusal_envelope.rs:250-253` and `src/service/error_message_member.rs:244-246` (which only assert a 501 body is passed through untouched), and `tests/all/stream_data_endpoint.rs:525`, which is the data plane's own `NO_WEBSOCKETS` 501 (src/state/data_plane_serving.rs:198). No test in `tests/all` pins the 501 for this branch.

## Steps to Reproduce

1. Read src/ops/create_signaling_channel.rs:327-356: after the record is inserted and `signaling::register_channel_of` is called, the `_ =>` arm (i.e. `ChannelRegistration::Unservable`) returns `CreateSignalingChannelError::not_implemented(Self::NAME)`.
2. Read src/scaffolded.rs:275, :287 and :96: that variant renders HTTP 501 with the wire code `NotImplemented` and the message "operation CreateSignalingChannel is scaffolded but not implemented in this emulator".
3. Read src/ops/create_signaling_channel.rs:171-183: the same handler answers a missing store of this service with the modelled `ClientLimitExceededException` "The signaling channel store is unavailable. Try again later.", and :337-349 answers the registry's `AtCapacity` with the modelled `AccountChannelLimitExceededException`.
4. Read src/service.rs:56-58 and :196-198: this crate states that `501 NotImplemented` "is a status this service never answers" and overrides the framework default for that reason.
5. Mount `EmulatedService` on an engine that carries no signaling store (the condition `ChannelRegistration::Unservable` guards) and POST /createSignalingChannel {"ChannelName": "c1"}: the response is 501 `NotImplemented` claiming the operation is unwritten, although the handler ran, inserted a record and rolled it back.
