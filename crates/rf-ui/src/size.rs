//! Measurements for inline rename and the dock's search field.

use gpui::{AbsoluteLength, Div, Edges, Hsla, Pixels, Rems, Styled, div};

use crate::tokens::{BORDER, input, radius, space, typography};

/// Keep the accent outline on the existing hit target, including when a name wraps.
#[inline]
pub fn rename_frame(fill: Hsla, accent: Hsla) -> Div {
    div().rounded(radius::SMALL).bg(fill).border(BORDER).border_color(accent)
}

/// Keep the first letter over the row label. A box exactly as wide as the name
/// scrolls it to make room for the caret at the end (issue 1778).
#[inline]
pub fn row_rename_frame(fill: Hsla, accent: Hsla) -> Div {
    let inset = input::NAME_PAD_X + BORDER;
    rename_frame(fill, accent).ml(-inset).mr(-(inset + input::CARET_ROOM)).px(input::NAME_PAD_X)
}

/// The selection overlay and the editor must shape the name at the same size.
#[derive(Clone, Copy)]
pub struct RenameSize {
    pub font: AbsoluteLength,
    inset: Rems,
}

impl RenameSize {
    /// The surrounding row already supplies the inset.
    #[inline]
    pub fn label(font: Pixels) -> Self {
        Self { font: font.into(), inset: Rems::ZERO }
    }

    #[inline]
    pub fn caption() -> Self {
        Self { font: typography::CAPTION.size.into(), inset: space::XS }
    }

    #[inline]
    pub fn single<T: Styled>(self, field: T) -> T {
        compact(field).px(self.inset).text_size(self.font)
    }

    /// A wrapped name grows by the tile's line height. If the view changes during
    /// rename, the same editor can occupy a row with the usual compact insets.
    #[inline]
    pub fn multiline(self, tile_line: Option<Pixels>) -> (Div, Edges<Pixels>) {
        let frame = div().w_full().px(self.inset).text_size(self.font);
        let (frame, x, y) = match tile_line {
            Some(line) => (frame.line_height(line), input::NAME_PAD_X, Pixels::ZERO),
            None => (frame.line_height(input::LINE), input::PAD_X, input::PAD_Y),
        };
        (frame, Edges { left: x, right: x, top: y, bottom: y })
    }
}

#[inline]
fn compact<T: Styled>(field: T) -> T {
    field.h(input::HEIGHT).line_height(input::LINE).py(input::PAD_Y)
}

/// The island and its open search field use dock units even at fractional scales.
#[inline]
pub fn dock_text(scale: f32) -> Pixels {
    typography::BODY.size.to_pixels(input::DOCK_EM * scale)
}

/// Extend the hit area back over the leading inset so the caret starts at the placeholder.
#[inline]
pub fn dock_input<T: Styled>(field: T, font: Pixels) -> T {
    compact(field).text_size(font).px(input::PAD_X).ml(-input::PAD_X)
}

#[cfg(test)]
mod tests {
    use super::{RenameSize, dock_input, dock_text, row_rename_frame};
    use gpui::{Edges, Styled, black, div, px, rems, white};

    #[test]
    fn frame_keeps_the_label_origin_and_leaves_two_pixels_for_the_caret() {
        let mut frame = row_rename_frame(black(), white());
        let style = frame.style();
        assert_eq!(style.corner_radii.top_left, Some(px(6.).into()));
        assert_eq!(style.border_widths.left, Some(px(1.).into()));
        assert_eq!(style.padding.left, Some(px(4.).into()));
        assert_eq!(style.margin.left, Some(px(-5.).into()));
        assert_eq!(style.margin.right, Some(px(-7.).into()));
    }

    #[test]
    fn rename_keeps_the_label_size_and_the_window_line_metrics() {
        let mut row = RenameSize::label(px(13.)).single(div());
        assert_eq!(row.style().size.height, Some(rems(1.5).into()));
        assert_eq!(row.style().padding.top, Some(px(2.).into()));
        assert_eq!(row.style().padding.left, Some(rems(0.).into()));
        assert_eq!(row.text_style().line_height, Some(rems(1.25).into()));
        assert_eq!(row.text_style().font_size.unwrap().to_pixels(px(20.)), px(13.));
        let mut caption = RenameSize::caption().single(div());
        assert_eq!(caption.style().padding.left, Some(rems(0.25).into()));
        assert_eq!(caption.text_style().font_size.unwrap().to_pixels(px(20.)), px(15.));
    }

    #[test]
    fn tiles_grow_by_whole_name_lines_without_vertical_padding() {
        let size = RenameSize::label(px(12.));
        let (mut tile, padding) = size.multiline(Some(px(17.)));
        assert_eq!(tile.style().size.height, None);
        assert_eq!(tile.text_style().line_height, Some(px(17.).into()));
        assert_eq!(padding, Edges { left: px(4.), right: px(4.), top: px(0.), bottom: px(0.) });
        let (_, row) = size.multiline(None);
        assert_eq!(row, Edges { left: px(8.), right: px(8.), top: px(2.), bottom: px(2.) });
    }

    #[test]
    fn dock_scales_only_the_text_and_cancels_the_leading_inset() {
        for scale in [0.75, 1., 1.25, 1.5] {
            let mut field = dock_input(div(), dock_text(scale));
            assert_eq!(field.text_style().font_size, Some(px(14. * scale).into()));
            assert_eq!(field.style().size.height, Some(rems(1.5).into()));
            assert_eq!(field.style().margin.left, Some(px(-8.).into()));
            assert_eq!(field.style().padding.left, Some(px(8.).into()));
            assert_eq!(field.style().padding.right, Some(px(8.).into()));
        }
    }
}
