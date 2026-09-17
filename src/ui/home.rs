use ratatui::{
    layout::{Alignment, Constraint, Direction, Layout, Rect},
    style::{Color, Modifier, Style},
    text::{Line, Span},
    widgets::{Block, Borders, List, ListItem, ListState, Paragraph},
    Frame,
};

/// One row in the right-hand menu.
pub struct MenuOption {
    pub number: &'static str,
    pub label: &'static str,
    pub description: &'static str,
}

/// All the state the home screen needs to remember between frames.
pub struct HomeScreen {
    pub menu_state: ListState,
    pub options: Vec<MenuOption>,
}

impl HomeScreen {
    pub fn new() -> Self {
        let mut menu_state = ListState::default();
        menu_state.select(Some(0));

        let options = vec![
            MenuOption { number: "01", label: "NIGHTFALL", description: "enter the quiet layer" },
            MenuOption { number: "02", label: "SIGNAL MAP", description: "trace active frequencies" },
            MenuOption { number: "03", label: "BLACKBOX", description: "open sealed archives" },
            MenuOption { number: "04", label: "GHOST PROTOCOL", description: "initialize stealth mode" },
            MenuOption { number: "05", label: "EXIT NODE", description: "sever the connection" },
        ];

        HomeScreen { menu_state, options }
    }

    pub fn select_next(&mut self) {
        let count = self.options.len();
        let next = match self.menu_state.selected() {
            Some(i) => (i + 1) % count,
            None => 0,
        };
        self.menu_state.select(Some(next));
    }

    pub fn select_previous(&mut self) {
        let count = self.options.len();
        let prev = match self.menu_state.selected() {
            Some(0) | None => count - 1,
            Some(i) => i - 1,
        };
        self.menu_state.select(Some(prev));
    }

    pub fn selected_label(&self) -> &'static str {
        match self.menu_state.selected() {
            Some(i) => self.options[i].label,
            None => "",
        }
    }
}

// --- Palette, matched to the mockup instead of terminal defaults ---
const NAVY: Color = Color::Rgb(10, 14, 26);     // the actual page background
const CYAN: Color = Color::Cyan;
const DIM_CYAN: Color = Color::Rgb(40, 70, 90); // dividers / faint borders
const PINK: Color = Color::Rgb(255, 60, 120);
const GRAY: Color = Color::Rgb(140, 150, 165);  // non-selected menu text
const FAINT: Color = Color::Rgb(90, 100, 115);  // footer / stats labels

pub fn draw_home(frame: &mut Frame, area: Rect, home: &mut HomeScreen) {
    let backdrop = Block::default().style(Style::default().bg(NAVY));
    frame.render_widget(backdrop, area);

    let outer_block = Block::default()
        .borders(Borders::ALL)
        .border_style(Style::default().fg(CYAN))
        .style(Style::default().bg(NAVY));
    let inner = outer_block.inner(area);
    frame.render_widget(outer_block, area);

    let rows = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(3), // header (text + its own bottom divider)
            Constraint::Min(0),    // body
            Constraint::Length(3), // outer status footer (its own top divider)
        ])
        .split(inner);

    draw_header(frame, rows[0]);
    draw_body(frame, rows[1], home);
    draw_outer_footer(frame, rows[2]);
}

fn draw_header(frame: &mut Frame, area: Rect) {
    let block = Block::default()
        .borders(Borders::BOTTOM)
        .border_style(Style::default().fg(DIM_CYAN));
    let content = block.inner(area);
    frame.render_widget(block, area);

    let cols = Layout::default()
        .direction(Direction::Horizontal)
        .constraints([Constraint::Min(0), Constraint::Length(20)])
        .split(content);

    let brand = Paragraph::new(Line::from(vec![
        Span::styled(" GN ", Style::default().fg(Color::Black).bg(CYAN).add_modifier(Modifier::BOLD)),
        Span::raw("  "),
        Span::styled("GHOST NETWORK", Style::default().fg(CYAN).add_modifier(Modifier::BOLD)),
    ]));
    frame.render_widget(brand, cols[0]);

    let status = Paragraph::new(Line::from(vec![
        Span::styled("● ", Style::default().fg(CYAN)),
        Span::styled("SECURE CHANNEL", Style::default().fg(GRAY)),
    ]))
    .alignment(Alignment::Right);
    frame.render_widget(status, cols[1]);
}

fn draw_outer_footer(frame: &mut Frame, area: Rect) {
    let block = Block::default()
        .borders(Borders::TOP)
        .border_style(Style::default().fg(DIM_CYAN));
    let content = block.inner(area);
    frame.render_widget(block, area);

    let cols = Layout::default()
        .direction(Direction::Horizontal)
        .constraints([Constraint::Min(0), Constraint::Length(24)])
        .split(content);

    let left = Paragraph::new("> awaiting input").style(Style::default().fg(CYAN));
    frame.render_widget(left, cols[0]);

    let right = Paragraph::new("TUI v.2.07 // NO TRACE")
        .style(Style::default().fg(FAINT))
        .alignment(Alignment::Right);
    frame.render_widget(right, cols[1]);
}

fn draw_body(frame: &mut Frame, area: Rect, home: &mut HomeScreen) {
    let cols = Layout::default()
        .direction(Direction::Horizontal)
        .constraints([Constraint::Percentage(40), Constraint::Percentage(60)])
        .split(area);

    draw_left_panel(frame, cols[0]);

    let divider = Block::default()
        .borders(Borders::LEFT)
        .border_style(Style::default().fg(DIM_CYAN));
    let right_col = divider.inner(cols[1]);
    frame.render_widget(divider, cols[1]);

    let boxed = Layout::default()
        .direction(Direction::Vertical)
        .margin(2)
        .constraints([Constraint::Min(0)])
        .split(right_col);

    draw_menu(frame, boxed[0], home);
}

fn draw_left_panel(frame: &mut Frame, area: Rect) {
    let rows = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(2),
            Constraint::Length(6),
            Constraint::Length(3),
            Constraint::Min(0),
        ])
        .split(area);

    let welcome = Paragraph::new("// WELCOME, OPERATOR")
        .style(Style::default().fg(PINK).add_modifier(Modifier::BOLD));
    frame.render_widget(welcome, rows[0]);

    let logo = Paragraph::new(
        " ▄▄▄▄▄ █   █ \n██     ██  █ \n██  ██ █ █ █ \n██   █ █  ██ \n ▀▀▀▀▀ █   █ ",
    )
    .style(Style::default().fg(CYAN).add_modifier(Modifier::BOLD));
    frame.render_widget(logo, rows[1]);

    let tagline = Paragraph::new("A quiet place for loud signals.\nChoose your entry point.")
        .style(Style::default().fg(Color::White));
    frame.render_widget(tagline, rows[2]);

    let stats = Paragraph::new("NODE          GHOST-07\nUPTIME        99.97%\nENCRYPTION    ACTIVE")
        .style(Style::default().fg(FAINT));
    frame.render_widget(stats, rows[3]);
}

fn draw_menu(frame: &mut Frame, area: Rect, home: &mut HomeScreen) {
    let menu_block = Block::default()
        .borders(Borders::ALL)
        .border_style(Style::default().fg(CYAN))
        .style(Style::default().bg(NAVY));
    let content = menu_block.inner(area);
    frame.render_widget(menu_block, area);

    let sections = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(1), // title text
            Constraint::Length(1), // divider
            Constraint::Min(0),    // list
            Constraint::Length(1), // divider
            Constraint::Length(1), // keybinds
        ])
        .split(content);

    let title = Paragraph::new("MAINFRAME // SELECT OPERATION")
        .style(Style::default().fg(GRAY));
    frame.render_widget(title, sections[0]);

    let rule = Paragraph::new("─".repeat(sections[1].width as usize))
        .style(Style::default().fg(DIM_CYAN));
    frame.render_widget(rule.clone(), sections[1]);
    frame.render_widget(rule, sections[3]);

    draw_menu_list(frame, sections[2], home);

    let keybinds = Paragraph::new(Line::from(vec![
        Span::styled("[↑↓]", Style::default().fg(CYAN).add_modifier(Modifier::BOLD)),
        Span::styled(" navigate   ", Style::default().fg(FAINT)),
        Span::styled("[ENTER]", Style::default().fg(CYAN).add_modifier(Modifier::BOLD)),
        Span::styled(" confirm   ", Style::default().fg(FAINT)),
        Span::styled("[Q]", Style::default().fg(CYAN).add_modifier(Modifier::BOLD)),
        Span::styled(" disconnect", Style::default().fg(FAINT)),
    ]))
    .alignment(Alignment::Center);
    frame.render_widget(keybinds, sections[4]);
}

fn draw_menu_list(frame: &mut Frame, area: Rect, home: &mut HomeScreen) {
    let selected = home.menu_state.selected();
    let n = home.options.len();

    // Selected row gets 2x weight so it's visibly taller; everything
    // scales to fill `area` exactly, no matter the terminal size.
    let weights: Vec<u32> = (0..n)
        .map(|i| if Some(i) == selected { 2 } else { 1 })
        .collect();
    let total: u32 = weights.iter().sum();

    let constraints: Vec<Constraint> = weights
        .iter()
        .map(|w| Constraint::Ratio(*w, total))
        .collect();

    let rows = Layout::default()
        .direction(Direction::Vertical)
        .constraints(constraints)
        .split(area);

    for (i, (opt, row)) in home.options.iter().zip(rows.iter()).enumerate() {
        draw_menu_row(frame, *row, opt, Some(i) == selected);
    }
}

fn draw_menu_row(frame: &mut Frame, area: Rect, opt: &MenuOption, is_selected: bool) {
    let width = area.width as usize;

    if is_selected {
        // Full box border, not just left-only.
        let card = Block::default()
            .borders(Borders::ALL)
            .border_style(Style::default().fg(CYAN))
            .style(Style::default().bg(Color::Rgb(20, 40, 55)));
        let inner = card.inner(area);
        frame.render_widget(card, area);

        // Heavier left accent: solid cyan bar drawn over the border's left edge.
        let accent = Rect { x: area.x, y: area.y, width: 1, height: area.height };
        frame.render_widget(Block::default().style(Style::default().bg(CYAN)), accent);

        let padded = Layout::default()
            .direction(Direction::Vertical)
            .constraints([Constraint::Min(0), Constraint::Length(1), Constraint::Min(0)])
            .split(inner);

        // Same column layout as the unselected row: no extra leading spaces.
        let number = format!("{}   ", opt.number);
        let label = format!("{:<16}", opt.label);
        let text_len = number.chars().count() + label.chars().count() + opt.description.chars().count();
        let pad = width.saturating_sub(text_len + 3);

        let line = Line::from(vec![
            Span::styled(number, Style::default().fg(DIM_CYAN)),
            Span::styled(label, Style::default().fg(Color::White).add_modifier(Modifier::BOLD)),
            Span::styled(opt.description, Style::default().fg(GRAY)),
            Span::raw(" ".repeat(pad)),
            Span::styled("▶", Style::default().fg(CYAN).add_modifier(Modifier::BOLD)),
        ]);
        frame.render_widget(Paragraph::new(line), padded[1]);
    } else {
        let left = format!("{}   {:<16}{}", opt.number, opt.label, opt.description);
        let pad = width.saturating_sub(left.chars().count() + 2);

        let line = Line::from(vec![
            Span::styled(left, Style::default().fg(GRAY)),
            Span::raw(" ".repeat(pad)),
            Span::styled("•", Style::default().fg(PINK)),
        ]);
        frame.render_widget(Paragraph::new(line), area);
    }
}