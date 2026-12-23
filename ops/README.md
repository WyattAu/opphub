# ops/ — deployment units

## Redesign canary (roadmap #27)

`opphub-capture.{service,timer}` run `scripts/capture-fixtures.sh`
weekly, storing raw source bodies under
`crates/opphub-scrape/tests/fixtures/`. After each run, `git diff` of
that directory is the drift report: any change is a commit-sized
signal — a site redesign, an API field change, or a source outage —
visible before a scrape silently rots.

Install on a fleet host (hosting01 example):

```console
# 1. checkout (or sync) the repo on the host
# 2. credentials for authenticated sources (ADR-0015: env only)
mkdir -p ~/.config/opphub
printf 'FAA_API_KEY=...\n' > ~/.config/opphub/capture.env   # chmod 600
# 3. units (adjust WorkingDirectory in the .service to the checkout)
sudo cp ops/opphub-capture.service ops/opphub-capture.timer /etc/systemd/system/
sudo systemctl daemon-reload
sudo systemctl enable --now opphub-capture.timer
# 4. the service honors systemd MemoryMax (add via override) — the
#    capture is advisory; failures alert, never block.
```

## CI runners

`forgejo-runner-c.service` on hosting01 polls the services01 Forgejo
instance (`192.168.0.136:3000`) with labels `kit-rust`, `kit-probe`,
`ubuntu-latest` (kit-fj-v2 gate matrix, ADR-0035/0036). The
`kit-rust:1.0.0` image comes from the NAS registry
(`192.168.0.110:3000`).
