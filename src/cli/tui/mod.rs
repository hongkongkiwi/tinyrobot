//! TUI (Terminal User Interface) for Tinyrobot
//!
//! An interactive dashboard for managing the tinyrobot bot using ratatui.
//! Currently disabled due to ratatui API compatibility issues.

#[cfg(feature = "tui")]
pub mod app;
#[cfg(feature = "tui")]
pub mod screens;

#[cfg(feature = "tui")]
use app::TuiApp;
#[cfg(feature = "tui")]
use crossterm::{
    event::{self, Event, KeyCode, KeyEventKind},
    terminal::{disable_raw_mode, enable_raw_mode, is_raw_mode_enabled},
};
#[cfg(feature = "tui")]
use ratatui::{backend::CrosstermBackend, Terminal};
use std::io::stdout;

/// Run the TUI interface
#[cfg(feature = "tui")]
pub fn run_tui(
    url: Option<String>,
    token: Option<String>,
    password: Option<String>,
    session: String,
    timeout: Option<u64>,
) -> Result<(), Box<dyn std::error::Error>> {
    // Log connection parameters (without sensitive data)
    tracing::info!(
        "Starting TUI - URL: {:?}, Session: {}, Timeout: {:?}",
        url.as_ref().map(|_| "custom"),
        session,
        timeout
    );

    // Enable raw mode for keyboard input
    enable_raw_mode()?;

    let mut terminal = Terminal::new(CrosstermBackend::new(stdout()))?;
    terminal.clear()?;

    let mut app = TuiApp::new();

    loop {
        terminal.draw(|frame| app.render(frame))?;

        if event::poll(std::time::Duration::from_millis(100))? {
            if let Event::Key(key) = event::read()? {
                // Only handle key press events (not release)
                if key.kind == KeyEventKind::Press {
                    if key.code == KeyCode::Esc {
                        app.quit();
                    } else {
                        app.handle_key(key.code);
                    }
                }
            }
        }

        if app.should_quit() {
            break;
        }
    }

    // Restore terminal state
    if let Ok(true) = is_raw_mode_enabled() {
        let _ = disable_raw_mode();
    }
    terminal.show_cursor()?;

    Ok(())
}

#[cfg(not(feature = "tui"))]
pub fn run_tui(
    _url: Option<String>,
    _token: Option<String>,
    _password: Option<String>,
    _session: String,
    _timeout: Option<u64>,
) -> Result<(), Box<dyn std::error::Error>> {
    Err("TUI feature is not enabled. Build with --features tui to use TUI.".into())
}
