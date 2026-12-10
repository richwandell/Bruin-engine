//! Reads the calls in `bruin-api` and writes both halves of their QuickJS
//! binding: `bindings.rs`, one function that carries them all out, and
//! `bruin_wasm.js`, which stands in for the browser build's wasm module. A new
//! call reaches native games without anything being written here.

use quote::ToTokens;
use std::fmt::Write;
use std::{env, fs, path::PathBuf};
use syn::{FnArg, ImplItem, Item, ReturnType, Type, Visibility};

/// `browser.rs` is not read: what is in it is written by hand in `src/js.rs`.
const SOURCES: [&str; 4] = ["lib.rs", "controls.rs", "helpers.rs", "painting.rs"];

struct Call {
    class: Option<String>,
    name: String,
    constructor: bool,
    /// `Some(true)` for `&mut self`.
    receiver: Option<bool>,
    arguments: Vec<String>,
    returns: String,
}

fn exported(attributes: &[syn::Attribute]) -> bool {
    attributes.iter().any(|a| a.path().is_ident("wasm_bindgen"))
}

fn spelled(ty: &Type) -> String {
    ty.to_token_stream().to_string().replace(' ', "")
}

fn call(class: Option<&str>, signature: &syn::Signature, constructor: bool) -> Call {
    let mut receiver = None;
    let mut arguments = Vec::new();
    for input in &signature.inputs {
        match input {
            FnArg::Receiver(r) => receiver = Some(r.mutability.is_some()),
            FnArg::Typed(t) => arguments.push(spelled(&t.ty)),
        }
    }
    let returns = match &signature.output {
        ReturnType::Default => "()".into(),
        ReturnType::Type(_, ty) => spelled(ty),
    };
    Call {
        class: class.map(str::to_owned),
        name: signature.ident.to_string(),
        constructor,
        receiver,
        arguments,
        returns,
    }
}

fn main() {
    let api = PathBuf::from(env::var("CARGO_MANIFEST_DIR").unwrap()).join("../api/src");
    let out = PathBuf::from(env::var("OUT_DIR").unwrap());
    let mut classes = Vec::new();
    let mut calls = Vec::new();
    for file in SOURCES {
        let path = api.join(file);
        println!("cargo:rerun-if-changed={}", path.display());
        let parsed = syn::parse_file(&fs::read_to_string(&path).unwrap()).unwrap();
        for item in parsed.items {
            match item {
                Item::Struct(s) if exported(&s.attrs) => classes.push(s.ident.to_string()),
                Item::Impl(block) if exported(&block.attrs) => {
                    let class = spelled(&block.self_ty);
                    for item in block.items {
                        let ImplItem::Fn(f) = item else { continue };
                        if matches!(f.vis, Visibility::Public(_)) {
                            let constructor = exported(&f.attrs);
                            calls.push(call(Some(&class), &f.sig, constructor));
                        }
                    }
                }
                Item::Fn(f) if exported(&f.attrs) => calls.push(call(None, &f.sig, false)),
                _ => {}
            }
        }
    }
    fs::write(out.join("bindings.rs"), rust(&classes, &calls)).unwrap();
    fs::write(out.join("bruin_wasm.js"), script(&classes, &calls)).unwrap();
}

/// The class a return type hands over, if it does.
fn made<'a>(classes: &'a [String], call: &'a Call) -> Option<&'a str> {
    let ty = call
        .returns
        .strip_prefix("Result<")
        .and_then(|t| t.strip_suffix(",Error>"))
        .unwrap_or(&call.returns);
    let ty = if ty == "Self" {
        call.class.as_deref().unwrap()
    } else {
        ty
    };
    classes.iter().map(String::as_str).find(|c| *c == ty)
}

fn rust(classes: &[String], calls: &[Call]) -> String {
    let mut arms = String::new();
    for (index, call) in calls.iter().enumerate() {
        let mut body = String::new();
        let mut passed = Vec::new();
        // The first value is the object, for a method.
        let first = usize::from(call.receiver.is_some());
        for (i, ty) in call.arguments.iter().enumerate() {
            let at = i + first;
            let class = ty.strip_prefix('&').and_then(|t| {
                let t = t.rsplit("::").next().unwrap();
                classes.iter().find(|c| *c == t)
            });
            if let Some(class) = class {
                writeln!(
                    body,
                    "let a{i} = object::<bruin_api::{class}>(ctx, args, {at})?;"
                )
                .unwrap();
                passed.push(format!("&a{i}.borrow()"));
                continue;
            }
            let owned = match ty.as_str() {
                "&str" => "String".to_string(),
                slice if slice.starts_with("&[") => {
                    format!("Vec<{}>", &slice[2..slice.len() - 1])
                }
                other => other.to_string(),
            };
            writeln!(body, "let a{i}: {owned} = argument(ctx, args, {at})?;").unwrap();
            passed.push(if ty.starts_with('&') {
                format!("&a{i}")
            } else {
                format!("a{i}")
            });
        }
        let passed = passed.join(", ");
        let name = &call.name;
        let invoke = match (&call.class, call.receiver) {
            (Some(class), Some(mutable)) => {
                let borrow = if mutable { "borrow_mut" } else { "borrow" };
                writeln!(
                    body,
                    "let this = object::<bruin_api::{class}>(ctx, args, 0)?;"
                )
                .unwrap();
                format!("this.{borrow}().{name}({passed})")
            }
            (Some(class), None) => format!("bruin_api::{class}::{name}({passed})"),
            (None, _) => format!("bruin_api::{name}({passed})"),
        };
        // A class is not a value: it is kept here and its handle handed over.
        let value = if made(classes, call).is_none() {
            invoke
        } else if call.returns.starts_with("Result<") {
            format!("{invoke}.map(keep)")
        } else {
            format!("keep({invoke})")
        };
        // Held in a variable, so that the object is let go of first.
        writeln!(
            arms,
            "{index} => {{\n{body}let value = {value};\nvalue.give(ctx)\n}}"
        )
        .unwrap();
    }
    format!(
        "#[allow(clippy::let_unit_value, clippy::needless_borrow)]\n\
         fn generated<'js>(ctx: &Ctx<'js>, call: u32, args: &[Value<'js>]) -> Result<Value<'js>> {{\n\
         match call {{\n{arms}_ => Err(Exception::throw_message(ctx, \"unknown engine call\")),\n}}\n}}\n"
    )
}

fn script(classes: &[String], calls: &[Call]) -> String {
    let mut js = String::from(
        "// Written by crates/native/build.rs. In place of the browser build's wasm\n\
         // module, these calls go straight to the engine.\n\
         const call = (...args) => globalThis.__bruin(...args);\n\
         const wrap = (type, handle) => {\n\
         \x20 const object = Object.create(type.prototype);\n\
         \x20 object.handle = handle;\n\
         \x20 return object;\n\
         };\n",
    );
    let invoke = |index: usize, call: &Call| {
        let names: Vec<String> = (0..call.arguments.len()).map(|i| format!("a{i}")).collect();
        let mut values = vec![index.to_string()];
        if call.receiver.is_some() {
            values.push("this".into());
        }
        values.extend(names.iter().cloned());
        (names.join(", "), format!("call({})", values.join(", ")))
    };
    // `ModelData` is constructed by hand, from buffers only JavaScript holds.
    for class in classes {
        writeln!(js, "export class {class} {{").unwrap();
        writeln!(js, "  free() {{ globalThis.__host.free(this.handle); }}").unwrap();
        if class == "ModelData" {
            writeln!(
                js,
                "  constructor(file, buffers) {{ this.handle = globalThis.__host.model(file, buffers); }}"
            )
            .unwrap();
        }
        for (index, c) in calls.iter().enumerate() {
            if c.class.as_deref() != Some(class) {
                continue;
            }
            let (parameters, called) = invoke(index, c);
            if c.constructor {
                writeln!(
                    js,
                    "  constructor({parameters}) {{ this.handle = {called}; }}"
                )
                .unwrap();
                continue;
            }
            let value = match made(classes, c) {
                Some(made) => format!("wrap({made}, {called})"),
                None => called,
            };
            let prefix = if c.receiver.is_some() { "" } else { "static " };
            writeln!(
                js,
                "  {prefix}{}({parameters}) {{ return {value}; }}",
                c.name
            )
            .unwrap();
        }
        writeln!(js, "}}").unwrap();
    }
    for (index, c) in calls.iter().enumerate().filter(|(_, c)| c.class.is_none()) {
        let (parameters, called) = invoke(index, c);
        let value = match made(classes, c) {
            Some(made) => format!("wrap({made}, {called})"),
            None => called,
        };
        writeln!(
            js,
            "export function {}({parameters}) {{ return {value}; }}",
            c.name
        )
        .unwrap();
    }
    // The browser's picture is pixels here, so its two calls are these.
    js.push_str(
        "Engine.prototype.create_texture_from_bitmap = function (picture, ...sampling) {\n\
         \x20 const { width, height, data } = picture;\n\
         \x20 const bytes = new Uint8Array(data.buffer, data.byteOffset, data.byteLength);\n\
         \x20 return this.create_texture_from_pixels(width, height, bytes, ...sampling);\n\
         };\n\
         Engine.prototype.texture_bitmap = () => undefined;\n\
         // The browser build gives the canvas its size in pixels too.\n\
         const resize = Engine.prototype.resize;\n\
         Engine.prototype.resize = function (width, height) {\n\
         \x20 Object.assign(this.canvas, { width, height });\n\
         \x20 resize.call(this, width, height);\n\
         };\n",
    );
    js.push_str(
        "export const create_engine = (canvas, antialias) => {\n\
         \x20 const engine = wrap(Engine, globalThis.__host.createEngine(antialias));\n\
         \x20 engine.canvas = canvas;\n\
         \x20 return engine;\n\
         };\n\
         export const trim_outline = (polygon, cutters, lengths, keep) =>\n\
         \x20 globalThis.__host.trimOutline(polygon, cutters, lengths, keep);\n\
         export default async function init() {}\n",
    );
    js
}
