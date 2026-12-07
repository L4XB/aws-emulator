Issue-Severity: LOW
Issue-Gap-Class: maintainability
Issue-Commit: 93bfde7e0f443f8056b6f98a0f68338e97fc2614

# GetSnapshotBlock re-derives a block's DataLength, Checksum and ChecksumAlgorithm instead of reading the three the store already persists for it

_Filed: 2026-12-07T15:48:37Z_
_Operation: GetSnapshotBlock | Class: maintainability_

> _Note: this issue was identified against the code base at commit `93bfde7e0f443f8056b6f98a0f68338e97fc2614`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

A block's reported geometry — its length, its Base64 SHA256 checksum and the algorithm that checksum was computed with — is ONE rule in this crate, and `crate::state::BlockEntry` persists all three on the entry at the moment the block is stored (`data_length`, `checksum`, `checksum_algorithm`). The sibling write path reads them straight back off the stored entry and says so in a comment; `GetSnapshotBlock` instead recomputes the checksum over the bytes, recomputes the length from `data.len()`, and hardcodes the algorithm constant, so the same rule is implemented a second time at read time.

The two copies agree today — every `BlockEntry` is built in exactly two places (`PutSnapshotBlock`, which enforces `data.len() == data_length` and computes the checksum over the very bytes it stores, and `StartSnapshot`'s parent inheritance, which clones data and checksum together with `..entry`) — so this is a de-duplication, not a behaviour change. But it is a drift risk with nothing tying the copies together, and it leaves persisted state unread: `BlockEntry.data_length` has no reader anywhere in the crate, and `BlockEntry.checksum_algorithm` has exactly one (the write handler echoing the entry it just stored), which is the one field `GetSnapshotBlock` would otherwise read. A change to how a stored block's checksum or length is derived (a second supported algorithm, a different block size) would have to be made in both places, and the read path would keep reporting the old derivation while the store held the new one.

Fix shape: have `GetSnapshotBlock` answer from the resolved `BlockEntry` (`entry.data_length`, `entry.checksum`, `entry.checksum_algorithm`) exactly as `PutSnapshotBlock` already answers from `stored`, which makes the handler's own comment ("Everything on the wire is derived from the persisted bytes") literally true and removes the second derivation. Every response byte stays identical and every existing test stays green and unchanged.

## Evidence

The persisted fields and what their docs say they are — services/service-com-amazonaws-ebs-ebs/src/state.rs:246-258:
```
pub struct BlockEntry {
    /// The bytes written, verbatim. `GetSnapshotBlock` returns exactly these.
    pub data: Vec<u8>,
    /// The length the write declared, which equals `data.len()`.
    pub data_length: i32,
    /// Base64 SHA256 of [`data`](Self::data), computed when the block was stored.
    pub checksum: String,
    /// The algorithm [`checksum`](Self::checksum) was computed with.
    pub checksum_algorithm: String,
```

Copy 1 — the write path reads those persisted fields back, with the comment stating the rule, services/service-com-amazonaws-ebs-ebs/src/ops/put_snapshot_block.rs:395-400:
```
        // Answer from the stored block, so the checksum on the wire is the one computed
        // over the persisted bytes rather than the one the request carried.
        Ok(PutSnapshotBlockOutput {
            checksum: Some(stored.checksum.clone()),
            checksum_algorithm: Some(stored.checksum_algorithm.clone()),
        })
```
(the same handler is what persists them, put_snapshot_block.rs:368-373: `data: input.block_data, data_length: input.data_length, checksum, checksum_algorithm: CHECKSUM_ALGORITHM_SHA256.to_string(),`)

Copy 2 — the read path derives all three again, services/service-com-amazonaws-ebs-ebs/src/ops/get_snapshot_block.rs:251-259:
```
        // Everything on the wire is derived from the persisted bytes.
        let data = entry.data.clone();
        let data_length = i32::try_from(data.len()).unwrap_or(i32::MAX);
        Ok(GetSnapshotBlockOutput {
            data_length: Some(data_length),
            checksum: Some(checksum_base64_sha256(&data)),
            checksum_algorithm: Some(CHECKSUM_ALGORITHM_SHA256.to_string()),
            block_data: data,
        })
```

That the persisted copies ARE the crate's source of truth everywhere else: `entry.checksum` is what the completion aggregate hashes (services/service-com-amazonaws-ebs-ebs/src/state.rs:402-407, `concatenated.extend_from_slice(&decoded_checksum(&entry.checksum));`) and what the comparison diffs (services/service-com-amazonaws-ebs-ebs/src/ops/list_changed_blocks.rs:343-347, `.is_none_or(|first_block| first_block.checksum != second_block.checksum)`), so only the read path of a single block re-derives it.

That the fields are otherwise unread: a crate-wide search for `\.data_length|\.checksum_algorithm|\.progress` on `BlockEntry` returns only the two write-side sites above (put_snapshot_block.rs:370/372/374 writing them and :399 reading `checksum_algorithm`); nothing reads `data_length` or `progress` at all.

Test coverage that must stay green and unchanged (it pins the exact header values the recompute produces, which the persisted fields carry identically): services/service-com-amazonaws-ebs-ebs/tests/all/snapshot_block_loop.rs:594-609 (asserts the GET response's `x-amz-Data-Length` and `x-amz-Checksum-Algorithm`), services/service-com-amazonaws-ebs-ebs/tests/all/minted_query_tokens.rs:243-256 (the same two headers), services/service-com-amazonaws-ebs-ebs/tests/all/block_tokens_expire_at_their_reported_instant.rs:280-286 (`fetched.header("x-amz-Checksum") == checksum(&expected)`), services/service-com-amazonaws-ebs-ebs/tests/all/changed_blocks_between_snapshots.rs:1074-1078 and a_changed_block_is_a_block_of_the_second_snapshot.rs:111-114 (`x-amz-Data-Length` on blocks reached through the comparison, including inherited ones).

## Steps to Reproduce

1. Open services/service-com-amazonaws-ebs-ebs/src/state.rs:246-258 and read the `BlockEntry` fields `data_length`, `checksum` and `checksum_algorithm` with their docs: the store already holds the block's length, its Base64 SHA256 and the algorithm it was computed with.
2. Open services/service-com-amazonaws-ebs-ebs/src/ops/put_snapshot_block.rs:368-400: the write handler persists those three and then answers from the stored entry (`stored.checksum`, `stored.checksum_algorithm`), with a comment stating that the value on the wire is the one derived from the persisted bytes.
3. Open services/service-com-amazonaws-ebs-ebs/src/ops/get_snapshot_block.rs:251-259: the read handler ignores all three persisted fields and derives the length from `data.len()`, the checksum with a second `checksum_base64_sha256(&data)` call and the algorithm from the `CHECKSUM_ALGORITHM_SHA256` constant.
4. Grep the crate for readers of those fields (`\.data_length`, `\.checksum_algorithm`, `\.progress` on a `BlockEntry`): `data_length` and `progress` have none, and `checksum_algorithm` has only put_snapshot_block.rs:399 — the one field `GetSnapshotBlock` would otherwise read is written and never consulted.
5. Change the stored derivation in one place only (for example store a block's checksum under a second algorithm, or change `SNAPSHOT_BLOCK_SIZE_BYTES`): `GetSnapshotBlock` keeps reporting its own re-derivation while the store holds the new values, and nothing in the crate forces the two copies to agree.
