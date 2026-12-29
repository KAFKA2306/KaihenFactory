# KaihenFactory 販売可否・最終合格判定書（adjudicate）

本書は [MISSION.md](../MISSION.md) の「販売品質の完成条件」および「販売可否の判定」に基づき、KaihenFactory v0.1.0 の出荷準備状況を **隔離 fixture・回帰テスト・CI で検証済みの項目** と **オーナーによる実アセット・外部実機・法務確定ゲート** に区別して記録する最終判定書です。機能ごとの保証範囲は [docs/feature-guarantee.md](feature-guarantee.md)、Step D の実測と画面証跡は [docs/ux/ux-blueprint.md](ux/ux-blueprint.md) を正本とします。

> [!IMPORTANT]
> **総合判定: 条件付き合格（実装・隔離 fixture 実測・回帰テスト・CI ゲート通過 / 実アセット通し実測・外部実機・法務確定ゲート待ち）**
> 現行 UI、Step D の隔離合成 fixture 実測、公開メタデータ辞書、文書・画面証跡・回帰テストは整備済みです。
> ただし、実 BOOTH 購入・実アセットでの Unity Batchmode 実行・実 VRChat クライアントでの着用確認、初見の人間による実地観察、`[要確定]` の商業/法務項目が完了するまでは有償販売を開始しません。実験的機能を「確実にできる」と偽って販売しません。

---

## 1. オーナー確定方針との整合（Item #131）

| 決定事項 | 採用内容 | 実装・証跡 |
| --- | --- | --- |
| 配布・ライセンス形態 | **BOOTH 専売プロプライエタリ**（ソースと配布バイナリの頒布条件を分離） | [TERMS.md](../TERMS.md), [installer/EULA-ja.txt](../installer/EULA-ja.txt), [docs/booth-listing.md](booth-listing.md)（ルート `LICENSE` 不配置をテストで検証） |
| コード署名・真正性 | **暫定未署名ビルド ＋ `SHA256SUMS.txt` ＋ GitHub Actions 来歴証明** | [.github/workflows/verify.yml](../.github/workflows/verify.yml) (`attest-build-provenance`), SmartScreen 案内を [README.md](../README.md)・[installer/README-ja.txt](../installer/README-ja.txt) に明記 |
| ランタイム構成 | **実行時 Python 廃止 ＋ ビルド時 dbt SQL コンパイル ＋ `vrc-get` v1.9.2 (MIT) 外部固定** | `97808a2`, [dbt/compiled/pipeline.json](../dbt/compiled/pipeline.json), [scripts/audit_licenses_and_sbom.py](../scripts/audit_licenses_and_sbom.py) |
| UX・保証分類 | **Step 1 素体 → Step 2 4 区分衣装 → Step 3 自動準備・確認・公式送信。詳細・実験タブへログ・上級設定・Face Emo 実験設定を隔離。Face Emo 自動初期設定は実験的・任意、既存設定保全は保証** | [docs/feature-guarantee.md](feature-guarantee.md), [docs/ux/ux-blueprint.md](ux/ux-blueprint.md), Step D 実測・[仕様テスト](../tests/test_ux_docs.py) |

---

## 2. 完成条件 13 指標の達成判定マトリクス

| # | 完成指標 | 区分 | 状態 | 根拠・検証内容 |
| --- | --- | --- | --- | --- |
| 1 | **コマンド入力 0 回** | 自律・技術 | **維持・検証済** | ダブルクリック起動、`KaihenFactory-Setup.exe` / ポータブル `kaihenfactory.exe`、購入者向け [README.md](../README.md)・[SUPPORT.md](../SUPPORT.md) は GUI 操作のみを案内 |
| 2 | **開発環境 0・設定手動編集 0** | 自律・技術 | **検証済** | `PATH=C:\Windows\System32;C:\Windows` のクリーン環境で単体 `kaihenfactory.exe` の起動・純 Rust タスクを実測（`test_clean_path_standalone_exe_runs_without_python_uv_mise_git`） |
| 3 | **初回導入・環境診断・自動修復** | 自律・技術 | **隔離 fixture 検証済（実 Unity 環境は外部ゲート）** | 初回は「保存先を選ぶ」の単一カードで BOOTH フォルダ・作業フォルダを選択し初期同期（Step D 実測）。環境診断・修復・`vrc-get を自動導入` は「詳細・実験」タブに分離。実 Unity/VCC 環境での通し確認は未実施 |
| 4 | **中断・失敗時の GUI 内安全復旧** | 自律・技術 | **隔離 fixture 検証済** | 孤立 `.meta` のエラーカードで原因・再開条件・「再診断して修復」「フォルダを開く」「詳細・実験でログを見る」を表示。孤立ファイルが残る間はブロック維持、削除後に通常画面へ回復（Step D `measure_failure`、`step_c_orphan_meta_structured_error_card_parse_folder_and_repair_action`） |
| 5 | **購入資産＋無料 BOOTH 候補探索** | 自律・技術 | **一部検証（隔離 fixture・公開辞書）** | 公開メタデータのみの dbt 対応辞書を 0 トークンで決定的に参照し、4 区分・所持/未所持・未確認停止の投影を合成辞書で実測。実 BOOTH Library Manager の購入資産での通し確認は外部ゲート |
| 6 | **通常適用（MA/Setup Outfit）・Face Emo・ModBase 素体制御** | 自律・技術 | **実装・回帰テストあり（実アセット実行は実験的）** | 通常適用の実装と回帰テスト、ModBase の既定衣装除去・個別保持のテストはあるが、実アセットでの Unity Batchmode 出力は未実測。Face Emo は既存設定済み資産の保全（上書き・削除しない）を保証し、自動初期設定は実験的・任意として詳細・実験タブへ隔離 |
| 7 | **MochiFitter 変換＆混在コーデ** | 自律・技術 | **実験的（表示・回帰テストのみ）** | 4 区分表示と `MochiFitter変換（無料／有料プロファイル）`・変換元/先注記は Step D 実測と回帰テストで確認。実 MochiFitter・実アセットでの変換実行と混在コーデ出力は未実測 |
| 8 | **通常操作 0 トークン・追加費用 0** | 自律・技術 | **検証済** | dbt 管理モデルをビルド時に [pipeline.json](../dbt/compiled/pipeline.json) へコンパイルし組込 DuckDB で実行。カタログ同期・辞書参照・Vault 生成に外部 AI API 課金なし。CI でコンパイル済み SQL の差分を検査 |
| 9 | **4 アングル外観・フィット QA** | 自律・技術 | **表示契約は実測・実描画は実験的** | 確認画面の日本語 QA 要約・「外観OK（CAU準備完了へ）」・表情なし理由の表示契約は Step D の合成プレビューで実測し、回帰テストあり。実アセットでの 4 アングル描画・視覚 QA 生成・CAU 設定生成は未実測 |
| 10 | **購入資産・履歴の非破壊保全** | 自律・技術 | **検証済** | Prefab Variant + Copy-on-Write 採用、NSIS アンインストーラーで `RMDir /r` 禁止と `config.json` / `KaihenFactoryData` 非削除を強制（`test_nsis_installer_preserves_non_destructive_contract`） |
| 11 | **本人認証・購入・Upload 境界** | 自律・技術 | **境界 UI 検証済（実操作は本人）** | BOOTH Library Manager・Unity Hub・VRChat SDK での本人操作を明示し代理操作を持たない。4 境界カード、送信対象確認モーダル、「VRChat公式画面で送信開始」、着用確認表示を Step D で確認。実認証・実購入・実送信・実着用は外部ゲート |
| 12 | **配布・ライセンス・SBOM・媒体一式** | 自律・技術 | **整備済（最終候補は CI を正本）** | SPDX 監査・SBOM（2.3）・NSIS インストーラー・ポータブル ZIP・公開素材・[booth-listing.md](booth-listing.md)・[SUPPORT.md](../SUPPORT.md)・[feature-guarantee.md](feature-guarantee.md)・[ux-blueprint.md](ux/ux-blueprint.md) を整備。最終成果物のサイズ・ハッシュは CI の `candidate-<run_id>-1` と `SHA256SUMS.txt` を正本とする |
| 13 | **VRChat 実機着用（3 系統）＆商業公開** | **オーナー実機** | **未実施（外部ゲート）** | 実 VRChat クライアントでのアップロード・着用確認（Windows / Quest / iOS）、実アセットでの通し実測、初見の人間による実地観察、`[要確定]` 法務/価格項目記入（下記 §4 参照） |

---

## 3. Step D 時点の検証サマリ

旧版に記載していた固定のテスト件数・バイナリサイズ・メモリ値は、コードと文書の更新で古くなるため正本から外しました。最新の実行結果は CI の `Verify KaihenFactory` を正本とし、本書には実行済みの検証種別と限界だけを記録します。

| 検証 | 実行内容 | 状態・証跡 |
| --- | --- | --- |
| UX マニフェスト構造検証 | `ux_journey_check.py validate docs/ux/ux-journey-kaihenfactory.json` | **PASS**（14/14 stages proven、5 validation checks verified。PASS は実測・回帰テスト証跡に基づく） |
| GUI 実測・画面証跡 | 隔離合成 fixture で初回保存先選択、Step 1〜3、4 区分切替、区分内検索、境界カード、送信対象確認モーダル、着用確認表示、孤立 `.meta` 回復を実アプリで操作 | [docs/ux/ux-blueprint.md](ux/ux-blueprint.md) §4、[docs/ux/screenshots/](ux/screenshots/) 17 枚 |
| 初見観察 | 新規コンテキストの AI 代理に中立プロンプト「買った服をVRChatで着たい」のみを提示し約 12 操作で観察 | 明確さ約 5/10。費用ラベル不具合を修正・再実測し回帰 assertion 追加。残る改善候補は [docs/ux/ux-blueprint.md](ux/ux-blueprint.md) §5 に明記。**人間の初回実地観察は未実施の外部ゲート** |
| Rust テスト・ビルド | `cargo test --locked --release` / `cargo build --locked --release` | Step D ローカル実行: **130 passed, 0 failed**。CI `Verify KaihenFactory` でも同じコマンドを実行し、最新結果は CI ログを正本とする |
| Python テスト | CI 同等依存（`pytest==9.2.0`、`dbt-core==1.11.17`、`dbt-duckdb==1.11.1`、`duckdb==2.0.1`、`semver==3.0.4`）で `pytest -q` | Step D ローカル実行: **184 passed, 1 skipped, 44 subtests passed**。docs 回帰テスト [tests/test_ux_docs.py](../tests/test_ux_docs.py) を含む。CI でも再実行 |
| dbt コンパイル済み SQL | `compile_dbt.py` 実行後に `git diff --exit-code -- dbt/compiled/pipeline.json` | CI で差分 0 を検査。Step D は dbt SQL を変更していない |
| ビルド候補 | `Verify KaihenFactory` が候補 artifact と `candidate-manifest.json` を生成。commit SHA・workflow run・各配布物 SHA-256 を記録 | **候補 artifact のみ**。Release 公開は行わない |
| 同一候補の出荷判定 | `Publish evidence-verified candidate` が選択 run の manifest と Rust test/build・Python test・ローカル GUI・別 PC GUI の全証拠を照合 | `scripts/verify_candidate_evidence.py` が必須検査の失敗・未取得・候補不一致を拒否。通過時だけ Release を作成 |
| 実外部環境 | 実 BOOTH 購入/ダウンロード、実アセットでの Unity Batchmode 実行、実 Unity ライセンス認証、実 VRChat ログイン/Upload/着用 | **未実施（外部ゲート）**。隔離 fixture の成功を実環境の成功として扱わない |

---

候補証拠 JSON は `kaihenfactory-candidate-evidence/v1` とし、manifest と同じ `candidate_id`、完全な `commit_sha`、`workflow_run_id`、`artifact_sha256` を含めます。`checks` は `rust_test`、`rust_build`、`python_tests`、`gui_local`、`gui_external` がすべて `passed` の場合に限り通過します。別 PC 実測は候補 artifact を取得してから実行し、その実行証跡を同じ manifest identity に紐づけて workflow_dispatch に渡す必要があります。Item #574 の実 GUI 実測自体はこの変更では実行していません。

## 4. オーナー実施待ちの外部実機・法務ゲート（販売開始前の残作業）

以下は自動テスト・隔離 fixture・CI 環境では代替できない **オーナー本人の実機環境・法的判断が必要なゲート** です。

1. **実アセットでの通し実測と VRChat 実機アップロード＆着用テスト（3 系統必須）**
   - [ ] **実アセットでのアプリ内実行**: 実 BOOTH 購入資産を使い、通常適用・MochiFitter 変換・混在コーデ・再開・既存資産保全・4 アングル描画・視覚 QA 生成・CAU 設定生成の通し結果を確認する（現行分類は「実験的」。実測できた範囲だけを保証へ昇格する）。
   - [ ] **Windows PC 版**: 配布候補 `KaihenFactory-Setup.exe` から導入 → 実アセットで生成 → 4 アングル QA 承認 → 本人 VRChat SDK ログイン＆Upload → VRChat `Avatars` メニューで着用確認
   - [ ] **Android / Quest 版**: `Android Build Support` 導入済み環境で Quest 対象を生成 → Upload（または `Build and Test New Build`）→ 実機/Android VRChat で着用確認
   - [ ] **iOS 版**: `iOS Build Support` 導入済み環境で iOS 対象を生成 → Upload → 実機で着用確認
   - 各テストで「候補バージョン」「配布 ZIP/Setup の SHA-256」「所要時間」「迷った画面・介入の有無」「Blueprint ID / Platform 成功状態」を記録する。
2. **`[要確定]` 法務・商業プレースホルダーの確定記入**
   - [ ] [TERMS.md](../TERMS.md)・[installer/EULA-ja.txt](../installer/EULA-ja.txt): 販売者・著作権者名義、サポート窓口、返金規定、準拠法・管轄
   - [ ] [SUPPORT.md](../SUPPORT.md): お問い合わせ窓口、対応時間目安、返金・キャンセル規定
   - [ ] [docs/booth-listing.md](booth-listing.md): 販売価格、販売者名義、連絡先、`SHA256SUMS.txt` ハッシュ転記
3. **初見ユーザー（開発ツール未導入の Windows 11）による実地通しテスト**
   - [ ] Step D では新規コンテキストの AI 代理観察のみ実施済み。これは人間の初見テストの代替ではない。開発ツール・Python・Git・mise・Cargo・MSVC のない標準ユーザー環境で、口頭説明なしに BOOTH 配布物（`KaihenFactory-Setup.exe`）から実 VRChat 着用、さらに上書き更新・旧版戻し・アンインストール後のデータ残存までを完遂確認する。
4. **BOOTH 商品ページ公開**
   - [ ] CI で生成・来歴証明された単一リリース候補（`KaihenFactory-Setup.exe` / ポータブル ZIP / `SHA256SUMS.txt`）を BOOTH へ登録し、[docs/booth-listing.md](booth-listing.md) と [docs/media/](media/booth-showcase.webp) の公開素材、および `[要確定]` 確定値を掲載して頒布開始。
