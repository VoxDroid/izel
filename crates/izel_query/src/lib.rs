//! Incremental memoized query database (`Database`, `QueryStats`, dependency invalidation).
//!
//! Wired into `izel_driver` for memoized source, CST, and module AST lowering.

#![cfg_attr(coverage_nightly, feature(coverage_attribute))]
pub mod cache;
pub use cache::{BuildFingerprintInput, IncrementalCache};

use std::any::Any;
use std::collections::{HashMap, HashSet};
use std::fmt;
use std::sync::Arc;

/// The core query context trait.
/// This allows the compiler to cache and re-use computation results.
pub trait QueryContext {
    fn as_any(&self) -> &dyn Any;
}

/// Errors produced during incremental query evaluation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum QueryError {
    /// A dependency cycle was detected along the active query stack.
    Cycle(Vec<String>),
}

impl fmt::Display for QueryError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            QueryError::Cycle(chain) => {
                write!(f, "query dependency cycle detected: {}", chain.join(" -> "))
            }
        }
    }
}

impl std::error::Error for QueryError {}

/// Runtime statistics for incremental query execution.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct QueryStats {
    pub hits: u64,
    pub misses: u64,
    pub invalidations: u64,
}

/// Incremental, dependency-tracked query database with cycle detection
/// and cascading invalidation.
pub struct Database {
    pub storage: HashMap<String, Arc<dyn Any + Send + Sync>>,
    revision: u64,
    revisions: HashMap<String, u64>,
    deps: HashMap<String, HashSet<String>>,
    dependents: HashMap<String, HashSet<String>>,
    active_stack: Vec<String>,
    computed_keys: HashSet<String>,
    stats: QueryStats,
}

impl Default for Database {
    fn default() -> Self {
        Self::new()
    }
}

impl Database {
    pub fn new() -> Self {
        Self {
            storage: HashMap::new(),
            revision: 0,
            revisions: HashMap::new(),
            deps: HashMap::new(),
            dependents: HashMap::new(),
            active_stack: Vec::new(),
            computed_keys: HashSet::new(),
            stats: QueryStats::default(),
        }
    }

    /// Current global database revision counter.
    pub fn revision(&self) -> u64 {
        self.revision
    }

    /// Revision at which a cached key was last stored.
    pub fn key_revision(&self, key: &str) -> Option<u64> {
        self.revisions.get(key).copied()
    }

    /// Return accumulated hit/miss/invalidation metrics.
    pub fn stats(&self) -> QueryStats {
        self.stats
    }

    /// Direct typed lookup from the query cache.
    pub fn get<V: 'static + Send + Sync>(&self, key: &str) -> Option<Arc<V>> {
        self.storage
            .get(key)
            .and_then(|v| v.clone().downcast::<V>().ok())
    }

    /// Tracked typed lookup from the query cache that increments hit metrics on success.
    pub fn fetch<V: 'static + Send + Sync>(&mut self, key: &str) -> Option<Arc<V>> {
        let hit = self.get::<V>(key);
        if hit.is_some() {
            self.stats.hits += 1;
        }
        hit
    }

    /// Insert or update a value, advancing the revision and invalidating dependents.
    pub fn set<V: 'static + Send + Sync>(&mut self, key: String, value: V) {
        self.revision += 1;
        let rev = self.revision;
        self.clear_dependencies_of(&key);
        self.computed_keys.remove(&key);
        self.invalidate_dependents(&key);
        self.storage.insert(key.clone(), Arc::new(value));
        self.revisions.insert(key, rev);
    }

    /// Record a dependency edge (`dependent` depends on `dependency`).
    pub fn record_dependency(&mut self, dependent: &str, dependency: &str) {
        if dependent == dependency {
            return;
        }
        self.deps
            .entry(dependent.to_string())
            .or_default()
            .insert(dependency.to_string());
        self.dependents
            .entry(dependency.to_string())
            .or_default()
            .insert(dependent.to_string());
    }

    /// Execute a memoized query with automatic cycle detection and parent dependency tracking.
    pub fn execute<V, F>(&mut self, key: &str, compute: F) -> Result<Arc<V>, QueryError>
    where
        V: 'static + Send + Sync,
        F: FnOnce(&mut Self) -> Result<V, QueryError>,
    {
        if let Some(pos) = self.active_stack.iter().position(|k| k == key) {
            let mut chain = self.active_stack[pos..].to_vec();
            chain.push(key.to_string());
            return Err(QueryError::Cycle(chain));
        }

        if let Some(cached) = self.get::<V>(key) {
            self.record_parent_dependency(key);
            self.stats.hits += 1;
            return Ok(cached);
        }

        self.stats.misses += 1;
        if self.computed_keys.contains(key) {
            self.clear_dependencies_of(key);
        }
        if self.storage.remove(key).is_some() {
            self.revisions.remove(key);
            self.stats.invalidations += 1;
            self.invalidate_dependents(key);
        }
        self.active_stack.push(key.to_string());
        let unwind_result =
            std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| compute(self)));
        self.active_stack.pop();
        let result = match unwind_result {
            Ok(res) => res,
            Err(payload) => {
                self.clear_dependencies_of(key);
                self.computed_keys.remove(key);
                std::panic::resume_unwind(payload);
            }
        };

        let value = match result {
            Ok(v) => v,
            Err(err) => {
                self.clear_dependencies_of(key);
                self.computed_keys.remove(key);
                return Err(err);
            }
        };
        self.record_parent_dependency(key);
        let arc = Arc::new(value);
        self.revision += 1;
        self.storage.insert(key.to_string(), arc.clone());
        self.revisions.insert(key.to_string(), self.revision);
        self.computed_keys.insert(key.to_string());
        Ok(arc)
    }

    fn record_parent_dependency(&mut self, key: &str) {
        if let Some(parent) = self.active_stack.last().cloned() {
            self.record_dependency(&parent, key);
        }
    }

    /// Invalidate `key` and all transitive dependent queries.
    /// Returns the number of cached entries evicted.
    fn clear_dependencies_of(&mut self, key: &str) {
        if let Some(old_deps) = self.deps.remove(key) {
            for dep in old_deps {
                let empty = self
                    .dependents
                    .get_mut(&dep)
                    .map(|rev| {
                        rev.remove(key);
                        rev.is_empty()
                    })
                    .unwrap_or(false);
                if empty {
                    self.dependents.remove(&dep);
                }
            }
        }
    }

    pub fn invalidate(&mut self, key: &str) -> usize {
        let mut evicted = 0;
        if self.storage.remove(key).is_some() {
            self.revisions.remove(key);
            evicted += 1;
            self.stats.invalidations += 1;
        }
        self.clear_dependencies_of(key);
        self.computed_keys.remove(key);
        evicted += self.invalidate_dependents(key);
        evicted
    }

    fn invalidate_dependents(&mut self, key: &str) -> usize {
        let mut queue = vec![key.to_string()];
        let mut visited = HashSet::new();
        visited.insert(key.to_string());
        let mut evicted = 0;

        while let Some(curr) = queue.pop() {
            if let Some(children) = self.dependents.get(&curr).cloned() {
                for child in children {
                    if visited.insert(child.clone()) {
                        if self.storage.remove(&child).is_some() {
                            self.revisions.remove(&child);
                            evicted += 1;
                            self.stats.invalidations += 1;
                        }
                        queue.push(child);
                    }
                }
            }
        }
        for k in &visited {
            if k != key && !self.active_stack.iter().any(|active| active == k) {
                self.clear_dependencies_of(k);
                self.computed_keys.remove(k);
            }
        }
        evicted
    }

    /// Return the direct dependencies recorded for `key`.
    pub fn dependencies_of(&self, key: &str) -> Vec<String> {
        let mut out: Vec<String> = self
            .deps
            .get(key)
            .map(|s| s.iter().cloned().collect())
            .unwrap_or_default();
        out.sort();
        out
    }
}

impl QueryContext for Database {
    fn as_any(&self) -> &dyn Any {
        self
    }
}

#[cfg_attr(coverage_nightly, coverage(off))]
#[cfg(test)]
mod v0291_tests {
    use super::*;

    #[test]
    fn test_v0291_query_panic_unwind_and_clear_deps() {
        let mut db = Database::new();
        let res = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let _ = db.execute("boom", |_db| -> Result<i32, QueryError> {
                panic!("simulated query panic");
            });
        }));
        assert!(res.is_err());

        db.execute("leaf", |_| Ok(1i32)).unwrap();
        db.execute("parent", |db| {
            let v = db.execute("leaf", |_| Ok(1i32))?;
            Ok(*v + 1)
        })
        .unwrap();
        db.invalidate("parent");
        let v2 = db.execute("parent", |_| Ok(42i32)).unwrap();
        assert_eq!(*v2, 42);
    }

    #[test]
    #[should_panic(expected = "boom_query")]
    fn test_v0302_query_panic_propagates() {
        let mut db = Database::new();
        let _: Result<Arc<i32>, QueryError> = db.execute("panic_q", |_| {
            panic!("boom_query");
        });
    }

    #[test]
    fn wave8_query_execute_same_type_full_coverage() {
        let mut db = Database::new();
        // 1. Nested parent -> child + cache hit on i32
        let v: Arc<i32> = db
            .execute("w8_parent", |db| {
                let c1: Arc<i32> = db.execute("w8_child", |_| Ok(10i32))?;
                let c2: Arc<i32> = db.execute("w8_child", |_| Ok(99i32))?; // cache hit
                Ok(*c1 + *c2)
            })
            .unwrap();
        assert_eq!(*v, 20);

        // 2. Recompute after invalidation (computed_keys.contains(key) == true)
        db.invalidate("w8_child");
        let v2: Arc<i32> = db.execute("w8_child", |_| Ok(30i32)).unwrap();
        assert_eq!(*v2, 30);

        // 3. Cycle detection on i32
        let cyc: Result<Arc<i32>, QueryError> = db.execute("w8_cyc", |db| {
            let _: Arc<i32> = db.execute("w8_cyc", |_| Ok(1i32))?;
            Ok(2i32)
        });
        assert!(matches!(cyc, Err(QueryError::Cycle(_))));

        // 4. Error propagation on i32
        let err: Result<Arc<i32>, QueryError> =
            db.execute("w8_err", |_| Err(QueryError::Cycle(vec!["fail".into()])));
        assert!(err.is_err());

        // 5. Panic propagation on i32
        let panicked = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let _: Result<Arc<i32>, QueryError> = db.execute("w8_panic", |_| panic!("w8_boom"));
        }));
        assert!(panicked.is_err());
    }

    #[test]
    fn wave9_execute_single_monomorphization_all_branches() {
        use std::sync::atomic::{AtomicU8, Ordering};
        static MODE: AtomicU8 = AtomicU8::new(0);

        fn dispatch(db: &mut Database) -> Result<i32, QueryError> {
            match MODE.load(Ordering::SeqCst) {
                0 => Ok(10),
                1 => {
                    // Parent calls child through the EXACT same fn pointer instantiation
                    MODE.store(0, Ordering::SeqCst);
                    let child = db.execute::<i32, fn(&mut Database) -> Result<i32, QueryError>>(
                        "w9_child", dispatch,
                    )?;
                    // Second call hits cache inside child/parent
                    let cached = db.execute::<i32, fn(&mut Database) -> Result<i32, QueryError>>(
                        "w9_child", dispatch,
                    )?;
                    Ok(*child + *cached)
                }
                2 => {
                    // Self-cycle through the exact same fn pointer instantiation
                    let _ = db.execute::<i32, fn(&mut Database) -> Result<i32, QueryError>>(
                        "w9_cyc", dispatch,
                    )?;
                    Ok(0)
                }
                3 => Err(QueryError::Cycle(vec!["w9_err".into()])),
                _ => panic!("w9_panic"),
            }
        }

        let mut db = Database::new();
        // Parent + child + cache hit
        MODE.store(1, Ordering::SeqCst);
        let v = db
            .execute::<i32, fn(&mut Database) -> Result<i32, QueryError>>("w9_parent", dispatch)
            .unwrap();
        assert_eq!(*v, 20);

        // Invalidate & recompute
        db.invalidate("w9_child");
        MODE.store(0, Ordering::SeqCst);
        let v2 = db
            .execute::<i32, fn(&mut Database) -> Result<i32, QueryError>>("w9_child", dispatch)
            .unwrap();
        assert_eq!(*v2, 10);

        // Type-mismatch recompute hits both computed_keys.contains(key) and storage.contains_key(key)
        let _ = db.execute::<i64, _>("w9_tm", |_| Ok(1i64)).unwrap();
        MODE.store(0, Ordering::SeqCst);
        let v_tm = db
            .execute::<i32, fn(&mut Database) -> Result<i32, QueryError>>("w9_tm", dispatch)
            .unwrap();
        assert_eq!(*v_tm, 10);

        // Cycle detection
        MODE.store(2, Ordering::SeqCst);
        let cyc =
            db.execute::<i32, fn(&mut Database) -> Result<i32, QueryError>>("w9_cyc", dispatch);
        assert!(matches!(cyc, Err(QueryError::Cycle(_))));

        // Error propagation
        MODE.store(3, Ordering::SeqCst);
        let err =
            db.execute::<i32, fn(&mut Database) -> Result<i32, QueryError>>("w9_err", dispatch);
        assert!(err.is_err());

        // Panic propagation
        MODE.store(4, Ordering::SeqCst);
        let panicked = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let _ = db
                .execute::<i32, fn(&mut Database) -> Result<i32, QueryError>>("w9_panic", dispatch);
        }));
        assert!(panicked.is_err());
    }

    #[test]
    fn test_v0650_database_set_clears_stale_dependencies() {
        let mut db = Database::new();
        db.set("a".to_string(), 10i32);
        let _ = db
            .execute("k", |d| {
                let v = *d.get::<i32>("a").unwrap();
                d.record_dependency("k", "a");
                Ok(v + 1)
            })
            .unwrap();
        assert_eq!(db.dependencies_of("k"), vec!["a".to_string()]);
        db.set("k".to_string(), 99i32);
        assert!(db.dependencies_of("k").is_empty());
        db.invalidate("a");
        assert_eq!(*db.get::<i32>("k").unwrap(), 99);
    }

    #[test]
    fn test_v0660_execute_error_clears_recorded_deps_and_prunes_empty_dependents() {
        let mut db = Database::new();
        db.set("leaf".to_string(), 1i32);
        let err = db
            .execute::<i32, _>("parent", |d| {
                let _ = d.execute::<i32, _>("leaf", |_| Ok(1))?;
                Err(QueryError::Cycle(vec!["parent".into(), "parent".into()]))
            })
            .unwrap_err();
        assert!(matches!(err, QueryError::Cycle(_)));
        assert!(!db.deps.contains_key("parent"));
        assert!(!db.dependents.contains_key("leaf"));

        // When two parents share a leaf, invalidating one keeps the reverse entry for the other.
        let _ = db
            .execute::<i32, _>("p1", |d| {
                let v = *d.execute::<i32, _>("leaf", |_| Ok(1))?;
                Ok(v + 1)
            })
            .unwrap();
        let _ = db
            .execute::<i32, _>("p2", |d| {
                let v = *d.execute::<i32, _>("leaf", |_| Ok(1))?;
                Ok(v + 2)
            })
            .unwrap();
        db.invalidate("p1");
        assert!(db.dependents.contains_key("leaf"));
        db.invalidate("p2");
        assert!(!db.dependents.contains_key("leaf"));
    }

    #[test]
    fn test_v0670_panic_unwind_and_transitive_invalidation_clear_deps() {
        let mut db = Database::new();
        db.set("leaf".to_string(), 1i32);

        // Panic during compute must clear dependencies recorded before panic.
        let res = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let _ = db.execute::<i32, _>("panicker", |d| {
                let _ = d.execute::<i32, _>("leaf", |_| Ok(1))?;
                panic!("boom");
            });
        }));
        assert!(res.is_err());
        assert!(!db.deps.contains_key("panicker"));
        assert!(!db.dependents.contains_key("leaf"));

        // Transitive invalidation must clear child's deps, reverse dependents, and computed_keys.
        let _ = db
            .execute::<i32, _>("mid", |d| {
                let v = *d.execute::<i32, _>("leaf", |_| Ok(1))?;
                Ok(v + 1)
            })
            .unwrap();
        let _ = db
            .execute::<i32, _>("top", |d| {
                let v = *d.execute::<i32, _>("mid", |_| Ok(2))?;
                Ok(v + 1)
            })
            .unwrap();
        db.invalidate("leaf");
        assert!(!db.deps.contains_key("mid"));
        assert!(!db.deps.contains_key("top"));
        assert!(!db.dependents.contains_key("mid"));
        assert!(!db.computed_keys.contains("mid"));
        assert!(!db.computed_keys.contains("top"));
    }

    #[test]
    fn test_v0680_invalidate_clears_computed_keys_and_type_mismatch_invalidates_dependents() {
        let mut db = Database::new();
        db.set("leaf".to_string(), 1i32);
        let _ = db
            .execute::<i32, _>("mid", |d| Ok(*d.get::<i32>("leaf").unwrap() + 10))
            .unwrap();
        let _ = db
            .execute::<i32, _>("top", |d| {
                let m = d.execute::<i32, _>("mid", |_| Ok(0))?;
                Ok(*m + 1)
            })
            .unwrap();
        assert!(db.computed_keys.contains("mid"));
        db.invalidate("mid");
        assert!(!db.computed_keys.contains("mid"));
        assert!(!db.computed_keys.contains("top"));

        // Overwriting a cached key with a different type via execute() must invalidate dependents
        let _ = db.execute::<i32, _>("k", |_| Ok(42i32)).unwrap();
        let _ = db
            .execute::<i32, _>("dep", |d| {
                let v = d.execute::<i32, _>("k", |_| Ok(0))?;
                Ok(*v + 1)
            })
            .unwrap();
        assert!(db.get::<i32>("dep").is_some());
        let _ = db
            .execute::<String, _>("k", |_| Ok("changed".to_string()))
            .unwrap();
        assert!(
            db.get::<i32>("dep").is_none(),
            "dependent must be invalidated when cached key changes type"
        );
    }

    #[test]
    fn test_v0700_type_mismatch_preserves_parent_deps() {
        let mut db = Database::new();
        assert_eq!(*db.execute::<i32, _>("k", |_| Ok(1)).unwrap(), 1);
        let res = db
            .execute::<String, _>("parent", |d| {
                let _ = d.execute::<i32, _>("leaf1", |_| Ok(10))?;
                Ok((*d.execute::<String, _>("k", |_| Ok("two".to_string()))?).clone())
            })
            .unwrap();
        assert_eq!(res.as_str(), "two");
        let deps = db.dependencies_of("parent");
        assert!(deps.contains(&"leaf1".to_string()));
        assert!(deps.contains(&"k".to_string()));
        assert!(db.stats().invalidations >= 1);
        db.record_dependency("ghost_child", "k");
        db.invalidate("k");
    }

    #[test]
    fn test_v0710_type_mismatch_eviction_preserves_active_ancestor_deps() {
        let mut db = Database::new();
        db.set("leaf1".to_string(), 10i32);
        db.set("k".to_string(), 20i32);
        db.record_dependency("parent", "k");
        let res = db
            .execute::<i32, _>("parent", |d| {
                let a = *d.execute::<i32, _>("leaf1", |_| Ok(10i32))?;
                // Type mismatch on "k" (stored as i32, requested as String) triggers invalidate_dependents("k")
                let b = d.execute::<String, _>("k", |_| Ok("recomputed".to_string()))?;
                Ok(a + b.len() as i32)
            })
            .unwrap();
        assert_eq!(*res, 20);
        let deps = db.dependencies_of("parent");
        assert!(deps.contains(&"leaf1".to_string()));
        assert!(deps.contains(&"k".to_string()));
    }

    #[test]
    fn test_v0920_failed_child_query_leaves_no_dangling_parent_edge() {
        let mut db = Database::new();
        let _ = db.execute::<i32, _>("parent_q", |db| {
            let _: Result<Arc<i32>, QueryError> = db.execute("failing_child", |_| {
                Err(QueryError::Cycle(vec!["x".into()]))
            });
            Ok(7)
        });
        // Invalidating failing_child must not invalidate parent_q since failing_child never succeeded
        let before = db.stats().invalidations;
        db.invalidate("failing_child");
        assert_eq!(db.stats().invalidations, before);
    }
    #[test]
    fn test_v0990_record_dependency_ignores_self_loop() {
        let mut db = Database::new();
        db.record_dependency("k", "k");
        assert!(db.dependencies_of("k").is_empty());
        assert!(!db.dependents.contains_key("k"));
    }
}
