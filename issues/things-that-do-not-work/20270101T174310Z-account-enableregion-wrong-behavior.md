Issue-Severity: LOW
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.account#Account
Issue-Commit: 1ca156c3b15892f83745ecc78dbbd2c0825372a6

# service.rs's census of this model's constrained members is wrong twice: the @length list omits RegionName, RequesterComment and MpaApprovalTeamArn, and "every constrained member is @sensitive" is false

_Filed: 2027-01-01T17:43:09Z_
_Operation: EnableRegion | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `1ca156c3b15892f83745ecc78dbbd2c0825372a6`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

The refusal-wording seam that every operation of this service is wrapped in states two facts about the model it validates against, and the model contradicts both.

1. `length_clause` enumerates "every `@length`-constrained INPUT member this service models" as `AccountName`, `Name`, `Title`, `EmailAddress`, `PhoneNumber`, `PrimaryEmailAddress`, `NextToken` and the `ContactInformation` members. It omits `RegionName` (`@length(min: 1, max: 50)`, the member `EnableRegion`, `DisableRegion` and `GetRegionOptStatus` take), `RequesterComment` (`@length(max: 200)`) and `MpaApprovalTeamArn` (`@length(min: 20, max: 2048)`). The omission of `RegionName` is the sharpest: this crate's own `target_authorization` table is keyed on that member's `MinLength`/`MaxLength` violations, so it is a `@length`-constrained input member the crate demonstrably handles elsewhere.

2. `quoting_the_submitted_value` asserts "Every constrained member of this service's model is `@sensitive`" as the justification for restoring the whole submitted value past the framework's echo ceiling. At least six constrained input members carry no `@sensitive` at all: `AccountId` (`@pattern`), `RegionName` (`@length`), `MpaApprovalTeamArn` (`@length` + `@pattern`), `AlternateContactType` (enum), `NextToken` (`@length`) and `MaxResults` (`@range`). The code immediately under that sentence branches on `if !violation.sensitive`, i.e. it treats as a live case exactly what the sentence says cannot occur — and the crate's own tests drive that case (an `AccountId` pattern refusal).

## Evidence

services/service-com-amazonaws-account-account/src/service.rs:186-194:
```
/// The clause says `string` because every `@length`-constrained INPUT member
/// this service models targets a string shape (`AccountName`, `Name`, `Title`,
/// `EmailAddress`, `PhoneNumber`, `PrimaryEmailAddress`, `NextToken` and the
/// `ContactInformation` members, per
/// `smithy_query(query="operation", operation="…")` over this service's
/// operations; its one input list, `RegionOptStatusContains`, carries no
/// `@length`).
```
services/service-com-amazonaws-account-account/src/service.rs:464-466:
```
/// member, the string a bound found too short or too long. Every constrained
/// member of this service's model is `@sensitive`, so a finding restored only as
/// far as the framework's own echo ceiling would state a prefix plus the marker
```

Model (`smithy_query(query="shape", shape="AccountId,RegionName,Otp,MpaApprovalTeamArn,PrimaryEmailAddress,AlternateContactType,RequesterComment")`):
- `"AccountId": {"type": "string", "pattern": "^\\d{12}$"}` — constrained, no `sensitive`
- `"RegionName": {"type": "string", "length": {"min": 1, "max": 50}}` — `@length`-constrained, no `sensitive`, and absent from the list above
- `"MpaApprovalTeamArn": {"type": "string", "length": {"min": 20, "max": 2048}, "pattern": "..."}` — no `sensitive`, absent from the list above
- `"AlternateContactType": {"type": "string", "values": ["BILLING", "OPERATIONS", "SECURITY"]}` — no `sensitive`
- `"RequesterComment": {"type": "string", "length": {"max": 200}, "sensitive": true}` — `@length`-constrained, absent from the list above
and `smithy_query(query="operation", operation="ListRegions")`: `"MaxResults": {"target": "Integer", "range": {"min": 1, "max": 50}}`, `"NextToken": {"target": "String", "length": {"max": 1000}}` — neither sensitive.

The code under the sentence treats non-sensitive violations as real — service.rs:485-489:
```
    if !violation.sensitive {
        return service_common::validation_message::quoting_the_whole_submitted_value(
            violation, echo,
        );
    }
```
and the crate keys its authorization refusal on `RegionName`'s length violations — src/service/target_authorization.rs:81-88 (`member: "RegionName"`, `ViolationKind::MinLength(_) | ViolationKind::MaxLength(_)`).

Test coverage: `tests/all/pattern_validation_messages.rs` and `tests/all/refused_member_payload_wording.rs` drive refusals of `AccountId` (pattern) and `RegionName` (length) over HTTP; no test asserts either census sentence.

## Steps to Reproduce

1. Run smithy_query(query="shape", shape="RegionName,MpaApprovalTeamArn,RequesterComment") and note all three carry @length
2. Read services/service-com-amazonaws-account-account/src/service.rs lines 186-194 and observe none of the three appears in the enumeration of "every @length-constrained INPUT member this service models"
3. Run smithy_query(query="shape", shape="AccountId,RegionName,MpaApprovalTeamArn,AlternateContactType") and note none of them carries `sensitive`
4. Read service.rs lines 464-466 and observe the claim "Every constrained member of this service's model is @sensitive", then lines 485-489 where the code branches on `!violation.sensitive`
