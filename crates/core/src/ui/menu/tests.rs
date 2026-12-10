use super::*;
use crate::input::{Gamepad, Keyboard};

const REGULAR: &[u8] = include_bytes!("../../../../../sdk/fonts/Poppins-Regular.ttf");

/// A title over three buttons, the last of which starts hidden.
const PAUSE: &str = r##"{
  "format": "bruin-ui", "version": 1,
  "styles": {
    "choice": {
      "width": 200, "height": 40, "background": "#223344", "radius": 20,
      "focus": { "outline": { "color": "#ffcc00" } }
    }
  },
  "root": {
    "align": "center", "justify": "center", "gap": 10, "background": "#00000080",
    "children": [
      { "type": "text", "id": "title", "text": "Paused", "size": 40, "uppercase": true },
      { "type": "button", "id": "resume", "action": "resume", "style": "choice", "text": "Resume" },
      { "type": "button", "id": "quit", "action": "quit", "style": "choice", "text": "Quit" },
      { "type": "button", "id": "secret", "action": "secret", "style": "choice", "visible": false },
      { "type": "bar", "id": "health", "width": 100, "value": 0.5, "fill": "#ff0000" }
    ]
  }
}"##;

fn parse(json: &str) -> Document {
    Document::parse(json.as_bytes()).unwrap()
}

fn setup(json: &str) -> (Ui, u32) {
    let mut ui = Ui::default();
    let font = ui.add_font(REGULAR).unwrap();
    let id = ui
        .add_menu(Rc::new(parse(json)), Vec::new(), [font; 3])
        .unwrap();
    (ui, id)
}

fn view() -> MenuInput {
    MenuInput {
        width: 800.0,
        height: 600.0,
        ..MenuInput::default()
    }
}

/// Where a node is in the view, in logical pixels.
fn place(ui: &Ui, id: u32, node: &str) -> Option<Rect> {
    let menu = ui.menus.get(id).unwrap();
    let layout = menu.layout(ui, 800.0, 600.0);
    layout.places[menu.document.ids[node]]
}

fn middle(rect: Rect) -> (f32, f32) {
    (rect.x + rect.width / 2.0, rect.y + rect.height / 2.0)
}

fn frame(ui: &mut Ui, input: MenuInput) -> Vec<String> {
    ui.clear();
    ui.run_menus(&input)
        .into_iter()
        .map(|e| if e.cancel { "cancel".into() } else { e.action })
        .collect()
}

fn text(text: &str) -> NodeChange {
    NodeChange {
        text: Some(text.into()),
        ..NodeChange::default()
    }
}

fn value(value: f32) -> NodeChange {
    NodeChange {
        value: Some(value),
        ..NodeChange::default()
    }
}

#[test]
fn nodes_are_stacked_and_centered() {
    let (mut ui, id) = setup(PAUSE);
    ui.show_menu(id).unwrap();
    let title = place(&ui, id, "title").unwrap();
    let resume = place(&ui, id, "resume").unwrap();
    let quit = place(&ui, id, "quit").unwrap();
    assert_eq!(
        (resume.x, resume.width, resume.height),
        (300.0, 200.0, 40.0)
    );
    assert!(title.height >= 40.0 && title.width > 0.0);
    assert_eq!(quit.y, resume.y + 50.0);
    assert!(place(&ui, id, "secret").is_none());
    // The five that show are in the middle of the view.
    let health = place(&ui, id, "health").unwrap();
    let height = health.y + health.height - title.y;
    assert!((title.y + height / 2.0 - 300.0).abs() <= 1.0);
    assert!(frame(&mut ui, view()).is_empty());
    assert!(!ui.items().is_empty());
}

#[test]
fn keys_move_the_focus_and_press_buttons() {
    let (mut ui, id) = setup(PAUSE);
    ui.show_menu(id).unwrap();
    let press = MenuInput {
        activate: true,
        ..view()
    };
    // The key that opened the menu does not also press its first button.
    assert!(frame(&mut ui, press).is_empty());
    assert_eq!(frame(&mut ui, press), ["resume"]);
    frame(&mut ui, MenuInput { step: 1, ..view() });
    assert_eq!(frame(&mut ui, press), ["quit"]);
    // The hidden button is passed over, round to the first.
    frame(&mut ui, MenuInput { step: 1, ..view() });
    assert_eq!(frame(&mut ui, press), ["resume"]);
    let seen = NodeChange {
        visible: Some(true),
        ..NodeChange::default()
    };
    ui.set_menu_node(id, "secret", seen).unwrap();
    frame(&mut ui, MenuInput { step: -1, ..view() });
    assert_eq!(frame(&mut ui, press), ["secret"]);
    ui.focus_menu(id, "quit").unwrap();
    assert_eq!(frame(&mut ui, press), ["quit"]);
    let back = MenuInput {
        cancel: true,
        ..view()
    };
    assert_eq!(frame(&mut ui, back), ["cancel"]);
}

#[test]
fn a_click_is_a_press_and_a_release_on_one_button() {
    let (mut ui, id) = setup(PAUSE);
    ui.show_menu(id).unwrap();
    frame(&mut ui, view());
    let resume = middle(place(&ui, id, "resume").unwrap());
    let quit = middle(place(&ui, id, "quit").unwrap());
    let at = |pointer, pressed, released| MenuInput {
        pointer,
        pointer_moved: true,
        pressed,
        released,
        ..view()
    };
    assert!(frame(&mut ui, at(quit, true, false)).is_empty());
    assert_eq!(frame(&mut ui, at(quit, false, true)), ["quit"]);
    // Pressed on one and let go on another is nothing.
    assert!(frame(&mut ui, at(quit, true, false)).is_empty());
    assert!(frame(&mut ui, at(resume, false, true)).is_empty());
    // Both in one frame, as a quick tap can be.
    assert_eq!(frame(&mut ui, at(resume, true, true)), ["resume"]);
    // A pointer at rest does not take the focus back from the keys.
    let resting = MenuInput {
        pointer: resume,
        step: 1,
        ..view()
    };
    frame(&mut ui, resting);
    let press = MenuInput {
        pointer: resume,
        activate: true,
        ..view()
    };
    assert_eq!(frame(&mut ui, press), ["quit"]);
}

#[test]
fn only_the_topmost_menu_answers() {
    let (mut ui, below) = setup(PAUSE);
    let font = ui.fonts.handles()[0];
    let above = ui
        .add_menu(Rc::new(parse(PAUSE)), Vec::new(), [font; 3])
        .unwrap();
    let label = r##"{"format":"bruin-ui","version":1,"root":{"type":"text","text":"HUD"}}"##;
    let hud = ui
        .add_menu(Rc::new(parse(label)), Vec::new(), [font; 3])
        .unwrap();
    for id in [below, above, hud] {
        ui.show_menu(id).unwrap();
    }
    let press = MenuInput {
        activate: true,
        ..view()
    };
    frame(&mut ui, press);
    ui.clear();
    let events = ui.run_menus(&press);
    // The one with no buttons is passed over.
    assert_eq!(events.len(), 1);
    assert_eq!(events[0].menu, above);
    ui.hide_menu(above).unwrap();
    assert_eq!(ui.run_menus(&press)[0].menu, below);
    ui.remove_menu(below).unwrap();
    assert!(!ui.menu_shown(below));
    assert!(ui.show_menu(below).is_err());
    assert!(ui.run_menus(&press).is_empty());
}

#[test]
fn changed_text_and_values_are_drawn() {
    let (mut ui, id) = setup(PAUSE);
    ui.show_menu(id).unwrap();
    let narrow = place(&ui, id, "title").unwrap().width;
    ui.set_menu_node(id, "title", text("A far longer title"))
        .unwrap();
    assert!(place(&ui, id, "title").unwrap().width > narrow);
    frame(&mut ui, view());
    let half = ui.items().to_vec();
    ui.set_menu_node(id, "health", value(7.0)).unwrap();
    frame(&mut ui, view());
    assert_ne!(ui.items(), half);
    assert!(ui
        .set_menu_node(id, "nobody", NodeChange::default())
        .is_err());
    assert!(ui.set_menu_node(id, "health", value(f32::NAN)).is_err());
}

#[test]
fn a_small_view_shrinks_a_menu_that_says_what_it_fits() {
    let json = r##"{"format":"bruin-ui","version":1,"fit":[1000,500],
        "root":{"align":"start","children":[
            {"type":"button","id":"a","action":"go","width":200,"height":100}]}}"##;
    let (mut ui, id) = setup(json);
    ui.show_menu(id).unwrap();
    let half = MenuInput {
        width: 500.0,
        height: 500.0,
        ..MenuInput::default()
    };
    frame(&mut ui, half);
    let click = MenuInput {
        pointer: (99.0, 49.0),
        pressed: true,
        released: true,
        ..half
    };
    assert_eq!(frame(&mut ui, click), ["go"]);
    let outside = MenuInput {
        pointer: (101.0, 49.0),
        ..click
    };
    assert!(frame(&mut ui, outside).is_empty());
}

#[test]
fn text_wraps_to_the_room_it_has_and_styles_pass_down() {
    let json = r##"{"format":"bruin-ui","version":1,
        "root":{"align":"start","size":20,"children":[
            {"id":"narrow","width":100,"children":[
                {"type":"text","id":"words","text":"several words that cannot share one line"}]},
            {"type":"text","id":"short","text":"hi"}]}}"##;
    let (mut ui, id) = setup(json);
    ui.show_menu(id).unwrap();
    let words = place(&ui, id, "words").unwrap();
    let short = place(&ui, id, "short").unwrap();
    assert_eq!(short.height, 25.0);
    assert!(words.height >= 75.0, "{words:?}");
    assert!(words.width <= 100.0);
}

#[test]
fn images_are_named_in_order_and_must_be_loaded() {
    let json = r##"{"format":"bruin-ui","version":1,
        "images":{"logo":"logo.png","back":"art/back.png"},
        "root":{"children":[{"type":"image","image":"logo","width":10,"height":10}]}}"##;
    let document = Rc::new(parse(json));
    // By name.
    assert_eq!(document.images(), ["art/back.png", "logo.png"]);
    let mut ui = Ui::default();
    let font = ui.add_font(REGULAR).unwrap();
    assert!(ui.add_menu(document.clone(), vec![1], [font; 3]).is_err());
    assert!(ui
        .add_menu(document.clone(), vec![1, 2], [font + 99; 3])
        .is_err());
    let id = ui.add_menu(document, vec![1, 2], [font; 3]).unwrap();
    ui.show_menu(id).unwrap();
    frame(&mut ui, view());
    assert_eq!(ui.batches().last().unwrap().texture, Some(2));
}

#[test]
fn what_is_wrong_in_a_file_is_named() {
    let with = |root: &str| format!(r##"{{"format":"bruin-ui","version":1,"root":{root}}}"##);
    let cases = [
        ("{".to_string(), "not JSON"),
        ("{}".to_string(), "format"),
        (
            r#"{"format":"bruin-ui","version":2}"#.to_string(),
            "version",
        ),
        (r#"{"format":"bruin-ui","version":1}"#.to_string(), "root"),
        (
            r#"{"format":"bruin-ui","version":1,"extra":1}"#.to_string(),
            "extra",
        ),
        (
            r#"{"format":"bruin-ui","version":1,"images":{"a":"https://x/y.png"},"root":{}}"#
                .to_string(),
            "images.a",
        ),
        (with(r#"{"type":"slider"}"#), "root.type"),
        (
            with(r#"{"children":[{"colour":"red"}]}"#),
            "root.children[0].colour",
        ),
        (with(r#"{"color":"red"}"#), "root.color"),
        (with(r##"{"color":"#12345é"}"##), "root.color"),
        (with(r#"{"width":"wide"}"#), "root.width"),
        (with(r#"{"style":"missing"}"#), "root.style"),
        (with(r#"{"text":"on a box"}"#), "root.text"),
        (with(r#"{"type":"image","width":1,"height":1}"#), "image"),
        (
            with(r#"{"children":[{"id":"a"},{"id":"a"}]}"#),
            "used twice",
        ),
        (with(r#"{"padding":[1,2,3]}"#), "root.padding"),
        (with(r#"{"gradient":{"angle":3}}"#), "root.gradient"),
        (with(r#"{"gap":1e39}"#), "root.gap"),
    ];
    for (file, expected) in cases {
        let error = Document::parse(file.as_bytes()).unwrap_err().to_string();
        assert!(error.contains(expected), "{file} gave {error}");
    }
    let deep = format!("{}{{}}{}", r#"{"children":["#.repeat(40), "]}".repeat(40));
    assert!(Document::parse(with(&deep).as_bytes()).is_err());
    let many = format!(r#"{{"children":[{}]}}"#, vec!["{}"; 3000].join(","));
    assert!(Document::parse(with(&many).as_bytes()).is_err());
}

#[test]
fn damaged_files_are_refused_or_work_but_never_panic() {
    let mut ui = Ui::default();
    let font = ui.add_font(REGULAR).unwrap();
    let mut files = Vec::new();
    for end in (0..PAUSE.len()).step_by(37) {
        files.push(PAUSE.as_bytes()[..end].to_vec());
    }
    for (from, to) in [
        ("200", "-1e30"),
        ("200", "1e30"),
        ("200", "\"900000000%\""),
        ("40", "400"),
        ("0.5", "-9"),
        ("\"center\"", "null"),
        ("20", "[]"),
    ] {
        files.push(PAUSE.replace(from, to).into_bytes());
    }
    for file in files {
        if let Ok(document) = Document::parse(&file) {
            let id = ui
                .add_menu(Rc::new(document), Vec::new(), [font; 3])
                .unwrap();
            ui.show_menu(id).unwrap();
            ui.run_menus(&view());
            ui.run_menus(&MenuInput::default());
            ui.remove_menu(id).unwrap();
            ui.clear();
        }
    }
}

#[test]
fn keys_and_a_pad_drive_menus() {
    let (mut ui, id) = setup(PAUSE);
    ui.show_menu(id).unwrap();
    let mut keyboard = Keyboard::default();
    let mut pad = Gamepad::default();
    let run = |ui: &mut Ui, keyboard: &Keyboard, pad: &Gamepad| -> Vec<String> {
        ui.clear();
        let events = ui.update_menus(800.0, 600.0, keyboard, pad);
        events
            .into_iter()
            .map(|e| if e.cancel { "cancel".into() } else { e.action })
            .collect()
    };
    run(&mut ui, &keyboard, &pad);
    keyboard.keys.set("KeyS".into(), true);
    run(&mut ui, &keyboard, &pad);
    keyboard.end_frame();
    keyboard.keys.set("Enter".into(), true);
    assert_eq!(run(&mut ui, &keyboard, &pad), ["quit"]);
    keyboard.end_frame();
    // A push of the stick moves once, however long it is held.
    pad.read(Some(0), &[], &[0.0, -1.0]);
    run(&mut ui, &keyboard, &pad);
    run(&mut ui, &keyboard, &pad);
    let mut down = [(0.0, false); 2];
    down[0] = (1.0, true);
    pad.end_frame();
    pad.read(Some(0), &down, &[]);
    assert_eq!(run(&mut ui, &keyboard, &pad), ["resume"]);
    pad.end_frame();
    down[1] = (1.0, true);
    pad.read(Some(0), &down, &[]);
    assert_eq!(run(&mut ui, &keyboard, &pad), ["cancel"]);
    // The pointer says when it is over a button.
    assert!(!ui.over_button());
    let quit = middle(place(&ui, id, "quit").unwrap());
    keyboard.position = glam::DVec2::new(quit.0.into(), quit.1.into());
    run(&mut ui, &keyboard, &pad);
    assert!(ui.over_button());
}

#[test]
fn a_style_laid_over_a_node_changes_its_layout_and_what_is_inside() {
    let json = r##"{"format":"bruin-ui","version":1,
        "styles":{"big":{"size":40,"padding":10}},
        "root":{"align":"start","children":[
            {"id":"box","children":[{"type":"text","id":"words","text":"hi"}]}]}}"##;
    let (mut ui, id) = setup(json);
    assert_eq!(ui.menu_rect(id, "words").unwrap(), None);
    ui.show_menu(id).unwrap();
    frame(&mut ui, view());
    let small = ui.menu_rect(id, "words").unwrap().unwrap();
    assert_eq!((small.x, small.height), (0.0, 20.0));
    let style = |name: &str| NodeChange {
        style: Some(name.into()),
        ..NodeChange::default()
    };
    ui.set_menu_node(id, "box", style("big")).unwrap();
    frame(&mut ui, view());
    let big = ui.menu_rect(id, "words").unwrap().unwrap();
    // The padding is the box's alone; the size passes down.
    assert_eq!((big.x, big.height), (10.0, 50.0));
    ui.set_menu_node(id, "box", style("")).unwrap();
    frame(&mut ui, view());
    assert_eq!(ui.menu_rect(id, "words").unwrap(), Some(small));
    assert!(ui.set_menu_node(id, "box", style("huge")).is_err());
    assert!(ui.menu_rect(id, "nobody").is_err());
    ui.hide_menu(id).unwrap();
    assert_eq!(ui.menu_rect(id, "words").unwrap(), None);
}

#[test]
fn the_button_with_the_focus_is_told() {
    let (mut ui, id) = setup(PAUSE);
    assert_eq!(ui.menu_focus(id), None);
    ui.show_menu(id).unwrap();
    frame(&mut ui, view());
    assert_eq!(ui.menu_focus(id), Some("resume"));
    frame(&mut ui, MenuInput { step: 1, ..view() });
    assert_eq!(ui.menu_focus(id), Some("quit"));
}
