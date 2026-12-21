Issue-Source: trace-sweep-divergence
Issue-Trace: verifiedpermissions-cognito-identity-source-create-client-id-length-bounds
Issue-Step: task#9
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: verifiedpermissions-cognito-identity-source-create-client-id-length-bounds verifiedpermissions-cognito-identity-source-update-client-id-length-bounds
Issue-Shape-Id: com.amazonaws.verifiedpermissions#VerifiedPermissions
Issue-Key: verifiedpermissions|GetIdentitySource|2xx->2xx|$.configuration.cognitoUserPoolConfiguration.issuer
Issue-Key: verifiedpermissions|GetIdentitySource|2xx->2xx|$.details.discoveryUrl
Issue-Finder-Service: com.amazonaws.verifiedpermissions#VerifiedPermissions
Issue-Trace-Services: com.amazonaws.verifiedpermissions#VerifiedPermissions
Issue-Commit: ffdc28cd8af36187ee9e3a1e103f6d83aca6aa06

# GetIdentitySource details.discoveryUrl appends /.well-known/openid-configuration instead of the Cognito issuer URL

> _Note: this issue was identified against the code base at commit `ffdc28cd8af36187ee9e3a1e103f6d83aca6aa06`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetIdentitySource

## Description
SINGLE FAULT (1 cause): the Verified Permissions identity-source read path derives the deprecated `details.discoveryUrl` member of GetIdentitySource's response by appending the literal path segment `/.well-known/openid-configuration` to the Cognito issuer URL, whereas the service returns the bare issuer URL in that member. The sibling `configuration.cognitoUserPoolConfiguration.issuer` is already correct and byte-identical to the recording; only `details.discoveryUrl` diverges.

Cause 1 of 1 - GetIdentitySource, details.discoveryUrl carries an extra OIDC discovery path suffix.
AWS: recorded behavior only for the VALUE. Smithy: GetIdentitySource output member `details: IdentitySourceDetails` (@deprecated "This shape has been replaced by ConfigurationDetail"), whose member `discoveryUrl: DiscoveryUrl` is @deprecated ("This attribute has been replaced by configuration.cognitoUserPoolConfiguration.issuer"), @length 1..2048, @pattern ^https://.*$ . The model's prose for that member describes the form `https://cognito-idp.<region>.amazonaws.com/<user-pool-id>/.well-known/openid-configuration`, but the recorded AWS response for a Cognito identity source returns the bare issuer URL `https://cognito-idp.<region>.amazonaws.com/<user-pool-id>` - with NO `/.well-known/openid-configuration` suffix - exactly equal to `configuration.cognitoUserPoolConfiguration.issuer` for the same identity source. Status 200, no error. The fixed text is the scheme+host template `https://cognito-idp.<region>.amazonaws.com/`; the variable parts are <region> and <user-pool-id>, both derived from the `userPoolArn` supplied on CreateIdentitySource/UpdateIdentitySource (the recording's `us-west-2` / `us-west-2_8bdb4d290` are that one run's values, not part of the requirement). Where the model prose and the recording disagree, the recorded wire response is the requirement; the deprecation note that this member was replaced BY `configuration...issuer` is consistent with the two carrying the same value.
Emulator: 200 with `details.discoveryUrl` = `<issuer>/.well-known/openid-configuration`, i.e. the correct issuer URL plus the appended discovery-document path segment. `configuration.cognitoUserPoolConfiguration.issuer` is emitted correctly (expected and actual are the same string; that key is only in the cluster because the comparator flags any non-emulator host, not because its value differs).
Why: a client that still reads the deprecated `details.discoveryUrl` - or that compares it against `configuration.cognitoUserPoolConfiguration.issuer` to confirm the two describe the same pool, or that uses it as the OIDC `iss` claim value when validating tokens - gets a value that is not the issuer identifier and does not match a token's `iss`, so issuer checks fail against the emulator while they pass against AWS. Code that appends `/.well-known/openid-configuration` itself to reach the discovery document ends up with the segment twice.
Fix: the GetIdentitySource handler's identity-source detail projection in the verifiedpermissions service crate (services/service-com-amazonaws-verifiedpermissions-verifiedpermissions/src/ops/, the code that builds `IdentitySourceDetails` from stored identity-source state) must populate `discoveryUrl` with the same issuer URL it stores for `configuration.cognitoUserPoolConfiguration.issuer`, without appending a discovery path. The same projection is reached from the update fixture's reads, so fixing it once covers both.
Traces: verifiedpermissions-cognito-identity-source-create-client-id-length-bounds#task#9 (cluster also covers verifiedpermissions-cognito-identity-source-update-client-id-length-bounds#task#9 and #task#11).

No open issue covers this. The open issue 20261217T001044Z-verifiedpermissions-verified-permissions-validationexception-bodies-omit-fieldlist-and-use.md owns the ValidationException message/fieldList divergences in the same fixtures, but concerns 400 bodies only and does not touch the 200 GetIdentitySource projection.

## Evidence
Cause 1 - GetIdentitySource (verifiedpermissions-cognito-identity-source-create-client-id-length-bounds#task#9): status expected 200, got 200.
$.details.discoveryUrl: expected 'https://cognito-idp.us-west-2.amazonaws.com/us-west-2_8bdb4d290', got 'https://cognito-idp.us-west-2.amazonaws.com/us-west-2_8bdb4d290/.well-known/openid-configuration' - the emulator appends the literal segment '/.well-known/openid-configuration'.
$.configuration.cognitoUserPoolConfiguration.issuer: expected 'https://cognito-idp.us-west-2.amazonaws.com/us-west-2_8bdb4d290', got the identical string - this member is correct; it is listed in the cluster key only as a foreign-host flag, and shows that the emulator already holds the right issuer value and corrupts it only on the discoveryUrl projection.
Cluster members with the same cause: verifiedpermissions-cognito-identity-source-update-client-id-length-bounds#task#9, verifiedpermissions-cognito-identity-source-update-client-id-length-bounds#task#11.
Model cited: GetIdentitySourceOutput.details -> IdentitySourceDetails (deprecated, replaced by ConfigurationDetail); IdentitySourceDetails.discoveryUrl -> DiscoveryUrl @length 1..2048 @pattern ^https://.*$ , deprecated "This attribute has been replaced by configuration.cognitoUserPoolConfiguration.issuer"; CognitoUserPoolConfigurationDetail.issuer -> Issuer @length 1..2048 @pattern ^https://.*$ (documented example 'https://cognito-idp.us-east-1.amazonaws.com/us-east-1_1a2b3c4d5').

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the wire corpus (replay_wire_corpus).
2. CreatePolicyStore, then CreateIdentitySource with configuration.cognitoUserPoolConfiguration = {userPoolArn: arn:aws:cognito-idp:<region>:<account>:userpool/<pool-id>, clientIds: [<client id>]}.
3. Call GetIdentitySource for the returned identitySourceId - fixture verifiedpermissions-cognito-identity-source-create-client-id-length-bounds, step task#9.
4. In the 200 body, compare `details.discoveryUrl` with `configuration.cognitoUserPoolConfiguration.issuer`: AWS returns the two equal ('https://cognito-idp.<region>.amazonaws.com/<pool-id>'); the emulator returns discoveryUrl with '/.well-known/openid-configuration' appended.
5. Same check after UpdateIdentitySource - fixture verifiedpermissions-cognito-identity-source-update-client-id-length-bounds, steps task#9 and task#11.
