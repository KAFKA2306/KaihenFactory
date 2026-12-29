# KaihenFactory Agent Contract

Follow Kafstyler `0.10.0` (`4747652`): [AGENTS.md](https://github.com/KAFKA2306/kafstyler/blob/4747652/AGENTS.md), [MISSION.md](https://github.com/KAFKA2306/kafstyler/blob/4747652/MISSION.md), and [COMMANDS.md](https://github.com/KAFKA2306/kafstyler/blob/4747652/COMMANDS.md).

## Authority Map

| Role | Canonical Source |
| --- | --- |
| Purpose, boundaries, completion conditions | [MISSION.md](MISSION.md) |
| User installation & workflow | [README.md](README.md) |
| Task definitions & runtime invocation | [mise.toml](mise.toml) |
| Shared design contract & pinned token source | [design.config.json](design.config.json), [design/foundation.tokens.json](design/foundation.tokens.json), [build.rs](build.rs) |
| Open development work | [GitHub Issues](https://github.com/KAFKA2306/KaihenFactory/issues) |
| Local GUI (`egui` / `eframe`) | [src/main.rs](src/main.rs) |
| Local sync, archive import, Unity orchestration | [src/kaihenfactory/kaihen.py](src/kaihenfactory/kaihen.py), [src/kaihenfactory/unitypackage.py](src/kaihenfactory/unitypackage.py) |
| DuckDB staging, marts, 0-token OKF v0.3 Vault | [dbt/](dbt/) |
| Unity Batchmode, CAU observation, Avatar variants | [unity/](unity/) |

## Invariants

- **Privacy & public source boundary**: Enforce [.gitignore](.gitignore) (default-deny). Never commit, log publicly, or send to Issues/external AI any BOOTH purchases, local file paths, `config.json`, DuckDB files, Vault files, `avtr_`/`usr_` IDs, or credentials. Keep `.meta` excluded from Git; generate package `.meta` deterministically at deploy time via UUIDv5.
- **One branch, serialized writers**: Use `main` only (`git push origin main`, never force-push). Before writing from an Orca session, run `git status --short --branch`, `git fetch origin`, and confirm the checkout is current with `git diff origin/main`; reconcile concurrent updates before pushing, and serialize local Unity, DuckDB, and Vault writes under `Library/KaihenFactory/writer.lock`.
- **8 Skills & dynamic routing (3-layer execution)**: Apply Kafstyler's 8 Skills (`autocatalyze`, `reconceptualize`, `experientialize`, `canonicalize`, `adjudicate`, `disprove`, `didactization`, `decommission`) and dynamic model/executor routing (`COMMANDS.md#モデルと実行担当の動的割当`). Keep catalog refresh, dependency closure, dbt modeling, Vault generation (`OKF v0.3`), and Unity Batchmode deterministic at Tier 0 (0 LLM calls). Delegate BOOTH auth/downloads to official BOOTH Library Manager and user-initiated tools; never add custom BOOTH auth or download clients.
- **Crash-Driven Development**: Fail closed on missing script dependencies, GUID/path collisions, unconfirmed outfits, or Unity errors. Missing non-script references may proceed only when recorded as a warning; never rewrite or guess their targets. Record structured causes and resume prerequisites in `.kaihenfactory/events/` and surface them in GUI/Vault without fabricating success or empty fallbacks.
- **Single-source UI & Vault design contract**: Pin [KAFKA2306/design](https://github.com/KAFKA2306/design) in [design.config.json](design.config.json), sync tokens via `mise run sync-design-tokens`, and generate Rust GUI `ramune` theme constants (owner color #A8DDF4 on white) from [design/foundation.tokens.json](design/foundation.tokens.json) in [build.rs](build.rs) (never duplicate raw color/radius/shadow values here or invent consumer palettes). Follow [OKF v0.3](https://github.com/open-knowledge-format/open-knowledge-format/blob/527e81aff55992be21507e97004286789126f88c/SPEC.md) + [Knowledge Compiler](https://github.com/GoogleCloudPlatform/knowledge-compiler/blob/52e0f4bd2a01f2dec55c380d9ed4b42d38ace7fe/README.md) conventions for generated Vault Markdown (`mart_vault_files.sql`), preserving user `.obsidian/` and unmanaged Vault files.
- **Tooling**: Run common tasks via `mise run <task>` and Python 3.12 via `uv`. Do not add verification-only CI workflows or duplicate status ledgers.

<!-- entire-agent:begin -->
Read .entire/agent-guide.md for this repository's workflow, source inspection, and verification guidance.
@.entire/agent-guide.md
<!-- entire-agent:end -->
