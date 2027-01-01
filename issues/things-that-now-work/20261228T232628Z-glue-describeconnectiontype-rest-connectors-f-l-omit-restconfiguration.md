Issue-Source: trace-sweep-divergence
Issue-Trace: glue-catalog-describe-connection-type-02
Issue-Step: task#13
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: glue-catalog-describe-connection-type-02 glue-catalog-describe-connection-type-03
Issue-Shape-Id: com.amazonaws.glue#AWSGlue
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.limit.KeyOverride
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.limit.Required
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.SUBDOMAIN.DefaultValue
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.SUBDOMAIN.Validations[*]
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.POD.DefaultValue
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.POD.Validations[*]
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.INSTANCE_HOST
Issue-Related: 20261221T213845Z-glue-describeconnectiontype-set-c-quickbooks-adyen-urban-airship.md
Issue-Related: 20261225T234145Z-glue-describeconnectiontype-rest-connector-authentication-metadata-diverges-for-saas.md
Issue-Related: 20261227T170335Z-glue-describeconnectiontype-serves-a-generic-template-for-the.md
Issue-Related: 20261228T085354Z-glue-describeconnectiontype-athena-spark-and-capabilities-metadata-diverge.md
Issue-Related: 20261228T085354Z-glue-describeconnectiontype-authentication-metadata-is-a-shared-template.md
Issue-Related: 20261228T085354Z-glue-describeconnectiontype-omits-restconfiguration-and-rewrites-the-rest.md
Issue-Related: 20261228T112612Z-glue-describeconnectiontype-set-n-rest-connectors-omit-connector.md
Issue-Related: 20261228T232628Z-glue-describeconnectiontype-rest-connectors-a-d-omit-restconfiguration.md
Issue-Finder-Service: com.amazonaws.glue#AWSGlue
Issue-Trace-Services: com.amazonaws.glue#AWSGlue
Issue-Commit: 2b23a5692ae6dedc27ec4538746421a159300b9c

# glue DescribeConnectionType REST connectors F-L omit RestConfiguration and connector-specific auth metadata

> _Note: this issue was identified against the code base at commit `2b23a5692ae6dedc27ec4538746421a159300b9c`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeConnectionType

## Description
10 net-new causes, one per connector type, all on DescribeConnectionType 200 responses. Same surface as the sibling bundles 'glue DescribeConnectionType REST connectors A-D ...' and '... L-W ...' filed in this sweep; the open issues 20261228T182657Z-glue-describeconnectiontype-connection-property-athena-spark-and-entity.md and 20261228T182657Z-glue-describeconnectiontype-oauth2-and-custom-auth-property-metadata.md describe neighbouring symptoms but carry none of these replay keys.

Shared model context — Smithy: DescribeConnectionType returns ConnectionType, Description, Capabilities, ConnectionProperties/ConnectionOptions/PhysicalConnectionRequirements (PropertiesMap), AuthenticationConfiguration (AuthConfiguration), ComputeEnvironmentConfigurations and RestConfiguration; the per-connector values of those maps are not modelled, so for them this is recorded behavior only and the recorded AWS body is the requirement.

Three faults recur in every cause: (a) RestConfiguration is absent from the emulator's response, so no entity of the connector is discoverable; (b) ConnectionProperties.URL.Description is 'Url to be used for connecting to the REST Connection type.' and DisplayName 'Url' at AWS, against 'baseUrl to be used for connecting to the REST Connection type.' and 'URL' here, and where AWS marks URL READ_ONLY with a connector-specific DefaultValue/AllowedValues the emulator marks it USER_INPUT with neither; (c) AuthenticationConfiguration.SecretArn.Validations[0].Description is 'Entry must be in IAM ARN format' at AWS against 'Entry must be in SecretsManager ARN format' here, and ConnectionOptions.ENTITY_NAME carries no Validations at AWS while the emulator adds a REGEX validation ('^[A-Za-z0-9_][A-Za-z0-9_./-]*$', 'Entry must be in entity name format').

Cause 1 of 10 — Finch. AWS: CustomAuthenticationProperties.accessToken (Format 'Bearer {value}', KeyOverride 'Authorization', HEADER, SECRET, Required true); ConnectionProperties.Finch-API-Version (DefaultValue '2020-09-17', HEADER, READ_ONLY, Required true); URL.DefaultValue 'https://api.tryfinch.com', PropertyType READ_ONLY. Emulator: accessToken and Finch-API-Version absent, URL USER_INPUT with no DefaultValue, and the authentication parameter is the generic {'Name':'api_key','PropertyLocation':'HEADER','PropertyType':'SECRET','Required':true}. Why: the required API-version header is invisible, so every built request is rejected by the upstream. Fix: the DescribeConnectionType handler's per-connector catalog data and its ConnectorAuthenticationConfiguration/RestConfiguration serializer. Traces: glue-catalog-describe-connection-type-02#task#13.

Cause 2 of 10 — FireHydrant. AWS: CustomAuthenticationProperties.apiKey (Format 'Bearer {value}', KeyOverride 'Authorization'); URL.AllowedValues the two FireHydrant API hosts with DefaultValue 'https://api.firehydrant.io/v1'. Emulator: apiKey absent, generic api_key parameter, no AllowedValues/DefaultValue, no RestConfiguration. Traces: glue-catalog-describe-connection-type-02#task#14.

Cause 3 of 10 — Folk. AWS: api_key Format 'Bearer {value}' / KeyOverride 'Authorization'; ConnectionProperties.api_version (DefaultValue '2025-06-09', KeyOverride 'X-API-Version', HEADER, READ_ONLY, Required true); URL.DefaultValue 'https://api.folk.app' READ_ONLY; DisplayName 'Folk'; Description 'Read Folk people, companies, groups, notes, and tasks for focused CRM relationship and follow-up reporting.' Emulator: no Format/KeyOverride, no api_version, URL USER_INPUT without DefaultValue, Description 'Connection Type for folk'. Traces: glue-catalog-describe-connection-type-02#task#16.

Cause 4 of 10 — GetResponse. AWS: api_key Format 'api-key {value}' and KeyOverride 'X-Auth-Token'; ConnectionProperties.Accept (DefaultValue 'application/json', HEADER, READ_ONLY, Required true); URL.DefaultValue 'https://api.getresponse.com/v3' READ_ONLY; Description 'Connects to GetResponse email marketing platform for contacts, campaigns, newsletters, autoresponders, webinars, shops, landing pages, tags, and custom fields.' Emulator: Format/KeyOverride absent on both AuthenticationConfiguration and ConnectorAuthenticationConfiguration, Accept absent, URL USER_INPUT, Description 'Connection Type for GetResponse', no RestConfiguration. Why: the credential prefix and the non-default header name are both lost. Traces: glue-catalog-describe-connection-type-02#task#19.

Cause 5 of 10 — Ghost. AWS: ConnectionProperties.limit carries KeyOverride 'limit' and Required=false; Description 'A REST connector for the Ghost Content API, reading posts, pages, tags, authors, and tiers.'; RestConfiguration includes the tiers entity with its StaticSchema and SourceConfiguration. Emulator: limit.KeyOverride absent and limit.Required=true, Description 'Connection Type for Ghost', no RestConfiguration. Why: an optional paging property is advertised as mandatory. Traces: glue-catalog-describe-connection-type-02#task#20.

Cause 6 of 10 — Grafana. AWS: api_key Format 'Bearer {value}' / KeyOverride 'Authorization'; Description 'Grafana Cloud REST connector for data sources, dashboard tags, alerting provisioning resources (alert rules, contact points, notification templates, mute timings) and access-control roles.'; RestConfiguration includes folders. Emulator: no Format/KeyOverride, Description 'Connection Type for Grafana', no RestConfiguration. Traces: glue-catalog-describe-connection-type-02#task#23.

Cause 7 of 10 — Hex. AWS: ConnectionProperties.SUBDOMAIN.DefaultValue 'app' and no SUBDOMAIN validation; URL Required=true and PropertyType READ_ONLY; Description 'REST connector for the Hex data-workspace API.'; RestConfiguration includes projects. Emulator: no SUBDOMAIN.DefaultValue, an extra SUBDOMAIN REGEX validation ('^[a-zA-Z0-9-]{1,63}$', 'Entry must be in valid subdomain format'), URL Required=false and USER_INPUT, Description 'Connection Type for Hex', no RestConfiguration. Traces: glue-catalog-describe-connection-type-02#task#26.

Cause 8 of 10 — Insightly. AWS: ConnectionProperties.POD.DefaultValue 'na1' with no POD validation; URL Required=true, READ_ONLY; the published multi-sentence Description naming the readable CRM objects and reference lists; RestConfiguration includes PipelineStages. Emulator: no POD.DefaultValue, an extra POD subdomain REGEX validation, URL Required=false/USER_INPUT, Description 'Connection Type for Insightly', no RestConfiguration. Traces: glue-catalog-describe-connection-type-02#task#28.

Cause 9 of 10 — the BASIC/INSTANCE_HOST connector at step 29. AWS: AuthenticationType.AllowedValues[0] is BASIC ('BASIC Authentication') and Capabilities.SupportedAuthenticationTypes[0] is 'BASIC'; BasicAuthenticationProperties carries PASSWORD and USERNAME (HEADER, SECRET, Required true); ConnectionProperties.INSTANCE_HOST (PATH, USER_INPUT, Required true); URL.DefaultValue 'https://{INSTANCE_HOST}'. Emulator: the connector is advertised as CUSTOM, BasicAuthenticationProperties and ConnectorAuthenticationConfiguration.BasicAuthenticationProperties are absent, INSTANCE_HOST is absent and URL has no DefaultValue. Why: the only authentication scheme the connector supports is not offered. Traces: glue-catalog-describe-connection-type-02#task#29.

Cause 10 of 10 — LiveChatAI. AWS: api_key Format 'Bearer {value}' / KeyOverride 'Authorization'; URL.DefaultValue 'https://app.livechatai.com' READ_ONLY; the published Description naming AI agents, live chat, contacts, conversations and knowledge-base data sources; LogoUrl and RestConfiguration (including ai-suggestions). Emulator: no Format/KeyOverride, URL USER_INPUT with no DefaultValue, Description 'Connection Type for LiveChatAI', no LogoUrl, no RestConfiguration. Traces: glue-catalog-describe-connection-type-02#task#35.

## Evidence
All ten steps answer 200 with a diverging body. Representative (cause 1, glue-catalog-describe-connection-type-02#task#13): $.AuthenticationConfiguration.CustomAuthenticationProperties.accessToken expected {'Format':'Bearer {value}','KeyOverride':'Authorization','PropertyLocation':'HEADER','PropertyType':'SECRET','Required':True,...}, got None; $.ConnectionProperties.Finch-API-Version expected {'DefaultValue':'2020-09-17','PropertyLocation':'HEADER','PropertyType':'READ_ONLY','Required':True,...}, got None; $.ConnectionProperties.URL.DefaultValue expected 'https://api.tryfinch.com', got None; $.ConnectionProperties.URL.PropertyType expected 'READ_ONLY', got 'USER_INPUT'; $.ConnectionProperties.URL.Description expected 'Url to be used for connecting to the REST Connection type.', got 'baseUrl to be used for connecting to the REST Connection type.'; $.ConnectionProperties.URL.DisplayName expected 'Url', got 'URL'; $.AuthenticationConfiguration.SecretArn.Validations[0].Description expected 'Entry must be in IAM ARN format', got 'Entry must be in SecretsManager ARN format'; $.ConnectionOptions.ENTITY_NAME.Validations[0] expected None, got a REGEX validation; $.ConnectorAuthenticationConfiguration.CustomAuthenticationProperties.AuthenticationParameters[0] expected the accessToken parameter, got {'Name':'api_key','Required':True,'PropertyLocation':'HEADER','PropertyType':'SECRET'}; $.RestConfiguration expected present, got None.
Cause 9 (task#29): $.AuthenticationConfiguration.AuthenticationType.AllowedValues[0].Value expected 'BASIC', got 'CUSTOM'; $.AuthenticationConfiguration.BasicAuthenticationProperties expected {PASSWORD, USERNAME}, got None; $.Capabilities.SupportedAuthenticationTypes[0] expected 'BASIC', got 'CUSTOM'; $.ConnectionProperties.INSTANCE_HOST expected present, got None.

## Steps to Reproduce
1. Boot the emulator from this checkout.
2. Replay glue-catalog-describe-connection-type-02 step task#13 and the nine steps in trace_ids; each issues POST / with X-Amz-Target AWSGlue.DescribeConnectionType and {"ConnectionType":"<that connector>"}.
3. Diff each 200 body against the recorded response: RestConfiguration missing, generic URL/SecretArn/ENTITY_NAME metadata, and the connector's own authentication parameters, header properties and auth types replaced or dropped.
