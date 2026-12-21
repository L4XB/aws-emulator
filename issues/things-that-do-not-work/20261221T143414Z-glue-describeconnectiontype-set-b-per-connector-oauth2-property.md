Issue-Source: trace-sweep-divergence
Issue-Trace: glue-catalog-describe-connection-type-04
Issue-Step: task#22
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: glue-catalog-describe-connection-type-04
Issue-Shape-Id: com.amazonaws.glue#AWSGlue
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.AuthenticationConfiguration.OAuth2Properties.AWSManagedClientApplicationReference.DefaultValue
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.AuthenticationConfiguration.OAuth2Properties.AWSManagedClientApplicationReference.Description
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.AuthenticationConfiguration.OAuth2Properties.AWSManagedClientApplicationReference.DisplayName
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.AuthenticationConfiguration.OAuth2Properties.AWS_MANAGED_CLIENT_APPLICATION_CLIENT_ID.DefaultValue
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.AuthenticationConfiguration.OAuth2Properties.AWS_MANAGED_CLIENT_APPLICATION_CLIENT_ID.Description
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.AuthenticationConfiguration.OAuth2Properties.AWS_MANAGED_CLIENT_APPLICATION_CLIENT_ID.DisplayName
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.AuthenticationConfiguration.OAuth2Properties.JWT_TOKEN.Description
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.AuthenticationConfiguration.OAuth2Properties.JWT_TOKEN.DisplayName
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.AuthenticationConfiguration.OAuth2Properties.UseAWSManagedClientApplication.Description
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.AuthenticationConfiguration.OAuth2Properties.UseAWSManagedClientApplication.DisplayName
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionOptions.ALLOW_SKIP_COMPOUND_FIELDS.AllowedValues[*].Description
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionOptions.ALLOW_SKIP_COMPOUND_FIELDS.AllowedValues[*].DisplayName
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionOptions.ALLOW_SKIP_COMPOUND_FIELDS.Description
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionOptions.ALLOW_SKIP_COMPOUND_FIELDS.DisplayName
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionOptions.FAIL_ON_FIRST_ERROR.AllowedValues[*].Description
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionOptions.FAIL_ON_FIRST_ERROR.AllowedValues[*].DisplayName
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionOptions.FAIL_ON_FIRST_ERROR.DataOperationScopes[*]
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionOptions.FAIL_ON_FIRST_ERROR.Description
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionOptions.FAIL_ON_FIRST_ERROR.DisplayName
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionOptions.TRANSFER_MODE.AllowedValues[*]
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionOptions.TRANSFER_MODE.AllowedValues[*].Description
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionOptions.TRANSFER_MODE.AllowedValues[*].DisplayName
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionOptions.TRANSFER_MODE.AllowedValues[*].Value
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionOptions.TRANSFER_MODE.DataOperationScopes[*]
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionOptions.TRANSFER_MODE.DefaultValue
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionOptions.TRANSFER_MODE.Description
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.INSTANCE_URL.Description
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.INSTANCE_URL.DocumentationUrl
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.INSTANCE_URL.Validations[*].Description
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.INSTANCE_URL.Validations[*].Patterns[*]
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.SALESFORCE_ENVIRONMENT.AllowedValues[*].Description
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.SALESFORCE_ENVIRONMENT.Description
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.SALESFORCE_ENVIRONMENT.DisplayName
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.SALESFORCE_ENVIRONMENT.DocumentationUrl
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.AuthenticationConfiguration.OAuth2Properties.OAuthScopes.Description
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.AuthenticationConfiguration.OAuth2Properties.OAuthScopes.DisplayName
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.ORGANIZATION_ID.Description
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.ORGANIZATION_ID.Validations[*].Description
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.ORGANIZATION_ID.Validations[*].Patterns[*]
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.SHORT_CODE.Description
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.SHORT_CODE.Validations[*].Description
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.SHORT_CODE.Validations[*].Patterns[*]
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.SITE_ID.Description
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.SITE_ID.Validations[*].Description
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.SITE_ID.Validations[*].Patterns[*]
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.AuthenticationConfiguration.OAuth2Properties.AuthorizationCodeUrl.Validations[*].Description
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.AuthenticationConfiguration.OAuth2Properties.AuthorizationCodeUrl.Validations[*].Patterns[*]
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.AuthenticationConfiguration.OAuth2Properties.OAuthScopes.Required
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.INSTANCE_URL.Validations[*]
Issue-Related: 20261217T130719Z-glue-describeconnectiontype-refuses-known-connection-types-with-invalidinputexception.md
Issue-Related: 20261217T130719Z-glue-describeconnectiontype-serves-placeholder-property-metadata-for-every.md
Issue-Related: 20261218T100139Z-glue-describeconnectiontype-placeholder-catalog-group-1-generic-property.md
Issue-Related: 20261218T100139Z-glue-describeconnectiontype-placeholder-catalog-group-2-generic-property.md
Issue-Related: 20261218T100139Z-glue-describeconnectiontype-placeholder-catalog-group-3-generic-property.md
Issue-Related: 20261220T130758Z-glue-describeconnectiontype-placeholder-catalog-group-2-ten-more.md
Issue-Related: 20261220T130758Z-glue-describeconnectiontype-placeholder-catalog-group-3-per-connector.md
Issue-Related: 20261220T234318Z-glue-describeconnectiontype-answers-ten-more-connectors-with-one.md
Issue-Related: 20261221T143414Z-glue-describeconnectiontype-set-a-per-connector-oauth2-property.md
Issue-Finder-Service: com.amazonaws.glue#AWSGlue
Issue-Trace-Services: com.amazonaws.glue#AWSGlue
Issue-Commit: c3a31017b217d8161f28ce7a82da2218563e1cd3

# Glue DescribeConnectionType set B: per-connector OAuth2 property catalog replaced by a shared template

> _Note: this issue was identified against the code base at commit `c3a31017b217d8161f28ce7a82da2218563e1cd3`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeConnectionType

## Description
Six causes, one per connector type, all in the same component as set A but on different connectors and a different fixture.

Shared fault: DescribeConnectionType answers 200 but builds its descriptor from one generic template instead of the connector-specific catalog AWS publishes for the requested ConnectionType.

AWS (all six causes): DescribeConnectionType takes ConnectionType (Smithy: required NameString, @length 1..255) and returns Description, Capabilities, ConnectionProperties, ConnectionOptions, AuthenticationConfiguration (AuthConfiguration) and PhysicalConnectionRequirements as maps of Property; a Property carries Name, Description, Required, DefaultValue, PropertyTypes, AllowedValues and DataOperationScopes (Smithy shape Property). Their values — endpoints, prose, allowed values, regex Validations, the order and membership of AuthenticationType.AllowedValues / Capabilities.SupportedAuthenticationTypes, and which grant each ConditionallyRequired entry names — are per connector. The specific catalog content is recorded behavior only; the model fixes only the shape.

Emulator (all six causes): the same shared placeholder descriptor is served for every ConnectionType, so per-connector DefaultValue members are absent, per-connector prose is replaced by the model's own documentation sentences, connector regex Validations are dropped in favour of a generic URL-format pattern, ConnectionOptions.API_VERSION loses AllowedValues/DefaultValue/DataOperationScopes/Required, connector-only ConnectionProperties are missing, CustomAuthenticationProperties and the CUSTOM authentication type are omitted, the AuthenticationType allowed-value list is served in the template's order rather than the connector's, and ConditionallyRequired grant types are reported as AUTHORIZATION_CODE regardless of the connector.

Cause 1 of 6 (fixture glue-catalog-describe-connection-type-04, step task#22): the Salesforce connector. AWS_MANAGED_CLIENT_APPLICATION_CLIENT_ID.DefaultValue (the AWS-managed connected-app client id) is missing and its prose is generic, AuthorizationCodeUrl.PropertyType/PropertyTypes are READ_ONLY where the connector makes them USER_INPUT, REFRESH_TOKEN.ConditionallyRequired names the wrong grant, and the connector's option catalog (SALESFORCE_ENVIRONMENT, TRANSFER_MODE, ALLOW_SKIP_COMPOUND_FIELDS, FAIL_ON_FIRST_ERROR, API_VERSION, INSTANCE_URL) is generic or absent.

Cause 2 of 6 (fixture glue-catalog-describe-connection-type-04, step task#23): the SalesforceCommerceCloud connector. TokenUrl.DefaultValue is missing and its connector-specific Validation regex is replaced by the generic URL pattern, Prompt.DefaultValue is missing with the wrong ConditionallyRequired grant, and the connector-only ORGANIZATION_ID / SHORT_CODE / SITE_ID / INSTANCE_URL properties and their validations are generic or absent.

Cause 3 of 6 (fixture glue-catalog-describe-connection-type-04, step task#24): the SalesforceMarketingCloud connector. TokenUrl Required/Phase/PropertyType/PropertyTypes are inverted (the connector makes it a required CONNECTION_CREATION USER_INPUT; the emulator serves an optional AUTHENTICATION READ_ONLY), its token-URL Validation is dropped, Prompt.DefaultValue is missing, and the connector-only SUBDOMAIN property is absent.

Cause 4 of 6 (fixture glue-catalog-describe-connection-type-04, step task#27): the SAP connector. AuthenticationType.AllowedValues and Capabilities.SupportedAuthenticationTypes are served in the template's order/membership instead of the connector's, CustomAuthenticationProperties (the connector's basic-auth credential properties) is missing entirely, and the connector-only CLIENT_NUMBER / LOGON_LANGUAGE / PORT_NUMBER / SERVICE_PATH / INSTANCE_URL properties and the PAGE_SIZE option are absent.

Cause 5 of 6 (fixture glue-catalog-describe-connection-type-04, step task#29): the ServiceNow connector. AuthenticationType.AllowedValues is ordered BASIC-then-OAUTH2 instead of the connector's order, the basic-auth USERNAME/PASSWORD prose is the generic model doc, AuthorizationCodeUrl/TokenUrl lose their AllowedValues, DefaultValue and Validations and have Phase/PropertyType/Required inverted, and the connector-only SUBDOMAIN property and INSTANCE_URL default are absent.

Cause 6 of 6 (fixture glue-catalog-describe-connection-type-04, step task#44): the WooCommerce connector. The connector's CUSTOM authentication type is reported as BASIC in both AuthenticationType.AllowedValues[0] and Capabilities.SupportedAuthenticationTypes[0], CustomAuthenticationProperties (consumer key and consumer secret) is missing entirely, SecretArn.DisplayName is the template's, and the API_VERSION / ENTITY_NAME / INSTANCE_URL catalogs lose their allowed values, defaults, scopes and validations.

Why: a client builds its CreateConnection request from this catalog. Against the emulator it never learns the connector's endpoints or defaults, never sees that a connector authenticates with CUSTOM credentials (so it cannot collect a consumer key/secret or a basic-auth credential at all), is told authentication types the connector does not offer, validates operator input against a generic URL regex the real service would reject, and drives OAuth2 conditional-requirement logic off the wrong grant type. Connections built against the emulator therefore cannot be built the same way against AWS.

Fix: the DescribeConnectionType handler's descriptor source — the per-connector connection-type catalog. It must key the whole Property catalog (defaults, prose, allowed values and their order, validations, phases/property types, conditional requirements, custom-auth properties, supported authentication types) off the requested ConnectionType instead of serving one shared template filled with the model's documentation strings.

Related open issues that look similar but do NOT carry these replay keys (the replay reports owned_by empty for every step listed here): 20261217T130719Z-glue-describeconnectiontype-serves-placeholder-property-metadata-for-every.md, 20261218T100139Z-glue-describeconnectiontype-placeholder-catalog-group-1-generic-property.md, 20261220T130758Z-glue-describeconnectiontype-placeholder-catalog-group-2-ten-more.md, 20261220T130758Z-glue-describeconnectiontype-placeholder-catalog-group-3-per-connector.md, 20261220T234318Z-glue-describeconnectiontype-answers-ten-more-connectors-with-one.md.

Traces: glue-catalog-describe-connection-type-04 steps task#22, task#23, task#24, task#27, task#29, task#44.

## Evidence
All six steps: DescribeConnectionType, expected 200 / actual 200, verdict mismatch — the status matches, the response body does not.

Cause 1 — glue-catalog-describe-connection-type-04#task#22 (Salesforce):
  $.AuthenticationConfiguration.OAuth2Properties.AWS_MANAGED_CLIENT_APPLICATION_CLIENT_ID.DefaultValue: missing (expected the AWS-managed connected-app client id, got None); .Description/.DisplayName replaced by model-doc text
  $.AuthenticationConfiguration.OAuth2Properties.AuthorizationCodeUrl.PropertyType / PropertyTypes[0]: 'USER_INPUT' -> 'READ_ONLY'
  $.AuthenticationConfiguration.OAuth2Properties.REFRESH_TOKEN.ConditionallyRequired[0].OAuth2GrantType: 'AUTHORIZATION_CODE' -> 'REFRESH_TOKEN'; .Description generic
  $.ConnectionOptions.{API_VERSION,TRANSFER_MODE,ALLOW_SKIP_COMPOUND_FIELDS,FAIL_ON_FIRST_ERROR}: allowed values/defaults/scopes/prose generic or missing
  $.ConnectionProperties.{SALESFORCE_ENVIRONMENT,INSTANCE_URL}: descriptions, documentation urls and validations generic

Cause 2 — #task#23 (SalesforceCommerceCloud): TokenUrl.DefaultValue missing; TokenUrl.Validations[0].Patterns[0] connector regex -> generic '^(https?)://...' and its Description 'Entry must be a valid Salesforce Commerce Cloud token url' -> 'Entry must be in valid url format'; Prompt.DefaultValue missing and Prompt/secret ConditionallyRequired grant 'CLIENT_CREDENTIALS' -> 'AUTHORIZATION_CODE'; ConnectionProperties.{ORGANIZATION_ID,SHORT_CODE,SITE_ID,INSTANCE_URL} generic/absent.

Cause 3 — #task#24 (SalesforceMarketingCloud): TokenUrl.Phase 'CONNECTION_CREATION' -> 'AUTHENTICATION'; TokenUrl.PropertyType/PropertyTypes[0] 'USER_INPUT' -> 'READ_ONLY'; TokenUrl.Required True -> False; TokenUrl.Validations[0] missing (connector token-URL regex); TokenUrl.Description generic; Prompt.DefaultValue missing; ConnectionProperties.SUBDOMAIN absent.

Cause 4 — #task#27 (SAP): AuthenticationType.AllowedValues[0]/[1] Value/DisplayName/Description served as BASIC,OAUTH2 instead of the connector's OAUTH2,CUSTOM; Capabilities.SupportedAuthenticationTypes[0]/[1] likewise; CustomAuthenticationProperties missing (expected basicAuthUsername/basicAuthPassword/basicAuthDisableSSO/customAuthenticationType Property entries); ConnectionProperties.{CLIENT_NUMBER,LOGON_LANGUAGE,PORT_NUMBER,SERVICE_PATH,INSTANCE_URL} and ConnectionOptions.PAGE_SIZE absent.

Cause 5 — #task#29 (ServiceNow): AuthenticationType.AllowedValues[0]/[1] ordered BASIC,OAUTH2 instead of OAUTH2,BASIC; BasicAuthenticationProperties.USERNAME/PASSWORD Description/DisplayName replaced by model-doc text; AuthorizationCodeUrl/TokenUrl AllowedValues, DefaultValue and Validations missing with Phase/PropertyType/Required inverted; ConnectionProperties.SUBDOMAIN absent and INSTANCE_URL.DefaultValue/Validations missing.

Cause 6 — #task#44 (WooCommerce): AuthenticationType.AllowedValues[0].{Value,DisplayName,Description} 'CUSTOM' -> 'BASIC'; Capabilities.SupportedAuthenticationTypes[0] 'CUSTOM' -> 'BASIC'; CustomAuthenticationProperties missing (expected consumerKey and consumerSecret Property entries); SecretArn.DisplayName 'AWS Secret' -> 'AWS Secret Manager ARN'; ConnectionOptions.API_VERSION.{AllowedValues,DataOperationScopes,DefaultValue,Required} missing/false and .Description generic; ENTITY_NAME.Validations[0] and INSTANCE_URL.Validations[0] missing.

## Steps to Reproduce
1. Replay fixture glue-catalog-describe-connection-type-04 against the emulator.
2. At steps task#22, task#23, task#24, task#27, task#29 and task#44, call DescribeConnectionType with the step's ConnectionType.
3. Diff each 200 response against the recorded descriptor: check AuthenticationType.AllowedValues and Capabilities.SupportedAuthenticationTypes for membership and order, check that CustomAuthenticationProperties is present for CUSTOM-auth connectors, check per-connector DefaultValue members and Validations regexes, and check that connector-only ConnectionProperties and the ConnectionOptions catalogs (API_VERSION, ENTITY_NAME and connector-specific options) are populated.
