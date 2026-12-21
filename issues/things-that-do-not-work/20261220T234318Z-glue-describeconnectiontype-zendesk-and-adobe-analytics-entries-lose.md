Issue-Source: trace-sweep-divergence
Issue-Trace: glue-catalog-describe-connection-type-04
Issue-Step: task#47
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: glue-catalog-describe-connection-type-04 glue-connection-type-catalog
Issue-Shape-Id: com.amazonaws.glue#AWSGlue
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.Capabilities
Issue-Related: 20261217T130719Z-glue-describeconnectiontype-refuses-known-connection-types-with-invalidinputexception.md
Issue-Related: 20261217T130719Z-glue-describeconnectiontype-serves-placeholder-property-metadata-for-every.md
Issue-Related: 20261218T100139Z-glue-describeconnectiontype-placeholder-catalog-group-1-generic-property.md
Issue-Related: 20261220T130758Z-glue-describeconnectiontype-placeholder-catalog-group-2-ten-more.md
Issue-Related: 20261220T234318Z-glue-describeconnectiontype-answers-ten-more-connectors-with-one.md
Issue-Finder-Service: com.amazonaws.glue#AWSGlue
Issue-Trace-Services: com.amazonaws.glue#AWSGlue
Issue-Commit: 88057c3d61c5112200b5aa45ae690213a4982cc3

# Glue DescribeConnectionType Zendesk and Adobe Analytics entries lose their OAuth2 catalog

> _Note: this issue was identified against the code base at commit `88057c3d61c5112200b5aa45ae690213a4982cc3`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeConnectionType

## Description
Two further net-new DescribeConnectionType clusters, both expected 200 / actual 200 with a diverging body. Shared fault: for these two SaaS connectors the emulator answers the generic connection-type template instead of the connector's catalog entry, and in the second case the divergence is whole-map (AuthenticationConfiguration, Capabilities, ConnectionOptions, ConnectionProperties and PhysicalConnectionRequirements all differ as a unit).

AWS: Smithy - DescribeConnectionType(@required ConnectionType: NameString @length 1..255) returns ConnectionType, Description, Capabilities, ConnectionProperties, ConnectionOptions, AuthenticationConfiguration (AuthConfiguration), ComputeEnvironmentConfigurations, PhysicalConnectionRequirements, AthenaConnectionProperties, PythonConnectionProperties, SparkConnectionProperties, RestConfiguration. The per-connector content of those maps is recorded behavior only: each recording shows AWS answering 200 with that connector's own AuthenticationType AllowedValues and DefaultValue, its own OAuth2Properties (AuthorizationCodeUrl/TokenUrl with the provider's URLs as AllowedValues and DefaultValue, Phase AUTHENTICATION, PropertyType READ_ONLY where applicable, connector-specific Scope DefaultValue and prose, ConditionallyRequired clauses on USER_MANAGED_CLIENT_APPLICATION_CLIENT_SECRET / UserManagedClientApplicationClientId / ACCESS_TOKEN / REFRESH_TOKEN / AuthorizationCode), its own ConnectionOptions (API_VERSION with AllowedValues/DefaultValue/DataOperationScopes, ENTITY_NAME with its scopes and validations) and its own ConnectionProperties (SUBDOMAIN, INSTANCE_URL, ROLE_ARN with the connector's Order/Required/REGEX validation).

Emulator: HTTP 200 with the generic template. The connector's AllowedValues, DefaultValue, ConditionallyRequired and Validations are absent or replaced by the emulator's own wording, AuthenticationType is reported with the emulator's fixed BASIC-then-OAUTH2 list and no DefaultValue, OAuth2 Phase/PropertyType are inverted, and extra PropertyTypes entries AWS does not emit appear.

Why: a client that reads DescribeConnectionType to learn which OAuth2 fields it must collect, which grant types are allowed, which authorization/token URLs are valid and which API version to pin gets the wrong answer: it will prompt for fields AWS marks READ_ONLY, omit conditionally required secrets, and accept URLs the connector's REGEX validation rejects - so the CreateConnection that follows is refused or the connection never authenticates.

Fix: the glue service crate's DescribeConnectionType handler and its connection-type catalog - these two ConnectionType entries must be served from per-connector catalog data (AuthenticationConfiguration, Capabilities, ConnectionOptions, ConnectionProperties, PhysicalConnectionRequirements) rather than from the shared template.

Cause 1 of 2 - glue-catalog-describe-connection-type-04#task#47: a Zendesk style connector. AuthenticationType.AllowedValues[0] is reported as BASIC ('BASIC'/'BASIC Authentication') with an extra AllowedValues[1] for OAUTH2, where AWS reports OAUTH2 as the single allowed value plus DefaultValue 'OAUTH2' (which is missing); Capabilities.SupportedAuthenticationTypes[0] diverges; AuthorizationCodeUrl and TokenUrl lose their DefaultValue and carry the generic description with Phase CONNECTION_CREATION instead of AUTHENTICATION; Scope.DefaultValue is 'read' instead of the connector's 'read write' and Scope.Description is generic; USER_MANAGED_CLIENT_APPLICATION_CLIENT_SECRET and UserManagedClientApplicationClientId lose ConditionallyRequired and are re-described/re-titled; ConnectionOptions.API_VERSION (AllowedValues, DefaultValue, DataOperationScopes, Required) is absent; ConnectionProperties.SUBDOMAIN loses Order/Phase/Validations and INSTANCE_URL is absent.

Cause 2 of 2 - glue-connection-type-catalog#task#2: an Adobe Analytics style connector, where the divergence is reported at map granularity - $.AuthenticationConfiguration, $.Capabilities, $.ConnectionOptions, $.ConnectionProperties and $.PhysicalConnectionRequirements all differ wholesale from the recorded catalog entry (AWS returns AuthConfiguration with AuthenticationType AllowedValues [OAUTH2] and OAuth2Properties whose AuthorizationCodeUrl DefaultValue is the provider's IMS authorize endpoint with Phase AUTHENTICATION / PropertyType READ_ONLY, an AuthorizationCode property with its ConditionallyRequired clause, and a Scope DefaultValue listing the connector's scopes).

Traces: glue-catalog-describe-connection-type-04#task#47 and glue-connection-type-catalog#task#2; both report owned_by empty and stub_path empty, so no open issue carries these replay keys. The open Glue placeholder-catalog issues (20261218T100139Z-glue-describeconnectiontype-placeholder-catalog-group-1/2/3, 20261220T130758Z-glue-describeconnectiontype-placeholder-catalog-group-2/3/4 and 20261217T130719Z-glue-describeconnectiontype-serves-placeholder-property-metadata-for-every.md) cover other connector groups and do not own these two.

## Evidence
Replay of simparity-wire-aws-v1 against the emulator built from this checkout. Two clusters, verdict mismatch, both expected HTTP 200 / actual HTTP 200.

glue-catalog-describe-connection-type-04#task#47 (divergence_key service=glue|DescribeConnectionType|status=200->200|keys=$.AuthenticationConfiguration...):
- $.AuthenticationConfiguration.AuthenticationType.AllowedValues[0].Value: value_mismatch (expected 'OAUTH2', got 'BASIC'); AllowedValues[0].DisplayName/Description likewise; AllowedValues[1]: extra (expected None, got {'Description': 'OAUTH2 Authentication', 'Value': 'OAUTH2', 'DisplayName': 'OAUTH2'}); AuthenticationType.DefaultValue: missing (expected 'OAUTH2', got None).
- $.AuthenticationConfiguration.OAuth2Properties.AuthorizationCodeUrl.Description: value_mismatch (expected the connector's 'Select an authentication code URL to access <provider> Production (default option).', got "The URL of the provider's authorization server the user is sent to, to issue an authorization code for the AUTHORIZATION_CODE grant."); .Phase: value_mismatch (expected 'AUTHENTICATION', got 'CONNECTION_CREATION'); .DefaultValue missing.
- $.AuthenticationConfiguration.OAuth2Properties.Scope.DefaultValue: value_mismatch (expected 'read write', got 'read'); Scope.Description: value_mismatch (expected the connector's phase prose, got 'The scopes the access token is requested with, as the provider names them.').
- $.AuthenticationConfiguration.OAuth2Properties.USER_MANAGED_CLIENT_APPLICATION_CLIENT_SECRET.ConditionallyRequired: missing (expected [{'UseAWSManagedClientApplication': 'false', 'OAuth2GrantType': 'AUTHORIZATION_CODE'}], got None).
- $.ConnectionOptions.API_VERSION.AllowedValues/.DefaultValue/.DataOperationScopes/.Required, $.ConnectionProperties.INSTANCE_URL, $.ConnectionProperties.SUBDOMAIN.Order/.Phase/.Validations[0]: missing.

glue-connection-type-catalog#task#2 (divergence_key service=glue|DescribeConnectionType|status=200->200|keys=$.AuthenticationConfiguration,$.Capabilities,$.ConnectionOptions,$.ConnectionProperties,$.PhysicalConnectionRequirements):
- $.AuthenticationConfiguration: value_mismatch - expected the recorded AuthConfiguration (AuthenticationType AllowedValues [{OAUTH2}], OAuth2Properties.AuthorizationCodeUrl with the provider's authorize-endpoint DefaultValue, Phase AUTHENTICATION, PropertyType READ_ONLY; AuthorizationCode with ConditionallyRequired [{OAuth2GrantType: AUTHORIZATION_CODE, ACCESS_TOKEN: None, REFRESH_TOKEN: None}]; Scope with the connector's DefaultValue), got the generic template.
- $.Capabilities, $.ConnectionOptions, $.ConnectionProperties, $.PhysicalConnectionRequirements: value_mismatch against the recorded catalog entry.

The provider URLs, scope strings and API versions quoted are catalog values carried by the recordings; the requirement is that the response is built from the named ConnectionType's own catalog entry.

## Steps to Reproduce
1. Build and boot the emulator from this checkout.
2. Call glue DescribeConnectionType for the connector types exercised by glue-catalog-describe-connection-type-04 step task#47 and glue-connection-type-catalog step task#2.
3. Both answer HTTP 200 with the generic connection-type template: AuthenticationType AllowedValues/DefaultValue wrong, OAuth2Properties generic (Phase/PropertyType inverted, no connector DefaultValue/AllowedValues/ConditionallyRequired/Validations), ConnectionOptions.API_VERSION and ConnectionProperties.INSTANCE_URL absent.
4. Equivalent replay: replay_wire_corpus and inspect glue-catalog-describe-connection-type-04#task#47 and glue-connection-type-catalog#task#2.
