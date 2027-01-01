//! End a save that a stopped process left behind. The crate of the ordinary stores
//! does it; its cases, which kill real saves of this application, stay here.

pub(crate) use ordinary_store::stopped_save::end_stopped_save;

#[cfg(test)]
pub(crate) use ordinary_store::stopped_save::Refusal;
#[cfg(test)]
pub(crate) mod tests;
