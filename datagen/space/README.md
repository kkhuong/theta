---
title: Theta data fleet
emoji: 🛰️
colorFrom: blue
colorTo: gray
sdk: static
pinned: false
hf_oauth: true
hf_oauth_scopes:
  - read-repos
hf_oauth_expiration_minutes: 60
---

# Theta leaf-net data fleet

Progress of the machines that make training data for Theta's leaf nets: records per mix, rate and ETA per block and
slot, stale workers, skip and error rates, and the 1 % re-solve check. It reads the workers' status files from the
dataset in `config.json`. A public dataset needs no sign-in; for a private one, "Sign in with Hugging Face" asks for
read access (the `read-repos` scope) and keeps the short-lived token in this tab's session storage only. Read-only:
nothing here can change the fleet.
