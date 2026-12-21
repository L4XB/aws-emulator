Issue-Severity: LOW
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: connect__connectparticipant__sns__sqs.third-streaming-topic-on-a-chat-rejected-while-two-topics-deliver
Issue-Key: connect__connectparticipant__sns__sqs.third-streaming-topic-on-a-chat-rejected-while-two-topics-deliver|run#29|AssertionError|assert code_msg == ("AccessDeniedException", _DENIED), (
Issue-Finder-Service: com.amazonaws.sns#AmazonSimpleNotificationService
Issue-Trace-Services: com.amazonaws.connect#AmazonConnectService com.amazonaws.connectparticipant#AmazonConnectParticipantServiceLambda com.amazonaws.sns#AmazonSimpleNotificationService com.amazonaws.sqs#AmazonSQS
Issue-Commit: abafe1f8861317210adcb1f8c3ed1f1a5f690f85

# connect__connectparticipant__sns__sqs: a participant token used as a connection token is refused AccessDeniedException with the message 'Access denied' instead of the explicit-deny sentence

> _Note: this issue was identified against the code base at commit `abafe1f8861317210adcb1f8c3ed1f1a5f690f85`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateParticipantConnection

## Description
Cause 1 of 1 — the connectparticipant access-denied message is the emulator's own.
AWS: using a chat's participant token where a connection token is required is refused with AccessDeniedException whose message is 'User is not authorized to access this resource with an explicit deny in an identity-based policy' (fixed text in full — the sentence carries no request-specific values).
Emulator: returns the right code with the message 'Access denied'.
Why: a client that surfaces the service's text, or distinguishes an explicit-deny refusal from a generic authorization failure by matching the message, diverges from production for an error it is expected to handle on the participant API.
Fix: the AccessDeniedException message construction in the connectparticipant token-validation path.
Traces: connect__connectparticipant__sns__sqs.third-streaming-topic-on-a-chat-rejected-while-two-topics-deliver.

## Evidence
"a streaming chat's participant token was used as a connection token and gave ('AccessDeniedException', 'Access denied')" — expected ('AccessDeniedException', 'User is not authorized to access this resource with an explicit deny in an identity-based policy').

## Steps to Reproduce
1. StartChatContact, then StartContactStreaming on the chat.
2. Call a connectparticipant operation passing the chat's participant token where a connection token is required.
3. AWS answers AccessDeniedException with the explicit-deny sentence; the emulator answers 'Access denied'.
