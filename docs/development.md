# KaihenFactory 開発・ビルド・保守手順

> [!NOTE]
> この文書は **開発者・メンテナー向け** の手順書です。
> 一般の BOOTH 購入者・利用者は [README.md](../README.md) を参照してください（購入者はコマンド入力や開発ツール導入を一切行いません）。

## 1. 開発前提とディレクトリ責務

- **単一ブランチ運用**: `main` ブランチのみを使用します（force-push 禁止）。Orca セッションからの書き込み前は `mise run orca-preflight --repo <path>` を実行し、ローカルの Unity / DuckDB / Vault 書き込みは `Library/KaihenFactory/writer.lock` で直列化します。
- **デザイン契約**: [design.config.json](../design.config.json) に固定した `KAFKA2306/design` から `mise run sync-design-tokens` で [design/foundation.tokens.json](../design/foundation.tokens.json) を同期し、[build.rs](../build.rs) がコンパイル時に Rust `ramune` テーマ定数(ラムネ水色×白)を生成します。
- **実行時 Python ゼロ**: 販売バイナリ `kaihenfactory.exe` は全 13 実行時タスク（同期・取込・提案・診断・VPM管理・復旧・Vault生成）を純 Rust + 組込 DuckDB で実行します。[src/kaihenfactory/compile_dbt.py](../src/kaihenfactory/compile_dbt.py) と [src/kaihenfactory/kaihen.py](../src/kaihenfactory/kaihen.py) は開発時の dbt SQL コンパイルと等価性テスト参照用です。

| 領域 | 正本パス | 役割 |
| --- | --- | --- |
| GUI・純Rustランタイム | [src/main.rs](../src/main.rs), [src/kaihen_runtime/](../src/kaihen_runtime/) | `eframe`/`egui` GUI、13実行時タスク、組込DuckDB実行 |
| dbt SQL モデル正本 | [dbt/models/](../dbt/models/), [dbt/compiled/pipeline.json](../dbt/compiled/pipeline.json) | ステージング・マート・Vault (OKF v0.3) 生成定義 |
| Unity Batchmode 拡張 | [unity/Editor/Batch.cs](../unity/Editor/Batch.cs), [unity/package.json](../unity/package.json) | Prefab 検査・改変・4アングル描画・VRChat SDK への引き渡し |
| リリース・SBOM・インストーラー | [scripts/](../scripts/), [installer/KaihenFactory.nsi](../installer/KaihenFactory.nsi) | SPDX監査、決定論的ZIP、NSIS インストーラー、SHA256SUMS |
| CI/CD | [.github/workflows/verify.yml](../.github/workflows/verify.yml) | 単一ワークフローによるビルド・検証・来歴証明 |

## 2. 開発環境セットアップ（Windows 11）

開発・ビルドを行う場合は、`Git`・`mise`・`uv`・`Rust (stable)`・`Visual Studio 2022 Build Tools (VCTools)`・`NSIS (makensis)` を用意します。

```powershell
# 例: winget で基本ツールを導入
winget install --id Git.Git --exact --source winget
winget install --id jdx.mise --exact --source winget
winget install --id NSIS.NSIS --exact --source winget
```

Rust の `libduckdb-sys` は Windows SDK の `afunix.h` 互換ヘッダー（[compat/msvc/kaihen_duckdb_afunix_compat.h](../compat/msvc/kaihen_duckdb_afunix_compat.h) と [.cargo/config.toml](../.cargo/config.toml) の `-FI` 指定）を用いてビルドします。

主要タスクは [mise.toml](../mise.toml) に定義されています。

```powershell
mise tasks
mise run setup          # 開発機へツール類を導入してアプリ起動
mise run open-app       # cargo run --release 相当でアプリ起動
```

## 3. dbt SQL コンパイルとデザイントークン同期

`dbt/models/` や `dbt/macros/` を変更した場合は、必ずコンパイル済み SQL を再生成して差分がないこと（コミット済みであること）を確認します。

```powershell
mise run compile-dbt
git diff --exit-code -- dbt/compiled/pipeline.json
```

デザイントークンを更新する場合は以下を実行します。

```powershell
mise run sync-design-tokens
```

## 4. テスト・等価性検証・ライセンス監査

CI（[.github/workflows/verify.yml](../.github/workflows/verify.yml)）と同一の検証ゲートをローカルで実行できます。

```powershell
# 1. Rust テストとリリースビルド
cargo test --locked --release
cargo build --locked --release

# 2. Python 等価性・dbt・UnityPackage・リリース検証テスト
uv run --python 3.12 --no-project `
  --with "duckdb>=2.0,<3" --with "semver==3.0.4" `
  --with "dbt-duckdb>=1.9,<2" --with "dbt-core>=1.9,<1.12" --with pytest `
  python -m pytest -q

# 3. SPDX ライセンス監査・SBOM・ポータブルZIP・NSIS インストーラー生成と検証
uv run --python 3.12 --no-project `
  python scripts/build_release_package.py --exe target/release/kaihenfactory.exe --out-dir dist

uv run --python 3.12 --no-project `
  python scripts/verify_release_zip.py dist/KaihenFactory-0.1.0-windows-x64-portable.zip dist/release-inventory.json
```

### 外部コンパニオンツールとライセンス契約

- 同梱クレートは `scripts/audit_licenses_and_sbom.py` により許容的 OSS ライセンスのみに制限し、コピーレフトライセンスの混入をビルド時点で遮断します。
- `vrc-get`（v1.9.2 固定・MIT）は `kaihenfactory.exe` へ静的結合せず、利用者環境で別実行ファイルとして導入・連携します（`THIRD_PARTY_LICENSES.txt` および `sbom.spdx.json` に記載）。
- 開発用 PlayMode パッケージ `vrchat.blackstartx.gesture-manager` は販売・実行時 VPM 依存から除外されています。

## 5. 保守用 CLI タスク（開発・デバッグ時のみ）

`kaihenfactory.exe --task <name>` または `mise run <task>` から、GUI を使わずに個別タスクを呼び出せます。

- `mise run check-setup`: Unity / Build Support / vrc-get / MochiFitter 状態を JSON 出力
- `mise run refresh-catalog`: BOOTH 資産スキャン・DuckDB 更新・Vault 生成
- `mise run create-avatar -- --selection-id <id>`: 保存済み選択の改変実行
- `mise run approve-avatar-visual <selection_id>`: 4アングル確認の承認記録
- `mise run open-review -- --selection-id <id> [--selection-id <id> ...]`: 明示した送信準備完了アバターだけを専用 Scene に配置し、VRChat SDK Control Panel を開く（未選択は停止。送信はしない）
- `mise run background-sync` / `mise run background-sync-install`: 0 トークン差分同期と Windows タスク登録
- `mise run propose` / `mise run save-combination-rule`: 0 トークン提案・組合せルール保存

### 自作衣装（BOOTH 外）の非公開試験

Unity の Editor を閉じた状態で実行します。どちらも `writer.lock` を取り、既存のファイルは上書きしません。

```powershell
# 1. Prefab が参照する素材だけを .meta ごと取り込む（取り込み元は読み取りのみ）
mise run import-outfit "<元プロジェクト>/Assets/<衣装>/Prefab/<衣装>.prefab" --unity "<Unityプロジェクト>"

# 2. 体を引き継ぐ既存予約を指定して、非公開の新規アバター「KF試験_<衣装>_<体>_<連番>」を予約する
mise run request-outfit "Assets/<衣装>/Prefab/<衣装>.prefab" --unity "<Unityプロジェクト>" `
  --like "<selection_id>" --outfit "<衣装名>" --body "<体名>" `
  --source-character "<衣装の元の体>" --target-character "<合わせる体>"
```

衣装を作った体そのものに着せる場合は、体の Prefab も `import-outfit` で取り込み、`--like` の代わりに `--avatar-prefab "Assets/<体>/<体>.prefab"` を指定し、`--source-character` と `--target-character` を省きます。変換なし（`native`）の予約になり、MochiFitter の対応データは要りません。体の Prefab のルートに VRC Avatar Descriptor が必要です。メッシュと骨だけの素体（SiroinoSotai など）は、Descriptor を付けた Prefab Variant を先に作ってください。

続けて `kaihenfactory.exe --task create-avatar --selection-id <予約のid>` で MochiFitter 変換（別の体の場合）と Prefab を作ります。元の体と合わせる体の MochiFitter 対応データが BOOTH 保存先か Unity に無いと停止します。アップロードは KaihenFactory では行いません。`open-review` で VRChat SDK に渡し、ご本人が「Build & Publish」を押します。

### ローカル LLM による微調整案生成（任意・開発/検証向け）

検査済み改変元 Prefab を使った採用済みコーデに対し、ループバック上の OpenAI 互換 API（外部送信禁止）から顔の BlendShape・表示切替・単一マテリアル色案を提案できます。

```powershell
$env:KAIHEN_LOCAL_LLM_URL = "http://127.0.0.1:1234/v1"
$env:KAIHEN_LOCAL_LLM_MODEL = "<local-model-name>"
mise run propose-edit "<selection_id>" "目を少し丸くして"
```

## 6. プライバシーと公開境界

- [.gitignore](../.gitignore) の既定拒否（`*`）を維持し、購入履歴・ローカルパス・`config.json`・`*.duckdb`・Vault・`avtr_`/`usr_` ID・認証情報を公開リポジトリや外部サービスへ含めないでください。
- 配布物検証は `tests/test_release_zip.py` および `scripts/verify_release_zip.py` により、危険ファイルやローカル状態ファイルの混入を自動拒否します。
