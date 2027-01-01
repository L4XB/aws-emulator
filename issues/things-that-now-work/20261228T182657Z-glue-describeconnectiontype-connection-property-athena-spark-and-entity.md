Issue-Source: trace-sweep-divergence
Issue-Trace: glue-catalog-describe-connection-type-01
Issue-Step: task#5
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: glue-catalog-describe-connection-type-01
Issue-Shape-Id: com.amazonaws.glue#AWSGlue
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.CATALOG_CASING_FILTER.AllowedValues
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.CATALOG_CASING_FILTER.Description
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.CATALOG_CASING_FILTER.Updatable
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.AthenaConnectionProperties.database_version
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.AthenaConnectionProperties.default_scale
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.ENFORCE_SSL.AllowedValues[*].Description
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.ENFORCE_SSL.AllowedValues[*].DisplayName
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.ENFORCE_SSL.AllowedValues[*].Value
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.ENFORCE_SSL.Description
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.ENFORCE_SSL.DisplayName
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.ENFORCE_SSL.DocumentationUrl
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.ENFORCE_SSL.Order
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.JDBC_PARAMS.Description
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.JDBC_PARAMS.DisplayName
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.JDBC_PARAMS.DocumentationUrl
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.JDBC_PARAMS.Order
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.PORT.Validations[*].Description
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.PORT.Validations[*].Patterns[*]
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ComputeEnvironmentConfigurations.ATHENA.PhysicalConnectionPropertiesRequired
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.HOST.Required
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.AuthenticationConfiguration.CustomAuthenticationProperties.apiSecretKey.Description
Issue-Related: 20261223T051653Z-glue-describeconnectiontype-set-g-serves-connector-metadata-that.md
Issue-Related: 20261225T155513Z-glue-describeconnectiontype-misreports-compute-environment-connection-type-properties.md
Issue-Related: 20261225T234145Z-glue-describeconnectiontype-jdbc-and-athena-connection-type-property-catalog.md
Issue-Related: 20261227T170335Z-glue-describeconnectiontype-serves-a-generic-template-for-the.md
Issue-Related: 20261228T085354Z-glue-describeconnectiontype-athena-spark-and-capabilities-metadata-diverge.md
Issue-Related: 20261228T085354Z-glue-describeconnectiontype-authentication-metadata-is-a-shared-template.md
Issue-Related: 20261228T085354Z-glue-describeconnectiontype-omits-restconfiguration-and-rewrites-the-rest.md
Issue-Related: 20261228T112612Z-glue-describeconnectiontype-set-n-jdbc-connectors-omit-athenaconnectionproperties.md
Issue-Related: 20261228T182657Z-glue-describeconnectiontype-oauth2-and-custom-auth-property-metadata.md
Issue-Finder-Service: com.amazonaws.glue#AWSGlue
Issue-Trace-Services: com.amazonaws.glue#AWSGlue
Issue-Commit: 1eb4ed3eba6503fcbcef5cbd5c466aac5aec4429

# glue DescribeConnectionType connection-property, Athena/Spark and entity-option metadata diverge per connector

> _Note: this issue was identified against the code base at commit `1eb4ed3eba6503fcbcef5cbd5c466aac5aec4429`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeConnectionType

## Description
Eight further DescribeConnectionType divergence clusters, all answering 200 with a body whose compute-environment (ATHENA/SPARK), connection-property and entity-option metadata is the emulator's own template instead of the per-connector descriptor AWS publishes. They are not owned by any open issue in the replay report; the related open issues 20261228T085354Z-glue-describeconnectiontype-athena-spark-and-capabilities-metadata-diverge.md and 20261227T170335Z-glue-describeconnectiontype-serves-a-generic-template-for-the.md do not cover these clusters and are named for context only.

Cause 1 of 8: Athena federation properties and service-account auth text (fixture glue-catalog-describe-connection-type-01, step task#5).
AWS: recorded behavior only - AthenaConnectionProperties.big_query_endpoint carries its own Description ('The URL of a BigQuery private endpoint. Use this parameter when you want to access BigQuery over a private endpoint.'), DisplayName 'BigQuery endpoint' and Order 5; disable_spill_encryption.DisplayName is literally 'Disable Spill Encrpyiton'; spill_bucket has no Validations; the CUSTOM auth properties (token_uri, client_x509_cert_url, private_key_id, ...) use the 'Enter your <key>.' description form with DisplayName equal to the raw key name and Order 1.
Emulator: rewrites each description, 'corrects' the DisplayName spelling to 'Disable Spill Encryption', adds an S3-bucket REGEX validation to spill_bucket, drops the Order fields and renames the auth properties to title case ('Token Uri', 'Client X509 Cert Url').
Why: a client that keys off DisplayName/Order to render or order the connector form, or that relies on spill_bucket being unvalidated, behaves differently against AWS.
Fix: the per-connection-type catalog data behind the DescribeConnectionType handler.
Traces: glue-catalog-describe-connection-type-01#task#5.

Cause 2 of 8: missing AthenaConnectionProperties entries on a JDBC connector (fixture glue-catalog-describe-connection-type-01, step task#8).
AWS: recorded behavior only - AthenaConnectionProperties includes database_version and default_scale Property structures, SecretArn.Validations[0].Description is 'Entry must be in IAM ARN format', BasicAuthenticationProperties.USERNAME/PASSWORD use 'Enter your username.'/'Enter your password.', and the connector exposes HIVE_CONFS, HIVE_VARS, SESSION_CONFS and ENFORCE_SSL connection properties.
Emulator: omits database_version and default_scale entirely, serves 'Entry must be in SecretsManager ARN format', generic username/password prose, and a different connection-property set (ROLE_ARN/ENFORCE_SSL/HIVE_* diverge), plus PythonConnectionProperties/SparkConnectionProperties that are not in the recording.
Why: properties the real connector accepts are absent, so a client cannot configure the connection the way AWS documents.
Fix: same connector descriptor table.
Traces: glue-catalog-describe-connection-type-01#task#8.

Cause 3 of 8: same missing Athena properties on the sibling JDBC connector (fixture glue-catalog-describe-connection-type-01, step task#9).
AWS: recorded behavior only - as Cause 2, with JDBC_PARAMS among the connection properties.
Emulator: same omissions as Cause 2 and a divergent JDBC_PARAMS descriptor.
Why: as Cause 2.
Fix: same connector descriptor table.
Traces: glue-catalog-describe-connection-type-01#task#9.

Cause 4 of 8: OAuth token endpoint and proxy/credential-vending properties (fixture glue-catalog-describe-connection-type-01, step task#13).
AWS: recorded behavior only - OAuth2Properties.TokenUrl.DisplayName is 'Authorization Token URL' with a connector-specific description and a regex accepting every workspace domain of the provider; the connector also exposes CATALOG_CASING_FILTER, CREDENTIAL_VENDING_MODE, CUSTOM_CERT_S3_LOCATION, PROXY_HOST/PORT/MODE/PROTOCOL and WAREHOUSE_ID descriptors, and Capabilities.SupportsCatalogFederation / SupportsResourceRetrieval as recorded.
Emulator: serves DisplayName 'Token URL' with the generic "The URL of the provider's authentication server, where a token is obtained.", a narrower token-URL regex, divergent or missing proxy/credential-vending descriptors and different Capabilities flags.
Why: a client cannot configure a proxy or credential vending mode the real connector supports, and a valid workspace token URL is rejected by the advertised pattern.
Fix: same connector descriptor table.
Traces: glue-catalog-describe-connection-type-01#task#13.

Cause 5 of 8: wrong supported compute environment and data operations (fixture glue-catalog-describe-connection-type-01, step task#17).
AWS: recorded behavior only - Capabilities.SupportedComputeEnvironments for this connector is ['ATHENA'] and SupportedDataOperations has a single entry; the Athena property set again includes database_version and default_scale.
Emulator: reports 'SPARK' as the first supported compute environment and adds 'WRITE' to SupportedDataOperations, alongside the Cause 2 omissions.
Why: a client picks a compute environment, or attempts a write, the real connector does not support.
Fix: the connector descriptor table and the Capabilities block it feeds.
Traces: glue-catalog-describe-connection-type-01#task#17.

Cause 6 of 8: missing IAM authentication type and case-insensitive-match property (fixture glue-catalog-describe-connection-type-01, step task#19).
AWS: recorded behavior only - AuthenticationConfiguration.AuthenticationType.AllowedValues includes {'Value':'IAM','DisplayName':'IAM','Description':'IAM Authentication'} and Capabilities.SupportedAuthenticationTypes includes 'IAM'; AthenaConnectionProperties includes enable_case_insensitive_match (Order 6); Capabilities.SupportsCatalogFederation is false.
Emulator: omits the IAM allowed value and the capability entry, omits enable_case_insensitive_match, reports SupportsCatalogFederation true, and diverges on the SPARK partitioner options.
Why: a client cannot select IAM authentication the real connector offers, and is told federation is available when it is not.
Fix: same connector descriptor table.
Traces: glue-catalog-describe-connection-type-01#task#19.

Cause 7 of 8: category, service-managed authorization and Athena naming (fixture glue-catalog-describe-connection-type-01, step task#22).
AWS: recorded behavior only - Categories[0] is 'DATABASE', Capabilities.SupportsServiceManagedAuthorization is false, ComputeEnvironmentConfigurations.ATHENA.Name is 'Athena' with Description 'Athena data interface configuration', and ConnectionOptions.ENTITY_NAME carries Format '${schema}.${table}' with Required as recorded.
Emulator: Categories[0] 'AWS', SupportsServiceManagedAuthorization true, ATHENA.Name 'ATHENA' with the long federated-catalog sentence, no ENTITY_NAME.Format and inverted Required, plus divergent SPARK dynamodb.* option metadata.
Why: catalog browsing by category misses the connector and a client assumes service-managed authorization that does not exist.
Fix: same connector descriptor table.
Traces: glue-catalog-describe-connection-type-01#task#22.

Cause 8 of 8: missing INSTANCE_URL and API_VERSION allowed-value description (fixture glue-catalog-describe-connection-type-01, step task#27).
AWS: recorded behavior only - ConnectionProperties.INSTANCE_URL is present with the connector's default instance URL, API_VERSION.AllowedValues[0].Description is '<Product> v1.0 API version.', ENTITY_NAME.Description is 'Select your <Product> entity.' with validation description 'Entity must be a valid <Product> entity.', and ROLE_ARN carries DisplayName 'IAM Role ARN', Order 1, Required true and the four-partition ARN regex.
Emulator: omits INSTANCE_URL and the allowed-value description, serves 'Select the <Product> entity a job reads.' and 'Entry must be in entity name format', and the generic ROLE_ARN descriptor with the extra aws-iso-e partition.
Why: the instance URL field is missing from the form and ARN validation accepts partitions AWS rejects.
Fix: same connector descriptor table plus the shared ROLE_ARN default.
Traces: glue-catalog-describe-connection-type-01#task#27.

## Evidence
All eight steps: expected status 200, actual status 200; the bodies differ. Copied from the replay: task#5 '$.AthenaConnectionProperties.big_query_endpoint.Order: missing (expected 5, got None)', '$.AthenaConnectionProperties.disable_spill_encryption.DisplayName: expected 'Disable Spill Encrpyiton', got 'Disable Spill Encryption'', '$.AthenaConnectionProperties.spill_bucket.Validations[0]: extra'; task#8 and task#9 '$.AthenaConnectionProperties.database_version: missing', '$.AthenaConnectionProperties.default_scale: missing', '$.AuthenticationConfiguration.SecretArn.Validations[0].Description: expected 'Entry must be in IAM ARN format', got 'Entry must be in SecretsManager ARN format''; task#13 '$.OAuth2Properties.TokenUrl.DisplayName: expected 'Authorization Token URL', got 'Token URL''; task#17 '$.Capabilities.SupportedComputeEnvironments[0]: extra (expected 'ATHENA', got 'SPARK')', '$.Capabilities.SupportedDataOperations[1]: extra (got 'WRITE')'; task#19 '$.AuthenticationConfiguration.AuthenticationType.AllowedValues[1]: missing (expected IAM)', '$.Capabilities.SupportsCatalogFederation: expected False, got True'; task#22 '$.Categories[0]: expected 'DATABASE', got 'AWS'', '$.Capabilities.SupportsServiceManagedAuthorization: expected False, got True', '$.ComputeEnvironmentConfigurations.ATHENA.Name: expected 'Athena', got 'ATHENA''; task#27 '$.ConnectionProperties.INSTANCE_URL: missing', '$.ConnectionOptions.API_VERSION.AllowedValues[0].Description: missing'.

## Steps to Reproduce
1. Boot the emulator and replay fixture glue-catalog-describe-connection-type-01. 2. Steps task#5, task#8, task#9, task#13, task#17, task#19, task#22 and task#27 each call AWSGlue.DescribeConnectionType for one connection type. 3. Compare AthenaConnectionProperties, ComputeEnvironmentConfigurations, Capabilities, Categories, ConnectionProperties and ConnectionOptions against the recorded response: each step returns 200 with the divergences listed above.
