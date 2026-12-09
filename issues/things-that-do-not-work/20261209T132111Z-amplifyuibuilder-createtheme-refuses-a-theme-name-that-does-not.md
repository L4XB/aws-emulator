Issue-Source: trace-sweep-divergence
Issue-Trace: amplifyuibuilder-theme-listing-membership
Issue-Step: task#2
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: amplifyuibuilder-theme-listing-membership amplifyuibuilder-theme-tag-set-lifecycle
Issue-Shape-Id: com.amazonaws.amplifyuibuilder#AmplifyUIBuilder
Issue-Key: amplifyuibuilder|CreateTheme|2xx->4xx|$.appId
Issue-Key: amplifyuibuilder|CreateTheme|2xx->4xx|$.createdAt
Issue-Key: amplifyuibuilder|CreateTheme|2xx->4xx|$.environmentName
Issue-Key: amplifyuibuilder|CreateTheme|2xx->4xx|$.id
Issue-Key: amplifyuibuilder|CreateTheme|2xx->4xx|$.name
Issue-Key: amplifyuibuilder|CreateTheme|2xx->4xx|$.values
Issue-Key: amplifyuibuilder|CreateTheme|2xx->4xx|status
Issue-Key: amplifyuibuilder|CreateTheme|2xx->4xx|$.tags
Issue-Key: amplifyuibuilder|ListThemes|2xx->2xx|$.entities[*]
Issue-Commit: 705d5fe561c2f06521cffa74ee4daa096a6ecf9b

# CreateTheme refuses a theme name that does not start with an upper-case letter, blocking theme workflows

> _Note: this issue was identified against the code base at commit `705d5fe561c2f06521cffa74ee4daa096a6ecf9b`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateTheme

## Description
This bundle carries FOUR causes with one root cause: the emulator applies an invented entity-name rule that refuses any theme whose name does not begin with an upper-case letter, so CreateTheme answers 400 where the recorded service answers 200, and the two theme listings that read those themes back then report nothing. All four must be closed before this issue is submitted.

Shared root cause. crate::state::entity_name_is_valid (src/state.rs:1902) is `name.starts_with(char::is_uppercase)`, and crate::state::invalid_entity_name turns a failure into the modelled InvalidParameterException (400); src/ops/create_theme.rs:166-168 runs it before anything else. The model does not support that rule: ThemeName (and ComponentName/FormName) is a plain string carrying only @length(min 1, max 255) and NO @pattern (smithy_query query=shape shape=CreateThemeData,ThemeValues), and the recording shows AWS accepting an all-lower-case theme name with a 200. The same helper gates CreateComponent, CreateForm and the three renames, so the same invented refusal is reachable from every write path that sets an entity name.

Cause 1 of 4 - CreateTheme refuses a lower-case theme name.
AWS: model - CreateTheme POST /app/{appId}/environment/{environmentName}/themes, output entity: Theme, errors InvalidParameterException(400)/ResourceConflictException(409)/ServiceQuotaExceededException(402)/InternalServerException(500); ThemeName is @length(1,255) with no @pattern, so a lower-case name is a valid name. Recorded: 200 with the Theme - name as submitted, the request's values tree, id, appId, environmentName and createdAt.
Emulator: answers 400 InvalidParameterException from the first-character rule above and stores nothing, so the whole response body is absent.
Why: every client whose theme names are not PascalCase (the Amplify CLI's generated theme names are lower-case) cannot create a theme at all, and the rest of its workflow - get, update, tag, list, export, delete - has no resource to address.
Fix: the entity-name check in src/state.rs (entity_name_is_valid / invalid_entity_name) and its call site in the CreateTheme handler's validation; the only name constraint this service can enforce is the modelled @length.
Traces: amplifyuibuilder-theme-listing-membership#task#2 (also #task#3).

Cause 2 of 4 - the same refusal on the tagged-theme create path.
AWS: as cause 1; the recorded 200 additionally echoes the create's tags map.
Emulator: 400, no body.
Why: as cause 1; additionally the theme's tag set is never established, so the tagging lifecycle has nothing to read.
Fix: as cause 1.
Traces: amplifyuibuilder-theme-tag-set-lifecycle#task#2.

Cause 3 of 4 - ListThemes reports no entities for the created themes.
AWS: recorded - ListThemes 200 returns one ThemeSummary per live theme in creation order, each carrying id, name, appId and environmentName.
Emulator: entities[0] and entities[1] absent - there is no theme in the store because cause 1 refused both creates.
Why: a client enumerating an app environment's themes sees an empty environment.
Fix: downstream of cause 1 - no separate change expected, but this step must be re-replayed to confirm both summaries appear in creation order.
Traces: amplifyuibuilder-theme-listing-membership#task#4.

Cause 4 of 4 - ListThemes after a delete reports no remaining entity.
AWS: recorded - after one theme is deleted the listing returns the surviving theme's summary.
Emulator: entities[0] absent, same reason as cause 3.
Why: as cause 3; membership after a delete cannot be observed.
Fix: downstream of cause 1; re-replay to confirm the surviving summary is reported.
Traces: amplifyuibuilder-theme-listing-membership#task#7.

## Evidence
Replay of trace set simparity-wire-aws-v1, verdict mismatch:

- CreateTheme, amplifyuibuilder-theme-listing-membership#task#2 (2 steps affected): "status: expected 200, got 400" plus every member of the Theme reported missing - $.name, $.values, $.id, $.appId, $.environmentName, $.createdAt. The refused names in the recording are all-lower-case alphanumeric strings; the recorded service returned 200 for them.
- CreateTheme, amplifyuibuilder-theme-tag-set-lifecycle#task#2: "status: expected 200, got 400" plus $.name, $.values, $.tags, $.id, $.appId, $.environmentName, $.createdAt missing.
- ListThemes, amplifyuibuilder-theme-listing-membership#task#4: "$.entities[0]: missing ... $.entities[1]: missing" (expected the two ThemeSummary objects, got None).
- ListThemes, amplifyuibuilder-theme-listing-membership#task#7: "$.entities[0]: missing".

Code evidence: src/state.rs:1890-1916 - "An entity's name is the identifier Amplify UI Builder generates its React source under, and such an identifier begins with an upper-case letter" ... `pub fn entity_name_is_valid(name: &str) -> bool { name.starts_with(char::is_uppercase) }`; src/ops/create_theme.rs:166-168 calls invalid_entity_name and returns InvalidParameterException. The same file's doc confirms the check also runs on UpdateTheme's rename and the component/form creates and renames. Model evidence: ThemeName has @length only, no @pattern.

## Steps to Reproduce
1. POST /app/{appId}/environment/{environmentName}/themes with themeToCreate {"name":"<a name starting with a lower-case letter>","values":[{"key":"palette","value":{"children":[{"key":"accent","value":{"value":"#114477"}}]}}]} -> emulator 400 InvalidParameterException; recorded 200 with the Theme.
2. Repeat with a tags map (amplifyuibuilder-theme-tag-set-lifecycle) -> same 400.
3. GET /app/{appId}/environment/{environmentName}/themes -> entities empty, because step 1 stored nothing.
4. Delete one theme and GET the listing again -> still empty.
Replay fixtures amplifyuibuilder-theme-listing-membership and amplifyuibuilder-theme-tag-set-lifecycle.
