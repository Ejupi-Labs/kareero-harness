//! llama.cpp b12648 Ubuntu ARM64 members used by the single-model CPU server.
//! Resolve the release's loader links here, never from the user's directory.
use super::Member;

pub(super) const FILES: &[Member] = &[
    Member {
        name: "llama-server",
        size: 73144,
        digest: "94c95e4dd874d6bb1bbd340fb448f262e1d1948d02fd43204b169ce5ca834919",
    },
    Member {
        name: "libllama-server-impl.so",
        size: 7189096,
        digest: "1b6b12cc1c7b78ca38039fc4ce2b8d1f2cd963115e694caaa7eda48f19ac70c2",
    },
    Member {
        name: "libggml-rpc.so",
        size: 337608,
        digest: "ab840d768d9bbe4c1f70c34831b4a65b2017a0be4a02a20612fd76341312a252",
    },
    Member {
        name: "libggml-base.so.1.0.0",
        size: 870320,
        digest: "681b34e8d9eefd5cbbe066b460db5cd5b123723b01eb4d679c0b82aecc25bb90",
    },
    Member {
        name: "libggml-cpu-armv8.0_1.so",
        size: 1004296,
        digest: "86a50ff4273a59e0991e025f605df2e120728d738b01746b1e3988112f5b52ca",
    },
    Member {
        name: "libggml-cpu-armv8.2_1.so",
        size: 1071224,
        digest: "8f17cfb2236174003b1bcc766a255073cdab06c77e041c0d9014b4d6c6162bb2",
    },
    Member {
        name: "libggml-cpu-armv8.2_2.so",
        size: 1071176,
        digest: "b40768c780d0c57b8e9d29f0fa3d771b7c19c208e4ee7076e2a53397ea2c208b",
    },
    Member {
        name: "libggml-cpu-armv8.2_3.so",
        size: 1071704,
        digest: "4e704c22c352d5bad30ba9f6711d30ea32508694bb4fa9e7683370c5919664a8",
    },
    Member {
        name: "libggml-cpu-armv8.6_1.so",
        size: 1072008,
        digest: "c1391c56099f9b386c0a1ff31d102ca35a6f86108e639171f638235dc52a43d5",
    },
    Member {
        name: "libggml-cpu-armv8.6_2.so",
        size: 1072032,
        digest: "ebe372b4e87b3cc2334be809eba52f5f8ebb0e10be1e3ebaf4a64fd9237cdf40",
    },
    Member {
        name: "libggml-cpu-armv9.2_1.so",
        size: 1072048,
        digest: "3b2b40cb57dfaa41af94dae0288588e1af44db5572cc02b1519c71f30d9a6560",
    },
    Member {
        name: "libggml-cpu-armv9.2_2.so",
        size: 1072048,
        digest: "fcf6cbc050a01031d30591158c3e7d71c12ff7b0f30e77ebb5b44decb93fd409",
    },
    Member {
        name: "libggml.so.1.0.0",
        size: 77528,
        digest: "85c28a64805f8d5b9ddc207cac854d333276b4b8be170ec2be5f53a2eae70823",
    },
    Member {
        name: "libllama-common.so.1.0.0",
        size: 6269368,
        digest: "b6a2a952e87c64d462d5ce2f35c321a0b34f3745450865418187f9e9474c5771",
    },
    Member {
        name: "libllama.so.1.0.0",
        size: 5394488,
        digest: "3d5cf81162425e493d0bab1794d7a9ab5b89ce1d77ef444692b5ee75cb2056cf",
    },
    Member {
        name: "libmtmd.so.1.0.0",
        size: 2782024,
        digest: "35d3f21497743501304b76f22efd21c7d11974323f20ed74e913cbba14c20c52",
    },
];

pub(super) const LINKS: &[(&str, &str)] = &[
    ("libggml-base.so", "libggml-base.so.1.0.0"),
    ("libggml-base.so.1", "libggml-base.so.1.0.0"),
    ("libggml.so", "libggml.so.1.0.0"),
    ("libggml.so.1", "libggml.so.1.0.0"),
    ("libllama-common.so", "libllama-common.so.1.0.0"),
    ("libllama-common.so.1", "libllama-common.so.1.0.0"),
    ("libllama.so", "libllama.so.1.0.0"),
    ("libllama.so.1", "libllama.so.1.0.0"),
    ("libmtmd.so", "libmtmd.so.1.0.0"),
    ("libmtmd.so.1", "libmtmd.so.1.0.0"),
];
