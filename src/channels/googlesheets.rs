//! Google Sheets channel plugin.
//!
//! Provides integration with Google Sheets for spreadsheet operations.

use crate::plugins::{
    BindingError, ChannelCapabilities, ChannelInfo, ChannelPluginInstance, DeliveryResult,
    OutboundContext,
};

/// Google Sheets channel configuration
#[derive(Debug, Clone)]
pub struct GoogleSheetsConfig {
    /// OAuth2 access token
    pub access_token: String,
    /// Default spreadsheet ID
    pub default_sheet_id: Option<String>,
    /// Google API base URL
    pub api_url: Option<String>,
}

/// A channel plugin for Google Sheets operations.
pub struct GoogleSheetsChannel {
    client: reqwest::blocking::Client,
    access_token: String,
    default_sheet_id: String,
    api_url: String,
}

impl GoogleSheetsChannel {
    /// Create a new Google Sheets channel.
    pub fn new(config: GoogleSheetsConfig) -> Self {
        let client = reqwest::blocking::Client::builder()
            .timeout(std::time::Duration::from_secs(30))
            .build()
            .unwrap();

        Self {
            client,
            access_token: config.access_token,
            default_sheet_id: config.default_sheet_id.unwrap_or_default(),
            api_url: config
                .api_url
                .unwrap_or_else(|| "https://sheets.googleapis.com/v4".to_string()),
        }
    }

    /// Make authenticated API request.
    fn api_request(
        &self,
        method: reqwest::Method,
        path: &str,
        body: Option<serde_json::Value>,
    ) -> Result<serde_json::Value, BindingError> {
        let url = format!("{}/{}", self.api_url.trim_end_matches('/'), path);

        let mut req = self
            .client
            .request(method, &url)
            .header("Authorization", format!("Bearer {}", self.access_token));

        if let Some(b) = body {
            req = req.json(&b);
        }

        let response = req
            .send()
            .map_err(|e| BindingError::WasmtimeError(format!("HTTP error: {}", e)))?;

        if response.status() == 200 || response.status() == 201 {
            response
                .json()
                .map_err(|e| BindingError::WasmtimeError(format!("JSON error: {}", e)))
        } else {
            let err = response
                .text()
                .unwrap_or_else(|_| "Unknown error".to_string());
            Err(BindingError::WasmtimeError(format!(
                "Google Sheets API error: {}",
                err
            )))
        }
    }

    /// Get spreadsheet info.
    fn get_spreadsheet(&self, sheet_id: &str) -> Result<DeliveryResult, BindingError> {
        let spreadsheet = self.api_request(
            reqwest::Method::GET,
            &format!("spreadsheets/{}", sheet_id),
            None,
        )?;

        let title = spreadsheet["properties"]["title"]
            .as_str()
            .unwrap_or("Untitled");
        let sheets = spreadsheet["sheets"]
            .as_array()
            .map(|arr| {
                arr.iter()
                    .filter_map(|s| s["properties"]["title"].as_str())
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default();

        let result = format!("Spreadsheet: {}\nSheets: {}", title, sheets.join(", "));
        Ok(DeliveryResult {
            ok: true,
            message_id: Some(result),
            error: None,
            retryable: false,
            conversation_id: None,
            to_jid: Some(sheet_id.to_string()),
            poll_id: None,
        })
    }

    /// Read values from a range.
    fn read_values(&self, sheet_id: &str, range: &str) -> Result<DeliveryResult, BindingError> {
        let values: serde_json::Value = self.api_request(
            reqwest::Method::GET,
            &format!("spreadsheets/{}/values/{}", sheet_id, range),
            None,
        )?;

        let rows = values["values"]
            .as_array()
            .map(|arr| {
                arr.iter()
                    .map(|row| {
                        row.as_array()
                            .map(|cells| {
                                cells
                                    .iter()
                                    .filter_map(|c| c.as_str())
                                    .collect::<Vec<_>>()
                                    .join(" | ")
                            })
                            .unwrap_or_else(|| "".to_string())
                    })
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default();

        Ok(DeliveryResult {
            ok: true,
            message_id: Some(rows.join("\n")),
            error: None,
            retryable: false,
            conversation_id: None,
            to_jid: Some(format!("{}:{}", sheet_id, range)),
            poll_id: None,
        })
    }

    /// Write values to a range.
    fn write_values(
        &self,
        sheet_id: &str,
        range: &str,
        values: &[&str],
    ) -> Result<DeliveryResult, BindingError> {
        let body = serde_json::json!({
            "values": [values]
        });

        self.api_request(
            reqwest::Method::PUT,
            &format!(
                "spreadsheets/{}/values/{}?valueInputOption=RAW",
                sheet_id, range
            ),
            Some(body),
        )?;

        Ok(DeliveryResult {
            ok: true,
            message_id: Some("Values written successfully".to_string()),
            error: None,
            retryable: false,
            conversation_id: None,
            to_jid: Some(format!("{}:{}", sheet_id, range)),
            poll_id: None,
        })
    }
}

impl ChannelPluginInstance for GoogleSheetsChannel {
    fn get_info(&self) -> Result<ChannelInfo, BindingError> {
        Ok(ChannelInfo {
            id: "googlesheets".to_string(),
            label: "Google Sheets".to_string(),
            selection_label: "Google Sheets Integration".to_string(),
            docs_path: "".to_string(),
            blurb: "Read and write Google Sheets data".to_string(),
            order: 26,
        })
    }

    fn get_capabilities(&self) -> Result<ChannelCapabilities, BindingError> {
        Ok(ChannelCapabilities {
            media: true,
            ..Default::default()
        })
    }

    fn send_text(&self, ctx: OutboundContext) -> Result<DeliveryResult, BindingError> {
        let text = ctx.text.trim();
        let sheet_id = if !ctx.to.is_empty() {
            &ctx.to
        } else {
            &self.default_sheet_id
        };

        if sheet_id.is_empty() {
            return Ok(DeliveryResult {
                ok: false,
                message_id: None,
                error: Some("No spreadsheet ID specified".to_string()),
                retryable: false,
                conversation_id: None,
                to_jid: None,
                poll_id: None,
            });
        }

        let parts: Vec<&str> = text.splitn(3, ' ').collect();
        match parts[0] {
            "info" | "sheet" => self.get_spreadsheet(sheet_id),
            "read" | "get" => {
                let range = parts.get(1).map(|s| *s).unwrap_or("Sheet1!A1:Z100");
                self.read_values(sheet_id, range)
            }
            "write" | "set" if parts.len() >= 3 => {
                let range = parts[1];
                let values = parts[2].split(',').map(|s| s.trim()).collect::<Vec<_>>();
                self.write_values(sheet_id, range, &values)
            }
            "help" | _ => Ok(DeliveryResult {
                ok: true,
                message_id: Some("Commands:\n  info - Spreadsheet info\n  read [range] - Read values\n  write <range> <values> - Write values".to_string()),
                error: None,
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
            error: Some("Media not supported for Google Sheets".to_string()),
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
        let sheets = GoogleSheetsChannel::new(GoogleSheetsConfig {
            access_token: "test_token".to_string(),
            default_sheet_id: Some("sheet123".to_string()),
            api_url: None,
        });
        let info = sheets.get_info().unwrap();
        assert_eq!(info.id, "googlesheets");
        assert_eq!(info.label, "Google Sheets");
    }
}
