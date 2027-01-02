# Saved files of earlier versions

Each folder is the private data folder, or a part of it, written by an earlier public version. Every person, employer and word in it is invented. Do not edit these files and do not make them again with newer code: they stand for what people already have on disk.

| Folder | Public commit | Test which wrote it |
| --- | --- | --- |
| `reviewed-letter-and-cv` | `2a3a8248c0b0` | `campaign::tests::generated_letter_uses_confirmed_sources_and_joins_the_original_cv_for_two_occupations` |
| `entered-packet` | `2a3a8248c0b0` | `vacancy_service::tests::packet_tests::retain_synthetic_word_documents` |
| `imported-history` | `2a3a8248c0b0` | `career_history_drafts::tests::kind_revision_previews_then_saves_a_new_source_bound_draft` |
| `edited-letter-and-cv` | `05bb5206b659` | `keep_a_profile_with_an_edited_cv_and_letter`, added by the patch |
| `ordered-cv` | `f10f1888f6de` | `keep_a_profile_with_a_saved_cv_order`, added by the patch |

The search records (`campaigns.sqlite3`) are left out. Reading a saved document does not use them.

## Layouts with and without a saved file

The store of reviewed materials (`campaign-reviewed-materials.sqlite3`) has had layouts 1 to 7, and today's is 7. `reviewed-letter-and-cv` holds layout 1, `ordered-cv` layout 2 (two orders of one CV, one saved change and one waiting) and `edited-letter-and-cv` layout 5. Layouts 3, 4 and 6 have no saved file. For every earlier layout, the test `every_earlier_layout_keeps_every_row_when_upgraded` in `src/campaign_materials/storage_schema.rs` makes an empty store from today's table definitions, puts one invented row in every table, upgrades it and compares every row. It does not show that today's code reads what an earlier version wrote in those layouts.

## How they were made

Export the commit with `git archive <commit>` into an empty folder, make `dist/index.html` there (the build only needs it to exist) and apply `generators/<commit>.patch`. The patches change tests only: they keep what a test wrote. Then run, in that folder, with `OUT` an empty folder for each command:

```sh
# 2a3a8248c0b0
KAREERO_MATERIALS_PREP_ROOT=$OUT KAREERO_MATERIALS_PREP_GOAL=3f1c2b7a-5d0e-4b6a-9a51-8c2d4e6f7a10 \
KAREERO_MATERIALS_LOST_REVIEW=9b2d4c11-7e35-4f68-a0c2-5d8e1f3a6b47 \
  cargo test --manifest-path src-tauri/Cargo.toml -p kareero --lib -- --exact \
  campaign::tests::generated_letter_uses_confirmed_sources_and_joins_the_original_cv_for_two_occupations
KAREERO_KEEP_PROFILE=$OUT cargo test --manifest-path src-tauri/Cargo.toml -p kareero --lib -- --ignored --exact \
  vacancy_service::tests::packet_tests::retain_synthetic_word_documents
KAREERO_HISTORY_KIND_WRITE_ROOT=$OUT cargo test --manifest-path src-tauri/Cargo.toml -p kareero --lib -- --exact \
  career_history_drafts::tests::kind_revision_previews_then_saves_a_new_source_bound_draft

# 05bb5206b659
KAREERO_KEEP_PROFILE=$OUT cargo test --manifest-path src-tauri/Cargo.toml -p kareero --lib \
  keep_a_profile_with_an_edited_cv_and_letter

# f10f1888f6de
KAREERO_KEEP_PROFILE=$OUT cargo test --manifest-path src-tauri/Cargo.toml -p kareero --lib \
  keep_a_profile_with_a_saved_cv_order
```

The files were written on Linux. The Word files inside them keep the byte which names that system, so a test which writes such a file again compares its parts, not its bytes, elsewhere.
