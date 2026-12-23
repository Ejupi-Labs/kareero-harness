//! Deliberate local letter review within the existing Campaign material operation.
use super::*;
use super::local_letter::LocalLetter;
use super::local_letter_preparation::{Expected, Intent, PublicDirection};

#[derive(Clone,Debug,Serialize)]
#[serde(rename_all="camelCase")]
pub(crate) struct Projection {
    pub(crate) letter: LocalLetter,
    pub(crate) direction: PublicDirection,
}

pub(crate) fn expected(_config: &Path, _root: &Path, _request: &Request)->Result<Expected, Error>{
    Err(Error::ReviewUnavailable)
}

pub(crate) fn prepare(_reviews:&Reviews,_config:&Path,_root:&Path,_request:&Request,_intent:&Intent)->Result<Review,Error>{
    Err(Error::ReviewUnavailable)
}

fn original_bytes(_letter:&LocalLetter)->Result<Vec<u8>,Error>{
    Err(Error::ReviewUnavailable)
}

pub(crate) fn present(_reviews:&Reviews,_config:&Path,_root:&Path,_operation:&Operation)->Result<Review,Error>{
    Err(Error::ReviewUnavailable)
}

pub(crate) fn save(_reviews:&Reviews,_config:&Path,_root:&Path,_operation:&Operation)->Result<StoredDocument,Error>{
    Err(Error::ReviewUnavailable)
}

pub(crate) fn check(_config:&Path,_root:&Path,_operation:&Operation)->Result<Option<StoredDocument>,Error>{
    Err(Error::ReviewUnavailable)
}

#[cfg(all(test, target_os = "linux"))]
mod tests;
