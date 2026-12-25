use izel_query::{Database, QueryError};

#[test]
fn wave7_rlib_query_engine_coverage() {
    let mut qe = Database::new();
    // fetch miss + set + fetch hit
    assert!(qe.fetch::<i64>("missing").is_none());
    qe.set("k".to_string(), 42i64);
    assert_eq!(*qe.fetch::<i64>("k").unwrap(), 42);

    // execute parent -> child dependency + cache hit
    let v = qe
        .execute("parent", |q| {
            let c = q.execute("child", |_| Ok(10i64))?;
            Ok(*c + 5)
        })
        .unwrap();
    assert_eq!(*v, 15);
    assert_eq!(*qe.execute("parent", |_| Ok(999i64)).unwrap(), 15);

    // invalidation + recomputation (clears old deps)
    qe.set("child".to_string(), 20i64);
    let v2 = qe.execute("parent", |_| Ok(25i64)).unwrap();
    assert_eq!(*v2, 25);

    // cycle detection
    let cyc = qe.execute("a", |q| {
        let _: std::sync::Arc<i64> = q.execute("a", |_| Ok(1i64))?;
        Ok(1i64)
    });
    assert!(matches!(cyc, Err(QueryError::Cycle(_))));

    // panic unwinding restores active_stack
    let panicked = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let _ = qe.execute::<i64, _>("boom", |_| panic!("expected"));
    }));
    assert!(panicked.is_err());
    assert_eq!(*qe.execute("boom", |_| Ok(7i64)).unwrap(), 7);
}

#[test]
fn wave8_rlib_query_execute_same_type() {
    use izel_query::{Database, QueryError};
    use std::sync::Arc;
    let mut db = Database::new();
    let v: Arc<i32> = db
        .execute("w8_r_parent", |db| {
            let c1: Arc<i32> = db.execute("w8_r_child", |_| Ok(10i32))?;
            let c2: Arc<i32> = db.execute("w8_r_child", |_| Ok(99i32))?;
            Ok(*c1 + *c2)
        })
        .unwrap();
    assert_eq!(*v, 20);
    db.invalidate("w8_r_child");
    let v2: Arc<i32> = db.execute("w8_r_child", |_| Ok(30i32)).unwrap();
    assert_eq!(*v2, 30);
    let cyc: Result<Arc<i32>, QueryError> = db.execute("w8_r_cyc", |db| {
        let _: Arc<i32> = db.execute("w8_r_cyc", |_| Ok(1i32))?;
        Ok(2i32)
    });
    assert!(matches!(cyc, Err(QueryError::Cycle(_))));
    let err: Result<Arc<i32>, QueryError> =
        db.execute("w8_r_err", |_| Err(QueryError::Cycle(vec!["fail".into()])));
    assert!(err.is_err());
    let panicked = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let _: Result<Arc<i32>, QueryError> = db.execute("w8_r_panic", |_| panic!("w8_boom"));
    }));
    // v0.68.0: exercise computed_keys.contains(key) + storage.contains_key(key) in same rlib monomorphization
    let _: Arc<i64> = db.execute("w8_r_tm", |_| Ok(1i64)).unwrap();
    let v_tm: Arc<i32> = db.execute("w8_r_tm", |_| Ok(2i32)).unwrap();
    assert_eq!(*v_tm, 2);
    assert!(panicked.is_err());
}

#[test]
fn test_v0710_rlib_active_ancestor_preserved_on_eviction() {
    let mut db = Database::new();
    db.set("r_leaf".to_string(), 10i32);
    db.set("r_k".to_string(), 20i32);
    db.record_dependency("r_parent", "r_k");
    let res = db
        .execute::<i32, _>("r_parent", |d| {
            let a = *d.execute::<i32, _>("r_leaf", |_| Ok(10i32))?;
            let b = d.execute::<String, _>("r_k", |_| Ok("ok".to_string()))?;
            Ok(a + b.len() as i32)
        })
        .unwrap();
    assert_eq!(*res, 12);
    let deps = db.dependencies_of("r_parent");
    assert!(deps.contains(&"r_leaf".to_string()));
    assert!(deps.contains(&"r_k".to_string()));
}
