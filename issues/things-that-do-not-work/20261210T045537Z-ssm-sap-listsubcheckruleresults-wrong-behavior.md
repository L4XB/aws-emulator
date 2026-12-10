Issue-Severity: MEDIUM
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.ssmsap#SsmSap
Issue-Commit: 381b3945d945f5f6f995119c62af03b3cf4c4061

# rule_metadata can emit an EMPTY RuleResultMetadata value, which the model forbids and the function's own doc says it never writes

_Filed: 2026-12-10T04:55:37Z_
_Operation: ListSubCheckRuleResults | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `381b3945d945f5f6f995119c62af03b3cf4c4061`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`rule_metadata` builds the `RuleResult$Metadata` map that `ListSubCheckRuleResults` reports. Its doc states the rule it implements: a metadata value is 1..1000 characters, so "an entry whose value is empty is left out rather than written as an empty string", and an over-long comma-joined value is "cut at an ELEMENT boundary, dropping the entry the bound would have halved".

The cut is implemented as `within_bound.rfind(',')` followed by `within_bound.get(..last)`. When the ONLY comma inside the first 1000 characters sits at index 0, `last == 0` and the slice is the EMPTY string — so the entry is written as `""` instead of being left out, which is exactly the case the doc says cannot happen and which the model's `RuleResultMetadataValue` `@length(min: 1, max: 1000)` forbids.

The input that reaches it is one the model admits. `StoredApplication::databases` keeps a registration-supplied `DatabaseArn` verbatim and derives the database's `DatabaseName` from it with `database_name_from_arn`, which is "the last non-empty segment of the ARN" and carries NO length bound and NO character restriction (unlike `ApplicationCredential$DatabaseName`, which the model bounds at 1..100). So a `DatabaseArn` whose last `:`/`/`-separated segment begins with a comma and is longer than 1000 characters gives the application a single database whose name starts with `,`. The `HanaDatabaseRegistered` rule of `SAP_CHECK_02` then writes `("DatabaseNames", &names.join(","))`: a single name, so the joined value is that name, its only comma is at index 0, and `rule_metadata` cuts it to `""`.

The result is a `RuleResult$Metadata` entry whose value violates the model's own minimum length — the one thing this function documents it will not produce, and the one thing the crate's own suite asserts about every metadata value it exercises. It is also a loss of information with no fallback: the doc's intent ("dropping the entry the bound would have halved") is to keep whole names, and here it drops ALL of them while still writing the key.

## Evidence

The rule the function states, `services/service-com-amazonaws-ssmsap-ssmsap/src/state/configuration_checks.rs:519-527`:
```rust
/// `RuleResultMetadata` from the entries that have a value: the model constrains a
/// metadata value to 1..1000 characters, so an entry whose value is empty is left out
/// rather than written as an empty string, and a longer one is cut to the first
/// [`MAX_RULE_RESULT_METADATA_VALUE_LENGTH`] CHARACTERS ...
///
/// A value that lists several names joined by [`METADATA_LIST_SEPARATOR`] is cut at an
/// ELEMENT boundary, dropping the entry the bound would have halved, so every name a
/// caller reads in it is a whole one.
```

The code that breaks it, `src/state/configuration_checks.rs:528-551` (`last == 0` yields `Some("")`, and the `unwrap_or` fallback never fires because `get(..0)` is `Some`):
```rust
fn rule_metadata(entries: &[(&str, &str)]) -> BTreeMap<String, String> {
    entries
        .iter()
        .filter(|(_, value)| !value.is_empty())
        .map(|(key, value)| {
            let within_bound: String = value
                .chars()
                .take(MAX_RULE_RESULT_METADATA_VALUE_LENGTH)
                .collect();
            let whole_entries = if within_bound.chars().count() < value.chars().count() {
                match within_bound.rfind(METADATA_LIST_SEPARATOR) {
                    Some(last) => within_bound
                        .get(..last)
                        .unwrap_or(within_bound.as_str())
                        .to_string(),
                    None => within_bound,
                }
            } else {
                within_bound
            };
            ((*key).to_string(), whole_entries)
        })
        .collect()
}
```
with `const METADATA_LIST_SEPARATOR: char = ',';` at `src/state/configuration_checks.rs:555`.

The model constraint the empty value breaks (`smithy_query(query="shape", shape="RuleResultMetadataValue")`):
```
"RuleResultMetadataValue": {"type": "string", "length": {"min": 1, "max": 1000}}
```
and `RuleResultMetadata`'s own value member: `"value": {"target": "RuleResultMetadataValue", "length": {"min": 1, "max": 1000}}`.

The caller that supplies the offending value, `src/state/configuration_checks.rs:203-207` (`HanaDatabaseRegistered`):
```rust
                        rule_metadata(&[
                            ("DatabaseCount", &databases.len().to_string()),
                            ("DatabaseNames", &names.join(",")),
                            ("ComponentId", first.component_id.as_deref().unwrap_or("")),
                        ]),
```

Where an unbounded, comma-leading `DatabaseName` comes from — `src/state.rs:1298-1313` keeps the registration's ARN verbatim and names the database by its last segment:
```rust
        let named_by_arn = self
            .database_arn
            .as_deref()
            .filter(|arn| arn_names_a_database(region, arn))
            .and_then(|arn| database_name_from_arn(arn).map(|name| (arn, name)));
```
and `src/state.rs:3499-3510`:
```rust
/// The name the SAP HANA database ARN `database_arn` names its database by: the last
/// non-empty segment of the ARN ...
pub fn database_name_from_arn(database_arn: &str) -> Option<&str> {
    database_arn
        .split([':', '/'])
        .rfind(|segment| !segment.is_empty())
}
```
`RegisterApplicationInput$DatabaseArn` targets `SsmSapArn`, which declares only `pattern ^arn:(.+:){2,4}.+$|^arn:(.+:){1,3}.+\/.+$` and no `@length`, so an ARN with a 1200-character final segment beginning with `,` is a value the boundary walk accepts.

Test coverage: `tests/all/configuration_check_rules.rs:611-616` asserts the very rule this path breaks, for every row it exercises —
```rust
        assert!(
            (1..=MAX_METADATA_VALUE_LENGTH).contains(&value.chars().count()),
            "case {case:?}: metadata value of {key:?} must be within the modelled length, got \
             {} characters",
            value.chars().count()
        );
```
but every row builds its databases from `ApplicationCredential$DatabaseName`s (`widest_credential_list()` at `tests/all/configuration_check_rules.rs:74-87`, names of at most `MAX_DATABASE_NAME_LENGTH = 100` characters), so no row produces a single name longer than one metadata value, and none starts a name with a comma. `tests/all/configuration_check_evaluation_instant.rs:129-133` pins `DatabaseNames` only for the short names `"HDB"` / `"HDB,TNT1"`.

## Steps to Reproduce

1. POST /register-application signed for us-east-1 with {"ApplicationId":"ABAP1","ApplicationType":"SAP_ABAP","Instances":["i-0123456789abcdef0"],"DatabaseArn":"arn:aws:ssm-sap:us-east-1:000000000000:database/ABAP1/,<1200 'a' characters>"} — accepted (SAP_ABAP requires no Sid/credentials, and the ARN satisfies the SsmSapArn pattern)
2. POST /get-application {"ApplicationId":"ABAP1"} until Status is ACTIVATED (one TRANSITION_SPAN), so the registration has completed
3. POST /list-databases {"ApplicationId":"ABAP1"} — one database is reported, derived from the DatabaseArn, whose DatabaseName is ",aaaa…" (1201 characters)
4. POST /start-configuration-checks {"ApplicationId":"ABAP1","ConfigurationCheckIds":["SAP_CHECK_02"]} — note the returned ConfigurationCheckOperation Id
5. POST /get-configuration-check-operation {"OperationId":"<that id>"} until Status is SUCCESS, so the run's rules have been evaluated
6. POST /list-sub-check-results {"OperationId":"<that id>"} — note the SubCheckResultId of the "Database registration" sub-check
7. POST /list-sub-check-rule-results {"SubCheckResultId":"<that id>"} and read the RuleResult for "The SAP HANA databases of the application are known to the service." — expected per src/state/configuration_checks.rs:519-521 and RuleResultMetadataValue @length(min: 1): no DatabaseNames entry at all (or a whole-name value). Actual: Metadata carries "DatabaseNames": "", an empty value the model's minimum length forbids and tests/all/configuration_check_rules.rs:611-616 asserts can never be reported
