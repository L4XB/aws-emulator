Issue-Source: trace-sweep-divergence
Issue-Trace: glue-catalog-describe-connection-type-01
Issue-Step: task#1
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: glue-catalog-describe-connection-type-01
Issue-Shape-Id: com.amazonaws.glue#AWSGlue
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.AuthenticationConfiguration.OAuth2Properties.TokenUrl.Validations[*].Description
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.AuthenticationConfiguration.OAuth2Properties.TokenUrl.Validations[*].Patterns[*]
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.AuthenticationConfiguration.OAuth2Properties.Prompt.ConditionallyRequired[*].OAuth2GrantType
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.AuthenticationConfiguration.OAuth2Properties.USER_MANAGED_CLIENT_APPLICATION_CLIENT_SECRET.ConditionallyRequired[*].OAuth2GrantType
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.AuthenticationConfiguration.OAuth2Properties.UserManagedClientApplicationClientId.ConditionallyRequired[*].OAuth2GrantType
Issue-Related: 20261217T130719Z-glue-describeconnectiontype-refuses-known-connection-types-with-invalidinputexception.md
Issue-Related: 20261217T130719Z-glue-describeconnectiontype-serves-placeholder-property-metadata-for-every.md
Issue-Related: 20261218T100139Z-glue-describeconnectiontype-placeholder-catalog-group-1-generic-property.md
Issue-Related: 20261218T100139Z-glue-describeconnectiontype-placeholder-catalog-group-2-generic-property.md
Issue-Related: 20261220T130758Z-glue-describeconnectiontype-placeholder-catalog-group-2-ten-more.md
Issue-Related: 20261220T130758Z-glue-describeconnectiontype-placeholder-catalog-group-3-per-connector.md
Issue-Finder-Service: com.amazonaws.glue#AWSGlue
Issue-Trace-Services: com.amazonaws.glue#AWSGlue
Issue-Commit: c3a31017b217d8161f28ce7a82da2218563e1cd3

# Glue DescribeConnectionType set A: per-connector OAuth2 property catalog replaced by a shared template

> _Note: this issue was identified against the code base at commit `c3a31017b217d8161f28ce7a82da2218563e1cd3`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeConnectionType

## Description
Eight causes, one per connector type, all in the same component.

Shared fault: DescribeConnectionType answers 200 but builds its ConnectionProperties / ConnectionOptions / AuthenticationConfiguration / PhysicalConnectionRequirements maps from one generic template rather than from the connector-specific catalog AWS publishes for the requested ConnectionType.

AWS (all eight causes): DescribeConnectionType takes ConnectionType (Smithy: required NameString, @length 1..255) and returns a per-connector descriptor — Description, Capabilities, ConnectionProperties, ConnectionOptions, AuthenticationConfiguration (AuthConfiguration), PhysicalConnectionRequirements, all maps of Property. A Property carries Name, Description, Required, DefaultValue, PropertyTypes, AllowedValues, DataOperationScopes (Smithy shape Property). The *values* of those members are per connector: each connector's own endpoint defaults, its own prose, its own allowed values and its own regex Validations. The recordings show exactly that; the specific descriptor content is recorded behavior only (the model fixes the shape, not the catalog).

Emulator (all eight causes): one shared placeholder descriptor is served for every ConnectionType. Symptoms recur verbatim across the causes: per-connector DefaultValue members are absent (serialized as None), per-connector Description/DisplayName prose is replaced by generic model-doc sentences, OAuth2 property Phase/PropertyType/PropertyTypes are set to the template's values instead of the connector's, per-connector regex Validations are dropped and a generic URL-format Validation is added in their place, ConnectionOptions.API_VERSION loses AllowedValues/DefaultValue/DataOperationScopes/Required, connector-only ConnectionProperties entries are missing entirely, CustomAuthenticationProperties and the CUSTOM entry of AuthenticationType.AllowedValues/Capabilities.SupportedAuthenticationTypes are omitted, and ConditionallyRequired grant types are reported as AUTHORIZATION_CODE regardless of the connector's actual grant.

Cause 1 of 8 (fixture glue-catalog-describe-connection-type-01, step task#1): the Adobe Analytics connector. OAuth2Properties.AuthorizationCodeUrl.DefaultValue is missing (the connector's authorize endpoint), its Description/Phase/PropertyType/PropertyTypes are the template's (CONNECTION_CREATION/USER_INPUT instead of AUTHENTICATION/READ_ONLY), a generic URL-format Validation is added, Scope loses its DefaultValue/Description/DisplayName, SecretArn and ROLE_ARN metadata and the ConnectionOptions.API_VERSION catalog are generic, and connector-only ConnectionProperties (INSTANCE_URL, X_API_KEY) are absent.

Cause 2 of 8 (fixture glue-catalog-describe-connection-type-01, step task#6): the Blackbaud connector. Same shape: AuthorizationCodeUrl DefaultValue/Description/Phase/PropertyType lost to the template, Scope prose generic, USER_MANAGED_CLIENT_APPLICATION_CLIENT_SECRET description generic, SUBSCRIPTION_KEY connection property missing.

Cause 3 of 8 (fixture glue-catalog-describe-connection-type-01, step task#21): the Domo connector. Scope.DefaultValue and TokenUrl.DefaultValue are missing, Scope/USER_MANAGED_CLIENT_APPLICATION_CLIENT_SECRET/UserManagedClientApplicationClientId ConditionallyRequired report grant AUTHORIZATION_CODE where the connector requires CLIENT_CREDENTIALS, TokenUrl PropertyType/Validations and the AuthenticationType allowed-value description diverge.

Cause 4 of 8 (fixture glue-catalog-describe-connection-type-01, step task#43): the Marketo connector. TokenUrl.DefaultValue is missing and its connector-specific Validation regex is replaced by the generic URL pattern, Prompt.DefaultValue is missing and its ConditionallyRequired grant is wrong, and the connector-only MUNCHKIN_ID / INSTANCE_URL connection properties plus the connector's Description/DisplayName are absent.

Cause 5 of 8 (fixture glue-catalog-describe-connection-type-01, step task#47): the Monday connector. The CUSTOM entry of AuthenticationConfiguration.AuthenticationType.AllowedValues and of Capabilities.SupportedAuthenticationTypes is missing, CustomAuthenticationProperties (the connector's personal-access-token property) is absent entirely, and the OAuth2 defaults/prose are the template's.

Cause 6 of 8 (fixture glue-catalog-describe-connection-type-01, step task#52): the NetSuiteERP connector. AuthorizationCodeUrl.DefaultValue, Scope.DefaultValue and TokenUrl.DefaultValue are missing, OAuth2 prose is generic, and the connector-only ACCOUNT_ID / INSTANCE_URL connection properties are absent.

Cause 7 of 8 (fixture glue-catalog-describe-connection-type-01, step task#56): the PayPal connector. TokenUrl's AllowedValues list is truncated to one entry (the sandbox endpoint entry is missing), and TokenUrl Required/Phase/PropertyType/PropertyTypes are inverted relative to AWS (the connector makes it a required CONNECTION_CREATION USER_INPUT; the emulator serves an optional AUTHENTICATION READ_ONLY), with the connector's token-URL Validation dropped.

Cause 8 of 8 (fixture glue-catalog-describe-connection-type-01, step task#60): the Productboard connector. The CUSTOM authentication type and its CustomAuthenticationProperties (access token) are missing, AuthorizationCodeUrl/Scope/TokenUrl defaults are absent and the OAuth2 prose/metadata are the template's.

Why: DescribeConnectionType is the catalog a console or provisioning client reads to build a CreateConnection request. A client relying on AWS's answer prefills the connector's authorize/token endpoints from DefaultValue, validates operator input against the connector's regex Validations, offers the connector's AllowedValues (for example both PayPal token endpoints), and asks for the connector's own required properties and its CUSTOM credential fields. Against the emulator all of that disappears: required connector properties are never requested, CUSTOM authentication appears unsupported, values the real service would reject pass the advertised generic URL regex, and conditional-requirement logic keyed on the OAuth2 grant type is driven by the wrong grant.

Fix: the DescribeConnectionType handler's descriptor source — the per-connector connection-type catalog it serves from. It must key the full Property catalog (defaults, prose, allowed values, validations, phases/property types, conditional requirements, custom-auth properties) off the requested ConnectionType instead of returning one shared template with the model's own documentation strings.

Related open issues that look similar but do NOT carry these replay keys (the replay reports owned_by empty for every step listed here): 20261217T130719Z-glue-describeconnectiontype-serves-placeholder-property-metadata-for-every.md, 20261218T100139Z-glue-describeconnectiontype-placeholder-catalog-group-1-generic-property.md, 20261218T100139Z-glue-describeconnectiontype-placeholder-catalog-group-2-generic-property.md, 20261218T100139Z-glue-describeconnectiontype-placeholder-catalog-group-3-generic-property.md, 20261220T130758Z-glue-describeconnectiontype-placeholder-catalog-group-2-ten-more.md, 20261220T130758Z-glue-describeconnectiontype-placeholder-catalog-group-3-per-connector.md, 20261220T234318Z-glue-describeconnectiontype-answers-ten-more-connectors-with-one.md, 20261220T234318Z-glue-describeconnectiontype-zendesk-and-adobe-analytics-entries-lose.md.

Traces: glue-catalog-describe-connection-type-01 steps task#1, task#6, task#21, task#43, task#47, task#52, task#56, task#60.

## Evidence
All eight steps: DescribeConnectionType, expected 200 / actual 200, verdict mismatch — the status matches, the response body does not.

Cause 1 — glue-catalog-describe-connection-type-01#task#1 (Adobe Analytics):
  $.AuthenticationConfiguration.OAuth2Properties.AuthorizationCodeUrl.DefaultValue: missing (expected the connector's authorize endpoint, got None)
  $.AuthenticationConfiguration.OAuth2Properties.AuthorizationCodeUrl.Phase: 'AUTHENTICATION' -> 'CONNECTION_CREATION'
  $.AuthenticationConfiguration.OAuth2Properties.AuthorizationCodeUrl.PropertyType / PropertyTypes[0]: 'READ_ONLY' -> 'USER_INPUT'
  $.AuthenticationConfiguration.OAuth2Properties.AuthorizationCodeUrl.Validations[0]: extra (generic '^(https?)://...' URL regex added)
  $.AuthenticationConfiguration.OAuth2Properties.Scope.DefaultValue: missing; .Description/.DisplayName replaced by model-doc text ('OAuth Scopes')
  $.ConnectionOptions.API_VERSION.{AllowedValues,DataOperationScopes,DefaultValue,Required}: missing/false; .Description generic
  $.ConnectionProperties.INSTANCE_URL, $.ConnectionProperties.X_API_KEY: absent

Cause 2 — #task#6 (Blackbaud): AuthorizationCodeUrl.DefaultValue missing; Description/Phase/PropertyType/PropertyTypes as above; Scope.Description/DisplayName generic; USER_MANAGED_CLIENT_APPLICATION_CLIENT_SECRET.Description generic; ConnectionProperties.SUBSCRIPTION_KEY absent.

Cause 3 — #task#21 (Domo): Scope.DefaultValue and TokenUrl.DefaultValue missing; Scope / USER_MANAGED_CLIENT_APPLICATION_CLIENT_SECRET / UserManagedClientApplicationClientId ConditionallyRequired[0].OAuth2GrantType 'CLIENT_CREDENTIALS' -> 'AUTHORIZATION_CODE'; TokenUrl.PropertyType/PropertyTypes[0]/Validations[0] diverge; AuthenticationType.AllowedValues[0].Description 'OAUTH2 Authentication.' -> 'OAUTH2 Authentication'.

Cause 4 — #task#43 (Marketo): TokenUrl.DefaultValue missing; TokenUrl.Validations[0].Patterns[0] connector regex -> generic '^(https?)://...' and its Description 'entry must be in valid marketo token url' -> 'Entry must be in valid url format'; Prompt.DefaultValue missing and Prompt/secret ConditionallyRequired grant 'CLIENT_CREDENTIALS' -> 'AUTHORIZATION_CODE'; ConnectionProperties.MUNCHKIN_ID and INSTANCE_URL absent; $.Description/$.DisplayName/$.LogoUrl diverge.

Cause 5 — #task#47 (Monday): AuthenticationConfiguration.AuthenticationType.AllowedValues[1] (CUSTOM) missing; AuthenticationConfiguration.CustomAuthenticationProperties missing (expected the connector's personalAccessToken Property); Capabilities.SupportedAuthenticationTypes[1] missing; OAuth2 defaults/prose as above.

Cause 6 — #task#52 (NetSuiteERP): AuthorizationCodeUrl.DefaultValue, Scope.DefaultValue, TokenUrl.DefaultValue missing; OAuth2 prose generic; ConnectionProperties.ACCOUNT_ID and INSTANCE_URL absent.

Cause 7 — #task#56 (PayPal): TokenUrl.AllowedValues[1] missing (sandbox endpoint entry); TokenUrl.AllowedValues[0].Description re-worded; TokenUrl.Phase 'CONNECTION_CREATION' -> 'AUTHENTICATION'; TokenUrl.PropertyType/PropertyTypes[0] 'USER_INPUT' -> 'READ_ONLY'; TokenUrl.Required True -> False; TokenUrl.Validations[0] missing (connector token-URL regex); Prompt.DefaultValue missing.

Cause 8 — #task#60 (Productboard): AuthenticationType.AllowedValues[1] (CUSTOM) and CustomAuthenticationProperties (access token Property) missing; Capabilities.SupportedAuthenticationTypes[1] missing; AuthorizationCodeUrl/Scope/TokenUrl DefaultValue missing; OAuth2 prose and Validations generic.

## Steps to Reproduce
1. Replay fixture glue-catalog-describe-connection-type-01 against the emulator.
2. At steps task#1, task#6, task#21, task#43, task#47, task#52, task#56 and task#60, call DescribeConnectionType with the step's ConnectionType.
3. Diff each 200 response against the recorded descriptor: check that per-connector DefaultValue members are present, that Validations carry the connector's regex rather than a generic URL pattern, that AllowedValues lists are complete, that ConnectionOptions.API_VERSION carries AllowedValues/DefaultValue/DataOperationScopes, that connector-only ConnectionProperties exist, and that CUSTOM authentication and CustomAuthenticationProperties are present where the connector supports them.
