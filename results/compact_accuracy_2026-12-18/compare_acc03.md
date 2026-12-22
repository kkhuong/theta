
### deep_spr_Ah9d4c7s_100bb

| storage | iterations | exploitability % pot | wall s | estimate MB | OOP EV bb | IP EV bb | ΔEV OOP bb | ΔEV IP bb | ΔEV % pot (max) | flag |
|---|---|---|---|---|---|---|---|---|---|---|
| f32 | 233 | 0.275 | 7.8 | 36 | 1.720 | 4.380 | +0.000 | +0.000 | 0.000 |  |
| low_memory | 433 | 0.136 | 14.3 | 23 | 1.720 | 4.380 | +0.000 | -0.000 | 0.004 |  |
| compact | 433 | 0.296 | 24.5 | 13 | 1.720 | 4.380 | +0.000 | -0.000 | 0.004 |  |

| node | action | f32 % | low_memory % | compact % |
|---|---|---|---|---|
| root (OOP) | Check | 56.28 | 57.64 | 56.75 |
| root (OOP) | Bet 201 (33%) | 43.28 | 42.36 | 43.14 |
| root (OOP) | Bet 458 (75%) | 0.44 | 0.00 | 0.11 |
| root (OOP) | All-in 9770 | 0.00 | 0.00 | 0.00 |
| c (IP) | Check | 1.52 | 0.01 | 0.39 |
| c (IP) | Bet 201 (33%) | 79.46 | 82.52 | 82.81 |
| c (IP) | Bet 458 (75%) | 19.01 | 17.47 | 16.80 |
| c (IP) | All-in 9770 | 0.00 | 0.00 | 0.00 |
| c, b201 (OOP) | Fold | 66.34 | 65.38 | 66.22 |
| c, b201 (OOP) | Call 201 | 33.66 | 34.62 | 33.78 |
| c, b201 (OOP) | All-in 9770 | 0.01 | 0.00 | 0.00 |
| b201 (IP) | Fold | 5.37 | 4.26 | 4.82 |
| b201 (IP) | Call 201 | 89.61 | 90.88 | 90.35 |
| b201 (IP) | All-in 9770 | 5.02 | 4.85 | 4.84 |
| b201, b9770 (OOP) | Fold | 92.63 | 92.65 | 92.63 |
| b201, b9770 (OOP) | Call 9569 | 7.37 | 7.35 | 7.37 |
| b458 (IP) | Fold | 26.64 | 26.32 | 25.50 |
| b458 (IP) | Call 458 | 69.01 | 69.08 | 70.04 |
| b458 (IP) | All-in 9770 | 4.35 | 4.60 | 4.45 |
| b458, b9770 (OOP) | Fold | 89.88 | 94.72 | 90.21 |
| b458, b9770 (OOP) | Call 9312 | 10.12 | 5.28 | 9.79 |
| b9770 (IP) | Fold | 86.51 | 86.82 | 85.90 |
| b9770 (IP) | Call 9770 | 13.49 | 13.18 | 14.10 |

| node | storages | max Δ action freq (points) | mean per-combo distance | max per-combo distance |
|---|---|---|---|---|
| root | low_memory vs f32 | 1.36 | 0.0391 | 0.354 |
| root | compact vs f32 | 0.47 | 0.0300 | 0.230 |
| root | compact vs low_memory | 0.89 | 0.0361 | 0.255 |
| c | low_memory vs f32 | 3.06 | 0.0818 | 0.508 |
| c | compact vs f32 | 3.34 | 0.0580 | 0.941 |
| c | compact vs low_memory | 0.67 | 0.0671 | 0.892 |
| c, b201 | low_memory vs f32 | 0.96 | 0.0014 | 0.597 |
| c, b201 | compact vs f32 | 0.13 | 0.0017 | 0.120 |
| c, b201 | compact vs low_memory | 0.84 | 0.0009 | 0.095 |
| b201 | low_memory vs f32 | 1.27 | 0.0302 | 0.606 |
| b201 | compact vs f32 | 0.73 | 0.0185 | 0.333 |
| b201 | compact vs low_memory | 0.55 | 0.0226 | 0.578 |
| b201, b9770 | low_memory vs f32 | 0.03 | 0.0032 | 0.961 |
| b201, b9770 | compact vs f32 | 0.00 | 0.0021 | 0.586 |
| b201, b9770 | compact vs low_memory | 0.03 | 0.0010 | 0.466 |
| b458 (reach under 2 %) | low_memory vs f32 | 0.32 | 0.0330 | 0.322 |
| b458 (reach under 2 %) | compact vs f32 | 1.14 | 0.0604 | 0.463 |
| b458 (reach under 2 %) | compact vs low_memory | 0.96 | 0.0433 | 0.352 |
| b458, b9770 (reach under 2 %) | low_memory vs f32 | 4.84 | 0.0023 | 0.062 |
| b458, b9770 (reach under 2 %) | compact vs f32 | 0.33 | 0.0182 | 0.933 |
| b458, b9770 (reach under 2 %) | compact vs low_memory | 4.51 | 0.0170 | 0.933 |
| b9770 (reach under 2 %) | low_memory vs f32 | 0.31 | 0.0118 | 0.142 |
| b9770 (reach under 2 %) | compact vs f32 | 0.60 | 0.0322 | 0.255 |
| b9770 (reach under 2 %) | compact vs low_memory | 0.92 | 0.0206 | 0.209 |

Small actions (under 5 % in f32): root Bet 458 (75%): compact 0.11%, f32 0.44%, low_memory 0.00%; root All-in 9770: compact 0.00%, f32 0.00%, low_memory 0.00%; c Check: compact 0.39%, f32 1.52%, low_memory 0.01%; c All-in 9770: compact 0.00%, f32 0.00%, low_memory 0.00%; c, b201 All-in 9770: compact 0.00%, f32 0.01%, low_memory 0.00%; b458 All-in 9770: compact 4.45%, f32 4.35%, low_memory 4.60%

### monotone_Qs8s3s

| storage | iterations | exploitability % pot | wall s | estimate MB | OOP EV bb | IP EV bb | ΔEV OOP bb | ΔEV IP bb | ΔEV % pot (max) | flag |
|---|---|---|---|---|---|---|---|---|---|---|
| f32 | 233 | 0.298 | 72.6 | 722 | 2.123 | 3.977 | +0.000 | +0.000 | 0.000 |  |
| low_memory | 283 | 0.249 | 94.2 | 389 | 2.127 | 3.973 | +0.003 | -0.003 | 0.055 |  |
| compact | 433 | 0.230 | 169.4 | 135 | 2.126 | 3.974 | +0.003 | -0.003 | 0.049 |  |

| node | action | f32 % | low_memory % | compact % |
|---|---|---|---|---|
| root (OOP) | Check | 76.13 | 84.10 | 84.85 |
| root (OOP) | Bet 201 (33%) | 23.87 | 15.90 | 15.15 |
| root (OOP) | All-in 3770 | 0.00 | 0.00 | 0.00 |
| c (IP) | Check | 1.33 | 0.05 | 0.01 |
| c (IP) | Bet 201 (33%) | 92.06 | 93.58 | 94.98 |
| c (IP) | Bet 458 (75%) | 6.61 | 6.37 | 5.01 |
| c (IP) | All-in 3770 | 0.00 | 0.00 | 0.00 |
| c, b201 (OOP) | Fold | 43.68 | 40.12 | 39.76 |
| c, b201 (OOP) | Call 201 | 56.13 | 59.88 | 60.24 |
| c, b201 (OOP) | All-in 3770 | 0.18 | 0.00 | 0.00 |
| b201 (IP) | Fold | 12.42 | 11.20 | 11.15 |
| b201 (IP) | Call 201 | 87.57 | 88.80 | 88.85 |
| b201 (IP) | All-in 3770 | 0.01 | 0.00 | 0.00 |
| b201, b3770 (OOP) | Fold | 72.88 | 71.48 | 72.52 |
| b201, b3770 (OOP) | Call 3569 | 27.12 | 28.52 | 27.48 |
| b3770 (IP) | Fold | 67.59 | 66.37 | 66.24 |
| b3770 (IP) | Call 3770 | 32.41 | 33.63 | 33.76 |

| node | storages | max Δ action freq (points) | mean per-combo distance | max per-combo distance |
|---|---|---|---|---|
| root | low_memory vs f32 | 7.97 | 0.0800 | 0.273 |
| root | compact vs f32 | 8.73 | 0.0874 | 0.383 |
| root | compact vs low_memory | 0.76 | 0.0153 | 0.171 |
| c | low_memory vs f32 | 1.52 | 0.0283 | 0.196 |
| c | compact vs f32 | 2.92 | 0.0309 | 0.196 |
| c | compact vs low_memory | 1.39 | 0.0185 | 0.206 |
| c, b201 | low_memory vs f32 | 3.75 | 0.0027 | 0.085 |
| c, b201 | compact vs f32 | 4.11 | 0.0027 | 0.085 |
| c, b201 | compact vs low_memory | 0.36 | 0.0000 | 0.000 |
| b201 | low_memory vs f32 | 1.22 | 0.0177 | 0.267 |
| b201 | compact vs f32 | 1.28 | 0.0223 | 0.331 |
| b201 | compact vs low_memory | 0.05 | 0.0100 | 0.207 |
| b201, b3770 (reach under 2 %) | low_memory vs f32 | 1.40 | 0.0423 | 0.386 |
| b201, b3770 (reach under 2 %) | compact vs f32 | 0.37 | 0.0452 | 0.503 |
| b201, b3770 (reach under 2 %) | compact vs low_memory | 1.04 | 0.0248 | 0.185 |
| b3770 (reach under 2 %) | low_memory vs f32 | 1.22 | 0.0432 | 0.378 |
| b3770 (reach under 2 %) | compact vs f32 | 1.35 | 0.0576 | 0.614 |
| b3770 (reach under 2 %) | compact vs low_memory | 0.13 | 0.0340 | 0.443 |

Small actions (under 5 % in f32): root All-in 3770: f32 0.00%, low_memory 0.00%, compact 0.00%; c Check: f32 1.33%, low_memory 0.05%, compact 0.01%; c All-in 3770: f32 0.00%, low_memory 0.00%, compact 0.00%; c, b201 All-in 3770: f32 0.18%, low_memory 0.00%, compact 0.00%; b201 All-in 3770: f32 0.01%, low_memory 0.00%, compact 0.00%

### paired_QsQd5c8h

| storage | iterations | exploitability % pot | wall s | estimate MB | OOP EV bb | IP EV bb | ΔEV OOP bb | ΔEV IP bb | ΔEV % pot (max) | flag |
|---|---|---|---|---|---|---|---|---|---|---|
| f32 | 150 | 0.257 | 10.2 | 29 | 2.097 | 4.003 | +0.000 | +0.000 | 0.000 |  |
| low_memory | 187 | 0.260 | 9.4 | 20 | 2.098 | 4.002 | +0.001 | -0.001 | 0.020 |  |
| compact | 233 | 0.202 | 16.5 | 12 | 2.097 | 4.003 | +0.001 | -0.001 | 0.011 |  |

| node | action | f32 % | low_memory % | compact % |
|---|---|---|---|---|
| root (OOP) | Check | 50.77 | 49.69 | 48.51 |
| root (OOP) | Bet 201 (33%) | 38.48 | 38.85 | 40.65 |
| root (OOP) | Bet 458 (75%) | 10.75 | 11.46 | 10.84 |
| root (OOP) | All-in 3770 | 0.00 | 0.00 | 0.00 |
| c (IP) | Check | 0.19 | 0.01 | 0.00 |
| c (IP) | Bet 201 (33%) | 90.70 | 91.12 | 90.06 |
| c (IP) | Bet 458 (75%) | 9.11 | 8.86 | 9.93 |
| c (IP) | All-in 3770 | 0.00 | 0.00 | 0.00 |
| c, b201 (OOP) | Fold | 65.04 | 66.47 | 67.25 |
| c, b201 (OOP) | Call 201 | 34.78 | 33.53 | 32.75 |
| c, b201 (OOP) | All-in 3770 | 0.18 | 0.00 | 0.00 |
| b201 (IP) | Fold | 4.84 | 4.83 | 5.10 |
| b201 (IP) | Call 201 | 92.21 | 91.84 | 91.89 |
| b201 (IP) | All-in 3770 | 2.94 | 3.33 | 3.02 |
| b201, b3770 (OOP) | Fold | 81.08 | 80.95 | 81.03 |
| b201, b3770 (OOP) | Call 3569 | 18.92 | 19.05 | 18.97 |
| b458 (IP) | Fold | 26.36 | 26.28 | 26.52 |
| b458 (IP) | Call 458 | 73.61 | 73.72 | 73.48 |
| b458 (IP) | All-in 3770 | 0.04 | 0.00 | 0.00 |
| b458, b3770 (OOP) | Fold | 67.56 | 74.92 | 67.80 |
| b458, b3770 (OOP) | Call 3312 | 32.44 | 25.08 | 32.20 |
| b3770 (IP) | Fold | 76.36 | 74.88 | 74.73 |
| b3770 (IP) | Call 3770 | 23.64 | 25.12 | 25.27 |

| node | storages | max Δ action freq (points) | mean per-combo distance | max per-combo distance |
|---|---|---|---|---|
| root | low_memory vs f32 | 1.07 | 0.0299 | 0.197 |
| root | compact vs f32 | 2.26 | 0.0438 | 0.261 |
| root | compact vs low_memory | 1.81 | 0.0305 | 0.209 |
| c | low_memory vs f32 | 0.42 | 0.0317 | 0.153 |
| c | compact vs f32 | 0.83 | 0.0389 | 0.252 |
| c | compact vs low_memory | 1.07 | 0.0227 | 0.182 |
| c, b201 | low_memory vs f32 | 1.43 | 0.0046 | 0.230 |
| c, b201 | compact vs f32 | 2.21 | 0.0044 | 0.230 |
| c, b201 | compact vs low_memory | 0.78 | 0.0003 | 0.024 |
| b201 | low_memory vs f32 | 0.38 | 0.0153 | 0.164 |
| b201 | compact vs f32 | 0.32 | 0.0330 | 0.644 |
| b201 | compact vs low_memory | 0.31 | 0.0254 | 0.520 |
| b201, b3770 (reach under 2 %) | low_memory vs f32 | 0.14 | 0.0190 | 0.122 |
| b201, b3770 (reach under 2 %) | compact vs f32 | 0.05 | 0.0297 | 0.197 |
| b201, b3770 (reach under 2 %) | compact vs low_memory | 0.09 | 0.0271 | 0.256 |
| b458 | low_memory vs f32 | 0.12 | 0.0192 | 0.128 |
| b458 | compact vs f32 | 0.16 | 0.0408 | 0.417 |
| b458 | compact vs low_memory | 0.24 | 0.0298 | 0.351 |
| b458, b3770 (reach under 2 %) | low_memory vs f32 | 7.36 | 0.0899 | 0.322 |
| b458, b3770 (reach under 2 %) | compact vs f32 | 0.25 | 0.0182 | 0.217 |
| b458, b3770 (reach under 2 %) | compact vs low_memory | 7.11 | 0.0789 | 0.292 |
| b3770 (reach under 2 %) | low_memory vs f32 | 1.48 | 0.0155 | 0.482 |
| b3770 (reach under 2 %) | compact vs f32 | 1.63 | 0.0167 | 0.487 |
| b3770 (reach under 2 %) | compact vs low_memory | 0.15 | 0.0016 | 0.118 |

Small actions (under 5 % in f32): root All-in 3770: low_memory 0.00%, compact 0.00%, f32 0.00%; c Check: low_memory 0.01%, compact 0.00%, f32 0.19%; c All-in 3770: low_memory 0.00%, compact 0.00%, f32 0.00%; c, b201 All-in 3770: low_memory 0.00%, compact 0.00%, f32 0.18%; b201 Fold: low_memory 4.83%, compact 5.10%, f32 4.84%; b201 All-in 3770: low_memory 3.33%, compact 3.02%, f32 2.94%; b458 All-in 3770: low_memory 0.00%, compact 0.00%, f32 0.04%

### river_polar_Ks9d5c2h3s

| storage | iterations | exploitability % pot | wall s | estimate MB | OOP EV bb | IP EV bb | ΔEV OOP bb | ΔEV IP bb | ΔEV % pot (max) | flag |
|---|---|---|---|---|---|---|---|---|---|---|
| f32 | 62 | 0.246 | 0.0 | 8 | 9.238 | 10.762 | +0.000 | +0.000 | 0.000 |  |
| low_memory | 62 | 0.203 | 0.0 | 8 | 9.249 | 10.751 | +0.011 | -0.011 | 0.055 |  |
| compact | 50 | 0.274 | 0.0 | 8 | 9.248 | 10.752 | +0.010 | -0.010 | 0.049 |  |

| node | action | f32 % | low_memory % | compact % |
|---|---|---|---|---|
| root (OOP) | Check | 99.53 | 100.00 | 100.00 |
| root (OOP) | Bet 660 (33%) | 0.46 | 0.00 | 0.00 |
| root (OOP) | All-in 2000 | 0.01 | 0.00 | 0.00 |
| c (IP) | Check | 36.95 | 37.13 | 36.93 |
| c (IP) | Bet 1500 (75%) | 3.41 | 0.83 | 1.08 |
| c (IP) | All-in 2000 | 59.64 | 62.03 | 61.99 |
| c, b2000 (OOP) | Fold | 50.59 | 50.12 | 50.91 |
| c, b2000 (OOP) | Call 2000 | 49.41 | 49.88 | 49.09 |
| b660 (IP) | Fold | 47.07 | 47.99 | 47.66 |
| b660 (IP) | Call 660 | 2.52 | 2.80 | 2.86 |
| b660 (IP) | All-in 2000 | 50.41 | 49.21 | 49.48 |
| b660, b2000 (OOP) | Fold | 36.28 | nan | nan |
| b660, b2000 (OOP) | Call 1340 | 63.72 | nan | nan |
| b2000 (IP) | Fold | 56.47 | 56.47 | 56.47 |
| b2000 (IP) | Call 2000 | 43.53 | 43.53 | 43.53 |

| node | storages | max Δ action freq (points) | mean per-combo distance | max per-combo distance |
|---|---|---|---|---|
| root | low_memory vs f32 | 0.47 | 0.0047 | 0.008 |
| root | compact vs f32 | 0.47 | 0.0047 | 0.008 |
| root | compact vs low_memory | 0.00 | 0.0000 | 0.000 |
| c | low_memory vs f32 | 2.58 | 0.0775 | 0.381 |
| c | compact vs f32 | 2.35 | 0.0681 | 0.311 |
| c | compact vs low_memory | 0.25 | 0.0209 | 0.136 |
| c, b2000 | low_memory vs f32 | 0.47 | 0.0912 | 0.387 |
| c, b2000 | compact vs f32 | 0.32 | 0.0791 | 0.336 |
| c, b2000 | compact vs low_memory | 0.79 | 0.0314 | 0.136 |
| b660 (reach under 2 %) | low_memory vs f32 | 1.20 | 0.0147 | 0.023 |
| b660 (reach under 2 %) | compact vs f32 | 0.93 | 0.0262 | 0.074 |
| b660 (reach under 2 %) | compact vs low_memory | 0.34 | 0.0145 | 0.069 |
| b660, b2000 (reach under 2 %) | low_memory vs f32 | 63.72 | - | 0.000 |
| b660, b2000 (reach under 2 %) | compact vs f32 | 63.72 | - | 0.000 |
| b660, b2000 (reach under 2 %) | compact vs low_memory | 0.00 | - | 0.000 |
| b2000 (reach under 2 %) | low_memory vs f32 | 0.00 | 0.0000 | 0.000 |
| b2000 (reach under 2 %) | compact vs f32 | 0.00 | 0.0000 | 0.000 |
| b2000 (reach under 2 %) | compact vs low_memory | 0.00 | 0.0000 | 0.000 |

Small actions (under 5 % in f32): root Bet 660 (33%): f32 0.46%, compact 0.00%, low_memory 0.00%; root All-in 2000: f32 0.01%, compact 0.00%, low_memory 0.00%; c Bet 1500 (75%): f32 3.41%, compact 1.08%, low_memory 0.83%; b660 Call 660: f32 2.52%, compact 2.86%, low_memory 2.80%

### twotone_low_6h5h4cKd

| storage | iterations | exploitability % pot | wall s | estimate MB | OOP EV bb | IP EV bb | ΔEV OOP bb | ΔEV IP bb | ΔEV % pot (max) | flag |
|---|---|---|---|---|---|---|---|---|---|---|
| f32 | 150 | 0.271 | 5.1 | 37 | 2.948 | 3.152 | +0.000 | +0.000 | 0.000 |  |
| low_memory | 150 | 0.296 | 6.3 | 24 | 2.948 | 3.152 | +0.000 | -0.000 | 0.005 |  |
| compact | 333 | 0.242 | 19.8 | 13 | 2.949 | 3.151 | +0.000 | -0.000 | 0.006 |  |

| node | action | f32 % | low_memory % | compact % |
|---|---|---|---|---|
| root (OOP) | Check | 41.34 | 42.38 | 43.99 |
| root (OOP) | Bet 201 (33%) | 44.74 | 44.30 | 42.36 |
| root (OOP) | Bet 458 (75%) | 13.92 | 13.32 | 13.65 |
| root (OOP) | All-in 3770 | 0.00 | 0.00 | 0.00 |
| c (IP) | Check | 35.53 | 34.34 | 37.10 |
| c (IP) | Bet 201 (33%) | 54.36 | 56.88 | 51.81 |
| c (IP) | Bet 458 (75%) | 10.10 | 8.78 | 11.09 |
| c (IP) | All-in 3770 | 0.01 | 0.00 | 0.00 |
| c, b201 (OOP) | Fold | 38.65 | 38.00 | 38.21 |
| c, b201 (OOP) | Call 201 | 55.46 | 55.92 | 56.19 |
| c, b201 (OOP) | All-in 3770 | 5.89 | 6.08 | 5.59 |
| b201 (IP) | Fold | 14.94 | 14.71 | 15.11 |
| b201 (IP) | Call 201 | 81.49 | 81.78 | 81.33 |
| b201 (IP) | All-in 3770 | 3.57 | 3.52 | 3.56 |
| b201, b3770 (OOP) | Fold | 80.59 | 80.68 | 80.60 |
| b201, b3770 (OOP) | Call 3569 | 19.41 | 19.32 | 19.40 |
| b458 (IP) | Fold | 32.70 | 32.54 | 32.80 |
| b458 (IP) | Call 458 | 67.24 | 67.46 | 67.20 |
| b458 (IP) | All-in 3770 | 0.06 | 0.00 | 0.00 |
| b458, b3770 (OOP) | Fold | 72.55 | 71.98 | 72.15 |
| b458, b3770 (OOP) | Call 3312 | 27.45 | 28.02 | 27.85 |
| b3770 (IP) | Fold | 80.85 | 80.94 | 81.31 |
| b3770 (IP) | Call 3770 | 19.15 | 19.06 | 18.69 |

| node | storages | max Δ action freq (points) | mean per-combo distance | max per-combo distance |
|---|---|---|---|---|
| root | low_memory vs f32 | 1.04 | 0.0436 | 0.339 |
| root | compact vs f32 | 2.65 | 0.0695 | 0.440 |
| root | compact vs low_memory | 1.95 | 0.0610 | 0.453 |
| c | low_memory vs f32 | 2.52 | 0.0563 | 0.344 |
| c | compact vs f32 | 2.55 | 0.0976 | 0.435 |
| c | compact vs low_memory | 5.07 | 0.0876 | 0.501 |
| c, b201 | low_memory vs f32 | 0.65 | 0.0110 | 0.398 |
| c, b201 | compact vs f32 | 0.74 | 0.0117 | 0.398 |
| c, b201 | compact vs low_memory | 0.49 | 0.0076 | 0.430 |
| b201 | low_memory vs f32 | 0.29 | 0.0078 | 0.281 |
| b201 | compact vs f32 | 0.17 | 0.0135 | 0.766 |
| b201 | compact vs low_memory | 0.45 | 0.0165 | 0.772 |
| b201, b3770 (reach under 2 %) | low_memory vs f32 | 0.08 | 0.0045 | 0.392 |
| b201, b3770 (reach under 2 %) | compact vs f32 | 0.00 | 0.0310 | 0.729 |
| b201, b3770 (reach under 2 %) | compact vs low_memory | 0.08 | 0.0346 | 0.856 |
| b458 | low_memory vs f32 | 0.23 | 0.0075 | 0.134 |
| b458 | compact vs f32 | 0.10 | 0.0111 | 0.235 |
| b458 | compact vs low_memory | 0.26 | 0.0048 | 0.215 |
| b458, b3770 (reach under 2 %) | low_memory vs f32 | 0.57 | 0.0135 | 0.239 |
| b458, b3770 (reach under 2 %) | compact vs f32 | 0.40 | 0.0758 | 0.561 |
| b458, b3770 (reach under 2 %) | compact vs low_memory | 0.17 | 0.0744 | 0.776 |
| b3770 (reach under 2 %) | low_memory vs f32 | 0.08 | 0.0042 | 0.056 |
| b3770 (reach under 2 %) | compact vs f32 | 0.46 | 0.0442 | 0.421 |
| b3770 (reach under 2 %) | compact vs low_memory | 0.37 | 0.0418 | 0.421 |

Small actions (under 5 % in f32): root All-in 3770: f32 0.00%, low_memory 0.00%, compact 0.00%; c All-in 3770: f32 0.01%, low_memory 0.00%, compact 0.00%; b201 All-in 3770: f32 3.57%, low_memory 3.52%, compact 3.56%; b458 All-in 3770: f32 0.06%, low_memory 0.00%, compact 0.00%

### wet_broadway_QhJhTc2s

| storage | iterations | exploitability % pot | wall s | estimate MB | OOP EV bb | IP EV bb | ΔEV OOP bb | ΔEV IP bb | ΔEV % pot (max) | flag |
|---|---|---|---|---|---|---|---|---|---|---|
| f32 | 150 | 0.282 | 6.1 | 37 | 1.825 | 4.275 | +0.000 | +0.000 | 0.000 |  |
| low_memory | 187 | 0.281 | 8.1 | 23 | 1.828 | 4.272 | +0.003 | -0.003 | 0.045 |  |
| compact | 187 | 0.246 | 9.0 | 13 | 1.828 | 4.272 | +0.003 | -0.003 | 0.049 |  |

| node | action | f32 % | low_memory % | compact % |
|---|---|---|---|---|
| root (OOP) | Check | 67.50 | 73.93 | 74.83 |
| root (OOP) | Bet 201 (33%) | 32.35 | 26.07 | 25.17 |
| root (OOP) | Bet 458 (75%) | 0.15 | 0.00 | 0.00 |
| root (OOP) | All-in 3770 | 0.00 | 0.00 | 0.00 |
| c (IP) | Check | 2.41 | 2.82 | 2.72 |
| c (IP) | Bet 201 (33%) | 86.21 | 85.32 | 85.67 |
| c (IP) | Bet 458 (75%) | 11.37 | 11.86 | 11.61 |
| c (IP) | All-in 3770 | 0.01 | 0.00 | 0.00 |
| c, b201 (OOP) | Fold | 48.32 | 44.13 | 43.50 |
| c, b201 (OOP) | Call 201 | 44.44 | 48.53 | 49.15 |
| c, b201 (OOP) | All-in 3770 | 7.24 | 7.35 | 7.35 |
| b201 (IP) | Fold | 4.30 | 4.01 | 4.04 |
| b201 (IP) | Call 201 | 88.08 | 89.06 | 88.90 |
| b201 (IP) | All-in 3770 | 7.62 | 6.92 | 7.06 |
| b201, b3770 (OOP) | Fold | 79.65 | 79.93 | 79.91 |
| b201, b3770 (OOP) | Call 3569 | 20.35 | 20.07 | 20.09 |
| b458 (IP) | Fold | 26.53 | 24.73 | 25.51 |
| b458 (IP) | Call 458 | 67.59 | 71.07 | 69.98 |
| b458 (IP) | All-in 3770 | 5.88 | 4.19 | 4.51 |
| b458, b3770 (OOP) | Fold | 70.08 | 66.02 | 60.77 |
| b458, b3770 (OOP) | Call 3312 | 29.92 | 33.98 | 39.23 |
| b3770 (IP) | Fold | 73.67 | 73.91 | 74.20 |
| b3770 (IP) | Call 3770 | 26.33 | 26.09 | 25.80 |

| node | storages | max Δ action freq (points) | mean per-combo distance | max per-combo distance |
|---|---|---|---|---|
| root | low_memory vs f32 | 6.43 | 0.0653 | 0.394 |
| root | compact vs f32 | 7.33 | 0.0738 | 0.398 |
| root | compact vs low_memory | 0.90 | 0.0202 | 0.192 |
| c | low_memory vs f32 | 0.89 | 0.0458 | 0.287 |
| c | compact vs f32 | 0.54 | 0.0419 | 0.261 |
| c | compact vs low_memory | 0.35 | 0.0295 | 0.277 |
| c, b201 | low_memory vs f32 | 4.20 | 0.0099 | 0.355 |
| c, b201 | compact vs f32 | 4.83 | 0.0092 | 0.344 |
| c, b201 | compact vs low_memory | 0.63 | 0.0084 | 0.262 |
| b201 | low_memory vs f32 | 0.98 | 0.0252 | 0.489 |
| b201 | compact vs f32 | 0.82 | 0.0197 | 0.331 |
| b201 | compact vs low_memory | 0.16 | 0.0138 | 0.214 |
| b201, b3770 (reach under 2 %) | low_memory vs f32 | 0.29 | 0.0056 | 0.357 |
| b201, b3770 (reach under 2 %) | compact vs f32 | 0.26 | 0.0032 | 0.362 |
| b201, b3770 (reach under 2 %) | compact vs low_memory | 0.03 | 0.0039 | 0.210 |
| b458 (reach under 2 %) | low_memory vs f32 | 3.48 | 0.0526 | 0.432 |
| b458 (reach under 2 %) | compact vs f32 | 2.39 | 0.0450 | 0.432 |
| b458 (reach under 2 %) | compact vs low_memory | 1.10 | 0.0202 | 0.183 |
| b458, b3770 (reach under 2 %) | low_memory vs f32 | 4.05 | 0.0092 | 0.525 |
| b458, b3770 (reach under 2 %) | compact vs f32 | 9.31 | 0.0007 | 0.080 |
| b458, b3770 (reach under 2 %) | compact vs low_memory | 5.25 | 0.0000 | 0.000 |
| b3770 (reach under 2 %) | low_memory vs f32 | 0.24 | 0.0349 | 0.699 |
| b3770 (reach under 2 %) | compact vs f32 | 0.53 | 0.0278 | 0.632 |
| b3770 (reach under 2 %) | compact vs low_memory | 0.29 | 0.0096 | 0.149 |

Small actions (under 5 % in f32): root Bet 458 (75%): f32 0.15%, compact 0.00%, low_memory 0.00%; root All-in 3770: f32 0.00%, compact 0.00%, low_memory 0.00%; c Check: f32 2.41%, compact 2.72%, low_memory 2.82%; c All-in 3770: f32 0.01%, compact 0.00%, low_memory 0.00%; b201 Fold: f32 4.30%, compact 4.04%, low_memory 4.01%
