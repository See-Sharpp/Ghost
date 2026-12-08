use ratatui::{
    layout::{Alignment, Constraint, Direction, Layout, Margin, Rect},
    style::{Color, Modifier, Style},
    text::{Line, Span},
    widgets::{Block, Borders, Paragraph, Wrap},
    Frame,
};

use crate::ui::home::{
    app_frame, CP_BLACK, CP_CYAN, CP_CYAN_DIM, CP_RED, CP_RED_DIM, CP_WHITE, CP_YELLOW,
};

use crate::ui::nightfall::{Mode, NightfallScreen, Phase, SHOWN_RECENT, TIPS};

const SETUP_WIDTH: u16 = 118;
const PANEL_BG: Color = Color::Rgb(13, 16, 24);
const FIELD_BG: Color = Color::Rgb(7, 11, 18);
const SELECTED_BG: Color = Color::Rgb(13, 40, 48);
const MUTED: Color = Color::Rgb(133, 145, 164);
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
    render_setup(frame, area, screen);
}

fn render_setup(frame: &mut Frame, area: Rect, screen: &NightfallScreen) {
    let safe = Rect::new(
        area.x,
        area.y,
        area.width.saturating_sub(RAIL_MARGIN),
        area.height,
    )
    .inner(Margin::new(2, 1));
    if safe.width < 64 || safe.height < 18 {
        let height = safe.height.min(4);
        frame.render_widget(
            Paragraph::new(vec![
                Line::from(Span::styled(
                    "NIGHTFALL",
                    Style::default().fg(CP_YELLOW).add_modifier(Modifier::BOLD),
                )),
                Line::default(),
                Line::from("Resize to at least 78 x 22"),
            ])
            .alignment(Alignment::Center)
            .style(Style::default().fg(MUTED)),
            Rect::new(
                safe.x,
                safe.y + safe.height.saturating_sub(height) / 2,
                safe.width,
                height,
            ),
        );
        return;
    }
    let width = safe.width.min(SETUP_WIDTH);
    let height = safe.height.min(26);
    let stage = Rect::new(
        safe.x + (safe.width - width) / 2,
        safe.y + (safe.height - height) / 2,
        width,
        height,
    );
    let rows = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(3),
            Constraint::Length(u16::from(height >= 24)),
            Constraint::Min(0),
            Constraint::Length(1),
            Constraint::Length(if height >= 22 { 3 } else { 2 }),
            Constraint::Length(1),
        ])
        .split(stage);

    render_setup_header(frame, rows[0]);
    let columns = Layout::default()
        .direction(Direction::Horizontal)
        .constraints([
            Constraint::Ratio(3, 5),
            Constraint::Length(2),
            Constraint::Ratio(2, 5),
        ])
        .split(rows[2]);
    render_connection_panel(frame, columns[0], screen);
    render_recent(frame, columns[2], screen);

    let tip = Block::default()
        .borders(Borders::TOP)
        .border_style(Style::default().fg(CP_RED_DIM))
        .title(Span::styled(" TIP ", Style::default().fg(CP_YELLOW)));
    let tip_area = tip.inner(rows[4]);
    frame.render_widget(tip, rows[4]);
    frame.render_widget(
        Paragraph::new(TIPS[screen.tip % TIPS.len()])
            .wrap(Wrap { trim: true })
            .style(Style::default().fg(MUTED)),
        tip_area,
    );
    render_setup_keys(frame, rows[5], screen);
}

fn render_setup_header(frame: &mut Frame, area: Rect) {
    let block = Block::default()
        .borders(Borders::BOTTOM)
        .border_style(Style::default().fg(CP_RED_DIM));
    let inner = block.inner(area);
    frame.render_widget(block, area);
    frame.render_widget(
        Paragraph::new("N I G H T F A L L")
            .style(Style::default().fg(CP_YELLOW).add_modifier(Modifier::BOLD)),
        inner,
    );
}

fn render_connection_panel(frame: &mut Frame, area: Rect, screen: &NightfallScreen) {
    let block = Block::default()
        .title(" CONNECTION ")
        .borders(Borders::ALL)
        .border_style(Style::default().fg(CP_CYAN_DIM))
        .title_style(Style::default().fg(CP_CYAN).add_modifier(Modifier::BOLD))
        .style(Style::default().bg(PANEL_BG));
    let inner = block.inner(area).inner(Margin::new(1, 0));
    frame.render_widget(block, area);
    let roomy = inner.height >= 13;
    let rows = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(1),
            Constraint::Length(if roomy { 2 } else { 1 }),
            Constraint::Length(if screen.mode == Mode::Connect { 3 } else { 4 }),
            Constraint::Length(1),
            Constraint::Min(0),
            Constraint::Length(if inner.height < 10 { 1 } else { 2 }),
            Constraint::Length(1),
        ])
        .split(inner);
    let active = Style::default()
        .fg(CP_BLACK)
        .bg(CP_YELLOW)
        .add_modifier(Modifier::BOLD);
    let inactive = Style::default().fg(MUTED);
    let (connect, listen) = if screen.mode == Mode::Connect {
        (active, inactive)
    } else {
        (inactive, active)
    };
    frame.render_widget(
        Paragraph::new(Line::from(vec![
            Span::styled(" CONNECT ", connect),
            Span::raw("  "),
            Span::styled(" LISTEN ", listen),
        ])),
        rows[0],
    );
    if screen.mode == Mode::Connect {
        render_peer_code(frame, rows[2], screen);
        let count = screen.peer_input.split_whitespace().count();
        let mut progress = Vec::new();
        for index in 0..5 {
            progress.push(Span::styled(
                "━━ ",
                Style::default().fg(if index < count { CP_CYAN } else { CP_CYAN_DIM }),
            ));
        }
        progress.push(Span::styled(
            format!(" {count}/5"),
            Style::default().fg(if count > 5 { CP_RED } else { MUTED }),
        ));
        frame.render_widget(Paragraph::new(Line::from(progress)), rows[3]);
    } else {
        let block = Block::default()
            .title(" YOUR CODE ")
            .borders(Borders::ALL)
            .border_style(Style::default().fg(CP_CYAN))
            .style(Style::default().bg(FIELD_BG));
        let words = screen
            .my_code
            .split_whitespace()
            .enumerate()
            .flat_map(|(index, word)| {
                [
                    Span::styled(
                        word,
                        Style::default()
                            .fg(if index % 2 == 0 { CP_YELLOW } else { CP_CYAN })
                            .add_modifier(Modifier::BOLD),
                    ),
                    Span::raw(" "),
                ]
            })
            .collect::<Vec<_>>();
        frame.render_widget(
            Paragraph::new(Line::from(words))
                .wrap(Wrap { trim: true })
                .block(block),
            rows[2],
        );
    }
    if screen.invalid || screen.phase == Phase::Waiting {
        frame.render_widget(
            Paragraph::new(screen.status.as_str())
                .style(Style::default().fg(if screen.invalid { CP_RED } else { CP_CYAN }))
                .wrap(Wrap { trim: true }),
            rows[5],
        );
    }
    if screen.phase == Phase::Waiting {
        return;
    }
    let action = if screen.mode == Mode::Connect {
        " ENTER  /  CONNECT "
    } else {
        " ENTER  /  LISTEN "
    };
    frame.render_widget(
        Paragraph::new(Line::from(Span::styled(
            action,
            Style::default()
                .fg(CP_BLACK)
                .bg(CP_YELLOW)
                .add_modifier(Modifier::BOLD),
        ))),
        rows[6],
    );
}

fn render_peer_code(frame: &mut Frame, area: Rect, screen: &NightfallScreen) {
    frame.render_widget(Block::default().style(Style::default().bg(FIELD_BG)), area);
    if screen.phase == Phase::Setup {
        render_input(
            frame,
            area,
            " 5-WORD CODE ",
            &screen.peer_input,
            screen.peer_input.len(),
            screen.invalid,
        );
    } else {
        frame.render_widget(
            Paragraph::new(screen.peer_input.as_str())
                .style(Style::default().fg(MUTED))
                .block(
                    Block::default()
                        .title(" 5-WORD CODE ")
                        .borders(Borders::ALL)
                        .border_style(Style::default().fg(CP_CYAN_DIM)),
                ),
            area,
        );
    }
}

fn render_recent(frame: &mut Frame, area: Rect, screen: &NightfallScreen) {
    let block = Block::default()
        .title(" RECENT PEERS ")
        .borders(Borders::ALL)
        .border_style(Style::default().fg(CP_RED_DIM))
        .title_style(Style::default().fg(CP_RED).add_modifier(Modifier::BOLD))
        .style(Style::default().bg(PANEL_BG));
    let inner = block.inner(area).inner(Margin::new(1, 0));
    frame.render_widget(block, area);
    if screen.recent.is_empty() {
        let height = inner.height.min(3);
        frame.render_widget(
            Paragraph::new(vec![
                Line::from(Span::styled("── / / ──", Style::default().fg(CP_CYAN_DIM))),
                Line::default(),
                Line::from(Span::styled(
                    "No past connections",
                    Style::default().fg(CP_WHITE),
                )),
            ])
            .alignment(Alignment::Center)
            .wrap(Wrap { trim: true }),
            Rect::new(
                inner.x,
                inner.y + inner.height.saturating_sub(height) / 2,
                inner.width,
                height,
            ),
        );
    } else {
        let slots = Layout::default()
            .direction(Direction::Vertical)
            .constraints(vec![
                Constraint::Ratio(1, SHOWN_RECENT as u32);
                SHOWN_RECENT
            ])
            .split(inner);
        for (index, code) in screen.recent.iter().take(SHOWN_RECENT).enumerate() {
            let selected = screen.recent_selected == Some(index)
                && screen.mode == Mode::Connect
                && screen.phase == Phase::Setup;
            let slot = slots[index];
            let slot = Rect::new(
                slot.x,
                slot.y,
                slot.width,
                slot.height - u16::from(slot.height > 3),
            );
            let background = if selected { SELECTED_BG } else { PANEL_BG };
            frame.render_widget(
                Block::default().style(Style::default().bg(background)),
                slot,
            );
            let columns = Layout::default()
                .direction(Direction::Horizontal)
                .constraints([Constraint::Length(3), Constraint::Min(0)])
                .split(slot);
            frame.render_widget(
                Paragraph::new(format!("{}{}", if selected { "›" } else { " " }, index + 1))
                    .style(Style::default().fg(if selected { CP_CYAN } else { CP_RED })),
                columns[0],
            );
            frame.render_widget(
                Paragraph::new(code.to_uppercase())
                    .wrap(Wrap { trim: true })
                    .style(Style::default().fg(if selected { CP_CYAN } else { CP_WHITE })),
                columns[1],
            );
        }
    }
}

fn render_setup_keys(frame: &mut Frame, area: Rect, screen: &NightfallScreen) {
    let key = Style::default()
        .fg(CP_BLACK)
        .bg(CP_CYAN)
        .add_modifier(Modifier::BOLD);
    let label = Style::default().fg(MUTED);
    let mut spans = if screen.phase == Phase::Waiting {
        vec![Span::styled(" ESC ", key), Span::styled(" Cancel", label)]
    } else {
        vec![Span::styled(" TAB ", key), Span::styled(" Mode   ", label)]
    };
    if screen.phase != Phase::Waiting {
        if screen.mode == Mode::Connect && !screen.recent.is_empty() {
            spans.extend([Span::styled(" ↑↓ ", key), Span::styled(" Recent   ", label)]);
        }
        spans.extend([Span::styled(" ESC ", key), Span::styled(" Back", label)]);
    }
    frame.render_widget(Paragraph::new(Line::from(spans)), area);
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
