//! A2UI Protocol
//!
//! Agent-to-UI protocol for canvas communication.
//! Defines serialization formats for canvas updates and components
//! to ensure consistent communication between the backend and frontend.

use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::canvas::types::*;

/// The A2UI (Agent-to-UI) protocol for canvas communication
pub struct A2UIProtocol;

impl A2UIProtocol {
    /// Serialize a full canvas update for the frontend
    ///
    /// This produces a complete snapshot of the canvas state suitable
    /// for initial load or full refresh.
    pub fn serialize_canvas(canvas: &Canvas) -> serde_json::Value {
        json!({
            "version": "1.0",
            "type": "canvas",
            "id": canvas.id,
            "session_key": canvas.session_key,
            "state": Self::serialize_canvas_state(&canvas.state),
            "components": canvas.components.iter()
                .map(Self::serialize_component)
                .collect::<Vec<_>>(),
            "meta": {
                "created_at": canvas.created_at,
                "updated_at": canvas.updated_at,
                "component_count": canvas.components.len()
            }
        })
    }

    /// Serialize canvas state (without components)
    pub fn serialize_canvas_state(state: &CanvasState) -> serde_json::Value {
        json!({
            "title": state.title,
            "theme": state.theme,
            "layout": Self::serialize_layout(&state.layout),
            "data": state.data
        })
    }

    /// Serialize a layout configuration
    pub fn serialize_layout(layout: &Layout) -> serde_json::Value {
        match layout {
            Layout::Stack => json!({ "type": "stack" }),
            Layout::Grid { cols } => json!({
                "type": "grid",
                "cols": cols
            }),
            Layout::Flex { direction } => json!({
                "type": "flex",
                "direction": match direction {
                    FlexDirection::Row => "row",
                    FlexDirection::Column => "column",
                    FlexDirection::RowReverse => "row-reverse",
                    FlexDirection::ColumnReverse => "column-reverse",
                }
            }),
            Layout::Absolute => json!({ "type": "absolute" }),
        }
    }

    /// Serialize a single component
    pub fn serialize_component(component: &Component) -> serde_json::Value {
        match component {
            Component::Text { id, content, style } => {
                let mut obj = json!({
                    "type": "text",
                    "id": id,
                    "content": content
                });
                if let Some(s) = style {
                    obj["style"] = Self::serialize_text_style(s);
                }
                obj
            }
            Component::Markdown { id, content } => json!({
                "type": "markdown",
                "id": id,
                "content": content
            }),
            Component::Image { id, url, alt, style } => {
                let mut obj = json!({
                    "type": "image",
                    "id": id,
                    "url": url
                });
                if let Some(a) = alt {
                    obj["alt"] = json!(a);
                }
                if let Some(s) = style {
                    obj["style"] = Self::serialize_image_style(s);
                }
                obj
            }
            Component::Button { id, label, action, variant, payload } => {
                let mut obj = json!({
                    "type": "button",
                    "id": id,
                    "label": label,
                    "action": action
                });
                if let Some(v) = variant {
                    obj["variant"] = json!(match v {
                        ButtonVariant::Primary => "primary",
                        ButtonVariant::Secondary => "secondary",
                        ButtonVariant::Outline => "outline",
                        ButtonVariant::Ghost => "ghost",
                        ButtonVariant::Danger => "danger",
                    });
                }
                if let Some(p) = payload {
                    obj["payload"] = p.clone();
                }
                obj
            }
            Component::Input { id, placeholder, value, label, on_change } => {
                let mut obj = json!({
                    "type": "input",
                    "id": id
                });
                if let Some(p) = placeholder {
                    obj["placeholder"] = json!(p);
                }
                if let Some(v) = value {
                    obj["value"] = json!(v);
                }
                if let Some(l) = label {
                    obj["label"] = json!(l);
                }
                if let Some(oc) = on_change {
                    obj["on_change"] = json!(oc);
                }
                obj
            }
            Component::Card { id, title, children } => {
                let mut obj = json!({
                    "type": "card",
                    "id": id,
                    "children": children.iter().map(Self::serialize_component).collect::<Vec<_>>()
                });
                if let Some(t) = title {
                    obj["title"] = json!(t);
                }
                obj
            }
            Component::List { id, items, ordered } => {
                let mut obj = json!({
                    "type": "list",
                    "id": id,
                    "items": items.iter().map(Self::serialize_component).collect::<Vec<_>>()
                });
                if let Some(o) = ordered {
                    obj["ordered"] = json!(o);
                }
                obj
            }
            Component::Table { id, headers, rows, caption } => {
                let mut obj = json!({
                    "type": "table",
                    "id": id,
                    "headers": headers,
                    "rows": rows
                });
                if let Some(c) = caption {
                    obj["caption"] = json!(c);
                }
                obj
            }
            Component::Chart { id, chart_type, data, title } => {
                let mut obj = json!({
                    "type": "chart",
                    "id": id,
                    "chart_type": match chart_type {
                        ChartType::Line => "line",
                        ChartType::Bar => "bar",
                        ChartType::Pie => "pie",
                        ChartType::Area => "area",
                        ChartType::Scatter => "scatter",
                        ChartType::Radar => "radar",
                    },
                    "data": Self::serialize_chart_data(data)
                });
                if let Some(t) = title {
                    obj["title"] = json!(t);
                }
                obj
            }
            Component::Progress { id, value, max, label, unit } => {
                let mut obj = json!({
                    "type": "progress",
                    "id": id,
                    "value": value,
                    "max": max,
                    "percentage": (value / max * 100.0).min(100.0)
                });
                if let Some(l) = label {
                    obj["label"] = json!(l);
                }
                if let Some(u) = unit {
                    obj["unit"] = json!(u);
                }
                obj
            }
            Component::Status { id, status, message } => json!({
                "type": "status",
                "id": id,
                "status": match status {
                    StatusType::Info => "info",
                    StatusType::Success => "success",
                    StatusType::Warning => "warning",
                    StatusType::Error => "error",
                    StatusType::Loading => "loading",
                },
                "message": message
            }),
            Component::Code { id, language, code, filename } => {
                let mut obj = json!({
                    "type": "code",
                    "id": id,
                    "code": code
                });
                if let Some(l) = language {
                    obj["language"] = json!(l);
                }
                if let Some(f) = filename {
                    obj["filename"] = json!(f);
                }
                obj
            }
            Component::Iframe { id, src, title, height } => {
                let mut obj = json!({
                    "type": "iframe",
                    "id": id,
                    "src": src
                });
                if let Some(t) = title {
                    obj["title"] = json!(t);
                }
                if let Some(h) = height {
                    obj["height"] = json!(h);
                }
                obj
            }
            Component::Form { id, children, action } => json!({
                "type": "form",
                "id": id,
                "action": action,
                "children": children.iter().map(Self::serialize_component).collect::<Vec<_>>()
            }),
            Component::Select { id, options, value, label, on_change } => {
                let mut obj = json!({
                    "type": "select",
                    "id": id,
                    "options": options.iter().map(|o| json!({
                        "value": o.value,
                        "label": o.label
                    })).collect::<Vec<_>>()
                });
                if let Some(v) = value {
                    obj["value"] = json!(v);
                }
                if let Some(l) = label {
                    obj["label"] = json!(l);
                }
                if let Some(oc) = on_change {
                    obj["on_change"] = json!(oc);
                }
                obj
            }
            Component::Checkbox { id, label, checked, on_toggle } => {
                let mut obj = json!({
                    "type": "checkbox",
                    "id": id,
                    "label": label,
                    "checked": checked
                });
                if let Some(ot) = on_toggle {
                    obj["on_toggle"] = json!(ot);
                }
                obj
            }
            Component::Divider { id } => json!({
                "type": "divider",
                "id": id
            }),
            Component::Spacer { id, size } => json!({
                "type": "spacer",
                "id": id,
                "size": size
            }),
            Component::Custom { id, component_type, props } => {
                let mut obj = json!({
                    "type": "custom",
                    "id": id,
                    "component_type": component_type
                });
                if let Some(p) = props {
                    obj["props"] = p.clone();
                }
                obj
            }
        }
    }

    /// Serialize text style
    fn serialize_text_style(style: &TextStyle) -> serde_json::Value {
        let mut obj = json!({});
        if let Some(s) = &style.size {
            obj["size"] = json!(match s {
                TextSize::Xs => "xs",
                TextSize::Sm => "sm",
                TextSize::Base => "base",
                TextSize::Lg => "lg",
                TextSize::Xl => "xl",
                TextSize::Xl2 => "2xl",
                TextSize::Xl3 => "3xl",
                TextSize::Xl4 => "4xl",
            });
        }
        if let Some(w) = &style.weight {
            obj["weight"] = json!(match w {
                TextWeight::Normal => "normal",
                TextWeight::Medium => "medium",
                TextWeight::Semibold => "semibold",
                TextWeight::Bold => "bold",
            });
        }
        if let Some(c) = &style.color {
            obj["color"] = json!(c);
        }
        if let Some(a) = &style.align {
            obj["align"] = json!(match a {
                TextAlign::Left => "left",
                TextAlign::Center => "center",
                TextAlign::Right => "right",
                TextAlign::Justify => "justify",
            });
        }
        obj
    }

    /// Serialize image style
    fn serialize_image_style(style: &ImageStyle) -> serde_json::Value {
        let mut obj = json!({});
        if let Some(w) = style.width {
            obj["width"] = json!(w);
        }
        if let Some(h) = style.height {
            obj["height"] = json!(h);
        }
        if let Some(of) = &style.object_fit {
            obj["object_fit"] = json!(of);
        }
        if let Some(br) = style.border_radius {
            obj["border_radius"] = json!(br);
        }
        obj
    }

    /// Serialize chart data
    fn serialize_chart_data(data: &ChartData) -> serde_json::Value {
        json!({
            "labels": data.labels,
            "datasets": data.datasets.iter().map(|d| json!({
                "label": d.label,
                "data": d.data,
                "color": d.color,
                "fill": d.fill
            })).collect::<Vec<_>>()
        })
    }

    /// Serialize a canvas delta (incremental update)
    pub fn serialize_delta(delta: &CanvasDelta) -> serde_json::Value {
        json!({
            "version": "1.0",
            "type": "delta",
            "canvas_id": delta.canvas_id,
            "change_type": match delta.change_type {
                ChangeType::ComponentAdded => "component_added",
                ChangeType::ComponentRemoved => "component_removed",
                ChangeType::ComponentUpdated => "component_updated",
                ChangeType::ComponentReplaced => "component_replaced",
                ChangeType::StateChanged => "state_changed",
                ChangeType::DataChanged => "data_changed",
                ChangeType::Cleared => "cleared",
            },
            "component_ids": delta.component_ids,
            "changes": delta.changes,
            "timestamp": delta.timestamp
        })
    }

    /// Serialize a canvas event
    pub fn serialize_event(event: &CanvasEvent) -> serde_json::Value {
        match event {
            CanvasEvent::Updated { canvas_id, delta } => json!({
                "type": "updated",
                "canvas_id": canvas_id,
                "delta": Self::serialize_delta(delta)
            }),
            CanvasEvent::Interaction { canvas_id, component_id, interaction_type, data } => json!({
                "type": "interaction",
                "canvas_id": canvas_id,
                "component_id": component_id,
                "interaction_type": interaction_type,
                "data": data
            }),
            CanvasEvent::EvalResult { canvas_id, result, error } => {
                let mut obj = json!({
                    "type": "eval_result",
                    "canvas_id": canvas_id,
                    "result": result
                });
                if let Some(e) = error {
                    obj["error"] = json!(e);
                }
                obj
            }
            CanvasEvent::Subscribed { canvas_id, subscriber_count } => json!({
                "type": "subscribed",
                "canvas_id": canvas_id,
                "subscriber_count": subscriber_count
            }),
            CanvasEvent::Unsubscribed { canvas_id, subscriber_count } => json!({
                "type": "unsubscribed",
                "canvas_id": canvas_id,
                "subscriber_count": subscriber_count
            }),
            CanvasEvent::FormSubmit { canvas_id, form_id, values } => json!({
                "type": "form_submit",
                "canvas_id": canvas_id,
                "form_id": form_id,
                "values": values
            }),
            CanvasEvent::InputChange { canvas_id, input_id, value } => json!({
                "type": "input_change",
                "canvas_id": canvas_id,
                "input_id": input_id,
                "value": value
            }),
            CanvasEvent::SelectChange { canvas_id, select_id, value } => json!({
                "type": "select_change",
                "canvas_id": canvas_id,
                "select_id": select_id,
                "value": value
            }),
            CanvasEvent::CheckboxToggle { canvas_id, checkbox_id, checked } => json!({
                "type": "checkbox_toggle",
                "canvas_id": canvas_id,
                "checkbox_id": checkbox_id,
                "checked": checked
            }),
        }
    }

    /// Deserialize a component from JSON
    pub fn deserialize_component(value: &serde_json::Value) -> std::result::Result<Component, String> {
        // The Component type already derives Deserialize, so we can use that
        serde_json::from_value(value.clone())
            .map_err(|e| format!("Failed to deserialize component: {}", e))
    }

    /// Deserialize a canvas from JSON
    pub fn deserialize_canvas(value: &serde_json::Value) -> std::result::Result<Canvas, String> {
        serde_json::from_value(value.clone())
            .map_err(|e| format!("Failed to deserialize canvas: {}", e))
    }

    /// Create a message envelope for WebSocket transmission
    pub fn create_envelope(msg_type: &str, payload: serde_json::Value) -> serde_json::Value {
        json!({
            "version": "1.0",
            "type": msg_type,
            "timestamp": now_ms(),
            "payload": payload
        })
    }

    /// Parse a message envelope from WebSocket
    pub fn parse_envelope(value: &serde_json::Value) -> std::result::Result<(String, serde_json::Value), String> {
        let msg_type = value
            .get("type")
            .and_then(|v| v.as_str())
            .ok_or("Missing message type")?;
        
        let payload = value
            .get("payload")
            .cloned()
            .unwrap_or(json!({}));
        
        Ok((msg_type.to_string(), payload))
    }
}

/// Get current timestamp in milliseconds
fn now_ms() -> u64 {
    use std::time::{SystemTime, UNIX_EPOCH};
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as u64
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_serialize_canvas() {
        let canvas = Canvas::new("test-1", "session-1")
            .with_title("Test Canvas");
        
        let json = A2UIProtocol::serialize_canvas(&canvas);
        
        assert_eq!(json["id"], "test-1");
        assert_eq!(json["type"], "canvas");
        assert_eq!(json["state"]["title"], "Test Canvas");
    }

    #[test]
    fn test_serialize_component_text() {
        let component = Component::text("t1", "Hello World");
        let json = A2UIProtocol::serialize_component(&component);
        
        assert_eq!(json["type"], "text");
        assert_eq!(json["id"], "t1");
        assert_eq!(json["content"], "Hello World");
    }

    #[test]
    fn test_serialize_component_progress() {
        let component = Component::progress("p1", 50.0, 100.0);
        let json = A2UIProtocol::serialize_component(&component);
        
        assert_eq!(json["type"], "progress");
        assert_eq!(json["value"], 50.0);
        assert_eq!(json["max"], 100.0);
        assert_eq!(json["percentage"], 50.0);
    }

    #[test]
    fn test_serialize_component_status() {
        let component = Component::status("s1", StatusType::Success, "Done!");
        let json = A2UIProtocol::serialize_component(&component);
        
        assert_eq!(json["type"], "status");
        assert_eq!(json["status"], "success");
        assert_eq!(json["message"], "Done!");
    }

    #[test]
    fn test_serialize_layout() {
        let layout = Layout::Grid { cols: 3 };
        let json = A2UIProtocol::serialize_layout(&layout);
        
        assert_eq!(json["type"], "grid");
        assert_eq!(json["cols"], 3);
    }

    #[test]
    fn test_serialize_delta() {
        let delta = CanvasDelta {
            canvas_id: "c1".to_string(),
            change_type: ChangeType::ComponentAdded,
            component_ids: Some(vec!["comp1".to_string()]),
            changes: None,
            timestamp: 12345,
        };
        
        let json = A2UIProtocol::serialize_delta(&delta);
        
        assert_eq!(json["type"], "delta");
        assert_eq!(json["canvas_id"], "c1");
        assert_eq!(json["change_type"], "component_added");
    }

    #[test]
    fn test_serialize_event() {
        let event = CanvasEvent::Interaction {
            canvas_id: "c1".to_string(),
            component_id: "btn1".to_string(),
            interaction_type: "click".to_string(),
            data: json!({"x": 100, "y": 200}),
        };
        
        let json = A2UIProtocol::serialize_event(&event);
        
        assert_eq!(json["type"], "interaction");
        assert_eq!(json["canvas_id"], "c1");
        assert_eq!(json["component_id"], "btn1");
    }

    #[test]
    fn test_create_envelope() {
        let envelope = A2UIProtocol::create_envelope("update", json!({"id": "test"}));
        
        assert_eq!(envelope["version"], "1.0");
        assert_eq!(envelope["type"], "update");
        assert_eq!(envelope["payload"]["id"], "test");
    }

    #[test]
    fn test_parse_envelope() {
        let envelope = json!({
            "version": "1.0",
            "type": "command",
            "payload": {"action": "reset"}
        });
        
        let (msg_type, payload) = A2UIProtocol::parse_envelope(&envelope).unwrap();
        
        assert_eq!(msg_type, "command");
        assert_eq!(payload["action"], "reset");
    }

    #[test]
    fn test_roundtrip_component() {
        let original = Component::text("t1", "Hello");
        let serialized = A2UIProtocol::serialize_component(&original);
        let deserialized = A2UIProtocol::deserialize_component(&serialized).unwrap();
        
        assert_eq!(original.id(), deserialized.id());
    }
}
