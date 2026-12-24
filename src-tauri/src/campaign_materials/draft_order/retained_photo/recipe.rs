//! The view can select framing, but never supplies pixels or an export recipe.
use super::{Error, layout_preview};
use crate::campaign_materials::{Draft, Provenance, evidence_digest, required_option, valid_id};
use base64::{Engine as _, engine::general_purpose::STANDARD};
use cv_photo::{Asset, CaptureInfo, Crop, Dimensions, PhotoMode, RenderedPhoto, SourceKind};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use uuid::Uuid;

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Mode {
    Fit,
    Crop,
}
impl From<Mode> for PhotoMode {
    fn from(mode: Mode) -> Self {
        match mode {
            Mode::Fit => Self::Fit,
            Mode::Crop => Self::Crop,
        }
    }
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Square {
    pub x: u32,
    pub y: u32,
    pub side: u32,
}
impl From<Square> for Crop {
    fn from(s: Square) -> Self {
        Self {
            x: s.x,
            y: s.y,
            side: s.side,
        }
    }
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
enum Format {
    Jpeg,
    Png,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct Photo {
    pub asset_id: Uuid,
    width: u32,
    height: u32,
    format: Format,
    orientation: u8,
    pub mode: Mode,
    pub crop: Square,
}

impl Photo {
    pub(super) fn captured(asset: &Asset) -> Self {
        let info = asset.info();
        let crop = asset.centered_crop();
        Self {
            asset_id: Uuid::new_v4(),
            width: info.oriented_dimensions.width,
            height: info.oriented_dimensions.height,
            format: match info.source_kind {
                SourceKind::Jpeg => Format::Jpeg,
                SourceKind::Png => Format::Png,
            },
            orientation: info.orientation,
            mode: Mode::Fit,
            crop: Square {
                x: crop.x,
                y: crop.y,
                side: crop.side,
            },
        }
    }

    fn dimensions(self) -> Dimensions {
        Dimensions {
            width: self.width,
            height: self.height,
        }
    }

    pub(super) fn validate(self) -> Result<(), Error> {
        if !valid_id(self.asset_id)
            || !(1..=8).contains(&self.orientation)
            || !(64..=4096).contains(&self.width)
            || !(64..=4096).contains(&self.height)
            || self.crop.side < 64
            || self.crop.side > self.width.min(self.height)
            || self.crop.x > self.width - self.crop.side
            || self.crop.y > self.height - self.crop.side
        {
            return Err(Error::InvalidRequest);
        }
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct StoredPhoto {
    pub photo: Photo,
    source_bytes: usize,
    source_sha256: [u8; 32],
    source_width: u32,
    source_height: u32,
    rgb_sha256: [u8; 32],
}

impl StoredPhoto {
    pub(super) fn new(photo: Photo, asset: &Asset) -> Self {
        let info = asset.info();
        Self {
            photo,
            source_bytes: info.source_bytes,
            source_sha256: info.source_sha256,
            source_width: info.source_dimensions.width,
            source_height: info.source_dimensions.height,
            rgb_sha256: info.rgb_sha256,
        }
    }

    pub(super) fn reframed(self, photo: Photo) -> Self {
        Self { photo, ..self }
    }
    pub(super) fn info(self) -> Result<CaptureInfo, Error> {
        let photo = self.photo;
        photo.validate().map_err(|_| Error::StoreUnavailable)?;
        let oriented_dimensions = photo.dimensions();
        let source_dimensions = Dimensions {
            width: self.source_width,
            height: self.source_height,
        };
        let expected = if photo.orientation >= 5 {
            Dimensions {
                width: self.source_height,
                height: self.source_width,
            }
        } else {
            source_dimensions
        };
        if expected != oriented_dimensions
            || self.source_bytes == 0
            || self.source_bytes > cv_photo::MAX_INPUT_BYTES
        {
            return Err(Error::StoreUnavailable);
        }
        Ok(CaptureInfo {
            source_kind: match photo.format {
                Format::Jpeg => SourceKind::Jpeg,
                Format::Png => SourceKind::Png,
            },
            source_bytes: self.source_bytes,
            source_sha256: self.source_sha256,
            source_dimensions,
            orientation: photo.orientation,
            oriented_dimensions,
            rgb_sha256: self.rgb_sha256,
        })
    }
}

/// Keep the exact original "off" JSON and digest class on untouched documents.
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Legacy {
    Off,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(untagged, deny_unknown_fields)]
pub(crate) enum Decision {
    Original(Legacy),
    Edited {
        generation: Uuid,
        #[serde(deserialize_with = "required_option")]
        choice: Option<Photo>,
    },
}

impl Decision {
    pub(crate) fn version(self) -> u8 {
        match self {
            Self::Original(_) => 1,
            Self::Edited { .. } => 2,
        }
    }
    pub(crate) fn choice(self) -> Option<Photo> {
        match self {
            Self::Original(_) => None,
            Self::Edited { choice, .. } => choice,
        }
    }
    pub(crate) fn valid(self) -> bool {
        match self {
            Self::Original(_) => true,
            Self::Edited { generation, choice } => {
                valid_id(generation) && choice.is_none_or(|p| p.validate().is_ok())
            }
        }
    }
}

/// This evidence remains local to the immutable review. In particular a public
/// history response never includes source digests, bytes or EXIF metadata.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct Evidence {
    original: StoredPhoto,
    pub anchor: usize,
    anchor_digest: String,
    selected: [u32; 4],
    embedded: [u32; 2],
    pub width_emu: u32,
    pub height_emu: u32,
    flattened: [u8; 32],
    png: [u8; 32],
}

impl Evidence {
    fn with_hashes(
        original: StoredPhoto,
        draft: &Draft,
        flattened: [u8; 32],
        png: [u8; 32],
    ) -> Result<Self, Error> {
        let photo = original.photo;
        let info = original.info()?;
        let m = cv_photo::photo_metrics(
            info.oriented_dimensions,
            photo.mode.into(),
            photo.crop.into(),
        )
        .map_err(|_| Error::StoreUnavailable)?;
        let rect = m.source_rect;
        // A retained CV has no confirmed Contact role yet. Bind the last
        // real full-width occurrence and the first body occurrence, not a title.
        let first = draft
            .paragraphs
            .iter()
            .position(|p| matches!(p.provenance, Provenance::Fact { .. }))
            .ok_or(Error::ReviewUnavailable)?;
        let anchor = first.checked_sub(1).ok_or(Error::ReviewUnavailable)?;
        let anchor_digest = evidence_digest(&(anchor, &draft.paragraphs[anchor..=first]))
            .map_err(|_| Error::StoreUnavailable)?;
        Ok(Self {
            original,
            anchor,
            anchor_digest,
            selected: [rect.x, rect.y, rect.width, rect.height],
            embedded: [m.embedded_dimensions.width, m.embedded_dimensions.height],
            width_emu: m.width_emu,
            height_emu: m.height_emu,
            flattened,
            png,
        })
    }
    fn verify_recipe(
        &self,
        choice: Option<Photo>,
        draft: &Draft,
        bytes: &[u8],
    ) -> Result<Dimensions, Error> {
        let expected = Self::with_hashes(
            self.original,
            draft,
            self.flattened,
            Sha256::digest(bytes).into(),
        )
        .map_err(|_| Error::StoreUnavailable)?;
        if *self != expected || choice != Some(self.original.photo) {
            return Err(Error::StoreUnavailable);
        }
        Ok(Dimensions {
            width: self.embedded[0],
            height: self.embedded[1],
        })
    }

    pub(crate) fn verify(
        &self,
        choice: Option<Photo>,
        draft: &Draft,
        bytes: &[u8],
    ) -> Result<(), Error> {
        let dimensions = self.verify_recipe(choice, draft, bytes)?;
        cv_photo::verify_embedded_png(bytes, dimensions, self.flattened)
            .map_err(|_| Error::StoreUnavailable)
    }

    pub(crate) fn saved_preview(
        &self,
        choice: Option<Photo>,
        draft: &Draft,
        bytes: &[u8],
    ) -> Result<Vec<u8>, Error> {
        let dimensions = self.verify_recipe(choice, draft, bytes)?;
        cv_photo::preview_embedded_png(bytes, dimensions, self.flattened)
            .map_err(|_| Error::StoreUnavailable)
    }
}

pub(super) fn preview(asset: &Asset) -> Result<String, Error> {
    // The local editor clips this sanitized whole-image preview as the user
    // moves the pending crop. Only confirmed pixels are sent to Word.
    let bytes = asset
        .preview(PhotoMode::Fit, asset.centered_crop())
        .map_err(|_| Error::ReviewUnavailable)?
        .png;
    Ok(STANDARD.encode(bytes))
}

pub(super) fn compose(
    input: &layout_preview::Input,
    current: &mut layout_preview::Composition,
    retained: StoredPhoto,
    asset: &Asset,
) -> Result<Evidence, Error> {
    let photo = retained.photo;
    if retained.info()? != *asset.info() {
        return Err(Error::StoreUnavailable);
    }
    let rendered: RenderedPhoto = asset
        .render(photo.mode.into(), photo.crop.into())
        .map_err(|_| Error::ReviewUnavailable)?;
    let proof = Evidence::with_hashes(
        retained,
        &current.draft,
        rendered.png_rgb_sha256,
        Sha256::digest(&rendered.png).into(),
    )?;
    if proof.embedded
        != [
            rendered.png_dimensions.width,
            rendered.png_dimensions.height,
        ]
        || proof.width_emu != rendered.metrics.width_emu
        || proof.height_emu != rendered.metrics.height_emu
    {
        return Err(Error::StoreUnavailable);
    }
    current.include_photo(input, &rendered)?;
    Ok(proof)
}
