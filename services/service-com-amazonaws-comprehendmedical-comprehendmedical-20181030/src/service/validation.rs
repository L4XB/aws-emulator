// SPDX-License-Identifier: CC0-1.0

//! How this service words a request the framework refused before any handler ran.
//!
//! The framework walks the modelled input constraints and hands [`Refusal`] to
//! `service.rs` STRUCTURALLY — one [`Violation`] per offending value, carrying the path
//! it sits at, what it failed and what it held — and leaves the words to the service,
//! because no model records them. This module is that wording for every constrained
//! member of every operation of this service: ONE formatter, so no operation can state a
//! refusal its own way, and nothing here is keyed to a submitted value. What it does read
//! about the served operation is the FAMILY it belongs to and the text limit it publishes
//! ([`crate::service::text_limit`]), because both decide the refusal the recorded wire
//! carries.
//!
//! The dialect it implements:
//!
//! * the envelope is AWS's — `N validation error(s) detected: ` over one clause per
//!   violated constraint — and a clause names the offending MEMBER PATH and the
//!   CONSTRAINT it broke (the pattern, the length bound, the numeric bound, the enum's
//!   value set), both taken from the framework's own structural description of the
//!   violation, so the message always reports WHICH constraint failed;
//! * NO clause states a value: it reads `Value at '<path>' …` whether the caller sent a
//!   value the constraint refused or left the member out altogether. Every input of this
//!   service may carry a patient's clinical text or an identifier derived from it, and the
//!   member plus the constraint are what a caller acts on; the recorded wire shows the
//!   absent-member clause carrying no value token either, so the `null` that stands for an
//!   absent value is not stated any more than a submitted one is;
//! * a `@pattern` requirement quotes the model's expression verbatim, anchors included:
//!   a caller that lifts the expression out of the message gets the one the model
//!   declares;
//! * the error CODE names the layer that DECIDED the refusal rather than the operation
//!   that was called. Clinical text past the length maximum the served operation enforces
//!   is the one condition this service models an error of its own for
//!   (`TextSizeLimitExceededException`, declared by every text-inference operation for
//!   exactly that), so it keeps that code. Every other constraint on the input of a
//!   SYNCHRONOUS text-inference call is weighed by the request pipeline ahead of the
//!   handler, and carries that pipeline's own `ValidationException`. A constraint on an
//!   input an ASYNCHRONOUS job operation resolves itself — a job id, a filter, a page
//!   size, the data-access role — is the operation's to refuse, under the modelled
//!   `InvalidRequestException` every operation of this model declares for a bad value;
//! * one clause is stated per OPERATION rather than per shape: the length maximum a
//!   text clause names is the limit the served operation enforces
//!   ([`crate::service::text_limit`]), which for one of them is narrower than the
//!   `@length` maximum of the member's shared shape;
//! * one member this service validates ITSELF rather than at the request boundary: a
//!   data-access role ARN that was provided and does not fit the modelled IAM role ARN
//!   shape is refused with the service's own reason tag
//!   ([`DATA_ACCESS_ROLE_ARN_INVALID`]). The same code covers a well-formed ARN naming a
//!   role the service cannot assume, so the tag — not the code — is what tells a caller
//!   to correct the string rather than the role.

use smithy_server_runtime::{Refusal, Refused, Violation, ViolationKind};

/// The error code this service answers a bad input value with: the modelled
/// `InvalidRequestException` (`@httpError 400`), which every operation of this model
/// declares. Restated here because `override_refusal` replaces the code and the message
/// TOGETHER — a client branches on the code.
const INVALID_REQUEST_EXCEPTION: &str = "InvalidRequestException";

/// The error code this service answers text past its modelled length maximum with: the
/// modelled `TextSizeLimitExceededException` (`@httpError 400`), declared by the
/// operations that take clinical text.
const TEXT_SIZE_LIMIT_EXCEEDED_EXCEPTION: &str = "TextSizeLimitExceededException";

/// The error code a constraint the REQUEST PIPELINE weighed is answered with:
/// `ValidationException`, the class that layer refuses a readable value with. This model
/// declares a shape of that name as well (`@httpError 400`, a `Message` member), so the
/// status and the body member are the same ones every other refusal of this service
/// carries; what the code says is that nothing of the request reached the operation.
const VALIDATION_EXCEPTION: &str = "ValidationException";

/// The member carrying the clinical text of a synchronous inference call, as a validation
/// path spells it: `smithy_query(query="operation",operation="DetectEntitiesV2,InferRxNorm")`
/// shows `Text` targeting `BoundedLengthString` (`@length 1..20000`) and
/// `OntologyLinkingBoundedLengthString` (`@length 1..10000`). A path segment is
/// lowerCamel, so a violation on one of them is reported at `text`.
const TEXT_MEMBER: &str = "text";

/// The member naming the IAM role an asynchronous job reads and writes Amazon S3 with, as
/// a validation path spells it: every `Start*Job` operation of the model declares
/// `DataAccessRoleArn` targeting `IamRoleArn` (`@length 20..2048`,
/// `@pattern ^arn:aws(-[^:]+)?:iam::[0-9]{12}:role/.+$`).
const DATA_ACCESS_ROLE_ARN_MEMBER: &str = "dataAccessRoleArn";

/// What this service reports for a data-access role ARN that does not fit the modelled
/// shape: its own reason tag, then the sentence. The tag is the discriminator between the
/// two failures that share `InvalidRequestException` — a syntactically wrong ARN, fixed by
/// correcting the string, and a well-formed one naming a role the service cannot assume,
/// fixed by creating or re-trusting the role.
const DATA_ACCESS_ROLE_ARN_INVALID: &str =
    "DATA_ACCESS_ROLE_ARN_INVALID: The provided dataAccessRoleArn is invalid.";

/// The subject the framework renders for a violation carrying no value, and the subject
/// every clause of this dialect carries instead: the slot a value would be stated in is
/// empty, so the `null` that stands for an absent one is not stated there either.
const NULL_SUBJECT: &str = "Value null at '";
const WITHHELD_SUBJECT: &str = "Value at '";

/// The member a violation is reported on: the LAST segment of its path, which is the one
/// whose value broke the constraint whatever structure or collection it sits in.
fn member_of(path: &str) -> &str {
    path.split('.').next_back().unwrap_or(path)
}

/// Whether `violation` is a value the caller SENT (rather than a member it left out)
/// outside `member`'s constraints.
fn submitted_value_of(violation: &Violation, member: &str) -> bool {
    // A value the walk withheld (a `@sensitive` member's) was still SENT: the violation
    // carries no copy of it, which is what `sensitive` says, not that the member was
    // absent.
    (violation.value.is_some() || violation.sensitive)
        && violation.kind != ViolationKind::MissingRequiredMember
        && member_of(&violation.path).eq_ignore_ascii_case(member)
}

/// Whether the request being refused addressed a SYNCHRONOUS text-inference operation —
/// the family whose whole input is the submitted document, which the request pipeline
/// weighs before the operation is reached.
///
/// Asked of the operation this request was routed to, read from the scope the
/// served-operation layer opens because the refusal seam is handed no request, and
/// answered by the one table that knows the family ([`crate::service::text_limit`]): an
/// operation that publishes a text limit is one of them, and a job operation is not.
/// Outside a served request (this module's own tests) no operation is in scope, so nothing
/// is claimed for the pipeline.
fn weighed_by_the_request_pipeline() -> bool {
    ::service_common::restated_refusal::served_operation()
        .as_deref()
        .and_then(super::text_limit::text_limit)
        .is_some()
}

/// The code the whole refusal travels with: text past its modelled length maximum is this
/// service's own text-size error, every other constraint the request pipeline weighed is
/// that layer's `ValidationException`, and a constraint an operation resolves itself is the
/// modelled client error.
fn code_for(violations: &[Violation]) -> &'static str {
    let text_too_long = violations.iter().any(|violation| {
        member_of(&violation.path).eq_ignore_ascii_case(TEXT_MEMBER)
            && matches!(violation.kind, ViolationKind::MaxLength(_))
    });
    if text_too_long {
        TEXT_SIZE_LIMIT_EXCEEDED_EXCEPTION
    } else if weighed_by_the_request_pipeline() {
        VALIDATION_EXCEPTION
    } else {
        INVALID_REQUEST_EXCEPTION
    }
}

/// The constraint a clause states: the one the framework reported, except for text past a
/// length maximum, where it is the limit the SERVED operation enforces.
///
/// The boundary walks the `@length` trait of the member's own shape, which is the widest
/// value that member can hold and is shared by several operations; what a caller is
/// refused against is the limit of the operation it called
/// ([`crate::service::text_limit`]). The operation is the one this request was routed to —
/// the refusal seam is handed no request, so it is read from the scope the served-operation
/// layer opens — and outside a served request (this module's own tests) the framework's
/// bound stands.
fn constraint_of(violation: &Violation) -> ViolationKind {
    if matches!(violation.kind, ViolationKind::MaxLength(_))
        && member_of(&violation.path).eq_ignore_ascii_case(TEXT_MEMBER)
    {
        if let Some(limit) = ::service_common::restated_refusal::served_operation()
            .as_deref()
            .and_then(super::text_limit::text_limit)
        {
            return ViolationKind::MaxLength(i64::from(limit));
        }
    }
    violation.kind.clone()
}

/// The whole message for text longer than the limit the operation enforces ITSELF, past a
/// modelled maximum the boundary admitted.
///
/// The same envelope and the same clause as a boundary refusal of text past its length
/// maximum — one formatter for both, so a caller cannot tell from the words which side of
/// the request walk noticed. The value is withheld as every clause of this dialect
/// withholds it.
pub(crate) fn text_over_limit(limit: i32) -> String {
    envelope(&[Violation {
        path: TEXT_MEMBER.to_string(),
        kind: ViolationKind::MaxLength(i64::from(limit)),
        value: None,
        sensitive: true,
    }])
    .unwrap_or_default()
}

/// One violation as a clause of the envelope.
///
/// The requirement sentence and the member path are the framework's own
/// ([`Violation::message`]), so this service cannot drift from them; what this chooses is
/// that no value is stated, and which limit a text-length clause names
/// ([`constraint_of`]).
fn clause(violation: &Violation) -> String {
    let restated = Violation {
        path: violation.path.clone(),
        kind: constraint_of(violation),
        value: None,
        sensitive: violation.sensitive,
    };
    // Rendered as the framework renders a violation with no value, then stripped of the
    // `null` that stands for one: this service states the member and the requirement, and
    // no token where a value would go — for a value it declines to echo and for a member
    // the request never carried alike.
    restated.message().replacen(NULL_SUBJECT, WITHHELD_SUBJECT, 1)
}

/// AWS's envelope over one clause per violation, in the order the walk found them.
///
/// Restated here rather than taken from [`aws_smithy_schema_server::envelope`], which
/// renders it from the violations themselves: every clause of this dialect withholds a
/// value the framework always renders, so the clauses are built first and joined after.
fn envelope(violations: &[Violation]) -> Option<String> {
    let clauses: Vec<String> = violations.iter().map(clause).collect();
    match clauses.len() {
        0 => None,
        1 => Some(format!("1 validation error detected: {}", clauses[0])),
        n => Some(format!(
            "{n} validation errors detected: {}",
            clauses.join("; ")
        )),
    }
}

/// How this service states `refusal`, or `None` to keep the framework's wording.
///
/// The data-access role ARN is asked FIRST: that member is checked by the service itself,
/// which answers its own tagged sentence rather than a boundary clause, so a request
/// carrying a malformed one is stated as that failure. Only an input-constraint refusal is
/// reworded at all — an authentication refusal is a different failure with a different
/// code and status, and nothing about it is this service's to word.
pub(crate) fn refused(refusal: &Refusal) -> Option<Refused> {
    let Refusal::Invalid(violations) = refusal else {
        return None;
    };
    if violations
        .iter()
        .any(|violation| submitted_value_of(violation, DATA_ACCESS_ROLE_ARN_MEMBER))
    {
        return Some(Refused {
            code: INVALID_REQUEST_EXCEPTION.to_string(),
            message: DATA_ACCESS_ROLE_ARN_INVALID.to_string(),
        });
    }
    Some(Refused {
        code: code_for(violations).to_string(),
        message: envelope(violations)?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// One violation of `kind` at `path`, holding `value`.
    fn violation(path: &str, kind: ViolationKind, value: Option<&str>) -> Violation {
        Violation {
            path: path.to_string(),
            kind,
            value: value.map(str::to_string),
            sensitive: false,
        }
    }

    /// The member constants are the framework's own spelling of the model's member names,
    /// not literals that can drift from them.
    #[test]
    fn the_named_members_are_spelled_as_the_framework_spells_them() {
        for (member, named) in [("Text", TEXT_MEMBER), ("DataAccessRoleArn", DATA_ACCESS_ROLE_ARN_MEMBER)] {
            let spelled = ::aws_smithy_schema_server::constraints::path::member(member);
            assert_eq!(
                spelled, named,
                "case {member:?}: expected the framework's spelling {spelled:?}, got {named:?}"
            );
        }
    }

    /// RULE: a clause names the member path and the constraint that failed, and states no
    /// value — a member the request left out reads the same as one whose value was refused.
    #[test]
    fn a_clause_states_the_constraint_and_no_value() {
        // (case, path, kind, submitted value, the clause expected)
        let rows: [(&str, &str, ViolationKind, Option<&str>, &str); 8] = [
            (
                "a value outside its pattern",
                "jobId",
                ViolationKind::Pattern(r"^([\p{L}\p{Z}\p{N}_.:/=+\-%@]*)$".to_string()),
                Some("not#a#valid#job#id!"),
                r"Value at 'jobId' failed to satisfy constraint: Member must satisfy regular expression pattern: ^([\p{L}\p{Z}\p{N}_.:/=+\-%@]*)$",
            ),
            (
                "a nested value outside its pattern",
                "filter.jobName",
                ViolationKind::Pattern(r"^([\p{L}\p{Z}\p{N}_.:/=+\-%@]*)$".to_string()),
                Some("bad#name#!"),
                r"Value at 'filter.jobName' failed to satisfy constraint: Member must satisfy regular expression pattern: ^([\p{L}\p{Z}\p{N}_.:/=+\-%@]*)$",
            ),
            (
                "a number above its range maximum",
                "maxResults",
                ViolationKind::MaxValue("500".to_string()),
                Some("501"),
                "Value at 'maxResults' failed to satisfy constraint: Member must have value less \
                 than or equal to 500",
            ),
            (
                "a number below its range minimum",
                "maxResults",
                ViolationKind::MinValue("1".to_string()),
                Some("0"),
                "Value at 'maxResults' failed to satisfy constraint: Member must have value \
                 greater than or equal to 1",
            ),
            (
                "text above its length maximum",
                "text",
                ViolationKind::MaxLength(20_000),
                Some("aaaa"),
                "Value at 'text' failed to satisfy constraint: Member must have length less than \
                 or equal to 20000",
            ),
            (
                "a value below its length minimum",
                "text",
                ViolationKind::MinLength(1),
                Some(""),
                "Value at 'text' failed to satisfy constraint: Member must have length greater \
                 than or equal to 1",
            ),
            (
                "a member that was absent",
                "jobId",
                ViolationKind::MissingRequiredMember,
                None,
                "Value at 'jobId' failed to satisfy constraint: Member must not be null",
            ),
            (
                "the document itself, absent",
                "text",
                ViolationKind::MissingRequiredMember,
                None,
                "Value at 'text' failed to satisfy constraint: Member must not be null",
            ),
        ];

        for (case, path, kind, value, expected) in rows {
            let stated = clause(&violation(path, kind, value));
            assert_eq!(
                stated, expected,
                "case {case:?}: expected {expected:?}, got {stated:?}"
            );
        }
    }

    /// RULE: the envelope counts the clauses, and the code travels with the message.
    #[test]
    fn the_envelope_states_one_clause_per_violated_constraint() {
        let one = Refusal::Invalid(vec![violation(
            "jobId",
            ViolationKind::MaxLength(32),
            Some("over"),
        )]);
        let stated = refused(&one).expect("a constraint refusal is stated");
        assert_eq!(
            stated.code, INVALID_REQUEST_EXCEPTION,
            "expected the modelled client-error code, got {:?}",
            stated.code
        );
        assert_eq!(
            stated.message,
            "1 validation error detected: Value at 'jobId' failed to satisfy constraint: Member \
             must have length less than or equal to 32",
            "expected one clause, got {:?}",
            stated.message
        );

        let two = Refusal::Invalid(vec![
            violation("filter.jobName", ViolationKind::MaxLength(256), Some("over")),
            violation("maxResults", ViolationKind::MaxValue("500".to_string()), Some("501")),
        ]);
        let stated = refused(&two).expect("a constraint refusal is stated");
        assert_eq!(
            stated.message,
            "2 validation errors detected: Value at 'filter.jobName' failed to satisfy \
             constraint: Member must have length less than or equal to 256; Value at \
             'maxResults' failed to satisfy constraint: Member must have value less than or \
             equal to 500",
            "expected two clauses in the order the walk found them, got {:?}",
            stated.message
        );
    }

    /// RULE: text past its length MAXIMUM is the text-size error; outside a served request
    /// every other bad value is the modelled client error the job operations refuse with.
    #[test]
    fn only_text_past_its_length_maximum_is_the_text_size_error() {
        // (case, path, kind, the code expected)
        let rows: [(&str, &str, ViolationKind, &str); 4] = [
            (
                "text past the entity-detection limit",
                "text",
                ViolationKind::MaxLength(20_000),
                TEXT_SIZE_LIMIT_EXCEEDED_EXCEPTION,
            ),
            (
                "text past the ontology-linking limit",
                "text",
                ViolationKind::MaxLength(10_000),
                TEXT_SIZE_LIMIT_EXCEEDED_EXCEPTION,
            ),
            (
                "text under its minimum",
                "text",
                ViolationKind::MinLength(1),
                INVALID_REQUEST_EXCEPTION,
            ),
            (
                "another member past ITS length maximum",
                "jobId",
                ViolationKind::MaxLength(32),
                INVALID_REQUEST_EXCEPTION,
            ),
        ];
        for (case, path, kind, expected) in rows {
            let refusal = Refusal::Invalid(vec![violation(path, kind, Some("x"))]);
            let stated = refused(&refusal).expect("a constraint refusal is stated");
            assert_eq!(
                stated.code, expected,
                "case {case:?}: expected {expected:?}, got {:?}",
                stated.code
            );
        }
    }

    /// One refusal of a served request: what broke, and the error class the answer carries.
    struct ClassRow {
        /// What the row is about, named in every assertion.
        case: &'static str,
        /// The operation the request addressed.
        operation: &'static str,
        /// The member path the violation sits at.
        path: &'static str,
        /// The constraint it broke.
        kind: ViolationKind,
        /// The error code the refusal must carry.
        code: &'static str,
    }

    /// RULE: the error code names the LAYER that decided the refusal of the request being
    /// served — the request pipeline's `ValidationException` for a constraint weighed on
    /// the input of a synchronous text-inference call, this service's own
    /// `TextSizeLimitExceededException` for clinical text past the limit that operation
    /// enforces, and the modelled `InvalidRequestException` for an input an asynchronous
    /// job operation resolves itself.
    ///
    /// The rows span both families over several operations of each and every constraint
    /// class this service's inputs carry, rather than the one operation and one bound a
    /// recording reaches.
    #[tokio::test]
    async fn the_code_names_the_layer_that_refused_the_request() {
        let rows: &[ClassRow] = &[
            ClassRow {
                case: "text under its length minimum, ontology linking against RxNorm",
                operation: "InferRxNorm",
                path: "text",
                kind: ViolationKind::MinLength(1),
                code: VALIDATION_EXCEPTION,
            },
            ClassRow {
                case: "the document left out of an ontology-linking call",
                operation: "InferRxNorm",
                path: "text",
                kind: ViolationKind::MissingRequiredMember,
                code: VALIDATION_EXCEPTION,
            },
            ClassRow {
                case: "text under its length minimum, entity detection",
                operation: "DetectEntitiesV2",
                path: "text",
                kind: ViolationKind::MinLength(1),
                code: VALIDATION_EXCEPTION,
            },
            ClassRow {
                case: "the document left out of an identifier-detection call",
                operation: "DetectPHI",
                path: "text",
                kind: ViolationKind::MissingRequiredMember,
                code: VALIDATION_EXCEPTION,
            },
            ClassRow {
                case: "text under its length minimum, the deprecated entity detection",
                operation: "DetectEntities",
                path: "text",
                kind: ViolationKind::MinLength(1),
                code: VALIDATION_EXCEPTION,
            },
            ClassRow {
                case: "the document left out of a SNOMED CT call",
                operation: "InferSNOMEDCT",
                path: "text",
                kind: ViolationKind::MissingRequiredMember,
                code: VALIDATION_EXCEPTION,
            },
            ClassRow {
                case: "text past the limit ontology linking against ICD-10-CM enforces",
                operation: "InferICD10CM",
                path: "text",
                kind: ViolationKind::MaxLength(10_000),
                code: TEXT_SIZE_LIMIT_EXCEEDED_EXCEPTION,
            },
            ClassRow {
                case: "text past the narrower limit of the operation that was called",
                operation: "InferSNOMEDCT",
                path: "text",
                kind: ViolationKind::MaxLength(10_000),
                code: TEXT_SIZE_LIMIT_EXCEEDED_EXCEPTION,
            },
            ClassRow {
                case: "a job id outside its pattern",
                operation: "DescribePHIDetectionJob",
                path: "jobId",
                kind: ViolationKind::Pattern(r"^([\p{L}\p{Z}\p{N}_.:/=+\-%@]*)$".to_string()),
                code: INVALID_REQUEST_EXCEPTION,
            },
            ClassRow {
                case: "a job id left out of a stop",
                operation: "StopRxNormInferenceJob",
                path: "jobId",
                kind: ViolationKind::MissingRequiredMember,
                code: INVALID_REQUEST_EXCEPTION,
            },
            ClassRow {
                case: "a page size above its range maximum",
                operation: "ListRxNormInferenceJobs",
                path: "maxResults",
                kind: ViolationKind::MaxValue("500".to_string()),
                code: INVALID_REQUEST_EXCEPTION,
            },
            ClassRow {
                case: "a filter name past its length maximum",
                operation: "ListPHIDetectionJobs",
                path: "filter.jobName",
                kind: ViolationKind::MaxLength(256),
                code: INVALID_REQUEST_EXCEPTION,
            },
            ClassRow {
                case: "a data-access role ARN under its length minimum",
                operation: "StartPHIDetectionJob",
                path: "dataAccessRoleArn",
                kind: ViolationKind::MinLength(20),
                code: INVALID_REQUEST_EXCEPTION,
            },
        ];
        for row in rows {
            let case = row.case;
            // A member the request did not carry holds no value; every other row is a value
            // the caller sent.
            let sent = (!matches!(row.kind, ViolationKind::MissingRequiredMember)).then_some("x");
            let refusal = Refusal::Invalid(vec![violation(row.path, row.kind.clone(), sent)]);
            let stated = ::service_common::restated_refusal::serving(row.operation, async {
                refused(&refusal)
            })
            .await
            .expect("a constraint refusal is stated");
            assert_eq!(
                stated.code, row.code,
                "case {case:?}: expected {:?}, got {:?}",
                row.code, stated.code
            );
        }
    }

    /// RULE: a data-access role ARN the caller PROVIDED outside its modelled shape is the
    /// tagged sentence, whichever of the member's constraints it broke and wherever the
    /// member sits; an absent one is the boundary clause for an absent member.
    #[test]
    fn a_provided_data_access_role_arn_outside_its_shape_is_tagged() {
        // (case, path, kind, submitted value, the message expected)
        let rows: [(&str, &str, ViolationKind, Option<&str>, &str); 4] = [
            (
                "an ARN outside the pattern",
                "dataAccessRoleArn",
                ViolationKind::Pattern(r"^arn:aws(-[^:]+)?:iam::[0-9]{12}:role/.+$".to_string()),
                Some("not-a-valid-arn"),
                DATA_ACCESS_ROLE_ARN_INVALID,
            ),
            (
                "an ARN under the length minimum",
                "dataAccessRoleArn",
                ViolationKind::MinLength(20),
                Some("short"),
                DATA_ACCESS_ROLE_ARN_INVALID,
            ),
            (
                "an ARN past the length maximum",
                "dataAccessRoleArn",
                ViolationKind::MaxLength(2048),
                Some("long"),
                DATA_ACCESS_ROLE_ARN_INVALID,
            ),
            (
                "an absent ARN",
                "dataAccessRoleArn",
                ViolationKind::MissingRequiredMember,
                None,
                "1 validation error detected: Value at 'dataAccessRoleArn' failed to satisfy \
                 constraint: Member must not be null",
            ),
        ];
        for (case, path, kind, value, expected) in rows {
            let refusal = Refusal::Invalid(vec![violation(path, kind, value)]);
            let stated = refused(&refusal).expect("a constraint refusal is stated");
            assert_eq!(
                stated.code, INVALID_REQUEST_EXCEPTION,
                "case {case:?}: expected the modelled client-error code, got {:?}",
                stated.code
            );
            assert_eq!(
                stated.message, expected,
                "case {case:?}: expected {expected:?}, got {:?}",
                stated.message
            );
        }
    }

    /// RULE: the tagged sentence is the whole message — a malformed ARN reported once per
    /// constraint it broke still states one sentence, naming the member once.
    #[test]
    fn a_malformed_role_arn_states_one_sentence_however_many_constraints_it_broke() {
        let refusal = Refusal::Invalid(vec![
            violation("dataAccessRoleArn", ViolationKind::MinLength(20), Some("not-a-valid-arn")),
            violation(
                "dataAccessRoleArn",
                ViolationKind::Pattern(r"^arn:aws(-[^:]+)?:iam::[0-9]{12}:role/.+$".to_string()),
                Some("not-a-valid-arn"),
            ),
        ]);
        let stated = refused(&refusal).expect("a constraint refusal is stated");
        assert_eq!(
            stated.message, DATA_ACCESS_ROLE_ARN_INVALID,
            "expected the tagged sentence once, got {:?}",
            stated.message
        );
        assert_eq!(
            stated.message.matches(DATA_ACCESS_ROLE_ARN_MEMBER).count(),
            1,
            "expected the member named once, got {:?}",
            stated.message
        );
    }

    /// RULE: only a constraint refusal is reworded, and a refusal with nothing to state
    /// keeps the framework's wording.
    #[test]
    fn nothing_but_a_constraint_refusal_is_reworded() {
        assert!(
            refused(&Refusal::Unauthenticated).is_none(),
            "expected an unauthenticated caller to keep the framework's wording"
        );
        assert!(
            refused(&Refusal::Invalid(Vec::new())).is_none(),
            "expected no violations to state nothing"
        );
    }
}
