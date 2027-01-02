Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ec2.arm64-x86-64-binary-execution-in-the-guest-rejected ec2.arm64-x86-64-payload-runs-on-t3-micro-and-is-rejected-on-t4g-micro ec2.idvdoc-signature-verifies-against-the-aws-public-certificate ec2.idvdoc-foreign-signature-rejected-as-proof-of-this-document ec2.idvdoc-document-reminted-and-resigned-after-a-stop-start ec2.transit-gateway-connect-fifth-peer-rejected ec2.nfwr-workload-instance-default-route-resolves-dmz-attachment ec2.tgwc-attachment-second-route-table-association-rejected ec2.tgwc-attachments-associate-propagate-and-route-both-vpcs ec2.tgwc-unpropagated-route-table-blocked-from-return-route
Issue-Shape-Id: com.amazonaws.ec2#AmazonEC2
Issue-Key: ec2.arm64-x86-64-binary-execution-in-the-guest-rejected|run#22|AssertionError|assert _marker(out, "GUEST-SHA") == expected_sha, (
Issue-Key: ec2.arm64-x86-64-payload-runs-on-t3-micro-and-is-rejected-on-t4g-micro|run#24|AssertionError|assert _marker(out, "GUEST-SHA") == expected_sha, (
Issue-Key: ec2.idvdoc-signature-verifies-against-the-aws-public-certificate|run#21|AssertionError|assert rc == 0, (
Issue-Key: ec2.idvdoc-foreign-signature-rejected-as-proof-of-this-document|run#25|AssertionError|assert rc == 0, (
Issue-Key: ec2.idvdoc-document-reminted-and-resigned-after-a-stop-start|run#28|AssertionError|assert rc == 0 and "Verified OK" in output, (
Issue-Key: ec2.transit-gateway-connect-fifth-peer-rejected|run#22|AssertionError|assert refused == (
Issue-Finder-Service: com.amazonaws.ec2#AmazonEC2
Issue-Trace-Services: com.amazonaws.ec2#AmazonEC2
Issue-Commit: 216357c97186ac76d1beae7442f2f86a0001e621

# ec2: 4 net-new causes — the Run Command guest writes no file from a piped base64 decode and cannot exec a copied binary, the instance-identity signature does not verify under AWS's published certificate, the fifth Connect-peer refusal is reworded, and the transit-gateway egress chain never settles

> _Note: this issue was identified against the code base at commit `216357c97186ac76d1beae7442f2f86a0001e621`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
SendCommand (AWS-RunShellScript), GetInstanceIdentitySignature (IMDS /latest/dynamic/instance-identity/signature), CreateTransitGatewayConnectPeer, DescribeTransitGatewayAttachments / SearchTransitGatewayRoutes

## Description
Four distinct root causes found in the ec2 behavioral suite that no open issue carries the replay key for. Each is numbered below with its own failing check ids; all four must be closed before this issue is submitted.

=== Cause 1 of 4: the guest shell behind AWS-RunShellScript materializes no file from a piped `base64 -d` redirection and cannot execute a binary copied into the working directory ===
Failing checks: ec2.arm64-x86-64-binary-execution-in-the-guest-rejected, ec2.arm64-x86-64-payload-runs-on-t3-micro-and-is-rejected-on-t4g-micro

AWS: recorded behavior only — the model says nothing about guest-side shell semantics; AWS-RunShellScript runs the given commands in a real Linux guest. On AWS, `printf '%s' '<base64>' | base64 -d > x86only` writes the decoded bytes, so `sha256sum x86only` reports the sha256 of the decoded payload and `stat -c %s x86only` reports its byte length; `od -An -tu1 -j4 -N1` / `-tu2 -j16 -N2` / `-tu2 -j18 -N2` read EI_CLASS, e_type and e_machine out of that file's ELF header; `cp /usr/bin/uname native; chmod 755 native; ./native -m` runs the copied program and prints the guest's machine; and invoking an EM_X86_64 ELF on an AArch64 guest exits 126 (POSIX: found and permitted but not executable) with the kernel diagnostic `./x86only: cannot execute binary file: Exec format error`.

Emulator: the invocation itself reports Status=Success, but the guest's own stdout shows that nothing was written or run. For a 157-byte payload the guest reports `GUEST-SHA e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855` — the sha256 of ZERO bytes — and `GUEST-SIZE 0`; `GUEST-ELFCLASS`, `GUEST-ETYPE` and `GUEST-EMACHINE` all come back empty because `od` has no bytes to read; `GUEST-X86-RC 0` instead of 126 with an empty stderr instead of the Exec format diagnostic; and the native positive control reports `GUEST-NATIVE-RC 127` with `sh: ./native: command not found`, i.e. a program copied into the current directory is not resolvable or executable by relative path. So the redirection creates an empty (or absent) file and relative-path execution is unsupported.

Why: a client that stages a program or data file into a guest with Run Command and then reads or runs it — the standard bootstrap pattern for installers, agents and test payloads — sees a command that "succeeded" while the file it wrote is empty and the program it invoked is not found. Architecture enforcement in particular is unobservable: the emulator neither runs a native binary nor refuses a foreign-architecture one, so both arms of the boundary read the same.

Why: (continued) the failure is silent — Status=Success — so nothing signals to the caller that the guest did not do the work.

Fix: the guest-command execution path behind AWS-RunShellScript in the EC2 crate's guest model: output redirection into the guest filesystem, the byte-exactness of what a pipeline writes, and resolution/execution of a file by relative path. Related OPEN issues describe the same area but do not carry these two checks' replay keys, so they do not cover them: 20261214T000000Z-ec2-4-guest-observable-causes-no-userland.md and 20261107T075601Z-ec2-guest-observable-checks-have-no-linux-userland.md.

Traces: ec2.arm64-x86-64-binary-execution-in-the-guest-rejected (sha of empty, GUEST-SIZE 0, GUEST-NATIVE-RC 127 'sh: ./native: command not found'); ec2.arm64-x86-64-payload-runs-on-t3-micro-and-is-rejected-on-t4g-micro (same empty-file sha on the arm64 host, `GUEST-EMACHINE` empty).

=== Cause 2 of 4: the instance identity document's signature does not verify under the AWS public certificate for the Region ===
Failing checks: ec2.idvdoc-signature-verifies-against-the-aws-public-certificate, ec2.idvdoc-foreign-signature-rejected-as-proof-of-this-document, ec2.idvdoc-document-reminted-and-resigned-after-a-stop-start

AWS: published AWS reference behavior (EC2 User Guide, "Use the base64-encoded signature to verify the instance identity document") — `/latest/dynamic/instance-identity/signature` is an RSASSA-PKCS1-v1_5 signature over the bytes of `/latest/dynamic/instance-identity/document`, made with the private key whose X.509 certificate AWS publishes for the Region. Verifying the served signature with that certificate's public key (`openssl x509 -pubkey -noout` then an RSA verify) succeeds and prints `Verified OK`; the same procedure REJECTS a signature taken from any other instance's document.

Emulator: the document is served and parses (for example `{"accountId":"...","architecture":"x86_64","availabilityZone":"us-west-2a",...,"instanceId":"i-...","region":"us-west-2","version":"2017-09-30"}`), but the accompanying signature does not verify under AWS's published certificate: openssl exits 1 with `Verification failure` / `RSA_padding_check_PKCS1_type_1:invalid padding` / `rsa_ossl_public_decrypt:padding check failed`. The signature is made with a key this process generates, not the key behind the certificate AWS publishes, and the emulator publishes no certificate of its own for the key it does sign with. The same failure appears on a freshly launched instance, on a re-minted document after a stop/start, and in the negative leg that must reject a foreign signature (that leg cannot even establish its own baseline).

Why: any software that authenticates an instance the AWS-documented way — verify the identity document against the Region's published certificate before trusting the accountId/instanceId/region it asserts — rejects every instance this emulator serves, so no identity-gated flow can be exercised; and the negative case (a signature from another instance must NOT verify) is equally unobservable because nothing verifies at all.

Fix: the instance-identity signing path in the guest-metadata state (the key the signature is produced with, and publishing a certificate for whichever key the emulator actually signs with so the documented verification procedure can be pointed at it). The OPEN issue 20261115T003554Z-ec2-guest-container-observer-and-identity-signature-trust.md records this exact root cause for two of these three checks, but under older replay keys that no longer match (those checks now fail later, at the openssl verify rather than at the document read), and it does not list ec2.idvdoc-document-reminted-and-resigned-after-a-stop-start at all — so it does not cover this cluster and the two should be closed together.

Traces: ec2.idvdoc-signature-verifies-against-the-aws-public-certificate, ec2.idvdoc-foreign-signature-rejected-as-proof-of-this-document, ec2.idvdoc-document-reminted-and-resigned-after-a-stop-start — all three failing on `openssl exited 1 with 'Verification failure ... invalid padding'`.

=== Cause 3 of 4: CreateTransitGatewayConnectPeer's Connect-peer limit refusal carries the wrong message ===
Failing check: ec2.transit-gateway-connect-fifth-peer-rejected

AWS: a Connect attachment holds at most four Connect peers (VPC transit-gateway quotas); the fifth CreateTransitGatewayConnectPeer on the same Connect attachment is refused with error code `TransitGatewayConnectPeerLimitExceeded` and the message `Transit Gateway Connect Attachment <tgw-attach-id> has exceeded its Connect Peer limit.` Smithy: CreateTransitGatewayConnectPeer declares no modelled errors (ec2Query), so the wording is recorded behavior only. The message's FIXED text is `Transit Gateway Connect Attachment ` ... ` has exceeded its Connect Peer limit.`; its one VARIABLE part is the Connect attachment id taken from the request's TransitGatewayAttachmentId.

Emulator: the error code is right but the message is a generic `The maximum number of Connect peers has been reached.` — different wording and, crucially, it names no attachment id.

Why: a client that reports or routes on the refusal text, or that parses the attachment id out of it to know WHICH Connect attachment is full (an account can hold many), gets neither AWS's wording nor the identifier.

Fix: the limit refusal in the CreateTransitGatewayConnectPeer handler.

Traces: ec2.transit-gateway-connect-fifth-peer-rejected — `AssertionError: fifth peer refusal ('TransitGatewayConnectPeerLimitExceeded', 'The maximum number of Connect peers has been reached.')`.

=== Cause 4 of 4: the transit-gateway egress derivation chain never settles, so the check is killed at its budget ===
Failing check: ec2.nfwr-workload-instance-default-route-resolves-dmz-attachment

AWS: the control-plane reads this chain walks all settle. After AssociateTransitGatewayRouteTable, DescribeTransitGatewayAttachments filtered by `transit-gateway-id` + `resource-id` returns the VPC attachment with `Association.State == associated` and `Association.TransitGatewayRouteTableId` naming the associated route table; SearchTransitGatewayRoutes with `route-search.exact-match = 0.0.0.0/0` then returns that route in state `active` with the DMZ attachment as its target.

Emulator: the check never reached an assertion — its process outlived its 60 s budget and was killed — so at least one of the two polled conditions above never became true while every control-plane call kept answering. Hypothesis: either the attachment's Association never reaches `associated` after AssociateTransitGatewayRouteTable, or the exact-match route search does not return the 0.0.0.0/0 route as `active` with its attachment; only one of the two needs to be true to hang the walk. Both polls sit behind a bounded deadline far longer than the suite's per-check budget, so the symptom is a kill rather than a reported mismatch.

Why: a client deriving an egress path hop by hop — subnet -> route table -> transit gateway -> attachment association -> the TGW route table's default route -> the VPC behind it — never converges, so inspection and appliance-insertion tooling hangs instead of resolving the next hop.

Fix: the transit-gateway route-table association state machine (DescribeTransitGatewayAttachments' Association member) and/or SearchTransitGatewayRoutes' exact-match route state in the EC2 crate's transit-gateway state.

Traces: ec2.nfwr-workload-instance-default-route-resolves-dmz-attachment — `Error: the check timed out: its process outlived its 60s budget and was killed`.

## Evidence
Cause 1 — ec2.arm64-x86-64-binary-execution-in-the-guest-rejected: `AssertionError: the guest must have reconstructed the exact payload bytes (sha256 a4727faaecbc35e420835fceab1f472a5b87c14465ef79ca5bdac6ec23b0570f); it computed 'e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855'`; full guest stdout: `GUEST-SHA e3b0c442...b855 / GUEST-SIZE 0 / GUEST-ELFCLASS / GUEST-ETYPE / GUEST-EMACHINE / GUEST-EXECUTABLE yes / GUEST-X86-RC 0 / GUEST-X86-STDOUT [] / GUEST-X86-STDERR [] / GUEST-NATIVE-RC 127 / GUEST-NATIVE-STDOUT [] / GUEST-NATIVE-EMACHINE / GUEST-NATIVE-STDERR [sh: ./native: command not found]`. Expected on AWS: the payload's own sha256 and byte size, ELFCLASS64=2, e_type=2, e_machine=62, `GUEST-X86-RC 126` with stderr ending `cannot execute binary file: Exec format error`, and the native control `GUEST-NATIVE-RC 0` / `GUEST-NATIVE-STDOUT [aarch64]` / e_machine 183. ec2.arm64-x86-64-payload-runs-on-t3-micro-and-is-rejected-on-t4g-micro shows the same empty-file sha (`GUEST-ARCH aarch64 / GUEST-SHA e3b0c442...b855 / GUEST-EMACHINE / GUEST-RC 0`).

Cause 2 — `AssertionError: the instance identity document served to i-<id> inside the guest is not signed by the key in the AWS public certificate for us-west-2: openssl exited 1 with 'Verification failure\n...:error:0200008A:rsa routines:RSA_padding_check_PKCS1_type_1:invalid padding...\n...rsa_ossl_public_decrypt:padding check failed...'`. The document itself is served and well formed. Expected: openssl exits 0 and prints `Verified OK`; the foreign-signature leg then expects that same verification to FAIL for another instance's signature. The stop/start leg reports the identical padding failure for the re-minted boot-1 document.

Cause 3 — expected `('TransitGatewayConnectPeerLimitExceeded', 'Transit Gateway Connect Attachment <tgw-attach-id> has exceeded its Connect Peer limit.')`; got `('TransitGatewayConnectPeerLimitExceeded', 'The maximum number of Connect peers has been reached.')`. Status class and code match; the message text and the embedded attachment id do not.

Cause 4 — `Error: the check timed out: its process outlived its 60s budget and was killed`; no assertion in the check was reached, while the calls before the polls (CreateVpc/CreateSubnet/CreateTransitGateway/CreateTransitGatewayVpcAttachment/AssociateTransitGatewayRouteTable/CreateTransitGatewayRoute/CreateRoute/RunInstances) all returned.

## Steps to Reproduce
Cause 1: launch a t4g.micro from the arm64 Amazon Linux 2023 AMI (and, for the second check, a t3.micro from the x86_64 AMI) with an SSM-capable instance profile, wait for the agent to report Online, then SendCommand AWS-RunShellScript with: `D=$(mktemp -d)`, `cd "$D"`, `printf '%s' '<base64 of a 157-byte static x86-64 ELF>' | base64 -d > x86only`, `chmod 755 x86only`, then `sha256sum x86only`, `stat -c %s x86only`, `od -An -tu2 -j18 -N2 x86only`, `./x86only; echo $?`, and the control `cp /usr/bin/uname native; chmod 755 native; ./native -m; echo $?`. Read StandardOutputContent from GetCommandInvocation: the sha is the sha256 of zero bytes, the size is 0, the od fields are empty, the payload exits 0 and the control exits 127 with `command not found`.

Cause 2: launch any instance, and inside the guest read `/latest/dynamic/instance-identity/document` and `/latest/dynamic/instance-identity/signature` over IMDSv2, then verify the base64 signature over the document bytes with the public key of the AWS certificate published for the Region (`openssl x509 -pubkey -noout` + an RSA PKCS#1 v1.5 verify). It fails with `invalid padding`. Repeat after a stop/start on the re-minted document, and repeat with a second instance's signature against the first instance's document (that leg needs the positive case to hold first).

Cause 3: create a VPC, a subnet, a transit gateway with TransitGatewayCidrBlocks, a VPC attachment and a Connect attachment (Protocol=gre); create four Connect peers on it with distinct InsideCidrBlocks, then call CreateTransitGatewayConnectPeer a fifth time and read the error code and message.

Cause 4: create two VPCs (10.1.0.0/16 workload, 10.2.0.0/16 DMZ) each with a subnet, a transit gateway and a TGW route table, attach both VPCs, AssociateTransitGatewayRouteTable both attachments, add TGW routes 0.0.0.0/0 -> DMZ attachment plus both /16s, add a 0.0.0.0/0 route to the gateway in the workload subnet's route table, launch an instance in the workload subnet, then poll DescribeTransitGatewayAttachments filtered by transit-gateway-id + resource-id for `Association.State == associated` and SearchTransitGatewayRoutes with `route-search.exact-match = 0.0.0.0/0` for an `active` route naming the DMZ attachment.
