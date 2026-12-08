use ratatui::{
    layout::{Alignment, Constraint, Direction, Layout, Rect},
    style::{Modifier, Style},
    text::{Line, Span},
    widgets::{Block, Borders, Paragraph, Tabs, Wrap},
    Frame,
};

use crate::ui::home::{app_frame, CP_CYAN, CP_RED, CP_RED_DIM, CP_WHITE, CP_YELLOW};

use crate::ui::nightfall::{Mode, NightfallScreen, Phase, CHAT_PORT};

const SETUP_WIDTH: u16 = 72;
const EXPANDED_HEADER_WIDTH: u16 = 54;
const RAIL_MARGIN: u16 = 3;
const IPV4_INDICATOR: &str = "[IPv4]";
const IPV6_INDICATOR: &str = "[IPv6]";
const TRANSPORT_INDICATOR_WIDTH: u16 = 6;

fn render_input(
    frame: &mut Frame,
    area: Rect,
    title: &str,
    input: &str,
    cursor: usize,
    invalid: bool,
) {
    let block = Block::default()
        .title(title)
        .borders(Borders::ALL)
        .border_style(Style::default().fg(if invalid { CP_RED } else { CP_CYAN }));
    let inner = block.inner(area);
    let width = inner.width.saturating_sub(1) as usize;
    let start = cursor
        .saturating_sub(width)
        .min(input.len().saturating_sub(width));
    let end = (start + width).min(input.len());
    let visible = &input[start..end];
    frame.render_widget(
        Paragraph::new(visible)
            .style(Style::default().fg(CP_WHITE))
            .block(block),
        area,
    );
    if inner.width > 0 && inner.height > 0 {
        let cursor_column = cursor.saturating_sub(start).min(width) as u16;
        frame.set_cursor_position((inner.x + cursor_column, inner.y));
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
            Constraint::Length(area.width.min(SETUP_WIDTH)),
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
        Paragraph::new("Nightfall")
            .alignment(Alignment::Center)
            .style(Style::default().fg(CP_YELLOW).add_modifier(Modifier::BOLD)),
        Rect::new(area.x, area.y + 1, area.width, 1),
    );

    frame.render_widget(
        Tabs::new(vec!["Listen", "Connect"])
            .select(if screen.mode == Mode::Listen { 0 } else { 1 })
            .padding("", "")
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
        render_input(
            frame,
            rows[4],
            " Peer code or IPv6 ",
            &screen.ipv6,
            screen.ipv6.len(),
            screen.invalid,
        );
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
            Constraint::Length(2),
            Constraint::Min(0),
            Constraint::Length(3),
            Constraint::Length(1),
        ])
        .split(area);
    let rail_safe_width = area.width.saturating_sub(RAIL_MARGIN);
    render_chat_header(
        frame,
        Rect::new(rows[0].x, rows[0].y, rail_safe_width, rows[0].height),
        screen,
    );

    let transcript_area = Rect::new(rows[1].x, rows[1].y, rail_safe_width, rows[1].height);
    render_messages(frame, transcript_area, screen);
    if screen.phase == Phase::Chat {
        render_input(
            frame,
            rows[2],
            " Message ",
            &screen.input,
            screen.input_cursor,
            false,
        )
    }
    let footer = Layout::default()
        .direction(Direction::Horizontal)
        .constraints([
            Constraint::Min(0),
            Constraint::Length(if screen.phase == Phase::Chat {
                TRANSPORT_INDICATOR_WIDTH
            } else {
                0
            }),
        ])
        .split(rows[3]);
    frame.render_widget(
        Paragraph::new(if screen.phase == Phase::Chat {
            "[ Enter ] Send    [ PgUp / PgDn ] History    [ Esc ] Disconnect"
        } else {
            "[ Enter ] Retry    [ Esc ] Back"
        })
        .style(Style::default().fg(CP_RED_DIM)),
        footer[0],
    );
    if screen.phase == Phase::Chat {
        let label = if screen.transport.starts_with("Direct IPv4") {
            IPV4_INDICATOR
        } else {
            IPV6_INDICATOR
        };
        frame.render_widget(
            Paragraph::new(label)
                .alignment(Alignment::Right)
                .style(Style::default().fg(CP_RED_DIM).add_modifier(Modifier::DIM)),
            footer[1],
        );
    }
}

fn render_messages(frame: &mut Frame, area: Rect, screen: &NightfallScreen) {
    let mut lines = Vec::new();
    for (sent, message) in &screen.history {
        let (label, color, alignment) = if *sent {
            ("LOCAL ▶", CP_YELLOW, Alignment::Right)
        } else {
            ("◀ REMOTE", CP_CYAN, Alignment::Left)
        };
        let label_style = Style::default().fg(color).add_modifier(Modifier::BOLD);
        lines.push(Line::from(Span::styled(label, label_style)).alignment(alignment));
        lines.push(Line::from(Span::styled("│", Style::default().fg(color))).alignment(alignment));
        lines.push(
            Line::from(vec![
                Span::styled("└─ ", Style::default().fg(color)),
                Span::styled(message.as_str(), Style::default().fg(CP_WHITE)),
            ])
            .alignment(alignment),
        );
        lines.push(Line::default());
    }
    let transcript = Paragraph::new(lines).wrap(Wrap { trim: true });
    let bottom = transcript
        .line_count(area.width)
        .saturating_sub(area.height as usize)
        .min(u16::MAX as usize) as u16;
    frame.render_widget(
        transcript.scroll((bottom.saturating_sub(screen.scroll_back), 0)),
        area,
    );
}

fn render_chat_header(frame: &mut Frame, area: Rect, screen: &NightfallScreen) {
    let title_style = Style::default().fg(CP_YELLOW).add_modifier(Modifier::BOLD);
    let status_style = Style::default().fg(CP_CYAN).add_modifier(Modifier::BOLD);
    let (session, peer) = if screen.phase == Phase::Chat {
        ("SESSION: ACTIVE", "PEER: CONNECTED")
    } else if screen.invalid {
        ("SESSION: CLOSED", "PEER: FAILED")
    } else {
        ("SESSION: CLOSED", "PEER: DISCONNECTED")
    };

    if area.width >= EXPANDED_HEADER_WIDTH {
        let columns = Layout::default()
            .direction(Direction::Horizontal)
            .constraints([
                Constraint::Ratio(1, 3),
                Constraint::Ratio(1, 3),
                Constraint::Ratio(1, 3),
            ])
            .split(Rect::new(area.x, area.y, area.width, 1));
        frame.render_widget(Paragraph::new("NIGHTFALL").style(title_style), columns[0]);
        frame.render_widget(
            Paragraph::new(session)
                .alignment(Alignment::Center)
                .style(status_style),
            columns[1],
        );
        frame.render_widget(
            Paragraph::new(peer)
                .alignment(Alignment::Right)
                .style(status_style),
            columns[2],
        );
        frame.render_widget(
            Paragraph::new(screen.transport.as_str()).style(Style::default().fg(CP_RED_DIM)),
            Rect::new(area.x, area.y + 1, area.width, 1),
        );
    } else {
        frame.render_widget(
            Paragraph::new("NIGHTFALL").style(title_style),
            Rect::new(area.x, area.y, area.width, 1),
        );
        let status = format!(
            "{}  {}",
            session.trim_start_matches("SESSION: "),
            peer.trim_start_matches("PEER: ")
        );
        frame.render_widget(
            Paragraph::new(status).style(status_style),
            Rect::new(area.x, area.y + 1, area.width, 1),
        );
    }
}
