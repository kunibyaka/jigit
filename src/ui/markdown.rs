//! Small Markdown renderer for profile bios, descriptions, and READMEs.

use super::JigitApp;
use crate::theme::Palette;
use egui::{RichText, Ui};
use pulldown_cmark::{Event, HeadingLevel, Parser, Tag};
use std::ops::Range;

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
    let events: Vec<Event<'_>> = Parser::new(markdown).collect();
    render_range(app, ui, p, &events, 0..events.len(), 0, None, base_url);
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

fn chunk_long(word: &str, max_chars: usize) -> Vec<String> {
    if word.chars().count() <= max_chars {
        vec![word.to_owned()]
    } else {
        let chars: Vec<char> = word.chars().collect();
        chars
            .chunks(max_chars)
            .map(|chunk| chunk.iter().collect())
            .collect()
    }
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
) {
    let mut index = range.start;
    while index < range.end {
        match &events[index] {
            Event::Start(Tag::Paragraph) => {
                let end = matching_end(events, index);
                ui.add_space(4.0);
                if quote_depth > 0 {
                    ui.horizontal(|ui| {
                        let bar = egui::Rect::from_min_size(
                            ui.cursor().left_top(),
                            egui::vec2(3.0, 18.0),
                        );
                        ui.painter().rect_filled(bar, 1.0, p.brand);
                        ui.add_space(7.0);
                        ui.vertical(|ui| {
                            render_inline(
                                app,
                                ui,
                                p,
                                &events[index + 1..end],
                                base_size,
                                quote_depth,
                                base_url,
                            );
                        });
                    });
                } else {
                    render_inline(
                        app,
                        ui,
                        p,
                        &events[index + 1..end],
                        base_size,
                        quote_depth,
                        base_url,
                    );
                }
                index = end + 1;
            }
            Event::Start(Tag::Heading { level, .. }) => {
                let end = matching_end(events, index);
                let size = match level {
                    HeadingLevel::H1 => 24.0,
                    HeadingLevel::H2 => 20.0,
                    HeadingLevel::H3 => 17.0,
                    _ => 15.0,
                };
                ui.add_space(if matches!(level, HeadingLevel::H1) {
                    10.0
                } else {
                    7.0
                });
                render_inline(
                    app,
                    ui,
                    p,
                    &events[index + 1..end],
                    Some(size),
                    quote_depth,
                    base_url,
                );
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
                ui.add_space(4.0);
                egui::Frame::default()
                    .fill(p.canvas)
                    .stroke(egui::Stroke::new(1.0, p.border))
                    .corner_radius(5.0)
                    .inner_margin(egui::Margin::symmetric(10, 8))
                    .show(ui, |ui| {
                        ui.set_max_width(ui.available_width());
                        ui.add(
                            egui::Label::new(
                                RichText::new(code.trim_end()).monospace().color(p.text),
                            )
                            .wrap(),
                        );
                    });
                ui.add_space(4.0);
                index = end + 1;
            }
            Event::Start(Tag::List(start)) => {
                let end = matching_end(events, index);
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
                index = end + 1;
            }
            Event::Start(Tag::BlockQuote(_)) => {
                let end = matching_end(events, index);
                render_range(
                    app,
                    ui,
                    p,
                    events,
                    index + 1..end,
                    quote_depth + 1,
                    base_size,
                    base_url,
                );
                index = end + 1;
            }
            Event::Rule => {
                ui.add_space(4.0);
                ui.separator();
                ui.add_space(4.0);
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
                );
                index = end + 1;
            }
            Event::Text(text) | Event::Code(text) => {
                let text = text.trim();
                if !text.is_empty() {
                    ui.label(
                        RichText::new(text)
                            .size(base_size.unwrap_or(14.0))
                            .color(p.text),
                    );
                }
                index += 1;
            }
            Event::End(_) => index += 1,
            _ => index += 1,
        }
    }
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
    while index < range.end {
        if let Event::Start(Tag::Item) = &events[index] {
            let end = matching_end(events, index);
            let marker = if start.is_some() {
                format!("{number}.")
            } else {
                "-".to_owned()
            };
            number += 1;
            ui.horizontal_top(|ui| {
                ui.label(RichText::new(marker).strong().color(p.brand_strong));
                ui.vertical(|ui| {
                    ui.set_max_width(ui.available_width());
                    render_range(
                        app,
                        ui,
                        p,
                        events,
                        index + 1..end,
                        quote_depth,
                        None,
                        base_url,
                    );
                });
            });
            index = end + 1;
        } else {
            index += 1;
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn render_inline(
    app: &mut JigitApp,
    ui: &mut Ui,
    p: &Palette,
    events: &[Event<'_>],
    base_size: Option<f32>,
    quote_depth: usize,
    base_url: Option<&str>,
) {
    let mut bold = 0usize;
    let mut italic = 0usize;
    let mut strike = 0usize;
    let mut link: Option<String> = None;
    ui.horizontal_wrapped(|ui| {
        let available = ui.available_width();
        ui.set_max_width(available);
        ui.spacing_mut().item_spacing = egui::vec2(4.0, 3.0);
        let mut index = 0;
        while index < events.len() {
            match &events[index] {
                Event::Start(Tag::Strong) => {
                    bold += 1;
                    index += 1;
                }
                Event::End(pulldown_cmark::TagEnd::Strong) => {
                    bold = bold.saturating_sub(1);
                    index += 1;
                }
                Event::Start(Tag::Emphasis) => {
                    italic += 1;
                    index += 1;
                }
                Event::End(pulldown_cmark::TagEnd::Emphasis) => {
                    italic = italic.saturating_sub(1);
                    index += 1;
                }
                Event::Start(Tag::Strikethrough) => {
                    strike += 1;
                    index += 1;
                }
                Event::End(pulldown_cmark::TagEnd::Strikethrough) => {
                    strike = strike.saturating_sub(1);
                    index += 1;
                }
                Event::Start(Tag::Link { dest_url, .. }) => {
                    link = Some(dest_url.to_string());
                    index += 1;
                }
                Event::End(pulldown_cmark::TagEnd::Link) => {
                    link = None;
                    index += 1;
                }
                Event::Start(Tag::Image { dest_url, .. }) => {
                    let end = matching_end(events, index);
                    let mut alt = String::new();
                    for event in &events[index + 1..end] {
                        if let Event::Text(text) | Event::Code(text) = event {
                            alt.push_str(text);
                        }
                    }
                    let alt = alt.trim().to_owned();
                    let image_url = resolve_url(dest_url.as_ref(), base_url);
                    let target = link.clone().unwrap_or_else(|| image_url.clone());
                    app.ensure_image(Some(&image_url));
                    if let Some(texture) = app.image_texture(Some(&image_url)) {
                        let natural = texture.resolution_vec2();
                        let max_width = (ui.available_width() - 16.0).max(80.0);
                        let max_height = 480.0;
                        let scale = (max_width / natural.x.max(1.0))
                            .min(max_height / natural.y.max(1.0))
                            .min(1.0);
                        let size =
                            egui::vec2((natural.x * scale).max(1.0), (natural.y * scale).max(1.0));
                        let response = ui.add(
                            egui::Image::new((texture.id(), size))
                                .corner_radius(4.0)
                                .sense(egui::Sense::click()),
                        );
                        let response = if alt.is_empty() {
                            response.on_hover_text(target.clone())
                        } else {
                            response.on_hover_text(format!("{alt}\n{target}"))
                        };
                        if response.clicked() {
                            let _ = open::that(&target);
                        }
                    } else {
                        let loading = app.image_loading(&image_url);
                        let label = match (alt.is_empty(), loading) {
                            (true, true) => "loading image…".to_owned(),
                            (true, false) => "image".to_owned(),
                            (false, true) => format!("loading {alt}…"),
                            (false, false) => alt,
                        };
                        if ui
                            .add(
                                egui::Button::new(
                                    RichText::new(label).small().color(p.brand_strong),
                                )
                                .fill(p.brand_soft)
                                .corner_radius(4.0),
                            )
                            .on_hover_text(target.clone())
                            .clicked()
                        {
                            let _ = open::that(&target);
                        }
                    }
                    index = end + 1;
                }
                Event::Text(text) => {
                    let words: Vec<String> = text
                        .split_whitespace()
                        .flat_map(|word| chunk_long(word, 28))
                        .collect();
                    for (word_index, word) in words.iter().enumerate() {
                        if word_index > 0 {
                            ui.add_space(1.0);
                        }
                        let mut rich = RichText::new(word.clone())
                            .color(p.text)
                            .size(base_size.unwrap_or(14.0));
                        if base_size.is_some() {
                            rich = rich.strong();
                        }
                        if bold > 0 {
                            rich = rich.strong();
                        }
                        if italic > 0 {
                            rich = rich.italics();
                        }
                        if strike > 0 {
                            rich = rich.strikethrough();
                        }
                        if let Some(url) = &link {
                            if ui
                                .add(egui::Link::new(rich.color(p.brand_strong)))
                                .on_hover_text(url)
                                .clicked()
                            {
                                let _ = open::that(url);
                            }
                        } else {
                            ui.label(rich);
                        }
                    }
                    index += 1;
                }
                Event::Code(code) => {
                    for chunk in code
                        .split_whitespace()
                        .flat_map(|word| chunk_long(word, 24))
                    {
                        ui.label(
                            RichText::new(chunk)
                                .monospace()
                                .color(p.text)
                                .background_color(p.canvas)
                                .size(base_size.unwrap_or(14.0) - 1.0),
                        );
                    }
                    index += 1;
                }
                Event::SoftBreak | Event::HardBreak => {
                    ui.add_space(2.0);
                    index += 1;
                }
                Event::Html(html) | Event::InlineHtml(html) => {
                    let text = html.trim();
                    if !text.is_empty() && quote_depth == 0 {
                        ui.label(RichText::new(text).small().color(p.muted));
                    }
                    index += 1;
                }
                _ => index += 1,
            }
        }
    });
}
