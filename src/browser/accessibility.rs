//! Browser Accessibility Tree Module
//!
//! Provides accessibility tree extraction and querying capabilities using Chrome DevTools Protocol.
//! Supports full page snapshots, element-specific snapshots, and text-based element searches.
//!
//! Based on the OpenClaw implementation at:
//! - openclaw/src/browser/routes/agent.snapshot.ts
//! - openclaw/src/browser/pw-tools-core.snapshot.ts

use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::HashMap;

/// Accessibility role types
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AccessibilityRole {
    /// Generic container
    Generic,
    /// Document root
    Document,
    /// Section that forms a part of the page
    Region,
    /// Banner/contentinfo landmark
    Banner,
    /// Complementary landmark
    Complementary,
    /// Navigation landmark
    Navigation,
    /// Main content landmark
    Main,
    /// Search landmark
    Search,
    /// Form landmark
    Form,
    /// Interactive button
    Button,
    /// Clickable link
    Link,
    /// Text input field
    Textbox,
    /// Password input
    Password,
    /// Search input
    Searchbox,
    /// Checkbox input
    Checkbox,
    /// Radio button
    Radio,
    /// Dropdown/select
    Combobox,
    /// Listbox
    Listbox,
    /// Option in a listbox
    Option,
    /// Slider control
    Slider,
    /// Spinbutton/number input
    Spinbutton,
    /// Switch toggle
    Switch,
    /// Tab list container
    Tablist,
    /// Tab panel
    Tabpanel,
    /// Tab header
    Tab,
    /// Tree view
    Tree,
    /// Tree item
    Treeitem,
    /// Table structure
    Table,
    /// Table row
    Row,
    /// Table cell
    Cell,
    /// Table column/row header
    Columnheader,
    /// Table row header
    Rowheader,
    /// Static text
    StaticText,
    /// Bold text
    Bold,
    /// Italic text
    Italic,
    /// List container
    List,
    /// List item
    Listitem,
    /// Image/graphic
    Img,
    /// SVG graphic
    GraphicsDocument,
    /// Canvas element
    Canvas,
    /// Heading level 1
    HeadingLevel1,
    /// Heading level 2
    HeadingLevel2,
    /// Heading level 3
    HeadingLevel3,
    /// Heading level 4
    HeadingLevel4,
    /// Heading level 5
    HeadingLevel5,
    /// Heading level 6
    HeadingLevel6,
    /// Paragraph
    Paragraph,
    /// Block quote
    Blockquote,
    /// Code block
    Code,
    /// Preformatted text
    Pre,
    /// Emphasis
    Emphasis,
    /// Anchor element
    Anchor,
    /// Div element
    Div,
    /// Span element
    Span,
    /// Form label
    Label,
    /// Description list
    DescriptionList,
    /// Description term
    DescriptionTerm,
    /// Description details
    DescriptionDetails,
    /// Dialog/modal
    Dialog,
    /// Alert message
    Alert,
    /// Status message
    Status,
    /// Progress indicator
    Progressbar,
    /// Meter element
    Meter,
    /// Scrollbar
    Scrollbar,
    /// Application region
    Application,
    /// Unknown/unclassified
    Unknown,
}

impl Default for AccessibilityRole {
    fn default() -> Self {
        Self::Unknown
    }
}

impl AccessibilityRole {
    /// Try to infer role from ARIA role string
    pub fn from_aria_role(role: &str) -> Self {
        match role.to_lowercase().as_str() {
            "application" => Self::Application,
            "article" => Self::Region,
            "banner" => Self::Banner,
            "button" => Self::Button,
            "cell" => Self::Cell,
            "checkbox" => Self::Checkbox,
            "code" => Self::Code,
            "combobox" => Self::Combobox,
            "complementary" => Self::Complementary,
            "contentinfo" => Self::Banner,
            "dialog" => Self::Dialog,
            "document" => Self::Document,
            "emphasis" => Self::Emphasis,
            "form" => Self::Form,
            "grid" => Self::Table,
            "group" => Self::Generic,
            "heading" | "caption" => Self::StaticText,
            "img" | "image" => Self::Img,
            "input" => Self::Textbox,
            "label" => Self::Label,
            "link" => Self::Link,
            "list" => Self::List,
            "listbox" => Self::Listbox,
            "listitem" => Self::Listitem,
            "log" => Self::Status,
            "main" => Self::Main,
            "marquee" => Self::Status,
            "math" => Self::GraphicsDocument,
            "menu" => Self::List,
            "menubar" => Self::Tablist,
            "menuitem" => Self::Listitem,
            "menuitemcheckbox" => Self::Checkbox,
            "menuitemradio" => Self::Radio,
            "meter" => Self::Meter,
            "navigation" => Self::Navigation,
            "note" => Self::Region,
            "option" => Self::Option,
            "paragraph" => Self::Paragraph,
            "presentation" => Self::Generic,
            "progressbar" => Self::Progressbar,
            "radio" => Self::Radio,
            "radiogroup" => Self::Listbox,
            "region" => Self::Region,
            "row" => Self::Row,
            "rowgroup" => Self::Table,
            "rowheader" => Self::Rowheader,
            "scrollbar" => Self::Scrollbar,
            "search" => Self::Search,
            "searchbox" => Self::Searchbox,
            "slider" => Self::Slider,
            "spinbutton" => Self::Spinbutton,
            "status" => Self::Status,
            "strong" => Self::Bold,
            "structure" => Self::Generic,
            "switch" => Self::Switch,
            "tab" => Self::Tab,
            "table" => Self::Table,
            "tablist" => Self::Tablist,
            "tabpanel" => Self::Tabpanel,
            "term" => Self::DescriptionTerm,
            "textbox" => Self::Textbox,
            "timer" => Self::Status,
            "toolbar" => Self::Tablist,
            "tooltip" => Self::Dialog,
            "tree" => Self::Tree,
            "treegrid" => Self::Table,
            "treeitem" => Self::Treeitem,
            _ => Self::Unknown,
        }
    }

    /// Check if this role represents interactive content
    pub fn is_interactive(&self) -> bool {
        matches!(
            self,
            Self::Button
                | Self::Link
                | Self::Textbox
                | Self::Password
                | Self::Searchbox
                | Self::Checkbox
                | Self::Radio
                | Self::Combobox
                | Self::Listbox
                | Self::Option
                | Self::Slider
                | Self::Spinbutton
                | Self::Switch
                | Self::Tab
                | Self::Tablist
                | Self::Treeitem
                | Self::Listitem
        )
    }

    /// Get a human-readable name for the role
    pub fn display_name(&self) -> &'static str {
        match self {
            Self::Generic => "generic",
            Self::Document => "document",
            Self::Region => "region",
            Self::Banner => "banner",
            Self::Complementary => "complementary",
            Self::Navigation => "navigation",
            Self::Main => "main",
            Self::Search => "search",
            Self::Form => "form",
            Self::Button => "button",
            Self::Link => "link",
            Self::Textbox => "textbox",
            Self::Password => "password",
            Self::Searchbox => "searchbox",
            Self::Checkbox => "checkbox",
            Self::Radio => "radio",
            Self::Combobox => "combobox",
            Self::Listbox => "listbox",
            Self::Option => "option",
            Self::Slider => "slider",
            Self::Spinbutton => "spinbutton",
            Self::Switch => "switch",
            Self::Tablist => "tablist",
            Self::Tabpanel => "tabpanel",
            Self::Tab => "tab",
            Self::Tree => "tree",
            Self::Treeitem => "treeitem",
            Self::Table => "table",
            Self::Row => "row",
            Self::Cell => "cell",
            Self::Columnheader => "columnheader",
            Self::Rowheader => "rowheader",
            Self::StaticText => "text",
            Self::Bold => "bold",
            Self::Italic => "italic",
            Self::List => "list",
            Self::Listitem => "listitem",
            Self::Img => "image",
            Self::GraphicsDocument => "svg",
            Self::Canvas => "canvas",
            Self::HeadingLevel1 => "heading 1",
            Self::HeadingLevel2 => "heading 2",
            Self::HeadingLevel3 => "heading 3",
            Self::HeadingLevel4 => "heading 4",
            Self::HeadingLevel5 => "heading 5",
            Self::HeadingLevel6 => "heading 6",
            Self::Paragraph => "paragraph",
            Self::Blockquote => "blockquote",
            Self::Code => "code",
            Self::Pre => "preformatted",
            Self::Emphasis => "emphasis",
            Self::Anchor => "anchor",
            Self::Div => "div",
            Self::Span => "span",
            Self::Label => "label",
            Self::DescriptionList => "description list",
            Self::DescriptionTerm => "term",
            Self::DescriptionDetails => "details",
            Self::Dialog => "dialog",
            Self::Alert => "alert",
            Self::Status => "status",
            Self::Progressbar => "progress bar",
            Self::Meter => "meter",
            Self::Scrollbar => "scrollbar",
            Self::Application => "application",
            Self::Unknown => "unknown",
        }
    }
}

/// Element bounds (rectangle)
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ElementBounds {
    /// X coordinate
    pub x: f64,
    /// Y coordinate
    pub y: f64,
    /// Width
    pub width: f64,
    /// Height
    pub height: f64,
}

/// Accessibility node properties
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct AccessibilityNode {
    /// Unique node ID (from CDP)
    pub node_id: Option<String>,
    /// ARIA role
    pub role: AccessibilityRole,
    /// Computed accessible name
    pub name: Option<String>,
    /// Description/alternative text
    pub description: Option<String>,
    /// Value (for inputs)
    pub value: Option<String>,
    /// Element bounds
    pub bounds: Option<ElementBounds>,
    /// Whether element is focused
    pub focused: bool,
    /// Whether element is expanded (for details/summary)
    pub expanded: Option<bool>,
    /// Whether element is selected
    pub selected: Option<bool>,
    /// Whether element is checked (for checkboxes)
    pub checked: Option<bool>,
    /// Whether element is required
    pub required: Option<bool>,
    /// Whether element is read-only
    pub readonly: Option<bool>,
    /// Whether element is disabled
    pub disabled: Option<bool>,
    /// Whether element is invalid
    pub invalid: Option<bool>,
    /// Child node IDs
    pub child_ids: Vec<String>,
    /// DOM ID reference
    pub dom_id: Option<String>,
    /// Class names
    pub classes: Vec<String>,
    /// Tag name
    pub tag_name: Option<String>,
    /// Inner text content
    pub text_content: Option<String>,
    /// Level (for headings, lists)
    pub level: Option<u32>,
    /// Sort order
    pub sort_order: Option<String>,
    /// Autocomplete state
    pub autocomplete: Option<String>,
    /// Has popup state
    pub has_popup: Option<String>,
    /// Role description
    pub role_description: Option<String>,
    /// Live region behavior
    pub live: Option<String>,
    /// aria properties
    #[serde(flatten)]
    pub aria_props: HashMap<String, Value>,
}

impl AccessibilityNode {
    /// Check if this node represents interactive content
    pub fn is_interactive(&self) -> bool {
        self.role.is_interactive()
            || self.tag_name.as_ref().map(|t| {
                matches!(
                    t.to_lowercase().as_str(),
                    "button" | "a" | "input" | "select" | "textarea" | "details"
                )
            }) == Some(true)
    }

    /// Check if this is a focusable element
    pub fn is_focusable(&self) -> bool {
        self.focused
            || self.dom_id.is_some()
            || self.tag_name.as_ref().map(|t| {
                matches!(
                    t.to_lowercase().as_str(),
                    "a" | "button" | "input" | "select" | "textarea"
                )
            }) == Some(true)
    }

    /// Get a human-readable summary of the node
    pub fn summary(&self) -> String {
        let role_name = self.role.display_name();
        match &self.name {
            Some(name) if !name.is_empty() => format!("{}: {}", role_name, name),
            Some(_) => role_name.to_string(),
            None => role_name.to_string(),
        }
    }
}

/// Full accessibility tree
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct AccessibilityTree {
    /// Root node of the tree
    pub root: AccessibilityNode,
    /// All nodes indexed by ID
    pub nodes: HashMap<String, AccessibilityNode>,
    /// Document title
    pub title: Option<String>,
    /// Document URL
    pub url: Option<String>,
    /// Number of nodes in tree
    pub node_count: usize,
    /// Number of interactive elements
    pub interactive_count: usize,
}

/// Raw CDP accessibility node (from Accessibility.getFullAXTree)
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RawAccessibilityNode {
    /// Node ID
    #[serde(default)]
    pub node_id: String,
    /// Parent node ID
    #[serde(default)]
    pub parent_id: Option<String>,
    /// Whether node is atomic
    #[serde(default)]
    pub atomic: Option<bool>,
    /// Whether node is auto-complete
    #[serde(default)]
    pub autocomplete: Option<String>,
    /// Whether node is a dialog
    #[serde(default)]
    pub has_popup: Option<String>,
    /// Whether node is invalid
    #[serde(default)]
    pub invalid: Option<String>,
    /// Whether node is a live region
    #[serde(default)]
    pub live: Option<String>,
    /// Whether node is modal
    #[serde(default)]
    pub modal: Option<bool>,
    /// Whether node multiline
    #[serde(default)]
    pub multiline: Option<bool>,
    /// Whether node is multiselectable
    #[serde(default)]
    pub multiselectable: Option<bool>,
    /// Whether node is read-only
    #[serde(default)]
    pub readonly: Option<String>,
    /// Whether node is required
    #[serde(default)]
    pub required: Option<String>,
    /// Role
    #[serde(default)]
    pub role: Option<String>,
    /// Role description
    #[serde(default)]
    pub role_description: Option<String>,
    /// Checked state
    #[serde(default)]
    pub checked: Option<String>,
    /// Child IDs
    #[serde(default)]
    pub child_ids: Vec<String>,
    /// Colcount
    #[serde(default)]
    pub colcount: Option<i32>,
    /// Colindex
    #[serde(default)]
    pub colindex: Option<i32>,
    /// Colspan
    #[serde(default)]
    pub colspan: Option<i32>,
    /// Description
    #[serde(default)]
    pub description: Option<String>,
    /// Details
    #[serde(default)]
    pub details: Option<String>,
    /// Disabled state
    #[serde(default)]
    pub disabled: Option<bool>,
    /// Expanded state
    #[serde(default)]
    pub expanded: Option<String>,
    /// Focused state
    #[serde(default)]
    pub focused: Option<bool>,
    /// Keyshortcuts
    #[serde(default)]
    pub keyshortcuts: Option<String>,
    /// Name
    #[serde(default)]
    pub name: Option<String>,
    /// Orientation
    #[serde(default)]
    pub orientation: Option<String>,
    /// Placeholder
    #[serde(default)]
    pub placeholder: Option<String>,
    /// Role
    #[serde(default)]
    pub roledescription: Option<String>,
    /// Rowcount
    #[serde(default)]
    pub rowcount: Option<i32>,
    /// Rowindex
    #[serde(default)]
    pub rowindex: Option<i32>,
    /// Rowspan
    #[serde(default)]
    pub rowspan: Option<i32>,
    /// Selected state
    #[serde(default)]
    pub selected: Option<String>,
    /// Sort direction
    #[serde(default)]
    pub sort: Option<String>,
    /// Value
    #[serde(default)]
    pub value: Option<String>,
    /// Value max
    #[serde(default)]
    pub value_max: Option<f64>,
    /// Value min
    #[serde(default)]
    pub value_min: Option<f64>,
    /// Value text
    #[serde(default)]
    pub value_text: Option<String>,
    /// Properties
    #[serde(default)]
    pub properties: Vec<RawAXProperty>,
}

/// Raw accessibility property
#[derive(Debug, Clone, Deserialize)]
#[serde(tag = "name", rename_all = "camelCase")]
pub enum RawAXProperty {
    /// Name from property
    #[serde(rename = "name")]
    Name { value: String },
    /// Value from property
    #[serde(rename = "value")]
    Value { value: String },
    /// Description from property
    #[serde(rename = "description")]
    Description { value: String },
    /// Node ID from property
    #[serde(rename = "nodeId")]
    NodeId { value: String },
    /// DOM ID from property
    #[serde(rename = "DOMId")]
    DomId { value: String },
}

/// Accessibility tree extraction options
#[derive(Debug, Clone, Default)]
pub struct AccessibilityOptions {
    /// Include text content in nodes
    pub include_text: bool,
    /// Include DOM IDs
    pub include_dom_ids: bool,
    /// Include class names
    pub include_classes: bool,
    /// Include bounds information
    pub include_bounds: bool,
    /// Maximum depth to traverse (None = unlimited)
    pub max_depth: Option<usize>,
    /// Only include interactive elements
    pub interactive_only: bool,
    /// Limit number of nodes
    pub node_limit: Option<usize>,
}

/// ARIA snapshot format options
#[derive(Debug, Clone)]
pub struct AriaSnapshotOptions {
    /// Include root element
    pub include_root: bool,
    /// Maximum depth
    pub max_depth: Option<usize>,
    /// Include interactive elements only
    pub interactive_only: bool,
    /// Include element names
    pub include_names: bool,
    /// Include refs
    pub include_refs: bool,
}

impl Default for AriaSnapshotOptions {
    fn default() -> Self {
        Self {
            include_root: true,
            max_depth: None,
            interactive_only: false,
            include_names: true,
            include_refs: false,
        }
    }
}

/// Helper functions for accessibility tree operations
pub mod helpers {
    use super::*;

    /// Build a tree from raw CDP nodes
    pub fn build_tree_from_raw(
        raw_nodes: &[RawAccessibilityNode],
        options: &AccessibilityOptions,
    ) -> AccessibilityTree {
        let mut nodes: HashMap<String, AccessibilityNode> = HashMap::new();
        let mut root_id: Option<String> = None;

        // First pass: convert all nodes
        for raw in raw_nodes {
            let node = convert_raw_node(raw, options);
            nodes.insert(raw.node_id.clone(), node);

            if raw.parent_id.is_none() {
                root_id = Some(raw.node_id.clone());
            }
        }

        // Second pass: populate child relationships
        for raw in raw_nodes {
            if let Some(parent) = nodes.get_mut(&raw.node_id) {
                parent.child_ids = raw.child_ids.clone();
            }
        }

        let root = root_id.and_then(|id| nodes.get(&id)).cloned().unwrap_or_default();

        let interactive_count = nodes.values().filter(|n| n.is_interactive()).count();

        AccessibilityTree {
            root,
            nodes: nodes.clone(),
            title: None,
            url: None,
            node_count: nodes.len(),
            interactive_count,
        }
    }

    /// Convert raw CDP node to accessibility node
    fn convert_raw_node(raw: &RawAccessibilityNode, _options: &AccessibilityOptions) -> AccessibilityNode {
        let role = raw
            .role
            .as_ref()
            .map(|r| AccessibilityRole::from_aria_role(r))
            .unwrap_or_default();

        // Parse checked state
        let checked = raw.checked.as_ref().and_then(|c| match c.as_str() {
            "true" | "checked" => Some(true),
            "false" | "unchecked" => Some(false),
            "mixed" => Some(false),
            _ => None,
        });

        // Parse expanded state
        let expanded = raw.expanded.as_ref().and_then(|e| match e.as_str() {
            "true" => Some(true),
            "false" => Some(false),
            _ => None,
        });

        // Parse selected state
        let selected = raw.selected.as_ref().and_then(|s| match s.as_str() {
            "true" => Some(true),
            "false" => Some(false),
            _ => None,
        });

        // Parse disabled state
        let disabled = raw.disabled.map(|d: bool| d);

        // Parse readonly state
        let readonly = raw.readonly.as_ref().and_then(|r| match r.as_str() {
            "true" => Some(true),
            "false" => Some(false),
            _ => None,
        });

        // Parse invalid state
        let invalid = raw.invalid.as_ref().and_then(|i| match i.as_str() {
            "true" => Some(true),
            "false" => Some(false),
            _ => None,
        });

        // Parse required state
        let required = raw.required.as_ref().and_then(|r| match r.as_str() {
            "true" => Some(true),
            "false" => Some(false),
            _ => None,
        });

        AccessibilityNode {
            node_id: Some(raw.node_id.clone()),
            role,
            name: raw.name.clone(),
            description: raw.description.clone(),
            value: raw.value.clone().or(raw.value_text.clone()),
            bounds: None, // Populated separately if needed
            focused: raw.focused.unwrap_or(false),
            expanded,
            selected,
            checked,
            required,
            readonly,
            disabled,
            invalid,
            child_ids: raw.child_ids.clone(),
            dom_id: None, // Would need additional CDP calls to resolve
            classes: Vec::new(), // Would need additional CDP calls to resolve
            tag_name: None, // Would need additional CDP calls to resolve
            text_content: None, // Would need additional CDP calls to resolve
            level: None, // Would need additional processing
            sort_order: raw.sort.clone(),
            autocomplete: raw.autocomplete.clone(),
            has_popup: raw.has_popup.clone(),
            role_description: raw.roledescription.clone().or(raw.role_description.clone()),
            live: raw.live.clone(),
            aria_props: HashMap::new(),
        }
    }

    /// Format accessibility tree as ARIA snapshot string
    pub fn format_aria_snapshot(tree: &AccessibilityTree, options: &AriaSnapshotOptions) -> String {
        let mut lines = Vec::new();

        if options.include_root {
            format_node(&tree.root, 0, options, &mut lines);
        }

        lines.join("\n")
    }

    /// Format a single node and its children
    fn format_node(node: &AccessibilityNode, depth: usize, options: &AriaSnapshotOptions, lines: &mut Vec<String>) {
        if let Some(max_depth) = options.max_depth {
            if depth > max_depth {
                return;
            }
        }

        if options.interactive_only && !node.is_interactive() {
            return;
        }

        let indent = "  ".repeat(depth);
        let role_str = node.role.display_name();

        let line = if let Some(name) = &node.name {
            if name.is_empty() {
                format!("{}[{}]", indent, role_str)
            } else {
                format!("{}[{} \"{}\"]", indent, role_str, escape_aria_text(name))
            }
        } else {
            format!("{}[{}]", indent, role_str)
        };

        lines.push(line);

        for child_id in &node.child_ids {
            if let Some(_child) = lines.iter().find(|n| n.contains(child_id)) {
                // This is a simplified version; actual implementation would need proper tree traversal
            }
        }
    }

    /// Escape special characters in ARIA text
    fn escape_aria_text(text: &str) -> String {
        text.replace('"', "\\\"")
            .replace('\\', "\\\\")
            .replace('\n', "\\n")
            .replace('\r', "\\r")
            .replace('\t', "\\t")
    }

    /// Find nodes by text content (case-insensitive)
    pub fn find_by_text<'a>(tree: &'a AccessibilityTree, search_text: &'a str) -> Vec<&'a AccessibilityNode> {
        let search_lower = search_text.to_lowercase();
        tree.nodes
            .values()
            .filter(|node| {
                node.name.as_ref()
                    .map(|n| n.to_lowercase().contains(&search_lower))
                    .unwrap_or(false)
                    || node
                        .text_content
                        .as_ref()
                        .map(|t| t.to_lowercase().contains(&search_lower))
                        .unwrap_or(false)
            })
            .collect()
    }

    /// Find nodes by role
    pub fn find_by_role<'a>(tree: &'a AccessibilityTree, role: AccessibilityRole) -> Vec<&'a AccessibilityNode> {
        tree.nodes.values().filter(|n| n.role == role).collect()
    }

    /// Find interactive nodes
    pub fn find_interactive<'a>(tree: &'a AccessibilityTree) -> Vec<&'a AccessibilityNode> {
        tree.nodes.values().filter(|n| n.is_interactive()).collect()
    }

    /// Find nodes by tag name (DOM)
    pub fn find_by_tag<'a>(tree: &'a AccessibilityTree, tag_name: &'a str) -> Vec<&'a AccessibilityNode> {
        let tag_lower = tag_name.to_lowercase();
        tree.nodes
            .values()
            .filter(|n| n.tag_name.as_ref().map(|t| t.to_lowercase() == tag_lower).unwrap_or(false))
            .collect()
    }

    /// Get all buttons
    pub fn get_buttons<'a>(tree: &'a AccessibilityTree) -> Vec<&'a AccessibilityNode> {
        find_by_role(tree, AccessibilityRole::Button)
    }

    /// Get all links
    pub fn get_links<'a>(tree: &'a AccessibilityTree) -> Vec<&'a AccessibilityNode> {
        find_by_role(tree, AccessibilityRole::Link)
    }

    /// Get all text inputs
    pub fn get_text_inputs<'a>(tree: &'a AccessibilityTree) -> Vec<&'a AccessibilityNode> {
        let mut inputs: Vec<&'a AccessibilityNode> = find_by_role(tree, AccessibilityRole::Textbox);
        inputs.extend(find_by_role(tree, AccessibilityRole::Password));
        inputs.extend(find_by_role(tree, AccessibilityRole::Searchbox));
        inputs
    }

    /// Get all form controls
    pub fn get_form_controls<'a>(tree: &'a AccessibilityTree) -> Vec<&'a AccessibilityNode> {
        let mut controls: Vec<&'a AccessibilityNode> = find_by_role(tree, AccessibilityRole::Button);
        controls.extend(find_by_role(tree, AccessibilityRole::Checkbox));
        controls.extend(find_by_role(tree, AccessibilityRole::Radio));
        controls.extend(find_by_role(tree, AccessibilityRole::Combobox));
        controls.extend(find_by_role(tree, AccessibilityRole::Textbox));
        controls.extend(find_by_role(tree, AccessibilityRole::Password));
        controls.extend(find_by_role(tree, AccessibilityRole::Searchbox));
        controls.extend(find_by_role(tree, AccessibilityRole::Listbox));
        controls.extend(find_by_role(tree, AccessibilityRole::Option));
        controls.extend(find_by_role(tree, AccessibilityRole::Slider));
        controls.extend(find_by_role(tree, AccessibilityRole::Switch));
        controls
    }

    /// Get headings
    pub fn get_headings<'a>(tree: &'a AccessibilityTree) -> Vec<&'a AccessibilityNode> {
        let mut headings: Vec<&'a AccessibilityNode> = find_by_role(tree, AccessibilityRole::HeadingLevel1);
        headings.extend(find_by_role(tree, AccessibilityRole::HeadingLevel2));
        headings.extend(find_by_role(tree, AccessibilityRole::HeadingLevel3));
        headings.extend(find_by_role(tree, AccessibilityRole::HeadingLevel4));
        headings.extend(find_by_role(tree, AccessibilityRole::HeadingLevel5));
        headings.extend(find_by_role(tree, AccessibilityRole::HeadingLevel6));
        headings
    }

    /// Get statistics about the tree
    pub fn get_tree_stats(tree: &AccessibilityTree) -> AccessibilityTreeStats {
        let buttons = get_buttons(tree);
        let links = get_links(tree);
        let form_controls = get_form_controls(tree);
        let headings = get_headings(tree);
        let images = find_by_role(tree, AccessibilityRole::Img);

        AccessibilityTreeStats {
            total_nodes: tree.node_count,
            interactive_nodes: tree.interactive_count,
            buttons: buttons.len(),
            links: links.len(),
            form_controls: form_controls.len(),
            headings: headings.len(),
            images: images.len(),
            text_inputs: get_text_inputs(tree).len(),
            dialogs: find_by_role(tree, AccessibilityRole::Dialog).len(),
            navigation: find_by_role(tree, AccessibilityRole::Navigation).len(),
            main_regions: find_by_role(tree, AccessibilityRole::Main).len(),
        }
    }
}

/// Statistics about an accessibility tree
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AccessibilityTreeStats {
    pub total_nodes: usize,
    pub interactive_nodes: usize,
    pub buttons: usize,
    pub links: usize,
    pub form_controls: usize,
    pub headings: usize,
    pub images: usize,
    pub text_inputs: usize,
    pub dialogs: usize,
    pub navigation: usize,
    pub main_regions: usize,
}

/// Element selector query
#[derive(Debug, Clone, Default)]
pub struct ElementQuery {
    /// Text content to match
    pub text: Option<String>,
    /// ARIA role to match
    pub role: Option<AccessibilityRole>,
    /// Tag name to match
    pub tag_name: Option<String>,
    /// DOM ID to match
    pub dom_id: Option<String>,
    /// CSS selector
    pub css_selector: Option<String>,
    /// XPath expression
    pub xpath: Option<String>,
    /// Include only interactive elements
    pub interactive_only: bool,
}

impl ElementQuery {
    /// Create a new empty query
    pub fn new() -> Self {
        Self::default()
    }

    /// Set text filter
    pub fn with_text(mut self, text: impl Into<String>) -> Self {
        self.text = Some(text.into());
        self
    }

    /// Set role filter
    pub fn with_role(mut self, role: AccessibilityRole) -> Self {
        self.role = Some(role);
        self
    }

    /// Set tag name filter
    pub fn with_tag(mut self, tag: impl Into<String>) -> Self {
        self.tag_name = Some(tag.into());
        self
    }

    /// Set DOM ID filter
    pub fn with_id(mut self, id: impl Into<String>) -> Self {
        self.dom_id = Some(id.into());
        self
    }

    /// Set CSS selector
    pub fn with_selector(mut self, selector: impl Into<String>) -> Self {
        self.css_selector = Some(selector.into());
        self
    }

    /// Filter to interactive only
    pub fn interactive_only(mut self) -> Self {
        self.interactive_only = true;
        self
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_accessibility_role_from_aria() {
        assert_eq!(AccessibilityRole::from_aria_role("button"), AccessibilityRole::Button);
        assert_eq!(AccessibilityRole::from_aria_role("link"), AccessibilityRole::Link);
        assert_eq!(AccessibilityRole::from_aria_role("textbox"), AccessibilityRole::Textbox);
        assert_eq!(AccessibilityRole::from_aria_role("checkbox"), AccessibilityRole::Checkbox);
        assert_eq!(AccessibilityRole::from_aria_role("navigation"), AccessibilityRole::Navigation);
        assert_eq!(AccessibilityRole::from_aria_role("main"), AccessibilityRole::Main);
        assert_eq!(AccessibilityRole::from_aria_role("unknown"), AccessibilityRole::Unknown);
    }

    #[test]
    fn test_accessibility_role_is_interactive() {
        assert!(AccessibilityRole::Button.is_interactive());
        assert!(AccessibilityRole::Link.is_interactive());
        assert!(AccessibilityRole::Textbox.is_interactive());
        assert!(AccessibilityRole::Checkbox.is_interactive());
        assert!(!AccessibilityRole::Paragraph.is_interactive());
        assert!(!AccessibilityRole::HeadingLevel1.is_interactive());
        assert!(!AccessibilityRole::Generic.is_interactive());
    }

    #[test]
    fn test_accessibility_role_display_name() {
        assert_eq!(AccessibilityRole::Button.display_name(), "button");
        assert_eq!(AccessibilityRole::Link.display_name(), "link");
        assert_eq!(AccessibilityRole::HeadingLevel1.display_name(), "heading 1");
        assert_eq!(AccessibilityRole::Combobox.display_name(), "combobox");
    }

    #[test]
    fn test_accessibility_node_is_interactive() {
        let node = AccessibilityNode {
            role: AccessibilityRole::Button,
            name: Some("Submit".to_string()),
            ..Default::default()
        };
        assert!(node.is_interactive());

        let node = AccessibilityNode {
            role: AccessibilityRole::Paragraph,
            tag_name: Some("p".to_string()),
            ..Default::default()
        };
        assert!(!node.is_interactive());
    }

    #[test]
    fn test_accessibility_node_summary() {
        let node = AccessibilityNode {
            role: AccessibilityRole::Button,
            name: Some("Submit".to_string()),
            ..Default::default()
        };
        assert_eq!(node.summary(), "button: Submit");

        let node = AccessibilityNode {
            role: AccessibilityRole::Generic,
            ..Default::default()
        };
        assert_eq!(node.summary(), "generic");
    }

    #[test]
    fn test_element_query() {
        let query = ElementQuery::new()
            .with_text("Search")
            .with_role(AccessibilityRole::Button)
            .interactive_only();

        assert_eq!(query.text, Some("Search".to_string()));
        assert_eq!(query.role, Some(AccessibilityRole::Button));
        assert!(query.interactive_only);
    }

    #[test]
    fn test_element_bounds_default() {
        let bounds = ElementBounds::default();
        assert_eq!(bounds.x, 0.0);
        assert_eq!(bounds.y, 0.0);
        assert_eq!(bounds.width, 0.0);
        assert_eq!(bounds.height, 0.0);
    }
}
