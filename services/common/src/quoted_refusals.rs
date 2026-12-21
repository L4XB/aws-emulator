// SPDX-License-Identifier: CC0-1.0

//! A refusal whose clause QUOTES the value the request carried, as a wrapper any service
//! can serve its operations behind.
//!
//! # The rule
//!
//! An AWS constraint clause states the value that broke the constraint as the request
//! carried it — `Value '<the submitted value>' at '<member>' failed to satisfy
//! constraint: …` — however long that value was. The framework's own constraint walk
//! does not: it renders the value into the clause through a ceiling of its own (a
//! byte-bounded prefix plus `... [<n> bytes]`,
//! `vendor/smithy-schema-server/src/constraints.rs`), which is wire text AWS never
//! emits. A caller comparing the echo against what it sent then cannot find its own
//! value in it, and a caller that fixes the parameter from the clause is shown a value
//! it never submitted.
//!
//! # Why this cannot live in `Service::override_refusal`
//!
//! That seam is handed the violations ALONE — by then the value the framework elided is
//! gone, and the request it came from is out of reach. Restoring it takes the request, so
//! it has to happen where the request still is: around the operation. [`QuotedRefusals`]
//! is that wrapper. It re-reads the request through the framework's OWN machinery
//! ([`crate::validation::refusing_violations`] — the protocol's deserializer and
//! `constraints::validate` over the built input), so it cannot find a different set of
//! violations from the walk that follows it, and every bound on what one clause may quote
//! is that module's.
//!
//! The wording itself is NOT this wrapper's: the refusal is rendered through the service's
//! own [`Service::override_refusal`] and its generated envelope, exactly as the walk would
//! have rendered it. Only the clause's value half changes, and only where the framework
//! elided it.
//!
//! WHICH clauses have that value half restored is the service's own choice, because what AWS
//! quotes at a position is each operation's recorded fact: [`QuotedRefusals::new`] states the
//! submitted value at every position the walk can render one for, a collection included, and
//! [`QuotedRefusals::restoring_elided_values`] restores only the clause whose stored text is
//! the framework's elision of a value and leaves every other clause the framework's own text.
//! A service whose recorded clause names the member and the requirement ALONE where the
//! validating walk WITHHELD the value — a `@sensitive` member's — restores the elided value
//! and nothing else
//! ([`QuotedRefusals::over_restoring_elided_values_keeping_withheld`]), because putting a
//! withheld value back is a second, independent claim about that service.
//!
//! # Services still carrying their own copy
//!
//! The restoring rule predates this wrapper and is inlined in the service crates that
//! needed it before there was anywhere shared to put the wrapper itself
//! (`grep -rln 'quoting_the_whole_submitted_value' services/*/src` lists them). Those
//! copies are to be MIGRATED onto this module; nothing new should inline it again.

use aws_smithy_runtime_api::http::{Request as RtRequest, Response as RtResponse};
use aws_smithy_schema_server::ProtocolError;
use smithy_server_runtime::{
    BoxFuture, ErasedOperation, Operation, OperationContext, Refusal, Service, Violation,
};

/// One modelled operation, served with every constraint clause of its refusals quoting the
/// value the request carried.
///
/// Nothing else is re-implemented: a request this wrapper does not refuse is handed to the
/// generated [`ErasedOperation::run`], which owns deserialize -> validate -> handle ->
/// serialize, telemetry and every modelled error.
///
/// The cost is DELIBERATE, and the same one [`crate::front_door`] states: a request that
/// IS refused is read twice, once here and once by the walk, because the framework hands
/// no already-built input to an operation. Both reads are the framework's own, over bytes
/// its body limits already bound. The second read is what a framework that handed the
/// built input to an operation would remove — until it does, the collecting walk is the
/// only place a clause's value half can be restored from.
///
/// The operation behind it is held ERASED, and the walk that reads its input as a function
/// POINTER, so the wrapper is ONE type rather than one per operation: nothing in the body
/// below is about which type carried the request, and a body compiled once for every
/// operation of every service that wraps one is what the test binary linking every service
/// cannot afford (the same reason `crate::validation`'s own walk splits its
/// type-independent half out).
pub struct QuotedRefusals {
    operation: Box<dyn ErasedOperation>,
    /// Collects the violations of one request against the input schema of the operation
    /// BEHIND this wrapper — its own, or (for an operation already wrapped in another
    /// layer, which is no longer an [`Operation`]) the one named to [`Self::over`].
    collect: Collect,
}

/// How a wrapper collects the violations that refuse one request: the framework's own
/// walk, bound to one operation's input schema.
///
/// The PLAIN walk is held as the three values it needs — the read of the request's body
/// (the one thing per input TYPE), the input schema the violations are collected against,
/// and the echo mode — rather than as a function compiled once per operation. A mode that
/// post-processes what the walk found (the restoring modes below) is still a function, since
/// what it does after the walk is the mode itself. Why it matters: a body per operation of
/// every service that wraps one is what the test binary linking every service cannot afford,
/// which is the same reason this wrapper is ONE type rather than one per operation.
enum Collect {
    /// The walk, reached through the crate's one non-generic entry to it
    /// ([`crate::validation::violations_read`]) with no per-operation body between.
    Walk {
        read: crate::validation::ReadInput,
        schema: &'static aws_smithy_schema::Schema,
        echoes: crate::validation::Echoes,
    },
    /// A mode that reads the same walk and then restores the value half of each clause.
    Restoring(fn(&dyn smithy_server_runtime::ServerHttpProtocol, &RtRequest) -> Vec<Violation>),
}

impl Collect {
    /// The violations this mode finds in `req`. ONE body for every operation of every
    /// service, for the reason [`Collect`] states.
    fn violations(
        &self,
        protocol: &dyn smithy_server_runtime::ServerHttpProtocol,
        req: &RtRequest,
    ) -> Vec<Violation> {
        match self {
            Self::Walk {
                read,
                schema,
                echoes,
            } => {
                crate::validation::violations_read(*read, schema, protocol, req, *echoes)
                    .violations
            }
            Self::Restoring(collect) => collect(protocol, req),
        }
    }
}

impl QuotedRefusals {
    /// Wrap one operation, already constructed from the shared engine.
    pub fn new<O: Operation + ErasedOperation + 'static>(operation: O) -> Self {
        Self {
            operation: Box::new(operation),
            collect: Collect::Walk {
                read: crate::validation::read_of::<O>(),
                schema: <O as Operation>::INPUT_SCHEMA,
                echoes: crate::validation::Echoes::Submitted,
            },
        }
    }

    /// [`Self::new`], with the largest single value one clause may quote stated by the
    /// SERVICE rather than taken from [`crate::validation::MAX_RESTORED_ECHO`].
    ///
    /// What it is for: the shared ceiling is sized for the members most models declare, and
    /// a model that declares a `@length` maximum ABOVE it — a policy document, a template —
    /// has refusals whose value could never be quoted in full, which is the one thing an AWS
    /// constraint clause always does. A service whose model declares such a member states its
    /// own ceiling here, from that member's declared maximum, so the ceiling is a MODEL
    /// constant and no response is sized by the request. Everything else is [`Self::new`]'s:
    /// the same collecting walk, the same violations, the same per-message total, and the same
    /// wording through the service's own refusal channel.
    ///
    /// The ceiling is named FIRST, so a caller spells it and leaves the operation's own type
    /// to be inferred from the argument as it is for [`Self::new`]:
    /// `QuotedRefusals::quoting_up_to::<MAX, _>(operation)`.
    pub fn quoting_up_to<const MAX_ECHO: usize, O: Operation + ErasedOperation + 'static>(
        operation: O,
    ) -> Self {
        Self {
            operation: Box::new(operation),
            collect: Collect::Walk {
                read: crate::validation::read_of::<O>(),
                schema: <O as Operation>::INPUT_SCHEMA,
                echoes: crate::validation::Echoes::SubmittedUpTo(MAX_ECHO),
            },
        }
    }

    /// The same wrapper, restoring ONLY the clause whose stored text IS the framework's
    /// elision of the submitted value ([`crate::validation_message::quoting_the_whole_submitted_value`]).
    ///
    /// For a service whose OTHER clauses are recorded as the framework already writes them:
    /// the count summary of a collection whose own `@length` was broken (`<n> items`), a value
    /// with no text rendering, a `@sensitive` value the validating walk withheld. [`Self::new`]
    /// states the value AWS quotes at every one of those positions too, which is right for a
    /// service whose recordings show it and a regression for one whose recordings show the
    /// summary — so which of the two a service serves is the service's own choice, and this is
    /// the narrower one. Everything else is [`Self::new`]'s: the same collecting walk, the same
    /// violations, the same bounds, the same wording through the service's own refusal channel.
    pub fn restoring_elided_values<O: Operation + ErasedOperation + 'static>(
        operation: O,
    ) -> Self {
        Self {
            operation: Box::new(operation),
            collect: Collect::Restoring(restoring_elided_values::<O>),
        }
    }
}

impl QuotedRefusals {
    /// Wrap an operation that is already wrapped in another layer — so it is an
    /// [`ErasedOperation`] but no longer an [`Operation`] — naming the operation `S` whose
    /// input schema its violations are collected against.
    ///
    /// The layer is handed over ALREADY BOXED: `S` is named explicitly here, and a second
    /// type parameter for the layer's own type would have to be named with it, so erasing it
    /// at the call site is what keeps `S` the only thing a caller spells.
    pub fn over<S: Operation>(operation: Box<dyn ErasedOperation>) -> Self {
        Self {
            operation,
            collect: Collect::Walk {
                read: crate::validation::read_of::<S>(),
                schema: <S as Operation>::INPUT_SCHEMA,
                echoes: crate::validation::Echoes::Submitted,
            },
        }
    }

    /// [`Self::over`] for a service that restores only the clause the framework elided
    /// ([`Self::restoring_elided_values`]).
    pub fn over_restoring_elided_values<S: Operation>(
        operation: Box<dyn ErasedOperation>,
    ) -> Self {
        Self {
            operation,
            collect: Collect::Restoring(restoring_elided_values::<S>),
        }
    }

    /// [`Self::over_restoring_elided_values`] for a service whose clause about a COLLECTION
    /// member quotes that collection too.
    ///
    /// Two classes of clause carry a value the framework's own walk did not write from the
    /// request, and a service whose recordings show both needs both restored out of ONE read
    /// of it: a value the walk ELIDED (the scalar case
    /// [`Self::over_restoring_elided_values`] answers) and a collection the walk could only
    /// SUMMARISE — `<n> items` for a list, `<n> entries` for a map, neither of which any
    /// caller sent — where AWS quotes the collection itself, rendered the way a list or a map
    /// renders ([`crate::validation_message::quoting_the_submitted_collection`]). Both
    /// restorations run over the same collected violations, so a request is still read once
    /// and every other clause keeps the framework's own text: a collection whose elements the
    /// shared walk cannot render, or one past the bounds that walk states, keeps the summary.
    pub fn over_restoring_elided_values_and_collections<S: Operation>(
        operation: Box<dyn ErasedOperation>,
    ) -> Self {
        Self {
            operation,
            collect: Collect::Restoring(restoring_elided_values_and_collections::<S>),
        }
    }

    /// [`Self::over_restoring_elided_values_and_collections`], with the largest single value
    /// one clause may quote stated by the SERVICE rather than taken from
    /// [`crate::validation::MAX_RESTORED_ECHO`].
    ///
    /// The knob [`Self::quoting_up_to`] takes, on the mode that restores BOTH an elided value
    /// and a summarised collection, and it is stated for the same reason: the shared ceiling
    /// is sized for the members most models declare, and a model that declares a `@length`
    /// maximum ABOVE it — a policy document, a template — has refusals whose value could never
    /// be quoted in full, which is the one thing an AWS constraint clause always does. A
    /// service whose model declares such a member states its own ceiling here, from that
    /// member's declared maximum, so the ceiling is a MODEL constant and no response is sized
    /// by the request. Everything else is
    /// [`Self::over_restoring_elided_values_and_collections`]'s: one collecting walk, the same
    /// violations, the same bounds on a COMPOSITE's rendering, the same wording through the
    /// service's own refusal channel.
    ///
    /// The ceiling is named FIRST, so a caller spells it and leaves the operation it is
    /// collected against to be named after it.
    pub fn over_restoring_elided_values_and_collections_quoting_up_to<
        const MAX_ECHO: usize,
        S: Operation,
    >(
        operation: Box<dyn ErasedOperation>,
    ) -> Self {
        Self {
            operation,
            collect: Collect::Restoring(
                restoring_elided_values_and_collections_quoting_up_to::<S, MAX_ECHO>,
            ),
        }
    }

    /// [`Self::over_restoring_elided_values`] for a service whose clause states NO value at a
    /// member the validating walk WITHHELD one for.
    ///
    /// The restoring step puts a withheld value — a `@sensitive` member's, which the
    /// framework's walk drops as it records the violation — back as that walk itself would
    /// have stored it, for a service whose published clause quotes it. A service whose
    /// recordings show that clause naming the member and the requirement ALONE needs the
    /// redaction left in place, and the two are independent claims about the service being
    /// reproduced, so which of them it serves is chosen here. Everything else is
    /// [`Self::over_restoring_elided_values`]'s: the same collecting walk, the same
    /// violations, the same bounds, the same wording through the service's own refusal
    /// channel.
    pub fn over_restoring_elided_values_keeping_withheld<S: Operation>(
        operation: Box<dyn ErasedOperation>,
    ) -> Self {
        Self {
            operation,
            collect: Collect::Restoring(restoring_elided_values_keeping_withheld::<S>),
        }
    }

    /// [`Self::over_restoring_elided_values_keeping_withheld`], with the largest single value
    /// one clause may quote stated by the SERVICE rather than taken from
    /// [`crate::validation::MAX_RESTORED_ECHO`].
    ///
    /// The knob [`Self::quoting_up_to`] takes, on the mode that restores an elided value and
    /// leaves a withheld one withheld, and it is stated for the same reason: the shared ceiling
    /// is sized for the members most models declare, and a model that declares a `@length`
    /// maximum ABOVE it — a policy document, a template — has refusals whose value could never
    /// be quoted in full, which is the one thing an AWS constraint clause always does. A
    /// service whose model declares such a member states its own ceiling here, from that
    /// member's declared maximum, so the ceiling is a MODEL constant and no response is sized
    /// by the request. Everything else is
    /// [`Self::over_restoring_elided_values_keeping_withheld`]'s: the same collecting walk, the
    /// same violations, the same treatment of a value the walk withheld, and the same wording
    /// through the service's own refusal channel.
    ///
    /// The ceiling is named FIRST, so a caller spells it and leaves the operation it is
    /// collected against to be named after it.
    pub fn over_restoring_elided_values_keeping_withheld_quoting_up_to<
        const MAX_ECHO: usize,
        S: Operation,
    >(
        operation: Box<dyn ErasedOperation>,
    ) -> Self {
        Self {
            operation,
            collect: Collect::Restoring(
                restoring_elided_values_keeping_withheld_quoting_up_to::<S, MAX_ECHO>,
            ),
        }
    }

    /// How this service refuses `req`, with each clause quoting the value the request
    /// carried — or `None` when `req` breaks no modelled constraint, which leaves it to
    /// the wrapped operation.
    fn refusal(&self, svc: &dyn Service, req: &RtRequest) -> Option<RtResponse> {
        let definition = svc.definition();
        let violations = self.collect.violations(definition.protocol(), req);
        if violations.is_empty() {
            return None;
        }
        // The service's own wording, asked exactly as the framework's walk asks it, so a
        // refusal this wrapper renders and one the walk renders cannot differ in anything
        // but the clause's value half.
        let chosen = svc.override_refusal(&Refusal::Invalid(violations.clone()));
        Some(definition.refusal_response(ProtocolError::Invalid(violations), chosen, req))
    }
}

/// The violations that refuse one request against `O`'s input schema, with the value half of
/// a clause restored ONLY where the framework's own walk elided it
/// ([`QuotedRefusals::restoring_elided_values`]).
///
/// The same collecting walk every other mode runs, read through the echo it pairs each
/// violation with ([`crate::validation::refusing_violations_with_echoes`]) rather than through
/// the restoring walk, so a clause the framework wrote from something that is not an elided
/// value keeps the framework's own text.
fn restoring_elided_values<O: Operation>(
    protocol: &dyn smithy_server_runtime::ServerHttpProtocol,
    req: &RtRequest,
) -> Vec<Violation> {
    crate::validation::refusing_violations_with_echoes::<O>(protocol, req)
        .into_iter()
        .map(|(violation, echo)| {
            crate::validation_message::quoting_the_whole_submitted_value(violation, &echo)
        })
        .collect()
}

/// [`restoring_elided_values`], with the value half of a clause about a COLLECTION member
/// restored to the collection the request carried
/// ([`QuotedRefusals::over_restoring_elided_values_and_collections`]).
///
/// The same single collecting walk, read through the echo it pairs each violation with, and
/// the two shared restoring rules applied in turn: a clause whose stored text is the
/// framework's elision of a value is restored from the echo, and a clause whose stored text
/// is the framework's size summary of a collection is restored to that collection's own
/// rendering. A clause that is neither keeps the framework's own text.
fn restoring_elided_values_and_collections<O: Operation>(
    protocol: &dyn smithy_server_runtime::ServerHttpProtocol,
    req: &RtRequest,
) -> Vec<Violation> {
    restored_values_and_collections(crate::validation::refusing_violations_with_echoes::<O>(
        protocol, req,
    ))
}

/// [`restoring_elided_values_and_collections`], quoting one LEAF value up to the ceiling the
/// SERVICE stated
/// ([`QuotedRefusals::over_restoring_elided_values_and_collections_quoting_up_to`]).
///
/// A function rather than a closure because a restoring mode travels as a plain function
/// pointer ([`Collect`]), so the ceiling travels as a const generic argument of it. The
/// restoring step is the shared one, so a service that raises the ceiling words its clauses
/// exactly as one that does not.
fn restoring_elided_values_and_collections_quoting_up_to<O: Operation, const MAX_ECHO: usize>(
    protocol: &dyn smithy_server_runtime::ServerHttpProtocol,
    req: &RtRequest,
) -> Vec<Violation> {
    restored_values_and_collections(
        crate::validation::refusing_violations_with_echoes_quoting_up_to::<O>(
            protocol, req, MAX_ECHO,
        ),
    )
}

/// The two shared restoring rules applied in turn to every violation of one refusal: a clause
/// whose stored text is the framework's elision of a value is restored from the echo, and a
/// clause whose stored text is the framework's size summary of a collection is restored to
/// that collection's own rendering. A clause that is neither keeps the framework's own text.
///
/// One body for every mode that restores both, so the ceiling a mode states cannot come with a
/// second spelling of the restoring itself.
fn restored_values_and_collections(
    refusing: Vec<(Violation, crate::validation::SubmittedEcho)>,
) -> Vec<Violation> {
    refusing
        .into_iter()
        .map(|(violation, echo)| {
            let restored =
                crate::validation_message::quoting_the_whole_submitted_value(violation, &echo);
            crate::validation_message::quoting_the_submitted_collection(restored, echo)
        })
        .collect()
}

/// [`restoring_elided_values`], leaving a violation whose value the validating walk WITHHELD
/// exactly as that walk recorded it
/// ([`QuotedRefusals::over_restoring_elided_values_keeping_withheld`]).
///
/// The same collecting walk and the same restoring step, asked of one violation fewer: a
/// clause whose value the walk dropped states the member and the requirement alone, so the
/// echo collected beside it is not read at all.
fn restoring_elided_values_keeping_withheld<O: Operation>(
    protocol: &dyn smithy_server_runtime::ServerHttpProtocol,
    req: &RtRequest,
) -> Vec<Violation> {
    crate::validation::refusing_violations_with_echoes::<O>(protocol, req)
        .into_iter()
        .map(|(violation, echo)| restored_keeping_withheld(violation, &echo))
        .collect()
}

/// [`restoring_elided_values_keeping_withheld`], quoting one LEAF value up to the ceiling the
/// SERVICE stated
/// ([`QuotedRefusals::over_restoring_elided_values_keeping_withheld_quoting_up_to`]).
///
/// A function rather than a closure because a restoring mode travels as a plain function
/// pointer ([`Collect`]), so the ceiling travels as a const generic argument of it. The
/// restoring step is the shared one, so a service that raises the ceiling words its clauses
/// exactly as one that does not.
fn restoring_elided_values_keeping_withheld_quoting_up_to<O: Operation, const MAX_ECHO: usize>(
    protocol: &dyn smithy_server_runtime::ServerHttpProtocol,
    req: &RtRequest,
) -> Vec<Violation> {
    crate::validation::refusing_violations_with_echoes_quoting_up_to::<O>(protocol, req, MAX_ECHO)
        .into_iter()
        .map(|(violation, echo)| restored_keeping_withheld(violation, &echo))
        .collect()
}

/// ONE violation with the value half restored where the framework's walk ELIDED it, and left
/// exactly as that walk recorded it where it WITHHELD it.
///
/// The rule [`QuotedRefusals::over_restoring_elided_values_keeping_withheld`] applies to a whole
/// refusal, stated for one violation so that a service whose refusal needs the collections the
/// request carried — which this wrapper cannot hand to the wording seam, since
/// [`Service::override_refusal`](smithy_server_runtime::Service::override_refusal) is given the
/// violations alone — restores its clauses through the SAME step rather than through a second
/// spelling of it. Such a service is to be migrated onto a mode of this wrapper once one exists;
/// the restoring rule itself must not be written twice meanwhile.
#[must_use]
pub fn restored_keeping_withheld(
    violation: Violation,
    echo: &crate::validation::SubmittedEcho,
) -> Violation {
    if violation.sensitive {
        violation
    } else {
        crate::validation_message::quoting_the_whole_submitted_value(violation, echo)
    }
}

impl ErasedOperation for QuotedRefusals {
    fn run<'r>(
        &'r self,
        svc: &'r dyn Service,
        req: &'r RtRequest,
        ctx: &'r OperationContext<'r>,
    ) -> BoxFuture<'r, RtResponse> {
        Box::pin(async move {
            // The definition is read, used and dropped inside this one call:
            // `&dyn ErasedServiceDefinition` is not `Sync`, so holding it across the await
            // below would make this future non-`Send`.
            if let Some(response) = self.refusal(svc, req) {
                return response;
            }
            self.operation.run(svc, req, ctx).await
        })
    }

    /// The wrapped operation's modelled auth schemes: wrapping an operation must not
    /// change which schemes sign it.
    fn auth_schemes(&self) -> Option<&'static [&'static str]> {
        self.operation.auth_schemes()
    }
}
