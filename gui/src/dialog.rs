//! The file dialogs.
//!
//! A test opens none. The system's dialog comes up on the desktop of whoever runs the test, whatever
//! display the test has, because it is asked for over D-Bus.

#[cfg(not(test))]
pub use escapement_tickwave_desktop::picker::{pick_file, save_file};

#[cfg(test)]
pub use dismissed::{pick_file, save_file};

#[cfg(test)]
mod dismissed {
    use std::io;
    use std::path::PathBuf;

    use escapement_tickwave_desktop::Pending;
    use escapement_tickwave_desktop::rfd::AsyncFileDialog;

    type Answer = io::Result<Pending<Option<PathBuf>>>;

    pub fn pick_file(ctx: &egui::Context, _: AsyncFileDialog) -> Answer {
        Pending::spawn(ctx, "file dialog", || None)
    }

    pub fn save_file(ctx: &egui::Context, dialog: AsyncFileDialog) -> Answer {
        pick_file(ctx, dialog)
    }
}
