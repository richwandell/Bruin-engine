//! Runs a bundled game in a window of its own.
//!
//! `bruin-native <game.js> --assets <folder> [--title <text>]`
//! `[--frames <count>] [--screenshot <file.png>] [--press <KeyW,Space>]`
//! `[--data <folder>] [--mute]`
//!
//! Packaged as an app, it is given no game: its own file ends with the game's
//! code and title, appended there by packaging, and `assets` is in the
//! `Resources` folder beside it.
//!
//! `--frames` quits after that many, failing if anything went uncaught, which
//! with `--screenshot` and `--press` is how a game is checked.
//!
//! `bruin-native --compile <in.js> <out.bin>` instead compiles a bundle to
//! QuickJS bytecode with its source stripped out, for packaging to embed in
//! place of the text: see `Game::compile` and `Packaging` in `crates/native/AGENTS.md`.

mod app;
mod audio;
mod js;
mod mp4;
mod pads;
mod storage;
mod surface;

use std::path::PathBuf;
use std::process::ExitCode;

fn main() -> ExitCode {
    let mut args = std::env::args().skip(1).peekable();
    if args.peek().map(String::as_str) == Some("--compile") {
        args.next();
        return match compile(args) {
            Ok(()) => ExitCode::SUCCESS,
            Err(message) => {
                eprintln!("{message}");
                ExitCode::FAILURE
            }
        };
    }
    let options = match Options::read(args) {
        Ok(options) => options,
        Err(message) => {
            eprintln!("{message}");
            return ExitCode::from(2);
        }
    };
    match app::run(options) {
        Ok(()) => ExitCode::SUCCESS,
        Err(message) => {
            eprintln!("{message}");
            ExitCode::FAILURE
        }
    }
}

fn compile(mut args: impl Iterator<Item = String>) -> Result<(), String> {
    let input: PathBuf = args
        .next()
        .ok_or("--compile needs <in.js> <out.bin>")?
        .into();
    let output: PathBuf = args
        .next()
        .ok_or("--compile needs <in.js> <out.bin>")?
        .into();
    let source =
        std::fs::read(&input).map_err(|e| format!("could not read {}: {e}", input.display()))?;
    let bytecode = js::Game::compile("game.js", source).map_err(|e| e.to_string())?;
    std::fs::write(&output, bytecode)
        .map_err(|e| format!("could not write {}: {e}", output.display()))
}

#[derive(Default)]
pub struct Options {
    /// Where to read errors as coming from, and the game's files relative to.
    pub bundle: PathBuf,
    /// The game's code: read from `bundle`, or, packaged, out of this program.
    pub source: Vec<u8>,
    pub assets: PathBuf,
    pub title: String,
    pub frames: Option<u32>,
    pub screenshot: Option<PathBuf>,
    /// Keys held down throughout.
    pub press: Vec<String>,
    /// Where saves go, if not the usual place for `title`.
    pub data: Option<PathBuf>,
    pub mute: bool,
}

impl Options {
    fn read(mut args: impl Iterator<Item = String>) -> Result<Options, String> {
        let mut options = Options {
            title: "Bruin".into(),
            ..Options::default()
        };
        let mut title_given = false;
        let mut named = PathBuf::new();
        while let Some(arg) = args.next() {
            let mut value = || args.next().ok_or(format!("{arg} needs a value"));
            match arg.as_str() {
                "--assets" => options.assets = value()?.into(),
                "--title" => {
                    options.title = value()?;
                    title_given = true;
                }
                "--data" => options.data = Some(value()?.into()),
                "--mute" => options.mute = true,
                "--screenshot" => options.screenshot = Some(value()?.into()),
                "--press" => options.press = value()?.split(',').map(str::to_owned).collect(),
                "--frames" => {
                    let count = value()?.parse().map_err(|_| "--frames needs a number")?;
                    options.frames = Some(count);
                }
                // What macOS adds when it opens an app that was just downloaded.
                _ if arg.starts_with("-psn_") => {}
                _ => named = arg.into(),
            }
        }
        if !named.as_os_str().is_empty() {
            options.source = std::fs::read(&named)
                .map_err(|e| format!("could not read {}: {e}", named.display()))?;
            options.bundle = named;
        } else if let Some(packaged) = Packaged::find() {
            options.source = packaged.source;
            options.bundle = packaged.resources.join("game.js");
            if options.assets.as_os_str().is_empty() {
                options.assets = packaged.resources.join("assets");
            }
            if !title_given {
                options.title = packaged.title;
            }
        } else {
            return Err("usage: bruin-native <game.js> --assets <folder>".into());
        }
        Ok(options)
    }
}

/// What packaging writes as `Resources/data.bin`: a title and the game's
/// bundled JavaScript (ordinarily as QuickJS bytecode: see `Game::compile`),
/// in one file with no name hinting at what it holds, instead of a `game.js`
/// sitting in plain sight. macOS signs an app's exact executable bytes, so the
/// game cannot be appended to the program itself: that leaves it in a
/// resource file, sealed by the same signature as everything else in the app.
/// This keeps a casual look, or `strings`, from finding the game's source; it
/// is not encryption, and does not stop someone who dumps the running
/// program's memory.
const MAGIC: &[u8; 4] = b"BRG1";

/// The game inside an app, if this program is one.
struct Packaged {
    resources: PathBuf,
    title: String,
    source: Vec<u8>,
}

impl Packaged {
    fn find() -> Option<Self> {
        let program = std::env::current_exe().ok()?;
        // Name.app/Contents/MacOS/program, beside Name.app/Contents/Resources.
        let resources = program.parent()?.parent()?.join("Resources");
        let data = std::fs::read(resources.join("data.bin")).ok()?;
        let footer = data.len().checked_sub(12)?;
        if data.get(footer + 8..)? != MAGIC {
            return None;
        }
        let blob_len = u64::from_le_bytes(data[footer..footer + 8].try_into().ok()?) as usize;
        let blob = data.get(footer.checked_sub(blob_len)?..footer)?;
        let title_len = u64::from_le_bytes(blob.get(0..8)?.try_into().ok()?) as usize;
        let title = std::str::from_utf8(blob.get(8..8 + title_len)?)
            .ok()?
            .to_owned();
        let source = blob.get(8 + title_len..)?.to_vec();
        Some(Self {
            resources,
            title,
            source,
        })
    }
}
