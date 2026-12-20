Issue-Source: trace-sweep-divergence
Issue-Trace: sso-admin-catalog-list-application-providers
Issue-Step: task#1
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: sso-admin-catalog-list-application-providers
Issue-Shape-Id: com.amazonaws.ssoadmin#SWBExternalService
Issue-Key: sso-admin|ListApplicationProviders|2xx->2xx|$.ApplicationProviders[*]
Issue-Key: sso-admin|ListApplicationProviders|2xx->2xx|$.ApplicationProviders[*].DisplayData.IconUrl
Issue-Finder-Service: com.amazonaws.ssoadmin#SWBExternalService
Issue-Trace-Services: com.amazonaws.ssoadmin#SWBExternalService
Issue-Commit: b121fa05887a321e423650d21c493186ca18a4f3

# sso-admin ListApplicationProviders publishes a divergent application-provider catalog: local icon URLs, no Kiro resource server, 128 of 397 entries

> _Note: this issue was identified against the code base at commit `b121fa05887a321e423650d21c493186ca18a4f3`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListApplicationProviders

## Description
ListApplicationProviders answers 200 with a well-formed ListApplicationProvidersResponse, but the CONTENT of the application-provider catalog it publishes diverges from the catalog IAM Identity Center publishes in three independent ways. All three are faults of the same read (the catalog data and the projection both provider reads share), and all three are observed on the one replayed step of fixture sso-admin-catalog-list-application-providers (task#1).

Cause 1 of 3 — DisplayData.IconUrl is published at this emulator's own data-plane address instead of the catalog's published asset address.
AWS: Smithy: ApplicationProvider$DisplayData -> DisplayData$IconUrl (target IconUrl, @length 1..768, @pattern ^(http|https):\/\/.*$), documented as "A URL that points to an icon that represents the application provider." The model does not fix the address, so this is recorded behavior: IAM Identity Center publishes every catalog entry's icon on its static asset host, as https://static.global.sso.amazonaws.com/<asset-id>/icons/default.png — the host static.global.sso.amazonaws.com and the trailing /icons/default.png are the FIXED text of the template, and only <asset-id> (the entry's own published asset, e.g. app-2c5d6d7f36b1cdfa for the codewhisperer/Kiro entry) is per-entry data taken from the catalog.
Emulator: it composes the URL against the address the emulator announces itself on and under a route of its own, i.e. https://<announced-emulator-base>/_aws/sso-application-provider-icon/<asset-id>/icons/default.png (the replay shows https://127.0.0.1:42583/_aws/sso-application-provider-icon/app-2c5d6d7f36b1cdfa/icons/default.png where the recording has https://static.global.sso.amazonaws.com/app-2c5d6d7f36b1cdfa/icons/default.png). The host:port in that one line is a per-run value and is NOT the complaint: the defect is that the published address is the emulator's own icon route rather than the catalog's published asset address, so BOTH the authority and the extra /_aws/sso-application-provider-icon/ path segment differ from AWS's template for every entry of the page.
Why: a client that stores or renders the provider catalog (a portal, a console-like UI, a cached provider list) records an icon address that is valid only inside one emulator process and only for the lifetime of that listener; the same catalog read taken against AWS yields a stable, environment-independent CDN address, so any client comparing, de-duplicating or persisting providers by their display data sees a different value on every run.
Fix: the catalog projection that builds DisplayData for both provider reads — BuiltInApplicationProvider::icon_url/display_data and the provider_icons module they ask for the address — must compose the published catalog asset address rather than the announced emulator base passed down from the handler.

Cause 2 of 3 — the codewhisperer (Kiro) provider is published with no ResourceServerConfig at all.
AWS: Smithy: ApplicationProvider$ResourceServerConfig -> ResourceServerConfig$Scopes (map of scope name to ResourceServerScopeDetails{DetailedTitle, LongDescription}, both @length 1..128), documented as "A structure that describes the application provider's resource server." Recorded behavior: the entry arn:aws:sso::aws:applicationProvider/codewhisperer (DisplayName "Kiro", FederationProtocol OAUTH) publishes a resource server with five access scopes — codewhisperer:analysis, codewhisperer:transformations, codewhisperer:completions, codewhisperer:taskassist and codewhisperer:conversations — each with its own published consent text (e.g. DetailedTitle "Details on completions" / LongDescription "Enable inline code suggestions based on existing code and comments."). The scope names and their consent text are per-entry published data.
Emulator: the entry is returned with ApplicationProviderArn, FederationProtocol and DisplayData only; ResourceServerConfig is absent, because the catalog record for that provider carries an empty scope list and resource_server_config() returns None for an empty list.
Why: ResourceServerConfig is how a client discovers which access scopes it may request for a provider when wiring trusted identity propagation; a provider published with no resource server reads as a provider that exposes no API to propagate an identity into, so a client building a consent/scope selection for that provider offers nothing and a client validating a requested scope against the discovered set rejects a scope AWS accepts.
Fix: the catalog data for the codewhisperer entry — its scope list in the built-in application-provider catalog — must carry the published scopes and their recorded consent text; the omit-when-empty rule in resource_server_config() is itself correct.

Cause 3 of 3 — catalog membership and order diverge from the eleventh entry on, and the page is 128 entries where the recording publishes 397.
AWS: recorded behavior only (the model carries no enumeration of providers — ApplicationProviderArn is only a pattern). The recorded enumeration publishes 397 entries in the service's own published order; after the codewhisperer entry at index 10 it continues with the pre-integrated catalog applications, e.g. arn:aws:sso::aws:applicationProvider/catalog/Accredible (DisplayName "Accredible", FederationProtocol SAML) at index 11.
Emulator: the first ten entries agree with the published order, and from index 11 the emulator publishes its OWN list instead — index 11 is arn:aws:sso::aws:applicationProvider/emr (FederationProtocol OAUTH) where the recording has catalog/Accredible — and the enumeration ends after 128 entries, so every recorded entry from index 128 through 396 is absent from the response ($.ApplicationProviders[128] .. $.ApplicationProviders[396]: missing).
Why: a client enumerating the catalog to locate a provider it intends to use (then calling DescribeApplicationProvider or CreateApplication under it) cannot find roughly two thirds of the providers AWS publishes, and a client that pages the enumeration and indexes or diffs it positionally pairs up unrelated providers because the published order diverges after the tenth entry.
Fix: the built-in application-provider catalog data (its membership and the order it is written in) in the sso-admin service crate's state module; the paging in the ListApplicationProviders handler is not implicated — it reports the catalog in the catalog's own order, which is correct once the catalog itself is the published one.

## Evidence
Replay of trace set simparity-wire-aws-v1, fixture sso-admin-catalog-list-application-providers step task#1, operation ListApplicationProviders (service sso-admin): verdict=mismatch, expected_status=200, actual_status=200 — the divergence is entirely in the response body.

Cause 1 (IconUrl), from the step's diff at $.ApplicationProviders[10].DisplayData.IconUrl and at the same member of ~120 further entries ($.ApplicationProviders[7].DisplayData.IconUrl, [11]..[127].DisplayData.IconUrl):
  expected: "IconUrl": "https://static.global.sso.amazonaws.com/app-2c5d6d7f36b1cdfa/icons/default.png"
  actual:   "IconUrl": "https://127.0.0.1:42583/_aws/sso-application-provider-icon/app-2c5d6d7f36b1cdfa/icons/default.png"
  (host:port is per-run; the requirement is the fixed host static.global.sso.amazonaws.com and the path /<asset-id>/icons/default.png, with no /_aws/sso-application-provider-icon/ segment.)

Cause 2 (missing resource server), from the step's diff at $.ApplicationProviders[10]:
  expected: {"ApplicationProviderArn": "arn:aws:sso::aws:applicationProvider/codewhisperer", "DisplayData": {"Description": "Kiro Application", "DisplayName": "Kiro", "IconUrl": "https://static.global.sso.amazonaws.com/app-2c5d6d7f36b1cdfa/icons/default.png"}, "FederationProtocol": "OAUTH", "ResourceServerConfig": {"Scopes": {"codewhisperer:analysis": {"DetailedTitle": "Details on analysis", "LongDescription": "Enable security scans with suggestions to help remediate issues."}, "codewhisperer:transformations": {"DetailedTitle": "Details on code transformations", "LongDescription": "Enable automated language upgrade tasks."}, "codewhisperer:completions": {"DetailedTitle": "Details on completions", "LongDescription": "Enable inline code suggestions based on existing code and comments."}, "codewhisperer:taskassist": {"DetailedTitle": "Details on feature development", "LongDescription": "Enable generation of plan and code to implement new functionality across the user's workspace."}, "codewhisperer:conversations": {"DetailedTitle": "Details on conversations", "LongDescription": "Enable users to ask software development questions, request explanations for their code, etc. via chat."}}}}
  actual:   {"ApplicationProviderArn": "arn:aws:sso::aws:applicationProvider/codewhisperer", "FederationProtocol": "OAUTH", "DisplayData": {"DisplayName": "Kiro", "IconUrl": "https://127.0.0.1:42583/_aws/sso-application-provider-icon/app-2c5d6d7f36b1cdfa/icons/default.png", "Description": "Kiro Application"}}  — no ResourceServerConfig member.

Cause 3 (membership / order / length), from the step's diff at $.ApplicationProviders[11] and at every index from 128 to 396:
  expected[11]: {"ApplicationProviderArn": "arn:aws:sso::aws:applicationProvider/catalog/Accredible", "DisplayData": {"Description": "Accredible Application", "DisplayName": "Accredible", "IconUrl": "https://static.global.sso.amazonaws.com/app-4ab34e9999a1985f/icons/default.png"}, "FederationProtocol": "SAML"}
  actual[11]:   {"ApplicationProviderArn": "arn:aws:sso::aws:applicationProvider/emr", "FederationProtocol": "OAUTH", "DisplayData": {...}}
  $.ApplicationProviders[128] through $.ApplicationProviders[396]: missing — the emulator's array holds 128 entries, the recording's 397.

Source of the behavior in the checkout (for orientation, not a patch): services/service-com-amazonaws-ssoadmin-swbexternalservice/src/ops/list_application_providers.rs lines 169-216 (handler reads the fixed catalog and projects it through to_shape with the announced emulator base); services/service-com-amazonaws-ssoadmin-swbexternalservice/src/state/application_provider_catalog.rs lines 173-185 (icon_url/display_data), 200-212 (resource_server_config omitting the member for an empty scope list), 255-266 (to_shape_under_arn) and 418+ (BUILT_IN_APPLICATION_PROVIDERS, the catalog's membership and order).

No open issue covers this: list_existing_issues has no sso-admin entry, and the open host-addressing issues (e.g. 20261216T081749Z-cloudformation-... BucketDomainName, 20261217T113817Z-kafka-... GetBootstrapBrokers) are other services' operations.

## Steps to Reproduce
1. Boot the emulator built from this checkout and replay the wire corpus: replay_wire_corpus() (trace set simparity-wire-aws-v1).
2. Fixture sso-admin-catalog-list-application-providers, step task#1, replays a ListApplicationProviders call against the sso-admin (com.amazonaws.ssoadmin) endpoint with no NextToken.
3. Equivalently by hand: POST the ListApplicationProviders request to the emulator's sso-admin endpoint with an empty body ({}) and compare the ApplicationProviders array against the recording.
4. Observe in the 200 response: (a) every entry's DisplayData.IconUrl is https://<emulator-base>/_aws/sso-application-provider-icon/<asset-id>/icons/default.png instead of https://static.global.sso.amazonaws.com/<asset-id>/icons/default.png; (b) the entry arn:aws:sso::aws:applicationProvider/codewhisperer carries no ResourceServerConfig, where the recording publishes five codewhisperer:* scopes with their consent text; (c) the array holds 128 entries and diverges from the published order at index 11 (emr instead of catalog/Accredible), with recorded entries 128..396 absent.
5. A fix is confirmed when replaying that same fixture/step reports pass.
