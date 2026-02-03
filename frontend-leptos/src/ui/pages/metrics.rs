//! Metrics Dashboard - Prometheus metrics visualization
//!
//! Visualizes Prometheus metrics from the gateway:
//! - Request rate charts
//! - Latency histograms
//! - Error rates
//! - Resource usage over time

use leptos::prelude::*;
use wasm_bindgen_futures::spawn_local;
use crate::ui::api::ApiClient;

/// Time range options
#[derive(Clone, Copy, PartialEq)]
enum TimeRange {
    Hour,
    Day,
    Week,
    Month,
}

/// Metric data point
#[derive(Clone, Debug)]
struct MetricDataPoint {
    timestamp: i64,
    value: f64,
}

/// Metric series
#[derive(Clone, Debug)]
struct MetricSeries {
    name: String,
    data: Vec<MetricDataPoint>,
}

/// Main metrics dashboard component
#[component]
pub fn MetricsPage() -> impl IntoView {
    let (loading, set_loading) = create_signal(true);
    let (time_range, set_time_range) = create_signal(TimeRange::Day);
    let (request_rate, set_request_rate) = create_signal::<Vec<MetricSeries>>(Vec::new());
    let (latency_p50, set_latency_p50) = create_signal::<Vec<MetricDataPoint>>(Vec::new());
    let (latency_p95, set_latency_p95) = create_signal::<Vec<MetricDataPoint>>(Vec::new());
    let (error_rate, set_error_rate) = create_signal::<Vec<MetricDataPoint>>(Vec::new());
    let (cpu_usage, set_cpu_usage) = create_signal::<Vec<MetricDataPoint>>(Vec::new());
    let (memory_usage, set_memory_usage) = create_signal::<Vec<MetricDataPoint>>(Vec::new());
    let (active_sessions, set_active_sessions) = create_signal(0);
    let (total_requests, set_total_requests) = create_signal(0);
    let (avg_latency, set_avg_latency) = create_signal(0.0);
    let (error_count, set_error_count) = create_signal(0);

    // Fetch metrics on mount
    spawn_local(async move {
        set_loading.set(true);

        // Generate mock data for demonstration
        let now = chrono::Utc::now().timestamp_millis();

        // Request rate series
        let mut request_data = Vec::new();
        let mut current_rate = 50.0;
        for i in (0..24).rev() {
            let timestamp = now - (i * 3600 * 1000);
            current_rate += (rand::random::<f64>() - 0.5) * 20.0;
            current_rate = current_rate.max(10.0).min(100.0);
            request_data.push(MetricDataPoint {
                timestamp,
                value: current_rate,
            });
        }
        set_request_rate.set(vec![
            MetricSeries {
                name: "Requests/min".to_string(),
                data: request_data,
            }
        ]);

        // Latency data
        let mut p50_data = Vec::new();
        let mut p95_data = Vec::new();
        for i in (0..24).rev() {
            let timestamp = now - (i * 3600 * 1000);
            p50_data.push(MetricDataPoint {
                timestamp,
                value: 50.0 + rand::random::<f64>() * 30.0,
            });
            p95_data.push(MetricDataPoint {
                timestamp,
                value: 150.0 + rand::random::<f64>() * 100.0,
            });
        }
        set_latency_p50.set(p50_data);
        set_latency_p95.set(p95_data);

        // Error rate
        let mut error_data = Vec::new();
        for i in (0..24).rev() {
            let timestamp = now - (i * 3600 * 1000);
            error_data.push(MetricDataPoint {
                timestamp,
                value: rand::random::<f64>() * 5.0,
            });
        }
        set_error_rate.set(error_data);

        // CPU usage
        let mut cpu_data = Vec::new();
        for i in (0..60).rev() {
            let timestamp = now - (i * 60 * 1000);
            cpu_data.push(MetricDataPoint {
                timestamp,
                value: 20.0 + rand::random::<f64>() * 40.0,
            });
        }
        set_cpu_usage.set(cpu_data);

        // Memory usage
        let mut mem_data = Vec::new();
        for i in (0..60).rev() {
            let timestamp = now - (i * 60 * 1000);
            mem_data.push(MetricDataPoint {
                timestamp,
                value: 512.0 + rand::random::<f64>() * 256.0,
            });
        }
        set_memory_usage.set(mem_data);

        // Summary stats
        set_active_sessions.set(42);
        set_total_requests.set(15847);
        set_avg_latency.set(78.5);
        set_error_count.set(23);

        set_loading.set(false);
    });

    let loading_val = loading.get();
    let current_range = time_range.get();

    view! {
        <div class="metrics-page">
            <div class="page-header" style="display: flex; justify-content: space-between; align-items: center;">
                <div>
                    <h1>"Metrics"</h1>
                    <p>"Prometheus metrics visualization and monitoring"</p>
                </div>
                <div style="display: flex; gap: 0.75rem;">
                    <button class="btn btn-secondary" on:click=move |_| {
                        spawn_local(async move {
                            set_loading.set(true);
                            // Refresh metrics
                            tokio::time::sleep(std::time::Duration::from_secs(1)).await;
                            set_loading.set(false);
                        });
                    }>
                        "Refresh"
                    </button>
                    <button class="btn btn-primary" on:click=move |_| {
                        // Export metrics
                    }>
                        "Export"
                    </button>
                </div>
            </div>

            // Time range selector
            <div class="time-range-selector" style="margin-bottom: 1.5rem;">
                <button
                    class=move || format!("btn {}", if current_range == TimeRange::Hour { "btn-primary" } else { "btn-secondary" })
                    on:click=move |_| set_time_range.set(TimeRange::Hour)
                >
                    "1H"
                </button>
                <button
                    class=move || format!("btn {}", if current_range == TimeRange::Day { "btn-primary" } else { "btn-secondary" })
                    on:click=move |_| set_time_range.set(TimeRange::Day)
                >
                    "24H"
                </button>
                <button
                    class=move || format!("btn {}", if current_range == TimeRange::Week { "btn-primary" } else { "btn-secondary" })
                    on:click=move |_| set_time_range.set(TimeRange::Week)
                >
                    "7D"
                </button>
                <button
                    class=move || format!("btn {}", if current_range == TimeRange::Month { "btn-primary" } else { "btn-secondary" })
                    on:click=move |_| set_time_range.set(TimeRange::Month)
                >
                    "30D"
                </button>
            </div>

            // Summary stats
            <div class="stats-grid" style="margin-bottom: 1.5rem;">
                <div class="stat-card">
                    <div class="stat-icon blue">"📊"</div>
                    <h3>"Total Requests"</h3>
                    <div class="stat-value">{total_requests.get().to_string()}</div>
                    <div class="stat-change positive">"+12.5%"</div>
                </div>
                <div class="stat-card">
                    <div class="stat-icon green">"⚡"</div>
                    <h3>"Avg Latency"</h3>
                    <div class="stat-value">{format!("{:.1}ms", avg_latency.get())}</div>
                    <div class="stat-change negative">"-5.2%"</div>
                </div>
                <div class="stat-card">
                    <div class="stat-icon purple">"💬"</div>
                    <h3>"Active Sessions"</h3>
                    <div class="stat-value">{active_sessions.get().to_string()}</div>
                    <div class="stat-change positive">"+3"</div>
                </div>
                <div class="stat-card">
                    <div class="stat-icon red">"⚠️"</div>
                    <h3>"Errors"</h3>
                    <div class="stat-value">{error_count.get().to_string()}</div>
                    <div class="stat-change positive">"-8"</div>
                </div>
            </div>

            {if loading_val {
                view! {
                    <div class="loading">
                        <div class="spinner"></div>
                        <span style="margin-left: 1rem;">"Loading metrics..."</span>
                    </div>
                }.into_any()
            } else {
                view! {
                    // Request rate chart
                    <div class="card" style="margin-bottom: 1.5rem;">
                        <div class="card-header">
                            <h3>"Request Rate"</h3>
                            <span class="metric-unit">"requests/min"</span>
                        </div>
                        <div class="card-body">
                            <div class="chart-container">
                                <div class="chart-placeholder">
                                    <svg viewBox="0 0 800 200" style="width: 100%; height: 200px;">
                                        // Request rate line chart
                                        {request_rate.get().first().map(|series| {
                                            let max_val = series.data.iter().map(|p| p.value).fold(0.0, f64::max);
                                            let points: String = series.data.iter().enumerate().map(|(i, point)| {
                                                let x = (i as f64 / (series.data.len() - 1) as f64) * 800.0;
                                                let y = 180.0 - (point.value / max_val) * 160.0;
                                                format!("{},{} ", x, y)
                                            }).collect();
                                            view! {
                                                <polyline
                                                    fill="none"
                                                    stroke="#3b82f6"
                                                    stroke-width="2"
                                                    points={points}
                                                />
                                            }
                                        }).into_view()}
                                    </svg>
                                    <div class="chart-labels">
                                        <span>"00:00"</span>
                                        <span>"06:00"</span>
                                        <span>"12:00"</span>
                                        <span>"18:00"</span>
                                        <span>"24:00"</span>
                                    </div>
                                </div>
                            </div>
                        </div>
                    </div>

                    // Latency chart
                    <div class="card" style="margin-bottom: 1.5rem;">
                        <div class="card-header">
                            <h3>"Latency"</h3>
                            <span class="metric-unit">"milliseconds"</span>
                        </div>
                        <div class="card-body">
                            <div class="chart-container">
                                <div class="chart-placeholder dual-line">
                                    <svg viewBox="0 0 800 200" style="width: 100%; height: 200px;">
                                        // P50 latency
                                        {if !latency_p50.get().is_empty() {
                                            let max_val = latency_p95.get().iter().map(|p| p.value).fold(0.0, f64::max).max(300.0);
                                            let points: String = latency_p50.get().iter().enumerate().map(|(i, point)| {
                                                let x = (i as f64 / (latency_p50.get().len() - 1) as f64) * 800.0;
                                                let y = 180.0 - (point.value / max_val) * 160.0;
                                                format!("{},{} ", x, y)
                                            }).collect();
                                            view! {
                                                <polyline
                                                    fill="none"
                                                    stroke="#22c55e"
                                                    stroke-width="2"
                                                    points={points}
                                                />
                                            }
                                        }.into_view()}
                                        // P95 latency
                                        {if !latency_p95.get().is_empty() {
                                            let max_val = latency_p95.get().iter().map(|p| p.value).fold(0.0, f64::max).max(300.0);
                                            let points: String = latency_p95.get().iter().enumerate().map(|(i, point)| {
                                                let x = (i as f64 / (latency_p95.get().len() - 1) as f64) * 800.0;
                                                let y = 180.0 - (point.value / max_val) * 160.0;
                                                format!("{},{} ", x, y)
                                            }).collect();
                                            view! {
                                                <polyline
                                                    fill="none"
                                                    stroke="#f59e0b"
                                                    stroke-width="2"
                                                    points={points}
                                                />
                                            }
                                        }.into_view()}
                                    </svg>
                                    <div class="chart-legend">
                                        <span class="legend-item"><span class="legend-color" style="background: #22c55e;"></span>"P50"</span>
                                        <span class="legend-item"><span class="legend-color" style="background: #f59e0b;"></span>"P95"</span>
                                    </div>
                                </div>
                            </div>
                        </div>
                    </div>

                    // Error rate and resources row
                    <div class="grid-2" style="gap: 1.5rem;">
                        <div class="card">
                            <div class="card-header">
                                <h3>"Error Rate"</h3>
                                <span class="metric-unit">"%"</span>
                            </div>
                            <div class="card-body">
                                <div class="chart-container small">
                                    <div class="chart-placeholder">
                                        <svg viewBox="0 0 400 100" style="width: 100%; height: 100px;">
                                            {if !error_rate.get().is_empty() {
                                                let max_val = 10.0;
                                                let points: String = error_rate.get().iter().enumerate().map(|(i, point)| {
                                                    let x = (i as f64 / (error_rate.get().len() - 1) as f64) * 400.0;
                                                    let y = 90.0 - (point.value / max_val) * 80.0;
                                                    format!("{},{} ", x, y)
                                                }).collect();
                                                view! {
                                                    <polyline
                                                        fill="none"
                                                        stroke="#ef4444"
                                                        stroke-width="2"
                                                        points={points}
                                                    />
                                                }
                                            }.into_view()}
                                        </svg>
                                    </div>
                                </div>
                            </div>
                        </div>

                        <div class="card">
                            <div class="card-header">
                                <h3>"CPU Usage"</h3>
                                <span class="metric-unit">"%"</span>
                            </div>
                            <div class="card-body">
                                <div class="chart-container small">
                                    <div class="chart-placeholder">
                                        <svg viewBox="0 0 400 100" style="width: 100%; height: 100px;">
                                            {if !cpu_usage.get().is_empty() {
                                                let max_val = 100.0;
                                                let points: String = cpu_usage.get().iter().enumerate().map(|(i, point)| {
                                                    let x = (i as f64 / (cpu_usage.get().len() - 1) as f64) * 400.0;
                                                    let y = 90.0 - (point.value / max_val) * 80.0;
                                                    format!("{},{} ", x, y)
                                                }).collect();
                                                view! {
                                                    <polyline
                                                        fill="none"
                                                        stroke="#8b5cf6"
                                                        stroke-width="2"
                                                        points={points}
                                                    />
                                                }
                                            }.into_view()}
                                        </svg>
                                    </div>
                                </div>
                            </div>
                        </div>
                    </div>

                    // Memory usage
                    <div class="card" style="margin-top: 1.5rem;">
                        <div class="card-header">
                            <h3>"Memory Usage"</h3>
                            <span class="metric-unit">"MB"</span>
                        </div>
                        <div class="card-body">
                            <div class="chart-container">
                                <div class="chart-placeholder">
                                    <svg viewBox="0 0 800 100" style="width: 100%; height: 100px;">
                                        {if !memory_usage.get().is_empty() {
                                            let max_val = 1024.0;
                                            let points: String = memory_usage.get().iter().enumerate().map(|(i, point)| {
                                                let x = (i as f64 / (memory_usage.get().len() - 1) as f64) * 800.0;
                                                let y = 90.0 - (point.value / max_val) * 80.0;
                                                format!("{},{} ", x, y)
                                            }).collect();
                                            view! {
                                                <polyline
                                                    fill="none"
                                                    stroke="#06b6d4"
                                                    stroke-width="2"
                                                    points={points}
                                                />
                                            }
                                        }.into_view()}
                                    </svg>
                                </div>
                            </div>
                        </div>
                    </div>

                    // Prometheus endpoint info
                    <div class="card" style="margin-top: 1.5rem;">
                        <div class="card-header">
                            <h3>"Prometheus Endpoint"</h3>
                        </div>
                        <div class="card-body">
                            <div class="endpoint-info">
                                <code>"/metrics"</code>
                                <span class="endpoint-status online">"Available"</span>
                            </div>
                            <p class="card-sub">"Access Prometheus metrics at the /metrics endpoint"</p>
                        </div>
                    </div>
                }.into_any()
            }}
        </div>
    }
}
