use super::{Component, Roles};

const WRITER: &str = "libreoffice-core-26.8.4.1-1.fc45.aarch64";
const POPPLER_UTILS: &str = "poppler-utils-26.08.0-2.fc45.aarch64";
const POPPLER: &str = "poppler-26.08.0-2.fc45.aarch64";
const SANDBOX: &str = "bubblewrap-0.13.1-1.fc45.aarch64";
const FONT: &str = "liberation-serif-fonts-2.1.5-16.fc45.noarch";

const fn member(
    role: Roles,
    package: &'static str,
    path: &'static str,
    size: u64,
    mode: u32,
    digest: &'static str,
) -> Component<'static> {
    Component {
        role,
        package,
        path,
        size,
        mode,
        digest,
    }
}

// Frozen candidate manifest. Paths are relative to the held system root, with no lookup.
pub(super) const MANIFEST: [Component<'static>; 16] = [
    member(
        Roles::Launcher,
        WRITER,
        "usr/lib64/libreoffice/program/soffice",
        6_625,
        0o755,
        "727e5531fddd569f38b9c67e65743de66379b17166adada0406b18a1c640a9da",
    ),
    member(
        Roles::Splash,
        WRITER,
        "usr/lib64/libreoffice/program/oosplash",
        69_264,
        0o755,
        "241785e42475a55f46ceeb2a917e39a119a13bcdce04975421e972b1c2303cc4",
    ),
    member(
        Roles::Writer,
        WRITER,
        "usr/lib64/libreoffice/program/soffice.bin",
        68_976,
        0o755,
        "4c800726c646b1910186162408e8173d3052b063c4113665128b08112f17d8fd",
    ),
    member(
        Roles::WriterLibrary,
        WRITER,
        "usr/lib64/libreoffice/program/libswlo.so",
        19_344_416,
        0o755,
        "fdc8a653945baeab67cc3fd860eac3da86b1c68d80d48836fb7274d3eb8aa9b4",
    ),
    member(
        Roles::WriterFilter,
        WRITER,
        "usr/lib64/libreoffice/program/libpdffilterlo.so",
        339_208,
        0o755,
        "fc89d014f62dd482bd17c336c0b3a59bfb9522a14227978b9d7fc4c22eb679d2",
    ),
    member(
        Roles::VclLibrary,
        WRITER,
        "usr/lib64/libreoffice/program/libvcllo.so",
        10_697_848,
        0o755,
        "bb3c15c4623b0433e56fa9593fb290dec6a85585fb08f064e91d3787d2163831",
    ),
    member(
        Roles::WriterVersion,
        WRITER,
        "usr/lib64/libreoffice/program/versionrc",
        344,
        0o644,
        "745f01b95201fd399f297227434595c9534576f30587e356424472ef5b63d99c",
    ),
    member(
        Roles::Sandbox,
        SANDBOX,
        "usr/bin/bwrap",
        135_688,
        0o755,
        "7b8d7459169a4af3b2f6de70225ac4287ea6e73955d360f5d2e645d7bc2daaef",
    ),
    member(
        Roles::PageInfo,
        POPPLER_UTILS,
        "usr/bin/pdfinfo",
        70_704,
        0o755,
        "3da94a71c2b2ef79c824ad5158e3a2267519d9264cd499fad51a92c361663752",
    ),
    member(
        Roles::PageText,
        POPPLER_UTILS,
        "usr/bin/pdftotext",
        70_192,
        0o755,
        "ea08acc735b8fa35d2f17d53301b0551e6e98360bf98d9c95d246cae8b6e23f9",
    ),
    member(
        Roles::PageImage,
        POPPLER_UTILS,
        "usr/bin/pdftoppm",
        69_832,
        0o755,
        "7e5ccf208728aed92475408ce10a81fa6aaf25583f8e0f84b57c45e026bfc8e8",
    ),
    member(
        Roles::PageFonts,
        POPPLER_UTILS,
        "usr/bin/pdffonts",
        69_440,
        0o755,
        "f9e9bee6ee542adff4db7ad9b69649a56d05b8a153d9465c407ebe22d24305d9",
    ),
    member(
        Roles::PageRuns,
        POPPLER_UTILS,
        "usr/bin/pdftohtml",
        138_056,
        0o755,
        "4454f62e5579c5a76c336418e6fcb5edf67dbbe13bc077076a5befdc48dc1055",
    ),
    member(
        Roles::DecoderLibrary,
        POPPLER,
        "usr/lib64/libpoppler.so.163.0.0",
        3_886_592,
        0o755,
        "fb4fb168f87d1d4bed995f1e11a68872dd99a8978d39073eb1788ba2bf33dcd0",
    ),
    member(
        Roles::RegularFont,
        FONT,
        "usr/share/fonts/liberation-serif-fonts/LiberationSerif-Regular.ttf",
        393_576,
        0o644,
        "058ea80864aef09a23f45cbec2bb5400bc3dfbdea01c3f10538a21fcb497fb74",
    ),
    member(
        Roles::BoldFont,
        FONT,
        "usr/share/fonts/liberation-serif-fonts/LiberationSerif-Bold.ttf",
        370_096,
        0o644,
        "d754ba427cfe0bca54ae052384baa8f842da5bd6550ad4da024ac441e7a7d5ce",
    ),
];

// This binds the proposed fixed worker policy. Recognizing the files cannot attest a running worker.
pub(super) const POLICY: &str = r#"distribution=Fedora 45; architecture=Linux aarch64
writer=-env:UserInstallation=file:///work/profile --headless --nologo --nodefault --norestore --infilter=Office Open XML Text --convert-to pdf:writer_pdf_Export --outdir /work/render /work/saved.docx
page-info=pdfinfo full ordered page range -box
page-text=pdftotext -raw -enc UTF-8; pdftotext -bbox-layout -cropbox -enc UTF-8
page-image=pdftoppm -cropbox -r 144 -png
page-fonts=pdffonts; page-runs=pdftohtml -xml -fontfullname -hidden -noroundcoord -enc UTF-8
fonts=<fontconfig><dir>/work/fonts</dir><cachedir>/work/home/cache</cachedir><alias><family>Times New Roman</family><prefer><family>Liberation Serif</family></prefer></alias></fontconfig>
font-attribution=regular and bold face index zero; fallback must be proved; no other effective faces
worker=offline contained tree; private home and profile; read-only input and fonts; originally empty output; held PDF and independent original recheck
limits=writer 60 seconds; whole decoder 60 seconds; 128 pages; PDF 33554432 bytes; text 524288 bytes; diagnostics 8388608 bytes; total 134217728 bytes; 4000000 pixels per page; 128000000 pixels total
"#;

#[cfg(test)]
#[test]
#[ignore = "requires the exact Fedora ARM64 inspection packages and a managed ordinary account"]
fn recognizes_the_expected_installed_members_without_launching_a_process() {
    assert_eq!(
        std::env::var("KAREERO_VERIFY_INSTALLED_INSPECTION_COMPONENTS").as_deref(),
        Ok("1"),
    );
    // SAFETY: this reads the current test process's effective user ID.
    assert_ne!(unsafe { libc::geteuid() }, 0);
    let selected = super::Selection::installed().unwrap();
    assert!(super::valid_hash(
        selected.verified_configuration().unwrap()
    ));
}
