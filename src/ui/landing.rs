use ratatui::{
    Frame,
    layout::{Alignment, Constraint, Direction, Layout},
    style::{Modifier, Style},
    text::{Line, Span},
    widgets::{Block, BorderType, Borders, Paragraph},
};

use super::home::{
    CP_CYAN, CP_RED, CP_RED_DIM, CP_YELLOW, app_frame, glitch_logo, hud_corners, meter,
};

const TAGLINE: &str = "// PRIVATE • DIRECT • INVISIBLE //";
const QUIT: &str = "[ Q ] Quit";

const VERSION: &str = "v0.1.0 ";

const LOGO: &str = r#"
           ██████╗   ██╗  ██╗  ██████╗  ███████╗ ████████╗
           ██╔════╝  ██║  ██║ ██╔═══██╗ ██╔════╝ ╚══██╔══╝
        ██║  ███╗ ███████║ ██║   ██║ ███████╗    ██║
        ██║   ██║ ██╔══██║ ██║   ██║ ╚════██║    ██║
        ╚██████╔╝ ██║  ██║ ╚██████╔╝ ███████║    ██║
         ╚═════╝  ╚═╝  ╚═╝  ╚═════╝  ╚══════╝    ╚═╝
        "#;

/// `continue_hint` comes from `view_for()` in main each frame — pass
/// "" to hide the Enter hint entirely (e.g. while Checking/Downloading).
pub fn render(
    frame: &mut Frame,
    radio_on: bool,
    glitch_frame: u8,
    status: &str,
    continue_hint: &str,
) {
    let inner_area = app_frame(frame, frame.area());

    let ghost_tagline = Paragraph::new(TAGLINE)
        .alignment(Alignment::Center)
        .style(Style::default().fg(CP_CYAN).add_modifier(Modifier::BOLD));

    let connect_text = if radio_on {
        format!("◉  {}", status)
    } else {
        format!("○  {}", status)
    };

    let ghost_connect = Paragraph::new(connect_text)
        .alignment(Alignment::Center)
        .style(
            Style::default()
                .fg(if radio_on { CP_CYAN } else { CP_YELLOW })
                .add_modifier(Modifier::BOLD),
        )
        .block(
            Block::default()
                .borders(Borders::ALL)
                .border_type(BorderType::Plain)
                .border_style(Style::default().fg(CP_RED_DIM)),
        );

    // Dynamic — empty string renders as blank, so the hint only ever
    // appears when Enter is actually wired up to do something.
    let ghost_continue = Paragraph::new(continue_hint)
        .alignment(Alignment::Center)
        .style(Style::default().fg(CP_YELLOW).add_modifier(Modifier::BOLD));

    let ghost_quit = Paragraph::new(QUIT)
        .alignment(Alignment::Center)
        .style(Style::default().fg(CP_RED));

    let mut version_spans = vec![Span::styled("UPLINK ", Style::default().fg(CP_RED_DIM))];
    version_spans.extend(meter(radio_on));
    version_spans.push(Span::styled(
        format!("  {VERSION}"),
        Style::default().fg(CP_RED),
    ));
    let version = Paragraph::new(Line::from(version_spans)).alignment(Alignment::Right);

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
            Constraint::Length(3), // controls
            Constraint::Min(0),
            Constraint::Length(1), // uplink + version
        ])
        .split(inner_area);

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

    let logo: Vec<&str> = LOGO.lines().filter(|l| !l.trim().is_empty()).collect();
    glitch_logo(frame, &logo, chunks[1], glitch_frame, true);
    frame.render_widget(ghost_tagline, chunks[3]);
    frame.render_widget(ghost_connect, connecting_area[1]);
    hud_corners(frame, connecting_area[1], CP_RED, CP_RED);
    frame.render_widget(ghost_continue, controls_area[0]);
    frame.render_widget(ghost_quit, controls_area[1]);
    frame.render_widget(version, chunks[9]);
}

#[cfg(test)]
mod tests {
    use super::*;
    use ratatui::Terminal;
    use ratatui::backend::TestBackend;

    #[test]
    fn test_landing_survives_every_size() {
        for (w, h) in [
            (240, 60),
            (120, 36),
            (80, 24),
            (60, 18),
            (30, 8),
            (5, 3),
            (1, 1),
        ] {
            for glitch in 0..4 {
                let mut terminal = Terminal::new(TestBackend::new(w, h)).unwrap();
                terminal
                    .draw(|f| {
                        render(
                            f,
                            glitch % 2 == 0,
                            glitch,
                            "Yggdrasil active",
                            "[ Enter ] Continue",
                        )
                    })
                    .unwrap();
            }
        }
    }
}
