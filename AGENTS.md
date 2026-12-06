# KaihenFactory Agent Contract

Follow [Kafstyler common rules](https://github.com/KAFKA2306/kafstyler/blob/main/AGENTS.md) and [Kafstyler execution contracts](https://github.com/KAFKA2306/kafstyler/blob/main/COMMANDS.md).

## Authority Map

| Role | Canonical Source |
| --- | --- |
| Purpose, boundaries, completion conditions | [MISSION.md](MISSION.md) |
| User installation & workflow | [README.md](README.md) |
| Task definitions & runtime invocation | [mise.toml](mise.toml) |
| Open development work | [GitHub Issues](https://github.com/KAFKA2306/KaihenFactory/issues) |
| Local GUI (`egui` / `eframe`) | [src/main.rs](src/main.rs) |
| Local sync, archive import, Unity orchestration | [src/kaihenfactory/kaihen.py](src/kaihenfactory/kaihen.py), [src/kaihenfactory/unitypackage.py](src/kaihenfactory/unitypackage.py) |
| DuckDB staging, marts, 0-token OKF v0.3 Vault | [dbt/](dbt/) |
| Unity Batchmode, CAU observation, Avatar variants | [unity/](unity/) |

## Invariants

- **Privacy & public source boundary**: Enforce [.gitignore](.gitignore) (default-deny). Never commit, log publicly, or send to Issues/external AI any BOOTH purchases, local file paths, `config.json`, DuckDB files, Vault files, `avtr_`/`usr_` IDs, or credentials. Keep `.meta` excluded from Git; generate package `.meta` deterministically at deploy time via UUIDv5.
- **One branch, serialized writers**: Use `main` only (`git push origin main`, never force-push). Reconcile concurrent updates before pushing. Serialize local Unity, DuckDB, and Vault writes under `Library/KaihenFactory/writer.lock`.
- **3-layer execution (0-token first)**: Keep catalog refresh, dependency closure, dbt modeling, Vault generation (`OKF v0.3`), and Unity Batchmode deterministic with 0 LLM calls. Delegate BOOTH auth/downloads to official BOOTH Library Manager and user-initiated tools; never add custom BOOTH auth or download clients.
- **Crash-Driven Development**: Fail closed on missing script dependencies, GUID/path collisions, unconfirmed outfits, or Unity errors. Missing non-script references may proceed only when recorded as a warning; never rewrite or guess their targets. Record structured causes and resume prerequisites in `.kaihenfactory/events/` and surface them in GUI/Vault without fabricating success or empty fallbacks.
- **UI & Vault design contract**: Apply [KAFKA2306/design](https://github.com/KAFKA2306/design) `paper` tokens (`foundation.tokens.json`: light paper mode, no navy, `2px` radius, `shadowOpacity: 0`, WCAG 2.2 AA contrast, non-color-only state labels) to the Rust GUI, and [OKF v0.3](https://github.com/open-knowledge-format/open-knowledge-format/blob/527e81aff55992be21507e97004286789126f88c/SPEC.md) + [Knowledge Compiler](https://github.com/GoogleCloudPlatform/knowledge-compiler/blob/52e0f4bd2a01f2dec55c380d9ed4b42d38ace7fe/README.md) conventions to generated Vault Markdown (`mart_vault_files.sql`). Preserve user `.obsidian/` and unmanaged Vault files.
- **Tooling**: Run common tasks via `mise run <task>` and Python 3.12 via `uv`. Do not add verification-only CI workflows or duplicate status ledgers.
