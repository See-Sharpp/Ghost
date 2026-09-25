use ratatui::{
    layout::{Alignment, Constraint, Direction, Layout, Rect},
    style::{Color, Modifier, Style},
    text::{Line, Span},
    widgets::{Block, BorderType, Borders, Paragraph},
    Frame,
};

// ─────────────────────────────────────────────────────────────────────────
//  Palette
//  The public names and values below are unchanged, so other screens keep
//  compiling. The private tones further down are muted layers that give the
//  home screen its depth (bright = active, dim = inactive, dimmer = chrome).
// ─────────────────────────────────────────────────────────────────────────

#[allow(dead_code)]
pub const NEON_CYAN: Color = Color::Rgb(0, 255, 255);
#[allow(dead_code)]
pub const NEON_PINK: Color = Color::Rgb(255, 0, 170);
#[allow(dead_code)]
pub const NEON_PURPLE: Color = Color::Rgb(170, 0, 255);
#[allow(dead_code)]
pub const DARK_BG: Color = Color::Rgb(10, 14, 24);
#[allow(dead_code)]
pub const CARD_BG: Color = Color::Rgb(12, 17, 30);
#[allow(dead_code)]
pub const CYBER_BLUE: Color = Color::Rgb(40, 130, 255);
#[allow(dead_code)]
pub const CYBER_WHITE: Color = Color::Rgb(220, 240, 255);
#[allow(dead_code)]
pub const DIM_CYAN: Color = Color::Rgb(25, 55, 80);
#[allow(dead_code)]
pub const DIM_GRAY: Color = Color::Rgb(95, 110, 130);
#[allow(dead_code)]
pub const DIM_PINK: Color = Color::Rgb(130, 25, 85);

const RULE: Color = Color::Rgb(44, 58, 90); // header / footer / card rules
const RULE_SOFT: Color = Color::Rgb(28, 40, 64); // stat-table dividers
const CARD_EDGE: Color = Color::Rgb(40, 74, 122); // card outline
const TEXT_SOFT: Color = Color::Rgb(150, 168, 200); // tagline
const TEXT_MUTED: Color = Color::Rgb(118, 132, 164); // inactive names, labels
const TEXT_DIM: Color = Color::Rgb(78, 94, 132); // descriptions, key hints
const AMBER_DIM: Color = Color::Rgb(128, 108, 72); // menu numbers
const SEL_EDGE: Color = Color::Rgb(24, 92, 106); // selected-row outline
const SEL_BG_LEFT: (u8, u8, u8) = (18, 58, 68); // selected-row gradient →
const SEL_BG_RIGHT: (u8, u8, u8) = (13, 24, 38);

// ─────────────────────────────────────────────────────────────────────────
//  Layout constants
// ─────────────────────────────────────────────────────────────────────────

const MIN_W: u16 = 60;
const MIN_H: u16 = 18;
const MAX_STAGE_W: u16 = 132; // content stays centred on ultra-wide terminals
const CARD_MIN_W: u16 = 56;
const CARD_MAX_W: u16 = 66;
const NAME_W: usize = 15;
const TAGLINE_W: u16 = 31; // "A quiet place for loud signals."
/// Columns a menu row needs besides its description:
/// lead(2) + id(2) + gap(3) + name(15) + gap(2) + marker(1) + trail(1)
const MENU_FIXED_W: usize = 26;

// 6-row block logo (43 columns). Solid `█` is the face, the box-drawing
// characters are the shadow, and the two are tinted separately for depth.
const GHOST_LOGO: [&str; 6] = [
    " ██████╗ ██╗  ██╗ ██████╗ ███████╗████████╗",
    "██╔════╝ ██║  ██║██╔═══██╗██╔════╝╚══██╔══╝",
    "██║  ███╗███████║██║   ██║███████╗   ██║   ",
    "██║   ██║██╔══██║██║   ██║╚════██║   ██║   ",
    "╚██████╔╝██║  ██║╚██████╔╝███████║   ██║   ",
    " ╚═════╝ ╚═╝  ╚═╝ ╚═════╝ ╚══════╝   ╚═╝   ",
];
const GHOST_LOGO_W: u16 = 43;

// 2-row fallback for terminals too narrow for the big logo (19 columns).
const GHOST_LOGO_SMALL: [&str; 2] = ["█▀▀ █ █ █▀█ █▀▀ ▀█▀", "█▄█ █▀█ █▄█ ▄▄█  █ "];

// const WORDS_LABEL: &str = "WORDS";
// const WORD_GAP: usize = 2;

pub struct MenuItem {
    pub id: &'static str,
    pub name: &'static str,
    pub description: &'static str,
}

pub struct HomeScreen {
    pub menu_items: Vec<MenuItem>,
    pub selected: usize,
    pub message: String,
    pub words: Vec<String>,
}

impl HomeScreen {
    pub fn new() -> Self {
        HomeScreen {
            menu_items: vec![
                MenuItem {
                    id: "01",
                    name: "NIGHTFALL",
                    description: "enter the quiet layer",
                },
                MenuItem {
                    id: "02",
                    name: "SIGNAL MAP",
                    description: "trace active frequencies",
                },
                MenuItem {
                    id: "03",
                    name: "BLACKBOX",
                    description: "open sealed archives",
                },
                MenuItem {
                    id: "04",
                    name: "GHOST PROTOCOL",
                    description: "initialize stealth mode",
                },
                MenuItem {
                    id: "05",
                    name: "EXIT NODE",
                    description: "sever the connection",
                },
            ],
            selected: 0,
            message: "awaiting input".to_string(),
            words: Vec::new(),
        }
    }

    pub fn set_words(&mut self, words: Vec<String>) {
        self.words = words;
    }

    pub fn select_next(&mut self) {
        self.selected = (self.selected + 1) % self.menu_items.len();
        self.message = "awaiting input".to_string();
    }

    pub fn select_previous(&mut self) {
        if self.selected == 0 {
            self.selected = self.menu_items.len() - 1;
        } else {
            self.selected -= 1;
        }
        self.message = "awaiting input".to_string();
    }

    pub fn select_index(&mut self, idx: usize) {
        if idx < self.menu_items.len() {
            self.selected = idx;
            self.message = "awaiting input".to_string();
        }
    }

    pub fn select_current(&mut self) {
        let item = &self.menu_items[self.selected];
        self.message = format!("{} selected", item.name.to_lowercase());
    }

    pub fn activate_current(&mut self) {
        self.select_current();
    }

    pub fn selected_label(&self) -> &'static str {
        self.menu_items[self.selected].name
    }
}

// ─────────────────────────────────────────────────────────────────────────
//  Small helpers
// ─────────────────────────────────────────────────────────────────────────

fn fg(color: Color) -> Style {
    Style::default().fg(color)
}

fn bold(color: Color) -> Style {
    fg(color).add_modifier(Modifier::BOLD)
}

fn rule(width: u16) -> String {
    "─".repeat(width as usize)
}

/// Shrink a rect by `dx` columns and `dy` rows on every side.
fn inset(r: Rect, dx: u16, dy: u16) -> Rect {
    Rect::new(
        r.x.saturating_add(dx),
        r.y.saturating_add(dy),
        r.width.saturating_sub(dx * 2),
        r.height.saturating_sub(dy * 2),
    )
}

/// Terminals have no letter-spacing, so fake it: "GHOST NET" → "G H O S T   N E T".
fn tracked(text: &str) -> String {
    text.split(' ')
        .map(|word| word.chars().map(String::from).collect::<Vec<_>>().join(" "))
        .collect::<Vec<_>>()
        .join("   ")
}

fn lerp(a: (u8, u8, u8), b: (u8, u8, u8), t: f32) -> Color {
    let mix = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t).round() as u8;
    Color::Rgb(mix(a.0, b.0), mix(a.1, b.1), mix(a.2, b.2))
}

/// (face, shadow) colours for the big logo. `glitch_frame` swaps the palette.
fn logo_tones(glitch_frame: u8) -> (Color, Color) {

    match glitch_frame {
        1 => (CYBER_BLUE, Color::Rgb(20, 70, 140)),
        2 => (NEON_PINK, DIM_PINK),
        3 => (NEON_PURPLE, Color::Rgb(85, 0, 130)),
        _ => (NEON_CYAN, Color::Rgb(0, 128, 150)),
    }
}

/// One logo row with the solid face and its shadow tinted separately.
fn two_tone(row: &str, face: Color, shadow: Color) -> Line<'static> {
    Line::from(
        row.chars()
            .map(|ch| {
                let style = if ch == '█' { bold(face) } else { fg(shadow) };
                Span::styled(ch.to_string(), style)
            })
            .collect::<Vec<_>>(),
    )
}

/// Horizontal frame shared by header, body and footer so their edges line up.
/// Content is capped at `MAX_STAGE_W` and centred on ultra-wide terminals.
struct Stage {
    x: u16,
    w: u16,
    margin: u16,
}

impl Stage {
    fn new(area: Rect) -> Self {
        let w = area.width.min(MAX_STAGE_W);
        Stage {
            x: area.x + (area.width - w) / 2,
            w,
            margin: if w >= 110 { 6 } else { 4 },
        }
    }

    /// The padded strip where content lives, `h` rows tall starting at row `y`.
    fn content(&self, y: u16, h: u16) -> Rect {
        Rect::new(
            self.x + self.margin,
            y,
            self.w.saturating_sub(self.margin * 2),
            h,
        )
    }
}

// ─────────────────────────────────────────────────────────────────────────
//  Screen
// ─────────────────────────────────────────────────────────────────────────

pub fn draw_home(
    f: &mut Frame,
    area: Rect,
    app: &mut HomeScreen,
    radio_on: bool,
    glitch_frame: u8,
) {
    // Deep midnight canvas
    f.render_widget(Block::default().style(Style::default().bg(DARK_BG)), area);

    if area.width < MIN_W || area.height < MIN_H {
        let notice = Paragraph::new(format!(
            "terminal too small — resize to at least {MIN_W}×{MIN_H}"
        ))
        .style(fg(NEON_CYAN))
        .alignment(Alignment::Center);
        f.render_widget(
            notice,
            Rect::new(area.x, area.y + area.height / 2, area.width, 1),
        );
        return;
    }

    // Header (3) · body · footer (3). No outer frame: the two rules do the framing.
    let layout = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(3),
            Constraint::Min(0),
            Constraint::Length(3),
        ])
        .split(area);

    draw_header(f, layout[0], radio_on);
    draw_body(f, layout[1], app, glitch_frame, radio_on);
    draw_footer(f, layout[2], app);
}

fn draw_header(f: &mut Frame, area: Rect, radio_on: bool) {
    let stage = Stage::new(area);
    let spaced = stage.w >= 84;
    let label = |s: &str| if spaced { tracked(s) } else { s.to_string() };

    let status_text = label("SECURE CHANNEL");
    let status_w = status_text.chars().count() as u16 + 2; // "● " prefix

    // row 0: breathing room · row 1: content · row 2: rule
    let cols = Layout::default()
        .direction(Direction::Horizontal)
        .constraints([Constraint::Min(0), Constraint::Length(status_w)])
        .split(stage.content(area.y + 1, 1));

    let brand = Paragraph::new(Line::from(vec![
        Span::styled(label("GHOST"), bold(NEON_CYAN)),
        Span::raw("   "),
        Span::styled(label("NETWORK"), fg(CYBER_WHITE)),
    ]));
    f.render_widget(brand, cols[0]);

    let dot = if radio_on { NEON_CYAN } else { DIM_CYAN };
    let status = Paragraph::new(Line::from(vec![
        Span::styled("● ", fg(dot)),
        Span::styled(status_text, fg(TEXT_MUTED)),
    ]))
    .alignment(Alignment::Right);
    f.render_widget(status, cols[1]);

    f.render_widget(
        Paragraph::new(rule(area.width)).style(fg(RULE)),
        Rect::new(area.x, area.y + 2, area.width, 1),
    );
}

#[derive(Clone, Copy, PartialEq)]
enum Hero {
    Big,
    Small,
    Hidden,
}

fn draw_body(f: &mut Frame, area: Rect, app: &HomeScreen, glitch_frame: u8, radio_on: bool) {
    let (item_h, card_h): (u16, u16) = match area.height {
        26.. => (3, 24),
        17..=25 => (2, 17),
        _ => (1, 12),
    };

    let stage = Stage::new(area);
    let gap: u16 = 4;
    let usable = stage.w.saturating_sub(stage.margin * 2);

    let card_w = (usable * 48 / 100)
        .clamp(CARD_MIN_W, CARD_MAX_W)
        .min(usable);
    let hero_w = usable.saturating_sub(card_w + gap);

    let mut hero = if hero_w >= GHOST_LOGO_W {
        Hero::Big
    } else if hero_w >= TAGLINE_W {
        Hero::Small
    } else {
        Hero::Hidden
    };
    let base_h: u16 = match hero {
        Hero::Big => 18,   // 12 + logo_h(6)
        Hero::Small => 14, // 12 + logo_h(2)
        Hero::Hidden => 0,
    };
    if base_h > area.height {
        hero = Hero::Hidden;
    }

    let has_words = !app.words.is_empty();
    let words_h: u16 = if has_words && hero != Hero::Hidden { 1 } else { 0 };
    let hero_h = base_h + words_h;

    let (hero_x, card_x, card_w) = if hero == Hero::Hidden {
        let w = usable.min(CARD_MAX_W);
        (0, stage.x + (stage.w - w) / 2, w)
    } else {
        (
            stage.x + stage.margin,
            stage.x + stage.margin + hero_w + gap,
            card_w,
        )
    };

    // Hero and card share one vertical centre line.
    let top = |h: u16| area.y + area.height.saturating_sub(h) / 2;

    draw_card(
        f,
        Rect::new(card_x, top(card_h), card_w, card_h.min(area.height)),
        app,
        radio_on,
        item_h,
    );
    if hero != Hero::Hidden {
        draw_hero(
            f,
            Rect::new(hero_x, top(hero_h), hero_w, hero_h),
            hero,
            glitch_frame,
            radio_on,
            &app.words,
        );
    }
}

fn words_line(words: &[String], radio_on: bool, max_width: usize) -> Line<'static> {
    if words.is_empty() {
        return Line::from("");
    }

    const PREFIX: &str = "> ";
    const SEP: &str = " · ";
    let reserve = 2; // trailing space + cursor glyph

    let mut included: Vec<&String> = Vec::new();
    let mut used = PREFIX.chars().count();
    for (i, w) in words.iter().enumerate() {
        let add = w.chars().count() + if i > 0 { SEP.chars().count() } else { 0 };
        if !included.is_empty() && used + add + reserve > max_width {
            break;
        }
        used += add;
        included.push(w);
    }

    let mut spans = vec![Span::styled(PREFIX, bold(NEON_CYAN))];
    for (i, word) in included.iter().enumerate() {
        if i > 0 {
            spans.push(Span::styled(SEP, fg(TEXT_DIM)));
        }
        spans.push(Span::styled(word.to_uppercase(), bold(CYBER_WHITE)));
    }
    spans.push(Span::raw(" "));
    spans.push(Span::styled(
        "█",
        if radio_on { bold(NEON_CYAN) } else { fg(TEXT_DIM) },
    ));
    Line::from(spans)
}

fn draw_hero(
    f: &mut Frame,
    area: Rect,
    hero: Hero,
    glitch_frame: u8,
    radio_on: bool,
    words: &[String],
) {
    let logo_h = if hero == Hero::Big { 6 } else { 2 };
    let words_h: u16 = if words.is_empty() { 0 } else { 1 };
    let rows = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(1),      // eyebrow
            Constraint::Length(3),      // gap (was 2)
            Constraint::Length(logo_h), // logo
            Constraint::Length(3),      // gap (was 2)
            Constraint::Length(2),      // tagline
            Constraint::Length(3),      // gap (was 2)
            Constraint::Length(words_h),
        ])
        .split(area);

    f.render_widget(
        Paragraph::new("// WELCOME, OPERATOR").style(bold(NEON_PINK)),
        rows[0],
    );

    let (face, shadow) = logo_tones(glitch_frame);
    let logo: Vec<Line> = if hero == Hero::Big {
        GHOST_LOGO
            .iter()
            .map(|row| two_tone(row, face, shadow))
            .collect()
    } else {
        GHOST_LOGO_SMALL
            .iter()
            .map(|row| Line::from(Span::styled(*row, bold(face))))
            .collect()
    };

    let logo_area = match glitch_frame {
        1 => Rect {
            x: rows[2].x.saturating_sub(1),
            y: rows[2].y,
            width: rows[2].width,
            height: rows[2].height,
        },
        2 => Rect {
            x: rows[2].x.saturating_add(2),
            y: rows[2].y,
            width: rows[2].width.saturating_sub(2),
            height: rows[2].height,
        },
        3 => Rect {
            x: rows[2].x.saturating_add(1),
            y: rows[2].y.saturating_add(1),
            width: rows[2].width.saturating_sub(1),
            height: rows[2].height.saturating_sub(1),
        },
        _ => rows[2],
    };

    f.render_widget(Paragraph::new(logo), logo_area);

    f.render_widget(
        Paragraph::new(vec![
            Line::from(Span::styled(
                "Share these words with a friend",
                fg(TEXT_SOFT),
            )),
            Line::from(Span::styled("to connect on Ghost Network.", fg(TEXT_SOFT))),
        ]),
        rows[4],
    );

    // Stats table: labels left, values right-aligned to the table edge.
    // let w = area.width.min(GHOST_LOGO_W) as usize;
    // let divider = || Line::from(Span::styled("─".repeat(w), fg(RULE_SOFT)));
    if !words.is_empty() {
        let max_width = area.width.min(GHOST_LOGO_W) as usize;
        f.render_widget(
            Paragraph::new(words_line(words, radio_on, max_width)),
            rows[6],
        );
    }
}

// fn words_block(words: &[String], width: usize) -> Vec<Line<'static>> {
//     let mut rows: Vec<Vec<&str>> = Vec::new();
//     let mut used = 0;
//     for word in words {
//         let len = word.chars().count();
//         match rows.last_mut() {
//             Some(row) if used + WORD_GAP + len <= width => {
//                 row.push(word.as_str());
//                 used += WORD_GAP + len;
//             }
//             _ => {
//                 rows.push(vec![word.as_str()]);
//                 used = len;
//             }
//         }
//     }

//     rows.into_iter()
//         .map(|row| {
//             let mut spans = Vec::new();
//             for (i, word) in row.into_iter().enumerate() {
//                 if i > 0 {
//                     spans.push(Span::raw(" ".repeat(WORD_GAP)));
//                 }
//                 spans.push(Span::styled(word.to_string(), bold(CYBER_WHITE)));
//             }
//             Line::from(spans)
//         })
//         .collect()
// }

fn draw_card(f: &mut Frame, area: Rect, app: &HomeScreen, radio_on: bool, item_h: u16) {
    let card = Block::default()
        .borders(Borders::ALL)
        .border_type(BorderType::Plain)
        .border_style(fg(CARD_EDGE))
        .style(Style::default().bg(CARD_BG));
    let inner = inset(card.inner(area), 1, 0);
    f.render_widget(card, area);

    let pad: u16 = if item_h == 3 { 1 } else { 0 };
    let sections = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(pad),        // 0 breathing room
            Constraint::Length(1),          // 1 title + beacon
            Constraint::Length(1),          // 2 rule
            Constraint::Length(1),          // 3 gap
            Constraint::Length(item_h * 5), // 4 menu
            Constraint::Length(1),          // 5 gap
            Constraint::Length(1),          // 6 key hints
            Constraint::Min(0),
        ])
        .split(inner);

    // Title + top-right beacon
    let head = Layout::default()
        .direction(Direction::Horizontal)
        .constraints([Constraint::Min(0), Constraint::Length(3)])
        .split(sections[1]);
    f.render_widget(
        Paragraph::new(" MAINFRAME // SELECT OPERATION").style(fg(TEXT_MUTED)),
        head[0],
    );
    let pill = if radio_on { NEON_PINK } else { DIM_PINK };
    f.render_widget(
        Paragraph::new("█ ")
            .style(fg(pill))
            .alignment(Alignment::Right),
        head[1],
    );

    f.render_widget(
        Paragraph::new(rule(sections[2].width)).style(fg(RULE)),
        sections[2],
    );

    draw_menu(f, sections[4], app, item_h);

    let key = |k: &'static str| Span::styled(k, bold(NEON_CYAN));
    let hint = |h: &'static str| Span::styled(h, fg(TEXT_DIM));
    f.render_widget(
        Paragraph::new(Line::from(vec![
            key("[↑↓]"),
            hint(" navigate   "),
            key("[ENTER]"),
            hint(" confirm   "),
            key("[Q]"),
            hint(" disconnect"),
        ]))
        .alignment(Alignment::Center),
        sections[6],
    );
}

fn draw_menu(f: &mut Frame, area: Rect, app: &HomeScreen, item_h: u16) {
    let width = area.width as usize;
    let widest = app
        .menu_items
        .iter()
        .map(|m| m.description.chars().count())
        .max()
        .unwrap_or(0);
    // Same decision for every row, so descriptions never flicker in and out.
    let show_desc = width >= MENU_FIXED_W + widest + 2;

    for (idx, item) in app.menu_items.iter().enumerate() {
        let slot = Rect::new(area.x, area.y + idx as u16 * item_h, area.width, item_h);
        if slot.bottom() > area.bottom() {
            break;
        }
        let selected = idx == app.selected;
        // Text sits on the middle row of a 3-row slot, the top row otherwise.
        let text_row = Rect::new(slot.x, slot.y + (item_h - 1) / 2, slot.width, 1);

        f.render_widget(
            Paragraph::new(menu_line(item, width, selected, show_desc)),
            text_row,
        );

        // Painted after the text: the gradient only touches backgrounds.
        if selected {
            if item_h == 3 {
                paint_selection(f, slot, true);
            } else {
                paint_selection(f, text_row, false);
            }
        }
    }
}

/// `  01   NIGHTFALL          enter the quiet layer  ►`
/// The description is right-aligned so the marker column stays straight.
fn menu_line(item: &MenuItem, width: usize, selected: bool, show_desc: bool) -> Line<'static> {
    let (id_style, name_style, desc_style) = if selected {
        (fg(TEXT_DIM), bold(CYBER_WHITE), fg(TEXT_MUTED))
    } else {
        (fg(AMBER_DIM), fg(TEXT_MUTED), fg(TEXT_DIM))
    };
    let (marker, marker_style) = if selected {
        ("►", bold(NEON_CYAN))
    } else {
        ("·", fg(NEON_PINK))
    };

    let desc = if show_desc { item.description } else { "" };
    let fill = width.saturating_sub(MENU_FIXED_W + desc.chars().count());

    Line::from(vec![
        Span::raw("  "),
        Span::styled(item.id, id_style),
        Span::raw("   "),
        Span::styled(format!("{:<NAME_W$}", item.name), name_style),
        Span::raw(" ".repeat(fill)),
        Span::styled(desc, desc_style),
        Span::raw("  "),
        Span::styled(marker, marker_style),
        Span::raw(" "),
    ])
}

/// Selected-row treatment: teal gradient fading to the right, an optional
/// hairline outline hugging the row's outer edges, and a slim cyan accent bar.
///
/// The outline uses one-eighth block characters (`▔` top, `▁` bottom, `▕` right)
/// rather than box-drawing lines: box-drawing lines sit in the middle of a cell,
/// which would float the outline half a row inside the fill.
fn paint_selection(f: &mut Frame, area: Rect, boxed: bool) {
    let last = area.width.saturating_sub(1).max(1) as f32;
    for dx in 0..area.width {
        let bg = lerp(SEL_BG_LEFT, SEL_BG_RIGHT, dx as f32 / last);
        f.render_widget(
            Block::default().style(Style::default().bg(bg)),
            Rect::new(area.x + dx, area.y, 1, area.height),
        );
    }

    if boxed && area.height >= 2 && area.width >= 3 {
        let edge = fg(SEL_EDGE);
        let top = Rect::new(area.x + 1, area.y, area.width - 1, 1);
        let bottom = Rect::new(area.x + 1, area.bottom() - 1, area.width - 1, 1);
        let right = Rect::new(area.right() - 1, area.y, 1, area.height);
        f.render_widget(
            Paragraph::new("▔".repeat(top.width as usize)).style(edge),
            top,
        );
        f.render_widget(
            Paragraph::new("▁".repeat(bottom.width as usize)).style(edge),
            bottom,
        );
        for dy in 0..right.height {
            f.render_widget(
                Paragraph::new("▕").style(edge),
                Rect::new(right.x, right.y + dy, 1, 1),
            );
        }
    }

    for dy in 0..area.height {
        f.render_widget(
            Paragraph::new("▎").style(fg(NEON_CYAN)),
            Rect::new(area.x, area.y + dy, 1, 1),
        );
    }
}

fn draw_footer(f: &mut Frame, area: Rect, app: &HomeScreen) {
    f.render_widget(
        Paragraph::new(rule(area.width)).style(fg(RULE)),
        Rect::new(area.x, area.y, area.width, 1),
    );

    let cols = Layout::default()
        .direction(Direction::Horizontal)
        .constraints([Constraint::Min(0), Constraint::Length(22)])
        .split(Stage::new(area).content(area.y + 1, 1));

    f.render_widget(
        Paragraph::new(Line::from(vec![
            Span::styled("> ", bold(NEON_CYAN)),
            Span::styled(&app.message, fg(NEON_CYAN)),
        ])),
        cols[0],
    );

    f.render_widget(
        Paragraph::new("TUI v.2.07 // NO TRACE")
            .style(fg(TEXT_DIM))
            .alignment(Alignment::Right),
        cols[1],
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use ratatui::backend::TestBackend;
    use ratatui::Terminal;

    fn render(w: u16, h: u16, screen: &mut HomeScreen, radio_on: bool, glitch: u8) -> String {
        let mut terminal = Terminal::new(TestBackend::new(w, h)).unwrap();
        terminal
            .draw(|f| draw_home(f, f.area(), screen, radio_on, glitch))
            .unwrap();
        let buf = terminal.backend().buffer().clone();
        (0..h)
            .map(|y| (0..w).map(|x| buf[(x, y)].symbol()).collect::<String>())
            .collect::<Vec<_>>()
            .join("\n")
    }

    #[test]
    fn test_draw_home_renders_cleanly() {
        let mut screen = HomeScreen::new();

        let text = render(120, 36, &mut screen, true, 0);
        assert!(text.contains(GHOST_LOGO[0]));
        assert!(text.contains("NIGHTFALL"));
        assert!(text.contains("enter the quiet layer"));

        // Navigation + every glitch frame + beacon off
        for glitch in 0..4 {
            screen.select_next();
            render(100, 30, &mut screen, glitch % 2 == 0, glitch);
        }
    }

    #[test]
    fn test_layout_survives_every_size() {
        let mut screen = HomeScreen::new();
        // (width, height): from ultra-wide down to below the minimum
        for (w, h) in [
            (240, 60),
            (132, 40),
            (120, 36),
            (100, 30),
            (90, 24),
            (80, 24),
            (70, 20),
            (60, 18),
            (59, 18),
            (60, 17),
            (30, 8),
            (1, 1),
        ] {
            render(w, h, &mut screen, true, 0);
        }
    }

    #[test]
    fn test_small_terminals_show_notice() {
        let mut screen = HomeScreen::new();
        assert!(render(50, 15, &mut screen, true, 0).contains("too small"));
    }

    #[test]
    fn test_navigation_wraps() {
        let mut screen = HomeScreen::new();
        screen.select_previous();
        assert_eq!(screen.selected_label(), "EXIT NODE");
        screen.select_next();
        assert_eq!(screen.selected_label(), "NIGHTFALL");
    }
}