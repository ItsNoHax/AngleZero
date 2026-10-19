//! Encodes the animated XMB icon, `ICON1.PMF`, from a video.
//!
//! ```text
//! cargo run --release -p anglezero-eboot --bin anglezero-icon1 -- <ICON1_source.mp4> <ICON1.PMF>
//! ```
//!
//! pspbuild has ffmpeg (with libx264) encode the H.264 stream the XMB decodes — 144 x 80 at
//! 29.97 fps, Main profile 2.1, I and P pictures, 59-frame GOPs — and writes the PSMF container
//! itself, which ffmpeg cannot. Its docs/VIDEO.md lists the format rules.

use std::path::{Path, PathBuf};
use std::process::ExitCode;

use pspbuild::video::make_icon1;

fn main() -> ExitCode {
    let args: Vec<PathBuf> = std::env::args_os().skip(1).map(PathBuf::from).collect();
    let [input, output] = args.as_slice() else {
        eprintln!("usage: anglezero-icon1 <source video> <ICON1.PMF>");
        return ExitCode::from(2);
    };
    match run(input, output) {
        Ok(()) => ExitCode::SUCCESS,
        Err(message) => {
            eprintln!("REFUSING: {message}");
            ExitCode::FAILURE
        }
    }
}

fn run(input: &Path, output: &Path) -> Result<(), String> {
    let icon1 = make_icon1(input).map_err(|e| format!("encoding: {e}"))?;
    std::fs::write(output, &icon1.data).map_err(|e| format!("{}: {e}", output.display()))?;
    println!(
        "{} -> {}: {} frames, {} GOPs, {} bytes",
        input.display(),
        output.display(),
        icon1.frames.unwrap_or(0),
        icon1.gops.unwrap_or(0),
        icon1.data.len()
    );
    Ok(())
}
