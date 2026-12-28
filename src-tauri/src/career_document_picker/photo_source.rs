//! A selected pathname is only a way to acquire the original regular object.
//! Keep its independently checked name and descriptor through capture.
use crate::vacancies::VacancyError;
use cv_photo::MAX_INPUT_BYTES;
use std::{io::Read, path::Path};

#[cfg(unix)]
mod unix;
#[cfg(windows)]
mod windows;
#[cfg(unix)]
use unix::BoundSource;
#[cfg(windows)]
use windows::BoundSource;

pub(super) fn unavailable() -> VacancyError {
    VacancyError::new("photo_unavailable")
}

#[derive(Clone, Copy, Eq, PartialEq)]
pub(super) enum SourcePoint {
    DescriptorPinned,
    BytesRead,
}

#[cfg(any(unix, windows))]
pub(super) fn with_photo_bytes<T>(
    path: &Path,
    is_current: impl Fn() -> bool,
    mut observe: impl FnMut(SourcePoint) -> Result<(), VacancyError>,
    capture: impl FnOnce(&[u8]) -> Result<T, VacancyError>,
) -> Result<T, VacancyError> {
    if !is_current() || !path.is_absolute() {
        return Err(unavailable());
    }
    let source = BoundSource::open(path)?;
    observe(SourcePoint::DescriptorPinned)?;
    if !is_current() || !source.current() {
        return Err(unavailable());
    }
    let len = source.len();
    if len == 0 || len > MAX_INPUT_BYTES as u64 {
        return Err(unavailable());
    }
    let len = usize::try_from(len).map_err(|_| unavailable())?;
    let mut bytes = Vec::new();
    bytes.try_reserve_exact(len).map_err(|_| unavailable())?;
    bytes.resize(len, 0);
    let mut reader = source.file();
    reader.read_exact(&mut bytes).map_err(|_| unavailable())?;
    let mut extra = [0];
    if reader.read(&mut extra).map_err(|_| unavailable())? != 0 {
        return Err(unavailable());
    }
    observe(SourcePoint::BytesRead)?;
    if !is_current() || !source.current() {
        return Err(unavailable());
    }
    let result = capture(&bytes);
    drop(bytes);
    if !source.current() || !is_current() {
        return Err(unavailable());
    }
    result
}

#[cfg(not(any(unix, windows)))]
pub(super) fn with_photo_bytes<T>(
    _path: &Path,
    _is_current: impl Fn() -> bool,
    _observe: impl FnMut(SourcePoint) -> Result<(), VacancyError>,
    _capture: impl FnOnce(&[u8]) -> Result<T, VacancyError>,
) -> Result<T, VacancyError> {
    Err(unavailable())
}
