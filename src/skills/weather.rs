//! Weather Skill
//!
//! Get current weather and forecasts using free services (wttr.in, Open-Meteo).
//! No API keys required.

use serde_json::json;
use std::sync::Arc;
use tokio::process::Command;

use crate::tools::{Tool, ToolError, ToolOutput};

/// Get current weather from wttr.in
pub struct WeatherCurrentTool;

impl Tool for WeatherCurrentTool {
    fn name(&self) -> &str {
        "weather_current"
    }

    fn description(&self) -> &str {
        "Get current weather for a location using wttr.in. Supports city names, airport codes, and coordinates."
    }

    fn parameters_schema(&self) -> serde_json::Value {
        json!({
            "type": "object",
            "properties": {
                "location": {
                    "type": "string",
                    "description": "Location (city name, airport code, or coordinates)"
                },
                "format": {
                    "type": "string",
                    "description": "Output format string (default: compact)",
                    "default": "%l: %c %t %h %w"
                },
                "units": {
                    "type": "string",
                    "description": "Unit system: m (metric), u (USCS)",
                    "enum": ["m", "u"],
                    "default": "m"
                }
            },
            "required": ["location"]
        })
    }

    fn requires_approval(&self) -> bool {
        false
    }

    fn category(&self) -> Option<&str> {
        Some("information")
    }

    fn execute(
        &self,
        params: serde_json::Value,
    ) -> crate::tools::BoxFuture<'_, crate::tools::Result<ToolOutput>> {
        Box::pin(async move {
            let location = params
                .get("location")
                .and_then(|v| v.as_str())
                .ok_or_else(|| ToolError::InvalidParameters("location parameter required".to_string()))?;

            let format = params
                .get("format")
                .and_then(|v| v.as_str())
                .unwrap_or("%l: %c %t %h %w");

            let units = params.get("units").and_then(|v| v.as_str()).unwrap_or("m");

            let url = format!(
                "https://wttr.in/{}?format={}&{}",
                urlencoding::encode(location),
                urlencoding::encode(format),
                units
            );

            let output = Command::new("curl")
                .arg("-s")
                .arg(url)
                .output()
                .await
                .map_err(|e| format!("Failed to fetch weather: {}", e))?;

            if output.status.success() {
                Ok(ToolOutput::success(String::from_utf8_lossy(&output.stdout).to_string()))
            } else {
                Ok(ToolOutput::error("Failed to fetch weather data".to_string()))
            }
        })
    }
}

/// Get weather forecast from wttr.in
pub struct WeatherForecastTool;

impl Tool for WeatherForecastTool {
    fn name(&self) -> &str {
        "weather_forecast"
    }

    fn description(&self) -> &str {
        "Get weather forecast for a location using wttr.in. Returns multi-day forecast."
    }

    fn parameters_schema(&self) -> serde_json::Value {
        json!({
            "type": "object",
            "properties": {
                "location": {
                    "type": "string",
                    "description": "Location (city name, airport code, or coordinates)"
                },
                "days": {
                    "type": "integer",
                    "description": "Number of days (0-3, 0 = today only)",
                    "default": 3
                },
                "units": {
                    "type": "string",
                    "description": "Unit system: m (metric), u (USCS)",
                    "enum": ["m", "u"],
                    "default": "m"
                }
            },
            "required": ["location"]
        })
    }

    fn requires_approval(&self) -> bool {
        false
    }

    fn category(&self) -> Option<&str> {
        Some("information")
    }

    fn execute(
        &self,
        params: serde_json::Value,
    ) -> crate::tools::BoxFuture<'_, crate::tools::Result<ToolOutput>> {
        Box::pin(async move {
            let location = params
                .get("location")
                .and_then(|v| v.as_str())
                .ok_or_else(|| ToolError::InvalidParameters("location parameter required".to_string()))?;

            let days = params
                .get("days")
                .and_then(|v| v.as_u64())
                .unwrap_or(3);

            let units = params.get("units").and_then(|v| v.as_str()).unwrap_or("m");

            let url = format!(
                "https://wttr.in/{}?{}{}",
                urlencoding::encode(location),
                days,
                units
            );

            let output = Command::new("curl")
                .arg("-s")
                .arg(url)
                .output()
                .await
                .map_err(|e| format!("Failed to fetch forecast: {}", e))?;

            if output.status.success() {
                Ok(ToolOutput::success(String::from_utf8_lossy(&output.stdout).to_string()))
            } else {
                Ok(ToolOutput::error("Failed to fetch weather data".to_string()))
            }
        })
    }
}

/// Get weather from Open-Meteo (JSON output)
pub struct WeatherOpenMeteoTool;

impl Tool for WeatherOpenMeteoTool {
    fn name(&self) -> &str {
        "weather_open_meteo"
    }

    fn description(&self) -> &str {
        "Get weather data from Open-Meteo API. Returns JSON with structured data including temperature, humidity, windspeed, and weather codes. Supports both coordinates and city name geocoding."
    }

    fn parameters_schema(&self) -> serde_json::Value {
        json!({
            "type": "object",
            "properties": {
                "latitude": {
                    "type": "number",
                    "description": "Latitude coordinate (optional if location provided)"
                },
                "longitude": {
                    "type": "number",
                    "description": "Longitude coordinate (optional if location provided)"
                },
                "location": {
                    "type": "string",
                    "description": "City name for geocoding (optional if coordinates provided)"
                },
                "current": {
                    "type": "boolean",
                    "description": "Include current weather",
                    "default": true
                },
                "hourly": {
                    "type": "boolean",
                    "description": "Include hourly forecast",
                    "default": false
                },
                "daily": {
                    "type": "boolean",
                    "description": "Include daily forecast",
                    "default": false
                },
                "timezone": {
                    "type": "string",
                    "description": "Timezone for data (auto-detected if not specified)",
                    "default": "auto"
                }
            }
        })
    }

    fn requires_approval(&self) -> bool {
        false
    }

    fn category(&self) -> Option<&str> {
        Some("information")
    }

    fn execute(
        &self,
        params: serde_json::Value,
    ) -> crate::tools::BoxFuture<'_, crate::tools::Result<ToolOutput>> {
        Box::pin(async move {
            // Check if we have coordinates or need geocoding
            let (latitude, longitude) = if let (Some(lat), Some(lon)) = (
                params.get("latitude").and_then(|v| v.as_f64()),
                params.get("longitude").and_then(|v| v.as_f64()),
            ) {
                (lat, lon)
            } else if let Some(location) = params.get("location").and_then(|v| v.as_str()) {
                // Geocode the location using Open-Meteo Geocoding API
                let geocode_url = format!(
                    "https://geocoding-api.open-meteo.com/v1/search?name={}&count=1",
                    urlencoding::encode(location)
                );

                let geo_output = Command::new("curl")
                    .arg("-s")
                    .arg(&geocode_url)
                    .output()
                    .await
                    .map_err(|e| format!("Failed to geocode location: {}", e))?;

                if !geo_output.status.success() {
                    return Ok(ToolOutput::error("Failed to geocode location".to_string()));
                }

                let geo_json: serde_json::Value =
                    serde_json::from_str(&String::from_utf8_lossy(&geo_output.stdout))
                        .map_err(|e| format!("Invalid geocoding response: {}", e))?;

                let lat = geo_json["results"]
                    .as_array()
                    .and_then(|arr| arr.first())
                    .and_then(|r| r.get("latitude"))
                    .and_then(|v| v.as_f64())
                    .ok_or_else(|| ToolError::InvalidParameters(
                        "Could not geocode location".to_string(),
                    ))?;

                let lon = geo_json["results"]
                    .as_array()
                    .and_then(|arr| arr.first())
                    .and_then(|r| r.get("longitude"))
                    .and_then(|v| v.as_f64())
                    .ok_or_else(|| ToolError::InvalidParameters(
                        "Could not geocode location".to_string(),
                    ))?;

                (lat, lon)
            } else {
                return Err(ToolError::InvalidParameters(
                    "Either latitude/longitude or location is required".to_string(),
                ));
            };

            let current = params.get("current").and_then(|v| v.as_bool()).unwrap_or(true);
            let hourly = params.get("hourly").and_then(|v| v.as_bool()).unwrap_or(false);
            let daily = params.get("daily").and_then(|v| v.as_bool()).unwrap_or(false);
            let timezone = params.get("timezone").and_then(|v| v.as_str()).unwrap_or("auto");

            let mut url = format!(
                "https://api.open-meteo.com/v1/forecast?latitude={}&longitude={}&timezone={}",
                latitude, longitude, timezone
            );

            if current {
                url.push_str("&current=temperature_2m,relative_humidity_2m,apparent_temperature,precipitation,rain,showers,snowfall,weather_code,cloud_cover,pressure_msl,surface_pressure,wind_speed_10m,wind_direction_10m");
            }
            if hourly {
                url.push_str("&hourly=temperature_2m,relative_humidity_2m,precipitation,rain,snowfall,weather_code,cloud_cover,pressure_msl,wind_speed_10m,wind_direction_10m");
            }
            if daily {
                url.push_str("&daily=weather_code,temperature_2m_max,temperature_2m_min,sunrise,sunset,uv_index_max,precipitation_sum,rain_sum,snowfall_sum,precipitation_hours");
            }

            let output = Command::new("curl")
                .arg("-s")
                .arg(&url)
                .output()
                .await
                .map_err(|e| format!("Failed to fetch weather: {}", e))?;

            if output.status.success() {
                Ok(ToolOutput::success(String::from_utf8_lossy(&output.stdout).to_string()))
            } else {
                Ok(ToolOutput::error("Failed to fetch weather data".to_string()))
            }
        })
    }
}

/// Get weather as PNG image
pub struct WeatherPngTool;

impl Tool for WeatherPngTool {
    fn name(&self) -> &str {
        "weather_png"
    }

    fn description(&self) -> &str {
        "Get weather as a PNG image from wttr.in."
    }

    fn parameters_schema(&self) -> serde_json::Value {
        json!({
            "type": "object",
            "properties": {
                "location": {
                    "type": "string",
                    "description": "Location (city name or airport code)"
                },
                "output": {
                    "type": "string",
                    "description": "Output file path for the PNG",
                    "default": "/tmp/weather.png"
                }
            },
            "required": ["location"]
        })
    }

    fn requires_approval(&self) -> bool {
        false
    }

    fn category(&self) -> Option<&str> {
        Some("information")
    }

    fn execute(
        &self,
        params: serde_json::Value,
    ) -> crate::tools::BoxFuture<'_, crate::tools::Result<ToolOutput>> {
        Box::pin(async move {
            let location = params
                .get("location")
                .and_then(|v| v.as_str())
                .ok_or_else(|| ToolError::InvalidParameters("location parameter required".to_string()))?;

            let output_path = params
                .get("output")
                .and_then(|v| v.as_str())
                .unwrap_or("/tmp/weather.png");

            let url = format!(
                "https://wttr.in/{}.png",
                urlencoding::encode(location)
            );

            let output = Command::new("curl")
                .arg("-s")
                .arg(&url)
                .arg("-o")
                .arg(output_path)
                .output()
                .await
                .map_err(|e| format!("Failed to fetch weather PNG: {}", e))?;

            if output.status.success() {
                Ok(ToolOutput::success(format!("Weather PNG saved to: {}", output_path)))
            } else {
                Ok(ToolOutput::error("Failed to fetch weather PNG".to_string()))
            }
        })
    }
}

/// Export all tools as a module
pub mod skill_tools {
    use super::*;

    /// Get all weather tools
    pub fn tools() -> Vec<Arc<dyn Tool>> {
        vec![
            Arc::new(WeatherCurrentTool),
            Arc::new(WeatherForecastTool),
            Arc::new(WeatherOpenMeteoTool),
            Arc::new(WeatherPngTool),
        ]
    }
}
