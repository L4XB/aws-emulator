Issue-Source: trace-sweep-divergence
Issue-Trace: cloudextensions-profile-entry-grammar-and-tag-limits
Issue-Step: task#5
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: cloudextensions-profile-entry-grammar-and-tag-limits cloudextensions-profile-update-and-pinned-extension-release
Issue-Shape-Id: com.amazonaws.cloudextensions#ControlPlane
Issue-Key: cloudextensions|GetExtension|2xx->2xx|$.configuration.capabilities[*].definition.aws.services.ssm[*]
Issue-Key: cloudextensions|GetExtension|2xx->2xx|$.configuration.settings[*]
Issue-Key: cloudextensions|GetExtension|2xx->2xx|$.configuration.settings[*].definition.integer.max
Issue-Key: cloudextensions|GetExtension|2xx->2xx|$.configuration.settings[*].definition.integer.min
Issue-Key: cloudextensions|GetExtension|2xx->2xx|$.documentationLink
Issue-Key: cloudextensions|ListExtensions|2xx->2xx|$.items[*].documentationLink
Issue-Key: cloudextensions|GetExtension|2xx->2xx|$.configuration.capabilities[*].purpose
Issue-Key: cloudextensions|GetExtension|2xx->2xx|$.configuration.settings[*].description
Issue-Key: cloudextensions|GetExtension|2xx->2xx|$.configuration.settings[*].displayName
Issue-Key: cloudextensions|GetExtension|2xx->2xx|$.description
Issue-Key: cloudextensions|GetExtension|2xx->2xx|$.overview
Issue-Key: cloudextensions|GetExtension|2xx->2xx|$.releaseNotes
Issue-Finder-Service: com.amazonaws.cloudextensions#ControlPlane
Issue-Trace-Services: com.amazonaws.cloudextensions#ControlPlane
Issue-Commit: 0467b0c3c30b7089ae1d48ff49d998b15ffe0e4b

# cloudextensions extension catalog serves an emulator-authored aws:parameterstore release instead of the published one

> _Note: this issue was identified against the code base at commit `0467b0c3c30b7089ae1d48ff49d998b15ffe0e4b`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetExtension

## Description
The seeded extension catalog that `GetExtension`, `ListExtensions` and every profile-entry projection read from publishes an aws:parameterstore release whose configuration schema, prose and documentation link are the emulator's own invention rather than the released content AWS serves. 3 causes, all in the one seeded catalog.

Note: the open issue `20261217T164904Z-cloudextensions-getextension-stub.md` ('Implement cloudextensions GetExtension: unimplemented scaffold stub') covers only that the operation was a 501 scaffold; GetExtension now answers 200, and none of the causes below are covered by it or by the two open profile-entry issues (`...profile-entry-projection-serves-catalog-defaults-instead-of.md`, `...profile-entry-refusals-omit-reason-errors-and-conflict.md`), which own the entry-side projection and refusal clusters the replay marks as theirs.

Cause 1 of 3: the aws:parameterstore configuration schema does not match the published one (fixture cloudextensions-profile-entry-grammar-and-tag-limits, step task#5, GetExtension, 200 -> 200).
AWS: recorded behavior only — the Smithy model constrains the envelope but not catalog content (`GetExtension` -> ExtensionConfiguration; documentationLink is `Url`, len 12..256, pattern `^https://([a-zA-Z0-9]([a-zA-Z0-9-]*[a-zA-Z0-9])?\.)+[a-zA-Z]{2,63}(/[a-zA-Z0-9._~-]+)*/?$`). The recording shows the released schema declares the capability action list `ssm: [GetParameter, GetParameters]`, exactly two settings (cacheTtlSeconds and maxCacheEntries), maxCacheEntries bounded `min 0, max 4000`, and a documentationLink that is a published documentation page on a DNS host (the recording's value is the Parameter Store extension user-guide page).
Emulator: declares `ssm: [GetParameter, GetParametersByPath]`, bounds maxCacheEntries `min 1, max 100000`, and serves two settings AWS does not publish at all — `parameterPath` (string/filepath) at settings[2] and the `advanced` setting group (decryptValues + a kmsDecrypt capability) at settings[3]. documentationLink is composed per request from the listener the call arrived on (`<scheme>://<host:port>/cloudextensions/parameterstore`), which is not a published documentation address and cannot satisfy the modeled `Url` pattern at all — that pattern admits neither a port nor an address literal.
Why: a deployer reading the catalog to build a profile entry is told the extension needs an IAM action it does not use (and not the one it does), is allowed a maxCacheEntries of 100000 that AWS refuses and refused a 0 that AWS accepts, is offered two settings that do not exist on the real extension, and is handed a documentation link that leads back into the emulator instead of to documentation — a client that validates the field against the model rejects the response outright.
Fix: the seeded catalog data, `services/service-com-amazonaws-cloudextensions-controlplane/src/state/catalog.rs` (`parameterstore_configuration`, the ssm action list, the maxCacheEntries IntegerSetting bounds, the extra parameterPath/advanced settings), and the documentation-link composition in that file plus `src/state.rs::announced_documentation_base` — a published documentation URL is catalog data, not an address derived from the request's endpoint.
Traces: cloudextensions-profile-entry-grammar-and-tag-limits#task#5.

Cause 2 of 3: ListExtensions summaries carry the same emulator-derived documentationLink (fixture cloudextensions-profile-update-and-pinned-extension-release, step task#9, ListExtensions, 200 -> 200).
AWS: recorded behavior only for the value; the shape is modeled — ExtensionSummary.documentationLink is the same `Url` (len 12..256, pattern as above), so every listed summary carries a DNS-hosted https documentation URL with no port.
Emulator: `$.items[0].documentationLink` is `<scheme>://<host:port>/cloudextensions/parameterstore`, the emulator's own listener address; the step is graded shape-only and still fails because an address literal with a port is outside the modeled pattern.
Why: a client that pages the catalog and follows or validates documentation links either fails validation or leaves the catalog view pointing at the control-plane endpoint, which serves no document.
Fix: the ListExtensions serializer/state projection must read the published documentation URL out of the catalog record, same single source as Cause 1 — see `src/state/catalog.rs` (`documentation_link`, `documentation_path`) and `src/ops/list_extensions.rs`.
Traces: cloudextensions-profile-update-and-pinned-extension-release#task#9.

Cause 3 of 3: the release's human-facing text is emulator-authored (fixture cloudextensions-profile-update-and-pinned-extension-release, step task#11, GetExtension, 200 -> 200).
AWS: recorded behavior only. The recording's released aws:parameterstore 2.1.0 carries a capability purpose of 'Makes HTTPS calls to Parameter Store to read parameter values by name, one or up to 10 at a time.', setting displayNames 'Cache TTL (seconds)' and 'Cache size (entries)', and setting descriptions that state the rule and the default ('How long a cached parameter is served before Parameter Store is checked again. The default is 120 seconds.'; 'The most parameters the cache holds, counting cached errors; the least recently read is dropped first. 0 turns the cache off. Max is 4000 and default is 3000.'), plus its own description, overview and releaseNotes.
Emulator: substitutes one-line placeholders — purpose 'Reads the parameters this extension serves.', displayNames 'Cache TTL' / 'Cache size', descriptions 'How long a resolved parameter value is cached, in seconds.' / 'How many resolved parameter values are cached at once.' — and diverges on $.description, $.overview and $.releaseNotes as well, alongside the Cause 1 schema divergences on the same read.
Why: the catalog text is what a console or a deployer reads to learn the semantics of each setting (that 0 disables the cache, that the bound is 4000, that errors count against the cache); the emulator's shortened prose drops those rules, so a client cannot discover them.
Fix: the seeded catalog record for aws:parameterstore in `services/service-com-amazonaws-cloudextensions-controlplane/src/state/catalog.rs` (per-release overview/releaseNotes/description and the per-setting displayName/description/purpose strings) must carry the published text, not a summary of it.
Traces: cloudextensions-profile-update-and-pinned-extension-release#task#11.

## Evidence
Replay of trace set simparity-wire-aws-v1 (emulator up, /__admin/health 200), 3 net-new divergence clusters, all service=cloudextensions, none carrying stub_path or owned_by:

1) cloudextensions-profile-entry-grammar-and-tag-limits#task#5 — GetExtension, expected 200, actual 200:
   $.configuration.capabilities[0].definition.aws.services.ssm[1]: expected 'GetParameters', got 'GetParametersByPath'
   $.configuration.settings[1].definition.integer.max: expected 4000, got 100000
   $.configuration.settings[1].definition.integer.min: expected 0, got 1
   $.configuration.settings[2]: extra — got the 'parameterPath' string/filepath setting
   $.configuration.settings[3]: extra — got the 'advanced' group (decryptValues + kmsDecrypt capability)
   $.documentationLink: expected the published Parameter Store extension documentation page, got 'https://127.0.0.1:39077/cloudextensions/parameterstore' (one run's listener address; the requirement is a DNS-hosted, portless published https URL, not that host)

2) cloudextensions-profile-update-and-pinned-extension-release#task#9 — ListExtensions, expected 200, actual 200:
   $.items[0].documentationLink: shape-asserted only, got 'https://127.0.0.1:36087/cloudextensions/parameterstore' — an address literal with a port, outside Url's modeled pattern

3) cloudextensions-profile-update-and-pinned-extension-release#task#11 — GetExtension, expected 200, actual 200:
   $.configuration.capabilities[0].purpose: expected 'Makes HTTPS calls to Parameter Store to read parameter values by name, one or up to 10 at a time.', got 'Reads the parameters this extension serves.'
   $.configuration.settings[0].displayName: expected 'Cache TTL (seconds)', got 'Cache TTL'
   $.configuration.settings[0].description: expected 'How long a cached parameter is served before Parameter Store is checked again. The default is 120 seconds.', got 'How long a resolved parameter value is cached, in seconds.'
   $.configuration.settings[1].displayName: expected 'Cache size (entries)', got 'Cache size'
   $.configuration.settings[1].description: expected 'The most parameters the cache holds, counting cached errors; the least recently read is dropped first. 0 turns the cache off. Max is 4000 and default is 3000.', got 'How many resolved parameter values are cached at once.'
   $.configuration.settings[1].definition.integer.min/max: expected 0/4000, got 1/100000
   $.configuration.settings[2], $.configuration.settings[3]: extra (parameterPath, advanced)
   plus divergences reported on $.description, $.documentationLink, $.overview and $.releaseNotes

Source of the served values: services/service-com-amazonaws-cloudextensions-controlplane/src/state/catalog.rs — ssm action list ['GetParameter','GetParametersByPath'] (~line 606), maxCacheEntries IntegerSetting { default 3000, min 1, max 100_000 } (~lines 538-549), the parameterPath setting (~line 551) and the advanced group that follows it; documentation_link() formats '{announced_base}/{documentation_path}' (~lines 177-180) over src/state.rs::announced_documentation_base (lines 182-189), and src/ops/get_extension.rs line 231 hands that composed address to the response.

## Steps to Reproduce
1. Boot the cloudextensions emulator from this checkout.
2. Replay fixture cloudextensions-profile-entry-grammar-and-tag-limits and stop at step task#5: GET /extensions/aws:parameterstore. Compare $.configuration.capabilities[0].definition.aws.services.ssm, $.configuration.settings (count and the maxCacheEntries integer bounds) and $.documentationLink against the recorded response.
3. Replay fixture cloudextensions-profile-update-and-pinned-extension-release and stop at step task#9: GET /extensions. Observe $.items[0].documentationLink is built from the listener address and does not match the modeled Url pattern.
4. Continue that fixture to step task#11: GET /extensions/aws:parameterstore?version=2.1.0. Observe the capability purpose, the two setting displayNames/descriptions, the integer bounds, the two extra settings, and the description/overview/releaseNotes divergences.
