# Low and mixed numerical precision in CFR / game solving, and precision schedules (for Theta)

Scope: 8/16-bit storage, mixed precision, stochastic rounding (SR), compensated summation and "rising precision"
schedules, judged against Theta's rule that the final accuracy target is unchanged. Researched 2026-12-21. Local
sources were read in the read-only vendor clones under ~/Code/theta/vendor (postflop-solver at commit 9d1509f, 2023-10-01;
GTOpen at commit 24a4c37, 2026-12-17) and in Theta's own results. Theta's state for reference (its own results, not
outside sources): 16-bit rows (i16 regrets rounded to nearest; u16 strategy sums with unbiased SR from a
deterministic hash dither) follow f32 iteration for iteration to 0.05 % of the pot and end at 0.0092 % (turn, 800 it)
and 0.0146 % (flop, 600 it), against f32's 0.0190 % and 0.0140 %. Rounding the sums to nearest stalled at 0.058 % and
0.073 %. SR costs +10-15 % per iteration (~/Code/theta/results/sr16_default_2026-12-20/README.md). Compact storage
keeps river regrets in 8 bits (4-bit exponent and 4-bit mantissa, a scale per decision, SR). It needs about the same
iterations as low_memory on a Ks7d2c turn and ~15 % more on a one-size flop (~/Code/theta/docs/USAGE.md "Compact
storage").

## 1. Published uses of reduced precision in CFR / regret minimization, and measured effects

### Takeaway
The only concrete published practice is in open-source poker solvers: postflop-solver (2023) and GTOpen (2026) store
16-bit integers with one f32 scale per node. GTOpen measured that nearest rounding stalls DCFR and switched to
reproducible stochastic rounding. That is the same failure and the same fix Theta found. I found no academic paper on
quantized regrets or strategy sums, no 8-bit precedent, and no precision schedule in any game solver. Theta's 8-bit
compact river and SR-16 default are ahead of the published state.

### Cited Findings
- **postflop-solver (b-inary, last commit 2023-10-01).** Docs: "32-bit floating-point numbers are used in most places.
  When calculating summations, temporary values use 64-bit floating-point numbers. There is also a compression option
  where each game node stores the values by 16-bit integers with a single 32-bit floating-point scaling factor"
  (`vendor/postflop-solver/src/lib.rs` lines 21-24).
  - Encoding (`src/utility.rs` `encode_signed_slice`, `encode_unsigned_slice`): regrets go to i16 scaled by the slice's
    max |x| and are rounded to nearest (`.round()`). Strategy sums go to u16 with `+0.49999997`, which is also
    round-to-nearest. There is no stochastic rounding.
  - Counterfactual values are compressed too (`cfvalues_compressed`, `cfvalues_ip_compressed`,
    `cfvalues_chance_compressed` in `src/interface.rs`).
  - Each DCFR update decodes, applies the discount (`alpha_t`, `beta_t`, `gamma_t` times scale / i16::MAX or u16::MAX)
    and re-encodes the row with a fresh scale (`src/solver.rs` lines 255-299).
  - I found no measured convergence effect in the repository. — [postflop-solver source, local clone](https://github.com/b-inary/postflop-solver)
- **GTOpen (MatthewPDingle, 2026).**
  - Its "compressed arenas (16-bit)" hold i16 regrets and u16 strategy sums, quantized per node against the node's max
    magnitude: "half the memory of f32, and faster on big trees because CFR is memory-bandwidth bound … this is not a
    universal error bound for every game. CPU updates use reproducible stochastic rounding to retain small changes"
    (`vendor/GTOpen/docs/technical_reference.md`).
  - The CUDA path uses f32 working arenas in VRAM: compressed arenas are decoded on upload and re-encoded on sync. — [GTOpen](https://github.com/MatthewPDingle/GTOpen)
- **GTOpen, measured effect of nearest rounding (2026).**
  - `docs/postflop_convergence.md` (GitHub issue #1): on a deep-SPR AdAc9h game, compressed DCFR sat near 3.5 % of the
    pot.
  - Cause given: "Repeated nearest rounding can discard a small regret or strategy-sum update on every iteration."
  - Fix: CPU compressed updates now use "reproducible stochastic rounding: the lower and upper integer are selected
    according to the fractional part. The threshold depends on node, iteration and arena, with one shared threshold
    per block so hand permutations and equal values are treated consistently. Quantization extrema remain exact."
  - Result with both fixes (SR plus a separate zero-opponent-reach averaging bug): 3.542 % → 0.683 % at iteration 200,
    and 0.494 % at iteration 240. Arenas unchanged at 773.6 MB. The two fixes were not measured separately.
  - Implementation (`crates/solver/src/store.rs` `quantize_i16_unbiased`, `quantize_u16_unbiased`): a splitmix64
    counter hash gives one 24-bit uniform per block, `floor + (u < frac)`, and the block max is pinned to exactly ±32767
    or 65535.
  - Save/load and GPU-transfer encoders keep deterministic round-ties-even. — [GTOpen source, local clone](https://github.com/MatthewPDingle/GTOpen)
  - Note the contrast with Theta: GTOpen rounds **both** regrets and sums stochastically, with one shared dither value
    per block. Theta rounds only the sums, with a per-entry dither. Theta measured that rounding regrets too "gives
    nothing more and costs time" (sr16 README).
- **Kim, "GPU-Accelerated Counterfactual Regret Minimization" (arXiv 2408.14778, 2024, v5 Dec 2024).** CFR as
  dense/sparse matrix operations in CuPy, supporting "both 64-bit and 32-bit floating-point data types".
  - Only f32 results are reported, as "generally faster"; f32 saves "both memory and runtime … (by roughly a factor of
    2)".
  - The CPU baseline uses 64-bit floats.
  - Exploitability was computed "purely for the sanity testing" with the 64-bit GPU version. No accuracy comparison
    between f32 and f64 is reported. — [arXiv 2408.14778v5](https://arxiv.org/html/2408.14778v5)
- **Academic search result.** A search for quantized or low-precision regret storage in CFR found only work on memory
  structure: lower bounds on memory per infostate, CFR+ dropping the average strategy (last iterate), and Deep CFR's
  reservoir buffers. I found no paper on numeric precision of regrets. — [Lisý, Davis, Bowling 2016](https://poker.cs.ualberta.ca/publications/lisy_davis_bowling_aaai16.pdf), [Deep CFR 2019](https://proceedings.mlr.press/v97/brown19b/brown19b.pdf), [Revisiting game representations 2021](https://arxiv.org/pdf/2112.10890)
- **Stochastic regret minimization: the theory that SR rides on.** Farina, Kroer and Sandholm (ICML 2020) give a
  framework where "any regret-minimization algorithm" can be combined with "any gradient estimator". MCCFR is the
  special case. Unbiased noisy feedback keeps regret sublinear in expectation and high probability. — [Farina, Kroer, Sandholm 2020](https://proceedings.mlr.press/v119/farina20a.html), [arXiv 2002.08493](https://arxiv.org/abs/2002.08493v1)

### Inferences
- Theta's two findings match GTOpen's issue #1 independently: nearest-rounded 16-bit sums stall, and unbiased SR
  removes the floor. Two solvers seeing the same thing makes it a robust result, not a quirk of Theta.
- postflop-solver's compression rounds everything to nearest. Its accuracy in long solves should therefore have the
  same floor Theta measured (0.06-0.07 % of the pot on Theta's spots). This is inferred from Theta's identical scheme;
  it is not measured on postflop-solver.
- Unbiased SR turns quantization into zero-mean, mean-independent noise (section 2). That puts SR-quantized CFR inside
  the stochastic regret minimization theory of MCCFR and Farina et al. 2020: convergence of the average is kept, and a
  variance term is added.
  - Nearest rounding gives a **biased**, state-dependent error. No regret bound covers it, which matches the stall.
  - So SR is required wherever a sum accumulates many small increments. It is optional where the value is recomputed
    or dominated by large terms.
- GTOpen's one-uniform-per-block dither keeps suit-isomorphism symmetry. Theta's per-entry hash dither is decorrelated
  across hands; GTOpen's is perfectly correlated within a block. Per-entry is lower variance for the average.
  GTOpen's choice is needed only if exact permutation symmetry matters. Theta should confirm its isomorphism handling
  does not need it.

### Gaps
- Cepheus (Bowling, Burch, Johanson, Tammelin, Science 2015) is widely reported to have stored CFR+ regrets and
  averages compressed, in fixed point with streaming compression. I could not fetch the paper or supplement (403 or
  redirects), so the format and any measured effect are unverified here. — [Science 2015 / CACM 2017 listing](https://cacm.acm.org/research/heads-up-limit-holdem-poker-is-solved)
- I found no published numbers for PioSOLVER's or GTO Wizard's internal precision.
- I found no game-solving paper with an 8-bit or sub-byte regret format.

## 2. Stochastic rounding: theory, practice, stagnation, and discounted averages

### Takeaway
SR is unbiased, and its errors are mean-independent with zero mean. Sums therefore grow error like √n·u (with high
probability) rather than n·u, and SR provably avoids stagnation, where nearest rounding loses addends below half an
ulp of the running sum. In ML, 16-bit training with SR matches 32-bit where nearest rounding fails. The alternative
that works as well is Kahan/compensated accumulation, at 2× the memory of the accumulator. Limited-random-bit SR is
slightly biased: the dither needs enough bits.

### Cited Findings
- **Connolly, Higham, Mary**, "Stochastic Rounding and its Probabilistic Backward Error Analysis" (MIMS preprint 2020;
  published in SIAM J. Sci. Comput. 2021 per the request, a venue I did not re-verify).
  - SR errors are "mean-independent with zero mean".
  - Backward error for many linear-algebra computations is bounded by a multiple of √n·u with high probability, to first
    order, against n·u worst case for nearest rounding.
  - Under round-to-nearest "a small addend can be entirely lost when it is tiny relative to the running sum
    (stagnation)", and SR avoids it. — [MIMS eprint 2763](https://eprints.maths.manchester.ac.uk/2763), [author PDF](https://www-pequan.lip6.fr/~tmary/doc/StochRound.pdf)
- **Croci, Fasi, Higham, Mary, Mikaitis**, "Stochastic rounding: implementation, error analysis and applications",
  Royal Society Open Science 9(3):211631 (2022). A survey of SR from 1949 to 2022: hardware and software
  implementation, the √n·u inner-product bound vs n·u for nearest rounding, and applications in ML and ODE/PDE
  solvers. — [RSOS survey PDF](https://www-pequan.lip6.fr/~tmary/doc/surveySR.pdf), [DOAJ](https://doaj.org/article/69cd291e7429497cae351f98feedc4bf)
- **El Arar, Fasi, Filip, Mikaitis**, "Probabilistic error analysis of limited-precision stochastic rounding"
  (arXiv 2408.03069, 2024; v3 2025). Practical SR with r random bits "is biased", the bias is a function of r, and "as
  r approaches infinity … the bias disappears". — [arXiv 2408.03069](https://arxiv.org/abs/2408.03069)
- **Gupta, Agrawal, Gopalakrishnan, Narayanan**, "Deep Learning with Limited Numerical Precision", ICML 2015. 16-bit
  fixed-point training with SR reaches "nearly the same performance" as f32 on MNIST and CIFAR-10. With nearest
  rounding, training at that precision fails. — [PMLR v37](https://proceedings.mlr.press/v37/gupta15.html)
- **Zamirai, Zhang, Aberger, De Sa**, "Revisiting BFloat16 Training" (arXiv 2010.06192, 2020/2021).
  - Pure 16-bit-FPU training loses accuracy because nearest rounding cancels small weight updates.
  - Fix with SR **or** Kahan summation on the weight update: up to +7 % absolute validation accuracy, landing at
    -0.1 % to +0.2 % of 32-bit across seven applications.
  - Kahan needs 2× weight memory and gives slightly higher accuracy than SR. — [arXiv 2010.06192](https://arxiv.org/abs/2010.06192)
- **Ozkara, Yu, Park**, "Stochastic Rounding for LLM Training: Theory and Practice" (AISTATS 2025). Convergence and
  implicit-regularization analysis for Adam with SR. BF16 + SR "outperforms (BF16, FP32) mixed precision", with up to
  1.54× throughput and ~30 % less memory, at up to 6.7B parameters. — [arXiv 2502.20566](https://arxiv.org/abs/2502.20566)
- **GTOpen's dither** uses 24 random bits (`(bits >> 40) as f32 * 2^-24`) and compares against the fractional part in
  f32 (`store.rs` `rounding_uniform`). — [GTOpen](https://github.com/MatthewPDingle/GTOpen)

### Inferences (interaction with discounted averages: Theta-specific reasoning, not from a source)
- Under DCFR's strategy average, iteration t's contribution weight grows like t^γ (γ = 2 in Theta, GTOpen and
  postflop-solver; [DCFR, Brown & Sandholm 2019](https://arxiv.org/abs/1809.04040)). The new increment is about
  (γ+1)/t of the accumulated row. With u16 and a per-row max scale, one step is 1/65535 of the row max. So once
  (γ+1)/t × (action probability) × reach falls below ~1.5e-5 of the row's largest entry, nearest rounding drops the
  update every time.
  - This hits low-frequency actions and low-reach hands first, and it gets worse as t grows.
  - That is exactly a stall that appears after a few hundred iterations: 500 it on Theta's turn, 400 on its flop.
- Under SR each such update survives in expectation. The added variance per entry and iteration is at most δ²/4
  (δ = one step). In a t^γ-weighted average this noise is averaged over the effective window, so the error in the
  average strategy falls roughly like δ/√(t/(γ+1)) relative to the row scale. It is small against a 0.01 % of the pot
  target, consistent with SR-16 tracking f32.
- Regrets behave differently.
  - DCFR's regret discounts shrink negative regrets (β = 0 halves them) and keep positive regrets near full weight.
    Each iteration's instantaneous regret is O(row max), not tiny against it, so nearest rounding loses little.
    This is consistent with Theta's measurement that SR on regrets adds nothing at 16 bits.
  - At 8 bits (compact, 4 mantissa bits) the step is 1/16 relative, so updates become comparable to the step. SR is
    then essential, which is why compact rounds stochastically.
- **Last-iterate modes** (`low_memory`, compact) have no averaging to absorb SR noise. The noise enters the current
  strategy directly through regret matching. That plausibly explains compact's ~15 % more iterations on a flop and the
  spikes the spike guard catches.
  - A cheap mitigation from the literature: make the dither correlated across iterations so its errors cancel over time
    (blue-noise or "Kahan-like" error feedback, i.e. keep the rounding residual). That is error feedback, the 1-bit
    SGD / EF-SGD idea. Compensated storage of the residual costs memory, which defeats 8 bits.
- Theta's hash dither should carry ≥ 16-24 effective random bits per entry (El Arar et al. 2024). With few bits, the
  bias at small fractional parts reintroduces a mild stagnation. Worth a one-line check of how many bits `dither`
  produces.

### Gaps
- I found no paper analysing SR inside regret matching, CFR+ or DCFR specifically, nor one analysing SR with
  exponentially or polynomially discounted accumulators. The discounted-average reasoning above is derivation, not
  citation.

## 3. Precision schedules ("rising precision") in iterative solvers and ML: do they transfer?

### Takeaway
The literature supports rising precision under one condition: the error from low precision (bias especially) must
shrink at least as fast as the method's own convergence rate. Iterative refinement, inexact gradient methods and
dynamic-precision SGD all state versions of this. For DCFR the condition is unusually easy to meet: early iterations
get vanishing weight in the final average (t^γ weighting) and in the regrets (discounting). An 8-bit phase in the
first part of a solve should cost almost no final accuracy.

Theta's own data says the end-phase upgrade to 32 is unnecessary for storage: SR-16 already matches f32 down to about
0.01 % of the pot. The only part with real upside is "8 early → 16". Its gain is limited to memory traffic in the
early iterations, which is a minority of solve time when the target is tight. Worth one experiment; not a priority
above GPU or algorithm work.

### Cited Findings
- **Higham & Mary**, "Mixed precision algorithms in numerical linear algebra", Acta Numerica 31 (2022) 347-414. The
  central idea is iterative refinement: do the expensive work (factorization) in low precision and compute residuals
  and updates in higher precision. The final accuracy is set by the residual and working precisions, not the
  factorization precision, provided the problem's condition number is small enough for the low precision.
  Later work in the line: five-precision GMRES-IR (SIMAX 2024). — [Acta Numerica PDF](https://www.cambridge.org/core/services/aop-cambridge-core/content/view/43CA701BA29251B5790C653E66F46197/S0962492922000022a.pdf/mixed-precision-algorithms-in-numerical-linear-algebra.pdf), [MIMS eprint](https://eprints.maths.manchester.ac.uk/2841/)
- **Schmidt, Le Roux, Bach**, "Convergence Rates of Inexact Proximal-Gradient Methods", NIPS 2011. The basic and
  accelerated methods "achieve the same convergence rate as in the error-free case, provided that the errors decrease
  at appropriate rates". Gradient-error sequences must be summable at the right order. — [arXiv 1109.2415](https://arxiv.org/pdf/1109.2415.pdf)
- **MLWeaving** (Wang et al., arXiv 1903.03404, 2019).
  - For SGD to keep its O(1/√K) rate, "the bias introduced by the low precision representation [must decrease] faster
    than O(1/K)".
  - Their schedule starts at 2 bits and adds a bit per epoch, which halves the bias each time.
  - The authors call it "far from optimal". — [arXiv 1903.03404](https://arxiv.org/pdf/1903.03404)
- **Dynamic precision scaling** (arXiv 1801.08621, 2018). A fixed 13-bit format fails to converge, but 13 bits "are
  sufficient early in the training process" when precision is raised as quantization error demands. Empirical. — [arXiv 1801.08621](https://arxiv.org/pdf/1801.08621)
- **Cyclic Precision Training** (Fu et al., ICLR 2021). Precision cycles between two bounds found by a short "precision
  range test", which is cheap. The paper argues low precision acts like a high learning rate (exploration) and high
  precision aids convergence. Empirical; no proof. — [arXiv 2101.09868](https://arxiv.org/abs/2101.09868)
- **DCFR** (Brown & Sandholm, AAAI 2019). Positive regrets are discounted by t^α/(t^α+1) and negative ones by
  t^β/(t^β+1). The average strategy weights iteration t by (t/(t+1))^γ cumulatively, i.e. contributions ∝ t^γ. Early
  iterations therefore have vanishing influence. — [arXiv 1809.04040](https://arxiv.org/abs/1809.04040)
- **Farina, Kroer, Sandholm 2020**: unbiased noisy feedback keeps no-regret guarantees (section 1). — [PMLR v119](https://proceedings.mlr.press/v119/farina20a.html)

### Inferences (transfer to Theta)
- **How little early iterations count.** With γ = 2, the share of the final average carried by the first fraction f of
  T iterations is about f³. An 8-bit phase covering the first 20 % of iterations contributes ~0.8 % of the average
  weight; the first 10 % contributes ~0.1 %.
  - Regrets: DCFR's positive-regret discount at α = 1.5 decays early mass only slowly (factor t^1.5/(t^1.5+1) per
    iteration). The 8-bit regret *state* is handed over at the switch, though, and later iterations then correct it.
  - This is a warm start from a slightly noisier state. CFR-family warm starts are well established (Brown & Sandholm
    strategy-based warm starting, 2016; not fetched here).
  - **Condition for the same final accuracy:** after the switch, the 16-bit-SR phase must run long enough to wash out
    the handed-over regret error. Theta's compact data (the same iterations on a turn, +15 % on a flop, when 8-bit is
    used *throughout*) suggests the wash-out is short.
- **Where the time goes.** To a 0.05 % target, Theta's 16-bit turn needs ~300 iterations. If 8-bit is good until about
  1 % of the pot (an assumption to measure), that is perhaps the first 50-80 iterations, i.e. 15-25 % of iterations.
  - Per-iteration saving from 8-bit vs 16-bit rows: up to ~2× on the row bytes, less after the decode and encode cost
    (compact already reports higher cost per iteration than f32 low_memory).
  - Realistic end-to-end gain: about 0-10 % of solve time on memory-bound trees, possibly negative on cache-resident
    trees.
  - The memory *capacity* win does not exist unless the arena is reallocated at the switch. A tree that only fits in
    8-bit cannot later become 16-bit.
- **Switch rule.** Use the measured format floor rather than an iteration count, as dynamic precision scaling and CPT's
  range test do.
  - Switch when the checked exploitability stops improving at a rate consistent with the format, or when it gets
    within a factor of ~3 of a known floor for that format.
  - Theta already computes the convergence state (`Monitor`, plateau detection in the spike guard), so the trigger
    exists.
- **32-bit at the end: not supported by Theta's data for storage.** SR-16 reaches 0.0092 % (turn) and 0.0146 % (flop),
  equal to or better than f32. A 16 → 32 step only pays if targets go below ~0.01 % of the pot, which is rarely
  meaningful for players.
  - The place where higher precision demonstrably matters is the *accumulation* of values (showdown sums, CFV sums),
    not storage. Section 4 covers it.
- **Accuracy risk.** Low, if the switch is driven by measured exploitability and the reported accuracy is always
  measured on the final 16-bit state, as Theta already does. The main risk is last-iterate modes: an 8-bit phase adds
  spike-prone noise, though spikes before the switch are harmless.

### Gaps
- I found no published precision schedule for CFR or any game solver, and no theorem on rising precision for regret
  matching. The f³ weight argument and the wash-out claim are my derivations and need a Theta measurement: 8 → 16
  switch at 1 % / 0.5 % / 0.3 % of the pot vs 16-bit throughout, on the sr16 spots, with exploitability per iteration
  and wall time under the bench lock.

## 4. Compensated / double-float summation on GPUs, and accuracy issues in GPU game solvers

### Takeaway
On GPUs a pair of f32 values ("float-float" or "double-float", built from Knuth's TwoSum) gives ~14 decimal digits at
f32 throughput. It is the standard substitute where fp64 is slow (NVIDIA consumer parts) or absent (Apple GPUs have no
fp64 in Metal). Each compensated add costs about 6 flops for TwoSum, or 3 for Fast2Sum when the magnitudes are
ordered. The compiler must not use fast math (reassociation removes the compensation), so Theta's Metal kernels need
`mathMode = .safe` or a per-function pragma.

Published GPU CFR work runs in f32 and does not check its accuracy against f64. GTOpen runs its CUDA arenas in f32.
Theta's finding that f32 showdown sums steer some spots to a different near-equilibrium is therefore not contradicted
by anything published; it simply has not been looked at.

### Cited Findings
- **NVIDIA libcudacxx `fpmp`** ("arithmetic on pairs of floats", 2025-26 docs). GPUs have much more FP32 than FP64
  throughput, so a float pair can be "more precise than a float and faster than native double". — [NVIDIA CCCL fpmp](https://nvidia.github.io/cccl/unstable/libcudacxx/extended_api/fp/fpmp.html)
- **NVIDIA CCCL blog.** Float-float gave a 26 % speedup over native FP64 on Black-Scholes, with math functions kept in
  double. — [NVIDIA developer blog](https://developer.nvidia.com/blog/flexible-floating-point-precision-and-analysis-in-cccl/)
- **NVIDIA cuEST scalar emulation docs.** Float-float gives about 14 decimal digits vs about 16 for double, and runs at
  FP32 throughput. The code path is more complex, with 2-3× slower cold JIT. — [cuEST docs](https://docs.nvidia.com/cuda/cuest/scalar_emulation.html)
- **Da Graça & Defour**, "Implementation of float-float operators on graphics hardware" (2006). A 44-bit emulated
  format on GPUs. The original GPU double-float study. — [arXiv cs/0603115](https://ar5iv.labs.arxiv.org/html/cs/0603115)
- **TwoSum** is a 6-operation error-free transformation (Møller 1965, Knuth). It is the building block of double-float
  addition. — [Zimmermann lecture notes](https://members.loria.fr/PZimmermann/talks/module3.pdf)
- **Apple Metal.**
  - No native double precision on Apple GPUs. A developer thread on emulating FP64 suggests 32-bit integer tricks
    rather than double-single, because 64-bit integers are slow on Apple silicon. Community evidence, not Apple
    documentation. — [Apple Developer Forums 718737](https://developer.apple.com/forums/thread/718737)
  - Apple (Maxfield, 2022, W3C GPU list): FP64 would be an optional WebGPU extension that Metal implementations might
    not offer. — [W3C public-gpu 2022](https://lists.w3.org/Archives/Public/public-gpu/2022Apr/0006.html)
- **Metal math mode.** `fastMathEnabled = true` sets `mathMode = .fast`; `false` maps to safe mode. `mathMode`
  supersedes `fastMathEnabled`. A forum post says safe mode requires correctly rounded FP32 operations. One thread
  reports the documented default for fastMathEnabled was YES. A per-shader `#pragma METAL fp math_mode(...)` exists
  (used by Dawn). — [Apple MTLCompileOptions.mathMode](https://developer.apple.com/documentation/metal/mtlcompileoptions/mathmode.md), [Apple forum 118472](https://developer.apple.com/forums/thread/118472), [Dawn commit](https://dawn.googlesource.com/dawn/+/58c1c685a8dab745a8c22d231b7b1cd68bfc977a%5E%21)
- **postflop-solver.** CPU summations use f64 temporaries (lib.rs, quoted in section 1). This is the CPU convention
  Theta also follows. — [postflop-solver](https://github.com/b-inary/postflop-solver)
- **GTOpen CUDA.** f32 working arenas. Its accuracy validation compares the CPU and GPU paths through exploitability
  and stopping iterations on fixtures ("matched full compressed state, exploitability and stopping iterations on all
  three fixtures", `research/postflop-gpu-20261016/experiments.md`, D011). — [GTOpen](https://github.com/MatthewPDingle/GTOpen)
- **Kim 2024** GPU CFR reports f32 only and does not compare accuracy (section 1). — [arXiv 2408.14778v5](https://arxiv.org/html/2408.14778v5)

### Inferences
- **Why f32 showdown sums move the answer.** A showdown sweep sums reach-weighted values over ~1,000 hands with
  prefix-sum style accumulation. The worst-case relative error under nearest rounding grows like n·u ≈ 1e3 × 6e-8 ≈
  6e-5, or √n·u typically. Card-removal corrections subtract large near-equal sums, which is catastrophic cancellation.
  - An error of ~1e-5-1e-4 of the pot in a counterfactual value is enough to flip a near-indifferent hand's regret
    sign repeatedly.
  - The equilibrium set is not a single point in many spots. A consistent bias then selects a *different*
    near-equilibrium rather than failing to converge, which is exactly what Theta saw.
- **Options, in rising cost.**
  - (a) Pairwise or blocked summation in f32 (error O(log n·u)). Nearly free in a parallel reduction, but prefix sums
    are sequential by nature.
  - (b) Kahan or Fast2Sum compensation on the running prefix: ~3-4 extra flops per add, plus one register.
  - (c) Full TwoSum double-float: 6 flops per add for the error term, plus a normalization.
  - (d) Exact integer fixed-point accumulation: order-independent and deterministic, but 64-bit integers are slow on
    Apple GPUs.
  - Showdown evaluation is a small fraction of GPU memory traffic and is compute-light, so (b) or (c) should cost a few
    percent of kernel time. That is plausible at FP32 rates, but not measured in any source for Apple GPUs; Theta
    should A/B it.
- **Required with (b) and (c):** compile those kernels with safe math, or the compiler may reassociate `(a+b)-a-b` to
  0. Add a unit test that fails if the compensation term is always zero (for example, summing 1e8 ones plus small
  terms).
- Theta's chosen fix (double-float TwoSum accumulators) is the standard, literature-backed approach and keeps f32
  storage. The cheaper Kahan/Fast2Sum variant is worth trying first if a magnitude ordering can be guaranteed (running
  sum ≥ addend). Otherwise TwoSum.

### Gaps
- I found no published per-operation cost of TwoSum or float-float on Apple M-series GPUs, and no published case of a
  GPU poker solver diverging from its CPU twin because of f32 summation. Theta's own measurement is the evidence.
- I could not confirm Apple silicon's current default math mode from Apple's docs. Older docs report fast math as the
  default, so treat fast as the default and set safe explicitly.

---

**Judgement for Theta (synthesis of the sections above, ranked by value per effort):**
1. Keep SR-16 sums and nearest-rounded regrets as the default. Two solvers (Theta, GTOpen) and the ML literature agree.
   Check the dither's effective random bits (≥ 16-24).
2. Fix GPU showdown accumulation with compensated sums, as planned. Test against the CPU f64 path, with Metal safe math
   pinned. Try Fast2Sum or Kahan before full TwoSum if the ordering holds.
3. Rising precision: test only "8-bit (compact-style SR rows) until ~1 % of the pot → 16-bit SR", triggered by
   measured exploitability. DCFR's t³ weighting makes the final-accuracy risk small, but the expected wall-time gain is
   modest (≤ ~10 % on memory-bound trees) and comes with no memory-capacity benefit.
   Drop "→ 32 at the end": SR-16 already equals f32 at practical targets.
4. For last-iterate compact modes, consider error-feedback rounding (carrying the residual) only if the spike guard
   flags compact solves often. It costs memory, which works against the point of 8 bits.
