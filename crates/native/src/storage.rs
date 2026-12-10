//! Where `localStorage` is kept: one JSON file in the game's folder.

use rquickjs::{Ctx, Exception, Function, Object, Result};
use std::fs;
use std::path::{Path, PathBuf};

/// The folder for a game's saves, named for it.
pub fn folder(name: &str) -> PathBuf {
    let home = PathBuf::from(std::env::var_os("HOME").unwrap_or_default());
    let data = if cfg!(target_os = "macos") {
        home.join("Library/Application Support")
    } else {
        home.join(".local/share")
    };
    // A name, never a path.
    let name: String = name
        .chars()
        .map(|c| {
            if c == '/' || c == '\\' || c == '.' {
                '-'
            } else {
                c
            }
        })
        .collect();
    data.join("Bruin").join(name)
}

/// Written beside and then moved, so that a save is never left half written.
fn write(folder: &Path, text: &str) -> std::io::Result<()> {
    fs::create_dir_all(folder)?;
    let draft = folder.join("storage.tmp");
    fs::write(&draft, text)?;
    fs::rename(draft, folder.join("storage.json"))
}

pub fn install<'js>(ctx: &Ctx<'js>, host: &Object<'js>, folder: PathBuf) -> Result<()> {
    let file = folder.join("storage.json");
    host.set(
        "storageRead",
        Function::new(ctx.clone(), move || {
            fs::read_to_string(&file).unwrap_or_default()
        })?,
    )?;
    host.set(
        "storageWrite",
        Function::new(ctx.clone(), move |ctx: Ctx<'js>, text: String| {
            // Thrown as a browser throws when it cannot keep something.
            write(&folder, &text)
                .map_err(|error| Exception::throw_message(&ctx, &error.to_string()))
        })?,
    )
}
