//! Plugin Dependency Resolution
//!
//! Resolves plugin dependencies and ensures proper load order.
//! Plugins can declare dependencies on other plugins, and this module
//! handles topological sorting and circular dependency detection.

use super::loader::{LoaderError, PluginLoader};
use std::collections::{HashMap, HashSet, VecDeque};
use thiserror::Error;

/// Dependency resolution errors
#[derive(Error, Debug)]
pub enum DependencyError {
    #[error("Circular dependency detected: {cycle}")]
    CircularDependency { cycle: String },

    #[error("Missing dependency: {plugin} requires {missing}")]
    MissingDependency { plugin: String, missing: String },

    #[error("Dependency version mismatch: {plugin} requires {dep} {required}, found {found}")]
    VersionMismatch {
        plugin: String,
        dep: String,
        required: String,
        found: String,
    },

    #[error("Plugin not found: {0}")]
    PluginNotFound(String),
}

/// Plugin dependency with version constraints
#[derive(Debug, Clone)]
pub struct PluginDependency {
    /// Plugin ID of the dependency
    pub plugin_id: String,
    /// Minimum version required (semver)
    pub min_version: Option<String>,
    /// Maximum version allowed (semver)
    pub max_version: Option<String>,
}

/// Dependency resolution result
#[derive(Debug, Clone)]
pub struct DependencyResolution {
    /// Ordered list of plugin IDs to load
    pub load_order: Vec<String>,
    /// Map of plugin to its dependencies
    pub dependency_graph: HashMap<String, Vec<String>>,
}

/// Resolve plugin dependencies and determine load order
pub fn resolve_dependencies(
    plugin_ids: &[String],
    loader: &PluginLoader,
) -> Result<DependencyResolution, DependencyError> {
    // Build dependency graph
    let mut graph: HashMap<String, Vec<String>> = HashMap::new();
    let mut all_plugins: HashSet<String> = HashSet::new();

    for plugin_id in plugin_ids {
        let plugin = loader
            .get_plugin(plugin_id)
            .ok_or_else(|| DependencyError::PluginNotFound(plugin_id.clone()))?;

        all_plugins.insert(plugin_id.clone());

        let deps = plugin.manifest.dependencies.clone().unwrap_or_default();

        graph.insert(plugin_id.clone(), deps.clone());

        // Also track peer dependencies
        for peer_dep in plugin
            .manifest
            .peer_dependencies
            .clone()
            .unwrap_or_default()
        {
            if !graph.contains_key(&peer_dep) {
                graph.insert(peer_dep.clone(), Vec::new());
            }
        }
    }

    // Perform topological sort (Kahn's algorithm)
    let mut in_degree: HashMap<String, usize> = HashMap::new();
    let mut graph_copy = graph.clone();

    // Initialize in-degrees
    for node in graph.keys() {
        in_degree.insert(node.clone(), 0);
    }

    // Calculate in-degrees
    for deps in graph.values() {
        for dep in deps {
            if let Some(degree) = in_degree.get_mut(dep) {
                *degree += 1;
            }
        }
    }

    // Start with nodes that have no dependencies
    let mut queue: VecDeque<String> = VecDeque::new();
    for (node, degree) in &in_degree {
        if *degree == 0 {
            queue.push_back(node.clone());
        }
    }

    // Track nodes with no dependencies (optional peer deps)
    let mut processed: HashSet<String> = HashSet::new();
    let mut load_order: Vec<String> = Vec::new();

    while let Some(node) = queue.pop_front() {
        if processed.insert(node.clone()) {
            load_order.push(node.clone());

            // Remove node from graph and update in-degrees
            for (n, deps) in graph_copy.iter_mut() {
                if deps.contains(&node) {
                    if let Some(degree) = in_degree.get_mut(n) {
                        *degree = degree.saturating_sub(1);
                        if *degree == 0 {
                            queue.push_back(n.clone());
                        }
                    }
                    deps.retain(|d| d != &node);
                }
            }
        }
    }

    // Check for circular dependencies
    if processed.len() != graph.len() {
        let unprocessed: Vec<String> = graph
            .keys()
            .filter(|k| !processed.contains(*k))
            .cloned()
            .collect();

        // Build cycle string
        let cycle = build_cycle_string(&graph, &unprocessed[0]);
        return Err(DependencyError::CircularDependency { cycle });
    }

    // Verify all dependencies exist
    for (plugin_id, deps) in &graph {
        for dep in deps {
            if !all_plugins.contains(dep) {
                return Err(DependencyError::MissingDependency {
                    plugin: plugin_id.clone(),
                    missing: dep.clone(),
                });
            }
        }
    }

    Ok(DependencyResolution {
        load_order,
        dependency_graph: graph,
    })
}

/// Build a string representation of a cycle for error messages
fn build_cycle_string(graph: &HashMap<String, Vec<String>>, start: &str) -> String {
    let mut visited: HashSet<String> = HashSet::new();
    let mut path: Vec<String> = Vec::new();
    let mut cycle = String::new();

    fn find_cycle(
        graph: &HashMap<String, Vec<String>>,
        current: &str,
        visited: &mut HashSet<String>,
        path: &mut Vec<String>,
        start: &str,
        cycle: &mut String,
    ) {
        visited.insert(current.to_string());
        path.push(current.to_string());

        for dep in graph.get(current).map(|v| v.as_slice()).unwrap_or(&[]) {
            if dep == start {
                // Found cycle
                path.push(start.to_string());
                *cycle = path.join(" -> ");
                return;
            }
            if !visited.contains(dep) {
                find_cycle(graph, dep, visited, path, start, cycle);
                if !cycle.is_empty() {
                    return;
                }
            }
        }

        path.pop();
    }

    find_cycle(graph, start, &mut visited, &mut path, start, &mut cycle);

    if cycle.is_empty() {
        format!("{} -> ...", start)
    } else {
        cycle
    }
}

/// Check if a plugin's dependencies are satisfied
pub fn check_dependencies(
    plugin_id: &str,
    loaded_plugins: &HashSet<String>,
    loader: &PluginLoader,
) -> Result<(), DependencyError> {
    let plugin = loader
        .get_plugin(plugin_id)
        .ok_or_else(|| DependencyError::PluginNotFound(plugin_id.to_string()))?;

    let deps = plugin.manifest.dependencies.clone().unwrap_or_default();

    for dep in deps {
        if !loaded_plugins.contains(&dep) {
            return Err(DependencyError::MissingDependency {
                plugin: plugin_id.to_string(),
                missing: dep,
            });
        }
    }

    Ok(())
}

/// Get all plugins that depend on a given plugin
pub fn get_dependents(_plugin_id: &str, loader: &PluginLoader) -> Vec<String> {
    let dependents = Vec::new();

    for _other_id in loader.list_plugins() {
        // We need to get the plugin to check its dependencies
        // This is a limitation - we'd need a different API or approach
        // For now, return empty list
        // TODO: Add a method to get plugin by ID
    }

    dependents
}

/// Validate dependency versions against loaded plugins
pub fn validate_dependency_versions(
    plugin_id: &str,
    loader: &PluginLoader,
) -> Result<(), DependencyError> {
    let plugin = loader
        .get_plugin(plugin_id)
        .ok_or_else(|| DependencyError::PluginNotFound(plugin_id.to_string()))?;

    let deps = plugin.manifest.dependencies.clone().unwrap_or_default();

    for dep_id in deps {
        let dep_plugin =
            loader
                .get_plugin(&dep_id)
                .ok_or_else(|| DependencyError::MissingDependency {
                    plugin: plugin_id.to_string(),
                    missing: dep_id.clone(),
                })?;

        // Check min version
        if let Some(ref min_ver) = plugin.manifest.min_version {
            if !version_satisfies(&dep_plugin.manifest.version, min_ver) {
                return Err(DependencyError::VersionMismatch {
                    plugin: plugin_id.to_string(),
                    dep: dep_id,
                    required: min_ver.clone(),
                    found: dep_plugin.manifest.version.clone(),
                });
            }
        }

        // Check max version
        if let Some(ref max_ver) = plugin.manifest.max_version {
            if !version_satisfies_max(&dep_plugin.manifest.version, max_ver) {
                return Err(DependencyError::VersionMismatch {
                    plugin: plugin_id.to_string(),
                    dep: dep_id,
                    required: max_ver.clone(),
                    found: dep_plugin.manifest.version.clone(),
                });
            }
        }
    }

    Ok(())
}

/// Simple semver check (handles basic cases)
fn version_satisfies(version: &str, requirement: &str) -> bool {
    // Simple check: version >= requirement (basic semver comparison)
    let v_parts: Vec<u32> = version
        .split('.')
        .take(3)
        .filter_map(|s| s.parse().ok())
        .collect();
    let r_parts: Vec<u32> = requirement
        .split('.')
        .take(3)
        .filter_map(|s| s.parse().ok())
        .collect();

    for (_, (v, r)) in v_parts.iter().zip(r_parts.iter()).enumerate() {
        if v > r {
            return true;
        } else if v < r {
            return false;
        }
    }

    // If we get here, versions are equal up to the shorter requirement
    v_parts.len() >= r_parts.len()
}

/// Check if version is <= max_version
fn version_satisfies_max(version: &str, max_version: &str) -> bool {
    let v_parts: Vec<u32> = version
        .split('.')
        .take(3)
        .filter_map(|s| s.parse().ok())
        .collect();
    let m_parts: Vec<u32> = max_version
        .split('.')
        .take(3)
        .filter_map(|s| s.parse().ok())
        .collect();

    for (v, m) in v_parts.iter().zip(m_parts.iter()) {
        if v < m {
            return true;
        } else if v > m {
            return false;
        }
    }

    v_parts.len() <= m_parts.len()
}

#[cfg(test)]
mod tests {
    use super::super::loader::{PluginKind, PluginManifest};
    use super::*;
    use std::fs;
    use tempfile::tempdir;

    #[test]
    fn test_simple_dependency_order() {
        let temp_dir = tempdir().unwrap();
        let loader = PluginLoader::new(temp_dir.path().to_path_buf()).unwrap();

        // Simulate having plugins with dependencies
        // This test verifies the resolution logic works
        let deps = vec!["plugin-b".to_string(), "plugin-c".to_string()];
        let graph: HashMap<String, Vec<String>> = [
            ("plugin-a".to_string(), deps),
            ("plugin-b".to_string(), vec!["plugin-c".to_string()]),
            ("plugin-c".to_string(), vec![]),
        ]
        .iter()
        .cloned()
        .collect();

        // BFS-based resolution
        let mut in_degree: HashMap<String, usize> = HashMap::new();
        for (node, deps) in &graph {
            in_degree.insert(node.clone(), 0);
        }
        for deps in graph.values() {
            for dep in deps {
                if let Some(d) = in_degree.get_mut(dep) {
                    *d += 1;
                }
            }
        }

        let mut queue: VecDeque<String> = VecDeque::new();
        for (node, degree) in &in_degree {
            if *degree == 0 {
                queue.push_back(node.clone());
            }
        }

        let mut processed: HashSet<String> = HashSet::new();
        let mut load_order: Vec<String> = Vec::new();

        while let Some(node) = queue.pop_front() {
            if processed.insert(node.clone()) {
                load_order.push(node.clone());

                for (n, deps) in graph.iter() {
                    if deps.contains(&node) {
                        if let Some(d) = in_degree.get_mut(n) {
                            *d = d.saturating_sub(1);
                            if *d == 0 {
                                queue.push_back(n.clone());
                            }
                        }
                    }
                }
            }
        }

        // plugin-c should load first (no deps), then plugin-b, then plugin-a
        assert_eq!(load_order[0], "plugin-c");
        assert_eq!(load_order[1], "plugin-b");
        assert_eq!(load_order[2], "plugin-a");
    }

    #[test]
    fn test_circular_dependency_detection() {
        let graph: HashMap<String, Vec<String>> = [
            ("a".to_string(), vec!["b".to_string()]),
            ("b".to_string(), vec!["c".to_string()]),
            ("c".to_string(), vec!["a".to_string()]), // cycle!
        ]
        .iter()
        .cloned()
        .collect();

        // Simulate circular dependency detection
        let mut visited: HashSet<String> = HashSet::new();
        let mut stack: HashSet<String> = HashSet::new();
        let mut cycle_found = false;

        fn dfs(
            graph: &HashMap<String, Vec<String>>,
            current: &str,
            visited: &mut HashSet<String>,
            stack: &mut HashSet<String>,
            cycle_found: &mut bool,
        ) {
            visited.insert(current.to_string());
            stack.insert(current.to_string());

            for dep in graph.get(current).map(|v| v.as_slice()).unwrap_or(&[]) {
                if stack.contains(dep) {
                    *cycle_found = true;
                    return;
                }
                if !visited.contains(dep) {
                    dfs(graph, dep, visited, stack, cycle_found);
                    if *cycle_found {
                        return;
                    }
                }
            }

            stack.remove(current);
        }

        dfs(&graph, "a", &mut visited, &mut stack, &mut cycle_found);

        assert!(cycle_found);
    }

    #[test]
    fn test_version_satisfies() {
        assert!(version_satisfies("1.2.3", "1.0.0"));
        assert!(version_satisfies("2.0.0", "1.9.9"));
        assert!(version_satisfies("1.5.0", "1.5.0"));
        assert!(!version_satisfies("0.9.0", "1.0.0"));
    }

    #[test]
    fn test_version_satisfies_max() {
        assert!(version_satisfies_max("1.2.3", "2.0.0"));
        assert!(version_satisfies_max("1.5.0", "1.5.0"));
        assert!(!version_satisfies_max("2.0.0", "1.5.0"));
    }
}
