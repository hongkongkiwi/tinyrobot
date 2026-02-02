//! Dashboard screen

use ratatui::{
    backend::Backend,
    layout::{Alignment, Constraint, Direction, Layout, Rect},
    style::{Color, Modifier, Style},
    text::{Span, Text},
    widgets::{Block, Borders, Cell, List, ListItem, Paragraph, Row, Table, Tabs},
    Frame,
};

/// Dashboard screen state
pub struct DashboardScreen {
    /// Channel count
    channel_count: usize,
    /// Plugin count
    plugin_count: usize,
    /// Server status
    server_running: bool,
    /// Sample channel data
    channels: Vec<ChannelInfo>,
}

#[derive(Clone, Debug)]
struct ChannelInfo {
    name: String,
    status: ChannelStatus,
    channel_type: String,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ChannelStatus {
    Connected,
    Disconnected,
    Error,
}

impl DashboardScreen {
    /// Create a new dashboard screen
    pub fn new() -> Self {
        Self {
            channel_count: 3,
            plugin_count: 5,
            server_running: true,
            channels: vec![
                ChannelInfo {
                    name: "telegram-main".to_string(),
                    status: ChannelStatus::Connected,
                    channel_type: "Telegram".to_string(),
                },
                ChannelInfo {
                    name: "discord-support".to_string(),
                    status: ChannelStatus::Connected,
                    channel_type: "Discord".to_string(),
                },
                ChannelInfo {
                    name: "slack-general".to_string(),
                    status: ChannelStatus::Disconnected,
                    channel_type: "Slack".to_string(),
                },
            ],
        }
    }

    /// Refresh dashboard data
    pub fn refresh(&mut self) {
        // In real implementation, this would fetch fresh data
        self.channel_count = self.channels.len();
    }

    /// Handle key input
    pub fn handle_key(&mut self, _key_code: crossterm::event::KeyCode) {
        // Dashboard doesn't handle specific keys yet
    }

    /// Render the dashboard screen
    pub fn render(&mut self, frame: &mut Frame, uptime: String) {
        let chunks = Layout::default()
            .direction(Direction::Vertical)
            .constraints([
                Constraint::Length(3),  // Title bar
                Constraint::Length(3),  // Status bar
                Constraint::Length(10), // Channel cards
                Constraint::Length(3),  // Quick actions
                Constraint::Min(0),     // Fill remaining space
            ])
            .split(frame.size());

        // Title bar
        self.render_title_bar(frame, chunks[0]);

        // Status bar
        self.render_status_bar(frame, chunks[1], uptime);

        // Channel overview
        self.render_channel_overview(frame, chunks[2]);

        // Quick actions
        self.render_quick_actions(frame, chunks[3]);
    }

    fn render_title_bar(&self, frame: &mut Frame, area: Rect) {
        let title = Paragraph::new(Text::styled(
            format!(" Tinyrobot TUI v{} ", env!("CARGO_PKG_VERSION")),
            Style::default()
                .fg(Color::Cyan)
                .add_modifier(Modifier::BOLD),
        ))
        .alignment(Alignment::Left);

        frame.render_widget(title, area);
    }

    fn render_status_bar(&self, frame: &mut Frame, area: Rect, uptime: String) {
        let status_style = if self.server_running {
            Style::default().fg(Color::Green)
        } else {
            Style::default().fg(Color::Red)
        };

        let status_text = if self.server_running {
            " Running "
        } else {
            " Stopped "
        };

        let status = Paragraph::new(Text::styled(
            format!(
                " Status:{}  |  Channels: {}  |  Plugins: {}  |  Uptime: {} ",
                status_text, self.channel_count, self.plugin_count, uptime
            ),
            Style::default().fg(Color::White),
        ))
        .alignment(Alignment::Left);

        frame.render_widget(status, area);
    }

    fn render_channel_overview(&self, frame: &mut Frame, area: Rect) {
        let block = Block::default()
            .title(" Connected Channels ")
            .borders(Borders::ALL)
            .style(Style::default().fg(Color::White));

        frame.render_widget(block, area);

        let inner = Layout::default()
            .direction(Direction::Horizontal)
            .constraints(
                self.channels
                    .iter()
                    .map(|_| Constraint::Ratio(1, self.channels.len() as u32))
                    .collect::<Vec<_>>(),
            )
            .split(area.inner(&ratatui::layout::Margin {
                horizontal: 1,
                vertical: 1,
            }));

        for (i, channel) in self.channels.iter().enumerate() {
            let status_color = match channel.status {
                ChannelStatus::Connected => Color::Green,
                ChannelStatus::Disconnected => Color::Yellow,
                ChannelStatus::Error => Color::Red,
            };

            let status_icon = match channel.status {
                ChannelStatus::Connected => "●",
                ChannelStatus::Disconnected => "○",
                ChannelStatus::Error => "⚠",
            };

            let card = Paragraph::new(Text::styled(
                format!(
                    "{}\n{}\n\n{}",
                    status_icon, channel.channel_type, channel.name
                ),
                Style::default()
                    .fg(status_color)
                    .add_modifier(Modifier::BOLD),
            ))
            .alignment(Alignment::Center)
            .block(
                Block::default()
                    .borders(Borders::ALL)
                    .style(Style::default().fg(status_color)),
            );

            frame.render_widget(card, inner[i]);
        }
    }

    fn render_quick_actions(&self, frame: &mut Frame, area: Rect) {
        let help_text = Paragraph::new(Text::styled(
            " [←/→] Navigate  [c]hannels  [L]ogs  [s]ettings  [r]efresh  [Esc/q]uit ",
            Style::default().fg(Color::DarkGray),
        ))
        .alignment(Alignment::Center);

        frame.render_widget(help_text, area);
    }
}

impl Default for DashboardScreen {
    fn default() -> Self {
        Self::new()
    }
}
