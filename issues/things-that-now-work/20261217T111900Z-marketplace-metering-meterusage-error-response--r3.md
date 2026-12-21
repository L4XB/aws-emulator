Issue-Severity: MEDIUM
Issue-Gap-Class: error-response
Issue-Finder-Service: com.amazonaws.marketplacemetering#AWSMPMeteringService
Issue-Commit: ba20eb2497440825b0bffb5153c2a1e12a590478

# MeterUsage answers two of its own request readings AFTER the caller is judged, contradicting the rule stated in the same handler and the order its sibling uses

_Filed: 2026-12-17T11:19:00Z_
_Operation: MeterUsage | Class: error-response_

> _Note: this issue was identified against the code base at commit `ba20eb2497440825b0bffb5153c2a1e12a590478`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`MeterUsage`'s handler states an explicit ordering rule in its own comment: a reading of the request — a judgement taken from the request's own members, needing nothing out of the store — is answered BEFORE the caller is judged. The handler keeps that rule for two readings (the quantity pair, and whether each allocation's tags are a tag set) and then breaks it for two others: the allocation-sum arithmetic (`allocations_problem`) and the reported instant (`usage_instant_problem`) are both answered after the caller-platform gate (line 327) AND after the entitlement judgement (line 359), even though neither reads anything the caller or the catalog supplies beyond the request itself (`allocations_problem` is pure arithmetic over `UsageAllocations` vs the reported quantity; `usage_instant_problem` compares the submitted `Timestamp` against the clock).

The consequence: a `MeterUsage` request whose `UsageAllocations` do not sum to its `UsageQuantity`, or whose `Timestamp` falls outside the six-hour window, is answered `AccessDeniedException` when the caller signed with a long-term key, or `CustomerNotEntitledException` / `InvalidProductCodeException` / `InvalidUsageDimensionException` when it did not — never the `InvalidUsageAllocationsException` / `TimestampOutOfBoundsException` the handler's own rule says that reading of the request is owed first. The caller is pointed at the seller's catalog or at its own credentials for a fault that is entirely inside the request body it sent.

The sibling handler in this same crate does it the other way round and says so: `BatchMeterUsage` answers the quantity pair, the allocation tags, the allocation sum, the reported instant and the named customer in ONE whole-batch reading pass, and only then resolves the product and judges entitlement. So the two metering handlers of this crate disagree about when the allocation-sum and timestamp readings are answered, and the one that disagrees with the rule is the one that states it.

The fix is to move the `allocations_problem` and `usage_instant_problem` blocks up beside the quantity and tag readings they belong with (above the caller-platform gate at line 327), which is where `BatchMeterUsage` already places the same two helpers.

## Evidence

The stated rule, in `MeterUsage`'s own handler — `services/service-com-amazonaws-marketplacemetering-awsmpmeteringservice/src/ops/meter_usage.rs:297-301`:

    // One quantity, in whichever of the two members spelled it. A request that
    // names both members cannot be read as one quantity at all, and the model
    // declares no error of this operation for a member combination that cannot
    // hold together, so it is refused as invalid input — which, like every other
    // reading of the request, is answered before the caller is judged.

and the next reading, kept under the same rule — `.../src/ops/meter_usage.rs:309-311`:

    // Whether the allocations this request carries are tag sets at all is read off the
    // tags themselves, with the rest of the request: an allocation naming one key twice
    // carries an invalid tag, which is its own modelled refusal.

Where the caller is judged — `.../src/ops/meter_usage.rs:323-331`:

    // Then WHO may meter at all. This operation is served only to software signing with
    // the compute platform's own role, so a caller presenting any other credential is
    // refused before the seller's catalog is consulted: the request is fine, the caller
    // cannot meter from where it is.
    if !crate::service::caller_platform::signed_by_a_platform_role(ctx) {
        return Err(MeterUsageError::access_denied(
            crate::service::caller_platform::METER_USAGE_UNSUPPORTED_CALLER_MESSAGE,
        ));
    }

and `.../src/ops/meter_usage.rs:359-361`:

    if let Some(refusal) = product.entitlement_refusal(caller, &input.product_code) {
        return Err(MeterUsageErrorModeled::CustomerNotEntitledException(refusal).into());
    }

The two readings of the request answered AFTER both of those — `.../src/ops/meter_usage.rs:377-381`:

    if let Some(message) = crate::state::usage_instant_problem(
        timestamp_secs,
        now,
        crate::state::METER_USAGE_WINDOW,
    ) {

and `.../src/ops/meter_usage.rs:390`:

    if let Some(message) = crate::state::allocations_problem(&allocations, reported) {

The sibling handler of this crate, stating and keeping the opposite order — `.../src/ops/batch_meter_usage.rs:349-356`:

    // What each record REPORTS, and what it says about the usage it reports: the
    // quantity it carries and how that quantity is split are arithmetic among the
    // record's own members, the instant it falls at is its own too — a batch carrying
    // one outside the window "is not processed" at all — and so is the customer it
    // meters for. A license is read out of the same record, so all of them are
    // answered before the agreement that record names is resolved.
    let now = crate::state::now_epoch_secs();
    for record in &input.usage_records {

with the SAME two helpers called inside that pass — `.../src/ops/batch_meter_usage.rs:379-382` (`crate::state::allocations_problem(record.usage_allocations…, reported)`) and `:392-396` (`crate::state::usage_instant_problem(record.timestamp.secs(), now, crate::state::BATCH_METER_USAGE_WINDOW)`) — and the product only resolved afterwards at `:416-425` / `:432-434`, with entitlement judged last at `:486` (`if license_arn.is_none() && !identity.in_set(&entitled_customers)`).

Test coverage: nothing pins the ordering for a request that is BOTH unbillable and badly formed. `src/state/entitlement.rs:214` `both_metering_operations_refuse_an_unentitled_buyer_alike` drives MeterUsage with a valid quantity and an in-window timestamp (`"UsageQuantity": 7, "Timestamp": now_secs()`, lines 220-225), and `src/state/usage_window.rs:131-232` tests only the `usage_instant_out_of_bounds` helper in isolation, so moving the two blocks up changes no existing assertion.

## Steps to Reproduce

1. Publish a product P with dimension "Users" into the store (as `src/state/catalog.rs:149-175` seeds one), but entitle a buyer OTHER than `::engine::emulator_account_id()`, so the caller is not entitled.
2. POST `AWSMPMeteringService.MeterUsage` signed with a security token, body `{"ProductCode": P, "UsageDimension": "Users", "UsageQuantity": 4, "Timestamp": <now - 7 hours>}` — an instant outside `METER_USAGE_WINDOW`'s six-hour band (`src/state/usage_window.rs:17`).
3. Observe HTTP 400 `CustomerNotEntitledException`: the handler judged the caller at `src/ops/meter_usage.rs:359` and never reached the instant reading at `:377`, although its own comment at `:297-301` says "every other reading of the request … is answered before the caller is judged".
4. Repeat with an in-window `Timestamp` but `"UsageAllocations": [{"AllocatedUsageQuantity": 1, "Tags": [{"Key": "team", "Value": "blue"}]}]` beside `"UsageQuantity": 4` — shares that do not add up. Observe `CustomerNotEntitledException` again instead of `InvalidUsageAllocationsException`, because `allocations_problem` is only called at `:390`.
5. Repeat both requests signed with a long-term access key (no `x-amz-security-token`): both are answered `AccessDeniedException` from the gate at `:327`, still without either reading being answered.
6. Send the equivalent single-record batch to `BatchMeterUsage` for the same unentitled buyer: it answers `TimestampOutOfBoundsException` / `InvalidUsageAllocationsException` from the reading pass at `src/ops/batch_meter_usage.rs:356-409`, before any entitlement decision — the two sibling handlers disagree.
