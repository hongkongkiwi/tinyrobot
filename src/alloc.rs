//! Memory allocator configuration for tinyrobot
//!
//! This module configures the global memory allocator for optimal performance.
//! Uses mimalloc on all platforms for better memory usage and performance.

#[cfg(feature = "mimalloc")]
pub use mimalloc::MiMalloc;

#[cfg(feature = "jemalloc")]
pub use tikv_jemallocator::Jemalloc;

// Default: use mimalloc if no specific allocator is requested
#[cfg(all(feature = "mimalloc", not(feature = "jemalloc")))]
#[global_allocator]
static GLOBAL: MiMalloc = MiMalloc;

#[cfg(all(feature = "jemalloc", not(feature = "mimalloc")))]
#[global_allocator]
static GLOBAL: Jemalloc = Jemalloc;

// If neither is enabled, use the system allocator
// This is the default behavior

/// Memory optimization utilities
pub mod utils {
    /// Pre-size a Vec based on expected capacity
    #[inline]
    pub fn pre_sized_vec<T>(capacity: usize) -> Vec<T> {
        Vec::with_capacity(capacity)
    }

    /// Pre-size a HashMap based on expected capacity
    #[inline]
    pub fn pre_sized_map<K, V>(capacity: usize) -> std::collections::HashMap<K, V> {
        std::collections::HashMap::with_capacity(capacity)
    }

    /// Shrink a Vec to fit if it has excess capacity
    #[inline]
    pub fn shrink_to_fit<T>(vec: &mut Vec<T>) {
        if vec.capacity() > vec.len() * 2 {
            vec.shrink_to_fit();
        }
    }

    /// Estimate optimal capacity for known-size collections
    #[inline]
    pub fn estimate_capacity(expected_items: usize) -> usize {
        // Add 25% headroom to avoid reallocations
        expected_items + (expected_items / 4)
    }
}

#[cfg(test)]
mod tests {
    use super::utils::*;

    #[test]
    fn test_pre_sized_vec() {
        let vec: Vec<i32> = pre_sized_vec(100);
        assert!(vec.capacity() >= 100);
    }

    #[test]
    fn test_estimate_capacity() {
        assert_eq!(estimate_capacity(100), 125);
        assert_eq!(estimate_capacity(0), 0);
    }
}
