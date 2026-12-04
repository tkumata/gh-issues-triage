use std::env;
use std::fs;
use std::io::Write;
use std::path::PathBuf;
use std::process::{Command, Stdio};

fn main() -> Result<(), String> {
    println!("cargo:rerun-if-changed=docs/HELP.md");

    let pandoc = Command::new("pandoc")
        .args(["-s", "-f", "markdown", "-t", "man", "docs/HELP.md"])
        .output()
        .map_err(|error| format!("could not start pandoc to build docs/HELP.md: {error}"))?;
    if !pandoc.status.success() {
        return Err(format!(
            "pandoc could not convert docs/HELP.md ({}): {}",
            pandoc.status,
            String::from_utf8_lossy(&pandoc.stderr).trim()
        ));
    }

    let mut groff = Command::new("groff")
        // Leave wrapping to the dialog.
        .args(["-Kutf8", "-Tutf8", "-man", "-rLL=1000n", "-dAD=l"])
        .env("GROFF_SGR", "1")
        .env_remove("GROFF_NO_SGR")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|error| format!("could not start groff to format help: {error}"))?;
    let mut input = groff.stdin.take().ok_or("missing groff input pipe")?;
    let writer = std::thread::spawn(move || {
        // Older groff loads the man macros on demand. The dialog supplies its own frame.
        input.write_all(b".if !d PT .mso an-old.tmac\n.rm PT BT\n")?;
        input.write_all(&pandoc.stdout)
    });
    let groff = groff.wait_with_output();
    let sent = writer.join().map_err(|_| "groff input thread panicked")?;
    let groff = groff.map_err(|error| format!("could not read groff output: {error}"))?;
    if !groff.status.success() {
        return Err(format!(
            "groff could not format help ({}): {}",
            groff.status,
            String::from_utf8_lossy(&groff.stderr).trim()
        ));
    }
    sent.map_err(|error| format!("could not send pandoc output to groff: {error}"))?;

    let help = String::from_utf8(groff.stdout)
        .map_err(|error| format!("groff help output is not UTF-8: {error}"))?;
    let output = PathBuf::from(env::var_os("OUT_DIR").ok_or("Cargo did not set OUT_DIR")?);
    fs::write(output.join("help.txt"), help)
        .map_err(|error| format!("could not write OUT_DIR/help.txt: {error}"))
}
