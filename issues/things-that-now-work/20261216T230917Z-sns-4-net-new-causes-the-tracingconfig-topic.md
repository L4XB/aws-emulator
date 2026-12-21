Issue-Source: trace-sweep-divergence
Issue-Trace: sns-publish-names-exactly-one-destination
Issue-Step: task#2
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: sns-publish-names-exactly-one-destination sns-tracing-config-on-fifo-and-standard-topics
Issue-Shape-Id: com.amazonaws.sns#AmazonSimpleNotificationService
Issue-Key: sns|Publish|4xx->4xx|$.ErrorResponse.Error.Message
Issue-Key: sns|SetTopicAttributes|2xx->4xx|$.SetTopicAttributesResponse
Issue-Key: sns|SetTopicAttributes|2xx->4xx|status
Issue-Key: sns|GetTopicAttributes|2xx->2xx|$.GetTopicAttributesResponse.GetTopicAttributesResult.Attributes.entry[key="TracingConfig"]
Issue-Key: sns|SetTopicAttributes|4xx->4xx|$.ErrorResponse.Error.Message
Issue-Finder-Service: com.amazonaws.sns#AmazonSimpleNotificationService
Issue-Trace-Services: com.amazonaws.sns#AmazonSimpleNotificationService
Issue-Commit: 61c9bc9af6e551b388f513d2befa4ed480cfc95c

# sns: 4 net-new causes — the TracingConfig topic attribute is unknown to Set/GetTopicAttributes, and Publish's duplicate-destination refusal names the wrong parameter

> _Note: this issue was identified against the code base at commit `61c9bc9af6e551b388f513d2befa4ed480cfc95c`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
SetTopicAttributes

## Description
Four independent causes in the SNS topic-attribute and Publish-validation surface. Causes 2-4 all stem from TracingConfig not being a known topic attribute; cause 1 is an unrelated hard-coded parameter name in Publish's destination validation. The open behavioral issue 20261216T215331Z-sns-sqs-5-net-new-causes-tracingconfig-and.md describes the TracingConfig refusal from the behavioral suite (its Cause 1 of 5); it does NOT carry these wire replay keys, and causes 3 and 4 below (the GetTopicAttributes default and the invalid-value message) are not covered by it at all.

Cause 1 of 4: Publish refuses a request naming two destinations but always blames TargetArn.
AWS: Publish takes exactly one destination — TopicArn, TargetArn or PhoneNumber. Smithy: Publish input members TopicArn (topicARN), TargetArn (String) and PhoneNumber (sensitive PhoneNumber); PhoneNumber doc: "If you don't specify a value for the PhoneNumber parameter, you must specify a value for the TargetArn or TopicArn parameters." When two destinations are supplied, SNS answers HTTP 400 with error code InvalidParameter and a message that names BOTH parameters actually present in the request: the fixed text is "Invalid parameter: <first> Reason: Both <first> and <second> specified. Use only one or the other.", where <first>/<second> are the request's own destination member names. The recorded response for a TopicArn+PhoneNumber request is 400 / InvalidParameter / "Invalid parameter: TopicArn Reason: Both TopicArn and PhoneNumber specified. Use only one or the other."
Emulator: answers 400 / InvalidParameter, but the message is "Invalid parameter: TopicArn Reason: Both TopicArn and TargetArn specified. Use only one or the other." — the second destination name is hard-coded to TargetArn regardless of which member was actually sent (here PhoneNumber).
Why: a client that parses the refusal (or just shows it to a user) is told to remove a parameter it never sent, and a caller that submitted TopicArn+PhoneNumber gets no indication that the phone number is the conflicting field, so the request cannot be corrected from the error.
Fix: the Publish handler's destination-exclusivity validation in the SNS operation handler — the message template must interpolate the destination member names present in the request rather than a constant.
Traces: sns-publish-names-exactly-one-destination#task#2.

Cause 2 of 4: SetTopicAttributes refuses the TracingConfig attribute outright.
AWS: SetTopicAttributes(AttributeName='TracingConfig', AttributeValue='Active'|'PassThrough') is accepted on a topic and answers HTTP 200 with an empty SetTopicAttributesResponse carrying only ResponseMetadata.RequestId. Smithy: SetTopicAttributes.AttributeName doc lists TracingConfig among the special request parameters — "TracingConfig – Tracing mode of an Amazon SNS topic. By default TracingConfig is set to PassThrough ... If set to Active, Amazon SNS will vend X-Ray segment data..."; InvalidParameterException (code InvalidParameter, 400) is for attributes the service does not know.
Emulator: answers HTTP 400 with no SetTopicAttributesResponse body at all; the error code is InvalidParameter with the message "Invalid parameter: AttributeName" — the attribute is treated as unknown. (Fixed text "Invalid parameter: " followed by the rejected member name; AWS would not reject this name at all.)
Why: active tracing can never be turned on, so no X-Ray behaviour of a topic is reachable, and every client that configures tracing as part of topic setup fails at setup time.
Fix: the known-attribute table and TracingConfig state of the SNS SetTopicAttributes handler.
Traces: sns-tracing-config-on-fifo-and-standard-topics#task#3 (and #task#5).

Cause 3 of 4: GetTopicAttributes never reports TracingConfig, not even its default.
AWS: a topic's attribute map always contains a TracingConfig entry; its default value is PassThrough (Smithy SetTopicAttributes.AttributeName doc: "By default TracingConfig is set to PassThrough"), so GetTopicAttributes on a freshly created topic answers 200 with an Attributes entry {key: TracingConfig, value: PassThrough} alongside Policy/Owner/TopicArn/etc.
Emulator: answers 200, but the Attributes map has no TracingConfig entry whatsoever ($.GetTopicAttributesResponse.GetTopicAttributesResult.Attributes.entry[key="TracingConfig"] is missing).
Why: a client reading back the tracing mode gets no key and cannot distinguish "tracing is PassThrough" from "this topic has no tracing concept"; code that indexes the attribute map by TracingConfig raises a key error instead of reading the default.
Fix: the topic-attribute projection in the SNS GetTopicAttributes handler (and the topic state's default attribute set).
Traces: sns-tracing-config-on-fifo-and-standard-topics#task#4 (and #task#6, #task#12).

Cause 4 of 4: an out-of-range TracingConfig value is refused with the wrong message.
AWS: SetTopicAttributes with a recognised attribute name but an unsupported value refuses on the VALUE, not the name: for TracingConfig the recorded response is HTTP 400 / InvalidParameter with the message "Invalid parameter: Invalid tracing config value: <value>" — fixed text "Invalid parameter: Invalid tracing config value: " plus the rejected value taken verbatim from the request's AttributeValue (the recording submitted Enabled; the value is request data, not part of the template). Smithy: only Active and PassThrough are documented tracing modes, and InvalidParameterException (InvalidParameter, 400) is the modelled refusal.
Emulator: answers 400 / InvalidParameter with "Invalid parameter: AttributeName" — it blames the attribute NAME (a consequence of cause 2) and never mentions the offending value.
Why: a client cannot tell a rejected value from an unsupported attribute, so it cannot correct the request; validation feedback that AWS scopes to one value reads as the whole attribute being unsupported.
Fix: TracingConfig value validation in the SNS SetTopicAttributes handler, once the attribute is recognised (cause 2).
Traces: sns-tracing-config-on-fifo-and-standard-topics#task#11.

## Evidence
Cause 1 (sns-publish-names-exactly-one-destination#task#2, Publish, status 400 both sides): $.ErrorResponse.Error.Message value_mismatch — expected 'Invalid parameter: TopicArn Reason: Both TopicArn and PhoneNumber specified. Use only one or the other.', got 'Invalid parameter: TopicArn Reason: Both TopicArn and TargetArn specified. Use only one or the other.'

Cause 2 (sns-tracing-config-on-fifo-and-standard-topics#task#3, also #task#5, SetTopicAttributes): status expected 200, got 400; $.SetTopicAttributesResponse missing (expected {'ResponseMetadata': {'RequestId': <shaped>}}, got None). Error served instead: InvalidParameter / 'Invalid parameter: AttributeName'.

Cause 3 (sns-tracing-config-on-fifo-and-standard-topics#task#4, also #task#6 and #task#12, GetTopicAttributes, status 200 both sides): $.GetTopicAttributesResponse.GetTopicAttributesResult.Attributes.entry[key="TracingConfig"] missing — expected {'key': 'TracingConfig', 'value': 'PassThrough'}, got None.

Cause 4 (sns-tracing-config-on-fifo-and-standard-topics#task#11, SetTopicAttributes, status 400 both sides): $.ErrorResponse.Error.Message value_mismatch — expected 'Invalid parameter: Invalid tracing config value: Enabled', got 'Invalid parameter: AttributeName'.

## Steps to Reproduce
Cause 1: CreateTopic, then Publish(TopicArn=<topic arn>, PhoneNumber='+1...', Message='x') — observe the 400 InvalidParameter message naming TargetArn instead of PhoneNumber.
Cause 2: CreateTopic (standard and .fifo with FifoTopic=true), then SetTopicAttributes(TopicArn=<arn>, AttributeName='TracingConfig', AttributeValue='Active') — refused 400 instead of answering 200 with an empty SetTopicAttributesResponse.
Cause 3: CreateTopic, then GetTopicAttributes(TopicArn=<arn>) — the returned Attributes map contains no TracingConfig entry; AWS reports TracingConfig=PassThrough by default (and the written value after a successful set).
Cause 4: CreateTopic, then SetTopicAttributes(TopicArn=<arn>, AttributeName='TracingConfig', AttributeValue='Enabled') — the 400 message blames AttributeName instead of 'Invalid parameter: Invalid tracing config value: Enabled'.
Replay: sns-publish-names-exactly-one-destination#task#2 and sns-tracing-config-on-fifo-and-standard-topics#task#3, #task#4, #task#11.
