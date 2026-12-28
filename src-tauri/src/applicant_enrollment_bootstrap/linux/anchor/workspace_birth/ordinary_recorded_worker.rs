//! The disposable recorded-claim actor can qualify exactly two originals
//! against an installed selection. No caller supplies a tool or a digest.
use super::{Caller, Entries, Offers, Uuid, request, require_disposable_publication_account};
use crate::{
    campaign_materials_commands::inspection::inspect_page_request,
    saved_cv_inspection::{
        contract::SavedBinding, controlled_render::Artifacts, installed_toolchain::Selection,
    },
};
use serde_json::{Value, json};
use std::{ffi::OsStr, path::Path, sync::Arc};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Profile {
    Controlled,
    Installed,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Case {
    pub(super) profile: Profile,
    pub(super) flowing: bool,
}

impl Case {
    pub(super) fn parse(selector: &OsStr) -> Option<Self> {
        let (profile, flowing) = match selector.to_str()? {
            "short" => (Profile::Controlled, false),
            "multipage" => (Profile::Controlled, true),
            "installed-short" => (Profile::Installed, false),
            "installed-multipage" => (Profile::Installed, true),
            _ => return None,
        };
        Some(Self { profile, flowing })
    }

    pub(super) fn selected() -> Self {
        std::env::var_os("KAREERO_CONTROLLED_RECORDED_WORD")
            .as_deref()
            .and_then(Self::parse)
            .expect("an explicit recorded Word exercise is required")
    }

    pub(super) fn open(self) -> Worker {
        let installed = match self.profile {
            Profile::Controlled => None,
            Profile::Installed => {
                require_disposable_publication_account().expect("private disposable account");
                Some(Selection::installed().expect("exact installed Word profile"))
            }
        };
        Worker { installed }
    }
}

pub(super) struct Worker {
    pub(super) installed: Option<Selection>,
}

impl Worker {
    pub(super) fn verified(&self) -> Option<String> {
        match &self.installed {
            Some(selection) => selection.verified_configuration().ok().map(str::to_owned),
            None => Artifacts {
                root: Path::new("/"),
            }
            .configuration()
            .ok(),
        }
    }

    pub(super) fn configuration(&self) -> String {
        self.verified().expect("exact recorded Word configuration")
    }
}

// Use the ordinary Check and passive command body on each cold entry.
// The independent artifact read supplies the expected result, never a grant.
pub(super) struct View<'a> {
    root: &'a Path,
    entries: Arc<Entries>,
    offers: Arc<Offers>,
    request_id: Uuid,
    view_id: Uuid,
}

impl<'a> View<'a> {
    pub(super) fn check(
        root: &'a Path,
        goal: &str,
        reference: &Value,
        binding: &SavedBinding,
        digest: &str,
    ) -> Self {
        let entries = Arc::new(Entries::default());
        let offers = Arc::new(Offers::default());
        let caller = Caller {
            window: "main".into(),
            profile: root.to_path_buf(),
        };
        entries
            .accept_goal(
                &caller,
                entries.begin_open().unwrap(),
                Uuid::parse_str(goal).unwrap(),
            )
            .unwrap();
        let request_id = Uuid::new_v4();
        let checked = request(
            root,
            &entries,
            &offers,
            false,
            json!({"action":"check_pages", "requestId":request_id, "reference":reference}),
            "pages_available",
        );
        let view_id = Uuid::parse_str(checked["viewId"].as_str().unwrap()).unwrap();
        assert_ne!(view_id, request_id);
        assert_eq!(
            checked,
            json!({"state":"pages_available", "binding":binding, "viewId":view_id,
            "reservationDigest":digest})
        );
        Self {
            root,
            entries,
            offers,
            request_id,
            view_id,
        }
    }

    fn invoke(&self, input: Value) -> Option<Value> {
        tauri::async_runtime::block_on(inspect_page_request(
            || Some(self.root.to_path_buf()),
            "main",
            &self.entries,
            &self.offers,
            &input,
        ))
    }

    pub(super) fn read(&self, query: &Value) -> Option<Value> {
        self.invoke(json!({"viewId":self.view_id, "query":query}))
    }

    pub(super) fn close(self, metadata: &Value) {
        assert!(
            self.invoke(json!({"action":"retire","requestId":self.request_id}))
                .is_none()
        );
        assert!(self.read(metadata).is_none());
        self.entries.teardown("main");
    }
}
