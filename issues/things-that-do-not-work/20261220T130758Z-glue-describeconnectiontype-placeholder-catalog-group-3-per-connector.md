Issue-Source: trace-sweep-divergence
Issue-Trace: glue-catalog-describe-connection-type-01
Issue-Step: task#22
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: glue-catalog-describe-connection-type-01
Issue-Shape-Id: com.amazonaws.glue#AWSGlue
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ComputeEnvironmentConfigurations.SPARK.ConnectionOptions.dynamodb.input.tableName.Description
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ComputeEnvironmentConfigurations.SPARK.ConnectionOptions.dynamodb.input.tableName.DisplayName
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ComputeEnvironmentConfigurations.SPARK.ConnectionOptions.dynamodb.input.tableName.Order
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ComputeEnvironmentConfigurations.SPARK.ConnectionOptions.dynamodb.input.tableName.Required
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ComputeEnvironmentConfigurations.SPARK.ConnectionOptions.dynamodb.output.tableName.Description
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ComputeEnvironmentConfigurations.SPARK.ConnectionOptions.dynamodb.output.tableName.DisplayName
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ComputeEnvironmentConfigurations.SPARK.ConnectionOptions.dynamodb.output.tableName.Order
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ComputeEnvironmentConfigurations.SPARK.ConnectionOptions.dynamodb.output.tableName.Required
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ComputeEnvironmentConfigurations.SPARK.ConnectionOptions.dynamodb.splits.DefaultValue
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ComputeEnvironmentConfigurations.SPARK.ConnectionOptions.dynamodb.splits.Description
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ComputeEnvironmentConfigurations.SPARK.ConnectionOptions.dynamodb.splits.Order
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ComputeEnvironmentConfigurations.SPARK.ConnectionOptions.dynamodb.throughput.read.percent.Description
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ComputeEnvironmentConfigurations.SPARK.ConnectionOptions.dynamodb.throughput.read.percent.Order
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ComputeEnvironmentConfigurations.SPARK.ConnectionOptions.dynamodb.throughput.write.percent.Description
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ComputeEnvironmentConfigurations.SPARK.ConnectionOptions.dynamodb.throughput.write.percent.Order
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ComputeEnvironmentConfigurations.SPARK.ConnectionOptions.dynamodb.use.dataframe.AllowedValues[*].DisplayName
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ComputeEnvironmentConfigurations.SPARK.ConnectionOptions.dynamodb.use.dataframe.AllowedValues[*].Value
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ComputeEnvironmentConfigurations.SPARK.ConnectionOptions.dynamodb.use.dataframe.DataOperationScopes[*]
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ComputeEnvironmentConfigurations.SPARK.ConnectionOptions.dynamodb.use.dataframe.DataType
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ComputeEnvironmentConfigurations.SPARK.ConnectionOptions.dynamodb.use.dataframe.Description
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ComputeEnvironmentConfigurations.SPARK.ConnectionOptions.dynamodb.use.dataframe.DisplayName
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ComputeEnvironmentConfigurations.SPARK.ConnectionOptions.dynamodb.use.dataframe.Order
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionOptions.REGION.DataOperationScopes
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionOptions.REGION.Description
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionOptions.REGION.Validations[*]
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.AuthenticationConfiguration.CustomAuthenticationProperties.apiToken.DisplayName
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.AuthenticationConfiguration.CustomAuthenticationProperties.apiToken.PropertyTypes[*]
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.AuthenticationConfiguration.OAuth2Properties.AuthorizationCodeUrl.AllowedValues[*].Value
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.AuthenticationConfiguration.CustomAuthenticationProperties
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.AuthenticationConfiguration.CustomAuthenticationProperties.apiKey.Description
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.AuthenticationConfiguration.CustomAuthenticationProperties.apiKey.DisplayName
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.AuthenticationConfiguration.CustomAuthenticationProperties.apiKey.PropertyTypes[*]
Issue-Related: 20261217T130719Z-glue-describeconnectiontype-refuses-known-connection-types-with-invalidinputexception.md
Issue-Related: 20261217T130719Z-glue-describeconnectiontype-serves-placeholder-property-metadata-for-every.md
Issue-Related: 20261218T100139Z-glue-describeconnectiontype-placeholder-catalog-group-1-generic-property.md
Issue-Related: 20261220T130758Z-glue-describeconnectiontype-placeholder-catalog-group-2-ten-more.md
Issue-Finder-Service: com.amazonaws.glue#AWSGlue
Issue-Trace-Services: com.amazonaws.glue#AWSGlue
Issue-Commit: 00fb711f8664a0cc5a8656bee508ae5a3e42624a

# Glue DescribeConnectionType placeholder catalog group 3: per-connector options, defaults and compute surfaces lost

> _Note: this issue was identified against the code base at commit `00fb711f8664a0cc5a8656bee508ae5a3e42624a`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeConnectionType

## Description
Ten further net-new DescribeConnectionType clusters, one per connector type, all expected 200 / actual 200 with large body divergences, sharing the same fault as the other groups: one generic property template is served for every ConnectionType instead of that connector's own catalog.

AWS (all ten causes): Smithy - DescribeConnectionType takes a @required ConnectionType (NameString, @length 1..255) and returns ConnectionType, Description, Capabilities, ConnectionProperties / ConnectionOptions / PhysicalConnectionRequirements / AthenaConnectionProperties / PythonConnectionProperties / SparkConnectionProperties (PropertiesMap), AuthenticationConfiguration (AuthConfiguration), ComputeEnvironmentConfigurations and RestConfiguration. Each map entry is a full Property (DataType, Description, DisplayName, Name, Order, Phase, PropertyType/PropertyTypes, Required, AllowedValues, DefaultValue, DataOperationScopes, ConditionallyRequired, Validations). The per-connector content is recorded behavior only: the recordings show AWS answers each ConnectionType with its own property set, prose, enumerated values, defaults and REGEX validations, the AuthenticationType values that connector really supports, and only the compute-environment maps it supports. Shared wording is fixed too: SecretArn.DisplayName 'AWS Secret Manager ARN' with Order 3 and the validation description without a trailing period, and the OAuth2 read-only members carrying Phase AUTHENTICATION / PropertyType READ_ONLY.

Emulator (all ten causes): HTTP 200 with the shared template. AllowedValues, DefaultValue, DataOperationScopes, Validations, Order and whole connector-specific members are absent; present values are boilerplate (API_VERSION "The version of the data source's API the entity is read through.", ENTITY_NAME 'Select your datastore entity', AuthorizationCodeUrl's generic grant sentence, Scope's generic scopes sentence); Required is inverted to false, Phase/PropertyType are inverted to CONNECTION_CREATION/USER_INPUT, secret members carry an extra PropertyTypes entry 'SECRET_OR_USER_INPUT', SecretArn is 'AWS Secret' with 'Entry must be in IAM ARN format.' and no Order, and AuthenticationType sometimes names an authentication type the connector does not have.

Cause 1 of 10 - glue-catalog-describe-connection-type-01#task#22 (a key-value store with Athena federation): AthenaConnectionProperties, PythonConnectionProperties and SparkConnectionProperties missing; Capabilities.SupportedComputeEnvironments[1] 'ATHENA', SupportsCatalogFederation and SupportsServiceManagedAuthorization diverge or are missing; ComputeEnvironmentConfigurations.ATHENA missing and the SPARK entry's per-table/throughput/split ConnectionOptions absent; the REGION option's Description/DataOperationScopes/Validations missing.
Cause 2 of 10 - glue-catalog-describe-connection-type-01#task#23 (a CUSTOM-auth observability connector): its api-token member's DisplayName diverges ('Api Token' served as 'API Token') and carries the extra 'SECRET_OR_USER_INPUT' PropertyTypes entry; API_VERSION AllowedValues/DataOperationScopes/DefaultValue missing with Required inverted; ENTITY_NAME Validations[0] missing; ROLE_ARN Description/DisplayName replaced by the template's.
Cause 3 of 10 - glue-catalog-describe-connection-type-01#task#24 (an OAUTH2 ads connector): the per-API-version AuthorizationCodeUrl AllowedValues descriptions diverge ('... auth code URL.' served as '... authorization code URL.'); Scope.DefaultValue diverges (AWS records the connector's full scope list, the emulator serves a single scope); AccessType missing; the connector's developer-token/instance-URL properties missing.
Cause 4 of 10 - glue-catalog-describe-connection-type-01#task#25 (a second OAUTH2 social connector): AuthorizationCodeUrl.AllowedValues[1..4] missing - the emulator serves only one API-version entry and its [0] Description/DisplayName/Value are the wrong version; TokenUrl likewise collapsed.
Cause 5 of 10 - glue-catalog-describe-connection-type-01#task#26 (a CUSTOM-auth support connector): AuthenticationType.AllowedValues[0] served as BASIC where AWS records CUSTOM (Description/DisplayName/Value all diverge) and Capabilities.SupportedAuthenticationTypes[0] follows it; CustomAuthenticationProperties missing entirely (AWS serves the connector's api-key member as SECRET, Required true); SecretArn.Order missing and its validation description carries a trailing period; API_VERSION AllowedValues/DataOperationScopes/DefaultValue missing.
Cause 6 of 10 - glue-catalog-describe-connection-type-01#task#27 (a CUSTOM-auth CRM connector): the api-key member's Description and DisplayName diverge and its api-secret-key sibling is missing entirely; 'Custom Authentication' served as 'CUSTOM Authentication'; SecretArn.Order missing; API_VERSION and ENTITY_NAME as above.
Cause 7 of 10 - glue-catalog-describe-connection-type-01#task#28 (an OAUTH2 ads platform): AuthorizationCodeUrl Description/Phase/PropertyType/PropertyTypes[0] replaced by the template's; AccessType, REFRESH_TOKEN and USER_MANAGED_CLIENT_APPLICATION_CLIENT_SECRET conditions missing; the connector's developer-token and manager-id ConnectionProperties missing.
Cause 8 of 10 - glue-catalog-describe-connection-type-01#task#29 (an OAUTH2 analytics connector): same OAuth2 template shape - AuthorizationCodeUrl.DefaultValue, Scope.DefaultValue, ACCESS_TOKEN/REFRESH_TOKEN/Prompt and the user-managed client secret conditions all missing or boilerplate; SecretArn.DisplayName/Required diverge.
Cause 9 of 10 - glue-catalog-describe-connection-type-01#task#30 (a CUSTOM-auth object store): AthenaConnectionProperties, PythonConnectionProperties and SparkConnectionProperties missing; CustomAuthenticationProperties missing; AuthenticationType AllowedValues Description/DisplayName/Value diverge; Capabilities.SupportedAuthenticationTypes[0], SupportedComputeEnvironments[0], Categories[0], Vendor and DocumentationUrl diverge.
Cause 10 of 10 - glue-catalog-describe-connection-type-01#task#31 (an OAUTH2 search-console connector): AuthorizationCodeUrl.DefaultValue missing and its Description/Phase/PropertyType inverted; Scope.Description boilerplate; USER_MANAGED_CLIENT_APPLICATION_CLIENT_SECRET ConditionallyRequired/Description/DisplayName diverge; API_VERSION and ENTITY_NAME stripped of AllowedValues/DefaultValue/Validations.

Why: clients drive connection creation from this call. With one shared template every connector appears to need the same handful of optional, non-validated properties: required inputs are reported optional, secret inputs are missing or mistyped, the enumerated API versions and auth URLs a user must pick from are gone, and the Athena/Spark/Python compute surfaces are absent - so a generated CreateConnection payload is rejected by real AWS and a console form built from the emulator is wrong for every one of these connectors.

Fix: the DescribeConnectionType handler and the static connection-type catalog in the glue service crate - a real per-ConnectionType entry per connector, plus the shared-member wording and flags (SecretArn DisplayName/Order/validation description, AUTHENTICATION/READ_ONLY on the OAuth2 read-only members, no extra 'SECRET_OR_USER_INPUT' PropertyTypes entry, AuthenticationType values the connector actually supports).

Traces: representative glue-catalog-describe-connection-type-01#task#22; the other nine causes are listed in trace_ids. All ten came back with an empty owned_by and an empty stub_path. Related open issues that describe the family but own none of these keys: 20261218T100139Z-glue-describeconnectiontype-placeholder-catalog-group-1-generic-property.md, 20261217T130719Z-glue-describeconnectiontype-serves-placeholder-property-metadata-for-every.md, 20261217T143916Z-glue-describeconnectiontype-returns-a-generic-property-catalog-instead-of.md.

## Evidence
Replay of simparity-wire-aws-v1 against the emulator built from this checkout. Ten clusters, verdict mismatch, expected 200 / actual 200. Representative diffs:

- task#22: $.AthenaConnectionProperties missing (expected the connector's spill_bucket/spill_prefix/spill_kms_key_id/disable_spill_encryption properties, got None); $.Capabilities.SupportedComputeEnvironments[1] missing ('ATHENA'); $.ComputeEnvironmentConfigurations.ATHENA missing; $.ComputeEnvironmentConfigurations.SPARK.ConnectionOptions.* (the connector's table/throughput/splits options) missing; $.ConnectionOptions.REGION.DataOperationScopes / .Validations[0] missing.
- task#23: $.AuthenticationConfiguration.CustomAuthenticationProperties.apiToken.DisplayName value_mismatch ('Api Token' vs 'API Token'); .PropertyTypes[1] extra (expected None, got 'SECRET_OR_USER_INPUT'); $.ConnectionOptions.API_VERSION.AllowedValues / .DataOperationScopes / .DefaultValue missing; .Required value_mismatch (True vs False); $.ConnectionOptions.ENTITY_NAME.Validations[0] missing.
- task#24 / task#25: $.AuthenticationConfiguration.OAuth2Properties.AuthorizationCodeUrl.AllowedValues[n].Description value_mismatch ('<connector> v<version> auth code URL.' vs '<connector> v<version> authorization code URL.'); .AllowedValues[1..4] missing where AWS enumerates one entry per supported API version; .Scope.DefaultValue value_mismatch (the connector's full scope list vs a single scope).
- task#26: $.AuthenticationConfiguration.AuthenticationType.AllowedValues[0].Value value_mismatch ('CUSTOM' vs 'BASIC'); $.Capabilities.SupportedAuthenticationTypes[0] diverges; $.AuthenticationConfiguration.CustomAuthenticationProperties missing (expected the connector's SECRET api-key Property, Required true); $.AuthenticationConfiguration.SecretArn.Order missing (expected 3); .Validations[0].Description value_mismatch ('Entry must be in IAM ARN format' vs 'Entry must be in IAM ARN format.').
- task#27: $.AuthenticationConfiguration.CustomAuthenticationProperties.apiKey.Description/.DisplayName value_mismatch; .apiSecretKey missing entirely.
- task#30: $.AthenaConnectionProperties / $.PythonConnectionProperties / $.SparkConnectionProperties missing; $.AuthenticationConfiguration.CustomAuthenticationProperties missing; $.Categories[0], $.Vendor, $.DocumentationUrl diverge.

The connector names, versions, URLs and scope strings in the recordings fill the template; the requirement is that each ConnectionType is answered with its own catalog and AWS's fixed shared wording.

## Steps to Reproduce
1. Build and boot the emulator from this checkout.
2. Call glue DescribeConnectionType for each of the ten connector types exercised by glue-catalog-describe-connection-type-01 steps task#22, task#23, task#24, task#25, task#26, task#27, task#28, task#29, task#30 and task#31.
3. Each answers HTTP 200 with the shared template rather than the connector's catalog: no AllowedValues/DefaultValue/DataOperationScopes/Validations, no CustomAuthenticationProperties, no Athena/Python/Spark property maps, Required reported false, SecretArn shown as 'AWS Secret' with no Order.
4. Equivalent replay: replay_wire_corpus and inspect glue-catalog-describe-connection-type-01#task#22 plus the nine steps listed in trace_ids.
