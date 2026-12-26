use super::*;

#[test]
fn line_spacing_moves_the_lines_and_their_letter_boxes() {
    let mut painter = Text::default();
    let mut style = TextStyle { text: "H\nH".into(), size: 100.0, ..Default::default() };
    for (w, h) in [(1920, 1080), (960, 540)] {
        for (spacing, gap) in [(1.2, 120), (1.0, 100), (1.8, 180)] {
            style.line_spacing = spacing;
            let frame = painter.draw(&style, w, h);
            let letters = painter.letters(&style, w, h);
            assert_eq!(letters.boxes.len(), 2);
            let distance = (letters.boxes[1][1] - letters.boxes[0][1]) * frame.h as f32;
            assert!((distance - (gap * h / 1080) as f32).abs() <= 1.0, "{spacing} at {h}: {distance}");
            assert_eq!((frame.w, frame.h), (letters.frame.w, letters.frame.h));
            assert!(letters.frame.data.starts_with(&frame.data));
        }
    }
}

#[test]
fn line_spacing_leaves_a_single_line_and_its_background_alone() {
    let mut painter = Text::default();
    let mut style = TextStyle { text: "Title".into(), back: Some([10, 20, 30, 200]), ..Default::default() };
    let before = painter.draw(&style, 960, 540);
    style.line_spacing = 2.0;
    let after = painter.draw(&style, 960, 540);
    assert_eq!((before.w, before.h), (after.w, after.h));
    assert!(before.data == after.data);
}
