//! Logs screen

use crossterm::event::KeyCode;

use ratatui::{
    backend::Backend,
    layout::{Alignment, Constraint, Direction, Layout, Rect},
    style::{Color, Modifier, Style},
    text::{Span, Text},
    widgets::{Block, Borders, List, ListItem, Paragraph},
    Frame,
};

use crate::cli::tui::app::LogLevel;

/// Log entry
#[derive(Clone, Debug)]
struct LogEntry {
    timestamp: String,
    level: LogLevel,
    message: String,
}

/// Logs screen state
pub struct LogsScreen {
    /// Log entries
    logs: Vec<LogEntry>,
    /// Current log filter
    filter: LogLevel,
    /// Scroll offset
    scroll: usize,
    /// Auto-scroll enabled
    auto_scroll: bool,
}

impl LogsScreen {
    /// Create a new logs screen
    pub fn new() -> Self {
        let logs = vec![
            LogEntry {
                timestamp: "10:45:23".to_string(),
                level: LogLevel::Info,
                message: "Server started successfully".to_string(),
            },
            LogEntry {
                timestamp: "10:45:24".to_string(),
                level: LogLevel::Info,
                message: "Loaded configuration from /Users/user/.tinyrobot/tinyrobot.json"
                    .to_string(),
            },
            LogEntry {
                timestamp: "10:45:25".to_string(),
                level: LogLevel::Info,
                message: "Connected to database (sqlite://./tinyrobot.db)".to_string(),
            },
            LogEntry {
                timestamp: "10:45:26".to_string(),
                level: LogLevel::Info,
                message: "Loaded 3 channel(s): telegram-main, discord-support, slack-general"
                    .to_string(),
            },
            LogEntry {
                timestamp: "10:45:27".to_string(),
                level: LogLevel::Info,
                message: "Channel 'telegram-main' connected".to_string(),
            },
            LogEntry {
                timestamp: "10:45:28".to_string(),
                level: LogLevel::Info,
                message: "Channel 'discord-support' connected".to_string(),
            },
            LogEntry {
                timestamp: "10:45:29".to_string(),
                level: LogLevel::Warn,
                message: "Channel 'slack-general' connection failed: invalid token".to_string(),
            },
            LogEntry {
                timestamp: "10:45:30".to_string(),
                level: LogLevel::Error,
                message: "Failed to load plugin 'web-search': missing dependency".to_string(),
            },
            LogEntry {
                timestamp: "10:45:31".to_string(),
                level: LogLevel::Info,
                message: "Server listening on https://0.0.0.0:8080".to_string(),
            },
            LogEntry {
                timestamp: "10:46:00".to_string(),
                level: LogLevel::Info,
                message: "Incoming message from telegram-main (user:123456789)".to_string(),
            },
        ];

        Self {
            logs,
            filter: LogLevel::All,
            scroll: 0,
            auto_scroll: true,
        }
    }

    /// Refresh log data
    pub fn refresh(&mut self) {
        // In real implementation, this would fetch new logs
    }

    /// Handle key input
    pub fn handle_key(&mut self, key_code: KeyCode) {
        match key_code {
            KeyCode::Up | KeyCode::Char('k') => {
                if self.scroll > 0 {
                    self.scroll -= 1;
                    self.auto_scroll = false;
                }
            }
            KeyCode::Down | KeyCode::Char('j') => {
                if self.scroll < self.logs.len().saturating_sub(1) {
                    self.scroll += 1;
                    if self.scroll == self.logs.len().saturating_sub(1) {
                        self.auto_scroll = true;
                    }
                }
            }
            KeyCode::PageUp => {
                self.scroll = self.scroll.saturating_sub(10);
                self.auto_scroll = false;
            }
            KeyCode::PageDown => {
                self.scroll = (self.scroll + 10).min(self.logs.len().saturating_sub(1));
                if self.scroll == self.logs.len().saturating_sub(1) {
                    self.auto_scroll = true;
                }
            }
            KeyCode::Home => {
                self.scroll = 0;
                self.auto_scroll = false;
            }
            KeyCode::End => {
                if !self.logs.is_empty() {
                    self.scroll = self.logs.len() - 1;
                    self.auto_scroll = true;
                }
            }
            KeyCode::Char('a') => {
                // Toggle auto-scroll
                self.auto_scroll = !self.auto_scroll;
            }
            KeyCode::Char('i') => {
                // Filter: Info only
                self.filter = if self.filter == LogLevel::Info {
                    LogLevel::All
                } else {
                    LogLevel::Info
                };
            }
            KeyCode::Char('w') => {
                // Filter: Warnings only
                self.filter = if self.filter == LogLevel::Warn {
                    LogLevel::All
                } else {
                    LogLevel::Warn
                };
            }
            KeyCode::Char('e') => {
                // Filter: Errors only
                self.filter = if self.filter == LogLevel::Error {
                    LogLevel::All
                } else {
                    LogLevel::Error
                };
            }
            KeyCode::Char('c') => {
                // Clear logs
                self.logs.clear();
                self.scroll = 0;
                self.auto_scroll = true;
            }
            _ => {}
        }
    }

    /// Render the logs screen
    pub fn render(&mut self, frame: &mut Frame) {
        let chunks = Layout::default()
            .direction(Direction::Vertical)
            .constraints([
                Constraint::Length(1), // Filter status
                Constraint::Min(0),    // Log list
                Constraint::Length(3), // Help bar
            ])
            .split(frame.size());

        // Filter status
        self.render_filter_status(frame, chunks[0]);

        // Log list
        self.render_log_list(frame, chunks[1]);

        // Help bar
        self.render_help_bar(frame, chunks[2]);
    }

    fn render_filter_status(&self, frame: &mut Frame, area: Rect) {
        let filter_text = match self.filter {
            LogLevel::All => " All ",
            LogLevel::Info => " Info only ",
            LogLevel::Warn => " Warnings only ",
            LogLevel::Error => " Errors only ",
        };

        let filter_color = match self.filter {
            LogLevel::All => Color::White,
            LogLevel::Info => Color::Green,
            LogLevel::Warn => Color::Yellow,
            LogLevel::Error => Color::Red,
        };

        let status = Paragraph::new(Text::styled(
            format!(
                " Filter:{} | Auto-scroll: {} ",
                filter_text,
                if self.auto_scroll { "ON" } else { "OFF" }
            ),
            Style::default().fg(filter_color),
        ))
        .alignment(Alignment::Left);

        frame.render_widget(status, area);
    }

    fn render_log_list(&self, frame: &mut Frame, area: Rect) {
        let filtered_logs: Vec<&LogEntry> = self
            .logs
            .iter()
            .filter(|log| match self.filter {
                LogLevel::All => true,
                LogLevel::Info => log.level == LogLevel::Info,
                LogLevel::Warn => log.level == LogLevel::Warn || log.level == LogLevel::Info,
                LogLevel::Error => log.level == LogLevel::Error,
            })
            .collect();

        let items: Vec<ListItem> = filtered_logs
            .iter()
            .skip(self.scroll)
            .take(area.height as usize)
            .map(|log| {
                let level_str = match log.level {
                    LogLevel::Info => "[INFO]",
                    LogLevel::Warn => "[WARN]",
                    LogLevel::Error => "[ERROR]",
                    LogLevel::All => "[ALL]",
                };

                let level_color = match log.level {
                    LogLevel::Info => Color::Green,
                    LogLevel::Warn => Color::Yellow,
                    LogLevel::Error => Color::Red,
                    LogLevel::All => Color::White,
                };

                let item = ListItem::new(Text::styled(
                    format!(" {}  {}  {}", log.timestamp, level_str, log.message),
                    Style::default().fg(level_color),
                ));
                item
            })
            .collect();

        let list = List::new(items).block(
            Block::default()
                .title(format!(" Logs ({}) ", filtered_logs.len()))
                .borders(Borders::ALL),
        );

        frame.render_widget(list, area);
    }

    fn render_help_bar(&self, frame: &mut Frame, area: Rect) {
        let help = Paragraph::new(Text::styled(
            " [↑/↓] Scroll  [Home/End] Go to start/end  [a]uto-scroll  [i/w/e] Filter  [c]lear  ",
            Style::default().fg(Color::DarkGray),
        ))
        .alignment(Alignment::Center);

        frame.render_widget(help, area);
    }
}

impl Default for LogsScreen {
    fn default() -> Self {
        Self::new()
    }
}
