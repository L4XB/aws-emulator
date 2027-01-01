Issue-Source: trace-sweep-divergence
Issue-Trace: glue-catalog-describe-connection-type-02
Issue-Step: task#2
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: glue-catalog-describe-connection-type-02 glue-catalog-describe-connection-type-03 glue-catalog-describe-connection-type-04
Issue-Shape-Id: com.amazonaws.glue#AWSGlue
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.SUBDOMAIN.Phase
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.application.Required
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.AuthenticationConfiguration.CustomAuthenticationProperties.accessToken
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.AuthenticationConfiguration.CustomAuthenticationProperties.apiKey
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.URL.AllowedValues[*].DisplayName
Issue-Related: 20261221T213845Z-glue-describeconnectiontype-set-c-quickbooks-adyen-urban-airship.md
Issue-Related: 20261225T234145Z-glue-describeconnectiontype-rest-connector-authentication-metadata-diverges-for-saas.md
Issue-Related: 20261228T085354Z-glue-describeconnectiontype-omits-restconfiguration-and-rewrites-the-rest.md
Issue-Related: 20261228T130852Z-glue-describeconnectiontype-rest-connectors-omit-restconfiguration-and-rewrite.md
Issue-Related: 20261228T232628Z-glue-describeconnectiontype-rest-connectors-f-l-omit-restconfiguration.md
Issue-Related: 20261230T100120Z-glue-describeconnectiontype-connection-type-03-04-catalogs-omit.md
Issue-Related: 20261231T032204Z-glue-describeconnectiontype-generic-template-replaces-per-connector-property.md
Issue-Finder-Service: com.amazonaws.glue#AWSGlue
Issue-Trace-Services: com.amazonaws.glue#AWSGlue
Issue-Commit: f753cdd385812d919309601a3df8950f06f0d451

# Glue DescribeConnectionType drops RestConfiguration and rewrites custom-auth parameter names for nine REST connectors

## Resolution (partial — what is fixed and what is not)

FIXED, for all nine connection types and for every connector of their clusters (Checkout.com, Copper,
Finch, FireHydrant with Fullstory and New Relic, LogRocket, Mollie with Nuclino and PagerDuty, Rho
with RudderStack, Sentry, Webflow): each is now answered from its own catalog row rather than from
the template of its kind — the credential key(s) its provider takes, with the key each is sent under
and the template its value is written into; the base address its requests go to, with the addresses
it admits and who supplies it; the headers the connector states for itself, with the requirement its
row records; and the segments of the address a create fills in. The tenant a create names is no
longer reported at the authentication phase, nor matched against the form one host label takes,
unless an endpoint of the provider's own authorization server is written over it.

NOT FIXED, deliberately: the `RestConfiguration` half of each cause, and the per-connector prose
`Description` of the seven connectors whose published text the report does not quote (FireHydrant's
and Mollie's are quoted and are recorded). Both are recorded catalog data nothing available
discloses — the report quotes entity NAMES only, never an entity's `Label`, `EntityDepth`,
`SchemaDiscovery.StaticSchema` fields or `SourceConfiguration` — so publishing them would mean
synthesising per-entity schemas. They are catalog-wide gaps of this surface rather than symptoms of
these nine rows, and stay with the related issues this report names.


> _Note: this issue was identified against the code base at commit `f753cdd385812d919309601a3df8950f06f0d451`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeConnectionType

## Description
NINE causes, all in the same emulator component: the DescribeConnectionType connector catalog. For every REST (SaaS) connection type below the emulator answers 200 from ONE shared template instead of that connector's registered definition, so the per-connector `RestConfiguration`, the connector's own custom-authentication parameter and the connector's `ConnectionProperties.URL` metadata are all lost or replaced.

Smithy: DescribeConnectionType output (services/service-com-amazonaws-glue-awsglue) models `Description` (Description, length 0..1024), `ConnectionProperties`/`ConnectionOptions`/`AthenaConnectionProperties`/`PythonConnectionProperties`/`SparkConnectionProperties`/`PhysicalConnectionRequirements` (PropertiesMap), `AuthenticationConfiguration` (AuthConfiguration), `ComputeEnvironmentConfigurations` and `RestConfiguration` (RestConfiguration). The model fixes the SHAPE of each of these; the per-connection-type CONTENT is not in the model, so for the values below the requirement is recorded behavior only — what the real Glue connector registry serves for that `ConnectionType`.

Shared shape of the defect (all nine): AWS returns, per connection type, (a) a prose `Description` naming the connector and the entities it exposes, (b) a fully populated `RestConfiguration` with `EntityConfigurations` (per-entity `Label`, `Description`, `EntityDepth`, `SchemaDiscovery.StaticSchema` field definitions, `SourceConfiguration.RequestPath`/`RequestMethod`/`ResponseConfiguration`), and (c) the connector's real auth parameter under `AuthenticationConfiguration.CustomAuthenticationProperties.<name>` with that connector's `KeyOverride`/`Format`, mirrored in `ConnectorAuthenticationConfiguration.CustomAuthenticationProperties.AuthenticationParameters[0]`. The emulator instead serves `Description` = "Connection Type for <Vendor>", omits `RestConfiguration` entirely, and serves a single hard-coded auth parameter `{Name: api_key, KeyOverride: Authorization, Required: true, PropertyLocation: HEADER, PropertyType: SECRET, Format: "Bearer {value}"}` whatever the connector's registered parameter is. It also serves `ConnectionProperties.URL` as `PropertyType: USER_INPUT` with no `DefaultValue`/`AllowedValues`, where AWS pins the connector's base host.

Cause 1 of 9 — Checkout.com (fixture glue-catalog-describe-connection-type-02, step task#2). AWS: `Description` is the connector's prose text describing the Unified Payments (NAS) disputes entity and the account-prefixed base host; `ConnectionProperties.SUBDOMAIN.Phase` = `CONNECTION_CREATION` with NO `Validations` entry; `ConnectionProperties.URL.PropertyType` = `READ_ONLY` (the host is derived from SUBDOMAIN, not typed by the user); `RestConfiguration` present with the `disputes` entity configuration. Emulator: `Description` = "Connection Type for Checkout.com"; `SUBDOMAIN.Phase` = `AUTHENTICATION`; an extra `SUBDOMAIN.Validations[0]` = `{ValidationType: REGEX, Patterns: ["^[a-zA-Z0-9-]{1,63}$"], Description: "Entry must be in valid subdomain format"}`; `URL.PropertyType` = `USER_INPUT`; `RestConfiguration` missing. Why: a console or SDK caller building the connection form offers the URL as a free-text field and places SUBDOMAIN in the wrong wizard phase, and no job can discover the disputes entity at all.

Cause 2 of 9 — Copper (fixture glue-catalog-describe-connection-type-02, step task#9). AWS: `ConnectionProperties.application.Required` = false; `URL.PropertyType` = `READ_ONLY`; `Description` names the Copper CRM entities (users, pipelines, customer sources, loss reasons, contact types, custom field definitions); `RestConfiguration` present with `customer_sources`, `loss_reasons`, `contact_types`, ... entity configurations. Emulator: `application.Required` = true, `URL.PropertyType` = `USER_INPUT`, `Description` = "Connection Type for Copper", `RestConfiguration` missing. Why: a client is forced to supply a property AWS treats as optional, so a valid CreateConnection request is rejected client-side.

Cause 3 of 9 — Finch (fixture glue-catalog-describe-connection-type-02, step task#13). AWS: `AuthenticationConfiguration.CustomAuthenticationProperties.accessToken` present (`Format` "Bearer {value}", `KeyOverride` Authorization, `PropertyLocation` HEADER, `PropertyType` SECRET, `Required` true, `Phase` CONNECTION_CREATION); `ConnectionProperties.URL.DefaultValue` = the Finch API base host, `URL.PropertyType` = `READ_ONLY`; a `ConnectionProperties.Finch-API-Version` header property with the registered `DefaultValue`, `PropertyLocation` HEADER, `PropertyType` READ_ONLY, `Required` true. Emulator: `accessToken` absent, `Finch-API-Version` absent, no `URL.DefaultValue`, `URL.PropertyType` = `USER_INPUT`, and `ConnectorAuthenticationConfiguration...AuthenticationParameters[0]` = the generic `api_key` parameter. Why: the secret is submitted under a property name the connector does not accept and the required API-version header is never sent.

Cause 4 of 9 — FireHydrant (fixture glue-catalog-describe-connection-type-02, step task#14; same cluster also covers glue-catalog-describe-connection-type-02#task#18 and glue-catalog-describe-connection-type-03#task#5). AWS: `CustomAuthenticationProperties.apiKey` present with `Format` "Bearer {value}", `KeyOverride` Authorization; `ConnectionProperties.URL.AllowedValues` enumerates the connector's US and EU API hosts with `URL.DefaultValue` set to the US one; `Description` is the connector's own text; `RestConfiguration` present (teams, ...). Emulator: `apiKey` absent, `URL.AllowedValues`/`DefaultValue` absent, generic `api_key` auth parameter, `Description` = "Connection Type for FireHydrant", `RestConfiguration` missing. Why: the caller cannot pick the regional host from the modeled allow-list, so an EU tenant has no way to learn the EU endpoint from the API.

Cause 5 of 9 — LogRocket (fixture glue-catalog-describe-connection-type-02, step task#36). AWS: `CustomAuthenticationProperties.apiKey` with `Format` "token {value}" (NOT "Bearer {value}"); `ConnectionProperties.ORGANIZATION_ID` and `ConnectionProperties.PROJECT_ID`, both `PropertyLocation: PATH`, `PropertyType: USER_INPUT`, `Required: true`; `URL.DefaultValue` is the templated base path interpolating `{ORGANIZATION_ID}`/`{PROJECT_ID}` with `URL.PropertyType` = `READ_ONLY`. Emulator: none of those three properties exist, `URL` is a free-text `USER_INPUT` with no default, and the auth parameter is the generic Bearer `api_key`. Why: the two path parameters the connector cannot work without are invisible to the client, and the auth header scheme is wrong (`Bearer` instead of `token`), so every request the connector makes is unauthenticated.

Cause 6 of 9 — Mollie (fixture glue-catalog-describe-connection-type-03, step task#4; cluster also covers glue-catalog-describe-connection-type-03#task#7 and #task#12). AWS: `CustomAuthenticationProperties.apiKey` present; `URL.DefaultValue` = the Mollie API base host with `URL.PropertyType` = `READ_ONLY`; `Description` = the connector's prose; `RestConfiguration` present (chargebacks, ...). Emulator: generic template as above. Why: as cause 3 — the secret is named wrongly and the base host is unpinned.

Cause 7 of 9 — Rho (fixture glue-catalog-describe-connection-type-03, step task#20; cluster also covers glue-catalog-describe-connection-type-03#task#23). AWS: `CustomAuthenticationProperties.accessToken` present; `URL.AllowedValues` enumerates the production and sandbox API hosts, with `URL.DefaultValue` = production; `Description` lists the read-only entities; `RestConfiguration` present. Emulator: `accessToken` absent, no `AllowedValues`/`DefaultValue`, generic `api_key` parameter, `Description` = "Connection Type for Rho", `RestConfiguration` missing. Why: a client cannot discover that a sandbox host exists, so it cannot be selected through the API.

Cause 8 of 9 — Sentry (fixture glue-catalog-describe-connection-type-03, step task#25). AWS: `Description` names the organization-scoped entities read from the Sentry Web API; `ConnectionProperties.URL.AllowedValues[0]` and `URL.DefaultValue` are the Sentry API host; `RestConfiguration` present with `organizations-releases` and the other organization-scoped entity configurations. Emulator: `Description` = "Connection Type for Sentry", different URL allowed value and default, `RestConfiguration` missing. Why: no entity under this connector is discoverable, so schema discovery for a Sentry source returns nothing.

Cause 9 of 9 — Webflow (fixture glue-catalog-describe-connection-type-04, step task#16). AWS: `CustomAuthenticationProperties.accessToken` present; `URL.DefaultValue` = the Webflow v2 API base host with `URL.PropertyType` = `READ_ONLY`; `Description` names the sites/CMS/pages/assets/webhooks entities; `RestConfiguration` present with `collection_items` and the rest. Emulator: generic template as above. Why: as causes 3/6.

Fix: the DescribeConnectionType handler's connection-type catalog (the data table it reads the per-`ConnectionType` definition from, and the fallback it uses when the type is not in that table). Today the fallback — a generic `Description`, a single `api_key`/Authorization/`Bearer {value}` auth parameter, a `USER_INPUT` `URL` and no `RestConfiguration` — is being served for connection types that ARE registered REST connectors, so the fix is to carry each connector's registered definition (Description, RestConfiguration.EntityConfigurations, CustomAuthenticationProperties and URL metadata) and to stop synthesising auth parameters per request.

Related open issues describe the same component for OTHER connection types (e.g. 20261228T085354Z-glue-describeconnectiontype-omits-restconfiguration-and-rewrites-the-rest.md, 20261228T232628Z-glue-describeconnectiontype-rest-connectors-f-l-omit-restconfiguration.md, 20261231T103607Z-glue-describeconnectiontype-saas-connectors-batch-one-serve-generic.md); none of them covers the nine connection types above, which the replay reports as unowned.

Traces: glue-catalog-describe-connection-type-02#task#2, #task#9, #task#13, #task#14, #task#36; glue-catalog-describe-connection-type-03#task#4, #task#20, #task#25; glue-catalog-describe-connection-type-04#task#16.

## Evidence
All nine steps answer HTTP 200 (expected 200) with a body that diverges in the JSON members below.

Checkout.com (02#task#2): $.ConnectionProperties.SUBDOMAIN.Phase expected 'CONNECTION_CREATION', got 'AUTHENTICATION'. $.ConnectionProperties.SUBDOMAIN.Validations[0] extra: got {'ValidationType': 'REGEX', 'Patterns': ['^[a-zA-Z0-9-]{1,63}$'], 'Description': 'Entry must be in valid subdomain format'}, expected absent. $.ConnectionProperties.URL.PropertyType expected 'READ_ONLY', got 'USER_INPUT'. $.Description expected the connector's prose text, got 'Connection Type for Checkout.com'. $.RestConfiguration missing (expected an object with EntityConfigurations.disputes).

Copper (02#task#9): $.ConnectionProperties.application.Required expected False, got True. $.ConnectionProperties.URL.PropertyType expected 'READ_ONLY', got 'USER_INPUT'. $.Description got 'Connection Type for Copper'. $.RestConfiguration missing (expected EntityConfigurations customer_sources/loss_reasons/contact_types...).

Finch (02#task#13): $.AuthenticationConfiguration.CustomAuthenticationProperties.accessToken missing. $.ConnectionProperties.URL.DefaultValue missing. $.ConnectionProperties.URL.PropertyType expected 'READ_ONLY', got 'USER_INPUT'. $.ConnectionProperties.Finch-API-Version missing. $.ConnectorAuthenticationConfiguration.CustomAuthenticationProperties.AuthenticationParameters[0] expected {'Name': 'accessToken', ...}, got {'Name': 'api_key', 'KeyOverride': 'Authorization', 'Required': True, 'PropertyLocation': 'HEADER', 'PropertyType': 'SECRET', 'Format': 'Bearer {value}'}. $.Description generic. $.RestConfiguration missing.

FireHydrant (02#task#14, cluster also 02#task#18, 03#task#5): $.AuthenticationConfiguration.CustomAuthenticationProperties.apiKey missing. $.ConnectionProperties.URL.AllowedValues missing (expected the two regional hosts). $.ConnectionProperties.URL.DefaultValue missing. AuthenticationParameters[0] replaced by the generic api_key parameter. $.Description expected 'FireHydrant REST API connector', got 'Connection Type for FireHydrant'. $.RestConfiguration missing.

LogRocket (02#task#36): $.AuthenticationConfiguration.CustomAuthenticationProperties.apiKey missing (expected Format 'token {value}'). $.ConnectionProperties.PROJECT_ID missing. $.ConnectionProperties.ORGANIZATION_ID missing. $.ConnectionProperties.URL.DefaultValue missing (expected the templated '.../orgs/{ORGANIZATION_ID}/apps/{PROJECT_ID}' base). $.ConnectionProperties.URL.PropertyType expected 'READ_ONLY', got 'USER_INPUT'. AuthenticationParameters[0] got the generic Bearer api_key. $.RestConfiguration missing.

Mollie (03#task#4, cluster also 03#task#7, #task#12): $.AuthenticationConfiguration.CustomAuthenticationProperties.apiKey missing. $.ConnectionProperties.URL.DefaultValue missing. $.ConnectionProperties.URL.PropertyType expected 'READ_ONLY', got 'USER_INPUT'. AuthenticationParameters[0] generic. $.Description expected 'REST connector for Mollie, a European online payments platform.', got 'Connection Type for Mollie'. $.RestConfiguration missing.

Rho (03#task#20, cluster also 03#task#23): $.AuthenticationConfiguration.CustomAuthenticationProperties.accessToken missing. $.ConnectionProperties.URL.AllowedValues missing (expected production + sandbox hosts). $.ConnectionProperties.URL.DefaultValue missing. AuthenticationParameters[0] generic. $.Description got 'Connection Type for Rho'. $.RestConfiguration missing.

Sentry (03#task#25): $.Description got 'Connection Type for Sentry'. $.ConnectionProperties.URL.AllowedValues[0].DisplayName / .Value and $.ConnectionProperties.URL.DefaultValue diverge. $.RestConfiguration missing (expected EntityConfigurations organizations-releases...).

Webflow (04#task#16): $.AuthenticationConfiguration.CustomAuthenticationProperties.accessToken missing. $.ConnectionProperties.URL.DefaultValue missing. $.ConnectionProperties.URL.PropertyType expected 'READ_ONLY', got 'USER_INPUT'. AuthenticationParameters[0] generic. $.Description got 'Connection Type for Webflow'. $.RestConfiguration missing.

## Steps to Reproduce
1. Boot the emulator from this checkout and point an AWS SDK/CLI glue client at it.
2. Replay fixture glue-catalog-describe-connection-type-02 and compare step task#2 (Checkout.com), task#9 (Copper), task#13 (Finch), task#14 (FireHydrant), task#36 (LogRocket).
3. Replay fixture glue-catalog-describe-connection-type-03 and compare step task#4 (Mollie), task#20 (Rho), task#25 (Sentry).
4. Replay fixture glue-catalog-describe-connection-type-04 and compare step task#16 (Webflow).
5. Equivalently, call DescribeConnectionType with each of those ConnectionType values and inspect the 200 body: RestConfiguration is absent, Description is the 'Connection Type for <Vendor>' placeholder, AuthenticationConfiguration.CustomAuthenticationProperties carries no connector-specific parameter, ConnectorAuthenticationConfiguration.CustomAuthenticationProperties.AuthenticationParameters[0] is the generic api_key/Authorization/'Bearer {value}' entry, and ConnectionProperties.URL is USER_INPUT with no DefaultValue/AllowedValues.
