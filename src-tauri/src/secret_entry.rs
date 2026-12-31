//! Where a person types a secret: a window Kareero opens. The value goes only
//! to native code, and the page never receives it.
use provider_connections::{connection_setup::EnteredSecret, vault::SecretPurpose};
use serde::Serialize;
use tauri::AppHandle;

/// How a secret is entered on this system, as the portal password list reports
/// it. It is fixed when Kareero is built.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct SecretEntry {
    native_entry: bool,
    terminal_entry: bool,
}

#[tauri::command]
pub(crate) fn get_secret_entry() -> SecretEntry {
    SecretEntry {
        native_entry: cfg!(any(windows, target_os = "linux")),
        terminal_entry: cfg!(unix),
    }
}

/// Ask in this system's window. Called from a worker thread, which waits for
/// the answer; never from the asynchronous runtime.
#[cfg(target_os = "linux")]
pub(crate) fn ask(app: AppHandle, purpose: SecretPurpose) -> EnteredSecret {
    use gtk::prelude::*;
    use provider_connections::connection_setup::ConnectFailure;
    use tauri::Manager;

    let (sender, receiver) = std::sync::mpsc::sync_channel(1);
    let owner = app.clone();
    app.run_on_main_thread(move || {
        // A visible main window is enough: the person may already be in the
        // browser, copying the key.
        let parent = owner
            .get_webview_window("main")
            .and_then(|main| main.gtk_window().ok())
            .filter(|parent| parent.is_visible() && !parent.in_destruction());
        let answer = move |entered| {
            let _ = sender.send(entered);
        };
        match parent {
            Some(parent) => {
                window::open(parent.upcast_ref(), purpose, answer);
            }
            None => answer(Err(ConnectFailure::EntryUnavailable)),
        }
    })
    .map_err(|_| ConnectFailure::EntryUnavailable)?;
    // No answer means that Kareero is closing, and the window with it.
    receiver.recv().unwrap_or(Err(ConnectFailure::Cancelled))
}

#[cfg(windows)]
pub(crate) fn ask(_: AppHandle, purpose: SecretPurpose) -> EnteredSecret {
    use provider_connections::{Failure, connection_setup::ConnectFailure};

    provider_connections::vault::prompt_windows_secret(purpose).map_err(|failure| match failure {
        Failure::Cancelled => ConnectFailure::Cancelled,
        Failure::InvalidInput => ConnectFailure::SecretUnusable,
        _ => ConnectFailure::EntryUnavailable,
    })
}

/// Settings offers no window here, so a request for one is refused.
#[cfg(not(any(windows, target_os = "linux")))]
pub(crate) fn ask(_: AppHandle, _: SecretPurpose) -> EnteredSecret {
    Err(provider_connections::connection_setup::ConnectFailure::Unsupported)
}

#[cfg(target_os = "linux")]
mod window {
    use std::{cell::Cell, rc::Rc};

    use gtk::{ResponseType, prelude::*};
    use provider_connections::{
        connection_setup::{ConnectFailure, EnteredSecret},
        vault::{SecretPurpose, Unusable, usable_secret},
    };
    use zeroize::Zeroizing;

    /// The parts of the open window which a person acts on.
    pub(super) struct SecretWindow {
        #[cfg(test)]
        pub(super) dialog: gtk::Dialog,
        #[cfg(test)]
        pub(super) field: gtk::Entry,
        #[cfg(test)]
        pub(super) problem: gtk::Label,
    }

    fn texts(purpose: SecretPurpose) -> [&'static str; 4] {
        match purpose {
            SecretPurpose::OpenAiApiKey => [
                "Connect OpenAI",
                "Paste your OpenAI API key. Kareero keeps it in your computer’s password store.",
                "API key",
                "Save key",
            ],
            SecretPurpose::GoogleClientSecret => [
                "Connect Gmail",
                "Paste the client secret that Google gave you with your client ID. Kareero keeps it in your computer’s password store, then opens Google in your browser.",
                "Client secret",
                "Continue",
            ],
        }
    }

    /// Open the window over `parent` and call `answer` exactly once.
    pub(super) fn open(
        parent: &gtk::Window,
        purpose: SecretPurpose,
        answer: impl FnOnce(EnteredSecret) + 'static,
    ) -> SecretWindow {
        let [title, explanation, name, accept] = texts(purpose);
        let dialog = gtk::Dialog::with_buttons(
            Some(title),
            Some(parent),
            gtk::DialogFlags::MODAL | gtk::DialogFlags::DESTROY_WITH_PARENT,
            &[
                ("Cancel", ResponseType::Cancel),
                (accept, ResponseType::Accept),
            ],
        );
        let explanation = gtk::Label::new(Some(explanation));
        let label = gtk::Label::new(Some(name));
        let problem = gtk::Label::new(None);
        for text in [&explanation, &label, &problem] {
            text.set_line_wrap(true);
            text.set_max_width_chars(50);
            text.set_xalign(0.0);
        }
        let field = gtk::Entry::new();
        field.set_visibility(false);
        field.set_input_purpose(gtk::InputPurpose::Password);
        field.set_activates_default(true);
        label.set_mnemonic_widget(Some(&field));
        let area = dialog.content_area();
        area.set_spacing(8);
        area.set_border_width(12);
        for part in [
            explanation.upcast_ref::<gtk::Widget>(),
            label.upcast_ref(),
            field.upcast_ref(),
            problem.upcast_ref(),
        ] {
            area.add(part);
        }
        dialog.set_default_response(ResponseType::Accept);
        dialog.set_response_sensitive(ResponseType::Accept, false);
        field.connect_changed({
            let dialog = dialog.clone();
            move |field| {
                dialog.set_response_sensitive(ResponseType::Accept, field.text_length() > 0);
            }
        });

        let answer = Rc::new(Cell::new(Some(answer)));
        dialog.connect_response({
            let (answer, field, problem) = (answer.clone(), field.clone(), problem.clone());
            move |dialog, response| {
                let entered = if response == ResponseType::Accept {
                    let typed = Zeroizing::new(field.text().to_string());
                    match usable_secret(purpose, &typed) {
                        Ok(value) => Ok(value),
                        Err(unusable) => {
                            problem.set_text(match unusable {
                                Unusable::Characters => "This is empty, too long, or has a space or a character that cannot be used. Copy it again and paste it here.",
                                Unusable::ClientId => "This is the client ID. Paste the client secret.",
                            });
                            problem.show();
                            field.grab_focus();
                            return;
                        }
                    }
                } else {
                    Err(ConnectFailure::Cancelled)
                };
                field.set_text("");
                if let Some(answer) = answer.take() {
                    answer(entered);
                }
                // SAFETY: the window is not used after this. Other owners of
                // the widget keep only their references.
                unsafe { dialog.destroy() };
            }
        });
        // The window can also end with its parent, without a response.
        dialog.connect_destroy(move |_| {
            if let Some(answer) = answer.take() {
                answer(Err(ConnectFailure::Cancelled));
            }
        });
        dialog.show_all();
        problem.hide();
        field.grab_focus();
        SecretWindow {
            #[cfg(test)]
            dialog,
            #[cfg(test)]
            field,
            #[cfg(test)]
            problem,
        }
    }

    #[cfg(test)]
    mod tests {
        use super::*;
        use std::cell::RefCell;

        type Answers = Rc<RefCell<Vec<Result<String, ConnectFailure>>>>;

        fn opened(parent: &gtk::Window, purpose: SecretPurpose) -> (SecretWindow, Answers) {
            let answers = Answers::default();
            let kept = answers.clone();
            let window = open(parent, purpose, move |entered| {
                kept.borrow_mut()
                    .push(entered.map(|value| value.to_string()));
            });
            (window, answers)
        }

        /// GTK may be used from one thread only, so one test covers the window.
        #[test]
        #[ignore = "needs a display: run alone, under a virtual X server"]
        fn the_window_answers_once_and_keeps_an_unusable_value_open() {
            gtk::init().unwrap();
            let parent = gtk::Window::new(gtk::WindowType::Toplevel);
            parent.show_all();

            for response in [ResponseType::Cancel, ResponseType::DeleteEvent] {
                let (window, answers) = opened(&parent, SecretPurpose::OpenAiApiKey);
                window.dialog.response(response);
                assert_eq!(*answers.borrow(), [Err(ConnectFailure::Cancelled)]);
            }
            // Escape and the close button, as GTK delivers them.
            for escape in [true, false] {
                let (window, answers) = opened(&parent, SecretPurpose::OpenAiApiKey);
                if escape {
                    window.dialog.emit_by_name::<()>("close", &[]);
                } else {
                    window.dialog.close();
                }
                while gtk::events_pending() {
                    gtk::main_iteration();
                }
                assert_eq!(*answers.borrow(), [Err(ConnectFailure::Cancelled)]);
            }

            let (window, answers) = opened(&parent, SecretPurpose::GoogleClientSecret);
            assert!(window.dialog.is_modal());
            assert_eq!(window.dialog.transient_for().as_ref(), Some(&parent));
            assert!(!window.field.property::<bool>("visibility"));
            let save = window
                .dialog
                .widget_for_response(ResponseType::Accept)
                .unwrap();
            assert!(!save.is_sensitive());
            assert!(!window.problem.is_visible());
            for (bad, sentence) in [
                ("synthetic secret", "has a space"),
                (
                    "synthetic.apps.googleusercontent.com",
                    "This is the client ID.",
                ),
            ] {
                window.field.set_text(bad);
                assert!(save.is_sensitive());
                window.dialog.response(ResponseType::Accept);
                assert!(window.problem.is_visible());
                assert!(window.problem.text().contains(sentence));
                assert!(answers.borrow().is_empty());
            }
            window.field.set_text(" synthetic-secret ");
            window.dialog.response(ResponseType::Accept);
            assert_eq!(*answers.borrow(), [Ok("synthetic-secret".to_owned())]);
            assert_eq!(window.field.text(), "");

            // Closing Kareero destroys the parent and the window with it.
            let (_window, answers) = opened(&parent, SecretPurpose::OpenAiApiKey);
            // SAFETY: the parent is not used after this.
            unsafe { parent.destroy() };
            assert_eq!(*answers.borrow(), [Err(ConnectFailure::Cancelled)]);
        }
    }
}
