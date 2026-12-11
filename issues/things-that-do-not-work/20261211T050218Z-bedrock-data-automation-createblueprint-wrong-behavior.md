Issue-Severity: MEDIUM
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.bedrockdataautomation#AmazonBedrockKeystoneBuildTimeService
Issue-Commit: 9a642547d5b6f070e8c594f6ba5bd0494723923c

# Blueprint and project ARNs are minted with the raw credential-scope region, so a create can mint an ARN the modelled pattern refuses and strand the record

_Filed: 2026-12-11T05:02:18Z_
_Operation: CreateBlueprint | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `9a642547d5b6f070e8c594f6ba5bd0494723923c`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`CreateBlueprint` mints the blueprint's ARN from `crate::state::request_region(ctx)` — the Region field of the caller's SigV4 credential scope — and passes it STRAIGHT into `engine::emulator_arn`, with no reduction to a Region label. The crate's three other ARN minters (`mint_data_automation_library_arn`, `library_ingestion::mint_ingestion_job_arn`, `mint_blueprint_optimization_invocation_arn`) all reduce the same value through `service_common::arn::region_label(...).unwrap_or(DEFAULT_REGION)` and each states WHY: "so the whole value stays inside the pattern and well under 128 characters whatever a caller signs for". `mint_blueprint_arn` (and `mint_project_arn`, called the same way by `CreateDataAutomationProject`) skip that reduction, although their own doc comments quote the very `@pattern` the value has to stay inside.

The credential-scope Region is arbitrary caller text: the shared parser only splits the `Credential=` field on `/` and rejects an EMPTY Region, so `us_east_1`, `us.east.1`, `US-EAST-1 ` or a 200-character string all reach `request_region` verbatim. Minting with such a value produces a `blueprintArn` / `projectArn` that violates the modelled `BlueprintArn` / `DataAutomationProjectArn` `@pattern` (its Region field is `[a-zA-Z0-9-]*`) and, for a long Region, its `@length(max: 128)`.

The consequences are inside this crate, not just on the wire. The create answers 201 with that ARN, and the record is stored under it — but every operation that takes the ARN back (`GetBlueprint`, `UpdateBlueprint`, `DeleteBlueprint`, `CreateBlueprintVersion`, `CopyBlueprintStage`, the three tagging operations, `GetDataAutomationProject`, `UpdateDataAutomationProject`, `DeleteDataAutomationProject`) binds it to a member carrying that same pattern and length, so the framework's constraint walk refuses the request before any handler runs. The stored blueprint can therefore never be read, versioned, copied, tagged or DELETED: it keeps its slot in `BLUEPRINT_QUOTA` and keeps its `blueprint_names` reservation forever, so `CreateBlueprint` under that name answers `ConflictException` for the life of the process. That is exactly the loss of addressable state the other three minters normalise the Region to avoid.

## Evidence

The minter that does NOT reduce the Region, with its own doc quoting the pattern it has to satisfy — `src/state.rs:1095-1111`:
```
/// `smithy_query(shape="Blueprint")` constrains `blueprintArn` to
/// `^arn:aws(|-cn|-us-gov):bedrock:[a-zA-Z0-9-]*:(aws|[0-9]{12}):blueprint/(bedrock-data-automation-public-[a-zA-Z0-9-_]{1,30}|[a-zA-Z0-9-]{12,36})$`,
...
pub fn mint_blueprint_arn(
    region: &str,
    created_at: ::aws_smithy_types::DateTime,
    sequence: u64,
) -> String {
    let id = format!("{:08x}-{:016x}", created_at.subsec_nanos(), sequence);
    ::engine::emulator_arn(ARN_SERVICE, region, &format!("blueprint/{id}"))
}
```
The sibling minter in the SAME module that does, and says why — `src/state.rs:1138-1154`:
```
/// ... and
/// `region` is reduced to a region label through the shared
/// `service_common::arn::region_label` grammar — non-empty, at most 20 characters,
/// only `[a-z0-9-]` — so the whole value stays inside the pattern and well under 128
/// characters whatever a caller signs for.
pub fn mint_data_automation_library_arn(...) -> String {
    ...
    ::engine::emulator_arn(
        ARN_SERVICE,
        ::service_common::arn::region_label(region).unwrap_or(DEFAULT_REGION),
        &format!("data-automation-library/{id}"),
    )
}
```
(the same reduction at `src/state.rs:1176-1180` for the optimization invocation ARN and at `src/state/library_ingestion.rs:145-149` for the ingestion job ARN).

The value fed in is the caller's, unreduced — `src/state.rs:1087-1093`:
```
pub fn request_region(ctx: &smithy_server_runtime::OperationContext<'_>) -> String {
    emulator_server::sigv4_credential_scope(&ctx.parts().headers)
        .map_or_else(|| DEFAULT_REGION.to_string(), |scope| scope.region)
}
```
and the only check on that field is non-emptiness — `vendor/server/src/lib.rs:1975-1987`:
```
    let (Some(access_key_id), Some(date), Some(region), Some(service), Some("aws4_request"), None) = (
...
    if access_key_id.is_empty() || date.is_empty() || region.is_empty() || service.is_empty() {
        return None;
    }
```
while `engine::emulator_arn` interpolates it as-is — `vendor/server/src/lib.rs:170-172`:
```
pub fn emulator_arn(service: &str, region: &str, resource: &str) -> String {
    format!("arn:aws:{service}:{region}:{EMULATOR_ACCOUNT_ID}:{resource}")
}
```
The two callers: `src/ops/create_blueprint.rs:209-213` (`mint_blueprint_arn(&crate::state::request_region(ctx), created_at, sequence)`) and `src/ops/create_data_automation_project.rs:235-239` (`mint_project_arn(&crate::state::request_region(ctx), ...)`).

Test coverage: `tests/all/blueprint_lifecycle.rs:232-259` (`minted_arns_carry_the_requests_region`) signs only `us-east-1`, `eu-west-3`, `ap-southeast-4` and states the pattern as the reason the Region must appear verbatim — "the ARN's region field is `[a-zA-Z0-9-]*` in the modeled pattern, so each must appear verbatim" — so no test pins a Region OUTSIDE that grammar; `tests/all/data_automation_project_lifecycle.rs:498` is the same table for projects with well-formed Regions only. Every other suite signs the constant `us-east-1`/`us-west-2`.

## Steps to Reproduce

1. Boot the emulator with this service mounted and request authentication off (as `tests/all/blueprint_lifecycle.rs` does).
2. Send `PUT /blueprints/` with body `{"blueprintName":"stranded","type":"DOCUMENT","schema":"{}"}` and the header `authorization: AWS4-HMAC-SHA256 Credential=AKIDTESTKEY/20240101/us_east_1/bedrock/aws4_request, SignedHeaders=host, Signature=0` — note the underscore Region, which the credential-scope parser accepts.
3. Observe 201 with `blueprint.blueprintArn = arn:aws:bedrock:us_east_1:000000000000:blueprint/<id>`, a value the modelled `BlueprintArn` `@pattern` (`:[a-zA-Z0-9-]*:`) does not admit.
4. `POST /blueprints/{that ARN}/` (URI-encoded) — the framework's constraint walk refuses the `@httpLabel` with 400 `ValidationException`, so the created blueprint can never be read; the same holds for `PUT` (update), `DELETE`, `POST /blueprints/{arn}/versions/` and `POST /tagResource` with that ARN.
5. `PUT /blueprints/` again with `{"blueprintName":"stranded",...}` — 409 `ConflictException` 'Blueprint name already exists.', because the unreachable record still holds its name reservation and its quota slot.
6. Repeat step 2 with a 200-character Region to get an ARN past the modelled `@length(max: 128)`, and with `PUT /data-automation-projects/` to see the same for `projectArn`.
7. Contrast `PUT /data-automation-libraries/` signed for `us_east_1`: `mint_data_automation_library_arn` reduces the Region, so the minted `libraryArn` stays inside its pattern and the library remains addressable.
