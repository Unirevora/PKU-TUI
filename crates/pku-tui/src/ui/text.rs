use super::layout;
use crate::{
    app::{App, View},
    data::DataSource,
    domain::Attachment,
    theme::Theme,
};
use crossterm::event::{KeyModifiers, MouseButton, MouseEvent, MouseEventKind};
use ratatui::{Frame, layout::Rect, style::Modifier, text::Line};
use std::ops::Range;
use unicode_segmentation::UnicodeSegmentation;

struct FileLink {
    name: Range<usize>,
    url: Option<url::Url>,
    button: Rect,
}

fn download_label(width: u16) -> &'static str {
    if width >= 23 { " ↓ 下载 " } else { " ↓ " }
}

#[derive(Default)]
pub(crate) struct TextPane {
    text: String,
    links: Vec<Range<usize>>,
    files: Vec<FileLink>,
    rows: Vec<Range<usize>>,
    cells: Vec<Vec<Range<usize>>>,
    area: Rect,
    anchor: Option<Range<usize>>,
    selected: Option<Range<usize>>,
}

// Cache only line boundaries. A long document needs a character-to-cell map
// for the viewport, not for every page above and below it.
fn wrapped_rows(text: &str, width: u16) -> Vec<Range<usize>> {
    let mut rows = Vec::new();
    let mut start = 0;
    let mut space = width;
    let mut prev = None;
    for (i, grapheme) in text.grapheme_indices(true) {
        if grapheme.ends_with('\n') {
            rows.push(start..i);
            start = i + grapheme.len();
            space = width;
            prev = None;
            continue;
        }
        let cells = layout::text_width(grapheme);
        if cells > width {
            continue;
        }
        if space < cells {
            // Keep a closing mark with its preceding character and an opening mark with the next.
            let split = prev.filter(|&(pos, n, opening)| {
                pos > start
                    && n + cells <= width
                    && (opening || "，。；：、！？」』）》】".contains(grapheme))
            });
            let (at, used, _) = split.unwrap_or((i, 0, false));
            rows.push(start..at);
            start = at;
            space = width - used;
        }
        prev = Some((i, cells, "「『（《【".contains(grapheme)));
        space -= cells;
    }
    rows.push(start..text.len());
    rows
}

fn web_url(text: &str) -> Option<url::Url> {
    let url = url::Url::parse(text).ok()?;
    (matches!(url.scheme(), "http" | "https")
        && url.host_str().is_some()
        && url.username().is_empty()
        && url.password().is_none())
    .then_some(url)
}

fn links(text: &str) -> Vec<Range<usize>> {
    let mut finder = linkify::LinkFinder::new();
    finder.kinds(&[linkify::LinkKind::Url]);
    finder
        .links(text)
        .filter_map(|link| {
            let raw = link
                .as_str()
                .split([
                    '，', '。', '；', '！', '、', '」', '】', '）', '”', '《', '》',
                ])
                .next()?;
            web_url(raw)?;
            Some(link.start()..link.start() + raw.len())
        })
        .collect()
}

impl TextPane {
    pub fn render(
        &mut self,
        frame: &mut Frame,
        lines: &[Line<'_>],
        (attachments, cursor): (&[Attachment], Option<usize>),
        area: Rect,
        scroll: u16,
        theme: &Theme,
    ) -> (usize, u16, u16) {
        let mut text = String::new();
        let mut spans = Vec::new();
        for (i, line) in lines.iter().enumerate() {
            if i > 0 {
                text.push('\n');
            }
            for span in &line.spans {
                text.push_str(&span.content);
                spans.push((text.len(), line.style.patch(span.style)));
            }
        }
        // Identical names can point to different files after a course or item change.
        let file_count_changed = self.files.len() != attachments.len();
        self.files.clear();
        let mut body_end = text.len();
        if !attachments.is_empty() {
            text.push_str(&format!("\n\n附件  {}", attachments.len()));
            body_end = text.len();
            spans.push((body_end, theme.title_style()));
            for (index, file) in attachments.iter().enumerate() {
                text.push_str(if index == 0 { "\n" } else { "\n\n" });
                // On narrow screens the suffix in the filename already gives the format.
                if area.width >= 32 {
                    let ext = file
                        .name
                        .rsplit_once('.')
                        .map(|(_, ext)| ext)
                        .filter(|s| {
                            !s.is_empty()
                                && s.len() <= 5
                                && s.bytes().all(|c| c.is_ascii_alphanumeric())
                        })
                        .map(str::to_ascii_uppercase)
                        .unwrap_or_else(|| "FILE".into());
                    text.push_str(&format!("{ext:<5}  "));
                    spans.push((text.len(), theme.muted_style()));
                }
                let start = text.len();
                text.push_str(&file.name);
                spans.push((text.len(), theme.accent_soft_style()));
                self.files.push(FileLink {
                    name: start..text.len(),
                    url: web_url(&file.url),
                    button: Rect::default(),
                });
            }
        }
        let changed = text != self.text;
        if changed {
            self.selected = None;
            self.anchor = None;
            self.links = links(&text);
            self.text = text;
        }
        // Only file rows surrender a column to the download action. Keep the
        // button and its shortcut out of the selectable document and URL ranges.
        let button_width = layout::text_width(download_label(area.width));
        if changed || file_count_changed || self.area.width != area.width || self.rows.is_empty() {
            self.rows = wrapped_rows(&self.text[..body_end], area.width);
            if !self.files.is_empty() {
                let start = body_end + 1;
                let width = area.width.saturating_sub(button_width + 1).max(1);
                self.rows.extend(
                    wrapped_rows(&self.text[start..], width)
                        .into_iter()
                        .map(|r| r.start + start..r.end + start),
                );
            }
        }
        self.area = area;
        // Byte offsets keep soft wraps out of copied text and map both cells of a wide glyph.
        let count = self.rows.len();
        let max = count
            .saturating_sub(area.height as usize)
            .min(u16::MAX as usize) as u16;
        // Keep the original reading offset intact when temporarily focusing an
        // attachment. If its name wraps, fit the entire name whenever possible.
        let active_name = cursor
            .and_then(|i| self.files.get(i))
            .map(|file| &file.name);
        let mut offset = scroll.min(max) as usize;
        if let Some(name) = active_name {
            let first = self.rows.partition_point(|row| row.end < name.start);
            let last = self.rows.partition_point(|row| row.end < name.end);
            let earliest = (last + 1).saturating_sub(area.height as usize).min(first);
            offset = offset.clamp(earliest, first).min(max as usize);
        }
        let visible = offset..offset + area.height as usize;
        self.cells.clear();
        for (y, row) in self
            .rows
            .iter()
            .skip(visible.start)
            .take(area.height as usize)
            .enumerate()
        {
            let mut cells = Vec::with_capacity(area.width as usize);
            for (offset, glyph) in self.text[row.clone()].grapheme_indices(true) {
                let width = layout::text_width(glyph);
                if width == 0 || width > area.width {
                    continue;
                }
                let i = row.start + offset;
                let range = i..i + glyph.len();
                let mut style = theme
                    .foreground_style()
                    .patch(spans[spans.partition_point(|(end, _)| *end <= i)].1);
                if self
                    .file_at(i)
                    .map_or_else(|| self.link_at(i).is_some(), Option::is_some)
                {
                    style = style
                        .patch(theme.accent_style())
                        .add_modifier(Modifier::UNDERLINED);
                }
                if active_name.is_some_and(|name| name.contains(&i)) {
                    style = style.patch(theme.selected_style());
                }
                if self.selected.as_ref().is_some_and(|r| r.contains(&i)) {
                    style = style.add_modifier(Modifier::REVERSED);
                }
                frame.buffer_mut().set_string(
                    area.x + cells.len() as u16,
                    area.y + y as u16,
                    glyph,
                    style,
                );
                cells.extend(std::iter::repeat_n(range, width as usize));
            }
            self.cells.push(cells);
        }
        if !self.files.is_empty() && area.width > button_width {
            self.render_file_buttons(frame, cursor, visible, body_end, theme);
        }
        (count, max, offset as u16)
    }

    fn render_file_buttons(
        &mut self,
        frame: &mut Frame,
        cursor: Option<usize>,
        visible: Range<usize>,
        heading_end: usize,
        theme: &Theme,
    ) {
        let area = self.area;
        let header = self.rows.partition_point(|row| row.end < heading_end);
        if visible.contains(&header) {
            let hint = if cursor.is_some() {
                "↑↓ 切换"
            } else {
                "a 选择"
            };
            let x = layout::text_width(&self.text[self.rows[header].clone()]) + 3;
            if x + layout::text_width(hint) <= area.width {
                frame.buffer_mut().set_string(
                    area.x + x,
                    area.y + (header - visible.start) as u16,
                    hint,
                    theme.muted_style(),
                );
            }
        }
        let label = download_label(area.width);
        let width = layout::text_width(label);
        for (index, file) in self.files.iter_mut().enumerate() {
            let row = self.rows.partition_point(|row| row.end < file.name.start);
            if !visible.contains(&row) {
                continue;
            }
            let y = area.y + (row - visible.start) as u16;
            file.button = Rect::new(area.right() - width, y, width, 1);
            let style = if cursor == Some(index) {
                theme.active_tab_style()
            } else {
                theme.button_style()
            };
            frame
                .buffer_mut()
                .set_string(file.button.x, y, label, style);
        }
    }

    pub(super) fn has_visible_files(&self) -> bool {
        self.files.iter().any(|file| !file.button.is_empty())
    }

    pub(super) fn download_at(&self, x: u16, y: u16, attachments: &[Attachment]) -> Option<usize> {
        let (index, link) = self
            .files
            .iter()
            .enumerate()
            .find(|(_, file)| layout::contains(file.button, x, y))?;
        // A refresh or key event may have replaced this row since the last paint.
        let file = attachments.get(index)?;
        (self.text[link.name.clone()] == file.name && link.url == web_url(&file.url))
            .then_some(index)
    }

    fn hit(&self, x: u16, y: u16, clamp: bool) -> Option<Range<usize>> {
        if self.area.is_empty() {
            return None;
        }
        if !clamp && !layout::contains(self.area, x, y) {
            return None;
        }
        let row = y.saturating_sub(self.area.y) as usize;
        let col = x.saturating_sub(self.area.x) as usize;
        if !clamp {
            return self.cells.get(row)?.get(col).cloned();
        }
        let row = row.min(self.cells.len().checked_sub(1)?);
        self.cells[row]
            .get(col)
            .or_else(|| self.cells[..=row].iter().rev().find_map(|r| r.last()))
            .cloned()
    }

    fn link_at(&self, pos: usize) -> Option<&Range<usize>> {
        self.links
            .get(self.links.partition_point(|r| r.end <= pos))
            .filter(|r| r.contains(&pos))
    }
    fn file_at(&self, pos: usize) -> Option<&Option<url::Url>> {
        self.files
            .get(self.files.partition_point(|file| file.name.end <= pos))
            .filter(|file| file.name.contains(&pos))
            .map(|file| &file.url)
    }
    fn url_at(&self, pos: usize) -> Option<url::Url> {
        if let Some(url) = self.file_at(pos) {
            return url.clone();
        }
        self.link_at(pos)
            .and_then(|r| web_url(&self.text[r.clone()]))
    }
    fn extend(&mut self, range: Range<usize>) {
        if let Some(start) = &self.anchor {
            self.selected = Some(start.start.min(range.start)..start.end.max(range.end));
        }
    }
    pub fn selection(&self) -> Option<String> {
        self.selected
            .as_ref()
            .map(|r| self.text[r.clone()].to_owned())
    }
}

pub fn copy<D: DataSource>(app: &mut App<D>, text: String) {
    if text.is_empty() {
        app.push_status("没有可复制的正文");
        return;
    }
    let result = arboard::Clipboard::new().and_then(|mut clip| clip.set_text(text));
    match result {
        Ok(()) => app.push_status("已复制到剪贴板"),
        Err(err) => app.push_status(format!("复制失败：{err}")),
    }
}

pub fn copy_body<D: DataSource>(app: &mut App<D>) {
    let i = app.selected_index();
    let body = match app.view() {
        View::Announcements => app
            .visible_announcements()
            .get(i)
            .map(|r| r.body.join("\n")),
        View::Assignments => app.visible_assignments().get(i).map(|r| {
            if let Some(grade) = &r.grade
                && r.body.is_empty()
            {
                format!(
                    "{} · {}\n{}",
                    app.course_name(&r.course_id),
                    r.title,
                    grade.label()
                )
            } else {
                r.body.join("\n")
            }
        }),
        View::CourseContent => app
            .visible_contents()
            .get(i)
            .and_then(|r| r.summary.clone()),
        _ => None,
    }
    .unwrap_or_else(|| app.text_pane.borrow().text.clone());
    copy(app, body);
}

pub fn mouse<D: DataSource>(app: &mut App<D>, event: MouseEvent) -> bool {
    let mut pane = app.text_pane.borrow_mut();
    let (x, y) = (event.column, event.row);
    match event.kind {
        MouseEventKind::Down(MouseButton::Left) => {
            pane.selected = None;
            pane.anchor = pane.hit(x, y, false);
            if event.modifiers.contains(KeyModifiers::CONTROL)
                && let Some(url) = pane.anchor.take().and_then(|r| pane.url_at(r.start))
            {
                drop(pane);
                if let Err(err) = open::that_detached(url.as_str()) {
                    app.push_status(format!("打开链接失败：{err}"));
                }
                return true;
            }
            false
        }
        MouseEventKind::Drag(MouseButton::Left) if pane.anchor.is_some() => {
            if let Some(range) = pane.hit(x, y, true) {
                pane.extend(range);
            }
            true
        }
        MouseEventKind::Up(MouseButton::Left) if pane.anchor.is_some() => {
            if let Some(range) = pane.hit(x, y, true)
                && (pane.selected.is_some() || pane.anchor.as_ref() != Some(&range))
            {
                pane.extend(range);
            }
            pane.anchor = None;
            let selected = pane.selection();
            drop(pane);
            if let Some(text) = selected {
                copy(app, text);
            }
            true
        }
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{app::App, data::MockDataSource};
    use ratatui::{Terminal, backend::TestBackend};

    #[test]
    fn wrapping_keeps_combining_marks_and_empty_lines() {
        let text = "你e\u{301}好\r\n\nabc\n";
        let parts: Vec<_> = wrapped_rows(text, 3)
            .into_iter()
            .map(|r| &text[r])
            .collect();
        assert_eq!(parts, ["你e\u{301}", "好", "", "abc", ""]);
    }

    #[test]
    fn chinese_punctuation_stays_with_its_neighbour() {
        for (text, expected) in [
            ("山水，湖光", vec!["山", "水，", "湖光"]),
            ("看「燕园」", vec!["看", "「燕", "园」"]),
        ] {
            assert_eq!(
                wrapped_rows(text, 4)
                    .iter()
                    .map(|r| &text[r.clone()])
                    .collect::<Vec<_>>(),
                expected
            );
        }
    }

    #[test]
    fn named_attachment_keeps_its_link_on_wrap_and_reloads_when_only_the_url_changes() {
        let mut pane = TextPane::default();
        let theme = crate::theme::Theme::dark();
        let mut terminal = Terminal::new(TestBackend::new(14, 7)).unwrap();
        for target in [
            "https://example.org/a",
            "https://example.org/b",
            "javascript:alert(1)",
        ] {
            let file = Attachment {
                name: "期末考试说明.pdf".into(),
                url: target.into(),
            };
            terminal
                .draw(|f| {
                    pane.render(
                        f,
                        &[Line::from("正文")],
                        (&[file], None),
                        f.area(),
                        0,
                        &theme,
                    );
                })
                .unwrap();
            assert!(!pane.text.contains(target));
            assert_eq!(
                pane.url_at(pane.hit(7, 3, false).unwrap().start),
                web_url(target)
            );
            assert_eq!(
                pane.url_at(pane.hit(1, 4, false).unwrap().start),
                web_url(target)
            );
            assert_eq!(
                pane.url_at(pane.hit(0, 3, false).unwrap().start),
                web_url(target)
            );
            assert!(pane.hit(12, 3, false).is_none());
            assert!(!pane.text.contains('↓'));
        }
    }

    #[test]
    fn wrapped_link_maps_every_cell_and_copy_keeps_original_lines() {
        let app = App::<MockDataSource>::new();
        let mut terminal = Terminal::new(TestBackend::new(14, 6)).unwrap();
        let mut pane = TextPane::default();
        let url = "https://example.org/a?b=1&c=2";
        let text = format!("中文 （{url}）。");
        let lines = [Line::from(text.clone()), Line::from("下一行")];
        let mut draw = |offset, pane: &mut TextPane| {
            terminal
                .draw(|f| {
                    pane.render(
                        f,
                        &lines,
                        (&[], None),
                        Rect::new(0, 0, 14, 3),
                        offset,
                        &app.theme(),
                    );
                })
                .unwrap();
            assert!(
                terminal.backend().buffer()[(1, 1)]
                    .modifier
                    .contains(Modifier::UNDERLINED)
            );
        };
        draw(0, &mut pane);
        assert_eq!(pane.hit(0, 0, false), pane.hit(1, 0, false));
        pane.anchor = pane.hit(0, 0, false);
        assert_eq!(
            pane.url_at(pane.hit(1, 1, false).unwrap().start)
                .unwrap()
                .as_str(),
            url
        );
        draw(1, &mut pane);
        assert_eq!(
            pane.url_at(pane.hit(1, 0, false).unwrap().start)
                .unwrap()
                .as_str(),
            url
        );
        pane.extend(pane.hit(5, 2, false).unwrap());
        assert_eq!(pane.selection().unwrap(), format!("{text}\n下一行"));
        assert!(web_url("file:///c:/test").is_none());
        assert!(web_url("javascript:alert(1)").is_none());
    }
}
