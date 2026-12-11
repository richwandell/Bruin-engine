//! QuickJS, and everything the game's JavaScript can ask of the machine: the
//! engine's calls, generated from `bruin-api`, and the few things a browser
//! would otherwise do.

use bruin_api::{Engine, Error, ModelData};
use bruin_render::BgfxRenderer;
use rquickjs::function::Rest;
use rquickjs::loader::{BuiltinLoader, BuiltinResolver};
use rquickjs::{
    Array, CatchResultExt, Context, Ctx, Exception, Function, Module, Object, Result, Runtime,
    TypedArray, Value, WriteOptions,
};
use std::any::Any;
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::path::{Component, Path, PathBuf};
use std::rc::Rc;
use std::time::Instant;

use crate::surface::Window;
use crate::{audio, pads, storage};

const PRELUDE: &str = include_str!("prelude.js");
const AUDIO: &str = include_str!("audio.js");
const WASM_STAND_IN: &str = include_str!(concat!(env!("OUT_DIR"), "/bruin_wasm.js"));

// ----- what is kept on this side -------------------------------------------

thread_local! {
    /// The engine's objects, which JavaScript knows by number.
    static OBJECTS: RefCell<HashMap<u32, Rc<dyn Any>>> = RefCell::new(HashMap::new());
    static NEXT: Cell<u32> = const { Cell::new(1) };
}

fn keep<T: 'static>(value: T) -> Handle {
    let handle = NEXT.replace(NEXT.get() + 1);
    OBJECTS.with_borrow_mut(|objects| objects.insert(handle, Rc::new(RefCell::new(value))));
    Handle(handle)
}

/// The object an argument refers to: a handle, or a wrapper holding one.
fn object<'js, T: 'static>(
    ctx: &Ctx<'js>,
    args: &[Value<'js>],
    at: usize,
) -> Result<Rc<RefCell<T>>> {
    let value = args.get(at).cloned();
    let handle = value.and_then(|value| match value.as_object() {
        Some(object) => object.get::<_, u32>("handle").ok(),
        None => value.as_number().map(|n| n as u32),
    });
    handle
        .and_then(|h| OBJECTS.with_borrow(|objects| objects.get(&h).cloned()))
        .and_then(|object| object.downcast::<RefCell<T>>().ok())
        .ok_or_else(|| Exception::throw_message(ctx, "that object has been destroyed"))
}

// ----- arguments and results -----------------------------------------------

/// A value from JavaScript, converted as the browser build converts it.
trait Argument: Sized {
    fn take<'js>(ctx: &Ctx<'js>, value: &Value<'js>) -> Result<Self>;
}

fn argument<'js, T: Argument>(ctx: &Ctx<'js>, args: &[Value<'js>], at: usize) -> Result<T> {
    let missing = Value::new_undefined(ctx.clone());
    T::take(ctx, args.get(at).unwrap_or(&missing))
}

fn number(value: &Value) -> f64 {
    value
        .as_number()
        .or_else(|| value.as_bool().map(|b| f64::from(u8::from(b))))
        .unwrap_or(f64::NAN)
}

macro_rules! numbers {
    ($($type:ty),*) => {$(
        impl Argument for $type {
            fn take<'js>(_: &Ctx<'js>, value: &Value<'js>) -> Result<Self> {
                // Whole numbers wrap, as they do on the way into wasm.
                Ok(number(value) as i64 as $type)
            }
        }
    )*};
}
numbers!(u8, u32, i32, usize);

impl Argument for f32 {
    fn take<'js>(_: &Ctx<'js>, value: &Value<'js>) -> Result<Self> {
        Ok(number(value) as f32)
    }
}

impl Argument for f64 {
    fn take<'js>(_: &Ctx<'js>, value: &Value<'js>) -> Result<Self> {
        Ok(number(value))
    }
}

impl Argument for bool {
    fn take<'js>(_: &Ctx<'js>, value: &Value<'js>) -> Result<Self> {
        Ok(match value.as_bool() {
            Some(b) => b,
            None if value.is_undefined() || value.is_null() => false,
            None => value.as_number() != Some(0.0),
        })
    }
}

impl Argument for String {
    fn take<'js>(ctx: &Ctx<'js>, value: &Value<'js>) -> Result<Self> {
        value
            .as_string()
            .ok_or_else(|| Exception::throw_type(ctx, "expected a string"))?
            .to_string()
    }
}

impl<T: Argument> Argument for Option<T> {
    fn take<'js>(ctx: &Ctx<'js>, value: &Value<'js>) -> Result<Self> {
        if value.is_undefined() || value.is_null() {
            return Ok(None);
        }
        T::take(ctx, value).map(Some)
    }
}

/// The items of an array, or of anything with a length and numbered values.
fn items<'js, T: Argument>(ctx: &Ctx<'js>, value: &Value<'js>) -> Result<Vec<T>> {
    let list = value
        .as_object()
        .ok_or_else(|| Exception::throw_type(ctx, "expected an array"))?;
    let length: usize = list.get("length")?;
    (0..length)
        .map(|i| T::take(ctx, &list.get(i as u32)?))
        .collect()
}

macro_rules! lists {
    ($($type:ty),*) => {$(
        impl Argument for Vec<$type> {
            fn take<'js>(ctx: &Ctx<'js>, value: &Value<'js>) -> Result<Self> {
                if let Ok(typed) = TypedArray::<$type>::from_value(value.clone()) {
                    // SAFETY: copied before any JavaScript runs again.
                    let bytes = unsafe { typed.as_bytes() }.unwrap_or_default();
                    return Ok(bytemuck::pod_collect_to_vec(bytes));
                }
                items(ctx, value)
            }
        }
    )*};
}
lists!(u8, u32, f32, f64);

impl Argument for Vec<String> {
    fn take<'js>(ctx: &Ctx<'js>, value: &Value<'js>) -> Result<Self> {
        items(ctx, value)
    }
}

/// The number JavaScript knows a kept object by.
struct Handle(u32);

trait Give {
    fn give<'js>(self, ctx: &Ctx<'js>) -> Result<Value<'js>>;
}

macro_rules! gives_number {
    ($($type:ty),*) => {$(
        impl Give for $type {
            fn give<'js>(self, ctx: &Ctx<'js>) -> Result<Value<'js>> {
                Ok(Value::new_number(ctx.clone(), f64::from(self)))
            }
        }
    )*};
}
gives_number!(f32, f64, u32, i32);

impl Give for Handle {
    fn give<'js>(self, ctx: &Ctx<'js>) -> Result<Value<'js>> {
        self.0.give(ctx)
    }
}

impl Give for () {
    fn give<'js>(self, ctx: &Ctx<'js>) -> Result<Value<'js>> {
        Ok(Value::new_undefined(ctx.clone()))
    }
}

impl Give for bool {
    fn give<'js>(self, ctx: &Ctx<'js>) -> Result<Value<'js>> {
        Ok(Value::new_bool(ctx.clone(), self))
    }
}

impl Give for String {
    fn give<'js>(self, ctx: &Ctx<'js>) -> Result<Value<'js>> {
        Ok(rquickjs::String::from_str(ctx.clone(), &self)?.into_value())
    }
}

macro_rules! gives_array {
    ($($type:ty),*) => {$(
        impl Give for Vec<$type> {
            fn give<'js>(self, ctx: &Ctx<'js>) -> Result<Value<'js>> {
                Ok(TypedArray::<$type>::new(ctx.clone(), self)?.into_value())
            }
        }
    )*};
}
gives_array!(u8, u32, f32, f64);

impl Give for Vec<String> {
    fn give<'js>(self, ctx: &Ctx<'js>) -> Result<Value<'js>> {
        let array = Array::new(ctx.clone())?;
        for (i, item) in self.into_iter().enumerate() {
            array.set(i, item)?;
        }
        Ok(array.into_value())
    }
}

impl<T: Give> Give for Option<T> {
    fn give<'js>(self, ctx: &Ctx<'js>) -> Result<Value<'js>> {
        match self {
            Some(value) => value.give(ctx),
            None => ().give(ctx),
        }
    }
}

impl<T: Give> Give for std::result::Result<T, Error> {
    fn give<'js>(self, ctx: &Ctx<'js>) -> Result<Value<'js>> {
        match self {
            Ok(value) => value.give(ctx),
            Err(error) => Err(Exception::throw_message(ctx, error.message())),
        }
    }
}

// ----- calls ---------------------------------------------------------------

include!(concat!(env!("OUT_DIR"), "/bindings.rs"));

fn dispatch<'js>(ctx: Ctx<'js>, call: u32, args: Rest<Value<'js>>) -> Result<Value<'js>> {
    generated(&ctx, call, &args.0)
}

/// What the host needs while a game runs.
pub struct Host {
    pub window: Window,
    /// Where `fetch` finds the game's files.
    pub assets: PathBuf,
    /// Where the bundle is, for the files it was built with.
    pub bundle: PathBuf,
    /// Where saves are kept.
    pub data: PathBuf,
    pub mute: bool,
}

/// The file an `app:/` URL names, which cannot lie outside the two folders.
fn file(host: &Host, path: &str) -> Option<PathBuf> {
    let (folder, path) = match path.strip_prefix("bundle/") {
        Some(rest) => (&host.bundle, rest),
        None => (&host.assets, path),
    };
    let inside = Path::new(path)
        .components()
        .all(|c| matches!(c, Component::Normal(_)));
    inside.then(|| folder.join(path))
}

fn create_engine<'js>(ctx: Ctx<'js>, window: &Window, antialias: bool) -> Result<u32> {
    let renderer = BgfxRenderer::new(Box::new(window.clone()), antialias)
        .map_err(|error| Exception::throw_message(&ctx, &error))?;
    Ok(keep(Engine::with_renderer(Box::new(renderer))).0)
}

fn trim_outline<'js>(
    ctx: Ctx<'js>,
    polygon: Value<'js>,
    cutters: Value<'js>,
    lengths: Value<'js>,
    keep: Function<'js>,
) -> Result<Value<'js>> {
    let polygon: Vec<f64> = Argument::take(&ctx, &polygon)?;
    let cutters: Vec<f64> = Argument::take(&ctx, &cutters)?;
    let lengths: Vec<u32> = Argument::take(&ctx, &lengths)?;
    let mut failed = None;
    let lines = bruin_api::trim_lines(&polygon, &cutters, &lengths, |x, z| {
        failed.is_none()
            && keep
                .call::<_, Value>((x, z))
                .and_then(|answer| bool::take(&ctx, &answer))
                .unwrap_or_else(|error| {
                    failed = Some(error);
                    false
                })
    });
    match failed {
        Some(error) => Err(error),
        None => lines.give(&ctx),
    }
}

fn install<'js>(ctx: &Ctx<'js>, host: Rc<Host>, failed: Rc<Cell<bool>>) -> Result<()> {
    ctx.globals()
        .set("__bruin", Function::new(ctx.clone(), dispatch)?)?;
    let object_ = Object::new(ctx.clone())?;
    macro_rules! function {
        ($name:literal, $body:expr) => {
            object_.set($name, Function::new(ctx.clone(), $body)?)?
        };
    }

    let shared = host.clone();
    function!("createEngine", move |ctx: Ctx<'js>, antialias: bool| {
        create_engine(ctx, &shared.window, antialias)
    });
    function!("model", |ctx: Ctx<'js>,
                        file: TypedArray<'js, u8>,
                        buffers: Value<'js>|
     -> Result<u32> {
        let file: Vec<u8> = Argument::take(&ctx, file.as_value())?;
        let list = buffers
            .as_array()
            .ok_or_else(|| Exception::throw_type(&ctx, "expected an array"))?;
        let buffers = list
            .iter::<Value>()
            .map(|b| Vec::<u8>::take(&ctx, &b?))
            .collect::<Result<Vec<_>>>()?;
        ModelData::from_buffers(&file, &buffers)
            .map(|model| keep(model).0)
            .map_err(|error| Exception::throw_message(&ctx, error.message()))
    });
    function!("free", |handle: u32| {
        let freed = OBJECTS.with_borrow_mut(|objects| objects.remove(&handle));
        // Dropped outside the borrow: an engine takes its renderer with it.
        drop(freed);
    });
    function!("trimOutline", trim_outline);

    let start = Instant::now();
    function!("now", move || start.elapsed().as_secs_f64() * 1000.0);
    function!("log", |level: String, text: String| {
        if level == "log" || level == "info" || level == "debug" {
            println!("{text}");
        } else {
            eprintln!("{level}: {text}");
        }
    });
    let shared = host.clone();
    function!("read", move |ctx: Ctx<'js>,
                            path: String|
          -> Result<Value<'js>> {
        match file(&shared, &path).and_then(|path| std::fs::read(path).ok()) {
            Some(bytes) => bytes.give(&ctx),
            None => ().give(&ctx),
        }
    });
    function!("decodeImage", |ctx: Ctx<'js>,
                              bytes: TypedArray<'js, u8>|
     -> Result<Object<'js>> {
        let bytes: Vec<u8> = Argument::take(&ctx, bytes.as_value())?;
        let picture = image::load_from_memory(&bytes)
            .map_err(|error| Exception::throw_message(&ctx, &error.to_string()))?
            .into_rgba8();
        let object = Object::new(ctx.clone())?;
        object.set("width", picture.width())?;
        object.set("height", picture.height())?;
        object.set("data", picture.into_raw().give(&ctx)?)?;
        Ok(object)
    });
    function!("utf8Decode", |ctx: Ctx<'js>,
                             bytes: Value<'js>|
     -> Result<String> {
        let bytes: Vec<u8> = Argument::take(&ctx, &bytes)?;
        Ok(String::from_utf8_lossy(&bytes).into_owned())
    });
    function!("utf8Encode", |ctx: Ctx<'js>,
                             text: String|
     -> Result<Value<'js>> {
        text.into_bytes().give(&ctx)
    });
    let shared = host.clone();
    function!("title", move |title: String| shared
        .window
        .set_title(&title));
    let shared = host.clone();
    function!("pointerLock", move |locked: bool| shared
        .window
        .lock_pointer(locked));

    // For what the prelude catches so that the rest can carry on.
    function!("failed", move || failed.set(true));

    audio::install(ctx, &object_, host.mute)?;
    pads::install(ctx, &object_)?;
    storage::install(ctx, &object_, host.data.clone())?;

    ctx.globals().set("__host", object_)
}

// ----- the runtime ---------------------------------------------------------

/// A running game.
pub struct Game {
    _runtime: Runtime,
    context: Context,
    /// Set once anything has been thrown and not caught.
    failed: Rc<Cell<bool>>,
}

fn report(failed: &Cell<bool>, error: impl std::fmt::Display) {
    eprintln!("error: {error}");
    failed.set(true);
}

/// What a compiled bundle starts with, in place of readable source: QuickJS's
/// own bytecode marker is not distinctive enough to tell a plain script from
/// one `Module::declare` rejects, so packaging needs its own tag.
const BYTECODE_MAGIC: &[u8; 4] = b"BRGC";

impl Game {
    /// Compiles a bundle's source into QuickJS bytecode with the source text
    /// stripped out, so what ships is not readable as JavaScript. The module
    /// is not run: only enough of the host is present for `import`s
    /// (`bruin:wasm`) to resolve.
    ///
    /// Debug info (each function's name, and its filename atom) is kept, not
    /// stripped: `import.meta` is found at run time by looking up a loaded
    /// module by that filename atom, and `JS_WRITE_OBJ_STRIP_DEBUG` leaves it
    /// out of the bytecode entirely, which breaks that lookup. It stays as
    /// line numbers and names, not the source text itself.
    pub fn compile(name: &str, source: Vec<u8>) -> Result<Vec<u8>> {
        let runtime = Runtime::new()?;
        runtime.set_loader(
            BuiltinResolver::default().with_module("bruin:wasm"),
            BuiltinLoader::default().with_module("bruin:wasm", WASM_STAND_IN),
        );
        let context = Context::full(&runtime)?;
        let bytes = context.with(|ctx| -> Result<Vec<u8>> {
            let module = Module::declare(ctx.clone(), name, source)?;
            let bytes = module.write(WriteOptions {
                strip_source: true,
                ..WriteOptions::default()
            })?;
            Ok(bytes)
        })?;
        Ok([BYTECODE_MAGIC.as_slice(), &bytes].concat())
    }

    /// Starts the bundle, which runs until it first waits for something.
    /// `ready` runs first, to say how large the window is.
    pub fn start(
        host: Host,
        name: &str,
        source: Vec<u8>,
        ready: impl FnOnce(&Game),
    ) -> Result<Game> {
        let runtime = Runtime::new()?;
        runtime.set_max_stack_size(4 << 20);
        runtime.set_loader(
            BuiltinResolver::default().with_module("bruin:wasm"),
            BuiltinLoader::default().with_module("bruin:wasm", WASM_STAND_IN),
        );
        let failed = Rc::new(Cell::new(false));
        let flag = failed.clone();
        runtime.set_host_promise_rejection_tracker(Some(Box::new(
            move |ctx, _, reason, handled| {
                if !handled {
                    report(
                        &flag,
                        format!("unhandled rejection: {}", describe(&ctx, &reason)),
                    );
                }
            },
        )));
        let context = Context::full(&runtime)?;
        context.with(|ctx| -> Result<()> {
            install(&ctx, Rc::new(host), failed.clone())?;
            ctx.eval::<(), _>(PRELUDE)?;
            ctx.eval::<(), _>(AUDIO)
        })?;
        let game = Game {
            _runtime: runtime,
            context,
            failed,
        };
        ready(&game);
        game.context.with(|ctx| {
            let run = || -> Result<()> {
                if let Some(bytecode) = source.strip_prefix(BYTECODE_MAGIC.as_slice()) {
                    // SAFETY: only bytes this program wrote with `compile` carry the
                    // tag just stripped off, and this is the same QuickJS build.
                    let module = unsafe { Module::load(ctx.clone(), bytecode)? };
                    module.eval()?;
                } else {
                    Module::evaluate(ctx.clone(), name, source)?;
                }
                Ok(())
            };
            if let Err(error) = run().catch(&ctx) {
                report(&game.failed, error);
            }
        });
        game.settle();
        Ok(game)
    }

    /// Runs what promises have made ready.
    fn settle(&self) {
        self.context.with(|ctx| {
            // A job that throws is reported, and the rest still run.
            while let Err(error) = ctx.drain_jobs() {
                match error.into_value(&ctx) {
                    Ok(thrown) => report(&self.failed, describe(&ctx, &thrown)),
                    Err(error) => report(&self.failed, error),
                }
            }
        });
    }

    /// Calls a function of the prelude's, then lets promises run.
    pub fn call(&self, function: &str, set: impl for<'js> FnOnce(&Object<'js>) -> Result<()>) {
        self.context.with(|ctx| {
            let done = (|| -> Result<()> {
                let details = Object::new(ctx.clone())?;
                set(&details)?;
                let function: Function = ctx.globals().get(function)?;
                function.call((details,))
            })();
            if let Err(error) = done.catch(&ctx) {
                report(&self.failed, error);
            }
        });
        self.settle();
    }

    pub fn failed(&self) -> bool {
        self.failed.get()
    }
}

fn describe<'js>(ctx: &Ctx<'js>, value: &Value<'js>) -> String {
    let say: Result<String> = ctx
        .globals()
        .get::<_, Function>("__describe")
        .and_then(|say| say.call((value.clone(),)));
    say.unwrap_or_else(|_| "something that cannot be described".into())
}
