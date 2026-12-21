Issue-Source: trace-sweep-divergence
Issue-Trace: glue-catalog-describe-connection-type-01
Issue-Step: task#55
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: glue-catalog-describe-connection-type-01 glue-catalog-describe-connection-type-04
Issue-Shape-Id: com.amazonaws.glue#AWSGlue
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ComputeEnvironmentConfigurations.SPARK.ConnectionOptions.query.Required
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.SUBDOMAIN.Description
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.SUBDOMAIN.DisplayName
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.SUBDOMAIN.Order
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.SUBDOMAIN.Phase
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.SUBDOMAIN.Validations[*]
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.PARDOT_BUSINESS_UNIT_ID.Description
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.PARDOT_BUSINESS_UNIT_ID.DisplayName
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.PARDOT_BUSINESS_UNIT_ID.Order
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.PARDOT_BUSINESS_UNIT_ID.Validations[*]
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.AuthenticationConfiguration.OAuth2Properties.TokenUrl.AllowedValues[*].Value
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.INSTANCE_URL.DefaultValue
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.SUBDOMAIN
Issue-Related: 20261217T130719Z-glue-describeconnectiontype-refuses-known-connection-types-with-invalidinputexception.md
Issue-Related: 20261217T130719Z-glue-describeconnectiontype-serves-placeholder-property-metadata-for-every.md
Issue-Related: 20261218T100139Z-glue-describeconnectiontype-placeholder-catalog-group-2-generic-property.md
Issue-Related: 20261218T100139Z-glue-describeconnectiontype-placeholder-catalog-group-3-generic-property.md
Issue-Related: 20261220T130758Z-glue-describeconnectiontype-placeholder-catalog-group-2-ten-more.md
Issue-Related: 20261220T130758Z-glue-describeconnectiontype-placeholder-catalog-group-3-per-connector.md
Issue-Related: 20261220T130758Z-glue-describeconnectiontype-placeholder-catalog-group-4-oauth2-url.md
Issue-Finder-Service: com.amazonaws.glue#AWSGlue
Issue-Trace-Services: com.amazonaws.glue#AWSGlue
Issue-Commit: 88057c3d61c5112200b5aa45ae690213a4982cc3

# Glue DescribeConnectionType answers ten more connectors with one shared placeholder template

> _Note: this issue was identified against the code base at commit `88057c3d61c5112200b5aa45ae690213a4982cc3`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeConnectionType

## Description
Ten net-new DescribeConnectionType clusters, every one expected 200 / actual 200 with a diverging body. The shared fault: the emulator does not hold a per-connector catalog. It answers EVERY ConnectionType with one generic template - generic property Descriptions/DisplayNames, no per-connector Validations, no per-connector DefaultValue/AllowedValues, no AthenaConnectionProperties or PythonConnectionProperties map, and a ComputeEnvironmentConfigurations.SPARK entry that is missing its __type, its Name/Description and its connector-specific ConnectionOptions - so each connector's real metadata is lost in the same way.

AWS: Smithy - DescribeConnectionType takes a @required ConnectionType (NameString, @length 1..255) and returns ConnectionType, Description, Capabilities, ConnectionProperties (PropertiesMap), ConnectionOptions (PropertiesMap), AuthenticationConfiguration (AuthConfiguration), ComputeEnvironmentConfigurations (ComputeEnvironmentConfigurationMap), PhysicalConnectionRequirements (PropertiesMap), AthenaConnectionProperties, PythonConnectionProperties, SparkConnectionProperties and RestConfiguration; errors AccessDeniedException / InvalidInputException / ValidationException / InternalServiceException. The CONTENT of those maps is a per-connector catalog the service owns and the model does not enumerate, so it is recorded behavior only: each recording shows AWS answering 200 with that connector's own property set - each Property carrying its own __type, Name, Description, DisplayName, DataType, Order, Phase, PropertyType/PropertyTypes, Required/ConditionallyRequired, DefaultValue, AllowedValues and Validations (REGEX patterns with their own Description), plus the connector's AthenaConnectionProperties / PythonConnectionProperties maps and a fully populated ComputeEnvironmentConfigurations.SPARK entry.

Emulator: HTTP 200 with the right top-level envelope but a generic body for every connector. Across all ten clusters the same classes of diff recur: AthenaConnectionProperties and PythonConnectionProperties are absent ('missing'); ComputeEnvironmentConfigurations.ATHENA is absent; ComputeEnvironmentConfigurations.SPARK.__type / .Name / .Description are absent and its ConnectionOptions are the generic set rather than the connector's (dbtable, query, table, db, dbSchema, staging_fs_url, pre_actions/post_actions, truncate, create_table_script ... are missing or re-described); ConnectionProperties.HOST/PORT/DATABASE/ROLE_ARN carry the emulator's own Description and DocumentationUrl and no Order and no Validations[0]; ConnectionProperties.JDBC_PARAMS, ENFORCE_SSL, CATALOG_CASING_FILTER and Capabilities.SupportsCatalogFederation are absent; AuthenticationConfiguration.BasicAuthenticationProperties.USERNAME/PASSWORD carry the generic 'The username to connect to the data source.' / 'The password to connect to the data source.' with no Order and the wrong Required; AuthenticationConfiguration.SecretArn has no Order and its Validations[0].Description is 'Entry must be in IAM ARN format.' where AWS writes it without the trailing period; and the OAuth2Properties block is the generic one (generic TokenUrl/AuthorizationCodeUrl/Scope/Prompt text, wrong Phase and PropertyType, no connector AllowedValues/DefaultValue and no ConditionallyRequired).

Why: DescribeConnectionType is the API a console or a connector-aware client calls to discover what it must collect before CreateConnection. A client driven by the emulator's answer prompts for the wrong fields, skips connector-required fields (because Required/ConditionallyRequired are wrong), applies no connector validation (Validations are absent), and never discovers the Athena/Python/Spark surfaces at all - so a connection it then builds is rejected or silently misconfigured. Anything that renders Description/DisplayName shows wording AWS never emits.

Fix: the glue service crate's DescribeConnectionType handler and the connection-type catalog it reads - the per-connector catalog data (properties, options, validations, defaults, allowed values, compute-environment configurations, Athena/Python property maps) must be stored per ConnectionType rather than synthesized from one shared template.

Cause 1 of 10 - glue-catalog-describe-connection-type-01#task#55: a JDBC-family connector that federates to Athena. AthenaConnectionProperties missing entirely (AWS returns spill_prefix, spill_kms_key_id, database_version, default_scale, disable_spill_encryption, ...), PythonConnectionProperties missing, ComputeEnvironmentConfigurations.ATHENA missing, Capabilities.SupportsCatalogFederation and Capabilities.SupportedComputeEnvironments[1] missing, ConnectionProperties.JDBC_PARAMS / ENFORCE_SSL / CATALOG_CASING_FILTER missing, and HOST/PORT/DATABASE re-described with no Order and no Validations.

Cause 2 of 10 - glue-catalog-describe-connection-type-04#task#24: a Salesforce Marketing Cloud style SaaS connector. OAuth2Properties.TokenUrl.Description is the generic "The URL of the provider's authentication server, where a token is obtained." instead of the connector's own text, its Phase is AUTHENTICATION instead of CONNECTION_CREATION, PropertyType/PropertyTypes[0] READ_ONLY instead of USER_INPUT, Required false instead of true, and its REGEX Validations[0] is absent; Prompt loses its ConditionallyRequired and DefaultValue and has Phase/PropertyType inverted; ConnectionOptions.API_VERSION (AllowedValues, DefaultValue, DataOperationScopes, Required) and ConnectionProperties.INSTANCE_URL are absent.

Cause 3 of 10 - glue-catalog-describe-connection-type-04#task#25: a Salesforce Pardot style connector. AuthorizationCodeUrl.AllowedValues DisplayName/Description are the emulator's ('https://login.salesforce.com/...' as the DisplayName) rather than the connector's ('Production'/'Sandbox' with their own Descriptions), AuthorizationCodeUrl.Phase is CONNECTION_CREATION instead of AUTHENTICATION, Scope.DefaultValue drops a scope from the connector's list, Scope.Description is the generic one, PARDOT_BUSINESS_UNIT_ID and INSTANCE_URL properties are absent.

Cause 4 of 10 - glue-catalog-describe-connection-type-04#task#26: another JDBC-family connector - AthenaConnectionProperties and PythonConnectionProperties missing, ComputeEnvironmentConfigurations.ATHENA missing, SPARK entry missing __type/Name/Description and its ConnectionPropertiesRequiredOverrides / ConnectionPropertyNameOverrides.url / ConnectionOptions.table, JDBC_PARAMS and CATALOG_CASING_FILTER absent.

Cause 5 of 10 - glue-catalog-describe-connection-type-04#task#29: a ServiceNow style connector. AuthenticationType.AllowedValues are returned in the emulator's own order and wording (BASIC first, 'BASIC Authentication') instead of the connector's (OAUTH2 first), BasicAuthenticationProperties USERNAME/PASSWORD carry generic Description/DisplayName instead of 'ServiceNow Username'/'ServiceNow Password', AuthorizationCodeUrl/TokenUrl text, Phase and PropertyType are generic, INSTANCE_URL loses its DefaultValue and Validations, SUBDOMAIN absent.

Cause 6 of 10 - glue-catalog-describe-connection-type-04#task#30: a Slack style connector. Scope.DefaultValue is 'channels:read users:read' instead of the connector's full scope list, Scope/AuthorizationCodeUrl Descriptions are generic, AuthorizationCodeUrl.Phase wrong, USER_MANAGED_CLIENT_APPLICATION_CLIENT_SECRET loses ConditionallyRequired, is re-described, re-titled and carries an extra PropertyTypes[1] 'SECRET_OR_USER_INPUT' AWS does not emit, ROLE_ARN re-described with the wrong Order/Required/Validations.

Cause 7 of 10 - glue-catalog-describe-connection-type-04#task#35: a JDBC-family connector with Athena federation - same missing AthenaConnectionProperties / PythonConnectionProperties / ATHENA compute environment, SPARK ConnectionOptions dbtable/query re-described and missing Format/Order/Required, ENFORCE_SSL and JDBC_PARAMS absent.

Cause 8 of 10 - glue-catalog-describe-connection-type-04#task#38: likewise - AthenaConnectionProperties / PythonConnectionProperties / ATHENA absent, SPARK entry missing __type/Name/Description plus ConnectionPropertyExclusions and ConnectionPropertyNameOverrides.url, HOST/PORT/DATABASE re-described with no Order/Validations.

Cause 9 of 10 - glue-catalog-describe-connection-type-04#task#39: a Teradata Vantage style connector. AuthenticationType.AllowedValues[0] is 'BASIC'/'BASIC Authentication' instead of 'Basic'/'Basic Authentication', USERNAME/PASSWORD are generic, lose Order and are Required=true where AWS reports false, SecretArn.Order missing and its validation Description carries a trailing period AWS omits, and the whole connector-specific SPARK ConnectionOptions set (create_table_script, pre_actions, post_actions, truncate, staging_fs_url, partition_size_in_mb, clean_staging_s3_dir) is absent.

Cause 10 of 10 - glue-catalog-describe-connection-type-04#task#43: a warehouse connector whose AthenaConnectionProperties (spill_prefix, spill_kms_key_id, export_bucket with its REGEX validation, disable_spill_encryption) are absent, along with PythonConnectionProperties, ComputeEnvironmentConfigurations.ATHENA, Capabilities.SupportsCatalogFederation and the SPARK ConnectionOptions db/dbSchema/table/staging_fs_url and ConnectionPropertyNameOverrides db/host/port.

Traces: the ten fixture#step bindings listed above; all ten report owned_by empty and stub_path empty, so no open issue carries these replay keys. Open Glue issues that describe the same class of fault for OTHER connector groups - 20261218T100139Z-glue-describeconnectiontype-placeholder-catalog-group-1-generic-property.md, ...group-2..., ...group-3..., 20261220T130758Z-glue-describeconnectiontype-placeholder-catalog-group-2-ten-more.md, ...group-3-per-connector.md, ...group-4-oauth2-url.md and 20261217T130719Z-glue-describeconnectiontype-serves-placeholder-property-metadata-for-every.md - do not own these keys.

## Evidence
Replay of simparity-wire-aws-v1 against the emulator built from this checkout. Ten clusters, verdict mismatch, every one expected HTTP 200 / actual HTTP 200 with diverging body keys (each cluster's divergence_key is service=glue|DescribeConnectionType|status=200->200|keys=...). Representative diffs, quoted from the replay output:

- $.AthenaConnectionProperties: missing (expected the connector's Athena property map - spill_prefix, spill_kms_key_id, database_version, default_scale, disable_spill_encryption, export_bucket ... each a Property with __type/Name/DisplayName/Description/Order/Phase/PropertyType/PropertyTypes/Required/Validations - got None).
- $.PythonConnectionProperties: missing.
- $.ComputeEnvironmentConfigurations.ATHENA: missing; $.ComputeEnvironmentConfigurations.SPARK.__type: missing (expected 'ComputeEnvironmentConfiguration', got None); SPARK.Name / SPARK.Description: missing.
- $.AuthenticationConfiguration.BasicAuthenticationProperties.USERNAME.Description: value_mismatch (expected the connector's text, e.g. 'ServiceNow Basic auth login username.' / 'Enter your username.', got 'The username to connect to the data source.'); same for PASSWORD; .Order: missing; .Required: value_mismatch (expected False, got True).
- $.AuthenticationConfiguration.SecretArn.Validations[0].Description: value_mismatch (expected 'Entry must be in IAM ARN format', got 'Entry must be in IAM ARN format.').
- $.AuthenticationConfiguration.OAuth2Properties.TokenUrl.Description: value_mismatch (expected the connector's token-URL text, got "The URL of the provider's authentication server, where a token is obtained."); .Phase / .PropertyType / .PropertyTypes[0] / .Required inverted; .Validations[0]: missing (expected the connector's REGEX validation).
- $.AuthenticationConfiguration.OAuth2Properties.Scope.Description: value_mismatch (expected the connector's phase/scope prose, got 'The scopes the access token is requested with, as the provider names them.'); .DefaultValue: value_mismatch (expected the connector's full scope list, got a shortened generic list).
- $.AuthenticationConfiguration.AuthenticationType.AllowedValues[0].Value: value_mismatch (expected 'OAUTH2', got 'BASIC') - the emulator serves a fixed order/casing rather than the connector's.
- $.ConnectionProperties.HOST/PORT/DATABASE/ROLE_ARN .Description/.DocumentationUrl: value_mismatch; .Order and .Validations[0]: missing. $.ConnectionProperties.JDBC_PARAMS / ENFORCE_SSL / CATALOG_CASING_FILTER / INSTANCE_URL / SUBDOMAIN: missing.
- $.PhysicalConnectionRequirements.AvailabilityZone/SubnetId/SecurityGroupIdList .Description/.DisplayName/.DataType: value_mismatch in every one of the ten clusters.
- $.AuthenticationConfiguration.OAuth2Properties.USER_MANAGED_CLIENT_APPLICATION_CLIENT_SECRET.PropertyTypes[1]: extra (expected None, got 'SECRET_OR_USER_INPUT').

The connector names, URLs and scope strings quoted above are the catalog values the recordings carry; the requirement is that each ConnectionType is answered from its own catalog entry rather than from one shared template.

## Steps to Reproduce
1. Build and boot the emulator from this checkout.
2. Call glue DescribeConnectionType for each of the connector types exercised by glue-catalog-describe-connection-type-01 (step task#55) and glue-catalog-describe-connection-type-04 (steps task#24, task#25, task#26, task#29, task#30, task#35, task#38, task#39, task#43).
3. Each answer is HTTP 200, but the body is the same generic template: no AthenaConnectionProperties / PythonConnectionProperties, no ATHENA compute environment, an incomplete SPARK entry, generic property Descriptions/DisplayNames, missing Order/Validations/DefaultValue/AllowedValues/ConditionallyRequired, and generic OAuth2 property text with Phase/PropertyType inverted.
4. Equivalent replay: replay_wire_corpus and inspect the ten fixture#step bindings named above.
