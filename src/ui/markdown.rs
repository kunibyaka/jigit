//! Markdown renderer for profile bios, descriptions, and READMEs.
//!
//! Block-level structure is laid out with egui containers while inline text is
//! assembled into a single [`LayoutJob`] per paragraph/cell. That keeps normal
//! text flow, word wrapping, inline code backgrounds, and links working like a
//! regular rich-text document instead of separating every token into widgets.

use super::JigitApp;
use crate::theme::Palette;
use egui::text::{LayoutJob, TextFormat};
use egui::{Color32, CornerRadius, FontId, Margin, RichText, Sense, Stroke, Ui};
use pulldown_cmark::{Event, HeadingLevel, Options, Parser, Tag, TagEnd};
use std::ops::Range;

const BODY_SIZE: f32 = 14.0;

/// Render Markdown into egui widgets using the active palette.
pub fn render_markdown(app: &mut JigitApp, ui: &mut Ui, p: &Palette, markdown: &str) {
    render_markdown_with_base(app, ui, p, markdown, None);
}

/// Like [`render_markdown`], resolving relative image URLs against `base_url`.
pub fn render_markdown_with_base(
    app: &mut JigitApp,
    ui: &mut Ui,
    p: &Palette,
    markdown: &str,
    base_url: Option<&str>,
) {
    let options =
        Options::ENABLE_TABLES | Options::ENABLE_STRIKETHROUGH | Options::ENABLE_TASKLISTS;
    let events: Vec<Event<'_>> = Parser::new_ext(markdown, options).collect();
    render_range(
        app,
        ui,
        p,
        &events,
        0..events.len(),
        0,
        None,
        base_url,
        false,
    );
}

fn matching_end(events: &[Event<'_>], start: usize) -> usize {
    let mut depth = 0usize;
    for (index, event) in events.iter().enumerate().skip(start) {
        match event {
            Event::Start(_) => depth += 1,
            Event::End(_) => {
                depth = depth.saturating_sub(1);
                if depth == 0 {
                    return index;
                }
            }
            _ => {}
        }
    }
    events.len().saturating_sub(1)
}

fn resolve_url(dest: &str, base_url: Option<&str>) -> String {
    if dest.starts_with("http://")
        || dest.starts_with("https://")
        || dest.starts_with("data:")
        || dest.starts_with("mailto:")
        || dest.starts_with('#')
    {
        dest.to_owned()
    } else if let Some(base) = base_url {
        format!(
            "{}/{}",
            base.trim_end_matches('/'),
            dest.trim_start_matches("./").trim_start_matches('/')
        )
    } else {
        dest.to_owned()
    }
}

#[derive(Clone)]
struct InlineStyle {
    size: f32,
    heading: bool,
    bold: usize,
    italic: usize,
    strike: usize,
    link: Option<String>,
}

impl InlineStyle {
    fn new(size: f32, heading: bool, bold: usize) -> Self {
        Self {
            size,
            heading,
            bold,
            italic: 0,
            strike: 0,
            link: None,
        }
    }
}

struct LinkHit {
    chars: Range<usize>,
    url: String,
}

struct InlineImage {
    url: String,
    target: String,
    alt: String,
}

fn inline_format(p: &Palette, style: &InlineStyle, code: bool) -> TextFormat {
    let font_size = if code {
        (style.size - 1.0).max(11.0)
    } else {
        style.size
    };
    let font_id = if code {
        FontId::monospace(font_size)
    } else {
        FontId::proportional(font_size)
    };
    let mut color = p.text;
    let mut background = Color32::TRANSPARENT;
    let mut background_margin = Margin::ZERO;
    let mut background_corner_radius = CornerRadius::ZERO;
    let mut underline = Stroke::NONE;
    if code {
        background = p.field_bg;
        background_margin = Margin::symmetric(4, 1);
        background_corner_radius = CornerRadius::same(4);
    }
    if style.link.is_some() {
        color = p.brand_strong;
        underline = Stroke::new(1.0, p.brand_strong);
    }
    let line_height = (font_size * if style.heading { 1.3 } else { 1.5 }).max(font_size + 3.0);
    TextFormat {
        font_id,
        color,
        background,
        background_margin,
        background_corner_radius,
        expand_bg: 0.0,
        italics: style.italic > 0,
        underline,
        strikethrough: if style.strike > 0 {
            Stroke::new(1.0, color)
        } else {
            Stroke::NONE
        },
        line_height: Some(line_height),
        ..Default::default()
    }
}

fn append_text(
    job: &mut LayoutJob,
    links: &mut Vec<LinkHit>,
    char_count: &mut usize,
    text: &str,
    format: TextFormat,
    link: Option<&str>,
) {
    if text.is_empty() {
        return;
    }
    let start = *char_count;
    job.append(text, 0.0, format);
    *char_count += text.chars().count();
    if let Some(url) = link {
        if let Some(last) = links.last_mut()
            && last.url == url
            && last.chars.end == start
        {
            last.chars.end = *char_count;
        } else {
            links.push(LinkHit {
                chars: start..*char_count,
                url: url.to_owned(),
            });
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn collect_inline(
    events: &[Event<'_>],
    range: Range<usize>,
    style: &InlineStyle,
    p: &Palette,
    base_url: Option<&str>,
    job: &mut LayoutJob,
    links: &mut Vec<LinkHit>,
    images: &mut Vec<InlineImage>,
    char_count: &mut usize,
) {
    let mut index = range.start;
    while index < range.end {
        match &events[index] {
            Event::Start(Tag::Strong) => {
                let end = matching_end(events, index);
                let mut nested = style.clone();
                nested.bold += 1;
                collect_inline(
                    events,
                    index + 1..end,
                    &nested,
                    p,
                    base_url,
                    job,
                    links,
                    images,
                    char_count,
                );
                index = end + 1;
            }
            Event::Start(Tag::Emphasis) => {
                let end = matching_end(events, index);
                let mut nested = style.clone();
                nested.italic += 1;
                collect_inline(
                    events,
                    index + 1..end,
                    &nested,
                    p,
                    base_url,
                    job,
                    links,
                    images,
                    char_count,
                );
                index = end + 1;
            }
            Event::Start(Tag::Strikethrough) => {
                let end = matching_end(events, index);
                let mut nested = style.clone();
                nested.strike += 1;
                collect_inline(
                    events,
                    index + 1..end,
                    &nested,
                    p,
                    base_url,
                    job,
                    links,
                    images,
                    char_count,
                );
                index = end + 1;
            }
            Event::Start(Tag::Link { dest_url, .. }) => {
                let end = matching_end(events, index);
                let mut nested = style.clone();
                nested.link = Some(resolve_url(dest_url.as_ref(), base_url));
                collect_inline(
                    events,
                    index + 1..end,
                    &nested,
                    p,
                    base_url,
                    job,
                    links,
                    images,
                    char_count,
                );
                index = end + 1;
            }
            Event::Start(Tag::Image { dest_url, .. }) => {
                let end = matching_end(events, index);
                let mut alt = String::new();
                for event in &events[index + 1..end] {
                    if let Event::Text(text) | Event::Code(text) = event {
                        alt.push_str(text);
                    }
                }
                let url = resolve_url(dest_url.as_ref(), base_url);
                let target = style.link.clone().unwrap_or_else(|| url.clone());
                images.push(InlineImage {
                    url,
                    target,
                    alt: alt.trim().to_owned(),
                });
                index = end + 1;
            }
            Event::Start(_) => {
                let end = matching_end(events, index);
                collect_inline(
                    events,
                    index + 1..end,
                    style,
                    p,
                    base_url,
                    job,
                    links,
                    images,
                    char_count,
                );
                index = end + 1;
            }
            Event::End(_) => index += 1,
            Event::Text(text) => {
                let text = text.replace('\n', " ");
                append_text(
                    job,
                    links,
                    char_count,
                    &text,
                    inline_format(p, style, false),
                    style.link.as_deref(),
                );
                index += 1;
            }
            Event::Code(code) => {
                append_text(
                    job,
                    links,
                    char_count,
                    code.as_ref(),
                    inline_format(p, style, true),
                    style.link.as_deref(),
                );
                index += 1;
            }
            Event::SoftBreak => {
                append_text(
                    job,
                    links,
                    char_count,
                    " ",
                    inline_format(p, style, false),
                    style.link.as_deref(),
                );
                index += 1;
            }
            Event::HardBreak => {
                append_text(
                    job,
                    links,
                    char_count,
                    "\n",
                    inline_format(p, style, false),
                    None,
                );
                index += 1;
            }
            Event::TaskListMarker(checked) => {
                let marker = if *checked { "[x] " } else { "[ ] " };
                append_text(
                    job,
                    links,
                    char_count,
                    marker,
                    inline_format(p, style, true),
                    None,
                );
                index += 1;
            }
            Event::InlineMath(text) | Event::DisplayMath(text) => {
                append_text(
                    job,
                    links,
                    char_count,
                    text.as_ref(),
                    inline_format(p, style, true),
                    style.link.as_deref(),
                );
                index += 1;
            }
            Event::Html(html) | Event::InlineHtml(html) => {
                let lower = html.trim().to_ascii_lowercase();
                if lower == "<br>" || lower == "<br/>" || lower == "<br />" {
                    append_text(
                        job,
                        links,
                        char_count,
                        "\n",
                        inline_format(p, style, false),
                        None,
                    );
                }
                index += 1;
            }
            Event::Rule => index += 1,
            Event::FootnoteReference(label) => {
                append_text(
                    job,
                    links,
                    char_count,
                    &format!("[{label}]"),
                    inline_format(p, style, false),
                    None,
                );
                index += 1;
            }
        }
    }
}

fn link_at(
    galley: &egui::Galley,
    links: &[LinkHit],
    rect: egui::Rect,
    pos: egui::Pos2,
) -> Option<String> {
    let cursor = galley.cursor_from_pos(pos - rect.min);
    let index = cursor.index.0;
    links
        .iter()
        .find(|hit| hit.chars.contains(&index))
        .map(|hit| hit.url.clone())
}

#[allow(clippy::too_many_arguments)]
fn render_inline_job(
    app: &mut JigitApp,
    ui: &mut Ui,
    p: &Palette,
    events: &[Event<'_>],
    base_size: Option<f32>,
    base_bold: usize,
    wrap_width: f32,
    base_url: Option<&str>,
) {
    let heading = base_size.is_some();
    let style = InlineStyle::new(base_size.unwrap_or(BODY_SIZE), heading, base_bold);
    let mut job = LayoutJob::default();
    job.wrap.max_width = wrap_width;
    job.wrap.break_anywhere = false;
    let mut links = Vec::new();
    let mut images = Vec::new();
    let mut char_count = 0usize;
    collect_inline(
        events,
        0..events.len(),
        &style,
        p,
        base_url,
        &mut job,
        &mut links,
        &mut images,
        &mut char_count,
    );

    if !job.text.trim().is_empty() {
        let galley = ui.painter().layout_job(job);
        let sense = if links.is_empty() {
            Sense::hover()
        } else {
            Sense::click()
        };
        let (rect, response) = ui.allocate_exact_size(galley.size(), sense);
        let hovered_url = if links.is_empty() {
            None
        } else {
            response
                .hover_pos()
                .and_then(|pos| link_at(&galley, &links, rect, pos))
        };
        let clicked = response.clicked();
        if let Some(url) = &hovered_url {
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
            let _ = response.on_hover_text(url.clone());
        }
        if clicked && let Some(url) = hovered_url {
            let _ = open::that(url);
        }
        if heading || base_bold > 0 {
            // The bundled UI font has no bold face, so fake a slightly heavier
            // weight for headings and table headers by overpainting a subpixel
            // offset copy of the galley.
            ui.painter()
                .galley(rect.min + egui::vec2(0.35, 0.0), galley.clone(), p.text);
        }
        ui.painter().galley(rect.min, galley, p.text);
    }

    if !images.is_empty() {
        ui.horizontal_wrapped(|ui| {
            for image in &images {
                render_image(app, ui, p, image);
            }
        });
    }
}

fn render_image(app: &mut JigitApp, ui: &mut Ui, p: &Palette, image: &InlineImage) {
    let InlineImage { url, target, alt } = image;
    app.ensure_image(Some(url));
    if let Some(texture) = app.image_texture(Some(url)) {
        let natural = texture.resolution_vec2();
        let max_width = (ui.available_width() - 16.0).max(80.0);
        let max_height = 480.0;
        let scale = (max_width / natural.x.max(1.0))
            .min(max_height / natural.y.max(1.0))
            .min(1.0);
        let size = egui::vec2((natural.x * scale).max(1.0), (natural.y * scale).max(1.0));
        let response = ui.add(
            egui::Image::new((texture.id(), size))
                .corner_radius(4.0)
                .sense(Sense::click()),
        );
        let response = if alt.is_empty() {
            response.on_hover_text(target.clone())
        } else {
            response.on_hover_text(format!("{alt}\n{target}"))
        };
        if response.clicked() {
            let _ = open::that(target);
        }
    } else {
        let loading = app.image_loading(url);
        let label = match (alt.is_empty(), loading) {
            (true, true) => "loading image…".to_owned(),
            (true, false) => "image".to_owned(),
            (false, true) => format!("loading {alt}…"),
            (false, false) => alt.clone(),
        };
        if ui
            .add(
                egui::Button::new(RichText::new(label).small().color(p.brand_strong))
                    .fill(p.brand_soft)
                    .corner_radius(4.0),
            )
            .on_hover_text(target.clone())
            .clicked()
        {
            let _ = open::that(target);
        }
    }
}

fn is_block_tag(tag: &Tag<'_>) -> bool {
    matches!(
        tag,
        Tag::Paragraph
            | Tag::Heading { .. }
            | Tag::BlockQuote(_)
            | Tag::CodeBlock(_)
            | Tag::HtmlBlock
            | Tag::List(_)
            | Tag::Item
            | Tag::FootnoteDefinition(_)
            | Tag::DefinitionList
            | Tag::DefinitionListTitle
            | Tag::DefinitionListDefinition
            | Tag::Table(_)
            | Tag::TableHead
            | Tag::TableRow
            | Tag::TableCell
    )
}

fn is_block_end(end: &TagEnd) -> bool {
    matches!(
        end,
        TagEnd::Paragraph
            | TagEnd::Heading(_)
            | TagEnd::BlockQuote(_)
            | TagEnd::CodeBlock
            | TagEnd::HtmlBlock
            | TagEnd::List(_)
            | TagEnd::Item
            | TagEnd::FootnoteDefinition
            | TagEnd::DefinitionList
            | TagEnd::DefinitionListTitle
            | TagEnd::DefinitionListDefinition
            | TagEnd::Table
            | TagEnd::TableHead
            | TagEnd::TableRow
            | TagEnd::TableCell
    )
}

#[allow(clippy::too_many_arguments)]
fn render_range(
    app: &mut JigitApp,
    ui: &mut Ui,
    p: &Palette,
    events: &[Event<'_>],
    range: Range<usize>,
    quote_depth: usize,
    base_size: Option<f32>,
    base_url: Option<&str>,
    compact: bool,
) {
    let mut index = range.start;
    while index < range.end {
        // Tight list items (and stray inline content) arrive as raw inline
        // events without a Paragraph wrapper. Group the whole run into one
        // rich-text block so formatting and wrapping stay inline.
        if !matches!(&events[index], Event::Start(tag) if is_block_tag(tag))
            && !matches!(&events[index], Event::End(end) if is_block_end(end))
        {
            let start = index;
            let mut end = index;
            while end < range.end {
                match &events[end] {
                    Event::Start(tag) if is_block_tag(tag) => break,
                    Event::End(tag_end) if is_block_end(tag_end) => break,
                    _ => end += 1,
                }
            }
            if end > start {
                let width = ui.available_width().max(80.0);
                render_inline_job(
                    app,
                    ui,
                    p,
                    &events[start..end],
                    base_size,
                    0,
                    width,
                    base_url,
                );
                index = end;
                continue;
            }
        }
        match &events[index] {
            Event::Start(Tag::Paragraph) => {
                let end = matching_end(events, index);
                if !compact {
                    ui.add_space(if quote_depth > 0 { 2.0 } else { 5.0 });
                }
                let width = ui.available_width().max(80.0);
                render_inline_job(
                    app,
                    ui,
                    p,
                    &events[index + 1..end],
                    base_size,
                    0,
                    width,
                    base_url,
                );
                index = end + 1;
            }
            Event::Start(Tag::Heading { level, .. }) => {
                let end = matching_end(events, index);
                let size = match level {
                    HeadingLevel::H1 => 26.0,
                    HeadingLevel::H2 => 21.0,
                    HeadingLevel::H3 => 17.5,
                    _ => 15.5,
                };
                ui.add_space(if matches!(level, HeadingLevel::H1) {
                    12.0
                } else if matches!(level, HeadingLevel::H2) {
                    10.0
                } else {
                    7.0
                });
                let width = ui.available_width().max(80.0);
                render_inline_job(
                    app,
                    ui,
                    p,
                    &events[index + 1..end],
                    Some(size),
                    0,
                    width,
                    base_url,
                );
                if matches!(level, HeadingLevel::H1 | HeadingLevel::H2) {
                    ui.add_space(4.0);
                    ui.separator();
                    ui.add_space(2.0);
                } else {
                    ui.add_space(2.0);
                }
                index = end + 1;
            }
            Event::Start(Tag::CodeBlock(_)) => {
                let end = matching_end(events, index);
                let mut code = String::new();
                for event in &events[index + 1..end] {
                    if let Event::Text(text) = event {
                        code.push_str(text);
                    }
                }
                ui.add_space(6.0);
                egui::Frame::default()
                    .fill(p.field_bg)
                    .stroke(Stroke::new(1.0, p.border))
                    .corner_radius(10.0)
                    .inner_margin(Margin::symmetric(14, 12))
                    .show(ui, |ui| {
                        ui.set_max_width(ui.available_width());
                        ui.add(
                            egui::Label::new(
                                RichText::new(code.trim_end()).monospace().color(p.text),
                            )
                            .selectable(true)
                            .wrap(),
                        );
                    });
                ui.add_space(6.0);
                index = end + 1;
            }
            Event::Start(Tag::List(start)) => {
                let end = matching_end(events, index);
                ui.add_space(3.0);
                render_list(
                    app,
                    ui,
                    p,
                    events,
                    index + 1..end,
                    *start,
                    quote_depth,
                    base_url,
                );
                ui.add_space(2.0);
                index = end + 1;
            }
            Event::Start(Tag::BlockQuote(_)) => {
                let end = matching_end(events, index);
                egui::Frame::default()
                    .fill(p.field_bg)
                    .stroke(Stroke::new(1.0, p.border))
                    .corner_radius(8.0)
                    .inner_margin(Margin::symmetric(12, 8))
                    .show(ui, |ui| {
                        render_range(
                            app,
                            ui,
                            p,
                            events,
                            index + 1..end,
                            quote_depth + 1,
                            base_size,
                            base_url,
                            compact,
                        );
                    });
                index = end + 1;
            }
            Event::Start(Tag::Table(_)) => {
                let end = matching_end(events, index);
                render_table(app, ui, p, events, index + 1..end, base_url);
                index = end + 1;
            }
            Event::Rule => {
                ui.add_space(5.0);
                ui.separator();
                ui.add_space(5.0);
                index += 1;
            }
            Event::Start(_) => {
                let end = matching_end(events, index);
                render_range(
                    app,
                    ui,
                    p,
                    events,
                    index + 1..end,
                    quote_depth,
                    base_size,
                    base_url,
                    compact,
                );
                index = end + 1;
            }
            Event::End(_) => index += 1,
            Event::Text(_) | Event::Code(_) => {
                let width = ui.available_width().max(80.0);
                render_inline_job(
                    app,
                    ui,
                    p,
                    &events[index..index + 1],
                    base_size,
                    0,
                    width,
                    base_url,
                );
                index += 1;
            }
            _ => index += 1,
        }
    }
}

fn collect_table_rows(events: &[Event<'_>], range: Range<usize>) -> Vec<Vec<Range<usize>>> {
    let mut rows = Vec::new();
    let mut index = range.start;
    while index < range.end {
        if let Event::Start(Tag::TableRow) = &events[index] {
            let end = matching_end(events, index);
            let mut row = Vec::new();
            let mut cell_index = index + 1;
            while cell_index < end {
                if let Event::Start(Tag::TableCell) = &events[cell_index] {
                    let cell_end = matching_end(events, cell_index);
                    row.push(cell_index + 1..cell_end);
                    cell_index = cell_end + 1;
                } else {
                    cell_index += 1;
                }
            }
            rows.push(row);
            index = end + 1;
        } else {
            index += 1;
        }
    }
    rows
}

fn render_table(
    app: &mut JigitApp,
    ui: &mut Ui,
    p: &Palette,
    events: &[Event<'_>],
    range: Range<usize>,
    base_url: Option<&str>,
) {
    let rows = collect_table_rows(events, range);
    if rows.is_empty() {
        return;
    }
    let columns = rows.iter().map(Vec::len).max().unwrap_or(1).max(1);
    let spacing = 14.0_f32;
    let available = ui.available_width().max(120.0);
    let cell_width = ((available - spacing * (columns.saturating_sub(1)) as f32) / columns as f32)
        .clamp(90.0, 360.0);
    ui.add_space(6.0);
    egui::Frame::default()
        .fill(p.panel)
        .stroke(Stroke::new(1.0, p.border))
        .corner_radius(8.0)
        .inner_margin(Margin::symmetric(12, 8))
        .show(ui, |ui| {
            egui::Grid::new("markdown_table")
                .num_columns(columns)
                .spacing([spacing, 8.0])
                .show(ui, |ui| {
                    for (row_index, row) in rows.iter().enumerate() {
                        for column in 0..columns {
                            let cell = row.get(column);
                            ui.allocate_ui_with_layout(
                                egui::vec2(cell_width, 0.0),
                                egui::Layout::top_down(egui::Align::LEFT),
                                |ui| {
                                    ui.set_width(cell_width);
                                    ui.set_max_width(cell_width);
                                    if let Some(cell_range) = cell {
                                        render_inline_job(
                                            app,
                                            ui,
                                            p,
                                            &events[cell_range.clone()],
                                            None,
                                            usize::from(row_index == 0),
                                            cell_width,
                                            base_url,
                                        );
                                    } else {
                                        ui.label(" ");
                                    }
                                },
                            );
                        }
                        ui.end_row();
                    }
                });
        });
    ui.add_space(6.0);
}

#[allow(clippy::too_many_arguments)]
fn render_list(
    app: &mut JigitApp,
    ui: &mut Ui,
    p: &Palette,
    events: &[Event<'_>],
    range: Range<usize>,
    start: Option<u64>,
    quote_depth: usize,
    base_url: Option<&str>,
) {
    let mut index = range.start;
    let mut number = start.unwrap_or(1);
    let marker_width = if start.is_some() { 26.0 } else { 18.0 };
    let mut first_item = true;
    while index < range.end {
        if let Event::Start(Tag::Item) = &events[index] {
            let end = matching_end(events, index);
            let marker = if start.is_some() {
                format!("{number}.")
            } else {
                "-".to_owned()
            };
            number += 1;
            if !first_item {
                ui.add_space(2.0);
            }
            first_item = false;
            let total_width = ui.available_width().max(100.0);
            let content_width = (total_width - marker_width - 4.0).max(60.0);
            ui.horizontal_top(|ui| {
                ui.spacing_mut().item_spacing.x = 0.0;
                ui.add_sized(
                    [marker_width, 21.0],
                    egui::Label::new(RichText::new(&marker).strong().color(p.brand_strong)),
                );
                ui.add_space(4.0);
                ui.vertical(|ui| {
                    ui.set_width(content_width);
                    ui.set_max_width(content_width);
                    render_range(
                        app,
                        ui,
                        p,
                        events,
                        index + 1..end,
                        quote_depth,
                        None,
                        base_url,
                        true,
                    );
                });
            });
            index = end + 1;
        } else {
            index += 1;
        }
    }
}
