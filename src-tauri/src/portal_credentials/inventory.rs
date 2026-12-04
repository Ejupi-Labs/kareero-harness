use super::types::*;
use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
use serde::{Deserialize, Serialize};

const DEFAULT_PAGE_SIZE: u32 = 24;
const MAX_PAGE_SIZE: u32 = 50;
const MAX_SEARCH_CHARS: usize = 128;
const MAX_CURSOR_BYTES: usize = 4096;

#[derive(Default, Deserialize)]
#[serde(default, rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct InventoryRequest {
    pub search: String,
    pub cursor: Option<String>,
    pub page_size: Option<u32>,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Cursor {
    search: String,
    after: Identity,
}

pub(super) struct PageRequest {
    pub search: String,
    pub after: Option<Identity>,
    pub size: u32,
}

impl InventoryRequest {
    pub(super) fn validate(self) -> Result<PageRequest> {
        let size = self.page_size.unwrap_or(DEFAULT_PAGE_SIZE);
        if !(1..=MAX_PAGE_SIZE).contains(&size)
            || self.search.len() > MAX_SEARCH_CHARS * 4
            || self.search.chars().count() > MAX_SEARCH_CHARS
            || self.search.chars().any(char::is_control)
        {
            return Err(Failure::InvalidInput);
        }
        let search = self.search.trim().to_lowercase();
        let after = self
            .cursor
            .as_deref()
            .map(|encoded| {
                if encoded.is_empty() || encoded.len() > MAX_CURSOR_BYTES {
                    return Err(Failure::InvalidInput);
                }
                let bytes = URL_SAFE_NO_PAD
                    .decode(encoded)
                    .map_err(|_| Failure::InvalidInput)?;
                let cursor: Cursor =
                    serde_json::from_slice(&bytes).map_err(|_| Failure::InvalidInput)?;
                if cursor.search != search || cursor.after.clone().canonical()? != cursor.after {
                    return Err(Failure::InvalidInput);
                }
                Ok(cursor.after)
            })
            .transpose()?;
        Ok(PageRequest {
            search,
            after,
            size,
        })
    }
}

impl PageRequest {
    pub fn next_cursor(&self, after: Identity) -> Result<String> {
        let bytes = serde_json::to_vec(&Cursor {
            search: self.search.clone(),
            after,
        })
        .map_err(|_| Failure::Unavailable)?;
        let token = URL_SAFE_NO_PAD.encode(bytes);
        if token.len() > MAX_CURSOR_BYTES {
            return Err(Failure::Unavailable);
        }
        Ok(token)
    }
}
