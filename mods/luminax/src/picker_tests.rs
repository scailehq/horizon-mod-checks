use super::*;

/// Every character six wide, as most of the game's are.
fn six(text: &str) -> i32 {
    text.chars().count() as i32 * 6
}

/// A picker on a screen of 427 by 240, with the wand's `rgb`. The row then starts at 40, 33.
fn picker(rgb: u32) -> Picker {
    let picker = Picker::new(rgb, [427.0, 240.0]);
    assert_eq!(picker.on_screen([0, 0, 1, 1]), [40, 33, 1, 1]);
    picker
}

fn click(picker: &mut Picker, at: [f32; 2], now: u64) {
    picker.press(0, at, false, now, &six);
    picker.release(0, at, &six);
}

/// Inside the box, right of the text.
const IN_BOX: [f32; 2] = [40.0 + 230.0 + 60.0, 33.0 + 180.0];
/// Between the parts.
const BESIDE: [f32; 2] = [40.0 + 190.0, 33.0 + 10.0];

#[test]
fn it_starts_with_the_wands_colour() {
    let mut picker = picker(0x12_3456);
    assert_eq!(picker.typed.text(), "#123456");
    assert!(picker.take_picked().is_empty());
}

#[test]
fn the_square_gives_strength_and_brightness_and_picks_when_let_go() {
    let mut picker = picker(0xFF_0000);
    picker.press(0, [40.0, 33.0], false, 0, &six);
    assert_eq!(picker.rgb, 0xFF_FFFF);
    assert!(picker.take_picked().is_empty());
    // Dragging goes on outside it, up to its edge.
    picker.drag(0, [400.0, 33.0], &six);
    assert_eq!(picker.rgb, 0xFF_0000);
    picker.release(0, [40.0 + 183.0, 33.0 + 91.5], &six);
    assert_eq!(picker.take_picked(), [0x7F_0000]);
    assert_eq!(picker.typed.text(), "#7F0000");
}

#[test]
fn the_rainbow_gives_the_hue_and_a_grey_keeps_it() {
    let mut picker = picker(0xFF_0000);
    click(&mut picker, [40.0 + 200.0, 33.0 + 1.0 + 181.0 / 3.0], 0);
    let hue = picker.hue;
    assert!((hue - 1.0 / 3.0).abs() < 1e-4);
    click(&mut picker, [40.0, 33.0 + 50.0], 500);
    assert_eq!(picker.saturation, 0.0);
    assert_eq!(picker.hue, hue);
    // The bottom is red again, and stays at the bottom.
    click(&mut picker, [40.0 + 183.0, 33.0], 1000);
    click(&mut picker, [40.0 + 200.0, 33.0 + 183.9], 1500);
    assert_eq!((picker.hue, picker.rgb), (1.0, 0xFF_0000));
    picker.set_rgb(0x80_0000);
    assert_eq!(picker.hue, 1.0);
}

#[test]
fn a_bar_changes_only_its_own_part() {
    let mut picker = picker(0x10_2030);
    for (which, wanted) in [0xFF_2030, 0xFF_FF30, 0xFF_FFFF].into_iter().enumerate() {
        click(&mut picker, [40.0 + 230.0 + 115.0, 33.0 + 100.0 + 24.0 * which as f32], which as u64 * 500);
        assert_eq!(picker.take_picked(), [wanted]);
    }
}

#[test]
fn only_the_left_button_counts() {
    let mut picker = picker(0x10_2030);
    picker.press(1, [50.0, 50.0], false, 0, &six);
    picker.release(1, [50.0, 50.0], &six);
    assert!(picker.take_picked().is_empty());
    assert_eq!(picker.rgb, 0x10_2030);
    // Letting any other button go ends a drag without picking.
    picker.press(0, [50.0, 50.0], false, 0, &six);
    picker.release(1, [60.0, 60.0], &six);
    picker.release(0, [60.0, 60.0], &six);
    assert!(picker.take_picked().is_empty());
}

#[test]
fn typing_a_colour_and_pressing_enter() {
    let mut picker = picker(0x10_2030);
    picker.character('F');
    assert_eq!(picker.typed.text(), "#102030");
    click(&mut picker, IN_BOX, 0);
    assert_eq!(picker.typed.cursor, 7);
    click(&mut picker, IN_BOX, 249);
    assert_eq!(picker.typed.selection(), 0..7);
    for c in "xa#bC".chars() {
        picker.character(c);
    }
    assert_eq!(picker.typed.text(), "#ABC");
    assert!(!picker.key("key.keyboard.enter", false));
    // Too short: zeros behind it.
    assert_eq!(picker.take_picked(), [0xAB_C000]);
    assert_eq!(picker.typed.text(), "#ABC000");
}

#[test]
fn leaving_the_box_takes_what_is_typed_a_tick_later() {
    let mut picker = picker(0x10_2030);
    click(&mut picker, IN_BOX, 0);
    picker.tick();
    picker.key("key.keyboard.backspace", false);
    // Escape leaves the box, the next one closes the picker.
    assert!(!picker.key("key.keyboard.escape", false));
    assert!(picker.take_picked().is_empty());
    picker.tick();
    assert_eq!(picker.take_picked(), [0x10_2030]);
    assert!(picker.key("key.keyboard.escape", false));
}

#[test]
fn a_click_on_the_square_while_typing_is_undone_by_the_typed_colour() {
    // As in the original: the box keeps its old text, and gives it at the next tick.
    let mut picker = picker(0x10_2030);
    click(&mut picker, IN_BOX, 0);
    picker.tick();
    picker.press(0, [40.0, 33.0], false, 1000, &six);
    assert_eq!(picker.rgb, 0xFF_FFFF);
    assert_eq!(picker.typed.text(), "#102030");
    picker.tick();
    assert_eq!(picker.take_picked(), [0x10_2030]);
    picker.release(0, [40.0, 33.0], &six);
    assert_eq!(picker.take_picked(), [0xFF_FFFF]);
}

#[test]
fn nothing_typed_gives_the_colour_back() {
    let mut picker = picker(0x10_2030);
    click(&mut picker, IN_BOX, 0);
    picker.tick();
    picker.edit(Edit::All, String::new);
    picker.key("key.keyboard.delete", false);
    assert_eq!(picker.typed.text(), "");
    // "0000000" is a colour too, so an empty box is black.
    picker.press(0, BESIDE, false, 1000, &six);
    picker.tick();
    assert_eq!(picker.take_picked(), [0]);
}

#[test]
fn the_cursor_moves_and_selects() {
    let mut picker = picker(0xAB_CDEF);
    click(&mut picker, [40.0 + 230.0 + 4.0 + 13.0, 33.0 + 180.0], 0);
    assert_eq!(picker.typed.cursor, 2);
    picker.key("key.keyboard.right", true);
    picker.key("key.keyboard.right", true);
    assert_eq!(picker.edit(Edit::Copy, String::new).as_deref(), Some("BC"));
    assert_eq!(picker.edit(Edit::Cut, String::new).as_deref(), Some("BC"));
    assert_eq!(picker.typed.text(), "#ADEF");
    assert_eq!(picker.typed.cursor, 5);
    picker.key("key.keyboard.home", false);
    assert_eq!(picker.edit(Edit::Cut, String::new).as_deref(), Some("#ADEF"));
    assert_eq!(picker.typed.text(), "#ADEF");
    picker.edit(Edit::Paste, || "12 34".into());
    assert_eq!(picker.typed.text(), "#1234AD");
    picker.key("key.keyboard.home", false);
    picker.key("key.keyboard.delete", false);
    // The # comes back, and the cursor stays where it was.
    assert_eq!((picker.typed.text().as_str(), picker.typed.cursor), ("#1234AD", 0));
}

#[test]
fn a_small_window_cuts_off_what_can_be_clicked() {
    let picker = Picker::new(0, [320.0, 240.0]);
    assert_eq!(picker.panel(), [0, 1, 320, 238]);
    assert_eq!(picker.part_at([303.0, 33.0 + 100.0]), Some(Part::Bar(0)));
    assert_eq!(picker.part_at([304.0, 33.0 + 100.0]), None);
}
