// CSS styles for the Admin UI using leptos_meta

use leptos::prelude::*;
use leptos_meta::*;

/// Global styles for the admin UI - injects CSS into head
#[component]
pub fn GlobalStyles() -> impl IntoView {
    let styles = r#"
        * {
            box-sizing: border-box;
            margin: 0;
            padding: 0;
        }

        html, body {
            height: 100%;
        }

        body {
            font-family: -apple-system, BlinkMacSystemFont, 'Segoe UI', Roboto, Oxygen, Ubuntu, sans-serif;
            background-color: #0f0f1a;
            color: #e0e0e0;
            line-height: 1.6;
        }

        .app-shell {
            display: flex;
            min-height: 100vh;
        }

        .sidebar {
            width: 260px;
            background: linear-gradient(180deg, #1a1a2e 0%, #16213e 100%);
            padding: 1.5rem;
            border-right: 1px solid rgba(255, 255, 255, 0.08);
            display: flex;
            flex-direction: column;
        }

        .sidebar .logo {
            margin-bottom: 2rem;
            padding-bottom: 1.5rem;
            border-bottom: 1px solid rgba(255, 255, 255, 0.08);
        }

        .sidebar .logo h1 {
            color: #e94560;
            font-size: 1.75rem;
            font-weight: 700;
            letter-spacing: -0.5px;
        }

        .sidebar .logo span {
            color: #6b7280;
            font-size: 0.75rem;
            text-transform: uppercase;
            letter-spacing: 0.1em;
        }

        .sidebar nav {
            flex: 1;
        }

        .sidebar nav ul {
            list-style: none;
        }

        .sidebar nav li {
            margin-bottom: 0.25rem;
        }

        .sidebar nav a {
            display: flex;
            align-items: center;
            gap: 0.75rem;
            padding: 0.75rem 1rem;
            color: #9ca3af;
            text-decoration: none;
            border-radius: 8px;
            transition: all 0.2s ease;
            font-size: 0.925rem;
        }

        .sidebar nav a:hover {
            background-color: rgba(233, 69, 96, 0.1);
            color: #e94560;
        }

        .sidebar nav a.active,
        .sidebar nav a[data-current="true"] {
            background: linear-gradient(135deg, #e94560 0%, #c73e54 100%);
            color: white;
            box-shadow: 0 4px 12px rgba(233, 69, 96, 0.3);
        }

        .sidebar .nav-icon {
            width: 20px;
            height: 20px;
            opacity: 0.7;
        }

        .sidebar nav a.active .nav-icon,
        .sidebar nav a:hover .nav-icon {
            opacity: 1;
        }

        .content {
            flex: 1;
            padding: 2rem 3rem;
            overflow-y: auto;
            background-color: #0f0f1a;
        }

        .page-header {
            margin-bottom: 2rem;
        }

        .page-header h1 {
            color: #fff;
            font-size: 1.75rem;
            font-weight: 600;
            margin-bottom: 0.5rem;
        }

        .page-header p {
            color: #6b7280;
            font-size: 0.925rem;
        }

        .stats-grid {
            display: grid;
            grid-template-columns: repeat(auto-fit, minmax(240px, 1fr));
            gap: 1.25rem;
            margin-bottom: 2rem;
        }

        .stat-card {
            background: linear-gradient(135deg, #1a1a2e 0%, #16213e 100%);
            border-radius: 12px;
            padding: 1.5rem;
            border: 1px solid rgba(255, 255, 255, 0.05);
            transition: all 0.2s ease;
        }

        .stat-card:hover {
            transform: translateY(-2px);
            border-color: rgba(233, 69, 96, 0.3);
            box-shadow: 0 8px 24px rgba(0, 0, 0, 0.3);
        }

        .stat-card .stat-icon {
            width: 48px;
            height: 48px;
            border-radius: 10px;
            display: flex;
            align-items: center;
            justify-content: center;
            margin-bottom: 1rem;
            font-size: 1.5rem;
        }

        .stat-card .stat-icon.blue { background: rgba(59, 130, 246, 0.15); }
        .stat-card .stat-icon.green { background: rgba(34, 197, 94, 0.15); }
        .stat-card .stat-icon.purple { background: rgba(168, 85, 247, 0.15); }
        .stat-card .stat-icon.orange { background: rgba(249, 115, 22, 0.15); }
        .stat-card .stat-icon.red { background: rgba(239, 68, 68, 0.15); }

        .stat-card h3 {
            color: #6b7280;
            font-size: 0.75rem;
            text-transform: uppercase;
            letter-spacing: 0.05em;
            margin-bottom: 0.5rem;
            font-weight: 500;
        }

        .stat-card .stat-value {
            font-size: 1.75rem;
            font-weight: 700;
            color: #fff;
        }

        .stat-card .stat-change {
            font-size: 0.75rem;
            margin-top: 0.5rem;
        }

        .stat-card .stat-change.positive { color: #22c55e; }
        .stat-card .stat-change.negative { color: #ef4444; }

        .status-badge {
            display: inline-flex;
            align-items: center;
            gap: 0.5rem;
            padding: 0.375rem 0.75rem;
            border-radius: 20px;
            font-size: 0.75rem;
            font-weight: 500;
        }

        .status-badge.online {
            background: rgba(34, 197, 94, 0.15);
            color: #22c55e;
        }

        .status-badge.offline {
            background: rgba(239, 68, 68, 0.15);
            color: #ef4444;
        }

        .status-badge.warning {
            background: rgba(234, 179, 8, 0.15);
            color: #eab308;
        }

        .status-badge .status-dot {
            width: 6px;
            height: 6px;
            border-radius: 50%;
            background: currentColor;
            animation: pulse 2s infinite;
        }

        @keyframes pulse {
            0%, 100% { opacity: 1; }
            50% { opacity: 0.5; }
        }

        .card {
            background: linear-gradient(135deg, #1a1a2e 0%, #16213e 100%);
            border-radius: 12px;
            border: 1px solid rgba(255, 255, 255, 0.05);
            overflow: hidden;
        }

        .card-header {
            padding: 1.25rem 1.5rem;
            border-bottom: 1px solid rgba(255, 255, 255, 0.05);
            display: flex;
            align-items: center;
            justify-content: space-between;
        }

        .card-header h2 {
            font-size: 1rem;
            font-weight: 600;
            color: #fff;
        }

        .card-body {
            padding: 1.5rem;
        }

        .btn {
            display: inline-flex;
            align-items: center;
            gap: 0.5rem;
            padding: 0.625rem 1.25rem;
            border-radius: 8px;
            font-size: 0.875rem;
            font-weight: 500;
            cursor: pointer;
            transition: all 0.2s ease;
            border: none;
            text-decoration: none;
        }

        .btn-primary {
            background: linear-gradient(135deg, #e94560 0%, #c73e54 100%);
            color: white;
            box-shadow: 0 4px 12px rgba(233, 69, 96, 0.3);
        }

        .btn-primary:hover {
            transform: translateY(-1px);
            box-shadow: 0 6px 16px rgba(233, 69, 96, 0.4);
        }

        .btn-secondary {
            background: rgba(255, 255, 255, 0.05);
            color: #e0e0e0;
            border: 1px solid rgba(255, 255, 255, 0.1);
        }

        .btn-secondary:hover {
            background: rgba(255, 255, 255, 0.1);
        }

        .btn-danger {
            background: rgba(239, 68, 68, 0.15);
            color: #ef4444;
        }

        .btn-danger:hover {
            background: rgba(239, 68, 68, 0.25);
        }

        .table {
            width: 100%;
            border-collapse: collapse;
        }

        .table th,
        .table td {
            padding: 1rem 1.5rem;
            text-align: left;
            border-bottom: 1px solid rgba(255, 255, 255, 0.05);
        }

        .table th {
            color: #6b7280;
            font-size: 0.75rem;
            text-transform: uppercase;
            letter-spacing: 0.05em;
            font-weight: 500;
        }

        .table td {
            color: #e0e0e0;
        }

        .table tr:hover td {
            background: rgba(255, 255, 255, 0.02);
        }

        .notifications {
            position: fixed;
            top: 1.5rem;
            right: 1.5rem;
            z-index: 10000;
            display: flex;
            flex-direction: column;
            gap: 0.75rem;
            max-width: 400px;
        }

        .notification {
            padding: 1rem 1.5rem;
            border-radius: 10px;
            display: flex;
            align-items: center;
            justify-content: space-between;
            gap: 1rem;
            box-shadow: 0 8px 32px rgba(0, 0, 0, 0.4);
            animation: slide-in 0.3s ease-out;
            backdrop-filter: blur(10px);
        }

        .notification.info {
            background: linear-gradient(135deg, rgba(59, 130, 246, 0.95) 0%, rgba(37, 99, 235, 0.95) 100%);
        }

        .notification.success {
            background: linear-gradient(135deg, rgba(34, 197, 94, 0.95) 0%, rgba(22, 163, 74, 0.95) 100%);
        }

        .notification.warning {
            background: linear-gradient(135deg, rgba(234, 179, 8, 0.95) 0%, rgba(202, 138, 4, 0.95) 100%);
            color: #000;
        }

        .notification.error {
            background: linear-gradient(135deg, rgba(239, 68, 68, 0.95) 0%, rgba(220, 38, 38, 0.95) 100%);
        }

        .notification-content {
            display: flex;
            align-items: center;
            gap: 0.75rem;
        }

        .notification button {
            background: none;
            border: none;
            color: inherit;
            cursor: pointer;
            font-size: 1.25rem;
            opacity: 0.7;
            padding: 0;
            line-height: 1;
        }

        .notification button:hover {
            opacity: 1;
        }

        @keyframes slide-in {
            from {
                transform: translateX(100%);
                opacity: 0;
            }
            to {
                transform: translateX(0);
                opacity: 1;
            }
        }

        .loading {
            display: flex;
            align-items: center;
            justify-content: center;
            padding: 3rem;
            color: #6b7280;
        }

        .spinner {
            width: 32px;
            height: 32px;
            border: 3px solid rgba(233, 69, 96, 0.2);
            border-top-color: #e94560;
            border-radius: 50%;
            animation: spin 0.8s linear infinite;
        }

        @keyframes spin {
            to { transform: rotate(360deg); }
        }

        .empty-state {
            text-align: center;
            padding: 3rem;
            color: #6b7280;
        }

        .empty-state svg {
            width: 64px;
            height: 64px;
            margin-bottom: 1rem;
            opacity: 0.5;
        }

        .input {
            width: 100%;
            padding: 0.75rem 1rem;
            background: rgba(255, 255, 255, 0.05);
            border: 1px solid rgba(255, 255, 255, 0.1);
            border-radius: 8px;
            color: #fff;
            font-size: 0.925rem;
            transition: all 0.2s ease;
        }

        .input:focus {
            outline: none;
            border-color: #e94560;
            box-shadow: 0 0 0 3px rgba(233, 69, 96, 0.1);
        }

        .input::placeholder {
            color: #6b7280;
        }

        .form-group {
            margin-bottom: 1.25rem;
        }

        .form-group label {
            display: block;
            margin-bottom: 0.5rem;
            color: #9ca3af;
            font-size: 0.875rem;
        }

        .section {
            margin-bottom: 2rem;
        }

        .section-title {
            font-size: 1.125rem;
            font-weight: 600;
            color: #fff;
            margin-bottom: 1rem;
        }

        .grid-2 {
            display: grid;
            grid-template-columns: repeat(2, 1fr);
            gap: 1.5rem;
        }

        .grid-3 {
            display: grid;
            grid-template-columns: repeat(3, 1fr);
            gap: 1.5rem;
        }

        @media (max-width: 768px) {
            .app-shell {
                flex-direction: column;
            }

            .sidebar {
                width: 100%;
                padding: 1rem;
            }

            .sidebar nav ul {
                display: flex;
                overflow-x: auto;
                gap: 0.5rem;
            }

            .sidebar nav li {
                margin-bottom: 0;
            }

            .content {
                padding: 1.5rem;
            }

            .stats-grid {
                grid-template-columns: 1fr;
            }

            .grid-2,
            .grid-3 {
                grid-template-columns: 1fr;
            }
        }

        /* =========================================================================
           Canvas / Studio Styles
           ========================================================================= */

        /* Canvas container */
        .canvas-container {
            position: fixed;
            top: 0;
            left: 0;
            right: 0;
            bottom: 0;
            background: radial-gradient(circle at center, #1a1a2e 0%, #0f0f1a 100%);
            overflow: hidden;
            cursor: grab;
        }

        .canvas-container:active {
            cursor: grabbing;
        }

        .canvas-content {
            position: absolute;
            top: 0;
            left: 0;
            transform-origin: 0 0;
            width: 100%;
            height: 100%;
        }

        /* Canvas add tile button */
        .canvas-add-tile {
            position: absolute;
            bottom: 30px;
            right: 30px;
            width: 160px;
            height: 50px;
            background: linear-gradient(135deg, #e94560 0%, #c73e54 100%);
            border: none;
            border-radius: 12px;
            color: white;
            font-size: 0.95rem;
            font-weight: 500;
            cursor: pointer;
            display: flex;
            align-items: center;
            justify-content: center;
            gap: 0.5rem;
            box-shadow: 0 4px 20px rgba(233, 69, 96, 0.4);
            transition: all 0.2s ease;
        }

        .canvas-add-tile:hover {
            transform: translateY(-2px);
            box-shadow: 0 6px 24px rgba(233, 69, 96, 0.5);
        }

        .add-icon {
            font-size: 1.25rem;
            font-weight: 700;
        }

        /* Canvas controls */
        .canvas-controls {
            position: absolute;
            top: 20px;
            right: 20px;
            display: flex;
            flex-direction: column;
            gap: 0.5rem;
        }

        .canvas-zoom-btn {
            width: 40px;
            height: 40px;
            background: rgba(255, 255, 255, 0.08);
            border: 1px solid rgba(255, 255, 255, 0.1);
            border-radius: 8px;
            color: #e0e0e0;
            font-size: 1rem;
            cursor: pointer;
            transition: all 0.2s ease;
        }

        .canvas-zoom-btn:hover {
            background: rgba(255, 255, 255, 0.15);
            border-color: rgba(255, 255, 255, 0.2);
        }

        /* =========================================================================
           Agent Tile Styles
           ========================================================================= */

        .agent-tile {
            position: absolute;
            background: linear-gradient(135deg, #1a1a2e 0%, #16213e 100%);
            border: 1px solid rgba(255, 255, 255, 0.08);
            border-radius: 12px;
            box-shadow: 0 8px 32px rgba(0, 0, 0, 0.4);
            display: flex;
            flex-direction: column;
            overflow: hidden;
            transition: border-color 0.2s ease, box-shadow 0.2s ease;
        }

        .agent-tile:hover {
            border-color: rgba(233, 69, 96, 0.3);
            box-shadow: 0 12px 40px rgba(0, 0, 0, 0.5);
        }

        .agent-tile.selected {
            border-color: #e94560;
            box-shadow: 0 0 0 2px rgba(233, 69, 96, 0.3), 0 12px 40px rgba(0, 0, 0, 0.5);
        }

        /* Tile header */
        .tile-header {
            display: flex;
            align-items: center;
            justify-content: space-between;
            padding: 0.75rem 1rem;
            background: rgba(0, 0, 0, 0.2);
            border-bottom: 1px solid rgba(255, 255, 255, 0.05);
            cursor: grab;
        }

        .tile-header:active {
            cursor: grabbing;
        }

        .tile-drag-handle {
            display: flex;
            align-items: center;
            gap: 0.75rem;
        }

        .tile-avatar {
            width: 32px;
            height: 32px;
            border-radius: 8px;
            background: linear-gradient(135deg, #e94560 0%, #c73e54 100%);
            display: flex;
            align-items: center;
            justify-content: center;
        }

        .avatar-initial {
            color: white;
            font-weight: 600;
            font-size: 0.875rem;
        }

        .tile-info {
            display: flex;
            flex-direction: column;
        }

        .tile-name {
            font-weight: 600;
            font-size: 0.9rem;
            color: #fff;
        }

        .tile-model {
            font-size: 0.75rem;
            color: #6b7280;
        }

        .tile-actions {
            display: flex;
            gap: 0.25rem;
            opacity: 0;
            transition: opacity 0.2s ease;
        }

        .agent-tile:hover .tile-actions {
            opacity: 1;
        }

        .tile-action-btn {
            width: 28px;
            height: 28px;
            background: rgba(255, 255, 255, 0.05);
            border: none;
            border-radius: 6px;
            color: #9ca3af;
            cursor: pointer;
            font-size: 0.8rem;
            transition: all 0.2s ease;
        }

        .tile-action-btn:hover {
            background: rgba(255, 255, 255, 0.1);
            color: #fff;
        }

        .tile-action-btn.tile-close:hover {
            background: rgba(239, 68, 68, 0.2);
            color: #ef4444;
        }

        /* Tile status bar */
        .tile-status-bar {
            display: flex;
            align-items: center;
            gap: 0.75rem;
            padding: 0.5rem 1rem;
            font-size: 0.75rem;
            background: rgba(0, 0, 0, 0.1);
            border-bottom: 1px solid rgba(255, 255, 255, 0.03);
        }

        .tile-status-indicator {
            display: flex;
            align-items: center;
            gap: 0.4rem;
            padding: 0.2rem 0.6rem;
            border-radius: 20px;
            font-weight: 500;
        }

        .tile-status-idle {
            background: rgba(107, 114, 128, 0.15);
            color: #9ca3af;
        }

        .tile-status-thinking {
            background: rgba(59, 130, 246, 0.15);
            color: #3b82f6;
        }

        .tile-status-acting {
            background: rgba(34, 197, 94, 0.15);
            color: #22c55e;
        }

        .tile-status-waiting {
            background: rgba(234, 179, 8, 0.15);
            color: #eab308;
        }

        .tile-status-error {
            background: rgba(239, 68, 68, 0.15);
            color: #ef4444;
        }

        .tile-status-indicator .status-dot {
            width: 6px;
            height: 6px;
            border-radius: 50%;
            background: currentColor;
        }

        .tile-status-thinking .status-dot {
            animation: pulse 1s infinite;
        }

        .tile-last-message {
            color: #6b7280;
            overflow: hidden;
            text-overflow: ellipsis;
            white-space: nowrap;
        }

        /* Tile content */
        .tile-content {
            flex: 1;
            overflow: hidden;
            padding: 1rem;
        }

        .tile-empty {
            height: 100%;
            display: flex;
            flex-direction: column;
            align-items: center;
            justify-content: center;
            color: #4b5563;
            text-align: center;
        }

        .tile-empty p {
            margin: 0.25rem 0;
        }

        .tile-hint {
            font-size: 0.8rem;
            color: #374151;
        }

        .tile-message {
            font-size: 0.9rem;
            line-height: 1.5;
            color: #e0e0e0;
        }

        /* Tile draft input */
        .tile-draft-container {
            padding: 0.75rem;
            background: rgba(0, 0, 0, 0.2);
            border-top: 1px solid rgba(255, 255, 255, 0.05);
        }

        .tile-draft {
            width: 100%;
            min-height: 60px;
            max-height: 120px;
            padding: 0.75rem;
            background: rgba(255, 255, 255, 0.05);
            border: 1px solid rgba(255, 255, 255, 0.08);
            border-radius: 8px;
            color: #fff;
            font-size: 0.875rem;
            resize: none;
            font-family: inherit;
        }

        .tile-draft:focus {
            outline: none;
            border-color: rgba(233, 69, 96, 0.5);
        }

        .tile-draft::placeholder {
            color: #6b7280;
        }

        .tile-draft-actions {
            display: flex;
            align-items: center;
            justify-content: space-between;
            margin-top: 0.5rem;
        }

        .draft-hint {
            font-size: 0.75rem;
            color: #6b7280;
        }

        .tile-send-btn {
            padding: 0.5rem 1rem;
            background: linear-gradient(135deg, #e94560 0%, #c73e54 100%);
            border: none;
            border-radius: 6px;
            color: white;
            font-size: 0.8rem;
            font-weight: 500;
            cursor: pointer;
            transition: all 0.2s ease;
        }

        .tile-send-btn:hover:not(:disabled) {
            transform: translateY(-1px);
            box-shadow: 0 4px 12px rgba(233, 69, 96, 0.3);
        }

        .tile-send-btn:disabled {
            opacity: 0.5;
            cursor: not-allowed;
        }

        .spinner-small {
            width: 14px;
            height: 14px;
            border: 2px solid rgba(255, 255, 255, 0.3);
            border-top-color: white;
            border-radius: 50%;
            animation: spin 0.8s linear infinite;
        }

        /* Resize handle */
        .tile-resize-handle {
            position: absolute;
            bottom: 0;
            right: 0;
            width: 20px;
            height: 20px;
            cursor: se-resize;
            opacity: 0;
            transition: opacity 0.2s ease;
        }

        .agent-tile:hover .tile-resize-handle {
            opacity: 1;
        }

        .resize-grip {
            position: absolute;
            bottom: 4px;
            right: 4px;
            width: 10px;
            height: 10px;
            background: linear-gradient(135deg, transparent 50%, rgba(255, 255, 255, 0.3) 50%);
            border-radius: 2px;
        }

        /* =========================================================================
           Compact Tile Styles
           ========================================================================= */

        .compact-tile {
            display: flex;
            align-items: center;
            gap: 0.75rem;
            padding: 0.75rem;
            background: rgba(255, 255, 255, 0.03);
            border: 1px solid rgba(255, 255, 255, 0.05);
            border-radius: 8px;
            cursor: pointer;
            transition: all 0.2s ease;
        }

        .compact-tile:hover {
            background: rgba(255, 255, 255, 0.06);
            border-color: rgba(255, 255, 255, 0.1);
        }

        .compact-tile-avatar {
            width: 36px;
            height: 36px;
            border-radius: 8px;
            background: linear-gradient(135deg, #e94560 0%, #c73e54 100%);
            display: flex;
            align-items: center;
            justify-content: center;
            color: white;
            font-weight: 600;
            font-size: 0.9rem;
            flex-shrink: 0;
        }

        .compact-tile-info {
            flex: 1;
            min-width: 0;
        }

        .compact-tile-name {
            font-weight: 500;
            font-size: 0.875rem;
            color: #fff;
            white-space: nowrap;
            overflow: hidden;
            text-overflow: ellipsis;
        }

        .compact-tile-preview {
            font-size: 0.75rem;
            color: #6b7280;
            white-space: nowrap;
            overflow: hidden;
            text-overflow: ellipsis;
        }

        .compact-tile-status {
            flex-shrink: 0;
        }

        .compact-tile-status .status-dot {
            width: 8px;
            height: 8px;
            border-radius: 50%;
            display: block;
        }

        .compact-tile-status-idle .status-dot {
            background: #6b7280;
        }

        .compact-tile-status-thinking .status-dot {
            background: #3b82f6;
            animation: pulse 1s infinite;
        }

        .compact-tile-status-acting .status-dot {
            background: #22c55e;
        }

        .compact-tile-status-waiting .status-dot {
            background: #eab308;
        }

        .compact-tile-status-error .status-dot {
            background: #ef4444;
        }

        /* =========================================================================
           Chat Panel Styles
           ========================================================================= */

        .chat-panel {
            display: flex;
            flex-direction: column;
            height: 100%;
            background: #0f0f1a;
        }

        .chat-header {
            display: flex;
            align-items: center;
            justify-content: space-between;
            padding: 1rem 1.25rem;
            background: linear-gradient(135deg, #1a1a2e 0%, #16213e 100%);
            border-bottom: 1px solid rgba(255, 255, 255, 0.05);
        }

        .chat-header-info {
            display: flex;
            flex-direction: column;
        }

        .chat-title {
            font-size: 1rem;
            font-weight: 600;
            color: #fff;
        }

        .chat-agent-id {
            font-size: 0.75rem;
            color: #6b7280;
            font-family: monospace;
        }

        .chat-actions {
            display: flex;
            gap: 0.5rem;
        }

        .chat-action-btn {
            width: 32px;
            height: 32px;
            background: rgba(255, 255, 255, 0.05);
            border: none;
            border-radius: 6px;
            color: #9ca3af;
            cursor: pointer;
            transition: all 0.2s ease;
        }

        .chat-action-btn:hover {
            background: rgba(255, 255, 255, 0.1);
            color: #fff;
        }

        /* Chat messages */
        .chat-messages {
            flex: 1;
            overflow-y: auto;
            padding: 1.25rem;
            display: flex;
            flex-direction: column;
            gap: 1rem;
        }

        .chat-empty {
            flex: 1;
            display: flex;
            flex-direction: column;
            align-items: center;
            justify-content: center;
            color: #6b7280;
            text-align: center;
        }

        .chat-empty-icon {
            font-size: 3rem;
            margin-bottom: 1rem;
            opacity: 0.5;
        }

        .chat-empty h3 {
            color: #9ca3af;
            margin-bottom: 0.5rem;
        }

        .chat-message {
            max-width: 85%;
            border-radius: 12px;
        }

        .message-user {
            align-self: flex-end;
        }

        .message-assistant {
            align-self: flex-start;
        }

        .message-system {
            align-self: center;
            max-width: 90%;
        }

        .message-tool {
            align-self: center;
            max-width: 95%;
        }

        .message-header {
            display: flex;
            align-items: center;
            gap: 0.75rem;
            margin-bottom: 0.5rem;
            font-size: 0.75rem;
        }

        .message-role {
            font-weight: 600;
            color: #9ca3af;
        }

        .message-user .message-role {
            color: #e94560;
        }

        .message-time {
            color: #4b5563;
        }

        .message-actions {
            display: flex;
            gap: 0.25rem;
            margin-left: auto;
            opacity: 0;
            transition: opacity 0.2s ease;
        }

        .chat-message:hover .message-actions {
            opacity: 1;
        }

        .message-action {
            width: 24px;
            height: 24px;
            background: rgba(255, 255, 255, 0.05);
            border: none;
            border-radius: 4px;
            color: #6b7280;
            cursor: pointer;
            font-size: 0.7rem;
            transition: all 0.2s ease;
        }

        .message-action:hover {
            background: rgba(255, 255, 255, 0.1);
            color: #fff;
        }

        .message-content {
            padding: 0.75rem 1rem;
            background: rgba(255, 255, 255, 0.03);
            border: 1px solid rgba(255, 255, 255, 0.05);
        }

        .message-user .message-content {
            background: linear-gradient(135deg, #e94560 0%, #c73e54 100%);
            border: none;
            color: white;
        }

        .message-text {
            font-size: 0.9rem;
            line-height: 1.6;
            white-space: pre-wrap;
            word-break: break-word;
        }

        .message-tool {
            background: rgba(59, 130, 246, 0.1);
            border: 1px solid rgba(59, 130, 246, 0.2);
        }

        /* Tool calls */
        .tool-call {
            margin: 0.5rem 0;
            padding: 0.75rem;
            background: rgba(0, 0, 0, 0.2);
            border-radius: 8px;
        }

        .tool-call-header {
            display: flex;
            align-items: center;
            justify-content: space-between;
            margin-bottom: 0.5rem;
        }

        .tool-name {
            font-weight: 600;
            font-size: 0.85rem;
            color: #fff;
            font-family: monospace;
        }

        .tool-status {
            font-size: 0.75rem;
            padding: 0.15rem 0.5rem;
            border-radius: 20px;
        }

        .status-pending {
            background: rgba(107, 114, 128, 0.15);
            color: #9ca3af;
        }

        .status-progress {
            background: rgba(59, 130, 246, 0.15);
            color: #3b82f6;
        }

        .status-completed {
            background: rgba(34, 197, 94, 0.15);
            color: #22c55e;
        }

        .status-failed {
            background: rgba(239, 68, 68, 0.15);
            color: #ef4444;
        }

        .tool-args {
            font-size: 0.8rem;
            color: #9ca3af;
            background: rgba(0, 0, 0, 0.3);
            padding: 0.5rem;
            border-radius: 4px;
            overflow-x: auto;
            margin: 0;
        }

        /* Chat input */
        .chat-input-container {
            padding: 1rem 1.25rem;
            background: linear-gradient(135deg, #1a1a2e 0%, #16213e 100%);
            border-top: 1px solid rgba(255, 255, 255, 0.05);
        }

        .chat-input {
            width: 100%;
            min-height: 80px;
            max-height: 200px;
            padding: 0.75rem 1rem;
            background: rgba(255, 255, 255, 0.05);
            border: 1px solid rgba(255, 255, 255, 0.08);
            border-radius: 12px;
            color: #fff;
            font-size: 0.9rem;
            resize: none;
            font-family: inherit;
        }

        .chat-input:focus {
            outline: none;
            border-color: rgba(233, 69, 96, 0.5);
        }

        .chat-input::placeholder {
            color: #6b7280;
        }

        .chat-input-actions {
            display: flex;
            align-items: center;
            justify-content: space-between;
            margin-top: 0.75rem;
        }

        .input-hint {
            font-size: 0.75rem;
            color: #6b7280;
        }

        .chat-send-btn {
            width: 40px;
            height: 40px;
            background: linear-gradient(135deg, #e94560 0%, #c73e54 100%);
            border: none;
            border-radius: 10px;
            color: white;
            cursor: pointer;
            display: flex;
            align-items: center;
            justify-content: center;
            transition: all 0.2s ease;
        }

        .chat-send-btn:hover:not(:disabled) {
            transform: scale(1.05);
            box-shadow: 0 4px 12px rgba(233, 69, 96, 0.3);
        }

        .chat-send-btn:disabled {
            opacity: 0.5;
            cursor: not-allowed;
        }

        .send-icon {
            font-size: 1rem;
        }

        /* Streaming indicator */
        .chat-streaming-indicator {
            display: flex;
            align-items: center;
            gap: 0.5rem;
            padding: 0.5rem 1rem;
            color: #6b7280;
            font-size: 0.85rem;
        }

        .streaming-dot {
            width: 8px;
            height: 8px;
            background: #3b82f6;
            border-radius: 50%;
            animation: pulse 1s infinite;
        }

        .hidden {
            display: none !important;
        }

        /* Cursor animation for streaming */
        .message-streaming .cursor {
            display: inline-block;
            width: 2px;
            height: 1.2em;
            background: currentColor;
            animation: blink 1s step-end infinite;
            vertical-align: text-bottom;
            margin-left: 2px;
        }

        @keyframes blink {
            0%, 100% { opacity: 1; }
            50% { opacity: 0; }
        }
    "#;

    view! {
        <Style>{styles}</Style>
    }
}
