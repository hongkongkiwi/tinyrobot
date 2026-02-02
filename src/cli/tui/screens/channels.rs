//! Channels screen

use crossterm::event::KeyCode;

use ratatui::{
    backend::Backend,
    layout::{Alignment, Constraint, Direction, Layout, Rect},
    style::{Color, Modifier, Style},
    text::{Span, Text},
    widgets::{Block, Borders, Cell, List, ListItem, Paragraph, Row, Table},
    Frame,
};

use super::dashboard::ChannelStatus;

/// Channels screen state
pub struct ChannelsScreen {
    /// List of channels
    channels: Vec<ChannelInfo>,
    /// Currently selected channel index
    selected: usize,
    /// Scroll offset
    scroll: usize,
}

#[derive(Clone, Debug)]
pub struct ChannelInfo {
    pub id: String,
    pub name: String,
    pub channel_type: String,
    pub status: ChannelStatus,
    pub enabled: bool,
    pub config: String,
}

impl ChannelsScreen {
    /// Create a new channels screen
    pub fn new() -> Self {
        Self {
            channels: vec![
                ChannelInfo {
                    id: "telegram-1".to_string(),
                    name: "telegram-main".to_string(),
                    channel_type: "Telegram".to_string(),
                    status: ChannelStatus::Connected,
                    enabled: true,
                    config: "bot_token: ***".to_string(),
                },
                ChannelInfo {
                    id: "discord-1".to_string(),
                    name: "discord-support".to_string(),
                    channel_type: "Discord".to_string(),
                    status: ChannelStatus::Connected,
                    enabled: true,
                    config: "bot_token: ***".to_string(),
                },
                ChannelInfo {
                    id: "slack-1".to_string(),
                    name: "slack-general".to_string(),
                    channel_type: "Slack".to_string(),
                    status: ChannelStatus::Disconnected,
                    enabled: false,
                    config: "bot_token: ***".to_string(),
                },
                ChannelInfo {
                    id: "webhook-1".to_string(),
                    name: "webhook-alerts".to_string(),
                    channel_type: "Webhook".to_string(),
                    status: ChannelStatus::Error,
                    enabled: true,
                    config: "url: https://...".to_string(),
                },
            ],
            selected: 0,
            scroll: 0,
        }
    }

    /// Refresh channel data
    pub fn refresh(&mut self) {
        // In real implementation, this would reload from registry
    }

    /// Handle key input
    pub fn handle_key(&mut self, key_code: KeyCode, status: &mut Option<String>) {
        match key_code {
            KeyCode::Up | KeyCode::Char('k') => {
                if self.selected > 0 {
                    self.selected -= 1;
                    if self.selected < self.scroll {
                        self.scroll = self.selected;
                    }
                }
            }
            KeyCode::Down | KeyCode::Char('j') => {
                if self.selected < self.channels.len().saturating_sub(1) {
                    self.selected += 1;
                    if self.selected >= self.scroll + 5 {
                        self.scroll = self.selected.saturating_sub(4);
                    }
                }
            }
            KeyCode::Enter => {
                // Toggle channel enabled status
                if let Some(channel) = self.channels.get_mut(self.selected) {
                    channel.enabled = !channel.enabled;
                    *status = Some(format!(
                        "{} channel {}",
                        if channel.enabled {
                            "Enabled"
                        } else {
                            "Disabled"
                        },
                        channel.name
                    ));
                }
            }
            KeyCode::Char('r') => {
                // Reconnect action
                if let Some(channel) = self.channels.get(self.selected) {
                    let name = channel.name.clone();
                    *status = Some(format!("Reconnecting to {}...", name));
                    // Simulate reconnection
                    if let Some(c) = self.channels.get_mut(self.selected) {
                        c.status = ChannelStatus::Connected;
                        *status = Some(format!("Reconnected to {}", name));
                    }
                }
            }
            KeyCode::Char('d') => {
                // Disconnect action
                if let Some(channel) = self.channels.get(self.selected) {
                    let name = channel.name.clone();
                    if let Some(c) = self.channels.get_mut(self.selected) {
                        c.status = ChannelStatus::Disconnected;
                        *status = Some(format!("Disconnected from {}", name));
                    }
                }
            }
            KeyCode::Char('a') => {
                *status = Some("Add channel feature - not yet implemented".to_string());
            }
            _ => {}
        }
    }

    /// Render the channels screen
    pub fn render(&mut self, frame: &mut Frame, status: &mut Option<String>) {
        let chunks = Layout::default()
            .direction(Direction::Horizontal)
            .constraints([Constraint::Percentage(40), Constraint::Percentage(60)])
            .split(frame.size());

        // Channel list
        self.render_channel_list(frame, chunks[0]);

        // Channel details
        self.render_channel_details(frame, chunks[1], status);
    }

    fn render_channel_list(&self, frame: &mut Frame, area: Rect) {
        let title = format!(" Channels ({}) ", self.channels.len());

        let items: Vec<ListItem> = self
            .channels
            .iter()
            .enumerate()
            .map(|(i, channel)| {
                let status_icon = match channel.status {
                    ChannelStatus::Connected => "●",
                    ChannelStatus::Disconnected => "○",
                    ChannelStatus::Error => "⚠",
                };

                let status_color = match channel.status {
                    ChannelStatus::Connected => Color::Green,
                    ChannelStatus::Disconnected => Color::Yellow,
                    ChannelStatus::Error => Color::Red,
                };

                let item = ListItem::new(Text::styled(
                    format!(" {} {} ", status_icon, channel.name),
                    if i == self.selected {
                        Style::default()
                            .fg(Color::White)
                            .bg(Color::Blue)
                            .add_modifier(Modifier::BOLD)
                    } else {
                        Style::default().fg(status_color)
                    },
                ));
                item
            })
            .collect();

        let list = List::new(items)
            .block(Block::default().title(title).borders(Borders::ALL))
            .highlight_style(
                Style::default()
                    .fg(Color::White)
                    .bg(Color::Blue)
                    .add_modifier(Modifier::BOLD),
            );

        frame.render_widget(list, area);
    }

    fn render_channel_details(&self, frame: &mut Frame, area: Rect, status: &mut Option<String>) {
        let block = Block::default()
            .title(" Channel Details ")
            .borders(Borders::ALL);

        frame.render_widget(block, area);

        let inner = area.inner(&ratatui::layout::Margin {
            horizontal: 1,
            vertical: 1,
        });

        if self.channels.is_empty() {
            let no_channel = Paragraph::new("No channels configured").alignment(Alignment::Center);
            frame.render_widget(no_channel, inner);
            return;
        }

        let channel = &self.channels[self.selected];

        let rows = vec![
            Row::new(vec![
                Cell::from(Span::styled(
                    "ID",
                    Style::default().add_modifier(Modifier::BOLD),
                )),
                Cell::from(Span::styled(&channel.id, Style::default().fg(Color::Cyan))),
            ]),
            Row::new(vec![
                Cell::from(Span::styled(
                    "Name",
                    Style::default().add_modifier(Modifier::BOLD),
                )),
                Cell::from(Span::styled(
                    &channel.name,
                    Style::default().fg(Color::Cyan),
                )),
            ]),
            Row::new(vec![
                Cell::from(Span::styled(
                    "Type",
                    Style::default().add_modifier(Modifier::BOLD),
                )),
                Cell::from(Span::styled(
                    &channel.channel_type,
                    Style::default().fg(Color::Cyan),
                )),
            ]),
            Row::new(vec![
                Cell::from(Span::styled(
                    "Status",
                    Style::default().add_modifier(Modifier::BOLD),
                )),
                Cell::from(Span::styled(
                    match channel.status {
                        ChannelStatus::Connected => "Connected",
                        ChannelStatus::Disconnected => "Disconnected",
                        ChannelStatus::Error => "Error",
                    },
                    Style::default().fg(match channel.status {
                        ChannelStatus::Connected => Color::Green,
                        ChannelStatus::Disconnected => Color::Yellow,
                        ChannelStatus::Error => Color::Red,
                    }),
                )),
            ]),
            Row::new(vec![
                Cell::from(Span::styled(
                    "Enabled",
                    Style::default().add_modifier(Modifier::BOLD),
                )),
                Cell::from(Span::styled(
                    if channel.enabled { "Yes" } else { "No" },
                    Style::default().fg(if channel.enabled {
                        Color::Green
                    } else {
                        Color::Red
                    }),
                )),
            ]),
            Row::new(vec![
                Cell::from(Span::styled(
                    "Config",
                    Style::default().add_modifier(Modifier::BOLD),
                )),
                Cell::from(Span::styled(
                    &channel.config,
                    Style::default().fg(Color::DarkGray),
                )),
            ]),
        ];

        let table =
            Table::new(rows, &[Constraint::Length(15), Constraint::Min(10)]).column_spacing(2);

        frame.render_widget(table, inner);

        // Action hints
        let actions = Paragraph::new(Text::styled(
            "\n Actions: [Enter] Toggle  [r]econnect  [d]isconnect  [a]dd channel ",
            Style::default().fg(Color::DarkGray),
        ))
        .alignment(Alignment::Left);

        frame.render_widget(actions, inner);
    }
}

impl Default for ChannelsScreen {
    fn default() -> Self {
        Self::new()
    }
}
