# Izel Normative Specification Conformance Matrix (`v0.28.0` / `v1.0.0-rc1` Freeze)

This matrix maps every normative chapter and appendix of the Izel Language Specification (`docs/spec/`) to its executable conformance tests in the workspace test suite.

| Spec Chapter | Document | Normative Scope | Executable Conformance Tests | Status |
| :--- | :--- | :--- | :--- | :--- |
| **Ch. 01** | `docs/spec/01-lexical.md` | Comments (`//`, `/* */`), literals, operators, unterminated string rejection | `crates/izel_driver/tests/test_spec_conformance.rs::spec_01_lexical_comments_literals_and_operators`, `spec_01_lexical_rejects_unterminated_string`, `tests/tests/fuzz_stress_gate.rs` | **Verified** |
| **Ch. 02** | `docs/spec/02-syntax.md` | `forge`, `let`, `let ~`, `given`/`otherwise`, `while`, recursion, `give` | `crates/izel_driver/tests/test_spec_conformance.rs::spec_02_syntax_given_otherwise_while_and_recursion`, `tests/tests/compiler_pipeline.rs` | **Verified** |
| **Ch. 03** | `docs/spec/03-types.md` | Primitives, `form` structs, inference, strict type mismatch rejection | `crates/izel_driver/tests/test_spec_conformance.rs::spec_03_types_primitives_structs_and_inference`, `spec_03_types_rejects_type_mismatch` | **Verified** |
| **Ch. 04** | `docs/spec/04-effects.md` | Pure functions vs `!io` effect annotations under `--check-effects` | `crates/izel_driver/tests/test_spec_conformance.rs::spec_04_effects_pure_vs_io_annotated`, `tests/effects/` | **Verified** |
| **Ch. 05** | `docs/spec/05-memory.md` | Mutable bindings (`let ~`), lexical block scoping, ownership/borrow checking | `crates/izel_driver/tests/test_spec_conformance.rs::spec_05_memory_mutable_bindings_and_scoping`, `crates/izel_borrow` | **Verified** |
| **Ch. 06** | `docs/spec/06-witnesses.md` | Refinement witnesses, zero-cost erasure vs `--keep-witnesses` | `crates/izel_driver/tests/test_spec_conformance.rs::spec_06_witnesses_zero_cost_and_retained_modes`, `tests/witnesses/` | **Verified** |
| **Ch. 07** | `docs/spec/07-contracts.md` | `@requires` / `@ensures` contract verification under `--check-contracts` | `crates/izel_driver/tests/test_spec_conformance.rs::spec_07_contracts_requires_and_ensures`, `tests/contracts/` | **Verified** |
| **Ch. 08** | `docs/spec/08-zones.md` | Scoped `zone` arena blocks & region discipline | `crates/izel_driver/tests/test_spec_conformance.rs::spec_08_zones_scoped_arena_block`, `tests/zones/` | **Verified** |
| **Ch. 09** | `docs/spec/09-duality.md` | `ward` module grouping, `draw` imports, dual structural/nominal semantics | `crates/izel_driver/tests/test_spec_conformance.rs::spec_09_duality_wards_and_std_modules` | **Verified** |
| **Appendix A–C** | `docs/spec/appendix-{a-grammar,b-keywords,c-stdlib}.md` | Frozen grammar, keyword table, and 31 standard library modules | `crates/izel_driver/tests/test_spec_conformance.rs::spec_appendix_c_stdlib_core_modules_compile_and_run`, `crates/izel_driver/tests/test_differential_opt.rs` | **Verified** |

## Verification Command

```bash
cargo test -p izel_driver --test test_spec_conformance
cargo test -p izel_integration_tests --test fuzz_stress_gate
cargo test -p izel_driver --test test_differential_opt
```
