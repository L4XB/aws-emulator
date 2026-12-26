Issue-Severity: LOW
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.computeoptimizer#ComputeOptimizerService
Issue-Commit: e3fe15070758805e0d0908afc96e121079061e57

# ecs_filters' doc says an unmodelled filter name is refused with a ValidationException — the one error class this service's own refusal override guarantees a client never sees

_Filed: 2026-12-26T10:47:57Z_
_Operation: GetECSServiceRecommendations | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `e3fe15070758805e0d0908afc96e121079061e57`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

The doc on `ecs_filters` tells a maintainer that an `ECSServiceRecommendationFilterName` outside the modelled enum is refused by the framework "with a `ValidationException`". This service explicitly replaces that class: `EmulatedService::override_refusal` converts EVERY `Refusal::Invalid` into `InvalidParameterValueException`, and its own constant doc states the reason — the model declares no `ValidationException` at all, so answering the framework's generic code "hands a client an error code its own model cannot name and no typed handler can catch". The crate's constraint-class suite pins exactly that for the sibling condition (an out-of-enum filter NAME on `GetIdleRecommendations` is answered 400 `InvalidParameterValueException` / "Invalid Name.").

So the only place in this crate that names `ValidationException` as something a client of this API is answered is this comment, and it is contradicted by the crate's own refusal override, that override's doc, and the suite that asserts the replacement. A maintainer reading it would believe out-of-enum filter names leave this service as an unmodelled error code, and would reason about error precedence in this handler on a premise the crate disproves.

## Evidence

The claim — services/service-com-amazonaws-computeoptimizer-computeoptimizerservice/src/ops/get_ecs_service_recommendations.rs:557-562:
```
/// The vocabulary is the service's own ([`crate::state::ecs_filter_rejection`]), shared with
/// the EXPORT of the same recommendations, so this reader and that export admit exactly the
/// same filter set. (A name outside the modelled enum is unreachable from the wire: the
/// framework's constraint walk refuses it with a `ValidationException` before this handler
/// runs. The VALUES, by contrast, are a plain `FilterValues` string list that nothing before
/// this point constrains.)
```

The crate's override that makes that impossible — src/service.rs:190-196:
```
        match refusal {
            Refusal::Invalid(violations) => Some(Refused {
                code: INVALID_PARAMETER_VALUE_EXCEPTION.to_string(),
                message: invalid_parameter_message(violations)?,
            }),
            _ => None,
        }
```
with its stated reason — src/service.rs:176-187:
```
        // Every input-constraint violation this API refuses is an
        // `InvalidParameterValueException` (HTTP 400 ...):
        // that shape is the one bad-input error its operations model, and the
        // model declares no `ValidationException` at all, so answering the
        // framework's generic code hands a client an error code its own model
        // cannot name and no typed handler can catch.
```

And the suite that pins the replacement for the SAME class of value (an out-of-enum filter name) — tests/all/modelled_constraint_refusal_class.rs:7-12 and :107-112, :173-178:
```
//! The rule: a request this service refuses for a value its model rejects — a number outside
//! a `@range`, a value outside an enum's value set, a required member left out — is answered
//! with the one bad-input error class the service models, `InvalidParameterValueException`
//! (HTTP 400). The model declares no `ValidationException`, so the generic class the request
//! boundary would otherwise name is an error code no client of this API can catch
```
```
            "a filter name outside IdleRecommendationFilterName",
            "GetIdleRecommendations",
            json!({"filters": [{"name": "tag:Owner", "values": ["TeamA"]}]}),
            "Invalid Name.",
```

`ValidationException` appears nowhere else in this crate as a client-visible class: grep over the crate finds it only in tests/all/modelled_constraint_refusal_class.rs:10,67 (saying it is never answered), src/service.rs:53,180 (saying it is replaced), src/scaffolded.rs (the scaffold's 501/validation channel) — and this one comment.

## Steps to Reproduce

1. Read services/service-com-amazonaws-computeoptimizer-computeoptimizerservice/src/ops/get_ecs_service_recommendations.rs:557-562: the doc states the boundary refuses an unmodelled `ECSServiceRecommendationFilterName` with a `ValidationException`.
2. Read src/service.rs:171-197: `override_refusal` rewrites every `Refusal::Invalid` to code `InvalidParameterValueException`, because the model declares no `ValidationException`.
3. Call GetECSServiceRecommendations with {"filters": [{"name": "tag:Owner", "values": ["TeamA"]}]} and observe 400 with error code InvalidParameterValueException and message "Invalid Name.", not ValidationException.
4. Compare tests/all/modelled_constraint_refusal_class.rs:107-112 + :173-178, which assert exactly that outcome for the identical condition on a sibling reader.
