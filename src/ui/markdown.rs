//! Markdown renderer for profile bios, descriptions, and READMEs.
//!
//! Block-level structure is laid out with egui containers while inline text is
//! assembled into a single [`LayoutJob`] per paragraph/cell. That keeps normal
//! text flow, word wrapping, inline code backgrounds, and links working like a
//! regular rich-text document instead of separating every token into widgets.

use super::JigitApp;
use crate::i18n::tr;
use crate::model::ForgeKind;
use crate::theme::Palette;
use crate::tr_fmt;
use egui::text::{LayoutJob, TextFormat};
use egui::{Color32, CornerRadius, FontId, Margin, RichText, Sense, Stroke, Ui};
use pulldown_cmark::{
    BlockQuoteKind, CodeBlockKind, Event, HeadingLevel, Options, Parser, Tag, TagEnd,
};
use std::ops::Range;

const BODY_SIZE: f32 = 14.0;

/// Repository context used to turn links to files in the same repository into
/// in-app navigation instead of opening a browser tab.
#[derive(Clone)]
pub struct RepoLinkContext {
    pub account_id: String,
    pub full_name: String,
    pub branch: String,
    pub web_base: String,
    pub forge: ForgeKind,
    /// Directory containing the rendered Markdown file (empty at repo root).
    pub base_dir: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RepoLinkKind {
    Auto,
    File,
    Directory,
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum LinkTarget {
    External(String),
    Repo {
        branch: String,
        path: String,
        kind: RepoLinkKind,
    },
    None,
}

impl LinkTarget {
    fn tooltip(&self) -> Option<String> {
        match self {
            Self::External(url) => Some(url.clone()),
            Self::Repo { path, kind, .. } => {
                if path.is_empty() {
                    Some("Open repository files in Jigit".to_owned())
                } else if matches!(kind, RepoLinkKind::Directory) {
                    Some(tr_fmt!("Open directory {} in Jigit", path))
                } else {
                    Some(tr_fmt!("Open {} in Jigit", path))
                }
            }
            Self::None => None,
        }
    }
}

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
    render_markdown_with_repo(app, ui, p, markdown, base_url, None);
}

/// Like [`render_markdown_with_base`], but relative and same-repository links
/// open in Jigit's file/directory viewer instead of a browser tab.
pub fn render_markdown_with_repo(
    app: &mut JigitApp,
    ui: &mut Ui,
    p: &Palette,
    markdown: &str,
    base_url: Option<&str>,
    repo: Option<&RepoLinkContext>,
) {
    let options = Options::ENABLE_TABLES
        | Options::ENABLE_STRIKETHROUGH
        | Options::ENABLE_TASKLISTS
        | Options::ENABLE_GFM
        | Options::ENABLE_FOOTNOTES;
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
        repo,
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
        tr_fmt!(
            "{}/{}",
            base.trim_end_matches('/'),
            dest.trim_start_matches("./").trim_start_matches('/')
        )
    } else {
        dest.to_owned()
    }
}

fn strip_query_and_fragment(dest: &str) -> &str {
    let dest = dest.split('#').next().unwrap_or(dest);
    dest.split('?').next().unwrap_or(dest)
}

fn normalize_repo_path(dest: &str) -> Option<String> {
    let mut segments: Vec<&str> = Vec::new();
    for segment in dest.split('/') {
        match segment {
            "" | "." => {}
            ".." => {
                segments.pop()?;
            }
            other => segments.push(other),
        }
    }
    Some(segments.join("/"))
}

fn split_branch_and_path(tail: &str, current_branch: &str) -> Option<(String, String)> {
    let tail = tail.trim_matches('/');
    if tail == current_branch {
        return Some((current_branch.to_owned(), String::new()));
    }
    let prefix = tr_fmt!("{}/", current_branch);
    if let Some(path) = tail.strip_prefix(&prefix) {
        return Some((current_branch.to_owned(), path.to_owned()));
    }
    let (branch, path) = tail.split_once('/')?;
    Some((branch.to_owned(), path.to_owned()))
}

fn parse_absolute_repo_link(dest: &str, repo: &RepoLinkContext) -> Option<LinkTarget> {
    let clean = strip_query_and_fragment(dest);
    let base = repo.web_base.trim_end_matches('/');
    let repo_prefix = tr_fmt!("{base}/{}/", repo.full_name);
    if let Some(after) = clean.strip_prefix(&repo_prefix) {
        let after = after.trim_start_matches('/');
        let (branch, path, kind) = if repo.forge == ForgeKind::GITHUB {
            let (mode, tail) = after.split_once('/')?;
            let (branch, path) = split_branch_and_path(tail, &repo.branch)?;
            let kind = match mode {
                "blob" | "raw" => RepoLinkKind::File,
                "tree" => RepoLinkKind::Directory,
                _ => return None,
            };
            (branch, path, kind)
        } else {
            let mut parts = after.splitn(4, '/');
            let mode = parts.next()?;
            if !matches!(mode, "src" | "raw") || parts.next()? != "branch" {
                return None;
            }
            let tail = parts.next()?;
            if let Some(path) = parts.next() {
                let candidate = tr_fmt!("{}/{}", tail, path);
                let (branch, path) = split_branch_and_path(&candidate, &repo.branch)?;
                let kind = if mode == "raw" {
                    RepoLinkKind::File
                } else {
                    RepoLinkKind::Auto
                };
                (branch, path, kind)
            } else {
                let (branch, path) = split_branch_and_path(tail, &repo.branch)?;
                let kind = if mode == "raw" {
                    RepoLinkKind::File
                } else {
                    RepoLinkKind::Auto
                };
                (branch, path, kind)
            }
        };
        let path = normalize_repo_path(&path).unwrap_or_default();
        return Some(LinkTarget::Repo { branch, path, kind });
    }
    if let Some(rest) = clean.strip_prefix("https://raw.githubusercontent.com/") {
        let prefix = tr_fmt!("{}/", repo.full_name);
        if let Some(after) = rest.strip_prefix(&prefix) {
            let (branch, path) = split_branch_and_path(after, &repo.branch)?;
            let path = normalize_repo_path(&path).unwrap_or_default();
            return Some(LinkTarget::Repo {
                branch,
                path,
                kind: RepoLinkKind::File,
            });
        }
    }
    None
}

fn resolve_link_target(
    dest: &str,
    base_url: Option<&str>,
    repo: Option<&RepoLinkContext>,
) -> LinkTarget {
    let dest = dest.trim();
    if dest.is_empty() || dest.starts_with('#') {
        return LinkTarget::None;
    }
    if let Some(repo) = repo {
        if let Some(target) = parse_absolute_repo_link(dest, repo) {
            return target;
        }
        let schemes = ["http://", "https://", "mailto:", "data:", "//"];
        if !schemes.iter().any(|scheme| dest.starts_with(scheme)) {
            let clean = strip_query_and_fragment(dest);
            let is_directory_hint = clean.ends_with('/');
            let relative = if let Some(rooted) = clean.strip_prefix('/') {
                rooted.to_owned()
            } else if repo.base_dir.is_empty() {
                clean.to_owned()
            } else {
                tr_fmt!("{}/{}", repo.base_dir.trim_matches('/'), clean)
            };
            if let Some(path) = normalize_repo_path(&relative) {
                return LinkTarget::Repo {
                    branch: repo.branch.clone(),
                    path,
                    kind: if is_directory_hint {
                        RepoLinkKind::Directory
                    } else {
                        RepoLinkKind::Auto
                    },
                };
            }
        }
    }
    let schemes = ["http://", "https://", "mailto:", "data:", "ftp://"];
    if schemes.iter().any(|scheme| dest.starts_with(scheme)) {
        LinkTarget::External(dest.to_owned())
    } else if let Some(url) = base_url {
        LinkTarget::External(resolve_url(dest, Some(url)))
    } else {
        LinkTarget::External(dest.to_owned())
    }
}

fn open_link_target(app: &mut JigitApp, target: &LinkTarget) {
    match target {
        LinkTarget::External(url) => {
            let _ = open::that(url);
        }
        LinkTarget::Repo { branch, path, kind } => {
            app.open_markdown_repo_link(branch, path, *kind);
        }
        LinkTarget::None => {}
    }
}

#[derive(Clone)]
struct InlineStyle {
    size: f32,
    heading: bool,
    bold: usize,
    italic: usize,
    strike: usize,
    link: Option<LinkTarget>,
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
    target: LinkTarget,
}

struct InlineImage {
    url: String,
    target: LinkTarget,
    alt: String,
    account_id: Option<String>,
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
    link: Option<&LinkTarget>,
) {
    if text.is_empty() {
        return;
    }
    let start = *char_count;
    job.append(text, 0.0, format);
    *char_count += text.chars().count();
    if let Some(target) = link
        && !matches!(target, LinkTarget::None)
    {
        if let Some(last) = links.last_mut()
            && &last.target == target
            && last.chars.end == start
        {
            last.chars.end = *char_count;
        } else {
            links.push(LinkHit {
                chars: start..*char_count,
                target: target.clone(),
            });
        }
    }
}

/// Extract `src` and `alt` from a raw HTML `<img>` tag. Other raw HTML is
/// ignored, matching most forge Markdown renderers which sanitize it.
fn parse_html_img(html: &str) -> Option<(String, String)> {
    let trimmed = html.trim();
    let lower = trimmed.to_ascii_lowercase();
    if !lower.starts_with("<img") {
        return None;
    }
    let attribute = |name: &str| -> Option<String> {
        let lower = trimmed.to_ascii_lowercase();
        let mut offset = 0usize;
        while let Some(found) = lower[offset..].find(name) {
            let start = offset + found;
            let before_ok = start == 0 || lower.as_bytes()[start - 1].is_ascii_whitespace();
            let after = trimmed[start + name.len()..].trim_start();
            if before_ok && after.starts_with('=') {
                let value = after[1..].trim_start();
                let quote = value.chars().next()?;
                if quote == '"' || quote == '\'' {
                    let rest = &value[quote.len_utf8()..];
                    let end = rest.find(quote)?;
                    return Some(rest[..end].to_owned());
                }
                let end = value
                    .find(|ch: char| ch.is_whitespace() || ch == '>')
                    .unwrap_or(value.len());
                return Some(value[..end].trim_end_matches('/').to_owned());
            }
            offset = start + name.len();
        }
        None
    };
    let src = attribute("src")?;
    let alt = attribute("alt").unwrap_or_default();
    Some((src, alt))
}

#[allow(clippy::too_many_arguments)]
fn collect_inline(
    events: &[Event<'_>],
    range: Range<usize>,
    style: &InlineStyle,
    p: &Palette,
    base_url: Option<&str>,
    repo: Option<&RepoLinkContext>,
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
                    repo,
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
                    repo,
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
                    repo,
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
                nested.link = Some(resolve_link_target(dest_url.as_ref(), base_url, repo));
                collect_inline(
                    events,
                    index + 1..end,
                    &nested,
                    p,
                    base_url,
                    repo,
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
                let target = style
                    .link
                    .clone()
                    .unwrap_or_else(|| LinkTarget::External(url.clone()));
                images.push(InlineImage {
                    url,
                    target,
                    alt: alt.trim().to_owned(),
                    account_id: repo.map(|context| context.account_id.clone()),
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
                    repo,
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
                    style.link.as_ref(),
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
                    style.link.as_ref(),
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
                    style.link.as_ref(),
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
                    style.link.as_ref(),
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
                } else if let Some((src, alt)) = parse_html_img(html) {
                    let url = resolve_url(&src, base_url);
                    let target = style
                        .link
                        .clone()
                        .unwrap_or_else(|| LinkTarget::External(url.clone()));
                    images.push(InlineImage {
                        url,
                        target,
                        alt,
                        account_id: repo.map(|context| context.account_id.clone()),
                    });
                }
                index += 1;
            }
            Event::Rule => index += 1,
            Event::FootnoteReference(label) => {
                append_text(
                    job,
                    links,
                    char_count,
                    &tr_fmt!("[{}]", label),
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
) -> Option<LinkTarget> {
    let cursor = galley.cursor_from_pos(pos - rect.min);
    let index = cursor.index.0;
    links
        .iter()
        .find(|hit| hit.chars.contains(&index))
        .map(|hit| hit.target.clone())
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
    repo: Option<&RepoLinkContext>,
) {
    render_inline_job_ex(
        app, ui, p, events, base_size, base_bold, wrap_width, base_url, repo, false,
    );
}

#[allow(clippy::too_many_arguments)]
fn render_inline_job_ex(
    app: &mut JigitApp,
    ui: &mut Ui,
    p: &Palette,
    events: &[Event<'_>],
    base_size: Option<f32>,
    base_bold: usize,
    wrap_width: f32,
    base_url: Option<&str>,
    repo: Option<&RepoLinkContext>,
    break_anywhere: bool,
) {
    let heading = base_size.is_some();
    let style = InlineStyle::new(base_size.unwrap_or(BODY_SIZE), heading, base_bold);
    let mut job = LayoutJob::default();
    job.wrap.max_width = wrap_width;
    job.wrap.break_anywhere = break_anywhere;
    let mut links = Vec::new();
    let mut images = Vec::new();
    let mut char_count = 0usize;
    collect_inline(
        events,
        0..events.len(),
        &style,
        p,
        base_url,
        repo,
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
        let hovered_target = if links.is_empty() {
            None
        } else {
            response
                .hover_pos()
                .and_then(|pos| link_at(&galley, &links, rect, pos))
        };
        let clicked = response.clicked();
        if let Some(target) = &hovered_target {
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
            if let Some(tooltip) = target.tooltip() {
                let _ = response.on_hover_text(tooltip);
            }
        }
        if clicked && let Some(target) = hovered_target {
            open_link_target(app, &target);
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
    let InlineImage {
        url,
        target,
        alt,
        account_id,
    } = image;
    let target_hint = target.tooltip().unwrap_or_else(|| url.clone());
    let url = url.clone();
    app.ensure_image_for(Some(&url), account_id.as_deref());
    if let Some(texture) = app.image_texture(Some(url.as_str())) {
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
            response.on_hover_text(target_hint)
        } else {
            response.on_hover_text(tr_fmt!("{}\n{}", alt, target_hint))
        };
        if response.clicked() {
            open_link_target(app, target);
        }
    } else {
        let loading = app.image_loading(url.as_str());
        let label = match (alt.is_empty(), loading) {
            (true, true) => "loading image…".to_owned(),
            (true, false) => "image".to_owned(),
            (false, true) => tr_fmt!("loading {}…", alt),
            (false, false) => alt.clone(),
        };
        if ui
            .add(
                egui::Button::new(RichText::new(label).small().color(p.brand_strong))
                    .fill(p.brand_soft)
                    .corner_radius(4.0),
            )
            .on_hover_text(target_hint)
            .clicked()
        {
            open_link_target(app, target);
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
    repo: Option<&RepoLinkContext>,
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
                    repo,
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
                    repo,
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
                    repo,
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
            Event::Start(Tag::CodeBlock(kind)) => {
                let end = matching_end(events, index);
                let mut code = String::new();
                for event in &events[index + 1..end] {
                    if let Event::Text(text) = event {
                        code.push_str(text);
                    }
                }
                let language = match kind {
                    CodeBlockKind::Fenced(info) => {
                        super::highlight::language_from_info(info.as_ref())
                    }
                    CodeBlockKind::Indented => "plain",
                };
                ui.add_space(6.0);
                egui::Frame::default()
                    .fill(p.field_bg)
                    .stroke(Stroke::new(1.0, p.border))
                    .corner_radius(10.0)
                    .inner_margin(Margin::symmetric(14, 12))
                    .show(ui, |ui| {
                        ui.set_max_width(ui.available_width());
                        let theme = app.config.theme;
                        let job =
                            app.highlight_cache
                                .code(p, theme, language, code.trim_end(), 13.0);
                        ui.add(egui::Label::new(job).selectable(true).wrap());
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
                    repo,
                );
                ui.add_space(2.0);
                index = end + 1;
            }
            Event::Start(Tag::BlockQuote(kind)) => {
                let end = matching_end(events, index);
                let alert = match kind {
                    Some(BlockQuoteKind::Note) => {
                        Some(("Note", p.brand_soft, p.brand_strong, p.brand))
                    }
                    Some(BlockQuoteKind::Tip) => {
                        Some(("Tip", p.success_soft, p.success, p.success))
                    }
                    Some(BlockQuoteKind::Important) => {
                        Some(("Important", p.gold_soft, p.warning, p.warning))
                    }
                    Some(BlockQuoteKind::Warning) => {
                        Some(("Warning", p.gold_soft, p.warning, p.warning))
                    }
                    Some(BlockQuoteKind::Caution) => {
                        Some(("Caution", p.danger_soft, p.danger, p.danger))
                    }
                    None => None,
                };
                if let Some((label, fill, text_color, border)) = alert {
                    egui::Frame::default()
                        .fill(fill)
                        .stroke(Stroke::new(1.5, border))
                        .corner_radius(8.0)
                        .inner_margin(Margin::symmetric(12, 8))
                        .show(ui, |ui| {
                            ui.label(RichText::new(label).strong().small().color(text_color));
                            ui.add_space(2.0);
                            render_range(
                                app,
                                ui,
                                p,
                                events,
                                index + 1..end,
                                quote_depth + 1,
                                base_size,
                                base_url,
                                repo,
                                compact,
                            );
                        });
                } else {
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
                                repo,
                                compact,
                            );
                        });
                }
                index = end + 1;
            }
            Event::Start(Tag::Table(_)) => {
                let end = matching_end(events, index);
                render_table(app, ui, p, events, index + 1..end, base_url, repo);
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
                    repo,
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
                    repo,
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
    repo: Option<&RepoLinkContext>,
) {
    let rows = collect_table_rows(events, range);
    if rows.is_empty() {
        return;
    }
    let columns = rows.iter().map(Vec::len).max().unwrap_or(1).max(1);
    let spacing = 12.0_f32;
    let outer_width = ui.available_width().max(120.0);
    let inner_width = (outer_width - 24.0).max(80.0);
    let cell_width = ((inner_width - spacing * (columns.saturating_sub(1)) as f32)
        / columns as f32)
        .clamp(64.0, 420.0);
    let total_width = columns as f32 * cell_width + spacing * (columns.saturating_sub(1)) as f32;
    let table_id = ui.next_auto_id();
    ui.add_space(6.0);
    egui::Frame::default()
        .fill(p.panel)
        .stroke(Stroke::new(1.0, p.border))
        .corner_radius(8.0)
        .inner_margin(Margin::symmetric(12, 8))
        .show(ui, |ui| {
            ui.set_max_width(inner_width);
            if total_width > inner_width + 0.5 {
                egui::ScrollArea::horizontal()
                    .id_salt(("markdown_table_scroll", table_id))
                    .show(ui, |ui| {
                        render_table_grid(
                            app, ui, p, events, &rows, columns, cell_width, spacing, base_url,
                            repo, table_id,
                        );
                    });
            } else {
                render_table_grid(
                    app, ui, p, events, &rows, columns, cell_width, spacing, base_url, repo,
                    table_id,
                );
            }
        });
    ui.add_space(6.0);
}

#[allow(clippy::too_many_arguments)]
fn render_table_grid(
    app: &mut JigitApp,
    ui: &mut Ui,
    p: &Palette,
    events: &[Event<'_>],
    rows: &[Vec<Range<usize>>],
    columns: usize,
    cell_width: f32,
    spacing: f32,
    base_url: Option<&str>,
    repo: Option<&RepoLinkContext>,
    table_id: egui::Id,
) {
    egui::Grid::new(table_id)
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
                                render_inline_job_ex(
                                    app,
                                    ui,
                                    p,
                                    &events[cell_range.clone()],
                                    None,
                                    usize::from(row_index == 0),
                                    cell_width,
                                    base_url,
                                    repo,
                                    true,
                                );
                            } else {
                                ui.label(tr(" "));
                            }
                        },
                    );
                }
                ui.end_row();
            }
        });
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
    repo: Option<&RepoLinkContext>,
) {
    let mut index = range.start;
    let mut number = start.unwrap_or(1);
    let marker_width = if start.is_some() { 26.0 } else { 18.0 };
    let mut first_item = true;
    while index < range.end {
        if let Event::Start(Tag::Item) = &events[index] {
            let end = matching_end(events, index);
            let marker = if start.is_some() {
                tr_fmt!("{}.", number)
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
                        repo,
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_html_img_tags() {
        assert_eq!(
            parse_html_img("<img src=\"https://example.test/a.png\" alt=\"Logo\" />"),
            Some(("https://example.test/a.png".to_owned(), "Logo".to_owned()))
        );
        assert_eq!(
            parse_html_img("<img alt='X' src='pic.svg'>"),
            Some(("pic.svg".to_owned(), "X".to_owned()))
        );
        assert_eq!(parse_html_img("<span>hi</span>"), None);
    }

    fn repo_context() -> RepoLinkContext {
        RepoLinkContext {
            account_id: "github:github.com:test".into(),
            full_name: "acme/relay".into(),
            branch: "main".into(),
            web_base: "https://github.com".into(),
            forge: ForgeKind::GITHUB.into(),
            base_dir: String::new(),
        }
    }

    #[test]
    fn resolves_relative_and_same_repo_links() {
        let repo = repo_context();
        let link = resolve_link_target("docs/guide.md#install", None, Some(&repo));
        assert_eq!(
            link,
            LinkTarget::Repo {
                branch: "main".into(),
                path: "docs/guide.md".into(),
                kind: RepoLinkKind::Auto,
            }
        );
        let link = resolve_link_target(
            "https://github.com/acme/relay/blob/main/src/main.rs#L10",
            None,
            Some(&repo),
        );
        assert_eq!(
            link,
            LinkTarget::Repo {
                branch: "main".into(),
                path: "src/main.rs".into(),
                kind: RepoLinkKind::File,
            }
        );
        let link = resolve_link_target(
            "https://github.com/acme/relay/tree/main/docs",
            None,
            Some(&repo),
        );
        assert_eq!(
            link,
            LinkTarget::Repo {
                branch: "main".into(),
                path: "docs".into(),
                kind: RepoLinkKind::Directory,
            }
        );
        let link = resolve_link_target("https://example.com/page", None, Some(&repo));
        assert_eq!(
            link,
            LinkTarget::External("https://example.com/page".into())
        );
        assert_eq!(
            resolve_link_target("#section", None, Some(&repo)),
            LinkTarget::None
        );
    }

    #[test]
    fn resolves_nested_markdown_and_codeberg_links() {
        let repo = RepoLinkContext {
            account_id: "github:github.com:test".into(),
            full_name: "acme/relay".into(),
            branch: "main".into(),
            web_base: "https://codeberg.org".into(),
            forge: ForgeKind::CODEBERG.into(),
            base_dir: "docs".into(),
        };
        assert_eq!(
            resolve_link_target("guide.md", None, Some(&repo)),
            LinkTarget::Repo {
                branch: "main".into(),
                path: "docs/guide.md".into(),
                kind: RepoLinkKind::Auto,
            }
        );
        assert_eq!(
            resolve_link_target("../src/lib.rs", None, Some(&repo)),
            LinkTarget::Repo {
                branch: "main".into(),
                path: "src/lib.rs".into(),
                kind: RepoLinkKind::Auto,
            }
        );
        assert_eq!(
            resolve_link_target(
                "https://codeberg.org/acme/relay/src/branch/main/src/lib.rs",
                None,
                Some(&repo)
            ),
            LinkTarget::Repo {
                branch: "main".into(),
                path: "src/lib.rs".into(),
                kind: RepoLinkKind::Auto,
            }
        );
        assert_eq!(
            resolve_link_target(
                "https://raw.githubusercontent.com/acme/relay/main/LICENSE",
                None,
                Some(&repo_context())
            ),
            LinkTarget::Repo {
                branch: "main".into(),
                path: "LICENSE".into(),
                kind: RepoLinkKind::File,
            }
        );
    }
}
