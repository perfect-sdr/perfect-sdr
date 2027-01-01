// SPDX-License-Identifier: MPL-2.0

fn main() {
    #[cfg(windows)]
    station();
    perfect_sdr::run();
}

/// Starts the station that lies beside the app, if that is what was asked for, and ends with it.
///
/// The package for the Microsoft Store can have only one app, and the Store takes none that the Start menu does not
/// show. So there `perfect-sdr-station` is a second name of this program, and `perfect-sdr --station` means the same.
#[cfg(windows)]
fn station() {
    use std::path::{Path, PathBuf};

    const NAME: &str = "perfect-sdr-station";
    let mut arguments = std::env::args_os();
    let called = arguments.next().map(PathBuf::from);
    let mut rest: Vec<_> = arguments.collect();
    let by_name = called
        .as_deref()
        .and_then(Path::file_stem)
        .is_some_and(|name| name.eq_ignore_ascii_case(NAME));
    let by_option = rest.first().is_some_and(|first| first == "--station");
    if by_option {
        rest.remove(0);
    }
    let Ok(this) = std::env::current_exe() else {
        return;
    };
    let program = this.with_file_name(format!("{NAME}.exe"));
    if !(by_name || by_option) || program == this {
        return;
    }
    match std::process::Command::new(&program).args(rest).status() {
        Ok(status) => std::process::exit(status.code().unwrap_or(1)),
        Err(e) => {
            eprintln!("Cannot start {}: {e}", program.display());
            std::process::exit(1);
        }
    }
}
