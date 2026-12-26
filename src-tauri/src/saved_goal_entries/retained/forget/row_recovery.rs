use super::Unavailable;
use std::fs::File;
use uuid::Uuid;

const NAME: &str = "retained-row-recovery";
const MAX_RECORDS: usize = 256;
type Identity = (u64, u64);

#[derive(Clone, Debug, Eq, PartialEq)]
enum Target {
    Match(String),
    Source {
        collection: Uuid,
        consent: Uuid,
        row: String,
        tuple: String,
    },
}

#[derive(Clone, Debug, Eq, PartialEq)]
struct Binding {
    profile: Identity,
    goal: Uuid,
    operation: Uuid,
    target: Target,
}

struct Recovery<'a>(&'a File);

impl<'a> Recovery<'a> {
    fn open(_: &'a File, _: bool) -> Result<Option<Self>, Unavailable> {
        Ok(None)
    }

    fn publish(&self, _: &Binding) -> Result<(), Unavailable> {
        let _ = self.0;
        Err(Unavailable)
    }

    fn inventory(&self) -> Result<Vec<Binding>, Unavailable> {
        Err(Unavailable)
    }
}

#[cfg(test)]
mod tests;
