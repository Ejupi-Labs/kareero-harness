# Plan · Identify the desktop code license

[Specification](spec.md) · [Tasks](tasks.md) · [Verification](quickstart.md)

## Approach

Review the written package before implementation. Establish the official bytes and inspect `README.md`, `package.json`, `package-lock.json`, `src-tauri/Cargo.toml`, all local crate manifests, the vendor tree, `src/assets/NOTICE.md` and icon inputs. Make a minimal root license and scope statement and align first-party metadata only. Preserve the existing GNU example, dependency selections, vendored metadata and all separately held rights. Coordinate README integration with the separately owned contributor guide and verify links again on the assembled tree.

## Constitution check

The change states one independently testable source behavior, does not alter local data or authority, and binds platform and distribution claims to evidence. Independent review precedes implementation; both implementation leads and independent QA assess the exact assembled candidate. Any changed material input invalidates affected verdicts. There is no publication authorization in this package. No exception is proposed.

## Verification and boundary

Use [quickstart](quickstart.md) in an independent clean tree. Compare original and candidate metadata, locks and notices; inspect actual build inputs rather than assuming all source files are shipped. Run the existing locked metadata, build and test workflow on the candidate and record unavailable checks. Artifact-specific inventories and cross-repository distribution acceptance belong to the parent; source adoption alone does not establish redistribution rights or release readiness.
