//! Runs a bundled game in a window of its own.
//!
//! `bruin-native <game.js> --assets <folder> [--title <text>]`
//! `[--frames <count>] [--screenshot <file.png>] [--press <KeyW,Space>]`
//! `[--data <folder>] [--mute]`
//!
//! `--frames` quits after that many, failing if anything went uncaught, which
//! with `--screenshot` and `--press` is how a game is checked.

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
    let options = match Options::read(std::env::args().skip(1)) {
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

#[derive(Default)]
pub struct Options {
    pub bundle: PathBuf,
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
        while let Some(arg) = args.next() {
            let mut value = || args.next().ok_or(format!("{arg} needs a value"));
            match arg.as_str() {
                "--assets" => options.assets = value()?.into(),
                "--title" => options.title = value()?,
                "--data" => options.data = Some(value()?.into()),
                "--mute" => options.mute = true,
                "--screenshot" => options.screenshot = Some(value()?.into()),
                "--press" => options.press = value()?.split(',').map(str::to_owned).collect(),
                "--frames" => {
                    let count = value()?.parse().map_err(|_| "--frames needs a number")?;
                    options.frames = Some(count);
                }
                _ => options.bundle = arg.into(),
            }
        }
        if options.bundle.as_os_str().is_empty() {
            return Err("usage: bruin-native <game.js> --assets <folder>".into());
        }
        Ok(options)
    }
}
