Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudformation__cognito-idp.deploy-managed-login-branding-moved-to-another-pool-is-replaced cloudformation__cognito-idp.deploy-managed-login-branding-second-style-for-one-client-rejected
Issue-Key: cloudformation__cognito-idp.deploy-managed-login-branding-moved-to-another-pool-is-replaced|run#11|AssertionError|assert _UUID.match(first_style), f"Fn::GetAtt ManagedLoginBrandingId was {first_style!r}"
Issue-Key: cloudformation__cognito-idp.deploy-managed-login-branding-second-style-for-one-client-rejected|run#10|AssertionError|assert _UUID.match(first), f"Fn::GetAtt of the first style was {first!r}"
Issue-Commit: 874b032cdb8ed60c425a1e1c16720db642269156

# Cognito managed login branding: Fn::GetAtt ManagedLoginBrandingId returns a CloudFormation physical id, not the branding id Cognito minted

> _Note: this issue was identified against the code base at commit `874b032cdb8ed60c425a1e1c16720db642269156`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateManagedLoginBranding

## Description
Cause 1 of 1: AWS::Cognito::ManagedLoginBranding's ManagedLoginBrandingId attribute is a minted CloudFormation physical id instead of the service's branding id.
AWS: Fn::GetAtt <Logical>.ManagedLoginBrandingId on AWS::Cognito::ManagedLoginBranding resolves to the branding id Cognito assigned — a UUID of the form `<8>-<4>-<4>-<4>-<12>` returned by CreateManagedLoginBranding/DescribeManagedLoginBranding. Recorded behavior only (the CloudFormation resource schema is not in the Smithy model); the recordings resolve the attribute to a Cognito branding UUID.
Emulator: the attribute resolves to `<stack-name>-<LogicalId>-<12 hex>` — a CloudFormation-style physical id that Cognito cannot resolve. This is true both when the branding is moved to another user pool (replacement) and when a second style for one client is refused.
Why: a client that feeds the GetAtt value into DescribeManagedLoginBranding or DeleteManagedLoginBranding, or that stores it to correlate branding with a client, gets an identifier Cognito rejects — the branding becomes unmanageable outside the stack, and the "second style for one client" refusal cannot be attributed to the right branding.
Fix: the AWS::Cognito::ManagedLoginBranding resource provider's physical-id/attribute projection (use the id CreateManagedLoginBranding returns for both the physical id and the ManagedLoginBrandingId attribute).
Traces: both failing checks in trace_ids. The open issue 20261109T124858Z-cloudformation-cognito-idp-4-net-new-causes-cfn.md covers AWS::Cognito::Terms and UserPoolReplica, not this attribute.

## Evidence
Expected: a Cognito-minted branding UUID. Actual: `AssertionError: Fn::GetAtt ManagedLoginBrandingId was 'sim2real-xsvc-mlb-1825dfc8efbc-Style-BDA047751C1E'` and `AssertionError: Fn::GetAtt of the first style was 'sim2real-xsvc-mlb2-3e427472095c-First-CA3E8B3BAF1C'` — both are `<stack>-<LogicalId>-<hex>` CloudFormation physical ids.

## Steps to Reproduce
1. Replay the checks in trace_ids.
2. CreateStack with an AWS::Cognito::UserPool, AWS::Cognito::UserPoolClient and AWS::Cognito::ManagedLoginBranding, exporting Fn::GetAtt Branding.ManagedLoginBrandingId as an Output.
3. Read the Output and pass it to DescribeManagedLoginBranding; observe the value is a CloudFormation physical id, not a Cognito branding UUID.
