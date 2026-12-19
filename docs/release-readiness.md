# KaihenFactory 販売可否・最終合格判定書（adjudicate）

本書は [MISSION.md](../MISSION.md) の「販売品質の完成条件」および「販売可否の判定」に基づき、KaihenFactory v0.1.0 の出荷準備状況を **技術・自律工程で検証済みの項目** と **オーナーによる外部実機・法務確定ゲート** に厳密に区別して記録した最終判定書です。

> [!IMPORTANT]
> **総合判定: 条件付き合格（自律技術ゲート全通過 / オーナー実機・法務確定ゲート待ち）**  
> ソフトウェア単体・純 Rust ランタイム・GUI 導入/復旧体験・ライセンス監査・インストーラー・公開ドキュメント一式はすべて検証を通過しています。  
> **VRChat 実機クライアントでの着用確認（3 系統）および `[要確定]` 商業/法務項目の確定が完了するまでは、有償販売を開始しません。**

---

## 1. オーナー確定方針との整合（Item #131）

| 決定事項 | 採用内容 | 実装・証跡 |
| --- | --- | --- |
| 配布・ライセンス形態 | **BOOTH 専売プロプライエタリ**（ソースと配布バイナリの頒布条件を分離） | [TERMS.md](../TERMS.md), [installer/EULA-ja.txt](../installer/EULA-ja.txt), [docs/booth-listing.md](booth-listing.md)（ルート `LICENSE` 不配置をテストで検証） |
| コード署名・真正性 | **暫定未署名ビルド ＋ `SHA256SUMS.txt` ＋ GitHub Actions 来歴証明** | [.github/workflows/verify.yml](../.github/workflows/verify.yml) (`attest-build-provenance`), SmartScreen 案内を [README.md](../README.md)・[installer/README-ja.txt](../installer/README-ja.txt) に明記 |
| ランタイム構成 | **実行時 Python 廃止 ＋ ビルド時 dbt SQL コンパイル ＋ `vrc-get` v1.9.2 (MIT) 外部固定** | `97808a2`, [dbt/compiled/pipeline.json](../dbt/compiled/pipeline.json), [scripts/audit_licenses_and_sbom.py](../scripts/audit_licenses_and_sbom.py) |

---

## 2. 完成条件 13 指標の達成判定マトリクス

| # | 完成指標 | 区分 | 状態 | 根拠・検証内容 |
| --- | --- | --- | --- | --- |
| 1 | **コマンド入力 0 回** | 自律・技術 | **達成・検証済** | ダブルクリック起動、`KaihenFactory-Setup.exe` / ポータブル `kaihenfactory.exe`、購入者向け [README.md](../README.md)・[installer/README-ja.txt](../installer/README-ja.txt) から開発コマンドを完全排除 |
| 2 | **開発環境 0・設定手動編集 0** | 自律・技術 | **達成・検証済** | `PATH=C:\Windows\System32;C:\Windows` のクリーン環境で単体 `kaihenfactory.exe` の起動・`check-setup`・`refresh-catalog`・純 Rust タスクを実測（`test_clean_path_standalone_exe_runs_without_python_uv_mise_git`） |
| 3 | **初回導入・環境診断・自動修復** | 自律・技術 | **達成・検証済** | GUI 内「環境・詳細」から BOOTH 保存先候補検出、`vrc-get を自動導入`（winget 経由）、`足りない準備を自動修復`、Reload Domain 無効化修復、Windows/Quest バッジ表示を実装・テスト済 |
| 4 | **中断・失敗時の GUI 内安全復旧** | 自律・技術 | **達成・検証済** | 「安全に中断を取り消して再開 (`recover-attempt`)」「再診断して修復」「前回のエラーログ」「状態テキストをコピー」「通信設定を確認して再試行」を GUI 実装（`addb549`） |
| 5 | **購入資産＋無料 BOOTH 候補探索** | 自律・技術 | **達成・検証済** | ローカル `.unitypackage` スキャン、VRCatalogue・boothitemmanager・MochiFitter 公開候補の 0 トークン取得と Vault 連携を純 Rust + DuckDB で実行（等価性テスト通過） |
| 6 | **通常適用（MA/Setup Outfit）・FaceEmo初期設定＆ ModBase 素体制御** | 自律・技術 | **達成・検証済** | `_kisekae` / `_sotai` 素体優先、既定衣装の自動除去＆個別保持、Modular Avatar Setup Outfit/Merge Armature の常時自動適用（著者設定保持）、FaceEmo 1.7.0 の常時導入とランチャー・コンポーネント・メニュー/FX初期設定（既存設定保持）、Prefab Variant 非破壊生成（`unity/Editor/Batch.cs` & `dbt/models/marts/mart_avatar_mod_bases.sql`） |
| 7 | **MochiFitter 変換＆混在コーデ** | 自律・技術 | **達成・検証済** | 衣装単位で「通常適用 / MochiFitter 変換」・順/逆 Profile 選択・混在コーデ保存と実行に対応（Issue #12 完了、`test_modbase_visual_qa_dbt.py` 通過） |
| 8 | **通常操作 0 トークン・追加費用 0** | 自律・技術 | **達成・検証済** | dbt 管理 30 モデル（SQL 32 ファイル）のうち 17 モデルをビルド時に [pipeline.json](../dbt/compiled/pipeline.json) へコンパイルし組込 DuckDB で実行。0 トークン提案・OKF v0.3 Vault 生成を LLM なしで実行 |
| 9 | **4 アングル外観・フィット QA** | 自律・技術 | **達成・検証済** | 正面・斜め・背面・足元の 4 方向プレビュー描画、ボーン未結合・Error Shader・接地・被覆漏れ検査、`外観OK（CAU準備完了へ）` 承認ゲートを実装・表示確認済 |
| 10 | **購入資産・履歴の非破壊保全** | 自律・技術 | **達成・検証済** | Prefab Variant + Copy-on-Write 採用、NSIS アンインストーラーで `RMDir /r` 禁止と `config.json` / `KaihenFactoryData` 非削除を強制（`test_nsis_installer_preserves_non_destructive_contract`） |
| 11 | **本人認証・購入・Upload 境界** | 自律・技術 | **達成・検証済** | BOOTH Library Manager・Unity Hub・VRChat SDK での本人操作を明示し代理操作を一切持たない。CAU 設定生成と `Unity (CAU) を開く` 導線まで実装済 |
| 12 | **配布・ライセンス・SBOM・媒体一式** | 自律・技術 | **達成・検証済** | SPDX 違反 0 件（285 クレート＋`vrc-get`）、SPDX 2.3 SBOM、NSIS インストーラー、ポータブル ZIP、商品画像/比較画像/紹介 MP4・WebP、[docs/booth-listing.md](booth-listing.md)、[SUPPORT.md](../SUPPORT.md) 完備 |
| 13 | **VRChat 実機着用（3 系統）＆商業公開** | **オーナー実機** | **未実施（外部ゲート）** | 実 VRChat クライアントでのアップロード・着用確認（Windows / Quest / iOS）、`[要確定]` 法務/価格項目記入、初見利用者実地テスト（下記 §4 参照） |

---

## 3. 7 軸実測データ（Windows 11 x64 ローカル実測 ＋ CI 証跡）

| 評価軸 | 実測値 / 状態 | 測定条件・根拠 |
| --- | --- | --- |
| **1. 行数（コード規模）** | Rust: 25,881 行 / dbt SQL: 3,750 行 / Unity C#: 3,555 行 / リリース・テスト Python: 4,885 行（参考用旧 Python CLI: 8,175 行は配布物に含まず） | `git ls-files` 集計（`src/**/*.rs`, `dbt/**/*.sql`, `unity/**/*.cs`, `scripts/*.py`, `tests/*.py`） |
| **2. ファイル数** | ソース・設定・テスト・ドキュメント一式: 89 ファイル（追跡対象、メディア 4 点＋購入者/運用文書 5 点含む） | `git ls-files` ＋ 本コミット追加分 |
| **3. 配布サイズ** | `kaihenfactory.exe`: **61,522,432 bytes** (約 58.67 MiB) / ポータブル ZIP: **22,433,245 bytes** (約 21.39 MiB) / `KaihenFactory-Setup.exe`: **16,148,560 bytes** (約 15.40 MiB) | `cargo build --locked --release` + `scripts/build_release_package.py`（NSIS LZMA 圧縮、開発ランタイム同梱 0 MiB） |
| **4. メモリ使用量** | GUI 起動安定時 WorkingSet: **212.92 MiB**（ピーク: **214.60 MiB**、Private: **291.95 MiB**） | Windows 11 上で `target/release/kaihenfactory.exe` を空設定で起動し 2.5 秒後に `GetProcessMemoryInfo` 計測 |
| **5. 起動・同期時間** | `check-setup`: **0.115〜0.117 秒** / `refresh-catalog`（1 パッケージ＋DuckDB＋コンパイル済 dbt SQL＋Vault 生成）: **4.356 秒** | Windows 11 ローカル SSD 上で `target/release/kaihenfactory.exe --task` 実行計測 |
| **6. ライセンス監査** | Rust クレート **285 件** ＋ 外部ツール **1 件**（`vrc-get` 1.9.2 MIT）→ **違反 0 件**（`ok: true`）、SPDX 2.3 SBOM (`sbom.spdx.json`)・`THIRD_PARTY_LICENSES.txt` 生成 | `scripts/audit_licenses_and_sbom.py`（コピーレフト・未検証ライセンス自動拒否） |
| **7. CI / テスト証跡** | Rust unit tests: **48 passed** (`cargo test --locked --release`) / Python テスト: **60 passed (31 subtests)** (`pytest -q`) / 配布 ZIP 整合: `verify_release_zip.py` 合格 / `pipeline.json` 差分 0 | コミット系譜: `97808a2` → `d3e4ee3` → `f537c94` → `addb549` → `73405ff` (CI Run `49820941096` Green) → 本コミット最新 CI Run |

---

## 4. オーナー実施待ちの外部実機ゲート（販売開始前の残作業）

以下は自動テスト・CI 環境では代替できない **オーナー本人の実機環境・法的判断が必要なゲート** です。

1. **VRChat 実機アップロード＆着用テスト（3 系統必須）**
   - [ ] **Windows PC 版**: 配布候補 `KaihenFactory-Setup.exe` から導入 → 通常衣装・MochiFitter 変換・混在コーデを生成 → 4 アングル QA 承認 → 本人 VRChat SDK ログイン＆Upload → VRChat `Avatars` メニューで着用確認
   - [ ] **Android / Quest 版**: `Android Build Support` 導入済み環境で Quest 対象を生成 → Upload（または `Build and Test New Build`）→ 実機/Android VRChat で着用確認
   - [ ] **iOS 版**: `iOS Build Support` 導入済み環境で iOS 対象を生成 → Upload → 実機で着用確認
   - 各テストで「候補バージョン」「配布 ZIP/Setup の SHA-256」「所要時間」「迷った画面・介入の有無」「Blueprint ID / Platform 成功状態」を記録する。
2. **`[要確定]` 法務・商業プレースホルダーの確定記入**
   - [ ] [TERMS.md](../TERMS.md)・[installer/EULA-ja.txt](../installer/EULA-ja.txt): 販売者・著作権者名義、サポート窓口、返金規定、準拠法・管轄
   - [ ] [SUPPORT.md](../SUPPORT.md): お問い合わせ窓口、対応時間目安、返金・キャンセル規定
   - [ ] [docs/booth-listing.md](booth-listing.md): 販売価格、販売者名義、連絡先、`SHA256SUMS.txt` ハッシュ転記
3. **初見ユーザー（18 歳相当・開発ツール未導入 Windows 11）による実地通しテスト**
   - [ ] 開発ツール・Python・Git・mise・Cargo・MSVC のない標準ユーザー環境で、口頭説明なしに BOOTH 配布物（`KaihenFactory-Setup.exe`）から VRChat 着用、さらに上書き更新・旧版戻し・アンインストール後のデータ残存までを完遂確認する。
4. **BOOTH 商品ページ公開**
   - [ ] CI で生成・来歴証明された単一リリース候補（`KaihenFactory-Setup.exe` / ポータブル ZIP / `SHA256SUMS.txt`）を BOOTH へ登録し、[docs/booth-listing.md](booth-listing.md) と [docs/media/](media/booth-showcase.webp) の公開素材を掲載して頒布開始。
