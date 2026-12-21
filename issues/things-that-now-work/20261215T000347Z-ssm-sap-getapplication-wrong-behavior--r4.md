Issue-Severity: MEDIUM
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.ssmsap#SsmSap
Issue-Commit: 05df7b7f0952ee1617085728994252028403443a

# GetApplication resolves on the first identifier member present and silently ignores the others, while the crate's sibling multi-member resolver (resolve_database, used by GetDatabase) narrows by every member the request carried

_Filed: 2026-12-15T00:03:47Z_
_Operation: GetApplication | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `05df7b7f0952ee1617085728994252028403443a`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`GetApplication` takes three optional identifier members (`ApplicationId`, `ApplicationArn`, `AppRegistryArn`) and resolves them through `RegionState::resolve_application_id`. That resolver returns on the FIRST member that is present and never looks at the other two, so a request carrying more than one identifier is answered against one of them and the rest are silently dropped.

The consequences are two, both observable over the wire:

1. A 200 that contradicts the request. `GetApplication {"ApplicationId": "A", "ApplicationArn": <ARN of a different, registered application B>}` returns application A — including `Application.Arn` = A's ARN, which is not the ARN the request named. The caller gets a success for a reference pair no single application answers.
2. A 400 that contradicts the request. `GetApplication {"ApplicationId": "gone", "ApplicationArn": <ARN of live application B>}` is refused with `ValidationException` quoting `gone`, even though the `ApplicationArn` the same request carried names an application this Region holds and `GetApplication` resolves by that member on its own (pinned by tests/all/app_registry_arn.rs:290-299). Which of the two wins is decided only by the hard-coded order of the `if let` chain, not by anything the crate states.

This is the one multi-identifier lookup in the crate that behaves this way. The crate's OTHER resolver for a reference spread across several optional members — `RegionState::resolve_database`, which `GetDatabase` calls with exactly the same kind of input (four optional members, any subset) — documents and implements the opposite rule: every member the request carried NARROWS the match, and a reference whose members contradict each other resolves to nothing and is refused. `GetApplication` and `GetDatabase` therefore answer the same shape of malformed reference in two different ways, and `resolve_application_id`'s own doc comment states no precedence rule to justify the divergence: it says only that it resolves "by its id, its ARN, or its AppRegistry ARN — the three members `GetApplication` accepts".

The fix is to make `resolve_application_id` conjoin the members present (an `ApplicationId` named must be the application's id, an `ApplicationArn` named must be its ARN, an `AppRegistryArn` named must be its AppRegistry ARN), the way `resolve_database` already does — which leaves every single-member lookup, and every existing test, answering exactly as it does today.

## Evidence

The resolver that IGNORES the other members — `services/service-com-amazonaws-ssmsap-ssmsap/src/state.rs:2394-2421`:
```rust
    pub fn resolve_application_id(
        &self,
        application_id: Option<&str>,
        application_arn: Option<&str>,
        app_registry_arn: Option<&str>,
    ) -> Option<String> {
        if let Some(id) = application_id {
            return self.applications.get(id).map(|app| app.id.clone());
        }
        if let Some(arn) = application_arn {
            return self
                .applications
                .values()
                .find(|app| app.arn == arn)
                .map(|app| app.id.clone());
        }
        if let Some(arn) = app_registry_arn {
            ...
        }
        None
    }
```
The `return` on line 2401 fires whenever `application_id` is `Some`, whatever `application_arn` and `app_registry_arn` hold. Its doc (state.rs:2387-2393) states no precedence rule: "Resolve the application a request names by its id, its ARN, or its AppRegistry ARN — the three members `GetApplication` accepts — to an `ApplicationId` stored IN THIS REGION."

The SIBLING resolver in the same file, for the same kind of reference, stating the opposite rule — `services/service-com-amazonaws-ssmsap-ssmsap/src/state.rs:2643-2645`:
```
    /// Every id of the reference NARROWS what the lookup matches: an application named
    /// must hold the database, a component named must be the one the database belongs to,
    /// a `DatabaseId` named must be its id, and an ARN named must be its ARN.
```
and its implementation of that rule, `services/service-com-amazonaws-ssmsap-ssmsap/src/state.rs:2684-2695`:
```rust
        applications.into_iter().find_map(|application| {
            application
                .databases(region)
                .into_iter()
                .find(|database| {
                    database_arn.is_none_or(|arn| database.arn == arn)
                        && database_id.is_none_or(|id| same_database_id(&database.database_id, id))
                        && component_id
                            .is_none_or(|id| database.component_id.as_deref() == Some(id))
                })
                .map(|database| (application, database))
        })
```
Every present member is conjoined with `&&`; an absent one narrows nothing. `GetDatabase` reaches this (`src/ops/get_database.rs:189-205`), so a `GetDatabase` whose `DatabaseArn` and `DatabaseId` name different databases is refused, while the analogous `GetApplication` is answered.

The handler that consumes the first resolver — `services/service-com-amazonaws-ssmsap-ssmsap/src/ops/get_application.rs:169-187`:
```rust
        let resolved = region_state.resolve_application_id(
            input.application_id.as_deref(),
            input.application_arn.as_deref(),
            input.app_registry_arn.as_deref(),
        );
        let Some(id) = resolved else {
            // No application of this Region answers the reference. ...
            let reference = input
                .application_id
                .or(input.application_arn)
                .or(input.app_registry_arn)
                .unwrap_or_default();
            return Err(GetApplicationErrorModeled::ValidationException(
                crate::state::no_registered_application(&reference),
            )
            .into());
        };
```
The refusal quotes only the first-present member too, so a refused request never tells the caller that one of the identifiers it sent did name a live application.

That the three members each resolve on their own (so dropping two of them is a real loss, not a no-op) is pinned by `services/service-com-amazonaws-ssmsap-ssmsap/tests/all/app_registry_arn.rs:261-299`, which asserts `by_registry.body == by_id.body` and `by_registry.body == by_application_arn.body` for one application looked up by each member ALONE.

Test coverage of the defect: none. `tests/all/application_reference_refusals.rs:6-19` enumerates the two rules it pins — "A request naming an application this account and Region holds no registration for is refused…" and "`GetApplication`'s missing-identifier refusal fires exactly when the request carries NONE of the identifier members" — and no suite in `tests/all/` sends `GetApplication` with two identifier members at once, so no assertion pins the current precedence and the narrowing fix changes no existing test.

## Steps to Reproduce

1. POST /register-application signed for us-east-1 with {"ApplicationId":"APP-A","ApplicationType":"HANA","Instances":["i-0123456789abcdef0"],"Sid":"HDA","SapInstanceNumber":"00","Credentials":[{"DatabaseName":"HDB","CredentialType":"ADMIN","SecretId":"sap/a/admin"}]}
2. POST /register-application in the same Region with {"ApplicationId":"APP-B","ApplicationType":"HANA","Instances":["i-0123456789abcdef0"],"Sid":"HDB","SapInstanceNumber":"01","Credentials":[{"DatabaseName":"HDB","CredentialType":"ADMIN","SecretId":"sap/b/admin"}]} and let both registrations settle
3. POST /get-application {"ApplicationId":"APP-A","ApplicationArn":"arn:aws:ssm-sap:us-east-1:<account>:application/APP-B"} — observe 200 with Application.Id = "APP-A" and Application.Arn = the APP-A ARN, so the response contradicts the ApplicationArn the request carried (src/state.rs:2400-2402 returned before that member was read)
4. POST /deregister-application {"ApplicationId":"APP-A"}, then POST /get-application {"ApplicationId":"APP-A","ApplicationArn":"arn:aws:ssm-sap:us-east-1:<account>:application/APP-B"} — observe a 400 ValidationException quoting APP-A, although the ApplicationArn the same request carried names the still-registered APP-B, which /get-application resolves on its own (tests/all/app_registry_arn.rs:290-299)
5. Compare with the sibling resolver: POST /get-database {"ApplicationId":"APP-A","ComponentId":"HDA-HANA","DatabaseId":"HDB","DatabaseArn":"arn:aws:ssm-sap:us-east-1:<account>:database/APP-B/HDB"} — every member narrows (src/state.rs:2684-2695), so the contradictory reference resolves to nothing and is refused instead of being answered with whichever member came first
