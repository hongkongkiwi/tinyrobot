//! Weather channel plugin.
//!
//! Provides weather information and forecasts using OpenWeatherMap or similar APIs.
//! Can also send weather-based alerts to users.

use crate::plugins::{
    BindingError, ChannelCapabilities, ChannelInfo, ChannelPluginInstance, DeliveryResult,
    OutboundContext,
};

/// Weather channel configuration
#[derive(Debug, Clone)]
pub struct WeatherConfig {
    /// API key for weather service
    pub api_key: String,
    /// Default location (city name)
    pub default_location: String,
    /// Weather API base URL
    pub base_url: Option<String>,
    /// Temperature unit (celsius, fahrenheit)
    pub unit: WeatherUnit,
}

/// Temperature units
#[derive(Debug, Clone, Copy)]
pub enum WeatherUnit {
    Celsius,
    Fahrenheit,
}

impl Default for WeatherUnit {
    fn default() -> Self {
        Self::Celsius
    }
}

impl std::fmt::Display for WeatherUnit {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            WeatherUnit::Celsius => write!(f, "metric"),
            WeatherUnit::Fahrenheit => write!(f, "imperial"),
        }
    }
}

/// A channel plugin for weather information.
pub struct WeatherChannel {
    client: reqwest::blocking::Client,
    api_key: String,
    default_location: String,
    base_url: String,
    unit: WeatherUnit,
}

impl WeatherChannel {
    /// Create a new Weather channel.
    pub fn new(config: WeatherConfig) -> Self {
        let client = reqwest::blocking::Client::builder()
            .timeout(std::time::Duration::from_secs(10))
            .build()
            .unwrap();

        Self {
            client,
            api_key: config.api_key,
            default_location: config.default_location,
            base_url: config
                .base_url
                .unwrap_or_else(|| "https://api.openweathermap.org/data/2.5".to_string()),
            unit: config.unit,
        }
    }

    /// Fetch current weather.
    fn get_current_weather(
        &self,
        location: Option<&str>,
    ) -> Result<serde_json::Value, BindingError> {
        let loc = location.unwrap_or(&self.default_location);
        let encoded_loc = url::Url::parse(&format!("https://dummy.com?q={}", loc))
            .map(|u| u.query().unwrap_or("").trim_start_matches("q=").to_string())
            .unwrap_or_else(|_| loc.to_string());

        let url = format!(
            "{}/weather?q={}&units={}&appid={}",
            self.base_url, encoded_loc, self.unit, self.api_key
        );

        let response = self
            .client
            .get(&url)
            .send()
            .map_err(|e| BindingError::WasmtimeError(format!("HTTP error: {}", e)))?;

        if response.status() == 200 {
            response
                .json()
                .map_err(|e| BindingError::WasmtimeError(format!("JSON error: {}", e)))
        } else {
            Err(BindingError::WasmtimeError(format!(
                "Weather API error: {}",
                response.status()
            )))
        }
    }

    /// Fetch forecast.
    fn get_forecast(
        &self,
        location: Option<&str>,
        days: u8,
    ) -> Result<serde_json::Value, BindingError> {
        let loc = location.unwrap_or(&self.default_location);
        let encoded_loc = url::Url::parse(&format!("https://dummy.com?q={}", loc))
            .map(|u| u.query().unwrap_or("").trim_start_matches("q=").to_string())
            .unwrap_or_else(|_| loc.to_string());

        let url = format!(
            "{}/forecast?q={}&units={}&appid={}&cnt={}",
            self.base_url,
            encoded_loc,
            self.unit,
            self.api_key,
            days * 8
        );

        let response = self
            .client
            .get(&url)
            .send()
            .map_err(|e| BindingError::WasmtimeError(format!("HTTP error: {}", e)))?;

        if response.status() == 200 {
            response
                .json()
                .map_err(|e| BindingError::WasmtimeError(format!("JSON error: {}", e)))
        } else {
            Err(BindingError::WasmtimeError(format!(
                "Forecast API error: {}",
                response.status()
            )))
        }
    }

    /// Format weather data as readable text.
    fn format_current_weather(&self, data: &serde_json::Value) -> String {
        let temp = data["main"]["temp"].as_f64().unwrap_or(0.0);
        let feels_like = data["main"]["feels_like"].as_f64().unwrap_or(0.0);
        let humidity = data["main"]["humidity"].as_f64().unwrap_or(0.0);
        let description = data["weather"][0]["description"]
            .as_str()
            .unwrap_or("Unknown");
        let city = data["name"].as_str().unwrap_or("Unknown");

        let unit_char = if matches!(self.unit, WeatherUnit::Celsius) {
            'C'
        } else {
            'F'
        };

        format!(
            "Weather in {}:\n  Condition: {}\n  Temperature: {:.1} deg{}\n  Feels like: {:.1} deg{}\n  Humidity: {:.0}%",
            city, description, temp, unit_char, feels_like, unit_char, humidity
        )
    }

    /// Format forecast data as readable text.
    fn format_forecast(&self, data: &serde_json::Value) -> String {
        let city = data["city"]["name"].as_str().unwrap_or("Unknown");
        let mut result = format!("Forecast for {}:\n\n", city);

        let unit_char = if matches!(self.unit, WeatherUnit::Celsius) {
            'C'
        } else {
            'F'
        };

        if let Some(list) = data["list"].as_array() {
            let mut prev_date = "";
            for item in list {
                let dt_txt = item["dt_txt"].as_str().unwrap_or("");
                let date = &dt_txt[..10];

                if date != prev_date {
                    if !prev_date.is_empty() {
                        result += "\n";
                    }
                    prev_date = date;
                }

                let temp = item["main"]["temp"].as_f64().unwrap_or(0.0);
                let description = item["weather"][0]["description"]
                    .as_str()
                    .unwrap_or("Unknown");
                let time = &dt_txt[11..16];

                result += &format!(
                    "{} {}: {} {:.1} deg{}\n",
                    date, time, description, temp, unit_char
                );
            }
        }

        result
    }
}

impl ChannelPluginInstance for WeatherChannel {
    fn get_info(&self) -> Result<ChannelInfo, BindingError> {
        Ok(ChannelInfo {
            id: "weather".to_string(),
            label: "Weather".to_string(),
            selection_label: "Weather Information".to_string(),
            docs_path: "".to_string(),
            blurb: "Get weather updates and forecasts".to_string(),
            order: 80,
        })
    }

    fn get_capabilities(&self) -> Result<ChannelCapabilities, BindingError> {
        Ok(ChannelCapabilities {
            media: false,
            ..Default::default()
        })
    }

    fn send_text(&self, ctx: OutboundContext) -> Result<DeliveryResult, BindingError> {
        let text = ctx.text.trim();

        match text.to_lowercase().as_str() {
            cmd if cmd == "now" || cmd == "current" || cmd == "weather" => {
                let weather = self.get_current_weather(None)?;
                let formatted = self.format_current_weather(&weather);
                Ok(DeliveryResult {
                    ok: true,
                    message_id: Some(formatted),
                    error: None,
                    retryable: false,
                    conversation_id: None,
                    to_jid: None,
                    poll_id: None,
                })
            }
            cmd if cmd.starts_with("forecast") => {
                let days = cmd.trim_start_matches("forecast")
                    .trim_start_matches(' ')
                    .parse::<u8>()
                    .unwrap_or(1)
                    .min(5);

                let forecast = self.get_forecast(None, days)?;
                let formatted = self.format_forecast(&forecast);
                Ok(DeliveryResult {
                    ok: true,
                    message_id: Some(formatted),
                    error: None,
                    retryable: false,
                    conversation_id: None,
                    to_jid: None,
                    poll_id: None,
                })
            }
            cmd if cmd.starts_with("weather ") => {
                let location = cmd.trim_start_matches("weather ").trim();
                let weather = self.get_current_weather(Some(location));
                match weather {
                    Ok(data) => {
                        let formatted = self.format_current_weather(&data);
                        Ok(DeliveryResult {
                            ok: true,
                            message_id: Some(formatted),
                            error: None,
                            retryable: false,
                            conversation_id: None,
                            to_jid: None,
                            poll_id: None,
                        })
                    }
                    Err(e) => Ok(DeliveryResult {
                        ok: false,
                        message_id: None,
                        error: Some(e.to_string()),
                        retryable: true,
                        conversation_id: None,
                        to_jid: None,
                        poll_id: None,
                    }),
                }
            }
            cmd if cmd == "help" => Ok(DeliveryResult {
                ok: true,
                message_id: Some("Weather commands:\n  weather / now - Current weather\n  forecast [days] - Forecast (1-5 days)\n  weather <location> - Weather in a location".to_string()),
                error: None,
                retryable: false,
                conversation_id: None,
                to_jid: None,
                poll_id: None,
            }),
            _ => Ok(DeliveryResult {
                ok: false,
                message_id: None,
                error: Some("Unknown command. Try: weather, forecast <days>, weather <location>".to_string()),
                retryable: false,
                conversation_id: None,
                to_jid: None,
                poll_id: None,
            }),
        }
    }

    fn send_media(&self, _ctx: OutboundContext) -> Result<DeliveryResult, BindingError> {
        Ok(DeliveryResult {
            ok: false,
            message_id: None,
            error: Some("Media not supported for Weather channel".to_string()),
            retryable: false,
            conversation_id: None,
            to_jid: None,
            poll_id: None,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_channel_get_info() {
        let weather = WeatherChannel::new(WeatherConfig {
            api_key: "test_key".to_string(),
            default_location: "Tokyo".to_string(),
            base_url: None,
            unit: WeatherUnit::Celsius,
        });
        let info = weather.get_info().unwrap();
        assert_eq!(info.id, "weather");
        assert_eq!(info.label, "Weather");
    }
}
