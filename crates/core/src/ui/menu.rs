//! Menus and panels described by `*.ui.json` files: laid out like CSS flexbox,
//! worked with the mouse, keyboard or a gamepad, and drawn with the rest of the
//! interface. The host loads the images a file names and hears which buttons
//! were pressed; everything else happens here.
//!
//! Files are untrusted input: every failure is an `Err` naming the place.

use super::{Align, BoxStyle, Color, Rect, Shadow, TextStyle, Ui, UiError};
use crate::color::parse_hex;
use crate::input::{Gamepad, Keyboard};
use crate::model::check_uri;
use serde_json::{Map, Value};
use std::collections::{BTreeMap, HashMap};
use std::fmt;
use std::rc::Rc;
use taffy::prelude as flex;

pub const FORMAT: &str = "bruin-ui";
pub const VERSION: u64 = 1;
const MAX_BYTES: usize = 1024 * 1024;
const MAX_NODES: usize = 2_000;
const MAX_DEPTH: usize = 32;
const MAX_ASSETS: usize = 256;
/// The fonts a file may name, in the order the host gives them.
pub const FONTS: [&str; 3] = ["regular", "bold", "black"];

#[derive(Debug)]
pub struct MenuError(String);

impl fmt::Display for MenuError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "invalid ui file: {}", self.0)
    }
}

impl std::error::Error for MenuError {}

type Result<T> = std::result::Result<T, MenuError>;

fn invalid<T>(path: &str, message: impl fmt::Display) -> Result<T> {
    Err(MenuError(format!("{path}: {message}")))
}

#[derive(Clone, Copy, Debug)]
enum Length {
    Pixels(f32),
    /// As a share of 1.
    Share(f32),
}

/// What a node or a named style sets. What is unset comes from elsewhere.
#[derive(Clone, Debug, Default)]
struct Props {
    row: Option<bool>,
    gap: Option<f32>,
    /// Top, right, bottom, left.
    padding: Option<[f32; 4]>,
    margin: Option<[f32; 4]>,
    align: Option<flex::AlignItems>,
    justify: Option<flex::JustifyContent>,
    width: Option<Length>,
    height: Option<Length>,
    min_width: Option<Length>,
    max_width: Option<Length>,
    max_height: Option<Length>,
    grow: Option<f32>,
    absolute: Option<bool>,
    /// Top, right, bottom, left.
    inset: [Option<Length>; 4],
    background: Option<Color>,
    gradient: Option<(Color, f32)>,
    radius: Option<f32>,
    border: Option<(f32, Color)>,
    /// A border outside the box: width, color and gap.
    outline: Option<(f32, Color, f32)>,
    shadow: Option<Shadow>,
    color: Option<Color>,
    size: Option<f32>,
    font: Option<usize>,
    text_align: Option<Align>,
    line_height: Option<f32>,
    text_shadow: Option<Shadow>,
    uppercase: Option<bool>,
    tint: Option<Color>,
    fill: Option<Color>,
    fill_gradient: Option<(Color, f32)>,
}

impl Props {
    /// Takes what `over` sets in place of its own.
    fn merge(&mut self, over: &Props) {
        macro_rules! take {
            ($($field:ident),*) => {
                $(if over.$field.is_some() { self.$field = over.$field; })*
            };
        }
        take!(
            row,
            gap,
            padding,
            margin,
            align,
            justify,
            width,
            height,
            min_width,
            max_width,
            max_height,
            grow,
            absolute,
            background,
            gradient,
            radius,
            border,
            outline,
            shadow,
            color,
            size,
            font,
            text_align,
            line_height,
            text_shadow,
            uppercase,
            tint,
            fill,
            fill_gradient
        );
        for (mine, theirs) in self.inset.iter_mut().zip(over.inset) {
            *mine = theirs.or(*mine);
        }
    }

    /// What of its text settings pass to what is inside it.
    fn inherited(&self) -> Props {
        Props {
            color: self.color,
            size: self.size,
            font: self.font,
            text_align: self.text_align,
            line_height: self.line_height,
            text_shadow: self.text_shadow,
            uppercase: self.uppercase,
            ..Props::default()
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    Box,
    Text,
    Image,
    Button,
    Bar,
}

#[derive(Debug)]
struct Node {
    kind: Kind,
    id: String,
    action: String,
    text: String,
    image: Option<usize>,
    value: f32,
    visible: bool,
    /// Its named styles and its own properties, without what it inherits.
    props: Props,
    /// What changes while it has the focus.
    focus: Option<Box<Props>>,
    parent: Option<usize>,
    children: Vec<usize>,
}

/// A checked file, which menus are made from.
#[derive(Debug)]
pub struct Document {
    /// Parents before children; the first is the root.
    nodes: Vec<Node>,
    /// The named styles, for a game to apply while the menu is in use.
    styles: HashMap<String, (Props, Option<Props>)>,
    ids: HashMap<String, usize>,
    images: Vec<String>,
    /// The window size below which everything shrinks to fit.
    fit: Option<(f32, f32)>,
}

// ----- reading ----------------------------------------------------------------

fn number(value: &Value, path: &str) -> Result<f32> {
    match value.as_f64() {
        Some(n) if (n as f32).is_finite() => Ok(n as f32),
        _ => invalid(path, "must be a number"),
    }
}

fn amount(value: &Value, path: &str) -> Result<f32> {
    match number(value, path)? {
        n if n >= 0.0 => Ok(n),
        _ => invalid(path, "must be 0 or more"),
    }
}

fn string<'a>(value: &'a Value, path: &str) -> Result<&'a str> {
    value
        .as_str()
        .map_or_else(|| invalid(path, "must be text"), Ok)
}

fn flag(value: &Value, path: &str) -> Result<bool> {
    value
        .as_bool()
        .map_or_else(|| invalid(path, "must be true or false"), Ok)
}

fn object<'a>(value: &'a Value, path: &str) -> Result<&'a Map<String, Value>> {
    value
        .as_object()
        .map_or_else(|| invalid(path, "must be an object"), Ok)
}

/// `"#rgb"`, `"#rrggbb"`, `"#rrggbbaa"`, or `[r, g, b]` or `[r, g, b, a]`.
fn color(value: &Value, path: &str) -> Result<Color> {
    let found = match value {
        Value::String(text) => {
            let alpha = (text.len() == 9 && text.is_ascii())
                .then(|| u8::from_str_radix(&text[7..], 16).ok())
                .flatten();
            let (rgb, alpha) = match alpha {
                Some(a) => (&text[..7], f32::from(a) / 255.0),
                None => (text.as_str(), 1.0),
            };
            parse_hex(rgb).map(|[r, g, b]| [r as f32, g as f32, b as f32, alpha])
        }
        Value::Array(list) if (3..=4).contains(&list.len()) => {
            let part = |v: &Value| v.as_f64().filter(|v| (0.0..=1.0).contains(v));
            let parts: Vec<f32> = list.iter().filter_map(part).map(|v| v as f32).collect();
            (parts.len() == list.len())
                .then(|| [parts[0], parts[1], parts[2], *parts.get(3).unwrap_or(&1.0)])
        }
        _ => None,
    };
    found.map_or_else(
        || invalid(path, "must be a color such as \"#1d2338\" or \"#1d2338cc\""),
        Ok,
    )
}

/// A number of pixels, or a share such as `"50%"`.
fn length(value: &Value, path: &str) -> Result<Length> {
    if let Some(text) = value.as_str() {
        let share = text.strip_suffix('%').and_then(|t| t.parse::<f32>().ok());
        return match share.filter(|s| s.is_finite()) {
            Some(share) => Ok(Length::Share(share / 100.0)),
            None => invalid(path, "must be a number or a percentage"),
        };
    }
    Ok(Length::Pixels(number(value, path)?))
}

/// One number for every side, `[vertical, horizontal]`, or all four.
fn sides(value: &Value, path: &str) -> Result<[f32; 4]> {
    let Some(list) = value.as_array() else {
        return Ok([number(value, path)?; 4]);
    };
    let n = list
        .iter()
        .map(|v| number(v, path))
        .collect::<Result<Vec<_>>>()?;
    match n[..] {
        [v, h] => Ok([v, h, v, h]),
        [t, r, b, l] => Ok([t, r, b, l]),
        _ => invalid(
            path,
            "must be a number, [vertical, horizontal] or four sides",
        ),
    }
}

/// An object with only these fields.
fn fields<'a>(value: &'a Value, allowed: &[&str], path: &str) -> Result<&'a Map<String, Value>> {
    let map = object(value, path)?;
    match map.keys().find(|k| !allowed.contains(&k.as_str())) {
        Some(key) => invalid(path, format_args!("does not have a field \"{key}\"")),
        None => Ok(map),
    }
}

fn gradient(value: &Value, path: &str) -> Result<(Color, f32)> {
    let map = fields(value, &["to", "angle"], path)?;
    let to = map.get("to").map_or_else(
        || invalid(path, "needs a color to blend to"),
        |v| color(v, path),
    )?;
    let angle = map.get("angle").map_or(Ok(0.0), |v| number(v, path))?;
    Ok((to, angle.to_radians()))
}

fn shadow(value: &Value, path: &str) -> Result<Shadow> {
    let map = fields(value, &["color", "blur", "x", "y"], path)?;
    let get = |name: &str, usual: f32| map.get(name).map_or(Ok(usual), |v| number(v, path));
    Ok(Shadow {
        color: map
            .get("color")
            .map_or(Ok([0.0, 0.0, 0.0, 0.5]), |v| color(v, path))?,
        blur: get("blur", 12.0)?.max(0.0),
        x: get("x", 0.0)?,
        y: get("y", 4.0)?,
    })
}

/// Sets one property from a field of that name. False if there is none such.
fn property(props: &mut Props, name: &str, value: &Value, path: &str) -> Result<bool> {
    let choice = |options: &[&str]| -> Result<usize> {
        let text = string(value, path)?;
        options.iter().position(|o| *o == text).map_or_else(
            || invalid(path, format_args!("must be one of {}", options.join(", "))),
            Ok,
        )
    };
    match name {
        "direction" => props.row = Some(choice(&["column", "row"])? == 1),
        "gap" => props.gap = Some(amount(value, path)?),
        "padding" => props.padding = Some(sides(value, path)?),
        "margin" => props.margin = Some(sides(value, path)?),
        "align" => {
            use flex::AlignItems as A;
            let all = [A::FlexStart, A::Center, A::FlexEnd, A::Stretch];
            props.align = Some(all[choice(&["start", "center", "end", "stretch"])?]);
        }
        "justify" => {
            use flex::JustifyContent as J;
            let all = [J::FlexStart, J::Center, J::FlexEnd, J::SpaceBetween];
            props.justify = Some(all[choice(&["start", "center", "end", "between"])?]);
        }
        "width" => props.width = Some(length(value, path)?),
        "height" => props.height = Some(length(value, path)?),
        "minWidth" => props.min_width = Some(length(value, path)?),
        "maxWidth" => props.max_width = Some(length(value, path)?),
        "maxHeight" => props.max_height = Some(length(value, path)?),
        "grow" => props.grow = Some(amount(value, path)?),
        "position" => props.absolute = Some(choice(&["relative", "absolute"])? == 1),
        "top" => props.inset[0] = Some(length(value, path)?),
        "right" => props.inset[1] = Some(length(value, path)?),
        "bottom" => props.inset[2] = Some(length(value, path)?),
        "left" => props.inset[3] = Some(length(value, path)?),
        "background" => props.background = Some(color(value, path)?),
        "gradient" => props.gradient = Some(gradient(value, path)?),
        "radius" => props.radius = Some(amount(value, path)?),
        "border" | "outline" => {
            let allowed: &[&str] = if name == "border" {
                &["width", "color"]
            } else {
                &["width", "color", "gap"]
            };
            let map = fields(value, allowed, path)?;
            let width = map.get("width").map_or(Ok(2.0), |v| amount(v, path))?;
            let paint = map
                .get("color")
                .map_or_else(|| invalid(path, "needs a color"), |v| color(v, path))?;
            let gap = map.get("gap").map_or(Ok(3.0), |v| number(v, path))?;
            if name == "border" {
                props.border = Some((width, paint));
            } else {
                props.outline = Some((width, paint, gap));
            }
        }
        "shadow" => props.shadow = Some(shadow(value, path)?),
        "color" => props.color = Some(color(value, path)?),
        "size" => props.size = Some(amount(value, path)?.min(400.0)),
        "font" => props.font = Some(choice(&FONTS)?),
        "textAlign" => {
            let all = [Align::Left, Align::Center, Align::Right];
            props.text_align = Some(all[choice(&["left", "center", "right"])?]);
        }
        "lineHeight" => props.line_height = Some(amount(value, path)?),
        "textShadow" => props.text_shadow = Some(shadow(value, path)?),
        "uppercase" => props.uppercase = Some(flag(value, path)?),
        "tint" => props.tint = Some(color(value, path)?),
        "fill" => props.fill = Some(color(value, path)?),
        "fillGradient" => props.fill_gradient = Some(gradient(value, path)?),
        _ => return Ok(false),
    }
    Ok(true)
}

struct Reader<'a> {
    styles: BTreeMap<&'a str, (Props, Option<Props>)>,
    images: BTreeMap<&'a str, usize>,
    nodes: Vec<Node>,
    ids: HashMap<String, usize>,
}

impl<'a> Reader<'a> {
    /// A style's properties, and those for when it has the focus.
    fn style(value: &Value, path: &str) -> Result<(Props, Option<Props>)> {
        let mut props = Props::default();
        let mut focused = None;
        for (name, value) in object(value, path)? {
            let here = format!("{path}.{name}");
            if name == "focus" {
                let mut focus = Props::default();
                for (name, value) in object(value, &here)? {
                    if !property(&mut focus, name, value, &format!("{here}.{name}"))? {
                        return invalid(&here, format_args!("cannot set \"{name}\""));
                    }
                }
                focused = Some(focus);
            } else if !property(&mut props, name, value, &here)? {
                return invalid(&here, "is not a style property");
            }
        }
        Ok((props, focused))
    }

    fn node(
        &mut self,
        value: &'a Value,
        parent: Option<usize>,
        path: &str,
        depth: usize,
    ) -> Result<usize> {
        if depth > MAX_DEPTH || self.nodes.len() >= MAX_NODES {
            return invalid(path, "the file nests too deeply or has too many nodes");
        }
        let map = object(value, path)?;
        let field = |name: &str| format!("{path}.{name}");
        let kind = match map.get("type").map(|v| string(v, &field("type"))) {
            None => Kind::Box,
            Some(kind) => match kind? {
                "box" => Kind::Box,
                "text" => Kind::Text,
                "image" => Kind::Image,
                "button" => Kind::Button,
                "bar" => Kind::Bar,
                other => {
                    return invalid(
                        &field("type"),
                        format_args!("\"{other}\" is not box, text, image, button or bar"),
                    )
                }
            },
        };

        // Named styles in order, then the node's own properties.
        let mut named = Props::default();
        let mut focus: Option<Props> = None;
        let mut add_focus = |extra: &Option<Props>| {
            if let Some(extra) = extra {
                focus.get_or_insert_with(Props::default).merge(extra);
            }
        };
        if let Some(style) = map.get("style") {
            let names = match style {
                Value::Array(list) => list.iter().collect(),
                one => vec![one],
            };
            for name in names {
                let name = string(name, &field("style"))?;
                let Some((props, focused)) = self.styles.get(name) else {
                    return invalid(
                        &field("style"),
                        format_args!("there is no style \"{name}\""),
                    );
                };
                named.merge(props);
                add_focus(focused);
            }
        }

        let mut node = Node {
            kind,
            id: String::new(),
            action: String::new(),
            text: String::new(),
            image: None,
            value: 0.0,
            visible: true,
            props: Props::default(),
            focus: None,
            parent,
            children: Vec::new(),
        };
        let mut own = Props::default();
        let mut children = None;
        for (name, value) in map {
            let here = field(name);
            match name.as_str() {
                "type" | "style" => {}
                "id" => node.id = string(value, &here)?.to_string(),
                "action" if kind == Kind::Button => {
                    node.action = string(value, &here)?.to_string();
                }
                "text" if matches!(kind, Kind::Text | Kind::Button) => {
                    node.text = string(value, &here)?.to_string();
                }
                "image" if kind == Kind::Image => {
                    let name = string(value, &here)?;
                    let Some(&index) = self.images.get(name) else {
                        return invalid(&here, format_args!("there is no image \"{name}\""));
                    };
                    node.image = Some(index);
                }
                "value" if kind == Kind::Bar => node.value = number(value, &here)?,
                "visible" => node.visible = flag(value, &here)?,
                "focus" => {
                    let (focused, _) = Self::style(value, &here)?;
                    add_focus(&Some(focused));
                }
                "children" if matches!(kind, Kind::Box | Kind::Button) => {
                    children = Some(
                        value
                            .as_array()
                            .map_or_else(|| invalid(&here, "must be a list"), Ok)?,
                    );
                }
                _ => {
                    if !property(&mut own, name, value, &here)? {
                        return invalid(&here, "is not a field of this kind of node");
                    }
                }
            }
        }
        named.merge(&own);
        node.focus = focus.map(Box::new);
        if kind == Kind::Image
            && (node.image.is_none() || named.width.is_none() || named.height.is_none())
        {
            return invalid(path, "an image needs an image, a width and a height");
        }
        node.props = named;

        let index = self.nodes.len();
        if !node.id.is_empty() && self.ids.insert(node.id.clone(), index).is_some() {
            return invalid(&field("id"), format_args!("\"{}\" is used twice", node.id));
        }
        self.nodes.push(node);
        for (i, child) in children.into_iter().flatten().enumerate() {
            let path = format!("{path}.children[{i}]");
            let made = self.node(child, Some(index), &path, depth + 1)?;
            self.nodes[index].children.push(made);
        }
        Ok(index)
    }
}

impl Document {
    pub fn parse(file: &[u8]) -> Result<Self> {
        if file.len() > MAX_BYTES {
            return invalid("file", "is too large");
        }
        let value: Value =
            serde_json::from_slice(file).map_err(|e| MenuError(format!("not JSON ({e})")))?;
        if value.get("format").and_then(Value::as_str) != Some(FORMAT) {
            return invalid("format", format_args!("must be \"{FORMAT}\""));
        }
        if value.get("version").and_then(Value::as_u64) != Some(VERSION) {
            return invalid(
                "version",
                format_args!("only version {VERSION} is supported"),
            );
        }
        let top = fields(
            &value,
            &["format", "version", "fit", "images", "styles", "root"],
            "file",
        )?;

        let mut reader = Reader {
            styles: BTreeMap::new(),
            images: BTreeMap::new(),
            nodes: Vec::new(),
            ids: HashMap::new(),
        };
        let mut images = Vec::new();
        if let Some(list) = top.get("images") {
            for (name, uri) in object(list, "images")? {
                let path = format!("images.{name}");
                let uri = string(uri, &path)?;
                if uri.is_empty() {
                    return invalid(&path, "is empty");
                }
                check_uri(uri).or_else(|e| invalid(&path, e))?;
                reader.images.insert(name, images.len());
                images.push(uri.to_string());
            }
        }
        if let Some(styles) = top.get("styles") {
            for (name, style) in object(styles, "styles")? {
                let read = Reader::style(style, &format!("styles.{name}"))?;
                reader.styles.insert(name, read);
            }
        }
        if images.len() > MAX_ASSETS || reader.styles.len() > MAX_ASSETS {
            return invalid("file", "has too many images or styles");
        }
        let fit = top
            .get("fit")
            .map(|v| match v.as_array().map(Vec::as_slice) {
                Some([w, h]) => Ok((amount(w, "fit")?.max(1.0), amount(h, "fit")?.max(1.0))),
                _ => invalid("fit", "must be [width, height]"),
            })
            .transpose()?;
        let Some(root) = top.get("root") else {
            return invalid("root", "is missing");
        };
        reader.node(root, None, "root", 1)?;
        Ok(Self {
            styles: reader
                .styles
                .into_iter()
                .map(|(name, style)| (name.to_string(), style))
                .collect(),
            nodes: reader.nodes,
            ids: reader.ids,
            images,
            fit,
        })
    }

    /// The images the host has to load, as URIs relative to the file.
    pub fn images(&self) -> &[String] {
        &self.images
    }
}

// ----- using ------------------------------------------------------------------

/// What a game changes about one node. What is `None` stays as it was.
#[derive(Clone, Debug, Default)]
pub struct NodeChange {
    pub text: Option<String>,
    /// A bar's fill, from 0 to 1.
    pub value: Option<f32>,
    pub visible: Option<bool>,
    /// A named style of the file, laid over the node's own; `""` takes it off.
    pub style: Option<String>,
}

/// A document in use: what is showing, what has been changed and what has the
/// focus.
pub struct Menu {
    document: Rc<Document>,
    textures: Vec<u32>,
    fonts: [u32; 3],
    changes: HashMap<usize, NodeChange>,
    /// Where each node was last drawn, in logical pixels.
    drawn: Vec<Option<Rect>>,
    focus: Option<usize>,
    /// The button the pointer was pressed on.
    armed: Option<usize>,
    /// Just shown, and so not yet answering to this frame's input.
    fresh: bool,
}

/// This frame's input to menus.
#[derive(Clone, Copy, Debug, Default)]
pub struct MenuInput {
    /// The view's size in logical pixels.
    pub width: f32,
    pub height: f32,
    /// Where the pointer is, if it is over the view.
    pub pointer: (f32, f32),
    pub pointer_moved: bool,
    pub pressed: bool,
    pub released: bool,
    /// Items to move the focus down by.
    pub step: i32,
    pub activate: bool,
    pub cancel: bool,
}

#[derive(Debug, PartialEq, Eq)]
pub struct MenuEvent {
    pub menu: u32,
    /// The player backed out, with no button pressed.
    pub cancel: bool,
    pub action: String,
    /// The id of the button.
    pub id: String,
}

/// Where each node landed, in the document's units; `None` if hidden.
struct Layout {
    places: Vec<Option<Rect>>,
    /// Each node's properties with what it inherits and what the game applied.
    props: Vec<Props>,
    /// Logical pixels to a unit.
    zoom: f32,
}

impl Menu {
    fn node(&self, id: &str) -> std::result::Result<usize, UiError> {
        let found = self.document.ids.get(id).copied();
        found.ok_or(UiError("the menu has no node with that id"))
    }

    fn shows(&self, index: usize) -> bool {
        self.changes
            .get(&index)
            .and_then(|c| c.visible)
            .unwrap_or(self.document.nodes[index].visible)
    }

    /// The style a game has laid over a node.
    fn applied(&self, index: usize) -> Option<&(Props, Option<Props>)> {
        let name = self.changes.get(&index)?.style.as_ref()?;
        self.document.styles.get(name)
    }

    fn resolve(&self) -> Vec<Props> {
        let mut all: Vec<Props> = Vec::with_capacity(self.document.nodes.len());
        for (index, node) in self.document.nodes.iter().enumerate() {
            let mut props = node
                .parent
                .map_or_else(Props::default, |p| all[p].inherited());
            props.merge(&node.props);
            if let Some((applied, _)) = self.applied(index) {
                props.merge(applied);
            }
            all.push(props);
        }
        all
    }

    fn text_of(&self, index: usize, props: &Props) -> String {
        let node = &self.document.nodes[index];
        let text = self
            .changes
            .get(&index)
            .and_then(|c| c.text.as_ref())
            .unwrap_or(&node.text);
        if props.uppercase == Some(true) {
            text.to_uppercase()
        } else {
            text.clone()
        }
    }

    fn text_style(&self, props: &Props, scale: f32) -> TextStyle {
        TextStyle {
            font: self.fonts[props.font.unwrap_or(0)],
            size: props.size.unwrap_or(16.0) * scale,
            color: props.color.unwrap_or([1.0; 4]),
            align: props.text_align.unwrap_or_default(),
            max_width: None,
            line_height: props.line_height.unwrap_or(1.25),
            shadow: props.text_shadow.map(|s| Shadow {
                x: s.x * scale,
                y: s.y * scale,
                ..s
            }),
        }
    }

    /// The buttons that can be seen, in the file's order.
    fn buttons(&self, layout: &Layout) -> Vec<usize> {
        (0..self.document.nodes.len())
            .filter(|&i| self.document.nodes[i].kind == Kind::Button && layout.places[i].is_some())
            .collect()
    }

    fn layout(&self, ui: &Ui, width: f32, height: f32) -> Layout {
        let zoom = self
            .document
            .fit
            .map_or(1.0, |(w, h)| (width / w).min(height / h).min(1.0))
            .max(0.05);
        let mut places = vec![None; self.document.nodes.len()];
        let props = self.resolve();
        let mut tree: flex::TaffyTree<usize> = flex::TaffyTree::new();
        let mut made: Vec<Option<flex::NodeId>> = vec![None; self.document.nodes.len()];
        // Children come after parents, so going backward makes them first.
        for index in (0..self.document.nodes.len()).rev() {
            let node = &self.document.nodes[index];
            if !self.shows(index) {
                continue;
            }
            let mut style = flex_style(node, &props[index]);
            if node.parent.is_none() {
                style.size = flex::Size {
                    width: flex::Dimension::length(width / zoom),
                    height: flex::Dimension::length(height / zoom),
                };
            }
            let children: Vec<_> = node.children.iter().filter_map(|&c| made[c]).collect();
            made[index] = if node.children.is_empty() {
                tree.new_leaf_with_context(style, index).ok()
            } else {
                tree.new_with_children(style, &children).ok()
            };
        }
        let Some(root) = made.first().copied().flatten() else {
            return Layout {
                places,
                props,
                zoom,
            };
        };
        let space = flex::Size {
            width: flex::AvailableSpace::Definite(width / zoom),
            height: flex::AvailableSpace::Definite(height / zoom),
        };
        // A layout that cannot be made leaves the menu unseen.
        let _ = tree.compute_layout_with_measure(root, space, |known, room, _, context, _| {
            let nothing = flex::Size::ZERO;
            let Some(&mut index) = context else {
                return nothing;
            };
            let node = &self.document.nodes[index];
            if !matches!(node.kind, Kind::Text | Kind::Button) {
                return nothing;
            }
            let mut style = self.text_style(&props[index], 1.0);
            style.max_width = known.width.or(match room.width {
                flex::AvailableSpace::Definite(w) => Some(w),
                flex::AvailableSpace::MinContent => Some(0.0),
                flex::AvailableSpace::MaxContent => None,
            });
            let text = self.text_of(index, &props[index]);
            let (w, h) = ui.measure(&text, &style).unwrap_or((0.0, 0.0));
            flex::Size {
                width: known.width.unwrap_or(w.ceil()),
                height: known.height.unwrap_or(h),
            }
        });
        for index in 0..self.document.nodes.len() {
            let Some(found) = made[index].and_then(|n| tree.layout(n).ok()) else {
                continue;
            };
            // A node within a hidden one is hidden with it.
            let parent = self.document.nodes[index].parent;
            let origin = match parent {
                Some(p) => match places[p] {
                    Some(Rect { x, y, .. }) => (x, y),
                    None => continue,
                },
                None => (0.0, 0.0),
            };
            places[index] = Some(Rect {
                x: origin.0 + found.location.x,
                y: origin.1 + found.location.y,
                width: found.size.width,
                height: found.size.height,
            });
        }
        Layout {
            places,
            props,
            zoom,
        }
    }

    /// Moves the focus and presses buttons as the input asks. Also says
    /// whether the pointer is over a button.
    fn answer(&mut self, menu: u32, layout: &Layout, input: &MenuInput) -> (Vec<MenuEvent>, bool) {
        let buttons = self.buttons(layout);
        if !self.focus.is_some_and(|f| buttons.contains(&f)) {
            self.focus = buttons.first().copied();
        }
        let mut events = Vec::new();
        let at = (input.pointer.0 / layout.zoom, input.pointer.1 / layout.zoom);
        let under = buttons.iter().rev().copied().find(|&i| {
            layout.places[i].is_some_and(|r| {
                at.0 >= r.x && at.0 < r.x + r.width && at.1 >= r.y && at.1 < r.y + r.height
            })
        });
        if std::mem::take(&mut self.fresh) {
            return (events, under.is_some());
        }
        if input.pointer_moved || input.pressed {
            self.focus = under.or(self.focus);
        }
        if input.pressed {
            self.armed = under;
        }
        let mut chosen = None;
        if input.released {
            chosen = self.armed.take().filter(|&a| under == Some(a));
        }
        if input.step != 0 && !buttons.is_empty() {
            let current = self
                .focus
                .and_then(|f| buttons.iter().position(|&b| b == f))
                .unwrap_or(0);
            let next = (current as i32 + input.step).rem_euclid(buttons.len() as i32);
            self.focus = Some(buttons[next as usize]);
        }
        if input.activate {
            chosen = self.focus;
        }
        if let Some(button) = chosen {
            let node = &self.document.nodes[button];
            events.push(MenuEvent {
                menu,
                cancel: false,
                action: node.action.clone(),
                id: node.id.clone(),
            });
        }
        if input.cancel {
            events.push(MenuEvent {
                menu,
                cancel: true,
                action: String::new(),
                id: String::new(),
            });
        }
        (events, under.is_some())
    }

    fn draw(&self, ui: &mut Ui, layout: &Layout, focus: Option<usize>) {
        let s = layout.zoom;
        for (index, node) in self.document.nodes.iter().enumerate() {
            let Some(place) = layout.places[index] else {
                continue;
            };
            let mut props = layout.props[index].clone();
            if focus == Some(index) {
                if let Some(focused) = &node.focus {
                    props.merge(focused);
                }
                if let Some((_, Some(focused))) = self.applied(index) {
                    props.merge(focused);
                }
            }
            let rect = Rect {
                x: place.x * s,
                y: place.y * s,
                width: place.width * s,
                height: place.height * s,
            };
            let radius = props.radius.unwrap_or(0.0) * s;
            if let Some((width, color, gap)) = props.outline {
                let out = (gap + width) * s;
                let around = Rect {
                    x: rect.x - out,
                    y: rect.y - out,
                    width: rect.width + out * 2.0,
                    height: rect.height + out * 2.0,
                };
                let _ = ui.rect(
                    around,
                    &BoxStyle {
                        radius: radius + out,
                        border: Some((width * s, color)),
                        ..BoxStyle::default()
                    },
                );
            }
            let _ = ui.rect(
                rect,
                &BoxStyle {
                    color: props.background.unwrap_or([0.0; 4]),
                    gradient: props.gradient,
                    radius,
                    border: props.border.map(|(w, c)| (w * s, c)),
                    shadow: props.shadow.map(|d| Shadow {
                        blur: d.blur * s,
                        x: d.x * s,
                        y: d.y * s,
                        ..d
                    }),
                },
            );
            match node.kind {
                Kind::Image => {
                    if let Some(&texture) = node.image.and_then(|i| self.textures.get(i)) {
                        let tint = props.tint.unwrap_or([1.0; 4]);
                        let _ = ui.image(texture, rect, [0.0, 0.0, 1.0, 1.0], tint, radius, 0.0);
                    }
                }
                Kind::Bar => {
                    let value = self
                        .changes
                        .get(&index)
                        .and_then(|c| c.value)
                        .unwrap_or(node.value)
                        .clamp(0.0, 1.0);
                    if value > 0.0 {
                        let color = props.fill.unwrap_or([1.0; 4]);
                        let filled = Rect {
                            width: rect.width * value,
                            ..rect
                        };
                        let _ = ui.rect(
                            filled,
                            &BoxStyle {
                                color,
                                gradient: props.fill_gradient,
                                radius,
                                ..BoxStyle::default()
                            },
                        );
                    }
                }
                Kind::Text | Kind::Button => {
                    let text = self.text_of(index, &props);
                    if text.is_empty() {
                        continue;
                    }
                    let [top, right, bottom, left] = layout.props[index]
                        .padding
                        .unwrap_or(default_padding(node.kind));
                    let mut style = self.text_style(&props, s);
                    // A button's label sits in its middle unless told otherwise.
                    if node.kind == Kind::Button && props.text_align.is_none() {
                        style.align = Align::Center;
                    }
                    let inner = (place.width - left - right).max(0.0) * s;
                    // A little room, so that rounding does not wrap it again.
                    style.max_width = Some(inner + 1.0);
                    let x = rect.x
                        + left * s
                        + match style.align {
                            Align::Left => 0.0,
                            Align::Center => inner / 2.0,
                            Align::Right => inner,
                        };
                    let mut y = rect.y + top * s;
                    if node.kind == Kind::Button {
                        if let Ok((_, height)) = ui.measure(&text, &style) {
                            let room = (place.height - top - bottom).max(0.0) * s;
                            y += (room - height) / 2.0;
                        }
                    }
                    let _ = ui.text(&text, x, y, &style);
                }
                Kind::Box => {}
            }
        }
    }
}

fn default_padding(kind: Kind) -> [f32; 4] {
    if kind == Kind::Button {
        [10.0, 24.0, 10.0, 24.0]
    } else {
        [0.0; 4]
    }
}

fn dimension(length: Option<Length>) -> flex::Dimension {
    match length {
        Some(Length::Pixels(v)) => flex::Dimension::length(v),
        Some(Length::Share(v)) => flex::Dimension::percent(v),
        None => flex::Dimension::auto(),
    }
}

fn offset(length: Option<Length>) -> flex::LengthPercentageAuto {
    match length {
        Some(Length::Pixels(v)) => flex::LengthPercentageAuto::length(v),
        Some(Length::Share(v)) => flex::LengthPercentageAuto::percent(v),
        None => flex::LengthPercentageAuto::auto(),
    }
}

fn flex_style(node: &Node, p: &Props) -> flex::Style {
    let [top, right, bottom, left] = p.padding.unwrap_or(default_padding(node.kind));
    let space = flex::LengthPercentage::length;
    let gap = p.gap.unwrap_or(0.0);
    let margin = p.margin.unwrap_or([0.0; 4]);
    let mut style = flex::Style {
        display: flex::Display::Flex,
        flex_direction: if p.row == Some(true) {
            flex::FlexDirection::Row
        } else {
            flex::FlexDirection::Column
        },
        gap: flex::Size {
            width: space(gap),
            height: space(gap),
        },
        padding: flex::Rect {
            top: space(top),
            right: space(right),
            bottom: space(bottom),
            left: space(left),
        },
        margin: flex::Rect {
            top: offset(Some(Length::Pixels(margin[0]))),
            right: offset(Some(Length::Pixels(margin[1]))),
            bottom: offset(Some(Length::Pixels(margin[2]))),
            left: offset(Some(Length::Pixels(margin[3]))),
        },
        align_items: p.align,
        justify_content: p.justify,
        size: flex::Size {
            width: dimension(p.width),
            height: dimension(p.height),
        },
        min_size: flex::Size {
            width: dimension(p.min_width),
            height: flex::Dimension::auto(),
        },
        max_size: flex::Size {
            width: dimension(p.max_width),
            height: dimension(p.max_height),
        },
        flex_grow: p.grow.unwrap_or(0.0),
        ..flex::Style::default()
    };
    if p.absolute == Some(true) {
        style.position = flex::Position::Absolute;
        style.inset = flex::Rect {
            top: offset(p.inset[0]),
            right: offset(p.inset[1]),
            bottom: offset(p.inset[2]),
            left: offset(p.inset[3]),
        };
    }
    if node.kind == Kind::Bar && p.height.is_none() {
        style.size.height = flex::Dimension::length(12.0);
    }
    style
}

impl Ui {
    /// Makes a menu from a document, whose images are already textures, in the
    /// document's order, with the regular, bold and black fonts. It starts
    /// hidden.
    pub fn add_menu(
        &mut self,
        document: Rc<Document>,
        textures: Vec<u32>,
        fonts: [u32; 3],
    ) -> std::result::Result<u32, UiError> {
        if textures.len() != document.images.len() {
            return Err(UiError("parts of the menu are missing"));
        }
        if !fonts.iter().all(|&f| self.fonts.contains(f)) {
            return Err(UiError("the menu's fonts are missing"));
        }
        Ok(self.menus.insert(Menu {
            document,
            textures,
            fonts,
            changes: HashMap::new(),
            drawn: Vec::new(),
            focus: None,
            armed: None,
            fresh: false,
        }))
    }

    fn menu(&mut self, id: u32) -> std::result::Result<&mut Menu, UiError> {
        self.menus
            .get_mut(id)
            .ok_or(UiError("the menu does not exist (was it destroyed?)"))
    }

    /// Shows a menu above those already showing, with its first button
    /// focused. Showing one already shown does nothing.
    pub fn show_menu(&mut self, id: u32) -> std::result::Result<(), UiError> {
        let shown = self.shown.contains(&id);
        let menu = self.menu(id)?;
        if !shown {
            (menu.focus, menu.armed, menu.fresh) = (None, None, true);
            menu.drawn.clear();
            self.shown.push(id);
        }
        Ok(())
    }

    pub fn hide_menu(&mut self, id: u32) -> std::result::Result<(), UiError> {
        self.menu(id)?;
        self.shown.retain(|&shown| shown != id);
        Ok(())
    }

    pub fn menu_shown(&self, id: u32) -> bool {
        self.shown.contains(&id)
    }

    pub fn remove_menu(&mut self, id: u32) -> std::result::Result<(), UiError> {
        self.hide_menu(id)?;
        self.menus.remove(id);
        Ok(())
    }

    /// Changes the node with this id.
    pub fn set_menu_node(
        &mut self,
        id: u32,
        node: &str,
        new: NodeChange,
    ) -> std::result::Result<(), UiError> {
        if new.value.is_some_and(|v| !v.is_finite()) {
            return Err(UiError("a value must be finite"));
        }
        if new.text.as_ref().is_some_and(|t| t.len() > super::MAX_TEXT) {
            return Err(UiError("that is too much text to draw at once"));
        }
        let menu = self.menu(id)?;
        let index = menu.node(node)?;
        let styles = &menu.document.styles;
        if new
            .style
            .as_ref()
            .is_some_and(|s| !s.is_empty() && !styles.contains_key(s))
        {
            return Err(UiError("the menu has no style of that name"));
        }
        let change = menu.changes.entry(index).or_default();
        change.text = new.text.or(change.text.take());
        change.value = new.value.or(change.value);
        change.visible = new.visible.or(change.visible);
        change.style = new.style.or(change.style.take());
        Ok(())
    }

    /// Where a node was when the menu was last drawn, in logical pixels. `None`
    /// if it was hidden, or the menu has not been drawn since it was shown.
    pub fn menu_rect(&mut self, id: u32, node: &str) -> std::result::Result<Option<Rect>, UiError> {
        let shown = self.shown.contains(&id);
        let menu = self.menu(id)?;
        let index = menu.node(node)?;
        Ok(menu.drawn.get(index).copied().flatten().filter(|_| shown))
    }

    /// The id of the button with the focus, if the menu has it.
    pub fn menu_focus(&self, id: u32) -> Option<&str> {
        let menu = self.menus.get(id)?;
        let index = menu.focus.filter(|_| self.shown.contains(&id))?;
        Some(&menu.document.nodes[index].id)
    }

    pub fn focus_menu(&mut self, id: u32, node: &str) -> std::result::Result<(), UiError> {
        let menu = self.menu(id)?;
        menu.focus = Some(menu.node(node)?);
        Ok(())
    }

    /// Whether the pointer was over a button when menus last ran.
    pub fn over_button(&self) -> bool {
        self.over_button
    }

    /// `run_menus` with this frame's keyboard, mouse and gamepad, for a view of
    /// this size in logical pixels. Arrows or WASD, the d-pad or the left stick
    /// move the focus; Enter, Space or A press; B backs out. Escape is left to
    /// the game, which usually also pauses with it.
    pub fn update_menus(
        &mut self,
        width: f32,
        height: f32,
        keyboard: &Keyboard,
        pad: &Gamepad,
    ) -> Vec<MenuEvent> {
        let keys = &keyboard.keys;
        let buttons = pad.buttons();
        let pushed = |code: &str| keys.was_pressed(code);
        let stick = pad.stick(0);
        let flicks = [
            self.cursors[0].flick(stick.x),
            self.cursors[1].flick(stick.y),
        ];
        // Forward or back, whether the buttons are in a column or a row.
        let back = ["ArrowUp", "ArrowLeft", "KeyW", "KeyA"]
            .into_iter()
            .any(pushed)
            || [12, 14].iter().any(|b| buttons.was_pressed(b))
            || flicks.contains(&-1);
        let on = ["ArrowDown", "ArrowRight", "KeyS", "KeyD"]
            .into_iter()
            .any(pushed)
            || [13, 15].iter().any(|b| buttons.was_pressed(b))
            || flicks.contains(&1);
        self.run_menus(&MenuInput {
            width,
            height,
            pointer: (keyboard.position.x as f32, keyboard.position.y as f32),
            pointer_moved: keyboard.delta != glam::DVec2::ZERO,
            pressed: keyboard.mouse.was_pressed(&0),
            released: keyboard.mouse.was_released(&0),
            step: i32::from(on) - i32::from(back),
            activate: ["Enter", "NumpadEnter", "Space"].into_iter().any(pushed)
                || buttons.was_pressed(&0),
            cancel: buttons.was_pressed(&1),
        })
    }

    /// Lays out and draws every shown menu over what has been drawn so far, and
    /// gives this frame's input to the topmost one with a button.
    pub fn run_menus(&mut self, input: &MenuInput) -> Vec<MenuEvent> {
        let shown = self.shown.clone();
        let layouts: Vec<_> = shown
            .iter()
            .filter_map(|&id| {
                let menu = self.menus.get(id)?;
                Some((id, menu.layout(self, input.width, input.height)))
            })
            .collect();
        let active = layouts
            .iter()
            .rev()
            .find(|(id, layout)| {
                self.menus
                    .get(*id)
                    .is_some_and(|m| !m.buttons(layout).is_empty())
            })
            .map(|(id, _)| *id);
        let mut events = Vec::new();
        self.over_button = false;
        // Lent out while drawing, which needs the rest of the interface.
        let mut menus = std::mem::take(&mut self.menus);
        for (id, layout) in &layouts {
            let Some(menu) = menus.get_mut(*id) else {
                continue;
            };
            let focus = if active == Some(*id) {
                (events, self.over_button) = menu.answer(*id, layout, input);
                menu.focus
            } else {
                menu.fresh = false;
                None
            };
            menu.draw(self, layout, focus);
            let zoom = layout.zoom;
            menu.drawn = layout
                .places
                .iter()
                .map(|place| {
                    place.map(|r| Rect {
                        x: r.x * zoom,
                        y: r.y * zoom,
                        width: r.width * zoom,
                        height: r.height * zoom,
                    })
                })
                .collect();
        }
        self.menus = menus;
        events
    }
}

#[cfg(test)]
mod tests;
