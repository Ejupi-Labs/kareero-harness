"""Build inputs for the private Linux visit. No filesystem, CLI or runtime switch.

The packaging supervisor selects a clean, pinned revision and supplies just these
blobs. It must compare the complete derivative tree with verify() before building.
Only that isolated copy can install the reviewed handlers.
"""
from hashlib import sha256
import json

BASE = {
    "src/main.ts": "82d5b9298a4f7b108a0602486dd33e149e102a0635462d6e0cf0ddc8a8c5fcd6",
    "src-tauri/src/lib.rs": "328807282c2be3a93d3c07d4fc6e99a74bbd88c03473a5d8f1c88443840ac97f",
    "src-tauri/src/retained_entries/command_bridge.rs": "c964d7d556bb038e27f9825b67fc563ccca27c4c59ced702ec541d967de6e949",
    "src-tauri/src/saved_goal_entries/retained.rs": "2dfdb8a4fc35df1d4584add1aaf9e6a0c196564b5aa115104a5754c39a3f66db",
    "src-tauri/crates/panta-source/src/transport.rs": "656479166c723f7a031d16ed399d0be4c141ef65d67471144451b518491f211b",
    "src-tauri/Cargo.toml": "49465175fc468b984f78bf66ad4464de6cd2956ee32e3e137061f9e51a846198",
    "src-tauri/capabilities/main.json": "54f739898bce17ed8bb1ddb74e6ba0f40ece36d2a893077d1e6fb484720b32f8"
}
COMMANDS = (
    "requests::probe_retained_panta_history",
    "requests::review_retained_panta_first",
    "requests::dismiss_retained_panta_first",
    "requests::confirm_retained_panta_first",
    "requests::open_retained_panta_first",
    "display_requests::display_retained_panta_first",
    "display_requests::dismiss_retained_panta_display",
    "display_requests::keep_retained_panta_row",
    "display_requests::review_retained_panta_forget",
    "display_requests::cancel_retained_panta_forget",
    "display_requests::confirm_retained_panta_forget",
    "display_requests::check_retained_panta_forget",
    "recovery_requests::list_retained_destination_checks",
    "recovery_requests::check_retained_destination",
    "recovery_requests::review_retained_destination_ack",
    "recovery_requests::ack_retained_destination_check",
    "recovery_requests::cancel_retained_destination_ack",
)


def replace_once(text, before, after):
    if text.count(before) != 1:
        raise ValueError("unexpected source shape")
    return text.replace(before, after)


def changes(base):
    if (type(base) is not dict or set(base) != set(BASE)
            or any(type(content) is not bytes or sha256(content).hexdigest() != BASE[name]
                   for name, content in base.items())):
        raise ValueError("unexpected build input")

    source = {path: value.decode("utf-8") for path, value in base.items()}
    manifest = source.pop("src-tauri/src/retained_entries/command_bridge.rs")
    if len(set(COMMANDS)) != 17 or any(manifest.count("\n            " + command + ",\n") != 1
                                       for command in COMMANDS):
        raise ValueError("unreviewed handler")

    desktop = "src-tauri/src/lib.rs"
    shelf = "            retained_entries::list_retained_panta_collections,\n"
    registrations = "".join("            retained_entries::" + item + ",\n" for item in COMMANDS)
    source[desktop] = replace_once(source[desktop], shelf, shelf + registrations)

    permission = "allow-controlled-retained-search"
    path = "src-tauri/capabilities/main.json"
    previous = '    "allow-person-retained-search",\n'
    source[path] = replace_once(source[path], previous, previous + '    "' + permission + '",\n')
    names = [item.split("::")[1] for item in COMMANDS]
    source["src-tauri/permissions/controlled-search.toml"] = (
        '[[permission]]\nidentifier = "' + permission + '"\n'
        'description = "Use the isolated first-page receiver from the bundled main window."\n'
        'commands.allow = ' + json.dumps(names) + '\n'
    )

    ui = "src/main.ts"
    imports = """import { invoke } from '@tauri-apps/api/core';
import { createRetainedSearchRequests } from './retained-search-requests';
import { createRetainedSearchActions } from './retained-search-actions';
import { createRetainedDestinationChecks } from './retained-destination-checks';
"""
    source[ui] = imports + replace_once(source[ui], "if (root) mountApp(root);", """if (root) mountApp(root, {
  retainedSearch: entry => createRetainedSearchRequests(entry, invoke),
  retainedSearchActions: entry => createRetainedSearchActions(entry, invoke),
  retainedDestinationChecks: entry => createRetainedDestinationChecks(entry, invoke),
});""")

    cargo = "src-tauri/Cargo.toml"
    source[cargo] = replace_once(
        source[cargo], 'panta-source = { path = "crates/panta-source" }',
        'panta-source = { path = "crates/panta-source", features = ["fixture-responses"] }',
    )
    dispatch = "src-tauri/src/saved_goal_entries/retained.rs"
    owner = replace_once(source[dispatch], "enum Dispatch {\n    Provider,\n    #[cfg(test)]\n", "enum Dispatch {\n")
    owner = replace_once(owner, "self.confirm_retained_with(caller, handle, consent, Dispatch::Provider)",
                         """self.confirm_retained_fixture(
            caller,
            handle,
            consent,
            std::net::SocketAddr::from(([127, 0, 0, 1], 37641)),
        )""")
    owner = replace_once(owner, "            Dispatch::Provider => charge.launch_first(authorize),\n"
                         "            #[cfg(test)]\n", "")
    source[dispatch] = replace_once(owner, "    #[cfg(test)]\n    pub(crate) fn confirm_retained_fixture(",
                                    "    pub(crate) fn confirm_retained_fixture(")

    transport = "src-tauri/crates/panta-source/src/transport.rs"
    io = replace_once(source[transport], """                Destination::Provider => Ok(Self {
                    client: client()?,
                    url: original,
                    until,
                    #[cfg(any(test, feature = "fixture-responses"))]
                    first_polls: None,
                }),""", "                Destination::Provider => Err(ReadFailure::InvalidRequest),")
    io = replace_once(io, "                    if !receiver.ip().is_loopback() {",
                      """                    if *receiver != std::net::SocketAddr::from(([127, 0, 0, 1], 37641))
                        || original.as_str()
                            != "https://withpanta.com/api/v1/jobs?q=synthetic+engineer&limit=5&engagement=internship"
                    {""")
    # Emit one fixed token only at the actual first poll, not at review,
    # reservation or response. The parent matches the process and drains the
    # diagnostic separately from the receiver's request counts.
    poll = "            let first = future.as_mut().poll(cx);\n"
    source[transport] = replace_once(io, poll, poll + r'''            let _ = std::io::Write::write_all(
                &mut std::io::stderr().lock(),
                b"KAREERO_RETAINED_FIRST_POLL\n",
            );
''')
    return {path: text.encode("utf-8") for path, text in source.items()}


def verify(base, differences):
    expected = changes(base)
    if (type(differences) is not dict or set(differences) != set(expected)
            or any(type(value) is not bytes or expected[path] != value for path, value in differences.items())):
        raise ValueError("unexpected controlled build delta")
