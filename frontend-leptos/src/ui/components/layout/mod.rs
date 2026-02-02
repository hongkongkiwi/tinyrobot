// Layout components for the Admin UI
// Port of OpenClaw's layout to Leptos

use leptos::prelude::*;
use leptos_router::components::A;
use crate::ui::use_app_state;

/// Navigation item data structure
#[derive(Clone)]
struct NavItem {
    path: &'static str,
    label: &'static str,
    icon: &'static str,
}

/// List of navigation items (all OpenClaw pages + Tinyrobot canvas)
const NAV_ITEMS: &[NavItem] = &[
    // Tinyrobot unique
    NavItem { path: "/canvas", label: "Canvas", icon: "◻" },
    NavItem { path: "/", label: "Dashboard", icon: "📊" },
    // OpenClaw pages
    NavItem { path: "/chat", label: "Chat", icon: "💬" },
    NavItem { path: "/config", label: "Config", icon: "⚙️" },
    NavItem { path: "/channels", label: "Channels", icon: "📡" },
    NavItem { path: "/cron", label: "Cron", icon: "⏰" },
    NavItem { path: "/sessions", label: "Sessions", icon: "📝" },
    NavItem { path: "/skills", label: "Skills", icon: "🛠" },
    NavItem { path: "/agents", label: "Agents", icon: "🤖" },
    NavItem { path: "/nodes", label: "Nodes", icon: "🖥" },
    NavItem { path: "/instances", label: "Instances", icon: "⚡" },
    NavItem { path: "/debug", label: "Debug", icon: "🔧" },
    NavItem { path: "/logs", label: "Logs", icon: "📋" },
    // Additional
    NavItem { path: "/plugins", label: "Plugins", icon: "🔌" },
    NavItem { path: "/audit", label: "Audit", icon: "🛡" },
    NavItem { path: "/resources", label: "Resources", icon: "📈" },
    NavItem { path: "/credentials", label: "Credentials", icon: "🔐" },
    NavItem { path: "/settings", label: "Settings", icon: "⚙️" },
];

/// Check if a path is active
fn is_active(current_path: &str, item_path: &str) -> bool {
    if item_path == "/" {
        current_path == "/"
    } else {
        current_path.starts_with(item_path)
    }
}

/// Main layout component with navigation sidebar
#[component]
pub fn Layout(children: Children) -> impl IntoView {
    let app_state = use_app_state();
    let sidebar_collapsed = app_state.sidebar_collapsed;
    let app_state_clone = app_state.clone();
    let is_connected = move || app_state_clone.is_connected();
    let toasts = app_state.toasts;

    // Prepare nav items for For component
    let nav_items = NAV_ITEMS.to_vec();

    view! {
        <div class="app-layout">
            <aside class="sidebar" class:collapsed=sidebar_collapsed.get()>
                <div class="sidebar-header">
                    <div class="logo">
                        <h1>"Tinyrobot"</h1>
                        <span>"Gateway"</span>
                    </div>
                    <button
                        class="sidebar-toggle"
                        on:click=move |_| app_state.toggle_sidebar()
                    >
                        {if sidebar_collapsed.get() { view! { "→" }.into_view() } else { view! { "←" }.into_view() }}
                    </button>
                </div>

                <nav class="sidebar-nav">
                    <ul>
                        {nav_items.into_iter().map(|item| {
                            let path = item.path;
                            let active = is_active(path, item.path);
                            view! {
                                <li>
                                    <a href=item.path class={format!("nav-link {}", if active { "active" } else { "" })}>
                                        <span class="nav-icon">{item.icon}</span>
                                        <span class="nav-label">{item.label}</span>
                                    </a>
                                </li>
                            }
                        }).collect::<Vec<_>>()}
                    </ul>
                </nav>

                <div class="sidebar-footer">
                    <div class="connection-status">
                        <span class={format!("status-indicator {}", if is_connected() { "connected" } else { "disconnected" })}></span>
                        <span>{if is_connected() { "Connected" } else { "Disconnected" }}</span>
                    </div>
                </div>
            </aside>

            <main class="main-content">
                {children()}
            </main>

            {/* Toast notifications */}
            <div class="toast-container">
                {move || {
                    let toasts = toasts.get();
                    toasts.into_iter().map(|toast| view! {
                        <div class={format!("toast toast-{}", toast.kind.to_string())}>
                            <span class="toast-message">{toast.message}</span>
                        </div>
                    }).collect::<Vec<_>>()
                }}
            </div>
        </div>
    }
}
