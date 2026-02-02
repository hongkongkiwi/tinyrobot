//! Settings screen

use crossterm::event::KeyCode;

use ratatui::{
    backend::Backend,
    layout::{Alignment, Constraint, Direction, Layout, Rect},
    style::{Color, Modifier, Style},
    text::{Span, Text},
    widgets::{Block, Borders, Cell, List, ListItem, Paragraph, Row, Table},
    Frame,
};

/// Settings screen state
pub struct SettingsScreen {
    /// Settings items
    settings: Vec<SettingItem>,
    /// Currently selected setting
    selected: usize,
    /// Editing mode
    editing: bool,
    /// Edit buffer
    edit_buffer: String,
}

#[derive(Clone, Debug)]
pub struct SettingItem {
    pub key: String,
    pub value: String,
    pub description: String,
    pub category: String,
    pub secret: bool,
}

impl SettingsScreen {
    /// Create a new settings screen
    pub fn new() -> Self {
        Self {
            settings: vec![
                SettingItem {
                    key: "server.bind".to_string(),
                    value: "0.0.0.0:8080".to_string(),
                    description: "Server bind address".to_string(),
                    category: "Server".to_string(),
                    secret: false,
                },
                SettingItem {
                    key: "server.tls".to_string(),
                    value: "true".to_string(),
                    description: "Enable TLS/HTTPS".to_string(),
                    category: "Server".to_string(),
                    secret: false,
                },
                SettingItem {
                    key: "ui.enabled".to_string(),
                    value: "true".to_string(),
                    description: "Enable control UI".to_string(),
                    category: "UI".to_string(),
                    secret: false,
                },
                SettingItem {
                    key: "hooks.enabled".to_string(),
                    value: "false".to_string(),
                    description: "Enable hooks API".to_string(),
                    category: "API".to_string(),
                    secret: false,
                },
                SettingItem {
                    key: "openai.enabled".to_string(),
                    value: "false".to_string(),
                    description: "Enable OpenAI compatibility".to_string(),
                    category: "API".to_string(),
                    secret: false,
                },
                SettingItem {
                    key: "gateway.password".to_string(),
                    value: "••••••••".to_string(),
                    description: "Gateway password".to_string(),
                    category: "Security".to_string(),
                    secret: true,
                },
                SettingItem {
                    key: "agents.dir".to_string(),
                    value: "~/.tinyrobot/agents".to_string(),
                    description: "Agents directory".to_string(),
                    category: "Agents".to_string(),
                    secret: false,
                },
                SettingItem {
                    key: "memory.enabled".to_string(),
                    value: "true".to_string(),
                    description: "Enable memory/RAG".to_string(),
                    category: "Memory".to_string(),
                    secret: false,
                },
            ],
            selected: 0,
            editing: false,
            edit_buffer: String::new(),
        }
    }

    /// Refresh settings data
    pub fn refresh(&mut self) {
        // In real implementation, this would reload from config
    }

    /// Handle key input
    pub fn handle_key(&mut self, key_code: KeyCode) {
        if self.editing {
            match key_code {
                KeyCode::Enter => {
                    // Save the value
                    if let Some(setting) = self.settings.get_mut(self.selected) {
                        setting.value = self.edit_buffer.clone();
                    }
                    self.editing = false;
                    self.edit_buffer.clear();
                }
                KeyCode::Esc => {
                    // Cancel editing
                    self.editing = false;
                    self.edit_buffer.clear();
                }
                KeyCode::Backspace => {
                    self.edit_buffer.pop();
                }
                KeyCode::Char(c) => {
                    self.edit_buffer.push(c);
                }
                _ => {}
            }
        } else {
            match key_code {
                KeyCode::Up | KeyCode::Char('k') => {
                    if self.selected > 0 {
                        self.selected -= 1;
                    }
                }
                KeyCode::Down | KeyCode::Char('j') => {
                    if self.selected < self.settings.len().saturating_sub(1) {
                        self.selected += 1;
                    }
                }
                KeyCode::Enter => {
                    // Start editing
                    if let Some(setting) = self.settings.get(self.selected) {
                        self.edit_buffer = setting.value.clone();
                        self.editing = true;
                    }
                }
                KeyCode::Char('e') => {
                    // Toggle editing (same as Enter)
                    if let Some(setting) = self.settings.get(self.selected) {
                        self.edit_buffer = setting.value.clone();
                        self.editing = true;
                    }
                }
                KeyCode::Char('s') => {
                    // Save settings
                    // In real implementation, this would persist to config file
                }
                KeyCode::Char('r') => {
                    // Reset to defaults
                    // In real implementation, this would reload from config
                }
                _ => {}
            }
        }
    }

    /// Render the settings screen
    pub fn render(&mut self, frame: &mut Frame, status: &mut Option<String>) {
        let chunks = Layout::default()
            .direction(Direction::Horizontal)
            .constraints([Constraint::Percentage(40), Constraint::Percentage(60)])
            .split(frame.size());

        // Settings list
        self.render_settings_list(frame, chunks[0]);

        // Setting details and editor
        self.render_setting_details(frame, chunks[1], status);
    }

    fn render_settings_list(&self, frame: &mut Frame, area: Rect) {
        let items: Vec<ListItem> = self
            .settings
            .iter()
            .enumerate()
            .map(|(i, setting)| {
                let value_display = if setting.secret {
                    "••••••••".to_string()
                } else {
                    setting.value.clone()
                };

                let item = ListItem::new(Text::styled(
                    format!(" {} = {} ", setting.key, value_display),
                    if i == self.selected {
                        Style::default()
                            .fg(Color::White)
                            .bg(Color::Blue)
                            .add_modifier(Modifier::BOLD)
                    } else {
                        Style::default().fg(Color::White)
                    },
                ));
                item
            })
            .collect();

        let list = List::new(items)
            .block(Block::default().title(" Settings ").borders(Borders::ALL))
            .highlight_style(
                Style::default()
                    .fg(Color::White)
                    .bg(Color::Blue)
                    .add_modifier(Modifier::BOLD),
            );

        frame.render_widget(list, area);
    }

    fn render_setting_details(
        &mut self,
        frame: &mut Frame,
        area: Rect,
        status: &mut Option<String>,
    ) {
        let block = Block::default()
            .title(" Setting Details ")
            .borders(Borders::ALL);

        frame.render_widget(block, area);

        let inner = area.inner(&ratatui::layout::Margin {
            horizontal: 1,
            vertical: 1,
        });

        if self.settings.is_empty() {
            let no_settings = Paragraph::new("No settings available").alignment(Alignment::Center);
            frame.render_widget(no_settings, inner);
            return;
        }

        let setting = &self.settings[self.selected];

        let value_to_display = if self.editing {
            &self.edit_buffer
        } else if setting.secret {
            "••••••••"
        } else {
            &setting.value
        };

        let rows = vec![
            Row::new(vec![
                Cell::from(Span::styled(
                    "Key",
                    Style::default().add_modifier(Modifier::BOLD),
                )),
                Cell::from(Span::styled(
                    &setting.key,
                    Style::default()
                        .fg(Color::Cyan)
                        .add_modifier(Modifier::BOLD),
                )),
            ]),
            Row::new(vec![
                Cell::from(Span::styled(
                    "Category",
                    Style::default().add_modifier(Modifier::BOLD),
                )),
                Cell::from(Span::styled(
                    &setting.category,
                    Style::default().fg(Color::Yellow),
                )),
            ]),
            Row::new(vec![
                Cell::from(Span::styled(
                    "Description",
                    Style::default().add_modifier(Modifier::BOLD),
                )),
                Cell::from(Span::styled(&setting.description, Style::default())),
            ]),
            Row::new(vec![
                Cell::from(Span::styled(
                    "Value",
                    Style::default().add_modifier(Modifier::BOLD),
                )),
                Cell::from(Span::styled(
                    value_to_display,
                    Style::default().fg(if self.editing {
                        Color::Green
                    } else {
                        Color::Cyan
                    }),
                )),
            ]),
        ];

        let table =
            Table::new(rows, &[Constraint::Length(15), Constraint::Min(20)]).column_spacing(2);

        frame.render_widget(table, inner);

        // Editing indicator
        if self.editing {
            let edit_hint = Paragraph::new(Text::styled(
                "\n [Enter] Save  [Esc] Cancel  [Backspace] Delete  [Type] Edit ",
                Style::default()
                    .fg(Color::Green)
                    .add_modifier(Modifier::BOLD),
            ))
            .alignment(Alignment::Left);
            frame.render_widget(edit_hint, inner);
        } else {
            // Action hints
            let actions = Paragraph::new(Text::styled(
                "\n Actions: [↑/↓] Navigate  [Enter/e] Edit  [s]ave  [r]eset  ",
                Style::default().fg(Color::DarkGray),
            ))
            .alignment(Alignment::Left);
            frame.render_widget(actions, inner);
        }
    }
}

impl Default for SettingsScreen {
    fn default() -> Self {
        Self::new()
    }
}
