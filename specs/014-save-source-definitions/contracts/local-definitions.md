# Save, find, use and remove on this device

Keep `preview_vacancy_source` unchanged. The new `visit_saved_vacancy_sources` command has a separate main-window-only permission. Admit a JSON object with the single member `input` on the local main window. Accept only the exact sets of fields below. Reject raw bytes, extra members, malformed types, unbounded fields and other callers before reaching storage. Runtime work uses bounded background execution. Neither a role label nor a source name is an authority.

An Entry has exactly `id`, `mode`, `definition` and `role` from the [record model](../data-model.md). Definition is the structured object returned by the existing trial. All objects below are closed.

| Input fields | Successful result | Required check |
| --- | --- | --- |
| `operation` equal to `list` | `state` equal to `listed` and `entries` | Read all entries in stable order. Reject duplicates, overflow or any invalid row. Create nothing. |
| `operation` equal to `save`, `trial`, `expected`, `role` | `state` equal to `saved`, `entry` and boolean `created` | Trial is the exact prior SourceInput. Expected is its structured definition. Repeat the strict native check and require a complete, nonempty preview with no diagnostic and exactly those rules. Derive mode from the real check. Never trust a claimed origin or accept a result instead of a trial. |
| `operation` equal to `open` and `entry` | `state` equal to `opened` and that same `entry` | Confirm a full match, including the UUID. No change or new trial. |
| `operation` equal to `remove` and `entry` | `state` equal to `removed` and its original `id` | Verify every field inside the write transaction. Remove exactly one original only on confirmation. |

A refused operation returns only a `state` of `invalid`, `stale`, `full` or `unavailable`. Return `unconfirmed` for a write whose effect is uncertain. On a lost, malformed, timed-out or mismatched reply, treat a write as unconfirmed and a read as unavailable. Never report success based solely on a name or an earlier preview. Show the person how to check the library again. No automatic replay. Failure messages expose no raw example, path, exception or stored record.

## Interaction

Offer an optional role and Save definition only while a complete nonempty check still matches its inputs. Show the device and data boundary before the action. Keep the original result, copied text and progress behavior. When a newer trial replaces a result, a pending write may still have taken effect. Never attach a late result to the newer trial.

Opening Saved definitions exposes the search and collection without replacing editors. Search is local, trimmed and case-insensitive across name, platform and role. Show version, origin, claimed publisher, access, role and all five mappings. Use and Remove each identify the targeted entry. Provide a named confirmation with Cancel for a removal or replacement of nonempty editors. Returning from a prompt preserves the draft and keeps the originating action reachable. A pending action cannot move to a successor on a held key. Only the current confirmed Open may fill supplied mode, replace editor state, clear earlier pages and results and focus the fresh sample field. Do not start a check.

Refreshing the library never creates a mapping or grants access. On removal, send focus to the next suitable visible entry or the library search if the removed control owned focus. Leave focus alone when the person has moved elsewhere. Close or dispose without a later reply editing the next workspace.
