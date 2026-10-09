use gtk::prelude::*;

use crate::application::Application;
use crate::paged::{PagedModel, Status};

pub struct StatusStack {
    pub stack: gtk::Stack,
}

fn status_page(icon: &str, title: &str, description: &str) -> adw::StatusPage {
    adw::StatusPage::builder()
        .icon_name(icon)
        .title(title)
        .description(description)
        .build()
}

fn spinner() -> adw::Spinner {
    let spinner = adw::Spinner::new();
    spinner.set_size_request(32, 32);
    spinner.set_halign(gtk::Align::Center);
    spinner.set_valign(gtk::Align::Center);
    spinner
}

impl StatusStack {
    pub fn new(content: &impl IsA<gtk::Widget>, icon: &str, empty_title: &str) -> Self {
        let stack = gtk::Stack::new();
        stack.set_transition_type(gtk::StackTransitionType::Crossfade);
        stack.add_named(&spinner(), Some("loading"));
        let syncing = status_page(
            "emblem-synchronizing-symbolic",
            "Syncing Your Library",
            "Your library is being copied from Apple Music. This takes a minute the first time.",
        );
        syncing.set_child(Some(&spinner()));
        stack.add_named(&syncing, Some("syncing"));
        stack.add_named(
            &status_page(
                "dialog-password-symbolic",
                "Sign In to See Your Library",
                "Sign in to Apple Music in the window applemusicd opens, then come back here.",
            ),
            Some("signed-out"),
        );
        stack.add_named(&status_page(icon, empty_title, ""), Some("empty"));
        stack.add_named(
            &status_page(
                "dialog-error-symbolic",
                "Could Not Load Your Library",
                "Check the connection to applemusicd and Apple Music.",
            ),
            Some("failed"),
        );
        stack.add_named(content, Some("content"));
        Self { stack }
    }

    pub fn follow(&self, model: &PagedModel) {
        let stack = self.stack.downgrade();
        let weak = model.downgrade();
        model.connect_status(move |status| {
            if let (Some(stack), Some(model)) = (stack.upgrade(), weak.upgrade()) {
                StatusStack { stack }.set(status, model.n_items() > 0);
            }
        });
    }

    pub fn set(&self, status: Status, has_items: bool) {
        let library = Application::default().library();
        if let Status::Failed(message) = &status {
            Application::default().toast(message);
            if has_items {
                return;
            }
        }
        let name = match status {
            Status::Loading => "loading",
            Status::Ready => "content",
            Status::Empty if library.state() == "syncing" && !library.synced() => "syncing",
            Status::Empty if library.state() == "signed-out" => "signed-out",
            Status::Empty => "empty",
            Status::SignedOut => "signed-out",
            Status::Failed(_) => "failed",
        };
        self.stack.set_visible_child_name(name);
    }
}
