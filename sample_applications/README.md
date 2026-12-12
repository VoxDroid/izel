# Izel 100 Genuine Sample Applications

All 100 programs in this directory are real, self-contained Izel programs that compile and execute cleanly under `izelc --run`. Every filename accurately reflects the algorithm, data structure, simulation, parser, numerical kernel, or language feature implemented inside—no placeholder wrappers or cosmetic templates.

## Running Any Sample

```bash
bash tools/ci/with_llvm_env.sh cargo run -p izel_driver -- sample_applications/001_sieve_of_eratosthenes.iz --run
```

Or run the entire 100-program suite:

```bash
for f in sample_applications/[0-9][0-9][0-9]_*.iz; do
  ./target/debug/izelc --run "$f" >/dev/null || echo "FAIL: $f"
done
```

## Catalog by Engineering Domain

### 01 · Number Theory & Combinatorics (`001`–`010`)
- `001_sieve_of_eratosthenes.iz` — Heap-allocated byte sieve (`std/mem`) computing primes up to 10,000, twin primes, and largest prime gap.
- `002_euclidean_gcd_lcm_bezout.iz` — Iterative GCD, LCM, Extended Euclidean algorithm (Bézout coefficients), and modular inverse check.
- `003_modular_exponentiation_fermat.iz` — Square-and-multiply modular exponentiation and Fermat base-2 primality vs. exact trial division across `2..2000`.
- `004_collatz_stopping_times.iz` — Collatz stopping-time and excursion analyzer across `1..5000`.
- `005_fibonacci_matrix_exponentiation.iz` — $O(\log n)$ 2×2 matrix exponentiation mod `10007` cross-checked against linear DP.
- `006_pascal_triangle_binomial_dp.iz` — Heap-allocated Pascal's triangle DP table computing binomial coefficients, Catalan numbers, and $2^n$ row-sum invariants.
- `007_integer_factorization_pollard.iz` — Pollard's rho cycle-finding factorizer and trial-division factorization with product reconstruction.
- `008_chinese_remainder_solver.iz` — Chinese Remainder Theorem solver with pairwise coprimality validation and congruence checks.
- `009_pythagorean_triples_generator.iz` — Euclid's formula generating all primitive Pythagorean triples with perimeter $\le 1000$.
- `010_continued_fraction_sqrt.iz` — Periodic continued-fraction expansion and 10th convergent of $\sqrt{S}$ compared against `std/math` `sqrt`.

### 02 · Sorting, Searching & Array Algorithms (`011`–`020`)
- `011_quicksort_lomuto_partition.iz` — Iterative stack-based Quicksort (Lomuto partition) over `std/mem` `i32` buffers.
- `012_mergesort_bottom_up.iz` — Bottom-up iterative Merge Sort with inversion counter and auxiliary scratch buffer.
- `013_heapsort_max_heap.iz` — In-place Floyd max-heapify and Heapsort with swap telemetry.
- `014_binary_search_bounds.iz` — `lower_bound`, `upper_bound`, and duplicate frequency queries on sorted arrays.
- `015_radix_sort_lsd_base16.iz` — 5-pass base-16 LSD Radix Sort using stable counting buckets.
- `016_quickselect_kth_smallest.iz` — Quickselect finding exact min, median, p75, and max without full sorting.
- `017_kadane_max_subarray.iz` — Kadane's linear and circular maximum subarray sum with exact window indices.
- `018_sliding_window_deque_max.iz` — $O(n)$ monotonic deque sliding-window maximum cross-checked against brute-force scan.
- `019_dutch_national_flag_partition.iz` — Single-pass Dijkstra 3-way partition with region invariant verification.
- `020_boyer_moore_majority_vote.iz` — $O(n)$ time / $O(1)$ space Boyer-Moore majority vote with strict-majority verification.

### 03 · Classic Data Structures (`021`–`030`)
- `021_dynamic_ring_buffer.iz` — Fixed-capacity circular FIFO ring buffer testing wrap-around, overflow rejection, and order preservation.
- `022_open_addressing_hash_table.iz` — Linear-probing hash table with tombstone deletion and probe counting.
- `023_disjoint_set_union_find.iz` — Union-Find with path compression and union by rank tracking connected components.
- `024_fenwick_binary_indexed_tree.iz` — Fenwick Tree (BIT) for $O(\log n)$ point updates and range sums cross-checked against naive sums.
- `025_segment_tree_range_min_max.iz` — Iterative Segment Tree supporting point updates and range minimum queries.
- `026_binary_min_heap_priority_queue.iz` — Binary min-heap priority queue validating monotonic extraction order.
- `027_lru_cache_doubly_linked.iz` — Arena-indexed doubly-linked LRU cache tracking hits, misses, and evictions.
- `028_bloom_filter_bitset.iz` — 256-bit Bloom filter with 3 independent hash functions measuring false positives and verifying 0 false negatives.
- `029_stack_expression_rpn_eval.iz` — Stack-based Reverse Polish Notation (RPN) bytecode evaluator with underflow detection.
- `030_trie_prefix_matcher.iz` — Arena-backed 26-way ASCII Trie supporting exact lookups and prefix frequency counts.

### 04 · Graph Algorithms & Network Optimization (`031`–`040`)
- `031_bfs_shortest_path_unweighted.iz` — Adjacency-matrix BFS shortest hop paths and parent-pointer reconstruction.
- `032_dfs_cycle_detection_toposort.iz` — Kahn's topological sort verifier and directed cycle detector.
- `033_dijkstra_shortest_path.iz` — Dijkstra's single-source shortest path on a weighted 7-node digraph.
- `034_bellman_ford_negative_weights.iz` — Bellman-Ford shortest path solver with negative edge weights and negative-cycle detection.
- `035_floyd_warshall_all_pairs.iz` — Floyd-Warshall $O(V^3)$ all-pairs shortest path matrix and graph diameter.
- `036_kruskal_minimum_spanning_tree.iz` — Kruskal's MST combining edge sorting and Union-Find.
- `037_prim_minimum_spanning_tree.iz` — Prim's MST cross-checked for exact weight parity (`39`) with Kruskal's MST.
- `038_bipartite_graph_two_coloring.iz` — BFS 2-coloring verifier separating bipartite graphs from odd-cycle graphs.
- `039_edmonds_karp_max_flow.iz` — Edmonds-Karp BFS augmenting-path maximum flow solver on the CLRS 6-node network.
- `040_astar_grid_pathfinder.iz` — A* grid pathfinder with Manhattan heuristic on a 10×10 obstacle maze.

### 05 · Dynamic Programming & Combinatorial Search (`041`–`050`)
- `041_knapsack_01_dp.iz` — 0/1 Knapsack DP with backtracking item reconstruction.
- `042_coin_change_min_ways.iz` — Unbounded coin-change DP computing both minimum coins and total distinct ways.
- `043_longest_increasing_subsequence.iz` — $O(n \log n)$ patience-sorting LIS cross-checked against $O(n^2)$ DP.
- `044_levenshtein_edit_distance.iz` — 2D DP Levenshtein edit distance over `std/io` byte strings.
- `045_longest_common_subsequence.iz` — 2D DP Longest Common Subsequence over DNA and text strings.
- `046_matrix_chain_multiplication.iz` — Interval DP optimizing 6-matrix chain scalar multiplications.
- `047_rod_cutting_revenue_dp.iz` — Bottom-up rod cutting DP with optimal cut reconstruction.
- `048_n_queens_backtracking.iz` — Bitmask-accelerated N-Queens backtracking solver for `N = 4, 6, 8, 9, 10`.
- `049_sudoku_backtracking_solver.iz` — 9×9 Sudoku backtracking solver with full row/column/3×3-box bitmask verification.
- `050_subset_sum_dp_witness.iz` — Subset-sum DP with exact witness subset reconstruction.

### 06 · Numerical Methods, Linear Algebra & `std/math` SIMD (`051`–`060`)
- `051_newton_raphson_root_finder.iz` — `f64` Newton-Raphson solver for Wallis's cubic and $\sqrt{2}$.
- `052_simpson_numerical_integration.iz` — Composite Simpson's 1/3 rule approximating $\pi$ and $\int_0^2 x^3\,dx$.
- `053_rk4_ode_harmonic_oscillator.iz` — 4th-order Runge-Kutta damped harmonic oscillator verifying monotonic energy decay.
- `054_gaussian_elimination_linear_solver.iz` — Gaussian elimination with partial pivoting solving a 4×4 `f64` linear system.
- `055_simd_dot_product_cosine.iz` — `std/math` `simd_dot_f64` dot product, L2 norms, and cosine similarity vs. scalar reference.
- `056_simd_fir_conv1d_filter.iz` — `std/math` `simd_conv1d4_f64` 4-tap FIR filter verified against scalar convolution.
- `057_matrix_multiply_transpose.iz` — Dense 8×8 matrix multiplication verifying $(AB)^T = B^T A^T$ across all 64 entries.
- `058_least_squares_linear_regression.iz` — Ordinary Least Squares `f64` linear regression computing slope, intercept, $R^2$, and RMSE.
- `059_bisection_secant_comparison.iz` — Iteration-count comparison of Bisection vs. Secant root-finding convergence.
- `060_monte_carlo_pi_xorshift.iz` — Deterministic Xorshift32 Monte Carlo $\pi$ estimation over 100,000 samples.

### 07 · Cryptography, Hashing, Checksums & Bit Manipulation (`061`–`070`)
- `061_crc32_ieee_checksum.iz` — Table-driven IEEE 802.3 CRC-32 (`0xEDB88320`) verified against standard vector `"123456789"` (`0xCBF43926`).
- `062_fnv1a_djb2_string_hasher.iz` — FNV-1a and DJB2 string hashers with 1-bit avalanche sensitivity check.
- `063_adler32_rolling_checksum.iz` — Adler-32 $O(1)$ rolling window checksum verified against full recomputation.
- `064_xor_stream_cipher_roundtrip.iz` — Xorshift keystream XOR cipher encrypt/decrypt round-trip verification.
- `065_base64_encoder_decoder.iz` — RFC 4648 Base64 encoder & decoder with `=` padding and lossless round-trip check.
- `066_run_length_encoding_codec.iz` — Run-Length Encoding (RLE) compressor & decompressor with compression ratio reporting.
- `067_hamming_7_4_ecc_codec.iz` — Hamming(7,4) ECC exhaustively verifying all 112 single-bit error corrections.
- `068_luhn_checksum_validator.iz` — Luhn mod-10 check-digit generator and single-digit/transposition error detector.
- `069_bitset_popcount_morton_zorder.iz` — Kernighan popcount, 16-bit reversal, and bijective 2D Morton Z-order curve encoding.
- `070_tea_block_cipher_roundtrip.iz` — 32-round Tiny Encryption Algorithm (TEA) 64-bit Feistel block cipher round-trip.

### 08 · Parsing, Compilers, Strings & State Machines (`071`–`080`)
- `071_kmp_substring_search.iz` — Knuth-Morris-Pratt (KMP) prefix-function failure table and overlapping substring matcher.
- `072_finite_automaton_int_lexer.iz` — Deterministic Finite Automaton (DFA) lexing identifiers, decimal integers, hex literals, and operators.
- `073_recursive_descent_expr_eval.iz` — Recursive-descent arithmetic expression parser handling precedence, unary minus, and parentheses.
- `074_bracket_balance_validator.iz` — Stack-based `()`, `[]`, `{}` delimiter validator reporting exact mismatch indices.
- `075_csv_field_tokenizer.iz` — State-machine CSV parser handling quoted fields with embedded commas and numeric aggregation.
- `076_json_token_scanner.iz` — Zero-allocation JSON lexical scanner counting strings, numbers, booleans, containers, and nesting depth.
- `077_brainfuck_tape_interpreter.iz` — Brainfuck tape virtual machine with precomputed bracket jump table.
- `078_semver_parser_comparator.iz` — Semantic Version (`MAJOR.MINOR.PATCH`) byte parser and precedence sorter.
- `079_ipv4_cidr_subnet_calculator.iz` — IPv4 dotted-quad parser and `/26` CIDR network/broadcast/host range calculator.
- `080_huffman_frequency_code_lengths.iz` — Greedy Huffman tree builder computing optimal prefix-code bit lengths vs. 8-bit ASCII.

### 09 · Simulations, Cellular Automata & Systems Modeling (`081`–`090`)
- `081_conway_game_of_life.iz` — Toroidal 16×16 Conway's Game of Life simulating a Glider + Blinker over 20 generations.
- `082_elementary_ca_rule110.iz` — 1D Elementary Cellular Automata comparing Wolfram Rule 110, Rule 30, and Rule 90.
- `083_elevator_scan_disk_scheduler.iz` — Disk seek scheduler comparing FCFS, SSTF, and SCAN (elevator) cylinder movement.
- `084_round_robin_cpu_scheduler.iz` — Preemptive Round-Robin CPU scheduler computing makespan, turnaround, and waiting times.
- `085_token_bucket_rate_limiter.iz` — Discrete-time token-bucket rate limiter tracking accepted vs. throttled burst traffic.
- `086_pid_controller_thermal_loop.iz` — `f64` PID feedback controller driving a first-order thermal plant from 20 °C to 80 °C.
- `087_markov_chain_stationary_dist.iz` — 3-state Markov chain power iteration converging to the stationary distribution.
- `088_sir_epidemic_compartment_model.iz` — Forward-Euler SIR compartment model verifying population conservation $S+I+R=N$.
- `089_bankers_deadlock_avoidance.iz` — Dijkstra's Banker's Algorithm computing a safe execution sequence across 5 processes × 3 resources.
- `090_buddy_memory_allocator_sim.iz` — Power-of-two Buddy Memory Allocator supporting split-on-alloc and full coalesce-on-free.

### 10 · Izel Core Features (`091`–`100`)
- `091_zone_arena_bump_allocator.iz` — Real `std/mem` `zone_new` / `zone_alloc` / `zone_reset` / `zone_free` across 5 arena reset epochs.
- `092_lexical_zone_scope_lifetimes.iz` — Nested lexical `zone` blocks verifying multi-stage computation against closed-form identity.
- `093_ewma_signal_band_classifier.iz` — Pure EWMA signal filter separated from threshold band telemetry emission.
- `094_exponential_backoff_retry_controller.iz` — Exponential-backoff retry controller with `eprintln` stderr fault auditing.
- `095_witness_nonzero_safe_division.iz` — Validated `@proof` checking `divisor != 0` before minting `Witness<NonZeroDivisor>`.
- `096_witness_sorted_array_certificate.iz` — Validated `@proof` verifying monotonic order before certifying `Witness<SortedArray>` for binary search.
- `097_witness_bounds_checked_slice.iz` — Validated `@proof` checking `0 <= idx < len` before minting `Witness<InBoundsIndex>`.
- `098_fs_roundtrip_hex_checksum.iz` — Real `std/fs` + `std/io` file write, append, read-back, hex dump, verification, and cleanup.
- `099_flow_tide_cooperative_tasks.iz` — IEP-007 `flow forge` + `tide` + `zone` cooperative task orchestration.
- `100_stage3_selfhost_crc_fib_verify.iz` — Stage-3 self-hosted compiler verification program (runs identically on `izelc --run` and Stage-3).
