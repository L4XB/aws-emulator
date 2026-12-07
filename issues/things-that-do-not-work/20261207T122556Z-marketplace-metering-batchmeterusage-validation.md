Issue-Severity: MEDIUM
Issue-Gap-Class: validation
Issue-Commit: 5b5d423dd740641ed58a3626dcab2db2d5db980b

# A batch that names a PUBLISHED ProductCode beside records carrying LicenseArns is refused InvalidProductCodeException and meters nothing

_Filed: 2026-12-07T12:25:56Z_
_Operation: BatchMeterUsage | Class: validation_

> _Note: this issue was identified against the code base at commit `5b5d423dd740641ed58a3626dcab2db2d5db980b`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

When a BatchMeterUsage request carries a non-empty `ProductCode` AND any record carries a `LicenseArn`, the handler refuses the whole request with `InvalidProductCodeException` and the fixed sentence "ProductCode is not supported for this product. Provide LicenseArn and retry" — before any catalog or license lookup, and even when the `ProductCode` names a product the store has published. No record is written.

Two things are wrong with that:

1. The model documents the outcome of sending both identifiers, and it is not a refusal: `BatchMeterUsageRequest$ProductCode` — "Sending metering records with both ProductCode and LicenseArn for the same customer within the same hour will result in duplicate billing. If you are migrating from product-based metering to license-based metering, stop sending ProductCode before you start sending LicenseArn." Billing twice is only possible if the records are PROCESSED; the handler instead bills nothing. (The crate already has the machinery for the documented outcome: the license is part of the de-duplication key precisely so "usage reported under two agreements is two records rather than one repeated record", src/state.rs:171-178.)
2. The error class it answers contradicts its own documented trigger: `InvalidProductCodeException` is "The product code passed does not match the product code used for publishing the product", yet the handler answers it for a code that DOES match a published product (the test below pins exactly that case).

The migration path the member's doc describes — a seller that is still sending `ProductCode` while it starts sending `LicenseArn` — therefore cannot meter at all against this emulator: every such call is refused whole.

## Evidence

Smithy, the sentence that states the behaviour — `smithy_query(query="doc", shape="BatchMeterUsageRequest", member="ProductCode")`:
"Sending metering records with both <code>ProductCode</code> and <code>LicenseArn</code> for the same customer within the same hour will result in duplicate billing. If you are migrating from product-based metering to license-based metering, stop sending <code>ProductCode</code> before you start sending <code>LicenseArn</code>."

Smithy, the trigger of the class the handler answers — `smithy_query(query="shape", shape="InvalidProductCodeException")` / the operation's error list:
"InvalidProductCodeException (HTTP 400) — The product code passed does not match the product code used for publishing the product."

The handler refuses instead — services/service-com-amazonaws-marketplacemetering-awsmpmeteringservice/src/ops/batch_meter_usage.rs:313-322:
```
            if license_named {
                return Err(BatchMeterUsageErrorModeled::InvalidProductCodeException(
                    InvalidProductCodeException {
                        message: Some(
                            crate::state::UNSUPPORTED_PRODUCT_CODE_MESSAGE.to_string(),
                        ),
                    },
                )
                .into());
            }
```
reached before any lookup (`named_product` is resolved before the records are read, :304-334), with the sentence at src/state.rs:133-134:
```
pub const UNSUPPORTED_PRODUCT_CODE_MESSAGE: &str =
    "ProductCode is not supported for this product. Provide LicenseArn and retry";
```

The crate already models the documented outcome (two records, one per agreement) — src/state.rs:171-178:
```
/// The de-duplication key: product, the license the usage was metered under (empty for
/// a record that named none), customer, dimension and the hour ...
/// The license is part of the key because Concurrent Agreements let one buyer hold
/// several licenses for one product ..., so usage reported under two
/// agreements is two records rather than one repeated record.
```

Test coverage: tests/all/metering_loop.rs:2328-2336 pins the refusal for a PUBLISHED code, with the stated reason at :2301-2302 ("A request that names BOTH identifiers is refused for the member the license integration does not support"):
```
        (
            "a PUBLISHED product code beside the licenses the records carry",
            json!({"ProductCode": PRODUCT, "UsageRecords": [
                licensed_record(LICENSE_BY_ACCOUNT, CUSTOMER_BY_ACCOUNT, now - 3600),
            ]}),
            "InvalidProductCodeException",
            "ProductCode is not supported for this product. Provide LicenseArn and retry"
```
That reason is what the quoted model sentence contradicts: the model states sending both is billed (twice), not refused, and the class it is refused under is documented for a code that does NOT match a published product.

## Steps to Reproduce

1. Seed the engine state as `tests/all/metering_loop.rs::seeded` does, so `PRODUCT` is published and `LICENSE_BY_ACCOUNT` is a granted, active license for `CUSTOMER_BY_ACCOUNT` on that same product.
2. POST `/` with `X-Amz-Target: AWSMPMeteringService.BatchMeterUsage` and body `{"ProductCode": "<PRODUCT>", "UsageRecords": [{"Timestamp": <now-3600>, "CustomerAWSAccountId": "315241236658", "LicenseArn": "<LICENSE_BY_ACCOUNT>", "Dimension": "Users", "Quantity": 1}]}`.
3. Observe HTTP 400 `InvalidProductCodeException` with message "ProductCode is not supported for this product. Provide LicenseArn and retry", although the `ProductCode` sent is the published one the license also grants.
4. Observe `state.metering_records` is still empty: the migration case the member's doc describes ("stop sending ProductCode before you start sending LicenseArn") meters nothing instead of being processed.
