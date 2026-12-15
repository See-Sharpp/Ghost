use crossterm::event::KeyCode;
use ratatui::{
    layout::{Alignment, Constraint, Direction, Layout, Margin, Rect},
    style::{Color, Modifier, Style},
    text::{Line, Span, Text},
    widgets::{Block, Borders, Cell, Paragraph, Row, Table, TableState},
    Frame,
};

use crate::peers::store_peers::{self, StoredPeer};

use super::home::{
    app_frame, CP_BLACK, CP_CYAN, CP_CYAN_DIM, CP_RED, CP_RED_DIM, CP_WHITE, CP_YELLOW,
};

const MUTED: Color = Color::Rgb(133, 145, 164);
const ALIAS_LIMIT: usize = 128;

pub struct PastConnectionsScreen {
    peers: Vec<StoredPeer>,
    table: TableState,
    editing: bool,
    alias_input: String,
    message: String,
    invalid: bool,
}

impl PastConnectionsScreen {
    pub fn new() -> Self {
        Self {
            peers: Vec::new(),
            table: TableState::default(),
            editing: false,
            alias_input: String::new(),
            message: String::new(),
            invalid: false,
        }
    }

    pub fn open(&mut self) {
        self.load(store_peers::list_peers());
    }

    fn load(&mut self, peers: anyhow::Result<Vec<StoredPeer>>) {
        self.editing = false;
        self.alias_input.clear();
        self.message.clear();
        self.invalid = false;
        self.peers = match peers {
            Ok(mut peers) => {
                peers.reverse();
                peers
            }
            Err(error) => {
                self.message = format!("Could not load peers: {error:#}");
                self.invalid = true;
                Vec::new()
            }
        };
        self.table =
            TableState::default().with_selected(if self.peers.is_empty() { None } else { Some(0) });
    }

    pub fn handle_key(&mut self, key: KeyCode) -> bool {
        self.handle_key_with_save(key, store_peers::modify_peer_alias)
    }

    fn handle_key_with_save(
        &mut self,
        key: KeyCode,
        save: impl FnOnce(Vec<String>, String) -> anyhow::Result<String>,
    ) -> bool {
        if self.editing {
            match key {
                KeyCode::Esc => {
                    self.editing = false;
                    self.alias_input.clear();
                    self.message.clear();
                    self.invalid = false;
                }
                KeyCode::Enter => {
                    let alias = self.alias_input.trim().to_lowercase();
                    if alias.is_empty() {
                        self.message = "Alias required".into();
                        self.invalid = true;
                        return false;
                    }
                    if let Some(peer) = self.table.selected().and_then(|i| self.peers.get_mut(i)) {
                        match save(peer.words.clone(), alias.clone()) {
                            Ok(_) => {
                                peer.alias = Some(alias);
                                self.editing = false;
                                self.message = "Saved".into();
                                self.invalid = false;
                            }
                            Err(error) => {
                                self.message = format!("{error:#}");
                                self.invalid = true;
                            }
                        }
                    }
                }
                KeyCode::Char(character)
                    if character.is_ascii()
                        && !character.is_ascii_control()
                        && self.alias_input.len() < ALIAS_LIMIT =>
                {
                    self.alias_input.push(character.to_ascii_lowercase());
                    self.message.clear();
                    self.invalid = false;
                }
                KeyCode::Backspace => {
                    self.alias_input.pop();
                    self.message.clear();
                    self.invalid = false;
                }
                _ => {}
            }
            return false;
        }
        match key {
            KeyCode::Esc => return true,
            KeyCode::Up | KeyCode::Char('k') if !self.peers.is_empty() => {
                let selected = self.table.selected().unwrap_or(0);
                self.table
                    .select(Some((selected + self.peers.len() - 1) % self.peers.len()));
                self.message.clear();
            }
            KeyCode::Down | KeyCode::Char('j') if !self.peers.is_empty() => {
                let selected = self.table.selected().unwrap_or(0);
                self.table.select(Some((selected + 1) % self.peers.len()));
                self.message.clear();
            }
            KeyCode::Enter => {
                if let Some(peer) = self.table.selected().and_then(|i| self.peers.get(i)) {
                    self.alias_input = peer.alias.clone().unwrap_or_default();
                    self.editing = true;
                    self.message.clear();
                    self.invalid = false;
                }
            }
            _ => {}
        }
        false
    }
}

pub fn render(frame: &mut Frame, screen: &mut PastConnectionsScreen) {
    let area = app_frame(frame, frame.area());
    let area = Rect::new(area.x, area.y, area.width.saturating_sub(3), area.height)
        .inner(Margin::new(2, 1));
    if area.width < 48 || area.height < 10 {
        frame.render_widget(
            Paragraph::new("PAST CONNECTIONS\n\nResize to at least 62 x 14")
                .alignment(Alignment::Center)
                .style(Style::default().fg(CP_YELLOW)),
            area,
        );
        return;
    }
    let width = area.width.min(118);
    let stage = Rect::new(
        area.x + (area.width - width) / 2,
        area.y,
        width,
        area.height,
    );
    let rows = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(3),
            Constraint::Min(0),
            Constraint::Length(if screen.editing { 4 } else { 1 }),
            Constraint::Length(1),
            Constraint::Length(1),
        ])
        .split(stage);
    frame.render_widget(
        Paragraph::new("PAST CONNECTIONS")
            .style(Style::default().fg(CP_YELLOW).add_modifier(Modifier::BOLD))
            .block(
                Block::default()
                    .borders(Borders::BOTTOM)
                    .border_style(Style::default().fg(CP_RED_DIM)),
            ),
        rows[0],
    );

    let alias_width = (stage.width / 4).clamp(10, 24);
    let code_width = stage.width.saturating_sub(alias_width + 9) as usize;
    let entries = screen.peers.iter().enumerate().map(|(index, peer)| {
        let alias = wrapped(peer.alias.as_deref().unwrap_or("-"), alias_width as usize);
        let code = wrapped(&peer.words.join(" ").to_uppercase(), code_width);
        let height = alias.height().max(code.height()) as u16;
        Row::new(vec![
            Cell::from(format!("{:02}", index + 1)).style(Style::default().fg(MUTED)),
            Cell::from(alias).style(Style::default().fg(CP_YELLOW)),
            Cell::from(code).style(Style::default().fg(CP_WHITE)),
        ])
        .height(height)
        .bottom_margin(1)
    });
    let table = Table::new(
        entries,
        [
            Constraint::Length(3),
            Constraint::Length(alias_width),
            Constraint::Min(0),
        ],
    )
    .column_spacing(2)
    .header(
        Row::new(["#", "ALIAS", "5-WORD CODE"])
            .style(Style::default().fg(CP_CYAN).add_modifier(Modifier::BOLD))
            .bottom_margin(1),
    )
    .row_highlight_style(Style::default().bg(Color::Rgb(13, 40, 48)))
    .block(
        Block::default()
            .title(format!(" {} PEERS ", screen.peers.len()))
            .borders(Borders::ALL)
            .border_style(Style::default().fg(CP_CYAN_DIM)),
    );
    frame.render_stateful_widget(table, rows[1], &mut screen.table);
    if screen.peers.is_empty() && !screen.invalid {
        let empty = rows[1].inner(Margin::new(1, 1));
        frame.render_widget(
            Paragraph::new("No past connections")
                .alignment(Alignment::Center)
                .style(Style::default().fg(MUTED)),
            Rect::new(
                empty.x,
                empty.y + empty.height / 2,
                empty.width,
                empty.height.min(1),
            ),
        );
    }
    if screen.editing {
        let block = Block::default()
            .title(" ALIAS ")
            .borders(Borders::ALL)
            .border_style(Style::default().fg(if screen.invalid { CP_RED } else { CP_CYAN }));
        let inner = block.inner(rows[2]);
        let visible: String = screen
            .alias_input
            .chars()
            .rev()
            .take(inner.width.saturating_sub(1) as usize)
            .collect::<Vec<_>>()
            .into_iter()
            .rev()
            .collect();
        let cursor = Line::from(visible.as_str()).width() as u16;
        frame.render_widget(
            Paragraph::new(visible)
                .style(Style::default().fg(CP_WHITE))
                .block(block),
            rows[2],
        );
        if inner.width > 0 && inner.height > 0 {
            frame.set_cursor_position((inner.x + cursor.min(inner.width - 1), inner.y));
        }
    }
    frame.render_widget(
        Paragraph::new(screen.message.as_str()).style(Style::default().fg(if screen.invalid {
            CP_RED
        } else {
            CP_CYAN
        })),
        rows[3],
    );
    let key = Style::default()
        .fg(CP_BLACK)
        .bg(CP_CYAN)
        .add_modifier(Modifier::BOLD);
    let label = Style::default().fg(MUTED);
    let hints = if screen.editing {
        vec![
            Span::styled(" ENTER ", key),
            Span::styled(" Save   ", label),
            Span::styled(" ESC ", key),
            Span::styled(" Cancel", label),
        ]
    } else {
        vec![
            Span::styled(" ↑↓ ", key),
            Span::styled(" Select   ", label),
            Span::styled(" ENTER ", key),
            Span::styled(" Alias   ", label),
            Span::styled(" ESC ", key),
            Span::styled(" Back", label),
        ]
    };
    frame.render_widget(Paragraph::new(Line::from(hints)), rows[4]);
}

fn wrapped(input: &str, width: usize) -> Text<'static> {
    let width = width.max(1);
    let mut lines = Vec::new();
    let mut line = String::new();
    for word in input.split_whitespace() {
        if !line.is_empty() && line.chars().count() + word.chars().count() + 1 > width {
            lines.push(Line::from(std::mem::take(&mut line)));
        }
        if !line.is_empty() {
            line.push(' ');
        }
        for character in word.chars() {
            if line.chars().count() == width {
                lines.push(Line::from(std::mem::take(&mut line)));
            }
            line.push(character);
        }
    }
    if !line.is_empty() {
        lines.push(Line::from(line));
    }
    Text::from(lines)
}

#[path = "past-connections-modules/tests.rs"]
#[cfg(test)]
mod tests;
