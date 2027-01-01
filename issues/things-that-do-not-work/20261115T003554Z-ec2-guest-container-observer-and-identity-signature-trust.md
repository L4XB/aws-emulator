Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ec2.imdshop-container-on-the-default-bridge-blocked-at-hop-limit-1-and-served-at-2 ec2.idvdoc-signature-verifies-against-the-aws-public-certificate ec2.idvdoc-foreign-signature-rejected-as-proof-of-this-document
Issue-Shape-Id: com.amazonaws.ec2#AmazonEC2
Issue-Key: ec2.imdshop-container-on-the-default-bridge-blocked-at-hop-limit-1-and-served-at-2|_run_guest#10|AssertionError|assert inv["Status"] == "Success", (
Issue-Key: ec2.idvdoc-signature-verifies-against-the-aws-public-certificate|_guest_material#18|AssertionError|assert len(fields) == 4, (
Issue-Key: ec2.idvdoc-foreign-signature-rejected-as-proof-of-this-document|_guest_material#16|AssertionError|assert len(fields) == 4, (
Issue-Commit: a49cdab94fc41177458b6e53730040285f53d8d6

# Two guest observations this emulator cannot produce in-process: a container on the guest's bridge, and a document signature that verifies under AWS's own published certificate

> _Re-filed from `20261115T003554Z-ec2-guests-observe-nothing-in-guest-commands-exit.md` (its Cause 5, and the signature half of its Cause 4 — the document itself is served and parses). Each of these needs something the emulator cannot hold today; they are filed so the reason is recorded against the traces rather than lost._

## Operation
RunInstances

## Description
Cause A — the IMDS HOP LIMIT cannot be observed where AWS observes it. `InstanceMetadataOptionsRequest$HttpPutResponseHopLimit` sets the IP TTL budget of a metadata answer: a container on the instance's default bridge is one hop further away, so it cannot reach the metadata service at a hop limit of 1 and can at 2. The emulator's guest has no container runtime to start that container in: the probe reports `SIM2REAL-ENGINE-NOT-READY` and the guest answers `sh: docker: command not found`, so neither arm of the boundary is observable. The platform provides no containers and no external processes, so the container leg cannot be served in-process today; the hop limit itself is held on the instance and served to the guest, and what is missing is the SECOND OBSERVER the limit discriminates. The guest script also carries `set -x`, which the shared shell session does not perform.

Cause B — a signature verifiable under AWS's published certificate cannot be produced here. The identity document is served and signed (`/latest/dynamic/instance-identity/signature`), and the signature is a real RSASSA-PKCS1-v1_5 signature of the document's own bytes — but under a key this process generates (`state::guest_metadata::signing_key`), because the private half of the certificate AWS publishes for a Region exists only at AWS. A client that verifies the emulator's signature against that published certificate therefore reports `RSA_padding_check_PKCS1_type_1: invalid padding`. Serving this needs the verifier to be pointed at the key the emulator publishes — i.e. an emulator-published certificate for its own signing key — rather than a signature forged under a key nobody here holds.

## Evidence
Cause A — `AssertionError: hop limit 1 on i-…: the guest script was 'Failed' ('Failed'); rc=3 stdout='SIM2REAL-ENGINE-NOT-READY markers=engine-failed,\ninactive\nsh: set -x: this command form is not performed\nsh: syntax error\nsh: docker: command not found …'`.

Cause B — `AssertionError: the instance identity document served to i-… inside the guest is not signed by the key in the AWS public certificate for us-west-2: openssl exited 1 with 'Verification failure … RSA_padding_check_PKCS1_type_1:invalid padding'`.

## Steps to Reproduce
Cause A: RunInstances with `MetadataOptions.HttpPutResponseHopLimit=1`, start a container on the guest's default bridge and read IMDS from it (blocked), then repeat at 2 (served).

Cause B: read `/latest/dynamic/instance-identity/document` and `/latest/dynamic/instance-identity/signature` in the guest and verify the signature with `openssl smime -verify` against the AWS public certificate for the Region.
