Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: mq.broker-endpoint-fqdn-is-named-by-its-tls-certificate-san
Issue-Shape-Id: com.amazonaws.mq#mq
Issue-Key: mq.broker-endpoint-fqdn-is-named-by-its-tls-certificate-san|run#41|AssertionError|assert "error" not in answer, f"TLS to {answer['host']}:{answer['port']} failed: {answer}"
Issue-Finder-Service: com.amazonaws.mq#mq
Issue-Trace-Services: com.amazonaws.mq#mq
Issue-Commit: 4731454d787dc429463aca1f847e6a7dd27bd74a

# mq: a RUNNING broker's published ssl:// OpenWire endpoint and ConsoleURL accept no TLS connection at all (connection refused), so no broker certificate is ever presented

> _Note: this issue was identified against the code base at commit `4731454d787dc429463aca1f847e6a7dd27bd74a`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeBroker

## Description
Cause 1 of 1: a broker the emulator reports as RUNNING publishes wire-level endpoints through DescribeBroker, but nothing is listening behind them — a TCP/TLS connection to the published OpenWire ssl:// host:port is refused, so the broker never presents a certificate and the subjectAltName identity a TLS client verifies cannot exist. Failing check: mq.broker-endpoint-fqdn-is-named-by-its-tls-certificate-san.

AWS: Smithy (services/service-com-amazonaws-mq-mq/smithy-model/com-amazonaws-mq-mq.json) shape com.amazonaws.mq#BrokerInstance declares Endpoints (jsonName 'endpoints', target __listOf__string) documented '<p>The broker\u2019s wire-level protocol endpoints.</p>' and ConsoleURL (jsonName 'consoleURL') documented '<p>The brokers web console URL.</p>'. The model does not state the data-plane contract, so for the listener itself this is recorded behavior only: once DescribeBroker reports BrokerState 'RUNNING', each endpoint it publishes is a live TLS listener — a client that opens a TCP connection to the host and port of the ssl:// OpenWire endpoint (and of the ConsoleURL) completes a TLS handshake and receives the broker's server certificate, whose subjectAltName carries a dNSName matching the published host (exactly, or as a wildcard standing for the whole left-most label, per RFC 6125). Amazon MQ documents these broker certificates at https://docs.aws.amazon.com/amazon-mq/latest/developer-guide/amazon-mq-certificates.html. The endpoint hosts, ports and broker id of any one run only fill that template; the requirement is that every endpoint a RUNNING broker publishes is connectable and presents a certificate naming that same published host.

Emulator: DescribeBroker reports the broker RUNNING and publishes an ssl:// OpenWire endpoint plus a ConsoleURL, but a connection to the published address is refused outright: the probe answers {'host': <published host>, 'port': <published OpenWire port>, 'error': "ConnectionRefusedError(111, 'Connection refused')"} for the very host:port the emulator itself published (in this run 127.0.0.1:61617). No TLS handshake occurs, so there is no certificate and no SAN to compare; the check fails before it can even look at the certificate's dNSName entries. The host and port in the quoted error are this environment's values — the defect is that the published endpoint has no listener, not that it is loopback.

Why: every native-protocol client is dead on arrival. A JMS/OpenWire, AMQP, STOMP or MQTT client, or a browser pointed at ConsoleURL, reads the connection target out of DescribeBroker exactly as the control plane advertises it and gets ECONNREFUSED, so no message can ever be produced or consumed against an emulated broker and nothing that verifies the broker's TLS identity by FQDN can run. A control plane that announces RUNNING for a broker with no reachable data plane also defeats any readiness gate that waits for RUNNING and then connects.

Fix: the mq broker's data plane — the component that is supposed to stand up a per-broker TLS listener (OpenWire/AMQP/STOMP/MQTT and the web console) when CreateBroker transitions a broker to RUNNING, and the broker state/DescribeBroker serialization that publishes BrokerInstance.Endpoints and ConsoleURL. Either bring up a TLS listener on each published endpoint whose certificate's subjectAltName names the host that endpoint publishes, or stop reporting RUNNING for a broker whose endpoints are not served. This is distinct from the open issue 20261125T201324Z-mq-describebroker-serves-brokerinstance-endpoints-that-do-not.md, which is about the endpoint STRINGS not being derived from broker identity (shared host, wrong STOMP port, loopback ipAddress); that issue would still be satisfied by endpoints with no listener behind them, whereas this cause is the absence of the listener and its certificate. 20261103T045546Z-mq-refuses-invalid-requests-with-the-wrong-status.md (refusal fidelity) and 20261112T040505Z-mq-tag-mutations-omit-the-content-length-header.md (tag 204 headers) are unrelated.

Traces: behavioral check mq.broker-endpoint-fqdn-is-named-by-its-tls-certificate-san (GROUP 'native-protocol', plane:data), which creates an ActiveMQ 5.19 SINGLE_INSTANCE broker, waits for RUNNING, and probes the published ssl:// endpoint and ConsoleURL from inside the broker's network.

## Evidence
Failing check mq.broker-endpoint-fqdn-is-named-by-its-tls-certificate-san, verdict mismatch:

  File "check_mq_broker_endpoint_fqdn_is_named_by_its_tls_certificate_san.py", line 331, in run
    assert "error" not in answer, f"TLS to {answer['host']}:{answer['port']} failed: {answer}"
  AssertionError: TLS to 127.0.0.1:61617 failed: {'host': '127.0.0.1', 'port': 61617, 'error': "ConnectionRefusedError(111, 'Connection refused')"}

Expected: the host:port taken from the ssl:// OpenWire endpoint in DescribeBroker's BrokerInstances[0].Endpoints (and from BrokerInstances[0].ConsoleURL) accepts a TCP connection, completes a TLS handshake, and returns a certificate with at least one subjectAltName dNSName entry that matches that published host (exact or left-most-label wildcard).
Actual: the connection to the published endpoint is refused (ConnectionRefusedError, errno 111); no certificate is presented, so the probe's 'dns' list is never produced. The host '127.0.0.1' and port 61617 are this environment's published values filling that template, not the requirement.
The broker itself was reported RUNNING by DescribeBroker immediately before the probe, and the probe reached the target addresses the emulator published (the probe answered for exactly the requested targets).

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the behavioral suite (simparity-behavioral-aws-v1).
2. Check mq.broker-endpoint-fqdn-is-named-by-its-tls-certificate-san creates an ActiveMQ 5.19 SINGLE_INSTANCE broker (CreateConfiguration + CreateBroker) and polls DescribeBroker until BrokerState is RUNNING.
3. Read BrokerInstances[0].Endpoints, take the single ssl:// (OpenWire) entry, and also take BrokerInstances[0].ConsoleURL; split each into host and port.
4. From within the broker's network, open a TCP connection to each host:port and wrap it in TLS (hostname checking and verification disabled — only the presented certificate is read).
5. Observe the connection to the published OpenWire endpoint is refused with ConnectionRefusedError(111), so no certificate and no subjectAltName dNSName entry can be read; AWS completes the handshake and presents a certificate whose SAN names the published host.
