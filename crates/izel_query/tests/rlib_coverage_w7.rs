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
