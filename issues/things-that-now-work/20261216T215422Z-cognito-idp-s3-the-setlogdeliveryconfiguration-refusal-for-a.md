Issue-Severity: LOW
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cognito-idp__s3.notification-log-export-to-s3-rejected-while-activity-export-to-it-is-kept
Issue-Key: cognito-idp__s3.notification-log-export-to-s3-rejected-while-activity-export-to-it-is-kept|run#13|AssertionError|assert refused == ("InvalidParameterException",
Issue-Finder-Service: com.amazonaws.cognitoidentityprovider#AWSCognitoIdentityProviderService
Issue-Trace-Services: com.amazonaws.cognitoidentityprovider#AWSCognitoIdentityProviderService com.amazonaws.s3#AmazonS3
Issue-Commit: 5c1087c104ec6624f1eaaa081faa6ea0782094ae

# cognito-idp__s3: the SetLogDeliveryConfiguration refusal for a userNotification S3 export uses the wrong message text

> _Note: this issue was identified against the code base at commit `5c1087c104ec6624f1eaaa081faa6ea0782094ae`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
SetLogDeliveryConfiguration

## Description
Cause 1 of 1: the unsupported-destination refusal is worded differently from AWS.
AWS: SetLogDeliveryConfiguration with an S3Configuration destination for the userNotification event source is refused with InvalidParameterException (Smithy: SetLogDeliveryConfiguration errors include InvalidParameterException, httpError 400) whose message is 'Request validation Failed. Following event sources have an invalid info destinations: [<event sources>].' — the fixed text is 'Request validation Failed. Following event sources have an invalid info destinations: ' and the bracketed list is the event sources taken from the request. Nothing is stored, and the same bucket is accepted for the userAuthEvents source.
Emulator: the same code with 'Request validation Failed. Following event sources in request have an unsupported destination: [userNotification].'
Why: a client matching on the refusal text (or surfacing it) sees a message AWS never emits, so the two cannot be told apart by the message AWS documents for this validation class.
Fix: the SetLogDeliveryConfiguration validation's message for an event source whose destination is not allowed.
Traces: cognito-idp__s3.notification-log-export-to-s3-rejected-while-activity-export-to-it-is-kept.

## Evidence
Expected: ('InvalidParameterException', 'Request validation Failed. Following event sources have an invalid info destinations: [userNotification].'). Actual: ('InvalidParameterException', 'Request validation Failed. Following event sources in request have an unsupported destination: [userNotification].').

## Steps to Reproduce
1. Create a bucket and a user pool on a tier that allows log delivery. 2. Call SetLogDeliveryConfiguration with LogConfigurations=[{'EventSource': 'userNotification', 'LogLevel': 'ERROR', 'S3Configuration': {'BucketArn': '<bucket arn>'}}]. 3. Compare the refusal message with AWS's 'Request validation Failed. Following event sources have an invalid info destinations: [userNotification].'
