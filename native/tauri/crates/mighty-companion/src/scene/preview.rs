//! The second panel uses the same native text and hit testing as progress and questions. Only its body scrolls.
//! Rows outside the viewport cost no text layout. The back and close buttons stay fixed on a small display.

use super::{INSET, Painter, PetBitmap, PetItem, PetPoint, PetRect, PlanBox, Token, paint};
use crate::preview::{self, Page, Preview, Quota};
use mighty_run::strings::{get, get_with};

pub(super) const CLOSE: f64 = 21.0;
pub(super) const HEADER: f64 = 27.0;
const TASK_ROW: f64 = 39.0;

fn label(key: &str) -> String {
    get(&format!("companion.preview.{key}"))
}

fn count(key: &str, n: usize) -> String {
    get_with(&format!("companion.preview.{key}"), &[("count", &n.to_string())])
}

fn today_label(models: usize) -> String {
    match models {
        0 => label("todayOnly"),
        1 => label("todayOne"),
        n => count("today", n),
    }
}

fn part(area: PetRect, start: f64, width: f64) -> PetRect {
    PetRect::new(area.x + start, area.y, width.max(1.0), area.height)
}

fn bar(area: PetRect, top: f64, height: f64) -> PetRect {
    PetRect::new(area.x, area.y + top, area.width, height)
}

fn columns(area: PetRect) -> [PetRect; 2] {
    let half = (area.width - 16.0) / 2.0;
    [part(area, 0.0, half), part(area, half + 16.0, half)]
}

impl Painter<'_> {
    /// Also used by the ordinary task header. A request never has a dismiss control.
    pub(super) fn close_mark(&mut self, right: f64, mid: f64) {
        let center = right - 6.0;
        for sign in [-1.0, 1.0] {
            self.push(PetItem::Line {
                from: PetPoint { x: center - 3.3, y: mid + 3.3 * sign },
                to: PetPoint { x: center + 3.3, y: mid - 3.3 * sign },
                color: self.color(Token::Ink2),
                width: 1.4,
                round: true,
            });
        }
        self.hits.push((PetRect::new(center - 10.0, mid - 10.0, 20.0, 20.0), preview::CLOSE.into()));
    }

    fn label_at(&mut self, area: PetRect, title: &str, size: f64, weight: u16, color: Token) {
        let text = self.text(title, size, weight, area.width, 1, None, true);
        self.put(&text, area.x, (area.y + (area.height - text.height) * 0.5).round(), color);
    }

    fn pair(&mut self, area: PetRect, left: &str, right: &str, token: Token) {
        let latter = self.text(right, 10.5, 600, area.width * 0.55, 1, None, true);
        self.put(&latter, area.right() - latter.width, (area.y + (area.height - latter.height) * 0.5).round(), token);
        self.label_at(part(area, 0.0, area.width - latter.width - 6.0), left, 11.5, 600, Token::Ink);
    }

    fn divider(&mut self, area: PetRect) {
        self.fill(PetRect::new(area.x, area.y, area.width, 1.0), 0.0, self.color(Token::Line));
    }

    fn picture(&mut self, slot: PetRect, bitmap: &PetBitmap) {
        let w = f64::from(bitmap.width.max(1));
        let h = f64::from(bitmap.height.max(1));
        let fit = (slot.width / w).min(slot.height / h);
        let dest = PetRect::new(slot.x + (slot.width - w * fit) / 2.0, slot.y + (slot.height - h * fit) / 2.0, w * fit, h * fit);
        self.push(PetItem::Group {
            role: "preview-picture".into(),
            rect: slot,
            opacity: 1.0,
            items: vec![PetItem::Picture { bitmap: bitmap.clone(), dest }],
        });
    }

    fn quota(&mut self, slot: PetRect, quota: &Quota) {
        let shade = if quota.used.is_some_and(|used| used >= 80) { Token::WaitText } else { Token::Accent };
        let value = quota.used.map_or_else(|| "–".into(), |used| format!("{used}%"));
        self.pair(bar(slot, 0.0, 18.0), &quota.title, &value, shade);
        let track = bar(slot, 21.0, 4.0);
        self.fill(track, 2.0, self.color(Token::Track));
        if let Some(used) = quota.used.filter(|u| *u > 0) {
            let fill = part(track, 0.0, track.width * f64::from(used.min(100)) / 100.0);
            self.fill(fill, 2.0, self.color(if used >= 80 { Token::Wait } else { Token::Run }));
        }
    }

    /// Exact height from the same row walker that draws. The measuring pass lays out no text.
    pub(crate) fn preview_height(&mut self, data: &Preview, width: f64) -> f64 {
        HEADER + self.preview_rows(data, PetRect::new(0.0, 0.0, width, 0.0), 0.0) + 2.0 * INSET
    }

    pub(crate) fn preview_panel(&mut self, data: &Preview, bubble: PetRect, scroll: f64, extent: f64) -> PlanBox {
        let width = bubble.width - 2.0 * INSET;
        let head = PetRect::new(bubble.x + INSET, bubble.y + INSET, width, HEADER - 6.0);
        let detail = data.page != Page::Summary;
        let title = match data.page {
            Page::Summary => "title",
            Page::Tasks => "tasks",
            Page::Usage => "usage",
            Page::Results { .. } => "recent",
        };
        if detail {
            let center = head.y + head.height / 2.0;
            for sign in [-1.0, 1.0] {
                self.push(PetItem::Line {
                    from: PetPoint { x: head.x + 9.0, y: center + sign * 4.0 },
                    to: PetPoint { x: head.x + 5.0, y: center },
                    color: self.color(Token::Accent),
                    width: 1.7,
                    round: true,
                });
            }
            self.hits.push((part(head, -4.0, 24.0), preview::BACK.into()));
        }
        let left = if detail { 21.0 } else { 0.0 };
        let end = part(head, left, width - left - CLOSE);
        let stamp = if detail { data.checked.clone() } else { format!("{}  {}", data.connected, data.checked) };
        self.pair(end, &label(title), &stamp, Token::Ink2);
        self.close_mark(head.right(), head.y + head.height * 0.5);
        let height = (bubble.height - HEADER - 2.0 * INSET).max(1.0);
        let area = PetRect::new(head.x, head.y + HEADER, width, height);
        let overflow = (extent - height).max(0.0);
        let scroll = scroll.clamp(0.0, overflow);
        let first = self.items.len();
        let before = self.hits.len();
        self.preview_rows(data, area, scroll);
        for (bounds, _) in &mut self.hits[before..] {
            let bottom = bounds.bottom().min(area.bottom());
            bounds.y = bounds.y.max(area.y);
            bounds.height = (bottom - bounds.y).max(0.0);
        }
        let items = self.items.split_off(first);
        self.push(PetItem::Clip { rect: area, items });
        if overflow > 0.0 {
            let thumb = (height * height / extent).max(12.0).min(height);
            let y = area.y + (height - thumb) * scroll / overflow;
            self.fill(PetRect::new(area.right() + 4.0, y, 2.5, thumb), 1.25, paint(self.palette[Token::Ink2], 0.5));
        }
        PlanBox { area, extent, scroll }
    }

    fn preview_rows(&mut self, data: &Preview, area: PetRect, scroll: f64) -> f64 {
        let top = area.y - scroll;
        let mut y = top;
        let draw = self.draw;
        let mut row = |height: f64| {
            let slot = PetRect::new(area.x, y, area.width, height);
            y += height;
            (draw && slot.bottom() > area.y && slot.y < area.bottom()).then_some(slot)
        };
        let summary = data.page == Page::Summary;
        if summary && let Some(slot) = row(69.0) {
            let [tasks, today] = columns(slot);
            self.label_at(bar(tasks, 0.0, 16.0), &label("active"), 10.0, 500, Token::Ink2);
            self.label_at(bar(today, 0.0, 16.0), &today_label(data.models.len()), 10.0, 500, Token::Ink2);
            let total = if data.available { data.tasks.len().to_string() } else { "–".into() };
            self.label_at(bar(tasks, 15.0, 29.0), &total, 21.0, 700, Token::Ink);
            self.label_at(bar(today, 15.0, 29.0), &data.tokens, 21.0, 700, Token::Ink);
            let waiting = data.tasks.iter().filter(|t| t.waiting).count();
            let caption = if data.available {
                format!("{} · {}", count("running", data.tasks.len() - waiting), count("waiting", waiting))
            } else {
                label("offline")
            };
            self.label_at(bar(tasks, 43.0, 18.0), &caption, 10.0, 600, if waiting > 0 { Token::WaitText } else { Token::Ink2 });
            self.label_at(bar(today, 43.0, 18.0), &label("tokens"), 10.0, 500, Token::Ink2);
            self.fill(PetRect::new(tasks.right() + 7.0, tasks.y + 2.0, 1.0, 55.0), 0.0, self.color(Token::Line));
            self.hits.push((tasks, preview::TASKS.into()));
            self.hits.push((today, preview::MODELS.into()));
        }
        if !data.note.is_empty()
            && let Some(slot) = row(21.0)
        {
            self.label_at(slot, &data.note, 10.5, 600, Token::WaitText);
        }
        if summary || data.page == Page::Usage {
            if !summary && let Some(slot) = row(28.0) {
                self.pair(slot, &today_label(data.models.len()), &format!("{} {}", data.tokens, label("tokens")), Token::Accent);
            }
            if summary
                && !data.models.is_empty()
                && let Some(slot) = row(30.0)
            {
                self.divider(slot);
                for (col, (name, amount)) in columns(slot).into_iter().zip(&data.models) {
                    self.pair(col, name, amount, Token::Ink2);
                }
                self.hits.push((slot, preview::MODELS.into()));
            } else if !summary {
                for (name, amount) in data.models.iter().chain(&data.separate) {
                    if let Some(slot) = row(28.0) {
                        self.pair(slot, name, amount, Token::Ink2);
                    }
                }
            }
            if let Some(slot) = row(24.0) {
                self.pair(slot, &label("quota"), &data.quota_note, Token::Ink2);
                if summary {
                    self.hits.push((slot, preview::MODELS.into()));
                }
            }
            if summary && !data.quotas.is_empty() {
                if let Some(slot) = row(33.0) {
                    for (col, quota) in columns(slot).into_iter().zip(&data.quotas) {
                        self.quota(col, quota);
                    }
                    self.hits.push((slot, preview::MODELS.into()));
                }
            } else if !summary {
                for quota in &data.quotas {
                    if let Some(slot) = row(54.0) {
                        self.quota(slot, quota);
                        self.label_at(bar(slot, 28.0, 17.0), &quota.detail, 10.0, 500, Token::Ink2);
                    }
                }
            }
        }
        if summary || data.page == Page::Tasks {
            if let Some(slot) = row(27.0) {
                self.divider(slot);
                let remaining = data.tasks.len().saturating_sub(3);
                let more = if summary && remaining > 0 { count("more", remaining) } else { data.connected.clone() };
                self.pair(slot, &label("tasks"), &more, if remaining > 0 && summary { Token::Accent } else { Token::Ink2 });
                if summary {
                    self.hits.push((slot, preview::TASKS.into()));
                }
            }
            if data.tasks.is_empty()
                && let Some(slot) = row(30.0)
            {
                self.label_at(slot, &label(if data.available { "idle" } else { "offline" }), 11.0, 500, Token::Ink2);
            }
            for (i, task) in data.tasks.iter().take(if summary { 3 } else { usize::MAX }).enumerate() {
                let Some(slot) = row(TASK_ROW) else { continue };
                let shade = if task.waiting { Token::WaitText } else { Token::Accent };
                let dot = PetRect::new(slot.x + 2.0, slot.y + TASK_ROW / 2.0 - 3.5, 7.0, 7.0);
                self.fill(dot, 3.5, self.color(if task.waiting { Token::Wait } else { Token::Run }));
                let info = part(slot, 17.0, slot.width - 17.0);
                let status = label(if task.waiting { "needsYou" } else { "working" });
                self.pair(bar(info, 2.0, 17.0), &task.title, &status, shade);
                self.label_at(bar(info, 19.0, 16.0), &task.detail, 10.0, 400, Token::Ink2);
                if task.opens {
                    self.hits.push((slot, format!("{}{i}", preview::TASK)));
                }
            }
        }
        if summary {
            if let Some(slot) = row(47.0) {
                self.divider(slot);
                let offset = match &data.picture {
                    Some(bitmap) => {
                        self.picture(PetRect::new(slot.x, slot.y + 7.0, 36.0, 36.0), bitmap);
                        44.0
                    }
                    None => 0.0,
                };
                let info = part(slot, offset, slot.width - offset);
                let hint = if data.results.is_empty() { String::new() } else { count("files", data.results.len()) };
                self.pair(bar(info, 7.0, 17.0), &label("recent"), &hint, Token::Accent);
                let name = data.results.first().unwrap_or(&data.result_note);
                self.label_at(bar(info, 25.0, 16.0), name, 10.0, 500, Token::Ink2);
                if !data.results.is_empty() {
                    self.hits.push((slot, preview::RESULTS.into()));
                }
            }
        } else if let Page::Results { index, zoom } = data.page {
            if let Some(slot) = row(31.0) {
                let name = data.results.get(index).unwrap_or(&data.result_note);
                self.pair(slot, name, &format!("{} / {}", index + 1, data.results.len()), Token::Ink2);
            }
            if let Some(bitmap) = &data.picture {
                let height = if zoom { 364.0 } else { 186.0 };
                if let Some(slot) = row(height) {
                    self.fill(slot, 9.0, self.color(Token::Track));
                    self.picture(bar(slot, 4.0, height - 8.0), bitmap);
                    self.hits.push((slot, preview::ZOOM.into()));
                }
            } else if let Some(slot) = row(42.0) {
                self.label_at(slot, &data.result_note, 11.0, 400, Token::Ink2);
            }
            if let Some(slot) = row(38.0) {
                let pad = if data.results.len() > 1 { 58.0 } else { 0.0 };
                if pad > 0.0 {
                    for (x, action, text) in
                        [(0.0, preview::PREVIOUS, "companion.question.back"), (slot.width - pad, preview::NEXT, "companion.question.next")]
                    {
                        let nav = part(slot, x, pad);
                        let title = self.text(&get(text), 10.5, 600, pad - 4.0, 1, None, true);
                        let left = if action == preview::NEXT { nav.right() - title.width } else { nav.x };
                        self.put(&title, left, nav.y + (nav.height - title.height) * 0.5, Token::Accent);
                        self.hits.push((nav, action.into()));
                    }
                }
                let button = bar(part(slot, pad, slot.width - 2.0 * pad - 2.0), 7.0, 25.0);
                self.fill(button, 7.0, self.color(Token::AccentSoft));
                let text = self.text(&label("open"), 11.0, 600, button.width - 8.0, 1, None, false);
                self.put(
                    &text,
                    button.x + (button.width - text.width) * 0.5,
                    button.y + (button.height - text.height) * 0.5,
                    Token::Accent,
                );
                self.hits.push((button, preview::OPEN.into()));
            }
        }
        y - top
    }
}
