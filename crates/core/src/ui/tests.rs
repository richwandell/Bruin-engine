use super::*;

const REGULAR: &[u8] = include_bytes!("../../../../sdk/fonts/Poppins-Regular.ttf");

const WHITE: Color = [1.0; 4];

fn style(font: u32) -> TextStyle {
    TextStyle {
        font,
        size: 20.0,
        color: WHITE,
        align: Align::Left,
        max_width: None,
        line_height: 1.25,
        shadow: None,
    }
}

fn rect(x: f32, y: f32, width: f32, height: f32) -> Rect {
    Rect {
        x,
        y,
        width,
        height,
    }
}

fn items(ui: &Ui) -> Vec<&[f32]> {
    ui.items().chunks(FLOATS_PER_ITEM).collect()
}

#[test]
fn a_box_is_its_shadow_its_fill_and_its_border() {
    let mut ui = Ui::default();
    let boxed = BoxStyle {
        color: WHITE,
        radius: 500.0,
        border: Some((2.0, WHITE)),
        shadow: Some(Shadow {
            color: [0.0, 0.0, 0.0, 0.5],
            blur: 8.0,
            x: 0.0,
            y: 4.0,
        }),
        ..BoxStyle::default()
    };
    ui.rect(rect(10.0, 20.0, 100.0, 40.0), &boxed).unwrap();
    let made = items(&ui);
    assert_eq!(made.len(), 3);
    assert_eq!(made[0][19], SHADOW);
    assert_eq!(made[0][..4], [2.0, 16.0, 116.0, 56.0]);
    assert_eq!([made[1][19], made[2][19]], [FILL, RING]);
    // Corners can be no rounder than half the shorter side.
    assert_eq!(made[1][16], 20.0);
    assert_eq!(
        ui.batches(),
        [Batch {
            texture: None,
            first: 0,
            count: 3
        }]
    );
    // Nothing is made of what cannot be seen.
    ui.clear();
    ui.rect(rect(0.0, 0.0, 5.0, 5.0), &BoxStyle::default())
        .unwrap();
    assert!(ui.items().is_empty());
}

#[test]
fn quads_share_a_batch_until_the_image_changes() {
    let mut ui = Ui::default();
    let white = BoxStyle {
        color: WHITE,
        ..BoxStyle::default()
    };
    let at = rect(0.0, 0.0, 10.0, 10.0);
    ui.rect(at, &white).unwrap();
    ui.image(7, at, [0.0, 0.0, 1.0, 1.0], WHITE, 0.0, 0.0)
        .unwrap();
    ui.rect(at, &white).unwrap();
    ui.image(7, at, [0.0, 0.0, 1.0, 1.0], WHITE, 0.0, 0.0)
        .unwrap();
    ui.image(8, at, [0.0, 0.0, 1.0, 1.0], WHITE, 0.0, 0.0)
        .unwrap();
    assert_eq!(
        ui.batches(),
        [
            Batch {
                texture: Some(7),
                first: 0,
                count: 4
            },
            Batch {
                texture: Some(8),
                first: 4,
                count: 1
            },
        ]
    );
}

#[test]
fn text_is_measured_wrapped_and_aligned() {
    let mut ui = Ui::default();
    let font = ui.add_font(REGULAR).unwrap();
    let plain = style(font);
    let (width, height) = ui.measure("Bruin Falls", &plain).unwrap();
    assert!(width > 80.0 && width < 140.0, "{width}");
    assert_eq!(height, 25.0);
    assert_eq!(ui.measure("Bruin Falls   ", &plain).unwrap().0, width);
    assert_eq!(ui.measure("a\n\nb", &plain).unwrap().1, 75.0);

    let narrow = TextStyle {
        max_width: Some(width - 1.0),
        ..plain
    };
    let wrapped = ui.measure("Bruin Falls", &narrow).unwrap();
    assert!(wrapped.0 < width && wrapped.1 == 50.0, "{wrapped:?}");
    // A word wider than the room stays whole.
    let tiny = TextStyle {
        max_width: Some(5.0),
        ..plain
    };
    assert_eq!(ui.measure("Falls", &tiny).unwrap().1, 25.0);

    let before = ui.atlas_version();
    assert_eq!(ui.text("Hi", 100.0, 40.0, &plain).unwrap().1, 25.0);
    assert!(ui.atlas_version() != before);
    let left = items(&ui)[0].to_vec();
    assert_eq!(items(&ui).len(), 2);
    assert!(
        left[0] >= 100.0 && left[1] >= 40.0 && left[1] < 55.0,
        "{left:?}"
    );
    assert_eq!(left[19], GLYPH);
    // The same glyphs are not made twice.
    let after = ui.atlas_version();
    ui.clear();
    let right = TextStyle {
        align: Align::Right,
        ..plain
    };
    ui.text("Hi", 100.0, 40.0, &right).unwrap();
    assert_eq!(ui.atlas_version(), after);
    assert!(items(&ui)[0][0] < 100.0 - 10.0);
}

#[test]
fn a_denser_screen_gets_sharper_glyphs_in_the_same_places() {
    let mut ui = Ui::default();
    let font = ui.add_font(REGULAR).unwrap();
    let plain = style(font);
    ui.text("W", 0.0, 0.0, &plain).unwrap();
    let one = items(&ui)[0].to_vec();
    ui.clear();
    ui.set_scale(2.0);
    ui.text("W", 0.0, 0.0, &plain).unwrap();
    let two = items(&ui)[0].to_vec();
    assert!((one[2] - two[2]).abs() < 1.5, "{one:?} {two:?}");
    let texels = |item: &[f32]| (item[6] - item[4]) * ATLAS_SIZE as f32;
    assert!(texels(&two) > texels(&one) * 1.7);
}

#[test]
fn shadows_go_under_all_of_the_text() {
    let mut ui = Ui::default();
    let font = ui.add_font(REGULAR).unwrap();
    let black = [0.0, 0.0, 0.0, 1.0];
    let shaded = TextStyle {
        shadow: Some(Shadow {
            color: black,
            y: 3.0,
            ..Shadow::default()
        }),
        ..style(font)
    };
    ui.text("ab", 0.0, 0.0, &shaded).unwrap();
    let made = items(&ui);
    assert_eq!(made.len(), 4);
    assert_eq!([made[0][8], made[1][8], made[2][8]], [0.0, 0.0, 1.0]);
    assert_eq!(made[0][1], made[2][1] + 3.0);
}

#[test]
fn a_full_atlas_is_emptied_for_the_next_frame() {
    let mut ui = Ui::default();
    let font = ui.add_font(REGULAR).unwrap();
    for size in 0..40 {
        let big = TextStyle {
            size: 200.0 + size as f32,
            ..style(font)
        };
        ui.text("ABCDEFGH", 0.0, 0.0, &big).unwrap();
    }
    assert!(ui.full);
    ui.clear();
    assert!(!ui.full && ui.glyphs.is_empty());
    ui.text("A", 0.0, 0.0, &style(font)).unwrap();
    assert_eq!(ui.items().len(), FLOATS_PER_ITEM);
}

#[test]
fn bad_input_is_refused() {
    let mut ui = Ui::default();
    assert!(ui.add_font(b"not a font").is_err());
    let font = ui.add_font(REGULAR).unwrap();
    let nan = rect(f32::NAN, 0.0, 1.0, 1.0);
    assert!(ui.rect(nan, &BoxStyle::default()).is_err());
    assert!(ui.text("a", f32::INFINITY, 0.0, &style(font)).is_err());
    assert!(ui
        .text(&"x".repeat(MAX_TEXT + 1), 0.0, 0.0, &style(font))
        .is_err());
    ui.remove_font(font).unwrap();
    assert!(ui.text("a", 0.0, 0.0, &style(font)).is_err());
    assert!(ui.remove_font(font).is_err());
    ui.set_scale(f32::NAN);
    assert_eq!(ui.scale(), 1.0);
}
