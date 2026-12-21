Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: route53resolver.vpc-resolver-answers-a-public-name-recursively-and-rejects-a-non-recursive-query
Issue-Shape-Id: com.amazonaws.route53resolver#Route53Resolver
Issue-Key: route53resolver.vpc-resolver-answers-a-public-name-recursively-and-rejects-a-non-recursive-query|_until#5|AssertionError|assert time.monotonic() < deadline, f"{what}; last read {value!r}"
Issue-Finder-Service: com.amazonaws.route53resolver#Route53Resolver
Issue-Trace-Services: com.amazonaws.route53resolver#Route53Resolver
Issue-Commit: 44ecfae3a6eb01d713005d3cb4d3f468073a72cd

# route53resolver: the in-VPC VPC Resolver still answers SERVFAIL for a public name under a recursive query, and echoes a question section that is not the name asked

> _Note: this issue was identified against the code base at commit `44ecfae3a6eb01d713005d3cb4d3f468073a72cd`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ResolveDnsQuery

## Description
REOPENS 20261120T050704Z-route53resolver-in-vpc-dns-data-plane-serves-no.md: its fix left the call refused.

Cause 1 of 1: a recursive A query sent to the VPC Resolver (the VPC CIDR's base address + 2) from inside the VPC for a public name is answered SERVFAIL with an empty answer section, and the reply's question section does not echo the queried name. Failing check id: route53resolver.vpc-resolver-answers-a-public-name-recursively-and-rejects-a-non-recursive-query.

AWS: recorded behavior only (the DNS data plane is not in the Smithy model). Per https://docs.aws.amazon.com/vpc/latest/userguide/AmazonDNS-concepts.html the VPC Resolver performs recursion for VPC clients: an A query with RD set for a public name (here a Lambda function URL host, which resolves in public DNS) is answered with RCODE NOERROR, RA and RD set, AA clear, a question section echoing exactly the (name, QTYPE=A) that was asked, and an answer section resolving to globally routable addresses. The same question with RD clear is answered RCODE REFUSED with no answer and no authority records — the Resolver serves recursive queries only.
Emulator: the recursive query is answered RCODE SERVFAIL with answers [], authority 0 and additional 0 (RA and RD set, AA clear), repeatedly until the check's 120 s budget expires, so the name never resolves. The reply's question section reads [('127.0.0.1', 1)] — the QNAME echoed back is not the function-URL host that was queried.
Why: nothing inside a VPC can resolve a public name through the VPC Resolver, which is the only resolver a VPC-attached workload with no internet egress has: every client, SDK and runtime that looks up an AWS endpoint or a function URL from inside the VPC fails with a hard SERVFAIL rather than an answer. Because the question section is also wrong, a client that matches replies to outstanding queries by QNAME (as resolvers and stub libraries do) cannot even attribute the failure to its own query. The non-recursive REFUSED half of the behaviour is never reached.
Fix: the VPC Resolver data plane — its recursive resolution path for names outside the VPC's private zones, and the reply builder's question-section echo (it must copy the query's QNAME/QTYPE verbatim).
Traces: route53resolver.vpc-resolver-answers-a-public-name-recursively-and-rejects-a-non-recursive-query.

## Evidence
route53resolver.vpc-resolver-answers-a-public-name-recursively-and-rejects-a-non-recursive-query:
  setup: a Lambda function in the VPC whose security group permits egress only to TCP 53 of the VPC Resolver (<vpc network address>+2); the function forwards a raw DNS query and returns the raw reply.
  request: A query, RD set, for the host of the function's own CreateFunctionUrlConfig URL.
  expected: rcode NOERROR, ra=True, rd=True, aa=False, question == [(<function-url host>, 1)], answers resolving to globally routable addresses.
  actual: AssertionError: the function URL name never resolved recursively; last read {'id': 8206, 'qr': True, 'aa': False, 'tc': False, 'rd': True, 'ra': True, 'rcode': 'SERVFAIL', 'question': [('127.0.0.1', 1)], 'answers': [], 'authority': 0, 'additional': 0}

The reply is the emulator's own VPC Resolver: the query never leaves the VPC (egress is restricted to the resolver address) and the reply came back through it.

## Steps to Reproduce
1. ec2:CreateSecurityGroup in the VPC, revoke its default egress, and authorize egress only to TCP 53 of <VPC CIDR network address + 2>.
2. lambda:CreateFunction in that VPC/security group with a handler that sends a raw DNS message to a given server over TCP 53 and returns the raw reply; wait for State Active.
3. lambda:CreateFunctionUrlConfig(FunctionName=<name>, AuthType='AWS_IAM') and take the URL's host name.
4. Invoke the function with an A query for that host with RD set, addressed to the VPC Resolver: the reply is RCODE SERVFAIL with an empty answer section and a question section naming '127.0.0.1' instead of the host. AWS answers NOERROR, RA/RD set, AA clear, the question echoed verbatim and public A records.
5. Send the same question with RD clear: AWS answers REFUSED with no answer and no authority (not reached today).
6. Replay: run_behavioral_suite and re-run route53resolver.vpc-resolver-answers-a-public-name-recursively-and-rejects-a-non-recursive-query.
