use izel_query::{Database, QueryContext, QueryError};

#[test]
fn database_get_set_and_default_work() {
    let mut db = Database::default();
    assert_eq!(db.revision(), 0);
    assert!(db.get::<i32>("missing").is_none());

    db.set("answer".to_string(), 42_i32);
    assert_eq!(db.revision(), 1);
    assert_eq!(db.key_revision("answer"), Some(1));
    assert_eq!(*db.get::<i32>("answer").unwrap(), 42);
    assert!(db.get::<String>("answer").is_none());

    let ctx: &dyn QueryContext = &db;
    assert!(ctx.as_any().downcast_ref::<Database>().is_some());
}

#[test]
fn execute_memoizes_and_tracks_dependencies_and_invalidation() {
    let mut db = Database::new();
    let mut calls = 0_u32;

    let res = db
        .execute::<i32, _>("derived", |db| {
            let base = db.execute::<i32, _>("base", |_| {
                calls += 1;
                Ok(21)
            })?;
            Ok(*base * 2)
        })
        .unwrap();
    assert_eq!(*res, 42);
    assert_eq!(calls, 1);
    assert_eq!(db.dependencies_of("derived"), vec!["base".to_string()]);
    assert!(db.dependencies_of("base").is_empty());

    // Second call hits cache
    let cached = db.execute::<i32, _>("derived", |_| Ok(999)).unwrap();
    assert_eq!(*cached, 42);
    assert_eq!(db.stats().hits, 1);
    assert_eq!(db.stats().misses, 2);

    // Updating base cascades invalidation to derived
    db.set("base".to_string(), 50_i32);
    assert!(db.get::<i32>("derived").is_none());
    assert_eq!(db.stats().invalidations, 1);

    // Explicit invalidation evicts key and transitive dependents
    let _ = db
        .execute::<i32, _>("derived", |db| {
            let b = db.execute::<i32, _>("base", |_| Ok(0))?;
            Ok(*b + 1)
        })
        .unwrap();
    let evicted = db.invalidate("base");
    assert_eq!(evicted, 2);
    assert!(db.get::<i32>("base").is_none());
    assert!(db.get::<i32>("derived").is_none());
}

#[test]
fn execute_detects_dependency_cycles() {
    let mut db = Database::new();
    let err = db
        .execute::<i32, _>("a", |db| {
            let _ = db.execute::<i32, _>("b", |db| {
                let _ = db.execute::<i32, _>("a", |_| Ok(0))?;
                Ok(0)
            })?;
            Ok(0)
        })
        .unwrap_err();

    assert_eq!(
        err,
        QueryError::Cycle(vec!["a".to_string(), "b".to_string(), "a".to_string()])
    );
    assert!(err.to_string().contains("a -> b -> a"));
}

#[test]
fn invalidate_handles_missing_keys_and_diamond_graphs() {
    let mut db = Database::new();
    assert_eq!(db.invalidate("nonexistent"), 0);
    // Diamond dependency: base -> left, base -> right, left -> top, right -> top
    db.set("base".to_string(), 1_i32);
    db.record_dependency("left", "base");
    db.record_dependency("right", "base");
    db.record_dependency("top", "left");
    db.record_dependency("top", "right");
    // left is not cached, right is cached, top is cached
    db.storage
        .insert("right".to_string(), std::sync::Arc::new(2_i32));
    db.storage
        .insert("top".to_string(), std::sync::Arc::new(3_i32));
    assert_eq!(db.invalidate("base"), 3);
}

#[test]
fn fetch_tracks_cache_hits_without_recomputing() {
    let mut db = Database::new();
    assert!(db.fetch::<i32>("missing").is_none());
    assert_eq!(db.stats().hits, 0);

    db.set("answer".to_string(), 42i32);
    let val = db.fetch::<i32>("answer").expect("cached value");
    assert_eq!(*val, 42);
    assert_eq!(db.stats().hits, 1);
}
