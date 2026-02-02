//! TUI App state and event handling

use crate::cli::tui::screens::{
    channels::ChannelsScreen, dashboard::DashboardScreen, logs::LogsScreen,
    settings::SettingsScreen,
};
use crossterm::event::KeyCode;
use ratatui::Frame;
use std::time::{Duration, Instant};

/// Screen types in the TUI
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Screen {
    Dashboard,
    Channels,
    Logs,
    Settings,
}

/// Log level filter
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum LogLevel {
    All,
    Info,
    Warn,
    Error,
}

/// Main TUI application state
pub struct TuiApp {
    /// Current active screen
    current_screen: Screen,
    /// Dashboard screen state
    dashboard: DashboardScreen,
    /// Channels screen state
    channels: ChannelsScreen,
    /// Logs screen state
    logs: LogsScreen,
    /// Settings screen state
    settings: SettingsScreen,
    /// Whether the app should quit
    should_quit: bool,
    /// Startup time for calculating uptime
    startup_time: Instant,
    /// Current status message
    status_message: Option<String>,
}

impl TuiApp {
    /// Create a new TUI app instance
    pub fn new() -> Self {
        Self {
            current_screen: Screen::Dashboard,
            dashboard: DashboardScreen::new(),
            channels: ChannelsScreen::new(),
            logs: LogsScreen::new(),
            settings: SettingsScreen::new(),
            should_quit: false,
            startup_time: Instant::now(),
            status_message: None,
        }
    }

    /// Handle a key press
    pub fn handle_key(&mut self, key_code: KeyCode) {
        match key_code {
            // Navigation keys
            KeyCode::Left | KeyCode::Char('h') => self.navigate_left(),
            KeyCode::Right | KeyCode::Char('l') => self.navigate_right(),
            KeyCode::Char('c') => self.switch_screen(Screen::Channels),
            KeyCode::Char('s') => self.switch_screen(Screen::Settings),
            KeyCode::Char('r') => self.refresh(),
            KeyCode::Char('L') => self.switch_screen(Screen::Logs),

            // Screen-specific keys
            _ => match self.current_screen {
                Screen::Dashboard => self.dashboard.handle_key(key_code),
                Screen::Channels => self.channels.handle_key(key_code, &mut self.status_message),
                Screen::Logs => self.logs.handle_key(key_code),
                Screen::Settings => self.settings.handle_key(key_code),
            },
        }
    }

    /// Navigate to the previous screen
    fn navigate_left(&mut self) {
        self.switch_screen(match self.current_screen {
            Screen::Dashboard => Screen::Settings,
            Screen::Channels => Screen::Dashboard,
            Screen::Logs => Screen::Channels,
            Screen::Settings => Screen::Logs,
        });
    }

    /// Navigate to the next screen
    fn navigate_right(&mut self) {
        self.switch_screen(match self.current_screen {
            Screen::Dashboard => Screen::Channels,
            Screen::Channels => Screen::Logs,
            Screen::Logs => Screen::Settings,
            Screen::Settings => Screen::Dashboard,
        });
    }

    /// Switch to a specific screen
    fn switch_screen(&mut self, screen: Screen) {
        self.current_screen = screen;
        self.status_message = None;
    }

    /// Refresh the current screen data
    fn refresh(&mut self) {
        self.status_message = Some("Data refreshed".to_string());

        // Simulate refresh - in real implementation this would reload from registry
        match self.current_screen {
            Screen::Dashboard => self.dashboard.refresh(),
            Screen::Channels => self.channels.refresh(),
            Screen::Logs => self.logs.refresh(),
            Screen::Settings => self.settings.refresh(),
        }
    }

    /// Quit the application
    pub fn quit(&mut self) {
        self.should_quit = true;
    }

    /// Check if the app should quit
    pub fn should_quit(&self) -> bool {
        self.should_quit
    }

    /// Get current uptime as a formatted string
    pub fn uptime(&self) -> String {
        let elapsed = self.startup_time.elapsed();
        let secs = elapsed.as_secs();
        let hours = secs / 3600;
        let mins = (secs % 3600) / 60;
        let secs = secs % 60;

        if hours > 0 {
            format!("{}h {}m {}s", hours, mins, secs)
        } else if mins > 0 {
            format!("{}m {}s", mins, secs)
        } else {
            format!("{}s", secs)
        }
    }

    /// Clear the status message
    pub fn clear_status(&mut self) {
        self.status_message = None;
    }

    /// Render the current screen
    pub fn render(&mut self, frame: &mut Frame) {
        match self.current_screen {
            Screen::Dashboard => self.dashboard.render(frame, self.uptime()),
            Screen::Channels => self.channels.render(frame, &mut self.status_message),
            Screen::Logs => self.logs.render(frame),
            Screen::Settings => self.settings.render(frame, &mut self.status_message),
        }
    }
}

impl Default for TuiApp {
    fn default() -> Self {
        Self::new()
    }
}
