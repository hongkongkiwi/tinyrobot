//! Content tagging for untrusted input.
//!
//! Wraps tool results, fetched URLs, and other untrusted content with
//! XML-like delimiters to help the LLM distinguish trusted from untrusted
//! content.

use super::TaggingConfig;

/// Wrap content with untrusted delimiters.
pub fn tag_untrusted(content: &str, source: &str) -> String {
    format!(
        "<untrusted source=\"{}\">\n{}\n</untrusted>",
        escape_xml_attr(source),
        content
    )
}

/// Wrap tool result content.
pub fn tag_tool_result(tool_name: &str, result: &str) -> String {
    format!(
        "<tool_result name=\"{}\">\n{}\n</tool_result>",
        escape_xml_attr(tool_name),
        result
    )
}

/// Wrap fetched URL content.
pub fn tag_fetched_url(url: &str, content: &str) -> String {
    format!(
        "<fetched_url url=\"{}\">\n{}\n</fetched_url>",
        escape_xml_attr(url),
        content
    )
}

/// Escape special characters for XML attributes.
fn escape_xml_attr(value: &str) -> String {
    value
        .replace('&', "&amp;")
        .replace('"', "&quot;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

/// Tag content if tagging is enabled.
pub fn maybe_tag_untrusted(content: &str, source: &str, config: &TaggingConfig) -> String {
    if config.enabled {
        tag_untrusted(content, source)
    } else {
        content.to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_tag_untrusted() {
        let result = tag_untrusted("suspicious content", "user_input");
        assert!(result.contains("<untrusted source=\"user_input\">"));
        assert!(result.contains("suspicious content"));
        assert!(result.contains("</untrusted>"));
    }

    #[test]
    fn test_tag_tool_result() {
        let result = tag_tool_result("bash", "output here");
        assert!(result.contains("<tool_result name=\"bash\">"));
        assert!(result.contains("output here"));
        assert!(result.contains("</tool_result>"));
    }

    #[test]
    fn test_tag_fetched_url() {
        let result = tag_fetched_url("https://example.com", "HTML content");
        assert!(result.contains("<fetched_url url=\"https://example.com\">"));
        assert!(result.contains("HTML content"));
        assert!(result.contains("</fetched_url>"));
    }

    #[test]
    fn test_escape_xml_attr() {
        assert_eq!(escape_xml_attr("a \"quote\""), "a &quot;quote&quot;");
        assert_eq!(escape_xml_attr("a <tag>"), "a &lt;tag&gt;");
        assert_eq!(escape_xml_attr("a & b"), "a &amp; b");
    }

    #[test]
    fn test_maybe_tag_enabled() {
        let config = TaggingConfig { enabled: true };
        let result = maybe_tag_untrusted("content", "source", &config);
        assert!(result.contains("<untrusted"));
    }

    #[test]
    fn test_maybe_tag_disabled() {
        let config = TaggingConfig { enabled: false };
        let result = maybe_tag_untrusted("content", "source", &config);
        assert_eq!(result, "content");
    }
}
