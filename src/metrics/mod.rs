//! Metrics collection and reporting
//!
//! Provides basic metrics for observability including request counts,
//! latency tracking, component health status, and Prometheus HTTP endpoint.

use axum::http::{header, StatusCode};
use axum::response::{IntoResponse, Response};
use parking_lot::RwLock;
use std::collections::HashMap;
use std::fmt::Write as FmtWrite;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};
use std::sync::OnceLock;

/// Counter metric type
#[derive(Debug, Default)]
pub struct Counter {
    value: AtomicU64,
}

impl Counter {
    /// Create a new counter
    pub fn new() -> Self {
        Self::default()
    }

    /// Increment the counter by 1
    pub fn inc(&self) {
        self.value.fetch_add(1, Ordering::Relaxed);
    }

    /// Increment the counter by a specific amount
    pub fn add(&self, amount: u64) {
        self.value.fetch_add(amount, Ordering::Relaxed);
    }

    /// Get the current value
    pub fn get(&self) -> u64 {
        self.value.load(Ordering::Relaxed)
    }

    /// Reset the counter to 0
    pub fn reset(&self) {
        self.value.store(0, Ordering::Relaxed);
    }
}

/// Gauge metric type (stores a single value)
#[derive(Debug, Default)]
pub struct Gauge {
    value: AtomicU64,
}

impl Gauge {
    /// Create a new gauge
    pub fn new() -> Self {
        Self::default()
    }

    /// Set the gauge value
    pub fn set(&self, value: u64) {
        self.value.store(value, Ordering::Relaxed);
    }

    /// Get the current value
    pub fn get(&self) -> u64 {
        self.value.load(Ordering::Relaxed)
    }
}

/// Histogram for tracking latency distributions
#[derive(Debug)]
pub struct Histogram {
    buckets: Vec<(u64, AtomicU64)>, // (upper_bound, count)
    sum: AtomicU64,
    count: AtomicU64,
}

impl Histogram {
    /// Create a new histogram with default buckets (in milliseconds)
    pub fn new() -> Self {
        let bucket_bounds = vec![5, 10, 25, 50, 100, 250, 500, 1000, 2500, 5000, 10000];
        Self::with_buckets(&bucket_bounds)
    }

    /// Create a histogram with custom bucket bounds (in milliseconds)
    pub fn with_buckets(bounds: &[u64]) -> Self {
        let buckets = bounds.iter().map(|&b| (b, AtomicU64::new(0))).collect();

        Self {
            buckets,
            sum: AtomicU64::new(0),
            count: AtomicU64::new(0),
        }
    }

    /// Record a value in the histogram (value in milliseconds)
    pub fn observe(&self, value: u64) {
        self.count.fetch_add(1, Ordering::Relaxed);
        self.sum.fetch_add(value, Ordering::Relaxed);

        for (bound, counter) in &self.buckets {
            if value <= *bound {
                counter.fetch_add(1, Ordering::Relaxed);
                break;
            }
        }
    }

    /// Record a duration
    pub fn observe_duration(&self, duration: Duration) {
        let millis = duration.as_millis() as u64;
        self.observe(millis);
    }

    /// Get the total count
    pub fn count(&self) -> u64 {
        self.count.load(Ordering::Relaxed)
    }

    /// Get the sum of all values
    pub fn sum(&self) -> u64 {
        self.sum.load(Ordering::Relaxed)
    }

    /// Calculate the average (mean)
    pub fn mean(&self) -> f64 {
        let count = self.count();
        if count == 0 {
            0.0
        } else {
            self.sum() as f64 / count as f64
        }
    }

    /// Get bucket counts
    pub fn buckets(&self) -> Vec<(u64, u64)> {
        self.buckets
            .iter()
            .map(|(bound, count)| (*bound, count.load(Ordering::Relaxed)))
            .collect()
    }
}

impl Default for Histogram {
    fn default() -> Self {
        Self::new()
    }
}

// ---------------------------------------------------------------------------
// Label-vector variants for Prometheus-style labeled metrics
// ---------------------------------------------------------------------------

/// Counter with labels for multi-dimensional metrics
#[derive(Debug, Clone)]
pub struct CounterVec {
    name: String,
    label_names: Vec<String>,
    entries: Arc<RwLock<HashMap<Vec<String>, Arc<Counter>>>>,
}

impl CounterVec {
    /// Create a new counter vector
    pub fn new(name: &str, label_names: &[&str]) -> Self {
        Self {
            name: name.to_string(),
            label_names: label_names.iter().map(|s| s.to_string()).collect(),
            entries: Arc::new(RwLock::new(HashMap::new())),
        }
    }

    /// Increment counter for the given label values
    pub fn inc(&self, label_values: &[&str]) {
        self.with_counter(label_values, |c| c.inc());
    }

    /// Add to counter for the given label values
    pub fn add(&self, label_values: &[&str], amount: u64) {
        self.with_counter(label_values, |c| c.add(amount));
    }

    fn with_counter<F>(&self, label_values: &[&str], f: F)
    where
        F: FnOnce(&Counter),
    {
        let key: Vec<String> = label_values.iter().map(|s| s.to_string()).collect();
        let mut map = self.entries.write();
        let counter = map.entry(key).or_insert_with(|| Arc::new(Counter::new()));
        f(counter);
    }

    /// Get all label values and their counts
    pub fn iter(&self) -> Vec<(Vec<String>, u64)> {
        let map = self.entries.read();
        let mut items: Vec<_> = map.iter().map(|(k, v)| (k.clone(), v.get())).collect();
        items.sort_by(|a, b| a.0.cmp(&b.0));
        items
    }
}

/// Gauge with labels for multi-dimensional metrics
#[derive(Debug, Clone)]
pub struct GaugeVec {
    name: String,
    label_names: Vec<String>,
    entries: Arc<RwLock<HashMap<Vec<String>, Arc<Gauge>>>>,
}

impl GaugeVec {
    /// Create a new gauge vector
    pub fn new(name: &str, label_names: &[&str]) -> Self {
        Self {
            name: name.to_string(),
            label_names: label_names.iter().map(|s| s.to_string()).collect(),
            entries: Arc::new(RwLock::new(HashMap::new())),
        }
    }

    /// Set gauge value for the given label values
    pub fn set(&self, label_values: &[&str], value: u64) {
        self.with_gauge(label_values, |g| g.set(value));
    }

    fn with_gauge<F>(&self, label_values: &[&str], f: F)
    where
        F: FnOnce(&Gauge),
    {
        let key: Vec<String> = label_values.iter().map(|s| s.to_string()).collect();
        let mut map = self.entries.write();
        let gauge = map.entry(key).or_insert_with(|| Arc::new(Gauge::new()));
        f(gauge);
    }

    /// Get all label values and their values
    pub fn iter(&self) -> Vec<(Vec<String>, u64)> {
        let map = self.entries.read();
        let mut items: Vec<_> = map.iter().map(|(k, v)| (k.clone(), v.get())).collect();
        items.sort_by(|a, b| a.0.cmp(&b.0));
        items
    }
}

/// Component health status
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HealthStatus {
    /// Component is healthy
    Healthy,
    /// Component is degraded but functioning
    Degraded,
    /// Component is unhealthy
    Unhealthy,
    /// Component status is unknown
    Unknown,
}

impl HealthStatus {
    /// Get the status as a string
    pub fn as_str(&self) -> &'static str {
        match self {
            HealthStatus::Healthy => "healthy",
            HealthStatus::Degraded => "degraded",
            HealthStatus::Unhealthy => "unhealthy",
            HealthStatus::Unknown => "unknown",
        }
    }
}

/// Health check information for a component
#[derive(Debug, Clone)]
pub struct ComponentHealth {
    pub name: String,
    pub status: HealthStatus,
    pub message: Option<String>,
    pub last_check: Instant,
}

/// Metrics registry for collecting application metrics
#[derive(Debug, Default)]
pub struct MetricsRegistry {
    counters: RwLock<HashMap<String, Arc<Counter>>>,
    gauges: RwLock<HashMap<String, Arc<Gauge>>>,
    histograms: RwLock<HashMap<String, Arc<Histogram>>>,
    component_health: RwLock<HashMap<String, ComponentHealth>>,
}

impl MetricsRegistry {
    /// Create a new metrics registry
    pub fn new() -> Self {
        Self::default()
    }

    /// Get or create a counter
    pub fn counter(&self, name: &str) -> Arc<Counter> {
        // Use parking_lot's better RwLock which is already imported
        let mut counters = self.counters.write();
        counters
            .entry(name.to_string())
            .or_insert_with(|| Arc::new(Counter::new()))
            .clone()
    }

    /// Get or create a gauge
    pub fn gauge(&self, name: &str) -> Arc<Gauge> {
        let mut gauges = self.gauges.write();
        gauges
            .entry(name.to_string())
            .or_insert_with(|| Arc::new(Gauge::new()))
            .clone()
    }

    /// Get or create a histogram
    pub fn histogram(&self, name: &str) -> Arc<Histogram> {
        let mut histograms = self.histograms.write();
        histograms
            .entry(name.to_string())
            .or_insert_with(|| Arc::new(Histogram::new()))
            .clone()
    }

    /// Update component health status
    pub fn set_component_health(&self, name: &str, status: HealthStatus, message: Option<String>) {
        let mut health = self.component_health.write();
        health.insert(
            name.to_string(),
            ComponentHealth {
                name: name.to_string(),
                status,
                message,
                last_check: Instant::now(),
            },
        );
    }

    /// Get all component health statuses
    pub fn component_health(&self) -> Vec<ComponentHealth> {
        let health = self.component_health.read();
        health.values().cloned().collect()
    }

    /// Get a specific component's health
    pub fn get_component_health(&self, name: &str) -> Option<ComponentHealth> {
        let health = self.component_health.read();
        health.get(name).cloned()
    }

    /// Get overall health status (worst of all components)
    pub fn overall_health(&self) -> HealthStatus {
        let health = self.component_health.read();
        if health.is_empty() {
            return HealthStatus::Unknown;
        }

        let mut overall = HealthStatus::Healthy;
        for component in health.values() {
            match component.status {
                HealthStatus::Unhealthy => return HealthStatus::Unhealthy,
                HealthStatus::Degraded => overall = HealthStatus::Degraded,
                _ => {}
            }
        }
        overall
    }

    /// Get a snapshot of all counter values
    pub fn counter_values(&self) -> HashMap<String, u64> {
        let counters = self.counters.read();
        counters
            .iter()
            .map(|(name, counter)| (name.clone(), counter.get()))
            .collect()
    }

    /// Get a snapshot of all gauge values
    pub fn gauge_values(&self) -> HashMap<String, u64> {
        let gauges = self.gauges.read();
        gauges
            .iter()
            .map(|(name, gauge)| (name.clone(), gauge.get()))
            .collect()
    }

    /// Get a snapshot of all histogram statistics
    pub fn histogram_stats(&self) -> HashMap<String, (u64, u64, f64)> {
        let histograms = self.histograms.read();
        histograms
            .iter()
            .map(|(name, hist)| (name.clone(), (hist.count(), hist.sum(), hist.mean())))
            .collect()
    }
}

/// Global metrics registry singleton
static GLOBAL_REGISTRY: OnceLock<Arc<MetricsRegistry>> = OnceLock::new();

/// Get the global metrics registry
pub fn global_registry() -> Arc<MetricsRegistry> {
    GLOBAL_REGISTRY
        .get_or_init(|| Arc::new(MetricsRegistry::new()))
        .clone()
}

/// Initialize the global registry (optional, called automatically)
pub fn init_global_registry() {
    let _ = global_registry();
}

/// Timer for measuring operation duration
pub struct Timer {
    start: Instant,
    histogram: Option<Arc<Histogram>>,
}

impl Timer {
    /// Start a new timer
    pub fn new() -> Self {
        Self {
            start: Instant::now(),
            histogram: None,
        }
    }

    /// Start a timer that will record to a histogram
    pub fn with_histogram(histogram: Arc<Histogram>) -> Self {
        Self {
            start: Instant::now(),
            histogram: Some(histogram),
        }
    }

    /// Stop the timer and return the elapsed duration
    pub fn stop(&self) -> Duration {
        let elapsed = self.start.elapsed();
        if let Some(ref histogram) = self.histogram {
            histogram.observe_duration(elapsed);
        }
        elapsed
    }

    /// Get elapsed time without stopping
    pub fn elapsed(&self) -> Duration {
        self.start.elapsed()
    }
}

impl Default for Timer {
    fn default() -> Self {
        Self::new()
    }
}

/// Prometheus metrics exposition
pub fn prometheus_exposition(registry: &MetricsRegistry) -> String {
    let mut output = String::new();

    // Uptime
    output.push_str("# HELP tinyrobot_uptime_seconds Seconds since tinyrobot started\n");
    output.push_str("# TYPE tinyrobot_uptime_seconds gauge\n");
    output.push_str("tinyrobot_uptime_seconds 0\n\n");

    // Counters
    let counters = registry.counters.read();
    for (name, counter) in counters.iter() {
        let metric_name = name.replace('_', "_");
        output.push_str(&format!("# HELP {} {}\n", metric_name, name));
        output.push_str(&format!("# TYPE {} counter\n", metric_name));
        output.push_str(&format!("{} {}\n\n", metric_name, counter.get()));
    }

    // Gauges
    let gauges = registry.gauges.read();
    for (name, gauge) in gauges.iter() {
        let metric_name = name.replace('_', "_");
        output.push_str(&format!("# HELP {} {}\n", metric_name, name));
        output.push_str(&format!("# TYPE {} gauge\n", metric_name));
        output.push_str(&format!("{} {}\n\n", metric_name, gauge.get()));
    }

    // Histograms
    let histograms = registry.histograms.read();
    for (name, hist) in histograms.iter() {
        let metric_name = name.replace('_', "_");
        output.push_str(&format!("# HELP {} Latency in milliseconds\n", metric_name));
        output.push_str(&format!("# TYPE {} histogram\n", metric_name));
        output.push_str(&format!("{}_sum {}\n", metric_name, hist.sum()));
        output.push_str(&format!("{}_count {}\n", metric_name, hist.count()));

        for (bound, count) in hist.buckets() {
            output.push_str(&format!(
                "{}_bucket{{le={}}} {}\n",
                metric_name, bound, count
            ));
        }
        output.push_str(&format!(
            "{}_bucket{{le=+Inf}} {}\n\n",
            metric_name,
            hist.count()
        ));
    }

    output
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_counter() {
        let counter = Counter::new();
        assert_eq!(counter.get(), 0);

        counter.inc();
        assert_eq!(counter.get(), 1);

        counter.add(5);
        assert_eq!(counter.get(), 6);

        counter.reset();
        assert_eq!(counter.get(), 0);
    }

    #[test]
    fn test_gauge() {
        let gauge = Gauge::new();
        assert_eq!(gauge.get(), 0);

        gauge.set(42);
        assert_eq!(gauge.get(), 42);

        gauge.set(100);
        assert_eq!(gauge.get(), 100);
    }

    #[test]
    fn test_histogram() {
        let hist = Histogram::new();

        hist.observe(10);
        hist.observe(20);
        hist.observe(30);

        assert_eq!(hist.count(), 3);
        assert_eq!(hist.sum(), 60);
        assert_eq!(hist.mean(), 20.0);

        let buckets = hist.buckets();
        assert!(!buckets.is_empty());
    }

    #[test]
    fn test_histogram_duration() {
        let hist = Histogram::new();

        hist.observe_duration(Duration::from_millis(50));
        hist.observe_duration(Duration::from_millis(100));

        assert_eq!(hist.count(), 2);
        assert_eq!(hist.sum(), 150);
    }

    #[test]
    fn test_health_status() {
        assert_eq!(HealthStatus::Healthy.as_str(), "healthy");
        assert_eq!(HealthStatus::Degraded.as_str(), "degraded");
        assert_eq!(HealthStatus::Unhealthy.as_str(), "unhealthy");
        assert_eq!(HealthStatus::Unknown.as_str(), "unknown");
    }

    #[test]
    fn test_metrics_registry() {
        let registry = MetricsRegistry::new();

        // Test counters
        let counter = registry.counter("requests");
        counter.inc();
        assert_eq!(counter.get(), 1);

        // Test gauges
        let gauge = registry.gauge("memory");
        gauge.set(1024);
        assert_eq!(gauge.get(), 1024);

        // Test histograms
        let histogram = registry.histogram("latency");
        histogram.observe(50);
        assert_eq!(histogram.count(), 1);

        // Test health
        registry.set_component_health("database", HealthStatus::Healthy, None);
        let health = registry.get_component_health("database");
        assert!(health.is_some());
        assert_eq!(health.unwrap().status, HealthStatus::Healthy);

        assert_eq!(registry.overall_health(), HealthStatus::Healthy);
    }

    #[test]
    fn test_overall_health_worst_case() {
        let registry = MetricsRegistry::new();

        registry.set_component_health("db", HealthStatus::Healthy, None);
        registry.set_component_health("cache", HealthStatus::Degraded, None);
        registry.set_component_health("queue", HealthStatus::Healthy, None);

        // Overall should be degraded (worst of healthy/degraded)
        assert_eq!(registry.overall_health(), HealthStatus::Degraded);
    }

    #[test]
    fn test_overall_health_unhealthy() {
        let registry = MetricsRegistry::new();

        registry.set_component_health("db", HealthStatus::Healthy, None);
        registry.set_component_health("cache", HealthStatus::Unhealthy, None);

        // Overall should be unhealthy (worst case)
        assert_eq!(registry.overall_health(), HealthStatus::Unhealthy);
    }

    #[test]
    fn test_timer() {
        let timer = Timer::new();
        std::thread::sleep(Duration::from_millis(10));
        let elapsed = timer.stop();
        assert!(elapsed >= Duration::from_millis(10));
    }

    #[test]
    fn test_timer_with_histogram() {
        let registry = MetricsRegistry::new();
        let hist = registry.histogram("test_latency");

        let timer = Timer::with_histogram(hist.clone());
        std::thread::sleep(Duration::from_millis(5));
        timer.stop();

        assert_eq!(hist.count(), 1);
        assert!(hist.sum() >= 5);
    }

    #[test]
    fn test_global_registry() {
        let registry1 = global_registry();
        let registry2 = global_registry();

        // Should be the same instance
        assert!(Arc::ptr_eq(&registry1, &registry2));
    }
}

// ---------------------------------------------------------------------------
// HTTP Handler for /metrics endpoint
// ---------------------------------------------------------------------------

/// Render a counter vector in Prometheus format
fn render_counter_vec(out: &mut String, name: &str, label_names: &[&str], entries: &[(Vec<String>, u64)]) {
    let _ = writeln!(out, "# HELP {} Total count\n# TYPE {} counter", name, name);
    for (labels, value) in entries {
        let label_str = format_labels(label_names, labels);
        let _ = writeln!(out, "{}{} {}", name, label_str, value);
    }
}

/// Render a gauge vector in Prometheus format
fn render_gauge_vec(out: &mut String, name: &str, label_names: &[&str], entries: &[(Vec<String>, u64)]) {
    let _ = writeln!(out, "# HELP {} Current value\n# TYPE {} gauge", name, name);
    for (labels, value) in entries {
        let label_str = format_labels(label_names, labels);
        let _ = writeln!(out, "{}{} {}", name, label_str, value);
    }
}

/// Format labels for Prometheus output
fn format_labels(names: &[&str], values: &[String]) -> String {
    let mut buf = String::from("{");
    for (i, (name, value)) in names.iter().zip(values.iter()).enumerate() {
        if i > 0 {
            buf.push(',');
        }
        let _ = write!(buf, "{}=\"{}\"", name, escape_label_value(value));
    }
    buf.push('}');
    buf
}

/// Escape special characters in label values
fn escape_label_value(s: &str) -> String {
    s.replace('\\', "\\\\")
        .replace('"', "\\\"")
        .replace('\n', "\\n")
}

/// Axum handler that returns all metrics in Prometheus text exposition format
pub async fn metrics_handler() -> impl IntoResponse {
    let body = prometheus_exposition_with_vecs();
    Response::builder()
        .status(StatusCode::OK)
        .header(header::CONTENT_TYPE, "text/plain; version=0.0.4; charset=utf-8")
        .body(body)
        .unwrap()
}

/// Render all metrics including label vectors in Prometheus format
fn prometheus_exposition_with_vecs() -> String {
    let mut output = String::new();

    // Uptime gauge
    output.push_str("# HELP carapace_uptime_seconds Seconds since carapace started\n");
    output.push_str("# TYPE carapace_uptime_seconds gauge\n");
    output.push_str("carapace_uptime_seconds 0\n\n");

    // Standard counter vectors
    render_counter_vec(
        &mut output,
        "carapace_http_requests_total",
        &["method", "path", "status"],
        &http_requests_counter().iter(),
    );
    render_counter_vec(
        &mut output,
        "carapace_ws_messages_total",
        &["method"],
        &ws_messages_counter().iter(),
    );
    render_counter_vec(
        &mut output,
        "carapace_agent_runs_total",
        &["provider", "model"],
        &agent_runs_counter().iter(),
    );
    render_counter_vec(
        &mut output,
        "carapace_rate_limit_hits_total",
        &["endpoint"],
        &rate_limit_hits_counter().iter(),
    );

    // Standard gauge vectors
    render_gauge_vec(
        &mut output,
        "carapace_ws_connections_active",
        &["channel"],
        &ws_connections_gauge().iter(),
    );
    render_gauge_vec(
        &mut output,
        "carapace_sessions_active",
        &["channel"],
        &sessions_gauge().iter(),
    );

    // Use global registry for basic metrics
    let registry = global_registry();

    // Counters
    let counters = registry.counters.read();
    for (name, counter) in counters.iter() {
        let _ = writeln!(output, "# HELP {} {}\n# TYPE {} counter", name, name, name);
        let _ = writeln!(output, "{} {}", name, counter.get());
    }

    // Gauges
    let gauges = registry.gauges.read();
    for (name, gauge) in gauges.iter() {
        let _ = writeln!(output, "# HELP {} {}\n# TYPE {} gauge", name, name, name);
        let _ = writeln!(output, "{} {}", name, gauge.get());
    }

    // Histograms
    let histograms = registry.histograms.read();
    for (name, hist) in histograms.iter() {
        let _ = writeln!(output, "# HELP {} Request latency in milliseconds\n# TYPE {} histogram", name, name);
        let _ = writeln!(output, "{}_sum {}", name, hist.sum());
        let _ = writeln!(output, "{}_count {}", name, hist.count());

        for (bound, count) in hist.buckets() {
            let _ = writeln!(output, "{}_bucket{{le={}}} {}", name, bound, count);
        }
        let _ = writeln!(output, "{}_bucket{{le=\"+Inf\"}} {}\n", name, hist.count());
    }

    output
}

// ---------------------------------------------------------------------------
// Standard metrics (convenience handles)
// ---------------------------------------------------------------------------

/// Global standard counter vectors (lazily initialized)
static STD_HTTP_REQUESTS: OnceLock<CounterVec> = OnceLock::new();
static STD_WS_MESSAGES: OnceLock<CounterVec> = OnceLock::new();
static STD_AGENT_RUNS: OnceLock<CounterVec> = OnceLock::new();
static STD_RATE_LIMIT_HITS: OnceLock<CounterVec> = OnceLock::new();

/// Global standard gauge vectors (lazily initialized)
static STD_WS_CONNECTIONS: OnceLock<GaugeVec> = OnceLock::new();
static STD_SESSIONS: OnceLock<GaugeVec> = OnceLock::new();

/// Get or create the HTTP requests counter
pub fn http_requests_counter() -> &'static CounterVec {
    STD_HTTP_REQUESTS.get_or_init(|| {
        CounterVec::new("carapace_http_requests_total", &["method", "path", "status"])
    })
}

/// Get or create the WebSocket messages counter
pub fn ws_messages_counter() -> &'static CounterVec {
    STD_WS_MESSAGES.get_or_init(|| CounterVec::new("carapace_ws_messages_total", &["method"]))
}

/// Get or create the agent runs counter
pub fn agent_runs_counter() -> &'static CounterVec {
    STD_AGENT_RUNS.get_or_init(|| CounterVec::new("carapace_agent_runs_total", &["provider", "model"]))
}

/// Get or create the rate limit hits counter
pub fn rate_limit_hits_counter() -> &'static CounterVec {
    STD_RATE_LIMIT_HITS.get_or_init(|| {
        CounterVec::new("carapace_rate_limit_hits_total", &["endpoint"])
    })
}

/// Get or create the WebSocket connections gauge
pub fn ws_connections_gauge() -> &'static GaugeVec {
    STD_WS_CONNECTIONS.get_or_init(|| {
        GaugeVec::new("carapace_ws_connections_active", &["channel"])
    })
}

/// Get or create the sessions gauge
pub fn sessions_gauge() -> &'static GaugeVec {
    STD_SESSIONS.get_or_init(|| GaugeVec::new("carapace_sessions_active", &["channel"]))
}
