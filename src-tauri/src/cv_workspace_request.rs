//! Optional Linux first use, before WebKit or any service can create the workspace.

use crate::applicant_enrollment_bootstrap::linux::anchor::PreparedWorkspace;
use gtk::{ResponseType, prelude::*};
use std::{
    cell::Cell,
    ffi::OsString,
    os::unix::ffi::OsStrExt,
    path::{Path, PathBuf},
    rc::Rc,
};

#[cfg(test)]
mod tests;

const SELECTOR: &str = "--prepare-cv-inspection-workspace";
const QUESTION: &str = "Use this new workspace for CV inspection records?";
const OVERVIEW: &str = "Kareero will create a new workspace and an empty local store for application materials. This keeps the original records needed to check saved CVs later.";
const LATER: &str =
    "You can choose whether to set up CV inspection records later. Page inspection is unavailable.";
const INTERRUPTED: &str = "If setup stops partway through, some folders or files may remain.";
const CONTINUING: &str = "Continue to Today skips this step. If Today creates a workspace first, you can’t add these original records to it later.";
const TODAY: &str = "Continue to Today";
const CREATE: &str = "Create workspace";
const HELD: &str = "Kareero could not confirm a new workspace for CV records.";
const PRESERVE: &str = "Your existing workspace may already be in use, or setup may have stopped. Keep any local files in place. You can continue to Today.";

#[derive(Debug, PartialEq, Eq)]
enum Request {
    Ordinary,
    Review,
    Invalid,
}

fn request(arguments: impl IntoIterator<Item = OsString>) -> Request {
    let mut args = arguments.into_iter();
    let Some(first) = args.next() else {
        return Request::Ordinary;
    };
    if first == SELECTOR {
        return if args.next().is_none() {
            Request::Review
        } else {
            Request::Invalid
        };
    }
    if std::iter::once(first).chain(args).any(|arg| {
        let bytes = arg.as_os_str().as_bytes();
        bytes == SELECTOR.as_bytes()
            || bytes
                .strip_prefix(SELECTOR.as_bytes())
                .is_some_and(|tail| tail.starts_with(b"="))
    }) {
        Request::Invalid
    } else {
        Request::Ordinary
    }
}

struct Locations<'a> {
    configuration: &'a str,
    workspace: &'a str,
    directories: Vec<&'a str>,
}

// Never display lossy paths or allow a location to supply markup, false
// line breaks or direction overrides that could disguise the final name.
fn location(path: &Path) -> Option<&str> {
    let text = path.to_str()?;
    (path.is_absolute()
        && !text.chars().any(|c| {
            c.is_control()
                || matches!(c, '\u{061c}' | '\u{200e}' | '\u{200f}' |
            '\u{2028}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
        }))
    .then_some(text)
}

fn locations<'a>(
    configuration: &'a Path,
    workspace: &'a Path,
    missing: &'a [PathBuf],
) -> Option<Locations<'a>> {
    Some(Locations {
        configuration: location(configuration)?,
        workspace: location(workspace)?,
        directories: missing
            .iter()
            .map(|directory| location(directory))
            .collect::<Option<_>>()?,
    })
}

#[derive(Debug, PartialEq, Eq)]
enum Choice {
    Continue,
    Create,
    Unavailable,
}

#[derive(Debug, PartialEq, Eq)]
enum Outcome {
    Continued,
    Created,
    Held,
}

fn decision(response: ResponseType, expired: bool) -> Choice {
    if expired {
        Choice::Unavailable
    } else if response == ResponseType::Accept {
        Choice::Create
    } else {
        Choice::Continue
    }
}

fn finish(choice: Choice, create: impl FnOnce() -> bool) -> Outcome {
    match choice {
        Choice::Continue => Outcome::Continued,
        Choice::Unavailable => Outcome::Held,
        Choice::Create => {
            if create() {
                Outcome::Created
            } else {
                Outcome::Held
            }
        }
    }
}

fn paragraph(text: &str, selectable: bool) -> gtk::Label {
    let label = gtk::Label::new(Some(text));
    label.set_line_wrap(true);
    label.set_line_wrap_mode(gtk::pango::WrapMode::WordChar);
    label.set_max_width_chars(55);
    label.set_xalign(0.0);
    label.set_selectable(selectable);
    label
}

fn heading(text: &str) -> gtk::Label {
    let label = paragraph(text, false);
    // Headings are static strings. All account paths remain plain text.
    label.set_markup(&format!("<b>{}</b>", gtk::glib::markup_escape_text(text)));
    label
}

fn field(parent: &gtk::Box, name: &str, value: &str) {
    let group = gtk::Box::new(gtk::Orientation::Vertical, 3);
    group.pack_start(&heading(name), false, false, 0);
    let path = paragraph(value, true);
    if let Some(accessible) = path.accessible() {
        accessible.set_description(name);
    }
    group.pack_start(&path, false, false, 0);
    parent.pack_start(&group, false, false, 0);
}

fn shell(title: &str) -> (gtk::Dialog, gtk::Box) {
    let dialog = gtk::Dialog::new();
    dialog.set_title("Kareero · CV inspection records");
    dialog.set_modal(true);
    dialog.set_default_size(488, 400);
    dialog.set_position(gtk::WindowPosition::Center);
    if let Some(accessible) = dialog.accessible() {
        accessible.set_name(title);
    }
    let area = dialog.content_area();
    area.set_border_width(14);
    area.set_spacing(12);
    let scroll = gtk::ScrolledWindow::new(gtk::Adjustment::NONE, gtk::Adjustment::NONE);
    scroll.set_policy(gtk::PolicyType::Never, gtk::PolicyType::Automatic);
    scroll.set_min_content_height(100);
    let content = gtk::Box::new(gtk::Orientation::Vertical, 12);
    content.set_margin_end(8);
    content.set_margin_bottom(6);
    content.pack_start(&heading(title), false, false, 0);
    scroll.add(&content);
    area.pack_start(&scroll, true, true, 0);
    (dialog, content)
}

// A vertical pair keeps both decisions reachable at large text sizes.
// An explicit button activation is the sole source of Accept.
fn show(dialog: &gtk::Dialog, can_create: bool) {
    let choices = gtk::Box::new(gtk::Orientation::Vertical, 8);
    let today = gtk::Button::with_label(TODAY);
    today.set_can_default(true);
    let weak = dialog.downgrade();
    today.connect_clicked(move |_| {
        if let Some(dialog) = weak.upgrade() {
            dialog.response(ResponseType::Cancel);
        }
    });
    choices.pack_start(&today, false, false, 0);
    if can_create {
        let create = gtk::Button::with_label(CREATE);
        let weak = dialog.downgrade();
        create.connect_clicked(move |_| {
            if let Some(dialog) = weak.upgrade() {
                dialog.response(ResponseType::Accept);
            }
        });
        choices.pack_start(&create, false, false, 0);
    }
    dialog.content_area().pack_start(&choices, false, false, 0);
    dialog.set_default(Some(&today));
    today.grab_focus();
    dialog.show_all();
}

fn held() {
    let (dialog, content) = shell(HELD);
    content.pack_start(&paragraph(PRESERVE, false), false, false, 0);
    dialog.set_default_size(460, 235);
    show(&dialog, false);
    dialog.run();
    dialog.close();
}

fn review(prepared: &PreparedWorkspace) -> Choice {
    let Some(paths) = locations(
        prepared.configuration_path(),
        prepared.workspace_path(),
        prepared.missing_directories(),
    ) else {
        return Choice::Unavailable;
    };
    let (dialog, content) = shell(QUESTION);
    content.pack_start(&paragraph(OVERVIEW, false), false, false, 0);
    field(&content, "Workspace", paths.workspace);
    field(&content, "Configuration", paths.configuration);
    if !paths.directories.is_empty() {
        field(
            &content,
            "Additional private folders to create",
            &paths.directories.join("\n"),
        );
    }
    for line in [INTERRUPTED, LATER, CONTINUING] {
        content.pack_start(&paragraph(line, false), false, false, 0);
    }

    // GTK initialization and widget construction are outside the consent
    // boundary. Verify both original routes again just before showing them.
    let Some(remaining) = prepared.remaining_review_time() else {
        dialog.close();
        return Choice::Unavailable;
    };
    let expired = Rc::new(Cell::new(false));
    let elapsed = Rc::clone(&expired);
    let weak = dialog.downgrade();
    let timer = gtk::glib::timeout_add_local_once(remaining, move || {
        elapsed.set(true);
        if let Some(dialog) = weak.upgrade() {
            dialog.response(ResponseType::Close);
        }
    });
    show(&dialog, true);
    let response = dialog.run();
    if !expired.get() {
        timer.remove();
    }
    dialog.close();
    decision(response, expired.get())
}

/// Called from the final sandboxed main thread before any ordinary services.
/// Only malformed use of this selector stops startup. Every other outcome
/// releases the native creator before allowing Today to open.
pub fn before_today(arguments: impl IntoIterator<Item = OsString>) -> Option<u8> {
    match request(arguments) {
        Request::Ordinary => return None,
        Request::Invalid => return Some(2),
        Request::Review => (),
    }
    let candidate = PreparedWorkspace::prepare();
    if gtk::init().is_err() {
        return None;
    }
    let outcome = match candidate {
        Ok(prepared) => finish(review(&prepared), || prepared.confirm().is_ok()),
        Err(_) => Outcome::Held,
    };
    if outcome == Outcome::Held {
        held();
    }
    None
}
