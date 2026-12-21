Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cognito-idp__ses.custom-from-identity-in-unsupported-region-rejected cognito-idp__ses.pool-sender-source-arn-outside-the-pools-ses-regions-rejected cognito-idp__ses.default-sender-from-address-rejected-ahead-of-ses-verification cognito-idp__ses.default-sender-ses-configuration-set-rejected cognito-idp__ses.email-mfa-without-ses-sender-rejected
Issue-Key: cognito-idp__ses.custom-from-identity-in-unsupported-region-rejected|_region_refusal#21|AssertionError|assert got == expected, f"{what} answered {got!r}"
Issue-Key: cognito-idp__ses.pool-sender-source-arn-outside-the-pools-ses-regions-rejected|run#18|AssertionError|assert refusals["wildcard Region"] == region_refusal, (
Issue-Key: cognito-idp__ses.default-sender-from-address-rejected-ahead-of-ses-verification|run#25|AssertionError|assert got == _FROM_REFUSAL, f"From beside the unverified SourceArn answered {got!r}"
Issue-Key: cognito-idp__ses.default-sender-ses-configuration-set-rejected|_refused#13|AssertionError|raise AssertionError(f"the call was expected to be refused but returned {answer!r}")
Issue-Key: cognito-idp__ses.email-mfa-without-ses-sender-rejected|_refusal#9|AssertionError|raise AssertionError(f"the call was expected to be refused but succeeded: {sorted(result)!r}")
Issue-Finder-Service: com.amazonaws.cognitoidentityprovider#AWSCognitoIdentityProviderService
Issue-Trace-Services: com.amazonaws.cognitoidentityprovider#AWSCognitoIdentityProviderService com.amazonaws.ses#SimpleEmailService
Issue-Commit: 5c1087c104ec6624f1eaaa081faa6ea0782094ae

# cognito-idp__ses: the pool's email-sender validations are wrong — bad SourceArn Region misclassified, and From / ConfigurationSet / Email-MFA rules not enforced (4 causes)

> _Note: this issue was identified against the code base at commit `5c1087c104ec6624f1eaaa081faa6ea0782094ae`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UpdateUserPool

## Description
Four net-new root causes in the EmailConfiguration / email-MFA validation of a user pool.

Cause 1 of 4: a SourceArn whose Region is not a permitted SES Region is misclassified.
AWS: a SourceArn naming a Region outside the SES Regions a pool in this Region may use is refused with InvalidParameterException 'Invalid EmailConfiguration.SourceArn. Provided SourceArn must be in one of the following SES regions: <regions>.' — fixed text plus the list of permitted Regions (which includes the pool's own Region and not the foreign one). A wildcard-Region ARN is refused the same way, not as a syntax failure.
Emulator: a foreign-Region SourceArn is refused with ('InvalidEmailRoleAccessPolicyException', 'Cognito is not allowed to use your email identity'), and a wildcard-Region ARN with ('InvalidParameterException', "1 validation error detected: Value '<arn>' at 'emailConfiguration.sourceArn' failed to satisfy constraint: Member must satisfy regular expression pattern: ...") — so the two are refused differently and neither names the permitted SES Regions.
Why: a client that mis-regions its SES identity is told its identity policy is wrong (or that its ARN is malformed) and never learns which SES Regions it may use.
Fix: the EmailConfiguration.SourceArn validation — classify a Region outside the permitted set as the wrong-Region InvalidParameterException and list the permitted Regions.
Traces: cognito-idp__ses.custom-from-identity-in-unsupported-region-rejected, cognito-idp__ses.pool-sender-source-arn-outside-the-pools-ses-regions-rejected.

Cause 2 of 4: a From address on the COGNITO_DEFAULT sender is not refused for the right reason.
AWS: EmailSendingAccount COGNITO_DEFAULT takes no From address — with or without a SourceArn the update is refused with InvalidParameterException 'Cannot configure From email address for default email configuration', ahead of any SES verification check, and the pool is unchanged.
Emulator: the request answers the SES verification error instead: ('InvalidParameterException', 'Cognito received the following error from Amazon SES when attempting to send email: Email address is not verified. The following identities failed the check in region US-WEST-2: <identity arn>').
Why: the caller is sent to verify an identity when the real defect is that COGNITO_DEFAULT cannot carry a From address at all.
Fix: the EmailConfiguration validation order — apply the default-sender rules before the SES identity/verification check.
Traces: cognito-idp__ses.default-sender-from-address-rejected-ahead-of-ses-verification.

Cause 3 of 4: a SES configuration set on the COGNITO_DEFAULT sender is accepted.
AWS: COGNITO_DEFAULT takes no ConfigurationSet — an existing set and an unknown name are both refused with InvalidParameterException 'Cannot configure SES configuration set for default email configuration', and the pool keeps {'EmailSendingAccount': 'COGNITO_DEFAULT'}.
Emulator: UpdateUserPool with EmailConfiguration {'EmailSendingAccount': 'COGNITO_DEFAULT', 'ConfigurationSet': <name>} answers HTTP 200.
Why: a configuration the service rejects is stored, so a client believes its SES event publishing is wired when it is not.
Fix: the EmailConfiguration validation for COGNITO_DEFAULT.
Traces: cognito-idp__ses.default-sender-ses-configuration-set-rejected.

Cause 4 of 4: email MFA is accepted on a LITE pool (and on a pool using the default sender).
AWS: SetUserPoolMfaConfig with EmailMfaConfiguration is refused on a LITE pool with FeatureUnavailableInTierException 'The following feature is not available for the LITE pricing tier configured: Email MFA' (Smithy: SetUserPoolMfaConfig errors include FeatureUnavailableInTierException, httpError 403), and on a paid pool whose EmailConfiguration is COGNITO_DEFAULT with InvalidParameterException 'Cannot set EmailMfaConfiguration when user pool EmailConfiguration contains an EmailSendingAccount of COGNITO_DEFAULT. Update the value of EmailSendingAccount.'
Emulator: the call succeeded, returning ['EmailMfaConfiguration', 'MfaConfiguration', 'ResponseMetadata'].
Why: a pool is configured for an MFA factor it cannot deliver; the tier and sender prerequisites a client must satisfy on AWS are invisible.
Fix: the SetUserPoolMfaConfig handler's tier and email-sender prerequisites for EmailMfaConfiguration.
Traces: cognito-idp__ses.email-mfa-without-ses-sender-rejected.

## Evidence
1: got ('InvalidEmailRoleAccessPolicyException', 'Cognito is not allowed to use your email identity') for a SourceArn in ap-northeast-3, and for the wildcard-Region ARN ('InvalidParameterException', "1 validation error detected: Value 'arn:aws:ses:*:<account>:identity/...' at 'emailConfiguration.sourceArn' failed to satisfy constraint: Member must satisfy regular expression pattern: ..."); expected ('InvalidParameterException', 'Invalid EmailConfiguration.SourceArn. Provided SourceArn must be in one of the following SES regions: <regions>.') for both. 2: got ('InvalidParameterException', 'Cognito received the following error from Amazon SES when attempting to send email: Email address is not verified...'), expected ('InvalidParameterException', 'Cannot configure From email address for default email configuration'). 3: expected ('InvalidParameterException', 'Cannot configure SES configuration set for default email configuration'), got HTTP 200. 4: expected ('FeatureUnavailableInTierException', 'The following feature is not available for the LITE pricing tier configured: Email MFA'), got a successful SetUserPoolMfaConfig returning ['EmailMfaConfiguration', 'MfaConfiguration', 'ResponseMetadata'].

## Steps to Reproduce
1. Create a user pool in this Region. 2. UpdateUserPool with EmailConfiguration.SourceArn naming an SES identity in another Region (e.g. ap-northeast-3) and again with a wildcard Region ('arn:aws:ses:*:<account>:identity/<addr>') — compare both refusals with the wrong-Region InvalidParameterException. 3. UpdateUserPool with {'EmailSendingAccount': 'COGNITO_DEFAULT', 'From': 'Pool Sender <addr>'} and with {'EmailSendingAccount': 'COGNITO_DEFAULT', 'ConfigurationSet': <name>}. 4. On a LITE pool, SetUserPoolMfaConfig(MfaConfiguration='OPTIONAL', EmailMfaConfiguration={'Message': '... {####}', 'Subject': '...'}) and on an ESSENTIALS pool using COGNITO_DEFAULT.
