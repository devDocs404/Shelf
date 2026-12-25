//! Draws parsed Markdown with native text, links, lists and tables.

use super::theme::{
    BG_SURFACE_SOFT, BG_SURFACE_STRONG, BORDER_STRONG, ColorToken, FONT_MONO, FONT_UI, ON_PRIMARY,
    PRIMARY, RADIUS_FULL, RADIUS_SM, TEXT_BODY, TEXT_INK, TEXT_MUTED, c, c_alpha, hairline_default,
    hairline_soft, svg_icon,
};
use gpui::{prelude::*, *};
use gpui_component::tooltip::Tooltip;
use shelf::{
    core::markdown::{MdBlock, MdText},
    platform,
};
use std::{cell::RefCell, rc::Rc};

/// Where each block of the open document landed when it was last drawn. Blocks away from the
/// screen are replaced by empty space of the same height, so long documents scroll smoothly.
#[derive(Default)]
pub struct BlockPlaces {
    prefix: &'static str,
    page_width: f32,
    /// Top and height, measured from the top of the page rather than the window.
    places: Vec<Option<(f32, f32)>>,
}

impl BlockPlaces {
    /// Forgets everything when the layout it was measured in no longer applies.
    fn prepare(&mut self, prefix: &'static str, page_width: f32, count: usize) {
        if self.prefix != prefix || self.page_width != page_width || self.places.len() != count {
            *self = Self {
                prefix,
                page_width,
                places: vec![None; count],
            };
        }
    }

    /// The height to reserve for a block that is too far away to be worth drawing.
    fn skip(&self, index: usize, scrolled: f32, window_height: f32) -> Option<f32> {
        /// Covers one frame of anything above the text growing or shrinking.
        const MARGIN: f32 = 600.0;
        let (top, height) = self.places[index]?;
        let y = top + scrolled;
        (y + height < -MARGIN || y > window_height + MARGIN).then_some(height)
    }
}

/// Where the page will really be drawn. A hard scroll can ask for a place past the end, and GPUI
/// only corrects that later in the frame; taking it as it is would skip every block.
fn settled_offset(asked: f32, furthest: f32) -> f32 {
    asked.max(-furthest).min(0.0)
}

pub(super) struct PageView<'a> {
    pub places: &'a Rc<RefCell<BlockPlaces>>,
    pub scroll: &'a ScrollHandle,
    pub width: f32,
    pub window_height: f32,
}

/// `prefix` keeps element ids apart when two documents are drawn in the same window.
pub(super) fn render_markdown(prefix: &'static str, blocks: &[MdBlock], view: &PageView) -> Div {
    let mut places = view.places.borrow_mut();
    places.prepare(prefix, view.width, blocks.len());
    let scrolled = settled_offset(
        view.scroll.offset().y.into(),
        view.scroll.max_offset().height.into(),
    );

    let mut col = div().w_full().min_w_0().flex().flex_col();
    let mut previous: Option<&MdBlock> = None;
    for (index, block) in blocks.iter().enumerate() {
        let slot = div().w_full().min_w_0().mt(px(gap_before(previous, block)));
        col = col.child(match places.skip(index, scrolled, view.window_height) {
            Some(height) => slot.h(px(height)).flex_shrink_0(),
            None => slot.child(render_block(&format!("{prefix}-{index}"), block)),
        });
        previous = Some(block);
    }
    drop(places);

    let (places, scroll) = (view.places.clone(), view.scroll.clone());
    col.on_children_prepainted(move |bounds, _, _| {
        let scrolled = scroll.offset().y;
        let mut places = places.borrow_mut();
        for (place, block) in places.places.iter_mut().zip(bounds) {
            *place = Some((
                f32::from(block.origin.y - scrolled),
                f32::from(block.size.height),
            ));
        }
    })
}

fn gap_before(previous: Option<&MdBlock>, block: &MdBlock) -> f32 {
    match (previous, block) {
        (None, _) => 0.0,
        (_, MdBlock::Heading { level, .. }) => {
            if *level <= 2 {
                28.0
            } else {
                20.0
            }
        }
        (Some(MdBlock::Heading { .. }), _) => 10.0,
        (Some(MdBlock::ListItem { .. }), MdBlock::ListItem { .. }) => 6.0,
        _ => 14.0,
    }
}

fn render_block(id: &str, block: &MdBlock) -> Div {
    match block {
        MdBlock::Heading { level, text } => {
            let size = match level {
                1 => 20.0,
                2 => 18.0,
                3 => 15.0,
                _ => 14.0,
            };
            div()
                .text_size(px(size))
                .line_height(px(size * 1.35))
                .font_weight(FontWeight::SEMIBOLD)
                .child(rich_text(id, text, TEXT_INK, FontWeight::SEMIBOLD))
        }
        MdBlock::Paragraph(text) => {
            body_text().child(rich_text(id, text, TEXT_BODY, FontWeight::NORMAL))
        }
        MdBlock::ListItem {
            number,
            checked,
            depth,
            text,
        } => div()
            .w_full()
            .min_w_0()
            .pl(px(20.0 * f32::from(*depth)))
            .flex()
            .flex_row()
            .items_start()
            .gap(px(10.))
            .child(render_marker(number.as_deref(), *checked))
            .child(body_text().flex_1().min_w_0().child(rich_text(
                id,
                text,
                TEXT_BODY,
                FontWeight::NORMAL,
            ))),
        MdBlock::Blockquote(text) => body_text()
            .pl(px(16.))
            .py(px(2.))
            .border_l_2()
            .border_color(c(BORDER_STRONG))
            .child(rich_text(id, text, TEXT_BODY, FontWeight::NORMAL)),
        MdBlock::CodeBlock(code) => div()
            .w_full()
            .p(px(14.))
            .rounded(px(RADIUS_SM))
            .bg(c(BG_SURFACE_SOFT))
            .font_family(FONT_MONO)
            .text_size(px(12.))
            .line_height(px(19.))
            .text_color(c(TEXT_INK))
            .child(code.clone()),
        MdBlock::Table { header, rows } => render_table(id, header, rows),
    }
}

fn body_text() -> Div {
    div().text_size(px(14.)).line_height(px(22.))
}

fn render_marker(number: Option<&str>, checked: Option<bool>) -> Div {
    let slot = div()
        .w(px(18.))
        .h(px(22.))
        .flex_shrink_0()
        .flex()
        .items_center()
        .justify_center();
    if let Some(done) = checked {
        return slot.child(
            div()
                .size(px(14.))
                .rounded(px(4.))
                .border_1()
                .flex()
                .items_center()
                .justify_center()
                .map(|el| {
                    if done {
                        el.bg(c(PRIMARY)).border_color(c(PRIMARY)).child(svg_icon(
                            "check",
                            10.,
                            c(ON_PRIMARY),
                        ))
                    } else {
                        el.border_color(c(BORDER_STRONG))
                    }
                }),
        );
    }
    match number {
        Some(number) => slot
            .text_size(px(14.))
            .text_color(c(TEXT_MUTED))
            .child(number.to_string()),
        None => slot.child(
            div()
                .size(px(5.))
                .rounded(px(RADIUS_FULL))
                .bg(c(TEXT_MUTED)),
        ),
    }
}

/// Shares the width between columns by how much text they hold, within sensible bounds.
fn column_shares(header: &[MdText], rows: &[Vec<MdText>]) -> Vec<f32> {
    let weights: Vec<f32> = (0..header.len())
        .map(|col| {
            rows.iter()
                .filter_map(|row| row.get(col))
                .chain(header.get(col))
                .map(|cell| cell.text.chars().count())
                .max()
                .unwrap_or(0)
                .clamp(8, 48) as f32
        })
        .collect();
    let total: f32 = weights.iter().sum();
    weights.into_iter().map(|w| w / total).collect()
}

fn render_table(id: &str, header: &[MdText], rows: &[Vec<MdText>]) -> Div {
    let shares = column_shares(header, rows);
    let render_row = |row_id: String, cells: &[MdText], is_header: bool| {
        div()
            .w_full()
            .flex()
            .flex_row()
            .children(
                cells
                    .iter()
                    .zip(&shares)
                    .enumerate()
                    .map(|(col, (cell, share))| {
                        let (color, weight) = if is_header {
                            (TEXT_INK, FontWeight::SEMIBOLD)
                        } else {
                            (TEXT_BODY, FontWeight::NORMAL)
                        };
                        div()
                            .w(relative(*share))
                            .min_w_0()
                            .px(px(12.))
                            .py(px(8.))
                            .font_weight(weight)
                            .child(rich_text(&format!("{row_id}-{col}"), cell, color, weight))
                    }),
            )
    };
    div()
        .w_full()
        .rounded(px(RADIUS_SM))
        .border_1()
        .border_color(hairline_default())
        .overflow_hidden()
        .text_size(px(13.))
        .line_height(px(20.))
        // Tables without a heading row are common; an empty bar would look broken.
        .when(header.iter().any(|h| !h.is_empty()), |el| {
            el.child(render_row(format!("{id}-head"), header, true).bg(c(BG_SURFACE_SOFT)))
        })
        .children(rows.iter().enumerate().map(|(index, row)| {
            render_row(format!("{id}-{index}"), row, false).when(index > 0, |el| {
                el.border_t_1().border_color(hairline_soft())
            })
        }))
}

fn rich_text(id: &str, text: &MdText, color: ColorToken, weight: FontWeight) -> AnyElement {
    if text.spans.is_empty() {
        return div()
            .text_color(c(color))
            .child(text.text.clone())
            .into_any_element();
    }

    let run = |len: usize| TextRun {
        len,
        font: Font {
            weight,
            ..font(FONT_UI)
        },
        color: c(color).into(),
        background_color: None,
        underline: None,
        strikethrough: None,
    };
    let mut runs = Vec::new();
    let mut links = Vec::new();
    let mut at = 0;
    for span in &text.spans {
        if span.range.start > at {
            runs.push(run(span.range.start - at));
        }
        let mut styled = run(span.range.len());
        if span.style.code {
            styled.font = Font {
                weight,
                ..font(FONT_MONO)
            };
            styled.color = c(TEXT_INK).into();
            styled.background_color = Some(c_alpha(BG_SURFACE_STRONG, 0.6).into());
        }
        if span.style.bold {
            styled.font.weight = FontWeight::SEMIBOLD;
            styled.color = c(TEXT_INK).into();
        }
        if span.style.italic {
            styled.font.style = FontStyle::Italic;
        }
        if span.style.strike {
            styled.strikethrough = Some(StrikethroughStyle {
                thickness: px(1.),
                color: None,
            });
        }
        if let Some(url) = &span.link {
            styled.color = c(TEXT_INK).into();
            styled.underline = Some(UnderlineStyle {
                thickness: px(1.),
                color: Some(c(BORDER_STRONG).into()),
                wavy: false,
            });
            links.push((span.range.clone(), url.clone()));
        }
        runs.push(styled);
        at = span.range.end;
    }
    if at < text.text.len() {
        runs.push(run(text.text.len() - at));
    }

    let styled = StyledText::new(text.text.clone()).with_runs(runs);
    if links.is_empty() {
        return styled.into_any_element();
    }
    let ranges = links.iter().map(|(range, _)| range.clone()).collect();
    let urls: Vec<String> = links.iter().map(|(_, url)| url.clone()).collect();
    InteractiveText::new(SharedString::from(id.to_string()), styled)
        .on_click(ranges, move |index, _, _| {
            let _ = platform::open_url(&urls[index]);
        })
        // Shows where a link leads before it is opened.
        .tooltip(move |at, window, cx| {
            let (_, url) = links.iter().find(|(range, _)| range.contains(&at))?;
            Some(Tooltip::new(url.clone()).build(window, cx))
        })
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::{BlockPlaces, MdText, column_shares, settled_offset};

    #[test]
    fn scrolling_past_the_end_still_draws_the_last_blocks() {
        let mut places = BlockPlaces::default();
        places.prepare("readme", 900.0, 2);
        places.places = vec![Some((300.0, 40.0)), Some((9900.0, 60.0))];
        let scrolled = settled_offset(-900_000.0, 9749.0);
        assert_eq!(scrolled, -9749.0);
        assert_eq!(places.skip(1, scrolled, 500.0), None);
        assert_eq!(places.skip(0, scrolled, 500.0), Some(40.0));
        assert_eq!(settled_offset(120.0, 9749.0), 0.0);
        assert_eq!(settled_offset(-1500.0, 9749.0), -1500.0);
    }

    #[test]
    fn only_measured_blocks_far_from_the_window_are_skipped() {
        let mut places = BlockPlaces::default();
        places.prepare("readme", 900.0, 3);
        places.places[0] = Some((300.0, 40.0));
        places.places[1] = Some((5000.0, 60.0));
        assert_eq!(places.skip(0, 0.0, 700.0), None);
        assert_eq!(places.skip(1, 0.0, 700.0), Some(60.0));
        assert_eq!(places.skip(1, -4500.0, 700.0), None);
        assert_eq!(places.skip(0, -4500.0, 700.0), Some(40.0));
        // Never drawn, so its height is unknown.
        assert_eq!(places.skip(2, 0.0, 700.0), None);
        // Text wraps differently at another width.
        places.prepare("readme", 700.0, 3);
        assert_eq!(places.skip(1, 0.0, 700.0), None);
    }

    fn cell(text: &str) -> MdText {
        MdText {
            text: text.into(),
            spans: vec![],
        }
    }

    #[test]
    fn table_columns_always_fill_the_width() {
        let header = [cell("Path"), cell(""), cell("What")];
        let rows = vec![vec![cell("a"), cell("b"), cell(&"long ".repeat(80))]];
        let shares = column_shares(&header, &rows);
        assert!((shares.iter().sum::<f32>() - 1.0).abs() < 1e-4);
        assert_eq!(shares[0], shares[1]);
        // A very long column must not squeeze the others away.
        assert!(shares[2] > shares[0] && shares[0] > 0.1);
    }
}
