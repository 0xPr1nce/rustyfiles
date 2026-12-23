use gpui::{App, Entity, Window};
use rf_ui::input::InputState;
pub use rf_ui::input::{first_strong_is_rtl, has_rtl};

pub fn display_text(text: &str) -> String {
    if text.starts_with('\u{2067}') && text.ends_with('\u{2069}') {
        return text.to_owned();
    }
    if first_strong_is_rtl(text) {
        format!("\u{2067}{text}\u{2069}")
    } else {
        text.to_owned()
    }
}

/// The text a rename box holds for `name` and the byte offset of the name inside it. The box holds the same isolate the
/// committed row shows the name in. Without it a Persian name put its Latin extension on the left in the box and on the
/// right in the row. Every F2 flipped the name. (issue 3527)
pub fn edit_text(name: &str) -> (String, usize) {
    // The box always adds its own pair around a right-to-left name, even when the name carries a pair of its own:
    // that is what lets strip_edit_marks take out exactly the pair added here and leave the name's own marks alone.
    if first_strong_is_rtl(name) {
        (format!("\u{2067}{name}\u{2069}"), '\u{2067}'.len_utf8())
    } else {
        (name.to_owned(), 0)
    }
}

/// `text` from a rename box with the isolate pair of [`edit_text`] taken out. The pair guides the layout only and
/// must never reach the file name itself; isolate marks that are part of the name stay.
pub fn strip_edit_marks(text: &str) -> String {
    if let Some(name) = text.strip_prefix('\u{2067}').and_then(|rest| rest.strip_suffix('\u{2069}')) {
        return name.to_owned();
    }
    // The pair is broken: an edit took one of the box's two marks out (End, then Backspace, deletes the closing one and nothing
    // on the screen changes). The half that is left is still the box's and must not reach the name. It is told from a mark of
    // the name's own by having no partner: an opening mark at the very start of a text with more openers than closers, or a
    // closing mark at the very end of one with more closers than openers.
    let opens = text.chars().filter(|c| matches!(c, '\u{2066}' | '\u{2067}' | '\u{2068}')).count();
    let closes = text.chars().filter(|c| *c == '\u{2069}').count();
    if opens > closes
        && let Some(rest) = text.strip_prefix('\u{2067}')
    {
        return rest.to_owned();
    }
    if closes > opens
        && let Some(rest) = text.strip_suffix('\u{2069}')
    {
        return rest.to_owned();
    }
    text.to_owned()
}

/// Puts the isolate of [`edit_text`] back around a rename box text that an edit left without it. Typing a Persian name
/// over a Latin stem is that edit. The selection keeps its place in the name. (issue 3527)
pub fn keep_edit_isolate(state: &Entity<InputState>, window: &mut Window, cx: &mut App) {
    let val = state.read(cx).value();
    let plain = strip_edit_marks(&val);
    let (shown, offset) = edit_text(&plain);
    if shown == val.as_str() {
        return;
    }
    let range = state.read(cx).selected_range();
    let reversed = state.read(cx).is_selection_reversed();
    let had = if val.starts_with('\u{2067}') { '\u{2067}'.len_utf8() } else { 0 };
    let at = |i: usize| (i + offset).saturating_sub(had).min(shown.len());
    let range = at(range.start)..at(range.end);
    state.update(cx, |s, cx| {
        s.set_value(shown, window, cx);
        s.set_selected_range_with_direction(range, reversed, cx);
    });
}

/// The drive card capacity line with its free word between the two sizes. The line opens with the free size and its Latin unit is the first strong character. A plain line is then laid out left to right and the Arabic free word pulls the number and unit pairs apart. Each pair keeps its own left to right isolate here. The whole line takes a right to left isolate when the free word needs one so it reads in Arabic order. (issue 2588)
pub fn capacity_line(free: &str, free_word: &str, total: &str) -> String {
    if has_rtl(free_word) {
        format!("\u{2067}\u{2066}{free}\u{2069} {free_word} / \u{2066}{total}\u{2069}\u{2069}")
    } else {
        format!("{free} {free_word} / {total}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn isolates_only_rtl_first_strong_display_text() {
        assert_eq!(display_text("سلام"), "\u{2067}سلام\u{2069}");
        assert_eq!(display_text("\u{2067}سلام\u{2069}"), "\u{2067}سلام\u{2069}");
        assert_eq!(display_text("Folder سلام"), "Folder سلام");
        assert_eq!(display_text("123 سلام"), "\u{2067}123 سلام\u{2069}");
    }

    #[test]
    fn a_rename_box_holds_the_row_isolate_and_gives_the_name_back() {
        let (shown, offset) = edit_text("سلام.mp4");
        assert_eq!(shown, "\u{2067}سلام.mp4\u{2069}");
        assert_eq!(offset, 3);
        assert_eq!(strip_edit_marks(&shown), "سلام.mp4");
        let (shown, offset) = edit_text("clip.mp4");
        assert_eq!((shown.as_str(), offset), ("clip.mp4", 0));
        assert_eq!(strip_edit_marks(&shown), "clip.mp4");
    }

    #[test]
    fn a_rename_box_gives_back_a_name_with_its_own_isolate_marks() {
        // F2 then Enter without typing must not rename the file: only the pair the box added comes out,
        // the marks that are part of the name itself stay, wherever they sit in it
        for name in [
            "\u{2067}سلام\u{2069}.mp4",
            "سلام \u{2066}clip\u{2069}.mp4",
            "clip \u{2067}سلام\u{2069}.mp4",
            "\u{2066}clip\u{2069}.mp4",
        ] {
            let (shown, _) = edit_text(name);
            assert_eq!(strip_edit_marks(&shown), name, "{name:?}");
        }
    }

    #[test]
    fn half_of_the_boxes_pair_never_reaches_the_name() {
        // End, then Backspace: the closing mark is gone and the box looks the same. Enter must not leave the opening one in the name.
        assert_eq!(strip_edit_marks("\u{2067}سلام.mp4"), "سلام.mp4");
        // Home, then Delete: the opening mark is gone
        assert_eq!(strip_edit_marks("سلام.mp4\u{2069}"), "سلام.mp4");
        // the same with a name that has a pair of its own: only the box's half goes
        assert_eq!(strip_edit_marks("\u{2067}سلام \u{2066}clip\u{2069}.mp4"), "سلام \u{2066}clip\u{2069}.mp4");
        // and a text the box never wrapped is left as it is
        assert_eq!(strip_edit_marks("clip.mp4"), "clip.mp4");
        assert_eq!(strip_edit_marks("clip \u{2067}سلام\u{2069}.mp4"), "clip \u{2067}سلام\u{2069}.mp4");
    }

    #[test]
    fn a_capacity_line_keeps_each_size_with_its_unit_in_arabic() {
        assert_eq!(capacity_line("120 GB", "فارغ", "1.00 TB"), "\u{2067}\u{2066}120 GB\u{2069} فارغ / \u{2066}1.00 TB\u{2069}\u{2069}");
        assert_eq!(capacity_line("120 GB", "free", "1.00 TB"), "120 GB free / 1.00 TB");
    }
}
