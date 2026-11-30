//! HashMap and HashSet with a fixed seed. The standard ones are seeded at random per process, so
//! any code that walks one can come out differently from run to run; geometry must not.

use std::collections::hash_map::DefaultHasher;
use std::hash::BuildHasherDefault;

pub type Fixed = BuildHasherDefault<DefaultHasher>;
pub type HashMap<K, V> = std::collections::HashMap<K, V, Fixed>;
pub type HashSet<K> = std::collections::HashSet<K, Fixed>;

#[cfg(test)]
mod tests {
    #[test]
    fn the_same_order_every_time() {
        let a: super::HashSet<u32> = (0..1000).collect();
        let b: super::HashSet<u32> = (0..1000).collect();
        assert!(a.iter().eq(b.iter()));
    }
}
