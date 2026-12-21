Issue-Source: trace-sweep-divergence
Issue-Trace: controlcatalog-catalog-get-control
Issue-Step: task#6
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: controlcatalog-catalog-get-control
Issue-Shape-Id: com.amazonaws.controlcatalog#ControlCatalog
Issue-Key: controlcatalog|GetControl|2xx->4xx|$.Aliases
Issue-Key: controlcatalog|GetControl|2xx->4xx|$.Arn
Issue-Key: controlcatalog|GetControl|2xx->4xx|$.Behavior
Issue-Key: controlcatalog|GetControl|2xx->4xx|$.CreateTime
Issue-Key: controlcatalog|GetControl|2xx->4xx|$.Description
Issue-Key: controlcatalog|GetControl|2xx->4xx|$.GovernedProviders
Issue-Key: controlcatalog|GetControl|2xx->4xx|$.GovernedResources
Issue-Key: controlcatalog|GetControl|2xx->4xx|$.Implementation
Issue-Key: controlcatalog|GetControl|2xx->4xx|$.Name
Issue-Key: controlcatalog|GetControl|2xx->4xx|$.ParameterRequirementSummary
Issue-Key: controlcatalog|GetControl|2xx->4xx|$.Parameters
Issue-Key: controlcatalog|GetControl|2xx->4xx|$.RegionConfiguration
Issue-Key: controlcatalog|GetControl|2xx->4xx|$.Severity
Issue-Key: controlcatalog|GetControl|2xx->4xx|status
Issue-Key: controlcatalog|GetControl|2xx->2xx|$.RegionConfiguration.DeployableRegions[*]
Issue-Related: 20261206T113223Z-controlcatalog-getcontrol-serves-an-incomplete-control-catalog-unknown.md
Issue-Finder-Service: com.amazonaws.controlcatalog#ControlCatalog
Issue-Trace-Services: com.amazonaws.controlcatalog#ControlCatalog

# controlcatalog GetControl serves unpublished control ARNs and one shared region set

> _Note: this report re-files the two causes of
> `20261206T113223Z-controlcatalog-getcontrol-serves-an-incomplete-control-catalog-unknown.md`
> that are still failing after that issue's representative step was fixed, so they are not
> recorded as working. The code base can have drifted since, so trace them back to the
> current code base._

## Operation
GetControl

## Description
TWO causes remain of the fifteen GetControl steps the fixture
`controlcatalog-catalog-get-control` still diverges on. They share one fault: the catalog
this emulator serves holds a published record — the opaque identifier the ARN carries, the
control's published text, and the Regions it reports as deployable — for only part of the
published control set.

Cause 1 of 2: GetControl answers 404 `ResourceNotFoundException` for published control ARNs
(fixture `controlcatalog-catalog-get-control`, representative step `task#6`; 14 steps in
this cluster — `task#6` through `task#15` and `task#17` through `task#20`).
AWS: GetControl is POST `/get-control`, http code 200; its output returns `@required` `Arn`,
`Name`, `Description`, `Behavior` and `RegionConfiguration` plus `Aliases`, `Severity`,
`Implementation`, `ParameterRequirementSummary`, `Parameters`, `CreateTime`,
`GovernedResources` and `GovernedProviders`. `ResourceNotFoundException` (httpError 404) is
modelled only for a control ARN the catalog does not publish. The ARNs these steps request
ARE published — `task#6` requests
`arn:aws:controlcatalog:::control/55i15zi1ernedla1x1ymgz3gb` — and the recorded responses
are 200 with each control's own record.
Emulator: 404 with none of the output members present, i.e. it asserts these published
controls do not exist. The error class is correct for a genuinely absent ARN; it must not
be reached for an ARN the catalog publishes.
Why: a client that lists controls and then fetches each one — the normal ControlCatalog
flow — is told most of the catalog was removed, and code that treats 404 as "this control
was withdrawn" prunes valid controls from its inventory.
Fix: record the published catalog identifier and the published record of each of these
controls (the catalog's own `Name`, `Description`, `Behavior`, `Severity`,
`Implementation`, `Parameters`, `GovernedResources`/`GovernedProviders`, `CreateTime` and
`RegionConfiguration`) in the crate's published-control table, so the handler resolves every
published `ControlArn` and the 404 path is reached only for an identifier the catalog
publishes no control under. These values are published catalog content: they are not
derivable from the model, so they must come from the recorded responses of these steps.
Traces: `controlcatalog-catalog-get-control#task#6` (representative) and `task#7`-`task#15`,
`task#17`-`task#20`.

Cause 2 of 2: GetControl serves the shared partition-wide region list as one control's
`RegionConfiguration.DeployableRegions` (fixture `controlcatalog-catalog-get-control`, step
`task#16`).
AWS: `RegionConfiguration` is `@required` and carries `Scope` plus `DeployableRegions`, "the
Regions in which the control is available for deployment" — the availability of THAT
control, not a partition-wide inventory. For the control at `task#16` the recorded list
begins `ap-east-1`, `ap-east-2`, `ap-northeast-1`, `ap-northeast-2`, `ap-south-1`,
`ap-south-2`, `ap-southeast-1`…, with `ca-west-1` at index 13 and `eu-west-3` at index 18,
deliberately excluding `af-south-1` and `ap-northeast-3`.
Emulator: 200, but the list is the shared partition-wide one, which additionally carries
`af-south-1`, `ap-northeast-3`, `ap-southeast-6` and `eu-central-2`, so every element from
index 0 onward is shifted and compares unequal.
Why: `DeployableRegions` is what a client reads to decide where a control may be enabled.
Advertising Regions the control is not deployable in makes the enable attempt fail later
with no local signal, and the shift means no index in the list can be trusted.
Fix: record that control's own availability on its row of the published-control table, the
way the Cognito, Redshift Serverless and Kinesis rows already carry theirs. This needs the
step's recorded response: the report of the originating issue publishes only five of the
list's indices, and the single set consistent with those five was already served, under
replay, from every published control in the catalog but the five whose steps pass, without
closing the step — so the control the step reads cannot be identified from the indices
alone, and the recorded ARN and list are what a fixer needs here.

## Evidence
Replay of the bound fixture after the originating issue's representative step was fixed:
15 diverged steps across 1 graded fixture.

Cause 1 — `controlcatalog-catalog-get-control#task#6`: status expected 200, got 404
(`ResourceNotFoundException`); `$.Aliases`, `$.Arn`, `$.Behavior`, `$.CreateTime`,
`$.Description`, `$.GovernedProviders`, `$.GovernedResources`, `$.Implementation`, `$.Name`,
`$.ParameterRequirementSummary`, `$.Parameters`, `$.RegionConfiguration` and `$.Severity`
all missing. 14 steps affected.

Cause 2 — `controlcatalog-catalog-get-control#task#16`: expected_status 200, actual_status
200; every `$.RegionConfiguration.DeployableRegions[i]` compares unequal. Published
divergences: `[0]` expected `ap-east-1`, got `af-south-1`; `[1]` expected `ap-east-2`, got
`ap-east-1`; `[5]` expected `ap-south-2`, got `ap-northeast-3`; `[13]` expected `ca-west-1`,
got `ap-southeast-6`; `[18]` expected `eu-west-3`, got `eu-central-2`.

Neither cause turns on a per-run value: the control ARNs, the record members and the Region
names are fixed published catalog data.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the wire corpus (trace set
   `simparity-wire-aws-v1`).
2. Cause 1: replay fixture `controlcatalog-catalog-get-control` step `task#6` — POST
   `/get-control` with
   `{"ControlArn":"arn:aws:controlcatalog:::control/55i15zi1ernedla1x1ymgz3gb"}`. The
   emulator answers 404 where the recording has 200 with the full control record. Steps
   `task#7`-`task#15` and `task#17`-`task#20` reproduce it with the other published ARNs of
   that fixture.
3. Cause 2: replay the same fixture's step `task#16` and compare
   `$.RegionConfiguration.DeployableRegions` element by element with the recorded list.
4. Cross-check: issue GetControl for that control and for a control whose availability the
   catalog publishes partition-wide; the emulator returns the same list for both.
