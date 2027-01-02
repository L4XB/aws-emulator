Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: appconfig__ssm.secure-string-under-customer-key-deployed-without-a-key-rejected
Issue-Key: appconfig__ssm.secure-string-under-customer-key-deployed-without-a-key-rejected|_rejection#38|AssertionError|raise AssertionError(f"StartDeployment was accepted, expected a refusal: {answer!r}")
Issue-Finder-Service: com.amazonaws.ssm#AmazonSSM
Issue-Trace-Services: com.amazonaws.appconfig#AmazonAppConfig com.amazonaws.ssm#AmazonSSM
Issue-Commit: 938a2846b8285290b255d7361558474bef6af9f1

# appconfig: StartDeployment accepts a SecureString profile stored under a customer managed key with no KmsKeyIdentifier

> _Note: this issue was identified against the code base at commit `938a2846b8285290b255d7361558474bef6af9f1`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StartDeployment

## Description
Cause 1 of 1: StartDeployment does not require KmsKeyIdentifier for a configuration profile whose SSM-parameter source is a SecureString encrypted with a customer managed key (CMK).

AWS: StartDeployment on a configuration profile whose LocationUri is `ssm-parameter://<name>` where that parameter is a SecureString under a customer managed key is refused with HTTP 400 `BadRequestException` and the message `KmsKeyIdentifier required when deploying a SecureString with a customer managed key (CMK)`; no deployment is created. Smithy (com-amazonaws-appconfig): StartDeployment carries KmsKeyIdentifier and models BadRequestException (client error, HTTP 400); the CMK rule itself is recorded behavior only, so the fixed text above is the requirement and it carries no variable parts.
Emulator: answers HTTP 201 with a complete deployment — `DeploymentNumber: 1`, `State: 'COMPLETE'`, `PercentageComplete: 100.0`, `ConfigurationLocationUri: 'ssm-parameter://<cmk-parameter>'` — and leaves the deployment behind.
Why: a client that relies on AppConfig refusing an unkeyed CMK deployment gets the opposite answer: the deployment is reported COMPLETE and the environment is marked as serving a configuration AppConfig could never have decrypted. Negative tests of CMK handling pass against the emulator and fail against AWS, and the key-material requirement is never exercised.
Fix: the KmsKeyIdentifier/SecureString precondition in the AppConfig StartDeployment handler's validation, before the deployment record is created.
Traces: appconfig__ssm.secure-string-under-customer-key-deployed-without-a-key-rejected.

## Evidence
Expected: ('BadRequestException', 'KmsKeyIdentifier required when deploying a SecureString with a customer managed key (CMK)') and no deployment left on the environment.
Actual: `StartDeployment was accepted, expected a refusal: {'ResponseMetadata': {'HTTPStatusCode': 201, ...}, 'DeploymentNumber': 1, 'ConfigurationLocationUri': 'ssm-parameter://<cmk-parameter>', 'ConfigurationVersion': '1', 'State': 'COMPLETE', 'PercentageComplete': 100.0, 'EventLog': [{'EventType': 'DEPLOYMENT_COMPLETED', ...}, {'EventType': 'DEPLOYMENT_STARTED', ...}]}`. Message fixed text: the whole sentence; no variable parts.

## Steps to Reproduce
1. ssm:PutParameter a SecureString parameter with KeyId set to a customer managed KMS key.
2. appconfig:CreateApplication, CreateEnvironment, CreateDeploymentStrategy, and CreateConfigurationProfile with LocationUri `ssm-parameter://<that parameter>`.
3. Call StartDeployment for that profile WITHOUT KmsKeyIdentifier. Expect HTTP 400 BadRequestException; the emulator returns 201 with State COMPLETE.
4. ListDeployments on the environment — AWS lists none, the emulator lists deployment 1.
