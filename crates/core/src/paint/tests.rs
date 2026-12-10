use super::*;

fn white(width: u32, height: u32) -> Painting {
    let mut p = Painting::new(width, height).unwrap();
    p.set_color(false, "#fff").unwrap();
    p.fill_rect(0.0, 0.0, width as f32, height as f32);
    p
}

fn pixel(p: &Painting, x: u32, y: u32) -> [u8; 4] {
    let at = ((y * p.width() + x) * 4) as usize;
    p.pixels()[at..at + 4].try_into().unwrap()
}

const RED: [u8; 4] = [255, 0, 0, 255];
const WHITE: [u8; 4] = [255, 255, 255, 255];

fn square(p: &mut Painting, x: f32, y: f32, side: f32) {
    p.begin_path();
    p.move_to(x, y);
    p.line_to(x + side, y);
    p.line_to(x + side, y + side);
    p.line_to(x, y + side);
    p.close_path();
}

#[test]
fn colors_are_read_as_css_writes_them() {
    use crate::color::parse_css;
    assert_eq!(parse_css("#ff0000"), Some([1.0, 0.0, 0.0, 1.0]));
    assert_eq!(parse_css("#0f08"), Some([0.0, 1.0, 0.0, 136.0 / 255.0]));
    assert_eq!(
        parse_css("rgba(255, 0, 0, 0.5)"),
        Some([1.0, 0.0, 0.0, 0.5])
    );
    assert_eq!(parse_css("hsl(120 100% 50%)"), Some([0.0, 1.0, 0.0, 1.0]));
    assert_eq!(parse_css("transparent"), Some([0.0; 4]));
    for bad in ["red", "#12", "rgb(1,2)", "#gg0000"] {
        assert_eq!(parse_css(bad), None, "{bad}");
    }
}

#[test]
fn paths_are_placed_by_the_transform_and_filled() {
    let mut p = white(20, 20);
    p.translate(10.0, 10.0);
    p.scale(2.0, 2.0);
    p.set_color(false, "#f00").unwrap();
    square(&mut p, 0.0, 0.0, 3.0);
    p.fill();
    assert_eq!(pixel(&p, 12, 12), RED);
    assert_eq!(pixel(&p, 15, 15), RED);
    assert_eq!(pixel(&p, 17, 17), WHITE);
    assert_eq!(pixel(&p, 9, 9), WHITE);
}

#[test]
fn line_widths_are_scaled_and_lines_can_be_dashed() {
    let mut p = white(40, 20);
    p.set_transform([4.0, 0.0, 0.0, 4.0, 0.0, 0.0]);
    p.set_color(true, "#f00").unwrap();
    p.set_line(2.0, Cap::Butt, Join::Miter);
    p.set_dash(&[2.0]);
    p.begin_path();
    p.move_to(0.0, 2.5);
    p.line_to(10.0, 2.5);
    p.stroke();
    // Eight pixels wide, in dashes and gaps of eight.
    assert_eq!(pixel(&p, 3, 7), RED);
    assert_eq!(pixel(&p, 3, 13), RED);
    assert_eq!(pixel(&p, 3, 15), WHITE);
    assert_eq!(pixel(&p, 11, 10), WHITE);
    assert_eq!(pixel(&p, 19, 10), RED);
}

#[test]
fn clipping_holds_until_restored() {
    let mut p = white(20, 20);
    p.save();
    square(&mut p, 0.0, 0.0, 5.0);
    p.clip();
    p.set_color(false, "#f00").unwrap();
    p.fill_rect(0.0, 0.0, 20.0, 20.0);
    assert_eq!(pixel(&p, 2, 2), RED);
    assert_eq!(pixel(&p, 8, 8), WHITE);
    p.restore();
    p.set_color(false, "#f00").unwrap();
    p.fill_rect(10.0, 10.0, 5.0, 5.0);
    assert_eq!(pixel(&p, 12, 12), RED);
}

#[test]
fn gradients_run_from_end_to_end_and_ring_to_ring() {
    let stops = [0.0, 1.0];
    let colors = ["#000".to_string(), "#fff".to_string()];
    let mut p = white(100, 100);
    p.set_gradient(false, &[0.0, 0.0, 100.0, 0.0], &stops, &colors)
        .unwrap();
    p.fill_rect(0.0, 0.0, 100.0, 100.0);
    assert!(pixel(&p, 1, 50)[0] < 10);
    assert!((118..138).contains(&pixel(&p, 50, 50)[0]));
    assert!(pixel(&p, 98, 50)[0] > 245);

    p.set_gradient(
        false,
        &[50.0, 50.0, 20.0, 50.0, 50.0, 40.0],
        &stops,
        &colors,
    )
    .unwrap();
    p.fill_rect(0.0, 0.0, 100.0, 100.0);
    assert_eq!(pixel(&p, 60, 50)[0], 0, "inside the inner circle");
    assert!((118..138).contains(&pixel(&p, 80, 50)[0]));
    assert_eq!(pixel(&p, 95, 50)[0], 255, "past the outer");
    assert!(p
        .set_gradient(false, &[0.0, 0.0, 1.0, 5.0, 5.0, 2.0], &stops, &colors)
        .is_err());
}

#[test]
fn a_shadow_is_soft_and_spreads_beyond_its_shape() {
    let mut p = white(60, 60);
    p.set_shadow("rgba(0,0,0,1)", 10.0, [0.0, 0.0]).unwrap();
    p.set_color(false, "#f00").unwrap();
    square(&mut p, 20.0, 20.0, 20.0);
    p.fill();
    assert_eq!(pixel(&p, 30, 30), RED);
    let near = pixel(&p, 17, 30)[0];
    let far = pixel(&p, 12, 30)[0];
    assert!(
        near < 220 && near < far,
        "darker near the shape: {near} {far}"
    );
    assert_eq!(pixel(&p, 2, 2), WHITE);
}

#[test]
fn arcs_make_circles() {
    let mut p = white(40, 40);
    p.set_color(false, "#f00").unwrap();
    p.begin_path();
    p.arc(20.0, 20.0, 10.0, 0.0, std::f32::consts::TAU, false);
    p.fill();
    assert_eq!(pixel(&p, 20, 11), RED);
    assert_eq!(pixel(&p, 29, 20), RED);
    assert_eq!(pixel(&p, 28, 28), WHITE, "round, not square");
}

#[test]
fn pictures_are_drawn_and_pixels_put() {
    let mut small = Painting::new(2, 1).unwrap();
    small.put_pixels(&[255, 0, 0, 255], 1, 1, 0, 0).unwrap();
    assert_eq!(pixel(&small, 1, 0), [0; 4]);
    let mut p = white(20, 20);
    p.draw_painting(&small, [0.0, 0.0, 1.0, 1.0], [5.0, 5.0, 10.0, 10.0]);
    assert_eq!(pixel(&p, 10, 10), RED);
    assert_eq!(pixel(&p, 2, 2), WHITE);
    p.clear_rect(0.0, 0.0, 4.0, 4.0);
    assert_eq!(pixel(&p, 2, 2), [0; 4]);
    assert!(small.put_pixels(&[0; 3], 1, 1, 0, 0).is_err());
    assert!(Painting::new(0, 4).is_err());
    assert!(Painting::new(9000, 4).is_err());
}

#[test]
fn text_is_painted_where_it_is_aligned() {
    let mut ui = crate::ui::Ui::default();
    let bytes = include_bytes!("../../../../sdk/fonts/Poppins-Bold.ttf");
    let id = ui.add_font(bytes).unwrap();
    let font = ui.font(id).unwrap();
    let mut p = white(200, 60);
    assert!(p.fill_text("x", 0.0, 0.0).is_err(), "no font yet");
    p.set_font(font, 40.0);
    let width = p.measure_text("III").unwrap();
    assert!(width > 20.0 && width < 100.0, "{width}");
    p.set_color(false, "#f00").unwrap();
    p.set_text_placing(Align::Center, Baseline::Middle);
    p.fill_text("III", 100.0, 30.0).unwrap();
    let painted: Vec<(u32, u32)> = (0..60)
        .flat_map(|y| (0..200).map(move |x| (x, y)))
        .filter(|&(x, y)| pixel(&p, x, y)[1] < 128)
        .collect();
    let left = painted.iter().map(|p| p.0).min().unwrap() as f32;
    let right = painted.iter().map(|p| p.0).max().unwrap() as f32;
    let top = painted.iter().map(|p| p.1).min().unwrap();
    let bottom = painted.iter().map(|p| p.1).max().unwrap();
    assert!(((left + right) / 2.0 - 100.0).abs() < 3.0, "{left} {right}");
    assert!(top > 8 && bottom < 52, "{top} {bottom}");
}
