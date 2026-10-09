use rand::seq::IndexedRandom;
use ratatui::{
    layout::{Alignment, Constraint, Direction, Layout, Rect},
    style::{Color, Modifier, Style},
    text::{Line, Span},
    widgets::{Block, BorderType, Borders, Paragraph},
    Frame,
};
use std::sync::OnceLock;

// ─────────────────────────────────────────────────────────────────────────
//  Palette — Night City: signal yellow, hot red, netrunner cyan on near-black
// ─────────────────────────────────────────────────────────────────────────

pub const CP_YELLOW: Color = Color::Rgb(252, 238, 10);
pub const CP_RED: Color = Color::Rgb(255, 0, 60);
pub const CP_RED_DIM: Color = Color::Rgb(110, 16, 36);
pub const CP_CYAN: Color = Color::Rgb(0, 240, 255);
pub const CP_CYAN_DIM: Color = Color::Rgb(0, 96, 110);
pub const CP_WHITE: Color = Color::Rgb(236, 236, 228);
pub const CP_BLACK: Color = Color::Rgb(8, 8, 8);
pub const CP_BG: Color = Color::Rgb(10, 8, 12);

const RULE: Color = Color::Rgb(96, 18, 34); // header / footer / card rules
const TEXT_SOFT: Color = Color::Rgb(240, 128, 116); // tagline, selected description
const TEXT_MUTED: Color = Color::Rgb(214, 84, 78); // inactive names, labels
const TEXT_DIM: Color = Color::Rgb(128, 54, 56); // descriptions, key hints

const CARD_BG: Color = Color::Rgb(18, 10, 16);
const CARD_EDGE: Color = Color::Rgb(150, 20, 45);
const ID_DIM: Color = Color::Rgb(150, 140, 30); // menu numbers
const SEL_EDGE: Color = Color::Rgb(180, 20, 52); // selected-row outline
const SEL_BG_LEFT: (u8, u8, u8) = (96, 8, 30); // selected-row gradient →
const SEL_BG_RIGHT: (u8, u8, u8) = (24, 10, 18);
const WORD_COLORS: [Color; 5] = [
    CP_YELLOW,
    CP_CYAN,
    CP_RED,
    Color::Rgb(0, 255, 159),  // netrunner green
    Color::Rgb(255, 60, 220), // neon magenta
];
const WORD_GAP: &str = "  ";
const WORDS_H: u16 = 2; // label + one line of words

const RAIL_LEN: usize = 128;

// ─────────────────────────────────────────────────────────────────────────
//  Layout constants
// ─────────────────────────────────────────────────────────────────────────

const MIN_W: u16 = 60;
const MIN_H: u16 = 18;
const MAX_STAGE_W: u16 = 132; // content stays centred on ultra-wide terminals
const CARD_MIN_W: u16 = 56;
const CARD_MAX_W: u16 = 66;
const NAME_W: usize = 15;
const TAGLINE_W: u16 = 31; // "Share these words with a friend"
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

/// Night City HUD panel corners: thick brackets top-left / bottom-right,
/// angled cuts top-right / bottom-left.
pub fn hud_corners(f: &mut Frame, area: Rect, bracket: Color, edge: Color) {
    if area.width < 8 || area.height < 3 {
        return;
    }
    let (l, r, t, b) = (area.x, area.right() - 1, area.y, area.bottom() - 1);
    let put = |f: &mut Frame, x: u16, y: u16, text: &'static str, style: Style| {
        let w = text.chars().count() as u16;
        f.render_widget(Paragraph::new(text).style(style), Rect::new(x, y, w, 1));
    };
    let thick = bold(bracket);
    put(f, l, t, "┏━━", thick);
    put(f, l, t + 1, "┃", thick);
    put(f, r - 2, b, "━━┛", thick);
    put(f, r, b - 1, "┃", thick);

    let cut = if area.height >= 6 && area.width >= 12 {
        2
    } else {
        1
    };
    let blank = Style::default().bg(CP_BG);
    for i in 0..cut {
        put(f, r + 1 - cut + i, t + i, "╲", fg(edge));
        put(f, l + i, b + 1 - cut + i, "╲", fg(edge));
        for x in (r + 2 - cut + i)..=r {
            put(f, x, t + i, " ", blank);
        }
        for x in l..(l + i) {
            put(f, x, b + 1 - cut + i, " ", blank);
        }
    }
}

/// Random hex digits for the right rail, rolled once per launch so it doesn't flicker.
fn rail_chars() -> &'static [char] {
    static RAIL: OnceLock<Vec<char>> = OnceLock::new();
    RAIL.get_or_init(|| {
        const HEX: &[u8] = b"0123456789ABCDEF";
        let mut rng = rand::rng();
        (0..RAIL_LEN)
            .map(|_| *HEX.choose(&mut rng).unwrap_or(&b'0') as char)
            .collect()
    })
}

/// Outer frame shared by every screen so they all have the same size and border.
/// Returns the area inside the border.
pub fn app_frame(f: &mut Frame, area: Rect) -> Rect {
    f.render_widget(Block::default().style(Style::default().bg(CP_BG)), area);
    let (mx, my) = (2.min(area.width / 2), 0);
    let outer = Rect::new(
        area.x + mx,
        area.y + my,
        area.width - mx * 2,
        area.height - my * 2,
    );
    let block = Block::default()
        .borders(Borders::ALL)
        .border_type(BorderType::Plain)
        .border_style(fg(CP_RED_DIM));
    let inner = block.inner(outer);

    f.render_widget(block, outer);
    hud_corners(f, outer, CP_YELLOW, CP_RED);

    const TOP_TAG: &str = " GHOST NETWORK ";
    if outer.width as usize > TOP_TAG.len() + 12 {
        f.render_widget(
            Paragraph::new(Line::from(vec![
                Span::styled(TOP_TAG, bold(CP_BLACK).bg(CP_YELLOW)),
                Span::styled("◤", fg(CP_YELLOW)),
            ])),
            Rect::new(outer.x + 4, outer.y, TOP_TAG.len() as u16 + 1, 1),
        );
    }

    // Data rail sits in the right margin, clear of header/footer rows.
    if inner.width >= 40 && inner.height >= 10 {
        let right = rail_chars();
        for (i, y) in ((inner.y + 3)..(inner.bottom() - 3)).enumerate() {
            let r = right[i % right.len()].to_string();
            f.render_widget(
                Paragraph::new(r).style(fg(CP_CYAN_DIM)),
                Rect::new(inner.right() - 2, y, 1, 1),
            );
        }
    }
    inner
}

/// Thick bright brackets on all four corners of a thin frame.
fn corner_brackets(f: &mut Frame, area: Rect, color: Color) {
    if area.width < 6 || area.height < 3 {
        return;
    }
    let s = bold(color);
    let (l, r, t, b) = (area.x, area.right() - 1, area.y, area.bottom() - 1);
    let put = |f: &mut Frame, x: u16, y: u16, text: &'static str| {
        let w = text.chars().count() as u16;
        f.render_widget(Paragraph::new(text).style(s), Rect::new(x, y, w, 1));
    };
    put(f, l, t, "┏━━");
    put(f, r - 2, t, "━━┓");
    put(f, l, b, "┗━━");
    put(f, r - 2, b, "━━┛");
    for y in [t + 1, b - 1] {
        put(f, l, y, "┃");
        put(f, r, y, "┃");
    }
}

fn lerp(a: (u8, u8, u8), b: (u8, u8, u8), t: f32) -> Color {
    let mix = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t).round() as u8;
    Color::Rgb(mix(a.0, b.0), mix(a.1, b.1), mix(a.2, b.2))
}

/// Six-segment signal meter; the last lit segment blinks with `radio_on`.
pub fn meter(radio_on: bool) -> Vec<Span<'static>> {
    let lit = if radio_on { 5 } else { 4 };
    vec![
        Span::styled("▰".repeat(lit), fg(CP_CYAN)),
        Span::styled("▱".repeat(6 - lit), fg(CP_CYAN_DIM)),
    ]
}

/// Writes only the non-blank glyphs of `rows`, so offset copies can overlap.
fn stamp(
    f: &mut Frame,
    rows: &[&str],
    area: Rect,
    dx: i32,
    center: bool,
    pick: impl Fn(char) -> Option<Style>,
) {
    let buf = f.buffer_mut();
    let clip = area.intersection(buf.area);
    for (dy, row) in rows.iter().enumerate() {
        let y = area.y + dy as u16;
        if y < clip.y || y >= clip.bottom() {
            continue;
        }
        let w = row.chars().count() as i32;
        let pad = if center {
            (area.width as i32 - w).max(0) / 2
        } else {
            0
        };
        let left = area.x as i32 + pad + dx;
        for (i, ch) in row.chars().enumerate() {
            let x = left + i as i32;
            if ch == ' ' || x < clip.x as i32 || x >= clip.right() as i32 {
                continue;
            }
            if let Some(style) = pick(ch) {
                buf[(x as u16, y)].set_char(ch).set_style(style);
            }
        }
    }
}

/// Logo renderer: clean yellow on idle frames, red/cyan chromatic split while glitching.
pub fn glitch_logo(f: &mut Frame, rows: &[&str], area: Rect, glitch_frame: u8, center: bool) {
    let is_face = |ch: char| matches!(ch, '█' | '▀' | '▄');
    if glitch_frame == 0 {
        stamp(f, rows, area, 0, center, |ch| {
            Some(if is_face(ch) {
                bold(CP_YELLOW)
            } else {
                fg(CP_RED)
            })
        });
        return;
    }
    let offset = if glitch_frame == 2 { 2 } else { 1 };
    let core = if glitch_frame == 2 {
        CP_WHITE
    } else {
        CP_YELLOW
    };
    stamp(f, rows, area, -offset, center, |_| Some(fg(CP_RED)));
    stamp(f, rows, area, offset, center, |_| Some(fg(CP_CYAN)));
    stamp(f, rows, area, 0, center, |ch| {
        is_face(ch).then(|| bold(core))
    });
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
            margin: if w >= 110 { 4 } else { 3 },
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
    let area = app_frame(f, area);

    if area.width < MIN_W || area.height < MIN_H {
        let notice = Paragraph::new(format!(
            "terminal too small — resize to at least {MIN_W}×{MIN_H}"
        ))
        .style(fg(CP_YELLOW))
        .alignment(Alignment::Center);
        f.render_widget(
            notice,
            Rect::new(area.x, area.y + area.height / 2, area.width, 1),
        );
        return;
    }

    // Header (2) · body · footer (2).
    let layout = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(2),
            Constraint::Min(0),
            Constraint::Length(2),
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

    // row 0: status · row 1: rule
    let dot = if radio_on { CP_CYAN } else { CP_CYAN_DIM };
    let mut status_spans = meter(radio_on);
    status_spans.extend([
        Span::raw("  "),
        Span::styled("● ", fg(dot)),
        Span::styled(status_text, fg(CP_CYAN)),
    ]);
    let status = Paragraph::new(Line::from(status_spans)).alignment(Alignment::Right);
    f.render_widget(status, stage.content(area.y, 1));

    f.render_widget(
        Paragraph::new(rule(area.width)).style(fg(RULE)),
        Rect::new(area.x, area.y + 1, area.width, 1),
    );
    let accent = area.width.min(16);
    f.render_widget(
        Paragraph::new("━".repeat(accent as usize)).style(fg(CP_YELLOW)),
        Rect::new(area.x, area.y + 1, accent, 1),
    );
}

#[derive(Clone, Copy, PartialEq)]
enum Hero {
    Big,
    Small,
    Hidden,
}

fn draw_body(f: &mut Frame, area: Rect, app: &HomeScreen, glitch_frame: u8, radio_on: bool) {
    // Card = border(2) + title + rule + menu(5 × item_h) + hints, plus up to 3 optional
    // rows (gap under rule, gap above hints, top padding) when there is room.
    let (item_h, card_h): (u16, u16) = match area.height {
        20.. => (3, area.height.min(23)),
        17..=19 => (2, 17),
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
    let words_h: u16 = if app.words.is_empty() { 0 } else { WORDS_H };
    let words_gap: u16 = if words_h > 0 { 1 } else { 0 };
    // logo + gap + tagline(2) + gap + words
    let hero_h_for = |hero: Hero, spacing: u16| {
        let logo_h = if hero == Hero::Big { 6 } else { 2 };
        logo_h + spacing + 2 + words_gap + words_h
    };
    // Tighten spacing, then fall back to the small logo, before hiding the left side.
    let mut spacing = 3;
    while hero != Hero::Hidden && hero_h_for(hero, spacing) > area.height {
        if spacing > 1 {
            spacing -= 1;
        } else if hero == Hero::Big {
            hero = Hero::Small;
            spacing = 3;
        } else {
            hero = Hero::Hidden;
        }
    }

    let hero_h = if hero == Hero::Hidden {
        0
    } else {
        hero_h_for(hero, spacing)
    };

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
            spacing,
            glitch_frame,
            radio_on,
            &app.words,
        );
    }
}

fn draw_words(f: &mut Frame, area: Rect, words: &[String], radio_on: bool) {
    let beacon = if radio_on { CP_CYAN } else { CP_CYAN_DIM };
    let mut spans = Vec::new();
    for (i, word) in words.iter().enumerate() {
        if i > 0 {
            spans.push(Span::raw(WORD_GAP));
        }
        let color = WORD_COLORS[i % WORD_COLORS.len()];
        spans.push(Span::styled(word.to_uppercase(), bold(color)));
    }
    let lines = vec![
        Line::from(vec![
            Span::styled("ACCESS KEY ", bold(TEXT_MUTED)),
            Span::styled("●", fg(beacon)),
        ]),
        Line::from(spans),
    ];
    f.render_widget(Paragraph::new(lines), area);
}

fn draw_hero(
    f: &mut Frame,
    area: Rect,
    hero: Hero,
    spacing: u16,
    glitch_frame: u8,
    radio_on: bool,
    words: &[String],
) {
    let logo_h = if hero == Hero::Big { 6 } else { 2 };
    let words_h: u16 = if words.is_empty() { 0 } else { WORDS_H };
    let words_gap: u16 = if words_h > 0 { 1 } else { 0 };
    let rows = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(logo_h),    // logo
            Constraint::Length(spacing),   // gap
            Constraint::Length(2),         // tagline
            Constraint::Length(words_gap), // gap
            Constraint::Length(words_h),
        ])
        .split(area);

    let logo: &[&str] = if hero == Hero::Big {
        &GHOST_LOGO
    } else {
        &GHOST_LOGO_SMALL
    };
    glitch_logo(f, logo, rows[0], glitch_frame, false);

    f.render_widget(
        Paragraph::new(vec![
            Line::from(Span::styled(
                "Share these words with a friend",
                fg(TEXT_SOFT),
            )),
            Line::from(Span::styled("to connect on Ghost Network.", fg(TEXT_SOFT))),
        ]),
        rows[2],
    );

    if !words.is_empty() {
        draw_words(f, rows[4], words, radio_on);
    }
}

fn draw_card(f: &mut Frame, area: Rect, app: &HomeScreen, radio_on: bool, item_h: u16) {
    let card = Block::default()
        .borders(Borders::ALL)
        .border_type(BorderType::Plain)
        .border_style(fg(CARD_EDGE))
        .style(Style::default().bg(CARD_BG));
    let inner = inset(card.inner(area), 1, 0);
    f.render_widget(card, area);
    corner_brackets(f, area, CP_YELLOW);

    let extra = area.height.saturating_sub(5 + item_h * 5);
    let (gap_top, gap_bottom, pad) = (
        (extra >= 1) as u16,
        (extra >= 2) as u16,
        (extra >= 3) as u16,
    );
    let sections = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(pad),        // 0 breathing room
            Constraint::Length(1),          // 1 title + beacon
            Constraint::Length(1),          // 2 rule
            Constraint::Length(gap_top),    // 3 gap
            Constraint::Length(item_h * 5), // 4 menu
            Constraint::Length(gap_bottom), // 5 gap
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
        Paragraph::new(Line::from(vec![
            Span::styled("▌", fg(CP_YELLOW)),
            Span::styled("MAINFRAME", bold(CP_RED)),
            Span::styled(" // SELECT OPERATION", fg(TEXT_MUTED)),
        ])),
        head[0],
    );
    let pill = if radio_on { CP_CYAN } else { CP_CYAN_DIM };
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

    let key = |k: &'static str| Span::styled(k, bold(CP_YELLOW));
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
            match item_h {
                3 => paint_selection(f, slot, true),
                // Borrow the blank rows above and below so it matches the 3-row look.
                2 => paint_selection(
                    f,
                    Rect::new(slot.x, text_row.y.saturating_sub(1), slot.width, 3),
                    true,
                ),
                _ => paint_selection(f, text_row, false),
            }
        }
    }
}

/// `  01   NIGHTFALL          enter the quiet layer  ►`
/// The description is right-aligned so the marker column stays straight.
fn menu_line(item: &MenuItem, width: usize, selected: bool, show_desc: bool) -> Line<'static> {
    let (id_style, name_style, desc_style) = if selected {
        (bold(CP_YELLOW), bold(CP_CYAN), fg(TEXT_SOFT))
    } else {
        (fg(ID_DIM), fg(TEXT_MUTED), fg(TEXT_DIM))
    };
    let (marker, marker_style) = if selected {
        ("◀", bold(CP_YELLOW))
    } else {
        ("·", fg(CP_RED_DIM))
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

/// Selected-row treatment: red gradient fading to the right, an optional
/// hairline outline (`▔` top, `▁` bottom, `▕` right) and a red accent bar.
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
            Paragraph::new("▌").style(fg(CP_RED)),
            Rect::new(area.x, area.y + dy, 1, 1),
        );
    }
}

fn draw_footer(f: &mut Frame, area: Rect, app: &HomeScreen) {
    f.render_widget(
        Paragraph::new(rule(area.width)).style(fg(RULE)),
        Rect::new(area.x, area.y, area.width, 1),
    );

    f.render_widget(
        Paragraph::new(Line::from(vec![
            Span::styled("> ", bold(CP_YELLOW)),
            Span::styled(&app.message, fg(CP_CYAN)),
        ])),
        Stage::new(area).content(area.y + 1, 1),
    );
    let accent = area.width.min(16);
    f.render_widget(
        Paragraph::new("━".repeat(accent as usize)).style(fg(CP_RED)),
        Rect::new(area.right() - accent, area.y, accent, 1),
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
    fn test_words_render_in_box() {
        let mut screen = HomeScreen::new();
        screen.set_words(
            ["alpha", "bravo", "charlie", "delta", "echo"]
                .map(String::from)
                .to_vec(),
        );
        let text = render(120, 36, &mut screen, true, 0);
        assert!(text.contains("ACCESS KEY"));
        for word in ["ALPHA", "BRAVO", "CHARLIE", "DELTA", "ECHO"] {
            assert!(text.contains(word), "missing {word}");
        }
        // Common window height: the left side must survive the extra box rows.
        let text = render(120, 30, &mut screen, true, 0);
        assert!(text.contains(GHOST_LOGO[0]));
        assert!(text.contains("ALPHA"));
        for (w, h) in [(240, 60), (100, 30), (80, 24), (60, 18)] {
            render(w, h, &mut screen, false, 2);
        }
    }

    #[test]
    fn test_small_terminals_show_notice() {
        let mut screen = HomeScreen::new();
        assert!(render(50, 15, &mut screen, true, 0).contains("too small"));
    }

    #[test]
    fn test_big_highlight_at_32_rows() {
        let mut screen = HomeScreen::new();
        // The boxed outline marks the big 3-row highlight.
        assert!(render(140, 32, &mut screen, true, 0).contains(&"▔".repeat(20)));
        // Shorter windows (2-row slots) keep the same big highlight, for every item.
        for idx in 0..5 {
            screen.select_index(idx);
            assert!(render(140, 24, &mut screen, true, 0).contains(&"▔".repeat(20)));
        }
    }

    #[test]
    fn test_menu_spacing_at_27_rows() {
        let mut screen = HomeScreen::new();
        let text = render(140, 27, &mut screen, true, 0);
        let row_of = |name: &str| text.lines().position(|l| l.contains(name)).unwrap();
        assert_eq!(row_of("SIGNAL MAP") - row_of("NIGHTFALL"), 3);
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
