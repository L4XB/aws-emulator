Issue-Severity: LOW
Issue-Gap-Class: maintainability
Issue-Finder-Service: com.amazonaws.marketplacemetering#AWSMPMeteringService
Issue-Commit: d4b4344b96dbe7ade3a970757fc03624d0103937

# The "dimension the product was published with, or InvalidUsageDimensionException" rule is spelled twice, once per metering handler

_Filed: 2026-12-17T05:58:01Z_
_Operation: MeterUsage | Class: maintainability_

> _Note: this issue was identified against the code base at commit `d4b4344b96dbe7ade3a970757fc03624d0103937`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

Every other decision the two metering handlers share is single-homed in `src/state/` *precisely* so that one handler cannot change it alone: the catalog lookup (`published_product`, "the one place the `InvalidProductCodeException` of this service is decided and worded") and the entitlement decision (`Product::entitlement_refusal`, "the one place the `CustomerNotEntitledException` of this service is decided and worded", single-homed by a previously fixed maintainability issue).

The third decision of exactly that kind — "is the reported dimension one the product was published with, and if not, the sentence `InvalidUsageDimensionException` carries" — is still spelled twice: once in `MeterUsage::handle` and once in `BatchMeterUsage::handle`. Both copies are the same membership test against `Product::dimensions` plus the same interpolated sentence, so the two can drift (a change to the predicate or the wording in one handler leaves the other answering differently for the same stored product), which is the exact failure mode the two neighbouring modules exist to prevent.

The fix is a single accessor beside `published_product` / `entitlement_refusal` (e.g. `Product::dimension_refusal(&dimension, &product_code) -> Option<InvalidUsageDimensionException>`) that both handlers call. It changes no response: the predicate and the sentence are already character-identical, and `BatchMeterUsage` only needs the `dimensions` set it already clones out of the product.

## Evidence

Copy 1 — services/service-com-amazonaws-marketplacemetering-awsmpmeteringservice/src/ops/meter_usage.rs:362-372:
```
        if !product.dimensions.contains(&input.usage_dimension) {
            return Err(MeterUsageErrorModeled::InvalidUsageDimensionException(
                InvalidUsageDimensionException {
                    message: Some(format!(
                        "The usage dimension {} does not match one of the UsageDimensions associated with product {}",
                        input.usage_dimension, input.product_code
                    )),
                },
            )
            .into());
        }
```

Copy 2 — services/service-com-amazonaws-marketplacemetering-awsmpmeteringservice/src/ops/batch_meter_usage.rs:443-453:
```
            if !dimensions.contains(&record.dimension) {
                return Err(BatchMeterUsageErrorModeled::InvalidUsageDimensionException(
                    InvalidUsageDimensionException {
                        message: Some(format!(
                            "The usage dimension {} does not match one of the UsageDimensions associated with product {product_code}",
                            record.dimension
                        )),
                    },
                )
                .into());
            }
```

The crate states the rule it is breaking here for its two sibling decisions — src/state/entitlement.rs:6-11:
```
//! One decision, reached from the same product lookup by both operations that refuse with
//! `CustomerNotEntitledException` — `MeterUsage` and `RegisterUsage` — so it lives here
//! rather than in each of them: what counts as entitled and the sentence the refusal
//! carries are single-homed exactly like the neighbouring
//! [`super::invalid_product_code_message`], and neither can be changed in one handler
//! alone.
```
and src/state/catalog.rs:5-11:
```
//! One decision, reached from the same lookup by every operation that resolves a product
//! code — `MeterUsage`, `RegisterUsage` and `BatchMeterUsage` — so it lives here rather
//! than in each of them: looking the code up in the published catalog and answering
//! `InvalidProductCodeException` for a code the catalog does not hold is single-homed
//! exactly like the neighbouring [`Product::entitlement_refusal`], and neither the lookup
//! nor the sentence it carries can be changed in one handler alone.
```

Existing test coverage (both assert the error CODE only, so folding the two copies onto one accessor leaves every response and every assertion unchanged):
* tests/all/metering_loop.rs:1596-1607 — `for dimension in ["Seats", "users", "Users ", "Bandwidth/GB"] { expect_error(..., "MeterUsage", &base(dimension, now), 400, "InvalidUsageDimensionException") }`
* tests/all/metering_loop.rs:1898-1906 — `("one record on an unpublished dimension", json!({"ProductCode": PRODUCT, "UsageRecords": [ ... "Dimension": "Seats" ... ]}), 400, "InvalidUsageDimensionException")` in `batch_meter_usage_refuses_an_invalid_request_whole`
* src/state/catalog.rs:331-334 and src/state/published_grants.rs:404-409 read `product.dimensions` directly and are unaffected.

## Steps to Reproduce

1. Read src/ops/meter_usage.rs:362-372 and src/ops/batch_meter_usage.rs:443-453: the same `!dimensions.contains(..)` test and the same "The usage dimension {} does not match one of the UsageDimensions associated with product {}" sentence appear once in each handler.
2. Read src/state/catalog.rs:27-62 and src/state/entitlement.rs:19-60: the two neighbouring decisions of the same shape (`published_product`, `Product::entitlement_refusal`) each live in exactly one place, with module docs stating that neither "can be changed in one handler alone".
3. Observe that no accessor on `Product` or `MeteringState` exposes the dimension decision, so changing the predicate or the wording requires editing both handlers and the copies can drift.
4. Confirm the fix is response-neutral: tests/all/metering_loop.rs:1596-1607 and :1898-1906 assert only the 400 status and the `InvalidUsageDimensionException` code, and the two interpolated sentences are already identical.
