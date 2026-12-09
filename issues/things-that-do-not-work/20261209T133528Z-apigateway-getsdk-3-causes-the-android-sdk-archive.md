Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: apigateway.android-sdk-carries-the-requested-group-artifact-version-and-package apigateway.get-sdk-android-parameters-shape-generated-project apigateway.get-sdk-ruby-parameters-name-the-generated-gem apigateway.ruby-sdk-parameters-name-the-generated-gem apigateway.android-sdk-without-invoker-package-rejected
Issue-Shape-Id: com.amazonaws.apigateway#BackplaneControlService
Issue-Key: apigateway.android-sdk-carries-the-requested-group-artifact-version-and-package|run#25|AssertionError|assert len(poms) == 1, f"expected one pom.xml in the android SDK, found {poms!r} among {names[:40]!r}"
Issue-Key: apigateway.get-sdk-android-parameters-shape-generated-project|_pom_coordinates#18|AssertionError|assert len(poms) == 1, f"expected one pom.xml in the SDK zip, found {poms!r}"
Issue-Key: apigateway.get-sdk-ruby-parameters-name-the-generated-gem|run#24|AssertionError|assert names and not stray, f"entries outside {top!r}: {stray[:5]!r} of {len(names)}"
Issue-Key: apigateway.ruby-sdk-parameters-name-the-generated-gem|_assert_gem#11|AssertionError|assert roots == {gem}, f"the SDK's gem directories are {sorted(roots)!r}, expected [{gem!r}]"
Issue-Key: apigateway.android-sdk-without-invoker-package-rejected|run#18|AssertionError|assert got == ("BadRequestException", f"You must supply {required} for Android SDK generation"), (
Issue-Commit: 705d5fe561c2f06521cffa74ee4daa096a6ecf9b

# apigateway GetSdk: 3 causes — the android SDK archive carries no pom.xml, the ruby SDK is not laid out under generated_src/<gem>/, and the missing-parameter refusal is worded differently from AWS

> _Note: this issue was identified against the code base at commit `705d5fe561c2f06521cffa74ee4daa096a6ecf9b`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetSdk

## Description
THREE net-new causes in the GetSdk generator. All three must be closed before this issue is submitted; each names its own failing checks.

Cause 1 of 3: the android SDK archive contains no pom.xml, so the requested groupId/artifactId/artifactVersion are nowhere in the generated project.
AWS: Smithy GetSdk — GET /restapis/{restApiId}/stages/{stageName}/sdks/{sdkType}, parameters @httpQueryParams, output body @httpPayload blob with Content-Type/Content-Disposition. Recorded behaviour: sdkType 'android' with parameters groupId, invokerPackage, artifactId, artifactVersion returns a zip holding a Maven project — exactly one pom.xml whose <groupId>, <artifactId> and <version> elements carry the values from the request, plus .java sources under the invokerPackage directory.
Emulator: the zip holds only build.gradle, settings.gradle, README.md and one .java source — no pom.xml anywhere, so the three Maven coordinates taken from the request are unverifiable and unused.
Why: the generated SDK is consumed by a build. A project with no pom.xml cannot be built by the Maven command AWS's documentation prescribes, and the coordinates a caller passes (the one thing GetSdk's parameters control) are silently dropped.
Fix: the GetSdk android generator — emit a Maven project with a single pom.xml interpolating groupId/artifactId/artifactVersion from the request parameters.
Traces: apigateway.android-sdk-carries-the-requested-group-artifact-version-and-package, apigateway.get-sdk-android-parameters-shape-generated-project.

Cause 2 of 3: the ruby SDK archive is not laid out under generated_src/<gem-name>/, so the gem the parameters name does not exist in the archive.
AWS: recorded behaviour only — sdkType 'ruby' with parameters service.name / sdk.name (the gem name) returns a zip whose entries all sit under 'generated_src/<gem-name>/' (the gemspec, README and lib/<gem-name>.rb inside it), i.e. the gem directory is named from the request.
Emulator: the archive's entries are at the top level ('<name>.gemspec', 'README.md', 'lib/<name>.rb'), with no generated_src/<gem>/ directory at all — the check reads the SDK's gem directories as [].
Why: the layout is the contract: tooling that unpacks the SDK and runs `gem build generated_src/<gem>/<gem>.gemspec` finds nothing, and a caller cannot tell which gem the parameters produced.
Fix: the GetSdk ruby generator's archive layout — place every generated entry under generated_src/<gem-name>/ using the gem name from the request parameters.
Traces: apigateway.get-sdk-ruby-parameters-name-the-generated-gem, apigateway.ruby-sdk-parameters-name-the-generated-gem.

Cause 3 of 3: GetSdk for android with a missing required parameter is refused with a different message than AWS's.
AWS: GetSdk refuses an android request that omits any of the four required SDK properties with 400 BadRequestException whose message is the fixed sentence "You must supply groupId, artifactId, artifactVersion and invokerPackage for Android SDK generation" — the whole string is fixed text; it lists all four properties regardless of which one was omitted.
Emulator: answers BadRequestException with 'Required SDK properties are missing: [invokerPackage]' — a different sentence, naming only the omitted property.
Why: the message is the only guidance a caller gets, and tests/tooling that match AWS's wording (or that expect the full required-list) break. An error message that differs from AWS's wording is itself the defect.
Fix: the GetSdk request-validation path for sdkType 'android' — emit AWS's fixed sentence for any missing required SDK property.
Traces: apigateway.android-sdk-without-invoker-package-rejected.

## Evidence
Behavioral suite, all under '### apigateway', none marked 'ALREADY FILED' or 'OWNED by'.

Cause 1:
  [mismatch] apigateway.android-sdk-carries-the-requested-group-artifact-version-and-package — AssertionError: expected one pom.xml in the android SDK, found [] among ['build.gradle', 'settings.gradle', 'README.md', 'src/main/java/org/example/<pkg>/client/<Name>Client.java']
  [mismatch] apigateway.get-sdk-android-parameters-shape-generated-project — AssertionError: expected one pom.xml in the SDK zip, found []
  (the package/class names in the listing are per-run values; the presence of exactly one pom.xml carrying the requested coordinates is the requirement)

Cause 2:
  [mismatch] apigateway.get-sdk-ruby-parameters-name-the-generated-gem — AssertionError: entries outside 'generated_src/stock_<id>/': ['stock_<id>.gemspec', 'README.md', 'lib/stock_<id>.rb'] of 3
  [mismatch] apigateway.ruby-sdk-parameters-name-the-generated-gem — AssertionError: the SDK's gem directories are [], expected ['widget-depot']

Cause 3:
  [mismatch] apigateway.android-sdk-without-invoker-package-rejected — assert got == ('BadRequestException', 'You must supply groupId, artifactId, artifactVersion and invokerPackage for Android SDK generation'); got ('BadRequestException', 'Required SDK properties are missing: [invokerPackage]'). The same check confirms the complete four-parameter request does return a zip (blob starts with PK).

## Steps to Reproduce
1. git_clone(), then run_behavioral_suite().
2. Cause 1: create a REST API with a MOCK GET on /, deploy a stage, then GetSdk(sdkType='android', parameters={groupId, invokerPackage, artifactId, artifactVersion}). Unzip the body: expect exactly one pom.xml carrying <groupId>/<artifactId>/<version> from the request; actual: no pom.xml.
3. Cause 2: GetSdk(sdkType='ruby', parameters naming the gem). Unzip: expect every entry under generated_src/<gem-name>/; actual: entries at the archive root.
4. Cause 3: GetSdk(sdkType='android') omitting invokerPackage. Expect 400 BadRequestException 'You must supply groupId, artifactId, artifactVersion and invokerPackage for Android SDK generation'; actual message 'Required SDK properties are missing: [invokerPackage]'.
