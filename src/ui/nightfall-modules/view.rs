use ratatui::{
    layout::{Alignment, Constraint, Direction, Layout, Rect},
    style::{Modifier, Style},
    text::{Line, Span},
    widgets::{Block, Borders, Paragraph, Tabs, Wrap},
    Frame,
};

use crate::ui::home::{app_frame, CP_CYAN, CP_RED, CP_RED_DIM, CP_WHITE, CP_YELLOW};

use crate::ui::nightfall::{Mode, NightfallScreen, Phase, CHAT_PORT};

fn render_input(frame: &mut Frame, area: Rect, title: &str, input: &str, invalid: bool) {
    let block = Block::default()
        .title(title)
        .borders(Borders::ALL)
        .border_style(Style::default().fg(if invalid { CP_RED } else { CP_CYAN }));
    let inner = block.inner(area);
    let width = inner.width.saturating_sub(1) as usize;
    let visible = &input[input.len().saturating_sub(width)..];
    frame.render_widget(
        Paragraph::new(visible)
            .style(Style::default().fg(CP_WHITE))
            .block(block),
        area,
    );
    if inner.width > 0 && inner.height > 0 {
        frame.set_cursor_position((inner.x + visible.len() as u16, inner.y));
    }
}

pub fn render(frame: &mut Frame, screen: &NightfallScreen) {
    let area = app_frame(frame, frame.area());
    if matches!(screen.phase, Phase::Chat | Phase::Closed) {
        render_chat(frame, area, screen);
        return;
    }
    let columns = Layout::default()
        .direction(Direction::Horizontal)
        .constraints([
            Constraint::Min(0),
            Constraint::Length(area.width.min(72)),
            Constraint::Min(0),
        ])
        .split(area);
    let rows = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Min(0),
            Constraint::Length(1),
            Constraint::Length(1),
            Constraint::Length(2),
            Constraint::Length(3),
            Constraint::Length(3),
            Constraint::Length(1),
            Constraint::Min(0),
        ])
        .split(columns[1]);

    frame.render_widget(
        Paragraph::new("NIGHTFALL")
            .alignment(Alignment::Center)
            .style(Style::default().fg(CP_YELLOW).add_modifier(Modifier::BOLD)),
        rows[1],
    );

    frame.render_widget(
        Tabs::new(vec!["Listen", "Connect"])
            .select(if screen.mode == Mode::Listen { 0 } else { 1 })
            .style(Style::default().fg(CP_WHITE))
            .highlight_style(Style::default().fg(CP_YELLOW).add_modifier(Modifier::BOLD)),
        rows[2],
    );

    frame.render_widget(
        Paragraph::new(screen.local_address.as_str())
            .style(Style::default().fg(CP_WHITE))
            .wrap(Wrap { trim: true }),
        rows[3],
    );
    if screen.mode == Mode::Connect && screen.phase == Phase::Setup {
        render_input(frame, rows[4], " Peer IPv6 ", &screen.ipv6, screen.invalid);
    } else {
        frame.render_widget(
            Paragraph::new(format!("TCP / IPv6   Port {CHAT_PORT}"))
                .style(Style::default().fg(CP_WHITE)),
            rows[4],
        );
    }

    frame.render_widget(
        Paragraph::new(screen.status.as_str())
            .style(Style::default().fg(if screen.invalid { CP_RED } else { CP_CYAN }))
            .wrap(Wrap { trim: true }),
        rows[5],
    );
    frame.render_widget(
        Paragraph::new(if screen.phase == Phase::Waiting {
            "[ Esc ] Cancel"
        } else {
            "[ Tab ] Mode    [ Enter ] Start    [ Esc ] Back"
        })
        .alignment(Alignment::Center)
        .style(Style::default().fg(CP_RED_DIM)),
        rows[6],
    );
}

fn render_chat(frame: &mut Frame, area: Rect, screen: &NightfallScreen) {
    let rows = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(1),
            Constraint::Length(3),
            Constraint::Min(0),
            Constraint::Length(3),
            Constraint::Length(1),
        ])
        .split(area);
    frame.render_widget(
        Paragraph::new("NIGHTFALL")
            .style(Style::default().fg(CP_YELLOW).add_modifier(Modifier::BOLD)),
        rows[0],
    );
    frame.render_widget(
        Paragraph::new(screen.status.as_str())
            .style(Style::default().fg(if screen.invalid { CP_RED } else { CP_CYAN }))
            .wrap(Wrap { trim: true }),
        rows[1],
    );
    let lines: Vec<Line> = screen
        .history
        .iter()
        .map(|(sent, message)| {
            Line::from(vec![
                Span::styled(
                    if *sent { "You: " } else { "Peer: " },
                    Style::default().fg(if *sent { CP_YELLOW } else { CP_CYAN }),
                ),
                Span::styled(message.as_str(), Style::default().fg(CP_WHITE)),
            ])
        })
        .collect();
    let transcript = Paragraph::new(lines).wrap(Wrap { trim: false });
    let bottom = transcript
        .line_count(rows[2].width)
        .saturating_sub(rows[2].height as usize)
        .min(u16::MAX as usize) as u16;
    frame.render_widget(
        transcript.scroll((bottom.saturating_sub(screen.scroll_back), 0)),
        rows[2],
    );
    if screen.phase == Phase::Chat {
        render_input(frame, rows[3], " Message ", &screen.input, false);
    }
    frame.render_widget(
        Paragraph::new(if screen.phase == Phase::Chat {
            "[ Enter ] Send    [ PgUp / PgDn ] History    [ Esc ] Disconnect"
        } else {
            "[ Enter ] Retry    [ Esc ] Back"
        })
        .style(Style::default().fg(CP_RED_DIM)),
        rows[4],
    );
}
