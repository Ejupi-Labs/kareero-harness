# Research for Career Profile Facts

## First-use interaction

**Decision**. Place one optional Career profile action on Today, with a profile view, editor and review in the same shell. Preserve the existing goal route, motion and brand. Borrow the CareerOS Local Vault's explicit saving and source-adjacent evidence placement and KAR-9's project-first hypothesis. Keep Add available for a simple list so Project and Employment can coexist. Each item retains its own source and revision.

**Rationale**. A person without a role can record something real and recognize the path on return. An isolated review state makes confirmation intelligible. In-session synthetic suggestion injection tests the same UI boundary without a data source or extra production route.

**Alternatives considered**. A mandatory first-use wizard interferes with Today. Additional global navigation or a profile completion score introduces decisions beyond this first-use behavior.

## Storage and rollback

**Decision**. Store confirmed profile facts in one owned SQLite file using the existing native local-data location, bundled SQLite and durability conventions. [Native contract](contracts/profile-facts-ipc.md)

**Rationale**. The current [goal store](../../src-tauri/src/goal_store.rs) checks the exact v1 schema and rejects additional user objects. The separate file protects existing goal access both during profile use and when reverting to the baseline. A read of an absent profile remains empty and leaves the file absent.

**Alternatives considered**. Migrating `goals.sqlite3` would require changing the goal validator and rollback semantics. Frontend persistence cannot supply the authorized native receipt or trustworthy cold-return proof.

## Confirmation evidence

**Decision**. Pin the reviewed payload and attempt identity. Commit the selected fact revision and its immutable minimal receipt together. A receipt can bind a prior operation when that fact has advanced. Only the current version of each fact keeps plaintext. [Data model](data-model.md)

**Rationale**. Competing edits can have identical values. Value equality or an unchanged base cannot independently establish whether one attempt committed or is still running. Per-fact revision and operation checks make duplicates safe and identify what succeeded without coupling unrelated facts.

**Alternatives considered**. Keeping the last operation only cannot recover a superseded commit. Copying plaintext history is unnecessary for operation correlation. Automatically retrying after a transport failure can race the original invocation.
