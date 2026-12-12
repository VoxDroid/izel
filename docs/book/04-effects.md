# Algebraic Effects and Lexical Handlers

Izel treats side effects as first-class components of a function's type signature. Instead of hiding I/O, logging, randomness, or state behind global singletons or deeply nested monad transformers, functions declare the capabilities they require using **effect rows**.

## Declaring and Performing Effects

An `effect` defines a named set of operations. A `forge` function lists its required effects after `!` in its return signature and invokes them with `perform`:

```iz
draw std/io

effect Logger {
    forge log(msg: str)
}

forge compute_total(a: i32, b: i32) -> i32 ! Logger {
    perform Logger::log("computing sum")
    give a + b
}
```

If a function omits `! ...`, it is **pure** with respect to user-defined effects.

## Discharging Effects with `handle`

Callers provide concrete behavior for an effect using a lexical `handle ... with { ... }` block. Once handled, the effect is removed from the enclosing function's effect row:

```iz
forge main() -> int {
    let result = handle compute_total(19, 23) with {
        Logger::log(msg) => println(msg)
    }
    println_int(result)
    give 0
}
```

## Effect Composition and Testing

Multiple effects compose in a single row using `+`:

```iz
forge sync_metrics(id: i32) -> i32 ! Clock + Logger + Net
```

Because handlers are lexically scoped, you can swap production I/O handlers for deterministic in-memory test handlers without changing a single line of business logic:

| Scenario | Production Handler | Test Handler |
| :--- | :--- | :--- |
| `Clock::now_ms` | Reads monotonic OS clock | Returns fixed timestamp `1700000000` |
| `Logger::log` | Writes structured stderr | Appends to an in-memory buffer |
| `Net::fetch` | Performs socket request | Returns deterministic fixture payload |

See `examples/effects_valid.iz` for a full compiler-verified fixture.
