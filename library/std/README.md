# Izel Language-Spec Standard Library Fixtures (`library/std/`)

> **Important Status Notice:** The **live, executable, runtime-backed standard library** lives in [`std/`](../../std/README.md) (`std/io.iz`, `std/mem.iz`, `std/math.iz`, `std/fs.iz`, `std/tui.iz`).
>
> The files in `library/std/` are **design-surface specification fixtures** used by parser, resolver, and surface-contract tests (`crates/izel_std`). Many modules here are **not yet backed by runtime intrinsics** and contain empty bodies, no-op placeholders, or bodyless declarations:
>
> - **Known placeholder / no-op fixtures (not runtime-backed):**
>   - `thread.iz` (`spawn` returns null pointer; `join` returns `Err(())`; `sleep`/`park` are empty `{}`)
>   - `async.iz` (`AsyncExecutor::spawn` and `run` are empty `{}`)
>   - `chan.iz` (`Sender::send` is a no-op `Ok(())`; `Receiver::recv` always returns `Err(())`)
>   - `sync.iz` (`Mutex`/`RwLock` store null pointers)
>   - `atomic.iz` (ignores `Ordering`; performs plain non-atomic field reads/writes)
>   - `hash.iz` (`DefaultHasher::write` is empty `{}`; `finish` returns `0`)
>   - `bench.iz` (`Bencher::iter` is empty `{}`)
>   - `flow.iz` (`Flow::poll` unconditionally returns `true`; real cooperative concurrency uses IEP-007 `flow forge` / `tide` in the compiler + `ZoneScheduler` runtime)
>   - `crypt.iz`, `codec.iz`, `json.iz`, `env.iz`, `os.iz`, `path.iz`, `str.iz`, `mem.iz`, `ptr.iz`, `option.iz`, `result.iz`, `slice.iz` (bodyless API declarations)
>
> Do not import `library/std/` expecting live runtime execution; use `draw std/io`, `draw std/mem`, `draw std/math`, `draw std/fs`, or `draw std/tui` from [`std/`](../../std/README.md).
