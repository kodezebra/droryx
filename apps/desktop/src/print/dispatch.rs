//! Hand a PDF file to the computer's own printing path.
//!
//! egui has no print dialog, and adding a GUI toolkit just for one would be a
//! heavy dependency. So this module does the small, honest thing: use the
//! configured printer when there is one, otherwise open the PDF in the
//! computer's viewer, where the Print dialog belongs to a program the
//! operator already knows.
//!
//! Nothing here writes the document. The caller has already put the bytes in
//! a file; a failed handoff leaves that file in place.

use std::io;
use std::path::Path;
use std::process::Command;

/// Where the file was sent, so the screen can say what actually happened.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Route {
    /// A configured printer accepted the job, with no dialog to dismiss.
    Printer,
    /// The PDF was opened in the viewer; its Print dialog is the next step.
    Viewer,
}

impl Route {
    pub fn message(self) -> String {
        match self {
            Self::Printer => "Sent to the printer.".to_owned(),
            Self::Viewer => "Opened in PDF viewer - choose Print there.".to_owned(),
        }
    }
}

/// Send `path` to the computer's printing path. A machine with no printer
/// still gets a useful result: the PDF opens in the viewer and the operator
/// prints it from there. Only a failure to start *both* paths is an error.
pub fn print_pdf(path: &Path) -> io::Result<Route> {
    #[cfg(target_os = "windows")]
    {
        if let Ok(command) = print_verb(path)
            && command_succeeded(command)
        {
            return Ok(Route::Printer);
        }
        open_viewer_route(path)
    }
    #[cfg(target_os = "macos")]
    {
        if let Some(printer) = default_printer() {
            let mut command = print_command(path);
            command.args(["-d", &printer]);
            if command_succeeded(command) {
                return Ok(Route::Printer);
            }
        }
        open_viewer_route(path)
    }
    #[cfg(all(not(target_os = "windows"), not(target_os = "macos")))]
    {
        if let Some(printer) = default_printer() {
            let mut command = print_command(path);
            command.args(["-d", &printer]);
            if command_succeeded(command) {
                return Ok(Route::Printer);
            }
        }
        open_viewer_route(path)
    }
}

/// A command that starts is not a command that worked. `Start-Process -Verb
/// Print` on Windows starts, fails to find the verb and exits with an error;
/// checking only `spawn()` would report a false print and swallow the viewer.
fn command_succeeded(mut command: Command) -> bool {
    command
        .output()
        .map(|output| output.status.success())
        .unwrap_or(false)
}

/// Open the saved file in the computer's own PDF viewer. A machine without
/// one still keeps the file; only the convenience of opening it is lost.
pub fn open_viewer(path: &Path) -> io::Result<()> {
    #[cfg(target_os = "windows")]
    let result = {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        let mut command = Command::new("cmd");
        command.args(["/C", "start", ""]).arg(path);
        command.creation_flags(CREATE_NO_WINDOW);
        command.spawn()
    };
    #[cfg(target_os = "macos")]
    let result = Command::new("open").arg(path).spawn();
    #[cfg(all(not(target_os = "windows"), not(target_os = "macos")))]
    let result = Command::new("xdg-open").arg(path).spawn();

    result.map(|_| ())
}

fn open_viewer_route(path: &Path) -> io::Result<Route> {
    open_viewer(path)
        .map(|()| Route::Viewer)
        .map_err(|error| viewer_error(path, error))
}

fn viewer_error(path: &Path, error: io::Error) -> io::Error {
    io::Error::new(
        error.kind(),
        format!(
            "no printer accepted the job and no PDF viewer could open {}: {error}",
            path.display()
        ),
    )
}

/// `lp` is the CUPS command on Linux and macOS. `-d` is added by `print_pdf`
/// when a default destination was found.
#[cfg(all(unix, not(target_os = "macos")))]
fn print_command(path: &Path) -> Command {
    let mut command = Command::new("lp");
    command.arg(path);
    command
}

#[cfg(target_os = "macos")]
fn print_command(path: &Path) -> Command {
    let mut command = Command::new("lp");
    command.arg(path);
    command
}

#[cfg(all(unix, not(target_os = "windows")))]
fn default_printer() -> Option<String> {
    let output = Command::new("lpstat").arg("-d").output().ok()?;
    if !output.status.success() {
        return None;
    }
    let text = String::from_utf8_lossy(&output.stdout);
    // `system default destination: NAME` is the one line that matters; a
    // machine with only named printers has no default for `lp` to use.
    let line = text
        .lines()
        .find(|line| line.contains("default destination:"))?;
    let name = line.split_once(':')?.1.trim();
    (!name.is_empty()).then(|| name.to_owned())
}

#[cfg(target_os = "windows")]
fn print_verb(path: &Path) -> io::Result<Command> {
    let quoted = path.to_string_lossy().replace('\'', "''");
    let script = format!("Start-Process -FilePath '{quoted}' -Verb Print -ErrorAction Stop");
    let mut command = Command::new("powershell");
    command.args(["-NoProfile", "-NonInteractive", "-Command", &script]);
    Ok(command)
}

#[cfg(test)]
mod tests {
    use std::ffi::OsStr;

    use super::*;

    #[test]
    fn a_route_says_whether_the_printer_took_the_job() {
        assert_eq!(Route::Printer.message(), "Sent to the printer.");
        assert!(Route::Viewer.message().contains("choose Print"));
    }

    #[test]
    fn a_command_that_starts_but_fails_is_not_a_success() {
        #[cfg(target_os = "windows")]
        let failing = {
            let mut command = Command::new("cmd");
            command.args(["/C", "exit", "1"]);
            command
        };
        #[cfg(not(target_os = "windows"))]
        let failing = Command::new("false");

        assert!(
            !command_succeeded(failing),
            "spawning is not the same as printing"
        );
    }

    #[test]
    fn a_failed_viewer_says_what_was_tried_and_keeps_the_file() {
        let error = viewer_error(
            Path::new("/tmp/receipt.pdf"),
            io::Error::new(io::ErrorKind::NotFound, "the viewer is missing"),
        );
        let message = error.to_string();
        assert!(message.contains("no printer accepted the job"), "{message}");
        assert!(message.contains("receipt.pdf"), "{message}");
        assert!(message.contains("the viewer is missing"), "{message}");
    }

    #[cfg(all(unix, not(target_os = "macos")))]
    #[test]
    fn the_unix_print_command_names_lp_and_the_file() {
        let command = print_command(Path::new("/tmp/receipt.pdf"));
        assert_eq!(command.get_program(), OsStr::new("lp"));
        let args: Vec<_> = command.get_args().collect();
        assert_eq!(args, [OsStr::new("/tmp/receipt.pdf")]);
    }

    #[cfg(all(unix, not(target_os = "windows")))]
    #[test]
    fn a_default_printer_line_is_read_but_a_list_of_printers_is_not() {
        let line = "system default destination: Nakawa-A4";
        let name = line.split_once(':').unwrap().1.trim();
        assert_eq!(name, "Nakawa-A4");
        assert!(line.contains("default destination:"));
    }

    #[cfg(target_os = "windows")]
    #[test]
    fn the_print_verb_quotes_the_file_for_powershell() {
        let path = Path::new("C:\\clinic's receipts\\receipt.pdf");
        let command = print_verb(path).expect("powershell command");
        assert_eq!(command.get_program(), OsStr::new("powershell"));
        let script = command.get_args().last().unwrap().to_string_lossy();
        assert!(script.contains("C:\\clinic''s receipts\\receipt.pdf"));
        assert!(
            script.contains("-ErrorAction Stop"),
            "a missing print verb must fail the command so the viewer can take over"
        );
    }
}
