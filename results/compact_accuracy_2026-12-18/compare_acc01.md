
### deep_spr_Ah9d4c7s_100bb

| storage | iterations | exploitability % pot | wall s | estimate MB | OOP EV bb | IP EV bb | ΔEV OOP bb | ΔEV IP bb | ΔEV % pot (max) | flag |
|---|---|---|---|---|---|---|---|---|---|---|
| f32 | 483 | 0.085 | 5.1 | 36 | 1.720 | 4.380 | +0.000 | +0.000 | 0.000 |  |
| low_memory | 533 | 0.099 | 6.0 | 23 | 1.720 | 4.380 | -0.000 | +0.000 | 0.000 |  |
| compact | 883 | 0.099 | 21.4 | 13 | 1.720 | 4.380 | +0.000 | -0.000 | 0.001 |  |

| node | action | f32 % | low_memory % | compact % |
|---|---|---|---|---|
| root (OOP) | Check | 57.38 | 58.25 | 58.67 |
| root (OOP) | Bet 201 (33%) | 42.51 | 41.75 | 41.32 |
| root (OOP) | Bet 458 (75%) | 0.10 | 0.01 | 0.01 |
| root (OOP) | All-in 9770 | 0.00 | 0.00 | 0.00 |
| c (IP) | Check | 1.07 | 0.05 | 0.20 |
| c (IP) | Bet 201 (33%) | 81.24 | 82.57 | 82.39 |
| c (IP) | Bet 458 (75%) | 17.69 | 17.39 | 17.41 |
| c (IP) | All-in 9770 | 0.00 | 0.00 | 0.00 |
| c, b201 (OOP) | Fold | 65.57 | 64.78 | 64.32 |
| c, b201 (OOP) | Call 201 | 34.43 | 35.22 | 35.68 |
| c, b201 (OOP) | All-in 9770 | 0.00 | 0.00 | 0.00 |
| b201 (IP) | Fold | 4.39 | 3.95 | 3.78 |
| b201 (IP) | Call 201 | 90.75 | 91.23 | 91.38 |
| b201 (IP) | All-in 9770 | 4.86 | 4.82 | 4.83 |
| b201, b9770 (OOP) | Fold | 92.64 | 92.65 | 92.65 |
| b201, b9770 (OOP) | Call 9569 | 7.36 | 7.35 | 7.35 |
| b458 (IP) | Fold | 26.01 | 26.30 | 24.94 |
| b458 (IP) | Call 458 | 69.75 | 69.16 | 70.66 |
| b458 (IP) | All-in 9770 | 4.24 | 4.53 | 4.40 |
| b458, b9770 (OOP) | Fold | 90.07 | 89.73 | 90.71 |
| b458, b9770 (OOP) | Call 9312 | 9.93 | 10.27 | 9.29 |
| b9770 (IP) | Fold | 86.52 | 86.82 | 85.90 |
| b9770 (IP) | Call 9770 | 13.48 | 13.18 | 14.10 |

| node | storages | max Δ action freq (points) | mean per-combo distance | max per-combo distance |
|---|---|---|---|---|
| root | low_memory vs f32 | 0.86 | 0.0181 | 0.115 |
| root | compact vs f32 | 1.29 | 0.0225 | 0.137 |
| root | compact vs low_memory | 0.43 | 0.0127 | 0.092 |
| c | low_memory vs f32 | 1.33 | 0.0408 | 0.254 |
| c | compact vs f32 | 1.16 | 0.0360 | 0.694 |
| c | compact vs low_memory | 0.18 | 0.0161 | 0.700 |
| c, b201 | low_memory vs f32 | 0.79 | 0.0005 | 0.219 |
| c, b201 | compact vs f32 | 1.25 | 0.0005 | 0.219 |
| c, b201 | compact vs low_memory | 0.46 | 0.0003 | 0.043 |
| b201 | low_memory vs f32 | 0.49 | 0.0099 | 0.295 |
| b201 | compact vs f32 | 0.64 | 0.0121 | 0.355 |
| b201 | compact vs low_memory | 0.16 | 0.0079 | 0.233 |
| b201, b9770 (reach under 2 %) | low_memory vs f32 | 0.01 | 0.0005 | 0.243 |
| b201, b9770 (reach under 2 %) | compact vs f32 | 0.00 | 0.0005 | 0.243 |
| b201, b9770 (reach under 2 %) | compact vs low_memory | 0.00 | 0.0000 | 0.000 |
| b458 (reach under 2 %) | low_memory vs f32 | 0.58 | 0.0254 | 0.199 |
| b458 (reach under 2 %) | compact vs f32 | 1.07 | 0.0535 | 0.433 |
| b458 (reach under 2 %) | compact vs low_memory | 1.50 | 0.0409 | 0.357 |
| b458, b9770 (reach under 2 %) | low_memory vs f32 | 0.34 | 0.0082 | 0.227 |
| b458, b9770 (reach under 2 %) | compact vs f32 | 0.64 | 0.0418 | 0.996 |
| b458, b9770 (reach under 2 %) | compact vs low_memory | 0.98 | 0.1158 | 1.000 |
| b9770 (reach under 2 %) | low_memory vs f32 | 0.31 | 0.0118 | 0.142 |
| b9770 (reach under 2 %) | compact vs f32 | 0.61 | 0.0322 | 0.255 |
| b9770 (reach under 2 %) | compact vs low_memory | 0.92 | 0.0206 | 0.209 |

Small actions (under 5 % in f32): root Bet 458 (75%): compact 0.01%, f32 0.10%, low_memory 0.01%; root All-in 9770: compact 0.00%, f32 0.00%, low_memory 0.00%; c Check: compact 0.20%, f32 1.07%, low_memory 0.05%; c All-in 9770: compact 0.00%, f32 0.00%, low_memory 0.00%; c, b201 All-in 9770: compact 0.00%, f32 0.00%, low_memory 0.00%; b201 Fold: compact 3.78%, f32 4.39%, low_memory 3.95%; b201 All-in 9770: compact 4.83%, f32 4.86%, low_memory 4.82%; b458 All-in 9770: compact 4.40%, f32 4.24%, low_memory 4.53%

### monotone_Qs8s3s

| storage | iterations | exploitability % pot | wall s | estimate MB | OOP EV bb | IP EV bb | ΔEV OOP bb | ΔEV IP bb | ΔEV % pot (max) | flag |
|---|---|---|---|---|---|---|---|---|---|---|
| f32 | 433 | 0.083 | 66.1 | 722 | 2.126 | 3.974 | +0.000 | +0.000 | 0.000 |  |
| low_memory | 633 | 0.082 | 96.2 | 389 | 2.126 | 3.974 | +0.000 | -0.000 | 0.007 |  |
| compact | 583 | 0.091 | 276.4 | 135 | 2.126 | 3.974 | +0.000 | -0.000 | 0.007 |  |

| node | action | f32 % | low_memory % | compact % |
|---|---|---|---|---|
| root (OOP) | Check | 83.94 | 86.31 | 86.36 |
| root (OOP) | Bet 201 (33%) | 16.06 | 13.69 | 13.64 |
| root (OOP) | All-in 3770 | 0.00 | 0.00 | 0.00 |
| c (IP) | Check | 0.25 | 0.00 | 0.00 |
| c (IP) | Bet 201 (33%) | 96.12 | 97.30 | 97.30 |
| c (IP) | Bet 458 (75%) | 3.64 | 2.70 | 2.70 |
| c (IP) | All-in 3770 | 0.00 | 0.00 | 0.00 |
| c, b201 (OOP) | Fold | 40.10 | 39.05 | 39.02 |
| c, b201 (OOP) | Call 201 | 59.87 | 60.95 | 60.98 |
| c, b201 (OOP) | All-in 3770 | 0.03 | 0.00 | 0.00 |
| b201 (IP) | Fold | 11.53 | 11.28 | 11.31 |
| b201 (IP) | Call 201 | 88.47 | 88.72 | 88.69 |
| b201 (IP) | All-in 3770 | 0.00 | 0.00 | 0.00 |
| b201, b3770 (OOP) | Fold | 71.38 | 70.91 | 71.87 |
| b201, b3770 (OOP) | Call 3569 | 28.62 | 29.09 | 28.13 |
| b3770 (IP) | Fold | 67.59 | 66.37 | 66.24 |
| b3770 (IP) | Call 3770 | 32.41 | 33.63 | 33.76 |

| node | storages | max Δ action freq (points) | mean per-combo distance | max per-combo distance |
|---|---|---|---|---|
| root | low_memory vs f32 | 2.37 | 0.0250 | 0.156 |
| root | compact vs f32 | 2.42 | 0.0248 | 0.153 |
| root | compact vs low_memory | 0.05 | 0.0041 | 0.028 |
| c | low_memory vs f32 | 1.18 | 0.0122 | 0.096 |
| c | compact vs f32 | 1.18 | 0.0120 | 0.071 |
| c | compact vs low_memory | 0.00 | 0.0033 | 0.036 |
| c, b201 | low_memory vs f32 | 1.08 | 0.0004 | 0.019 |
| c, b201 | compact vs f32 | 1.10 | 0.0004 | 0.019 |
| c, b201 | compact vs low_memory | 0.03 | 0.0000 | 0.000 |
| b201 | low_memory vs f32 | 0.25 | 0.0110 | 0.160 |
| b201 | compact vs f32 | 0.22 | 0.0113 | 0.227 |
| b201 | compact vs low_memory | 0.03 | 0.0044 | 0.112 |
| b201, b3770 (reach under 2 %) | low_memory vs f32 | 0.47 | 0.0434 | 0.386 |
| b201, b3770 (reach under 2 %) | compact vs f32 | 0.50 | 0.0441 | 0.503 |
| b201, b3770 (reach under 2 %) | compact vs low_memory | 0.96 | 0.0219 | 0.227 |
| b3770 (reach under 2 %) | low_memory vs f32 | 1.22 | 0.0432 | 0.379 |
| b3770 (reach under 2 %) | compact vs f32 | 1.35 | 0.0577 | 0.614 |
| b3770 (reach under 2 %) | compact vs low_memory | 0.13 | 0.0340 | 0.443 |

Small actions (under 5 % in f32): root All-in 3770: f32 0.00%, low_memory 0.00%, compact 0.00%; c Check: f32 0.25%, low_memory 0.00%, compact 0.00%; c Bet 458 (75%): f32 3.64%, low_memory 2.70%, compact 2.70%; c All-in 3770: f32 0.00%, low_memory 0.00%, compact 0.00%; c, b201 All-in 3770: f32 0.03%, low_memory 0.00%, compact 0.00%; b201 All-in 3770: f32 0.00%, low_memory 0.00%, compact 0.00%

### paired_QsQd5c8h

| storage | iterations | exploitability % pot | wall s | estimate MB | OOP EV bb | IP EV bb | ΔEV OOP bb | ΔEV IP bb | ΔEV % pot (max) | flag |
|---|---|---|---|---|---|---|---|---|---|---|
| f32 | 283 | 0.089 | 3.3 | 29 | 2.097 | 4.003 | +0.000 | +0.000 | 0.000 |  |
| low_memory | 383 | 0.090 | 4.4 | 20 | 2.097 | 4.003 | -0.000 | +0.000 | 0.008 |  |
| compact | 383 | 0.097 | 5.4 | 12 | 2.097 | 4.003 | -0.001 | +0.001 | 0.010 |  |

| node | action | f32 % | low_memory % | compact % |
|---|---|---|---|---|
| root (OOP) | Check | 50.74 | 51.03 | 50.79 |
| root (OOP) | Bet 201 (33%) | 38.23 | 38.01 | 38.17 |
| root (OOP) | Bet 458 (75%) | 11.03 | 10.95 | 11.05 |
| root (OOP) | All-in 3770 | 0.00 | 0.00 | 0.00 |
| c (IP) | Check | 0.03 | 0.01 | 0.00 |
| c (IP) | Bet 201 (33%) | 89.38 | 89.00 | 88.72 |
| c (IP) | Bet 458 (75%) | 10.59 | 11.00 | 11.27 |
| c (IP) | All-in 3770 | 0.00 | 0.00 | 0.00 |
| c, b201 (OOP) | Fold | 64.61 | 64.31 | 64.57 |
| c, b201 (OOP) | Call 201 | 35.36 | 35.69 | 35.43 |
| c, b201 (OOP) | All-in 3770 | 0.03 | 0.00 | 0.00 |
| b201 (IP) | Fold | 4.49 | 4.19 | 4.14 |
| b201 (IP) | Call 201 | 92.26 | 92.53 | 92.64 |
| b201 (IP) | All-in 3770 | 3.25 | 3.28 | 3.22 |
| b201, b3770 (OOP) | Fold | 81.02 | 81.08 | 81.03 |
| b201, b3770 (OOP) | Call 3569 | 18.98 | 18.92 | 18.97 |
| b458 (IP) | Fold | 25.84 | 25.63 | 25.58 |
| b458 (IP) | Call 458 | 74.16 | 74.37 | 74.42 |
| b458 (IP) | All-in 3770 | 0.01 | 0.00 | 0.00 |
| b458, b3770 (OOP) | Fold | 67.50 | 75.16 | 68.10 |
| b458, b3770 (OOP) | Call 3312 | 32.50 | 24.84 | 31.90 |
| b3770 (IP) | Fold | 76.37 | 74.88 | 74.73 |
| b3770 (IP) | Call 3770 | 23.63 | 25.12 | 25.27 |

| node | storages | max Δ action freq (points) | mean per-combo distance | max per-combo distance |
|---|---|---|---|---|
| root | low_memory vs f32 | 0.30 | 0.0234 | 0.156 |
| root | compact vs f32 | 0.06 | 0.0231 | 0.189 |
| root | compact vs low_memory | 0.25 | 0.0138 | 0.115 |
| c | low_memory vs f32 | 0.41 | 0.0197 | 0.141 |
| c | compact vs f32 | 0.69 | 0.0233 | 0.145 |
| c | compact vs low_memory | 0.28 | 0.0108 | 0.119 |
| c, b201 | low_memory vs f32 | 0.33 | 0.0008 | 0.039 |
| c, b201 | compact vs f32 | 0.07 | 0.0008 | 0.039 |
| c, b201 | compact vs low_memory | 0.26 | 0.0004 | 0.027 |
| b201 | low_memory vs f32 | 0.29 | 0.0187 | 0.510 |
| b201 | compact vs f32 | 0.39 | 0.0301 | 0.661 |
| b201 | compact vs low_memory | 0.12 | 0.0137 | 0.355 |
| b201, b3770 (reach under 2 %) | low_memory vs f32 | 0.06 | 0.0085 | 0.079 |
| b201, b3770 (reach under 2 %) | compact vs f32 | 0.01 | 0.0110 | 0.117 |
| b201, b3770 (reach under 2 %) | compact vs low_memory | 0.06 | 0.0105 | 0.109 |
| b458 | low_memory vs f32 | 0.21 | 0.0226 | 0.151 |
| b458 | compact vs f32 | 0.26 | 0.0275 | 0.195 |
| b458 | compact vs low_memory | 0.05 | 0.0110 | 0.098 |
| b458, b3770 (reach under 2 %) | low_memory vs f32 | 7.66 | 0.0885 | 0.319 |
| b458, b3770 (reach under 2 %) | compact vs f32 | 0.60 | 0.0125 | 0.169 |
| b458, b3770 (reach under 2 %) | compact vs low_memory | 7.06 | 0.0787 | 0.292 |
| b3770 (reach under 2 %) | low_memory vs f32 | 1.49 | 0.0156 | 0.482 |
| b3770 (reach under 2 %) | compact vs f32 | 1.64 | 0.0168 | 0.488 |
| b3770 (reach under 2 %) | compact vs low_memory | 0.15 | 0.0016 | 0.118 |

Small actions (under 5 % in f32): root All-in 3770: low_memory 0.00%, compact 0.00%, f32 0.00%; c Check: low_memory 0.01%, compact 0.00%, f32 0.03%; c All-in 3770: low_memory 0.00%, compact 0.00%, f32 0.00%; c, b201 All-in 3770: low_memory 0.00%, compact 0.00%, f32 0.03%; b201 Fold: low_memory 4.19%, compact 4.14%, f32 4.49%; b201 All-in 3770: low_memory 3.28%, compact 3.22%, f32 3.25%; b458 All-in 3770: low_memory 0.00%, compact 0.00%, f32 0.01%

### river_polar_Ks9d5c2h3s

| storage | iterations | exploitability % pot | wall s | estimate MB | OOP EV bb | IP EV bb | ΔEV OOP bb | ΔEV IP bb | ΔEV % pot (max) | flag |
|---|---|---|---|---|---|---|---|---|---|---|
| f32 | 150 | 0.092 | 0.0 | 8 | 9.254 | 10.746 | +0.000 | +0.000 | 0.000 |  |
| low_memory | 150 | 0.057 | 0.0 | 8 | 9.261 | 10.739 | +0.008 | -0.008 | 0.040 |  |
| compact | 187 | 0.100 | 0.0 | 8 | 9.262 | 10.738 | +0.008 | -0.008 | 0.041 |  |

| node | action | f32 % | low_memory % | compact % |
|---|---|---|---|---|
| root (OOP) | Check | 99.97 | 100.00 | 100.00 |
| root (OOP) | Bet 660 (33%) | 0.03 | 0.00 | 0.00 |
| root (OOP) | All-in 2000 | 0.00 | 0.00 | 0.00 |
| c (IP) | Check | 37.04 | 37.14 | 37.28 |
| c (IP) | Bet 1500 (75%) | 1.14 | 0.00 | 0.01 |
| c (IP) | All-in 2000 | 61.81 | 62.86 | 62.71 |
| c, b2000 (OOP) | Fold | 50.61 | 50.53 | 50.45 |
| c, b2000 (OOP) | Call 2000 | 49.39 | 49.47 | 49.55 |
| b660 (IP) | Fold | 47.12 | 47.99 | 47.66 |
| b660 (IP) | Call 660 | 2.58 | 2.80 | 2.86 |
| b660 (IP) | All-in 2000 | 50.30 | 49.21 | 49.48 |
| b660, b2000 (OOP) | Fold | 36.28 | nan | nan |
| b660, b2000 (OOP) | Call 1340 | 63.72 | nan | nan |
| b2000 (IP) | Fold | 56.47 | 56.47 | 56.47 |
| b2000 (IP) | Call 2000 | 43.53 | 43.53 | 43.53 |

| node | storages | max Δ action freq (points) | mean per-combo distance | max per-combo distance |
|---|---|---|---|---|
| root | low_memory vs f32 | 0.03 | 0.0003 | 0.001 |
| root | compact vs f32 | 0.03 | 0.0003 | 0.001 |
| root | compact vs low_memory | 0.00 | 0.0000 | 0.000 |
| c | low_memory vs f32 | 1.14 | 0.0474 | 0.281 |
| c | compact vs f32 | 1.13 | 0.0509 | 0.282 |
| c | compact vs low_memory | 0.15 | 0.0442 | 0.226 |
| c, b2000 | low_memory vs f32 | 0.08 | 0.0911 | 0.412 |
| c, b2000 | compact vs f32 | 0.16 | 0.0972 | 0.415 |
| c, b2000 | compact vs low_memory | 0.08 | 0.0250 | 0.222 |
| b660 (reach under 2 %) | low_memory vs f32 | 1.09 | 0.0122 | 0.020 |
| b660 (reach under 2 %) | compact vs f32 | 0.82 | 0.0236 | 0.071 |
| b660 (reach under 2 %) | compact vs low_memory | 0.34 | 0.0145 | 0.069 |
| b660, b2000 (reach under 2 %) | low_memory vs f32 | 63.72 | - | 0.000 |
| b660, b2000 (reach under 2 %) | compact vs f32 | 63.72 | - | 0.000 |
| b660, b2000 (reach under 2 %) | compact vs low_memory | 0.00 | - | 0.000 |
| b2000 (reach under 2 %) | low_memory vs f32 | 0.00 | 0.0000 | 0.000 |
| b2000 (reach under 2 %) | compact vs f32 | 0.00 | 0.0000 | 0.000 |
| b2000 (reach under 2 %) | compact vs low_memory | 0.00 | 0.0000 | 0.000 |

Small actions (under 5 % in f32): root Bet 660 (33%): f32 0.03%, compact 0.00%, low_memory 0.00%; root All-in 2000: f32 0.00%, compact 0.00%, low_memory 0.00%; c Bet 1500 (75%): f32 1.14%, compact 0.01%, low_memory 0.00%; b660 Call 660: f32 2.58%, compact 2.86%, low_memory 2.80%

### twotone_low_6h5h4cKd

| storage | iterations | exploitability % pot | wall s | estimate MB | OOP EV bb | IP EV bb | ΔEV OOP bb | ΔEV IP bb | ΔEV % pot (max) | flag |
|---|---|---|---|---|---|---|---|---|---|---|
| f32 | 283 | 0.097 | 3.2 | 37 | 2.949 | 3.151 | +0.000 | +0.000 | 0.000 |  |
| low_memory | 383 | 0.093 | 5.1 | 24 | 2.949 | 3.151 | +0.000 | -0.000 | 0.005 |  |
| compact | 533 | 0.089 | 9.9 | 13 | 2.949 | 3.151 | +0.000 | -0.000 | 0.005 |  |

| node | action | f32 % | low_memory % | compact % |
|---|---|---|---|---|
| root (OOP) | Check | 43.86 | 44.62 | 44.69 |
| root (OOP) | Bet 201 (33%) | 42.25 | 41.61 | 41.49 |
| root (OOP) | Bet 458 (75%) | 13.90 | 13.77 | 13.82 |
| root (OOP) | All-in 3770 | 0.00 | 0.00 | 0.00 |
| c (IP) | Check | 36.12 | 36.86 | 36.87 |
| c (IP) | Bet 201 (33%) | 53.85 | 52.55 | 52.49 |
| c (IP) | Bet 458 (75%) | 10.02 | 10.59 | 10.64 |
| c (IP) | All-in 3770 | 0.00 | 0.00 | 0.00 |
| c, b201 (OOP) | Fold | 37.47 | 37.06 | 37.07 |
| c, b201 (OOP) | Call 201 | 56.73 | 57.12 | 57.17 |
| c, b201 (OOP) | All-in 3770 | 5.80 | 5.82 | 5.76 |
| b201 (IP) | Fold | 14.84 | 14.92 | 14.92 |
| b201 (IP) | Call 201 | 81.67 | 81.59 | 81.59 |
| b201 (IP) | All-in 3770 | 3.50 | 3.49 | 3.49 |
| b201, b3770 (OOP) | Fold | 80.68 | 80.71 | 80.71 |
| b201, b3770 (OOP) | Call 3569 | 19.32 | 19.29 | 19.29 |
| b458 (IP) | Fold | 32.70 | 32.77 | 32.76 |
| b458 (IP) | Call 458 | 67.29 | 67.23 | 67.24 |
| b458 (IP) | All-in 3770 | 0.01 | 0.00 | 0.00 |
| b458, b3770 (OOP) | Fold | 72.37 | 72.64 | 71.99 |
| b458, b3770 (OOP) | Call 3312 | 27.63 | 27.36 | 28.01 |
| b3770 (IP) | Fold | 80.88 | 80.66 | 81.31 |
| b3770 (IP) | Call 3770 | 19.12 | 19.34 | 18.69 |

| node | storages | max Δ action freq (points) | mean per-combo distance | max per-combo distance |
|---|---|---|---|---|
| root | low_memory vs f32 | 0.76 | 0.0439 | 0.345 |
| root | compact vs f32 | 0.83 | 0.0494 | 0.314 |
| root | compact vs low_memory | 0.12 | 0.0176 | 0.115 |
| c | low_memory vs f32 | 1.30 | 0.0465 | 0.263 |
| c | compact vs f32 | 1.36 | 0.0545 | 0.291 |
| c | compact vs low_memory | 0.06 | 0.0193 | 0.118 |
| c, b201 | low_memory vs f32 | 0.42 | 0.0057 | 0.417 |
| c, b201 | compact vs f32 | 0.44 | 0.0063 | 0.417 |
| c, b201 | compact vs low_memory | 0.06 | 0.0030 | 0.233 |
| b201 | low_memory vs f32 | 0.09 | 0.0081 | 0.342 |
| b201 | compact vs f32 | 0.08 | 0.0080 | 0.342 |
| b201 | compact vs low_memory | 0.01 | 0.0037 | 0.150 |
| b201, b3770 (reach under 2 %) | low_memory vs f32 | 0.04 | 0.0049 | 0.171 |
| b201, b3770 (reach under 2 %) | compact vs f32 | 0.04 | 0.0108 | 0.410 |
| b201, b3770 (reach under 2 %) | compact vs low_memory | 0.00 | 0.0065 | 0.434 |
| b458 | low_memory vs f32 | 0.07 | 0.0055 | 0.217 |
| b458 | compact vs f32 | 0.05 | 0.0058 | 0.220 |
| b458 | compact vs low_memory | 0.01 | 0.0014 | 0.075 |
| b458, b3770 (reach under 2 %) | low_memory vs f32 | 0.27 | 0.0554 | 0.405 |
| b458, b3770 (reach under 2 %) | compact vs f32 | 0.38 | 0.0722 | 0.563 |
| b458, b3770 (reach under 2 %) | compact vs low_memory | 0.65 | 0.0288 | 0.444 |
| b3770 (reach under 2 %) | low_memory vs f32 | 0.22 | 0.0294 | 0.145 |
| b3770 (reach under 2 %) | compact vs f32 | 0.43 | 0.0442 | 0.421 |
| b3770 (reach under 2 %) | compact vs low_memory | 0.65 | 0.0448 | 0.347 |

Small actions (under 5 % in f32): root All-in 3770: f32 0.00%, low_memory 0.00%, compact 0.00%; c All-in 3770: f32 0.00%, low_memory 0.00%, compact 0.00%; b201 All-in 3770: f32 3.50%, low_memory 3.49%, compact 3.49%; b458 All-in 3770: f32 0.01%, low_memory 0.00%, compact 0.00%

### wet_broadway_QhJhTc2s

| storage | iterations | exploitability % pot | wall s | estimate MB | OOP EV bb | IP EV bb | ΔEV OOP bb | ΔEV IP bb | ΔEV % pot (max) | flag |
|---|---|---|---|---|---|---|---|---|---|---|
| f32 | 383 | 0.087 | 4.5 | 37 | 1.828 | 4.272 | +0.000 | +0.000 | 0.000 |  |
| low_memory | 383 | 0.091 | 3.8 | 23 | 1.829 | 4.271 | +0.001 | -0.001 | 0.012 |  |
| compact | 433 | 0.095 | 6.9 | 13 | 1.829 | 4.271 | +0.001 | -0.001 | 0.013 |  |

| node | action | f32 % | low_memory % | compact % |
|---|---|---|---|---|
| root (OOP) | Check | 77.46 | 81.84 | 82.33 |
| root (OOP) | Bet 201 (33%) | 22.47 | 18.16 | 17.67 |
| root (OOP) | Bet 458 (75%) | 0.07 | 0.00 | 0.00 |
| root (OOP) | All-in 3770 | 0.00 | 0.00 | 0.00 |
| c (IP) | Check | 3.41 | 4.14 | 3.79 |
| c (IP) | Bet 201 (33%) | 82.64 | 80.67 | 81.21 |
| c (IP) | Bet 458 (75%) | 13.95 | 15.18 | 15.00 |
| c (IP) | All-in 3770 | 0.00 | 0.00 | 0.00 |
| c, b201 (OOP) | Fold | 42.23 | 39.98 | 39.80 |
| c, b201 (OOP) | Call 201 | 50.39 | 52.64 | 52.81 |
| c, b201 (OOP) | All-in 3770 | 7.38 | 7.38 | 7.39 |
| b201 (IP) | Fold | 3.68 | 3.66 | 3.62 |
| b201 (IP) | Call 201 | 89.24 | 89.34 | 89.44 |
| b201 (IP) | All-in 3770 | 7.08 | 7.00 | 6.95 |
| b201, b3770 (OOP) | Fold | 79.72 | 79.71 | 79.79 |
| b201, b3770 (OOP) | Call 3569 | 20.28 | 20.29 | 20.21 |
| b458 (IP) | Fold | 24.87 | 24.76 | 25.35 |
| b458 (IP) | Call 458 | 70.89 | 71.07 | 70.15 |
| b458 (IP) | All-in 3770 | 4.24 | 4.17 | 4.50 |
| b458, b3770 (OOP) | Fold | 70.27 | nan | 93.78 |
| b458, b3770 (OOP) | Call 3312 | 29.73 | nan | 6.22 |
| b3770 (IP) | Fold | 74.35 | 73.91 | 74.20 |
| b3770 (IP) | Call 3770 | 25.65 | 26.09 | 25.80 |

| node | storages | max Δ action freq (points) | mean per-combo distance | max per-combo distance |
|---|---|---|---|---|
| root | low_memory vs f32 | 4.38 | 0.0457 | 0.270 |
| root | compact vs f32 | 4.86 | 0.0497 | 0.291 |
| root | compact vs low_memory | 0.48 | 0.0157 | 0.171 |
| c | low_memory vs f32 | 1.97 | 0.0367 | 0.246 |
| c | compact vs f32 | 1.43 | 0.0332 | 0.275 |
| c | compact vs low_memory | 0.54 | 0.0171 | 0.185 |
| c, b201 | low_memory vs f32 | 2.25 | 0.0045 | 0.260 |
| c, b201 | compact vs f32 | 2.43 | 0.0046 | 0.260 |
| c, b201 | compact vs low_memory | 0.18 | 0.0033 | 0.190 |
| b201 | low_memory vs f32 | 0.10 | 0.0108 | 0.349 |
| b201 | compact vs f32 | 0.20 | 0.0074 | 0.237 |
| b201 | compact vs low_memory | 0.09 | 0.0070 | 0.175 |
| b201, b3770 (reach under 2 %) | low_memory vs f32 | 0.01 | 0.0007 | 0.097 |
| b201, b3770 (reach under 2 %) | compact vs f32 | 0.07 | 0.0007 | 0.097 |
| b201, b3770 (reach under 2 %) | compact vs low_memory | 0.08 | 0.0000 | 0.000 |
| b458 (reach under 2 %) | low_memory vs f32 | 0.18 | 0.0270 | 0.202 |
| b458 (reach under 2 %) | compact vs f32 | 0.74 | 0.0292 | 0.186 |
| b458 (reach under 2 %) | compact vs low_memory | 0.92 | 0.0180 | 0.125 |
| b458, b3770 (reach under 2 %) | low_memory vs f32 | 70.27 | - | 0.000 |
| b458, b3770 (reach under 2 %) | compact vs f32 | 23.51 | 0.0003 | 0.003 |
| b458, b3770 (reach under 2 %) | compact vs low_memory | 0.00 | - | 0.000 |
| b3770 (reach under 2 %) | low_memory vs f32 | 0.43 | 0.0309 | 0.700 |
| b3770 (reach under 2 %) | compact vs f32 | 0.14 | 0.0224 | 0.633 |
| b3770 (reach under 2 %) | compact vs low_memory | 0.29 | 0.0096 | 0.149 |

Small actions (under 5 % in f32): root Bet 458 (75%): f32 0.07%, compact 0.00%, low_memory 0.00%; root All-in 3770: f32 0.00%, compact 0.00%, low_memory 0.00%; c Check: f32 3.41%, compact 3.79%, low_memory 4.14%; c All-in 3770: f32 0.00%, compact 0.00%, low_memory 0.00%; b201 Fold: f32 3.68%, compact 3.62%, low_memory 3.66%; b458 All-in 3770: f32 4.24%, compact 4.50%, low_memory 4.17%
