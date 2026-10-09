use gtk::prelude::*;

use crate::library::Status;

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

impl StatusStack {
    pub fn new(content: &impl IsA<gtk::Widget>, icon: &str, empty_title: &str) -> Self {
        let stack = gtk::Stack::new();
        stack.set_transition_type(gtk::StackTransitionType::Crossfade);
        let spinner = adw::Spinner::new();
        spinner.set_size_request(32, 32);
        spinner.set_halign(gtk::Align::Center);
        spinner.set_valign(gtk::Align::Center);
        stack.add_named(&spinner, Some("loading"));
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

    pub fn set(&self, status: Status) {
        self.stack.set_visible_child_name(match status {
            Status::Loading => "loading",
            Status::Ready => "content",
            Status::Empty => "empty",
            Status::SignedOut => "signed-out",
            Status::Failed => "failed",
        });
    }
}
