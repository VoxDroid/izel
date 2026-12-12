# Zone Memory Arenas

Izel introduces lexical **zones** (`zone <name> { ... }`) to give systems programs deterministic, O(1) bulk memory reclamation for phase-oriented workloads such as request handling, frame telemetry, AST passes, and batch simulations.

## Scoped Arena Execution

Every `zone` block emits explicit `_iz_zone_enter` and `_iz_zone_exit` lifecycle hooks in LLVM IR. Temporary `shape` allocations created inside the zone live only for the duration of the block, while scalar summaries or explicitly transferred results escape cleanly to the enclosing scope:

```iz
draw std/io

shape FrameMetric {
    samples: i32,
    total_ms: i32,
}

forge average_ms(m: FrameMetric) -> i32 {
    given m.samples <= 0 {
        give 0
    }
    give m.total_ms / m.samples
}

forge main() -> int {
    let ~summary = 0
    zone telemetry_arena {
        let m1 = FrameMetric { samples: 4, total_ms: 64 }
        let m2 = FrameMetric { samples: 5, total_ms: 125 }
        summary = average_ms(m1) + average_ms(m2)
    }
    println_int(summary)
    give 0
}
```

Running `izelc examples/advanced_zone_arena.iz --run` prints `41` and cleanly exits the `telemetry_arena` zone before returning.

## Best Practices & Static Linting

- **Keep zones focused on bounded phases**: One zone per request, compiler pass, or simulation tick makes peak memory predictable.
- **Avoid empty zones**: `izel_lint`'s `EmptyZoneLint` warns whenever a `zone` block contains no statements or trailing expression.
- **Combine zones with `ward` modules**: Encapsulate domain `shape` types inside a `ward` and allocate transient instances inside caller-controlled zones.
