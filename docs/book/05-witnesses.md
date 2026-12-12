# Proof-Carrying Witnesses

**Proof-carrying witnesses** allow Izel programs to verify an invariant once, mint an unforgeable compile-time token `Witness<T>`, and pass that token to downstream functions that depend on the invariant — with **zero runtime cost**.

## Why Witnesses?

In conventional languages, defensive checks are duplicated across layers (`if denom == 0`, `if !is_calibrated`, `if slice.is_empty()`). With Izel witnesses:

1. A marker `shape` names the property (for example, `PositiveBounds` or `CalibratedInput`).
2. Only functions annotated with `@proof` can construct `Witness<T>::new()`.
3. Downstream `forge` functions accept `_w: Witness<T>` in their parameter list, making it a compile-time error to call them without first producing the proof.

## Multi-Witness Pipeline Example

The following runnable program (`examples/advanced_witness_pipeline.iz`) proves two independent invariants and passes both tokens into a verified calculation:

```iz
draw std/io

shape PositiveBounds {}
shape CalibratedInput {}

@proof forge prove_positive() -> Witness<PositiveBounds> {
    Witness::<PositiveBounds>::new()
}

@proof forge prove_calibrated() -> Witness<CalibratedInput> {
    Witness::<CalibratedInput>::new()
}

forge compute_scaled_ratio(
    numerator: i32,
    denominator: i32,
    _pos: Witness<PositiveBounds>,
    _cal: Witness<CalibratedInput>,
) -> i32 {
    give (numerator * 100) / denominator
}

forge main() -> int {
    let pos_w = prove_positive()
    let cal_w = prove_calibrated()
    let ratio = compute_scaled_ratio(84, 12, pos_w, cal_w)
    println_int(ratio)
    give 0
}
```

## Zero-Cost Codegen Erasure

During LLVM 17 lowering (`izel_codegen`), witness tokens carry no heap data or runtime tag overhead. The type checker enforces every proof boundary statically, while the generated native machine code executes only the arithmetic and control flow of the underlying algorithm.
