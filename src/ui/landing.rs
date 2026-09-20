use ratatui::{
    layout::{Alignment, Constraint, Direction, Layout, Rect},
    style::{Color, Modifier, Style},
    widgets::{Block, BorderType, Borders, Paragraph},
    Frame,
};

const TAGLINE: &str = "// PRIVATE • DIRECT • INVISIBLE //";
const QUIT: &str = "[ Q ] Quit";

const HEADER: &str = " GHOST NETWORK TERMINAL";
const VERSION: &str = "v0.1.0 ";

const LOGO: &str = r#"
           ██████╗   ██╗  ██╗  ██████╗  ███████╗ ████████╗
           ██╔════╝  ██║  ██║ ██╔═══██╗ ██╔════╝ ╚══██╔══╝
        ██║  ███╗ ███████║ ██║   ██║ ███████╗    ██║
        ██║   ██║ ██╔══██║ ██║   ██║ ╚════██║    ██║
        ╚██████╔╝ ██║  ██║ ╚██████╔╝ ███████║    ██║
         ╚═════╝  ╚═╝  ╚═╝  ╚═════╝  ╚══════╝    ╚═╝
        "#;

const NEON_CYAN: Color = Color::Rgb(0, 255, 255);
const NEON_PINK: Color = Color::Rgb(255, 0, 170);
const NEON_PURPLE: Color = Color::Rgb(170, 0, 255);
const DARK_BG: Color = Color::Rgb(20, 12, 32);
const NEON_YELLOW: Color = Color::Rgb(255, 220, 0);
const NEON_RED: Color = Color::Rgb(255, 55, 55);
const NEON_GREEN: Color = Color::Rgb(0, 255, 140);
const CYBER_BLUE: Color = Color::Rgb(40, 130, 255);
const HOT_ORANGE: Color = Color::Rgb(255, 120, 40);
const CYBER_WHITE: Color = Color::Rgb(220, 255, 255);

/// `continue_hint` is derived from App::landing_view() each frame — pass
/// "" to hide the Enter hint entirely (e.g. while Checking/Downloading).
pub fn render(
    frame: &mut Frame,
    radio_on: bool,
    glitch_frame: u8,
    status: &str,
    continue_hint: &str,
) {
    let block = Block::default()
        .borders(Borders::ALL)
        .style(Style::default().bg(DARK_BG))
        .border_type(BorderType::Double)
        .border_style(Style::default().fg(NEON_CYAN));

    let terminal_area = frame.area();

    let outer_layout = Layout::default()
        .direction(Direction::Horizontal)
        .constraints([
            Constraint::Percentage(5),
            Constraint::Percentage(90),
            Constraint::Percentage(5),
        ])
        .split(terminal_area);

    let vertical_layout = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Percentage(5),
            Constraint::Percentage(90),
            Constraint::Percentage(5),
        ])
        .split(outer_layout[1]);

    let area = vertical_layout[1];
    let inner_area = block.inner(area);

    let logo_color = match glitch_frame {
        1 => NEON_CYAN,
        2 => CYBER_BLUE,
        3 => NEON_PURPLE,
        _ => NEON_PINK,
    };

    let ghost_logo = Paragraph::new(LOGO)
        .alignment(Alignment::Center)
        .style(Style::default().fg(logo_color).add_modifier(Modifier::BOLD));

    let ghost_tagline = Paragraph::new(TAGLINE).alignment(Alignment::Center).style(
        Style::default()
            .fg(NEON_YELLOW)
            .add_modifier(Modifier::BOLD),
    );

    let connect_text = if radio_on {
        format!("◉  {}", status)
    } else {
        format!("○  {}", status)
    };

    let ghost_connect = Paragraph::new(connect_text)
        .alignment(Alignment::Center)
        .style(
            Style::default()
                .fg(if radio_on { NEON_GREEN } else { HOT_ORANGE })
                .add_modifier(Modifier::BOLD),
        )
        .block(
            Block::default()
                .borders(Borders::ALL)
                .border_type(BorderType::Double)
                .border_style(Style::default().fg(NEON_CYAN)),
        );

    // Dynamic — empty string renders as blank, so the hint only ever
    // appears when Enter is actually wired up to do something.
    let ghost_continue = Paragraph::new(continue_hint)
        .alignment(Alignment::Center)
        .style(Style::default().fg(NEON_PURPLE));

    let ghost_quit = Paragraph::new(QUIT)
        .alignment(Alignment::Center)
        .style(Style::default().fg(NEON_RED));

    let header = Paragraph::new(HEADER).alignment(Alignment::Left).style(
        Style::default()
            .fg(CYBER_WHITE)
            .add_modifier(Modifier::BOLD),
    );

    let version = Paragraph::new(VERSION)
        .alignment(Alignment::Right)
        .style(Style::default().fg(CYBER_WHITE));

    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(2), // top space
            Constraint::Length(6), // logo
            Constraint::Length(2), // space
            Constraint::Length(1), // tagline
            Constraint::Length(2), // space
            Constraint::Length(3), // connect
            Constraint::Length(3), // space
            Constraint::Length(3),
            Constraint::Min(0),
            Constraint::Length(1),
        ])
        .split(inner_area);

    let logo_area = match glitch_frame {
        1 => Rect {
            x: chunks[1].x.saturating_sub(1),
            y: chunks[1].y,
            width: chunks[1].width,
            height: chunks[1].height,
        },

        2 => Rect {
            x: chunks[1].x.saturating_add(2),
            y: chunks[1].y,
            width: chunks[1].width.saturating_sub(2),
            height: chunks[1].height,
        },

        3 => Rect {
            x: chunks[1].x.saturating_add(1),
            y: chunks[1].y.saturating_add(1),
            width: chunks[1].width.saturating_sub(1),
            height: chunks[1].height.saturating_sub(1),
        },

        _ => chunks[1],
    };

    let header_area = Layout::default()
        .direction(Direction::Horizontal)
        .constraints([Constraint::Percentage(50), Constraint::Percentage(50)])
        .split(chunks[9]);

    let connecting_area = Layout::default()
        .direction(Direction::Horizontal)
        .constraints([
            Constraint::Percentage(30),
            Constraint::Percentage(40),
            Constraint::Percentage(30),
        ])
        .split(chunks[5]);

    let controls_container = Layout::default()
        .direction(Direction::Horizontal)
        .constraints([
            Constraint::Percentage(30),
            Constraint::Percentage(40),
            Constraint::Percentage(30),
        ])
        .split(chunks[7]);

    let controls_area = Layout::default()
        .direction(Direction::Horizontal)
        .constraints([Constraint::Percentage(50), Constraint::Percentage(50)])
        .split(controls_container[1]);

    frame.render_widget(block, area);
    frame.render_widget(ghost_logo, logo_area);
    frame.render_widget(ghost_tagline, chunks[3]);
    frame.render_widget(ghost_connect, connecting_area[1]);
    frame.render_widget(ghost_continue, controls_area[0]);
    frame.render_widget(ghost_quit, controls_area[1]);
    frame.render_widget(header, header_area[0]);
    frame.render_widget(version, header_area[1]);
}
