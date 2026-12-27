//! Durable recorded evidence uses the original sealed files, never a reconstructed copy.
use super::{Failure, Limits, Manifest, open_bounded, safe_leaf};
use crate::saved_cv_inspection::contract::{
    AdmissionReservation, PageSet, SavedBinding, TextEvidence, coverage_commitment,
    page_manifest_digest, sha256,
};
#[cfg(test)]
use crate::saved_cv_inspection::controlled_render::Work;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeMap,
    fs::{self, File, OpenOptions},
    io,
    os::{
        fd::AsRawFd,
        unix::fs::{FileExt, MetadataExt, OpenOptionsExt},
    },
    path::{Path, PathBuf},
};

const MAX_FILES: usize = 512;

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Evidence {
    page_commitment: String,
    parent: Object,
    directory: Object,
    inventory: Inventory,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Inventory {
    render: Object,
    decode: Object,
    members: BTreeMap<String, Object>,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(in crate::saved_cv_inspection) struct Object {
    device: u64,
    inode: u64,
    owner: u32,
    mode: u32,
    length: u64,
    modified: (i64, i64),
    changed: (i64, i64),
}

impl Object {
    fn from(file: &File, directory: bool) -> Result<Self, Failure> {
        let metadata = file.metadata()?;
        // SAFETY: this reads the effective user of this native process.
        let owner = unsafe { libc::geteuid() };
        if metadata.uid() != owner
            || metadata.mode() & 0o7077 != 0
            || if directory {
                !metadata.is_dir()
            } else {
                !metadata.is_file() || metadata.nlink() != 1 || metadata.len() > Limits::PDF
            }
        {
            return Err(Failure::custody());
        }
        Ok(Self {
            device: metadata.dev(),
            inode: metadata.ino(),
            owner,
            mode: metadata.mode(),
            length: if directory { 0 } else { metadata.len() },
            modified: if directory {
                (0, 0)
            } else {
                (metadata.mtime(), metadata.mtime_nsec())
            },
            changed: if directory {
                (0, 0)
            } else {
                (metadata.ctime(), metadata.ctime_nsec())
            },
        })
    }
}

/// Keep each inode alive until the verified attempt has an authenticated handback.
struct Held {
    inventory: Inventory,
    files: BTreeMap<String, File>,
    render: File,
    decode: File,
}

impl Held {
    fn read(root: &File, closed: bool) -> Result<Self, Failure> {
        if closed {
            exact_names(root, &["artifacts.json", "decode", "render"])?;
        }
        let base = descriptor_path(root);
        let render = Evidence::open_directory(&base.join("render"))?;
        let decode = Evidence::open_directory(&base.join("decode"))?;
        exact_names(&render, &["saved.pdf"])?;
        let pdf = open_bounded(&descriptor_path(&render).join("saved.pdf"), Limits::PDF)?;
        let manifest = open_bounded(&base.join("artifacts.json"), Limits::DIAGNOSTIC)?;
        let mut members = BTreeMap::from([
            ("render/saved.pdf".into(), Object::from(&pdf, false)?),
            ("artifacts.json".into(), Object::from(&manifest, false)?),
        ]);
        let mut files = BTreeMap::from([
            ("render/saved.pdf".into(), pdf),
            ("artifacts.json".into(), manifest),
        ]);
        let decoder = descriptor_path(&decode);
        for entry in fs::read_dir(&decoder)? {
            if files.len() == MAX_FILES {
                return Err(Failure::evidence());
            }
            let name = entry?
                .file_name()
                .into_string()
                .map_err(|_| Failure::evidence())?;
            if !safe_leaf(&name) {
                return Err(Failure::evidence());
            }
            let file = open_bounded(&decoder.join(&name), Limits::PDF)?;
            let leaf = format!("decode/{name}");
            members.insert(leaf.clone(), Object::from(&file, false)?);
            files.insert(leaf, file);
        }
        let mut distinct = std::collections::BTreeSet::new();
        let bounded = members.values().try_fold(0_u64, |total, member| {
            if !distinct.insert((member.device, member.inode)) {
                return None;
            }
            total
                .checked_add(member.length)
                .filter(|size| *size <= Limits::OUTPUT)
        });
        if bounded.is_none() {
            return Err(Failure::evidence());
        }
        Ok(Self {
            inventory: Inventory {
                render: Object::from(&render, true)?,
                decode: Object::from(&decode, true)?,
                members,
            },
            files,
            render,
            decode,
        })
    }

    #[cfg(test)]
    fn sync(&self, root: &File, parent: &File) -> Result<(), Failure> {
        for file in self.files.values() {
            file.sync_all()?;
        }
        self.render.sync_all()?;
        self.decode.sync_all()?;
        root.sync_all()?;
        parent.sync_all()?;
        Ok(())
    }

    fn confirms_bytes(&self, leaf: &str, digest: &str) -> Result<(), Failure> {
        let object = self
            .inventory
            .members
            .get(leaf)
            .ok_or_else(Failure::evidence)?;
        let file = self.files.get(leaf).ok_or_else(Failure::evidence)?;
        if &Object::from(file, false)? != object {
            return Err(Failure::custody());
        }
        let mut hash = Sha256::new();
        let mut buffer = [0; 32 * 1024];
        let mut offset = 0;
        while offset < object.length {
            let length = (object.length - offset).min(buffer.len() as u64) as usize;
            file.read_exact_at(&mut buffer[..length], offset)?;
            hash.update(&buffer[..length]);
            offset += length as u64;
        }
        if &Object::from(file, false)? != object || format!("{:x}", hash.finalize()) != digest {
            return Err(Failure::evidence());
        }
        Ok(())
    }
}

fn descriptor_path(directory: &File) -> PathBuf {
    PathBuf::from(format!("/proc/self/fd/{}", directory.as_raw_fd()))
}

fn exact_names(directory: &File, expected: &[&str]) -> Result<(), Failure> {
    let names = fs::read_dir(descriptor_path(directory))?
        .take(expected.len() + 1)
        .map(|entry| entry.map(|entry| entry.file_name()))
        .collect::<Result<std::collections::BTreeSet<_>, _>>()?;
    if names.len() != expected.len()
        || !expected
            .iter()
            .all(|name| names.contains(std::ffi::OsStr::new(name)))
    {
        return Err(Failure::evidence());
    }
    Ok(())
}

#[cfg(test)]
pub(in crate::saved_cv_inspection) struct Sealed {
    root: File,
    staging_parent: File,
    sealed: Held,
}

#[cfg(test)]
impl Sealed {
    pub(in crate::saved_cv_inspection) fn capture(work: &Work) -> Result<Self, Failure> {
        let staging_parent =
            Evidence::open_directory(work.path.parent().ok_or_else(Failure::custody)?)?;
        let root = Evidence::open_directory(&work.path)?;
        let sealed = Held::read(&root, false)?;
        if let Some(captured) = &work.captured_physical {
            let captured = captured.borrow();
            if captured.len() + 2 != sealed.inventory.members.len()
                || captured.iter().any(|(leaf, object)| {
                    object.is_none()
                        || sealed
                            .inventory
                            .members
                            .get(leaf)
                            .map(|file| (file.device, file.inode))
                            != *object
                })
            {
                return Err(Failure::custody());
            }
        }
        Ok(Self {
            root,
            staging_parent,
            sealed,
        })
    }

    pub(in crate::saved_cv_inspection) fn retain(
        &self,
        work: &Work,
        parent: &File,
        page_commitment: String,
    ) -> Result<Evidence, Failure> {
        let root_identity = Object::from(&self.root, true)?;
        let staging_path = work.path.parent().ok_or_else(Failure::custody)?;
        let staging_identity = Object::from(&self.staging_parent, true)?;
        let parent_identity = Object::from(parent, true)?;
        if root_identity.device != parent_identity.device
            || root_identity == parent_identity
            || Object::from(&Evidence::open_directory(staging_path)?, true)? != staging_identity
            || Object::from(&Evidence::open_directory(&work.path)?, true)? != root_identity
            || Held::read(&self.root, false)?.inventory != self.sealed.inventory
        {
            return Err(Failure::custody());
        }

        // SAFETY: the name is fixed, and the caller owns the live directory descriptor.
        if unsafe { libc::mkdirat(parent.as_raw_fd(), c"pages".as_ptr(), 0o700) } != 0 {
            return Err(io::Error::last_os_error().into());
        }
        let destination = Evidence::open_directory(&descriptor_path(parent).join("pages"))?;
        let directory = Object::from(&destination, true)?;
        for leaf in [c"render", c"decode", c"artifacts.json"] {
            rename_without_replacement(&self.root, &destination, leaf)?;
        }
        let retained = Held::read(&destination, true)?;
        let mut moved = retained.inventory.clone();
        // Moving the manifest name can update ctime on the original inode.
        // No decoder member or PDF inode is renamed individually.
        moved
            .members
            .get_mut("artifacts.json")
            .ok_or_else(Failure::custody)?
            .changed = self.sealed.inventory.members["artifacts.json"].changed;
        if moved != self.sealed.inventory {
            return Err(Failure::custody());
        }
        retained.sync(&destination, parent)?;
        self.root.sync_all()?;
        self.staging_parent.sync_all()?;
        if Object::from(&Evidence::open_directory(staging_path)?, true)? != staging_identity
            || Object::from(&Evidence::open_directory(&work.path)?, true)? != root_identity
        {
            return Err(Failure::custody());
        }
        let evidence = Evidence {
            page_commitment,
            parent: parent_identity,
            directory,
            inventory: retained.inventory,
        };
        evidence.open(parent)?;
        Ok(evidence)
    }

    #[cfg(test)]
    pub(in crate::saved_cv_inspection) fn members(&self) -> &BTreeMap<String, Object> {
        &self.sealed.inventory.members
    }
}

#[cfg(test)]
fn rename_without_replacement(
    from: &File,
    to: &File,
    leaf: &std::ffi::CStr,
) -> Result<(), Failure> {
    // SAFETY: both descriptors and the fixed name are live, and the rename cannot replace a target.
    if unsafe {
        libc::renameat2(
            from.as_raw_fd(),
            leaf.as_ptr(),
            to.as_raw_fd(),
            leaf.as_ptr(),
            libc::RENAME_NOREPLACE,
        )
    } != 0
    {
        return Err(io::Error::last_os_error().into());
    }
    Ok(())
}

impl Evidence {
    pub(in crate::saved_cv_inspection) fn open_directory(path: &Path) -> Result<File, Failure> {
        let file = OpenOptions::new()
            .read(true)
            .custom_flags(libc::O_DIRECTORY | libc::O_NOFOLLOW)
            .open(path)?;
        Object::from(&file, true)?;
        Ok(file)
    }

    fn open(&self, parent: &File) -> Result<(File, Held), Failure> {
        if Object::from(parent, true)? != self.parent {
            return Err(Failure::custody());
        }
        let root = Self::open_directory(&descriptor_path(parent).join("pages"))?;
        let held = Held::read(&root, true)?;
        if Object::from(&root, true)? != self.directory || held.inventory != self.inventory {
            return Err(Failure::custody());
        }
        Ok((root, held))
    }

    #[cfg(test)]
    pub(in crate::saved_cv_inspection) fn pdf_path(
        &self,
        parent: &File,
    ) -> Result<PathBuf, Failure> {
        self.open(parent)?;
        Ok(descriptor_path(parent).join("pages/render/saved.pdf"))
    }

    #[cfg(test)]
    pub(crate) fn validate(
        &self,
        parent: &File,
        binding: &SavedBinding,
        pages: &PageSet,
    ) -> Result<(), Failure> {
        self.validated_root(parent, binding, pages).map(|_| ())
    }

    pub(crate) fn validate_result(
        &self,
        parent: &File,
        reservation: &AdmissionReservation,
        text: &TextEvidence,
        pages: &PageSet,
    ) -> Result<(), Failure> {
        let binding = &reservation.request.binding;
        if !text.valid_for(&reservation.attempt_id, &binding.content_digest)
            || !text.matches
            || pages.key.attempt_id != reservation.attempt_id
            || reservation.requested_configuration != pages.render.configuration_digest
            || text.output_digest != pages.key.output_digest
            || text.comparison_digest != pages.key.comparison_digest
            || text.artifact_manifest_digest != pages.render.artifact_manifest_digest
        {
            return Err(Failure::evidence());
        }
        let (_, manifest) = self.validated_root(parent, binding, pages)?;
        if manifest.request != reservation.request || manifest.text != text.ordered_text_digest {
            return Err(Failure::evidence());
        }
        Ok(())
    }

    fn validated_root(
        &self,
        parent: &File,
        binding: &SavedBinding,
        pages: &PageSet,
    ) -> Result<(File, Manifest), Failure> {
        if !pages.valid()
            || self.page_commitment != coverage_commitment(binding, pages)
            || !pages.text_matches
            || !pages.coverage_complete
            || page_manifest_digest(pages) != pages.key.page_set_digest
        {
            return Err(Failure::evidence());
        }
        let (root, held) = self.open(parent)?;
        let manifest = Manifest::read_at(
            &descriptor_path(&root).join("."),
            &pages.key.attempt_id,
            pages.render.artifact_manifest_digest.as_deref(),
            binding,
            true,
        )
        .ok_or_else(Failure::evidence)?;
        if manifest.pages != pages.pages
            || manifest.configuration != pages.render.configuration_digest
            || manifest.pdf != pages.key.output_digest
            || manifest.comparison != pages.key.comparison_digest
        {
            return Err(Failure::evidence());
        }
        held.confirms_bytes(
            "artifacts.json",
            pages
                .render
                .artifact_manifest_digest
                .as_deref()
                .ok_or_else(Failure::evidence)?,
        )?;
        held.confirms_bytes("render/saved.pdf", &manifest.pdf)?;
        for (leaf, digest) in &manifest.files {
            held.confirms_bytes(&format!("decode/{leaf}"), digest)?;
        }
        if Object::from(&held.render, true)? != self.inventory.render
            || Object::from(&held.decode, true)? != self.inventory.decode
        {
            return Err(Failure::custody());
        }
        self.open(parent)?;
        Ok((root, manifest))
    }

    pub(crate) fn page(
        &self,
        parent: &File,
        binding: &SavedBinding,
        pages: &PageSet,
        ordinal: u32,
    ) -> Option<(Vec<u8>, String)> {
        let (root, _) = self.validated_root(parent, binding, pages).ok()?;
        let page = pages
            .pages
            .get(usize::try_from(ordinal.checked_sub(1)?).ok()?)?;
        let width = pages.pages.len().to_string().len();
        let decode = Self::open_directory(&descriptor_path(&root).join("decode")).ok()?;
        let directory = descriptor_path(&decode);
        let image = self.read_member(
            &directory,
            &format!("page-{ordinal:0width$}.png"),
            Limits::PDF,
        )?;
        let text = self.read_member(
            &directory,
            &format!("text-{ordinal}.txt"),
            Limits::TEXT as u64,
        )?;
        if sha256(&image) != page.key.image_digest || sha256(&text) != page.key.text_digest {
            return None;
        }
        self.open(parent).ok()?;
        Some((image, String::from_utf8(text).ok()?))
    }

    fn read_member(&self, directory: &Path, leaf: &str, limit: u64) -> Option<Vec<u8>> {
        use io::Read;
        let file = open_bounded(&directory.join(leaf), limit).ok()?;
        let expected = self.inventory.members.get(&format!("decode/{leaf}"))?;
        if &Object::from(&file, false).ok()? != expected {
            return None;
        }
        let mut bytes = Vec::new();
        (&file).take(limit + 1).read_to_end(&mut bytes).ok()?;
        (bytes.len() as u64 <= limit && &Object::from(&file, false).ok()? == expected)
            .then_some(bytes)
    }

    #[cfg(test)]
    pub(in crate::saved_cv_inspection) fn members(
        &self,
        parent: &File,
    ) -> Result<&BTreeMap<String, Object>, Failure> {
        self.open(parent)?;
        Ok(&self.inventory.members)
    }
}
