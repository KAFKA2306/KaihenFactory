# KaihenFactory 体験の実測と画面証跡

最終更新: 2026-12-22

本書は、KaihenFactory の現行 UI（Step 1 素体 → Step 2 4 区分衣装 → Step 3 自動準備・確認・公式送信）と、Step D で実行した実測・目視確認・初見観察の証跡を固定する as-built 文書です。設計時の未実装計画ではなく、実装済みの画面と実行した証拠だけを記録します。

## 0. 正本と検証方法

- **機能保証の正本**: [docs/feature-guarantee.md](../feature-guarantee.md)（保証する／実験的／非対応・未完成の分類と根拠）
- **ジャーニーマニフェスト**: [ux-journey-kaihenfactory.json](ux-journey-kaihenfactory.json)（`kafstyler-ux-journey/v3`、7 ストーリー、14 ステージ、45 機能、5 検証チェック）
- **UI 反応・待ち時間の実測証跡**: [ux-feel-measurements.md](ux-feel-measurements.md)（`feedback_sla` と `selection_feel` の `source_evidence`）
- **構造検証**: Kafstyler `7876f45` 以降の `ux_journey_check.py validate docs/ux/ux-journey-kaihenfactory.json --root . --require-feel` が `PASS`（14/14 stages proven、5 checks verified、feel_checks=verified_required）であること
- **ドキュメント回帰テスト**: `tests/test_ux_docs.py` が本ブループリント・マニフェスト・実測記録・スクリーンショット・正本表・各文書の整合を検査
- **CI**: `.github/workflows/verify.yml` の `Verify KaihenFactory`（新規ワークフローは追加しない）

> **ボタン名と送信経路**: 以下の撮影・計測は、連続アップロードツールを使っていた版で行った。画像と記録には旧ボタン名が残る。現行のボタンは「VRChat SDKで開く」で、送信は本人がVRChat SDKの「Build & Publish」で行う。

> **証跡の来歴と限界（重要）**: Step D の実測は、実アプリを隔離した**合成 fixture**（偽 `APPDATA` / `LOCALAPPDATA` / `USERPROFILE`、合成カタログ、合成プレビュー PNG、テスト用 `.meta`）で操作したものです。実 BOOTH の購入・ダウンロード、実アセットでの Unity Batchmode 変換、Unity ライセンス認証、VRChat ログイン・アップロード・実機着用は行っていません。したがって「実アプリで画面と契約を確認した証跡」であり、実外部サービス・実アセットの通し成功証明ではありません。個人パスやアカウント識別子は本書に含めません。

## 1. As-built の体験骨格

### 1.1 画面の流れ

1. **初回起動**: 「STEP 1 — はじめに: 保存先を選ぶ」の単一案内カードで、BOOTH フォルダと作業フォルダ（既定または任意）をネイティブのフォルダ選択で設定し、同期完了後に主画面へ進みます。
2. **主画面 STEP 1 — どの素体で着る？（Unity は開きません）**: 登録済み素体をカードで選びます。素体未登録時は「素体を登録する」が単一の主 CTA です。
3. **主画面 STEP 2 — どの服を着る？**: 4 区分タブ（通常無料／通常有料／MochiFitter無料対応／MochiFitter有料対応）と、その直下に常時表示する 1 行ヘルプ「通常はそのまま着られ、MochiFitter対応は変換プロファイルの無料／有料で分かれます（衣装の価格ではありません）。」、区分内検索。カードは所持状態と費用ラベルを一致させ、所持済みは「この服を試す」、未所持は「BOOTHで購入」、未所持候補・対応未確認停止は区分タブ外の共通一覧で「理由を見る」を表示します。再編集時は上部バナーに「置換保存」「キャンセル」を表示します。
4. **主画面 STEP 3 — 自動で準備して確認します（Unity 編集画面は表示しません）**: 進捗・日本語の視覚 QA 要約・確認角度（正面／斜め／背面／足元／表情）・表情プレビューが無い場合の理由・「着せ替えを確認」を表示します。外部確認（本人操作）、送信対象確認モーダル、送信境界、着用確認境界を経由し、着用記録後は「同じ素体で次の服を着る」へ進みます。
5. **詳細・実験タブ**: 生ログ、上級設定、履歴、実験機能、ローカル URL ダウンロード予約、Face Emo 自動設定（実験的・任意）を主画面から隔離しています。既存の Face Emo 設定済み資産は自動処理で上書き・削除しません。

### 1.2 14 ジャーニーステージの実行証跡

マニフェストの全 14 ステージに `proof_ref`（`kind: command_test`、`proven: true`）を設定しています。以下は各ステージの根拠と限界の要約です（詳細は JSON の `proof_ref.ref`）。

| ステージ | 役割 | 実行した主な証拠 | 明示した限界 |
| --- | --- | --- | --- |
| `st_trigger` | Step 1 開始・初回保存先 | `step_c_first_run_onboarding...`, `step_b_main_first_run...`、`measure_happy_phase1`/`measure_happy_full`、`first-run.png`・`step-1-avatar.png` | 実 BOOTH 資産・新規素体の Unity 取り込みは未実行 |
| `st_choose` | 4 区分衣装選択 | `step_b_main_four_tiers...`, `step_c_unowned_4tier...`, `measure_happy_full`, `measure_search`, `step-2-*.png` | 合成辞書・合成プレビューのみ |
| `st_payment` | BOOTH 購入境界 | `step_c_unowned_4tier...`, `step_c_boundary_cards...`, `step-2-ready-free.png`, `step-3-boundary.png` | 実購入・DL・保存検知は未実行 |
| `st_resume_payment` | 購入後再開 | `step_c_unowned_4tier...`, `step_c_boundary_cards...`, Step D 合成境界表示 | 実 BOOTH 保存検知からの自動再開は未実行 |
| `st_execute` | 自動準備 | `step_b_main_step3...`, `step_b_advanced_isolation...`, `step_c_upload_guidance...`, `step-3-review.png` | 実 Unity Batchmode・MochiFitter 変換・依存検証は未実行 |
| `st_verify_preview` | 確認・視覚 QA | `step_b_main_step3...`, `gallery_upload_labels...`, `item212_gallery_unavailable...`, `step-3-review.png` | プレビューは合成 PNG。実 4 アングル描画は未実行 |
| `st_recovery` | 孤立 `.meta` 等の回復 | `measure_failure`（9.21s/5.53s/8.49s、修正後は stderr の `KAIHEN_PROGRESS: (1/5)`〜`(5/5)` を工程バーへ反映）, `step_c_orphan_meta...`, `failure-orphan-meta.png`, `failure-orphan-recovered.png` | 合成孤立 `.meta` のみ |
| `st_consent` | ライセンス・ログイン境界 | `step_c_boundary_cards...`, `measure_happy_full` 境界/モーダル, `step-3-boundary.png`, `step-3-publish-confirm.png` | 実 Unity 認証・VRChat ログインは未実行 |
| `st_resume_consent` | 認証後の再確認 | `step_c_boundary_cards...`, Step D の「再診断して確認」表示、AI 代理の同ボタン操作観察 | 実際の認証状態変化は未実行 |
| `st_publish` | 公式送信境界 | `step_c_boundary_cards...`, `measure_happy_full` の「VRChat送信対象の確認」モーダル, `step-3-publish-confirm.png` | Unity 起動・VRChat Upload は押していない |
| `st_resume_publish` | 送信結果表示 | `step_c_boundary_cards...`, `measure_happy_full` の「送信確認済み」「送信結果を再照合」, `step-3-wear-confirmed.png` | 実 VRChat 送信結果照合は未実行 |
| `st_wear` | 実機着用確認境界 | `step_c_boundary_cards...`, `record_wear_confirmation...`, `step-3-wear-confirmed.png` | 実 VRChat 着用は未実行 |
| `st_resume_wear` | 着用記録・次回 | `step_c_boundary_cards...`, `record_wear_confirmation...`, `measure_happy_full` の「同じ素体で次の服を着る」 | 実記録操作・実 VRChat セッションは未実行 |
| `st_outcome` | 完了サマリ・次回 | `step_c_boundary_cards...`, `step_b_main_step3...`, `measure_happy_full` 着用確認表示 | 実 BOOTH→Unity→VRChat の通し完遂は未実行 |

## 2. GUI スクリーンショット証跡

すべて隔離した合成 fixture で実アプリを foreground 描画して撮影した画面です。個人環境のパス・購入履歴・アカウント情報は含みません。

### 初回・Step 1・Step 2

- 初回保存先選択: [screenshots/first-run.png](screenshots/first-run.png)
- Step 1 素体選択: [screenshots/step-1-avatar.png](screenshots/step-1-avatar.png)
- 通常無料（所持済み「無料・今すぐ」／未所持「無料・BOOTHで入手」）: [screenshots/step-2-ready-free.png](screenshots/step-2-ready-free.png)
- 通常有料（未所持「有料・BOOTHで購入」）: [screenshots/step-2-ready-paid.png](screenshots/step-2-ready-paid.png)
- MochiFitter 無料対応: [screenshots/step-2-adapt-free.png](screenshots/step-2-adapt-free.png)
- MochiFitter 有料対応: [screenshots/step-2-adapt-paid.png](screenshots/step-2-adapt-paid.png)
- 未確認・非対応の停止と「理由を見る」: [screenshots/step-2-unconfirmed-reason.png](screenshots/step-2-unconfirmed-reason.png)
- 区分内検索（「サマー」入力）: [screenshots/step-2-search.png](screenshots/step-2-search.png)
- 4 区分一覧（Step D 修正後ビルドで再撮影。4 区分タブ、所持済み通常無料「無料・今すぐ」／未所持通常無料「無料・BOOTHで入手」）: [screenshots/step-2-four-tiers.png](screenshots/step-2-four-tiers.png)

### Step 3・境界・完了

- 確認画面（外観要確認・QA 要約・表情なし理由・外観OK）: [screenshots/step-3-review.png](screenshots/step-3-review.png)
- 再編集バナーと警告（Step C 撮影）: [screenshots/step-3-reedit-warnings.png](screenshots/step-3-reedit-warnings.png)
- 送信前の外部確認・送信境界: [screenshots/step-3-boundary.png](screenshots/step-3-boundary.png)
- 「VRChat送信対象の確認」モーダル: [screenshots/step-3-publish-confirm.png](screenshots/step-3-publish-confirm.png)
- 送信確認済み・着用確認表示: [screenshots/step-3-wear-confirmed.png](screenshots/step-3-wear-confirmed.png)

### 失敗回復・詳細・実験

- 孤立 `.meta` エラーカード（原因・再開条件・再診断/フォルダ/ログ）: [screenshots/failure-orphan-meta.png](screenshots/failure-orphan-meta.png)
- 孤立 `.meta` 削除後の回復: [screenshots/failure-orphan-recovered.png](screenshots/failure-orphan-recovered.png)
- 詳細・実験タブ 1280×720（上級設定・Face Emo 実験設定・ログ分離）: [screenshots/advanced-1280x720.png](screenshots/advanced-1280x720.png)

## 3. Item 304 GUI 監査 10/10 の完了表

Item 304 の 10 件は、主経路・初見の分かりやすさ・失敗回復の信頼土台として扱い、Step B/C の実装と Step D の実測・回帰テストで解消または再設計に吸収しました。

| ID | 監査指摘 | 現行の処置 | 実行証跡 |
| --- | --- | --- | --- |
| P0-1 | 再編集時の置換対象・置換ラベル・キャンセルがない | Step 3 上部バナーに置換対象・「置換保存」「キャンセル」を常設し、キャンセルで既存履歴を保持 | `step_b_main_reedit_banner_replace_save_and_cancel_preserve_history`, `reedit_of_unconfirmed_request_preserves_supersedes_selection_id`, [step-3-reedit-warnings.png](screenshots/step-3-reedit-warnings.png) |
| P0-2 | 実行不可理由が単一テキストで未達チェックリスト・ジャンプがない | 主画面に「あと必要なこと」の箇条書きと該当アクションへの遷移を表示 | `step_b_main_unmet_checklist_lists_all_conditions_with_direct_actions`, `step_b_main_first_run_has_single_primary_cta_and_no_developer_chrome` |
| P1-1 | 視覚 QA が折りたたみ初期閉・生コード `[rule]` 等を表示 | 主画面は日本語要約を初期表示し、生の内部コードを出さない。詳細・実験に分離 | `step_b_main_step3_progress_plain_qa_official_upload_and_error_card`, `step_b_advanced_isolation_face_emo_optional_deletions_and_main_text_inputs`, [step-3-review.png](screenshots/step-3-review.png) |
| P1-2 | 孤立 `.meta` エラーが原因・修復先を示さない | 原因・再開条件・「再診断して修復」「フォルダを開く」「詳細・実験でログを見る」をエラーカードに表示。孤立ファイルが残る間はブロック維持、削除後に回復 | Step D `measure_failure`（9.21s/5.53s/8.49s）, `step_c_orphan_meta_structured_error_card_parse_folder_and_repair_action`, [failure-orphan-meta.png](screenshots/failure-orphan-meta.png), [failure-orphan-recovered.png](screenshots/failure-orphan-recovered.png) |
| P1-3 | 無効化された「Unity Batchmode のみ再開」の理由がホバー専用 | 無効ボタン自体を主画面から削除し、自動再開＋常時表示のエラーカードへ一本化 | `step_b_advanced_isolation_face_emo_optional_deletions_and_main_text_inputs`, [step-1-avatar.png](screenshots/step-1-avatar.png) |
| P1-4 | 再編集が左パネルのみでタブ・フォーカス・バナーがない | Step 3 へ直接遷移し、上部バナー・フォーカス/スクロール先頭を固定 | `step_b_main_reedit_banner_replace_save_and_cancel_preserve_history`, `step-3-reedit-warnings.png` |
| P2-1 | 内部用語・英語・生タグの露出 | 主画面は日本語ラベルと要約にし、生ログ・内部コードは詳細・実験のみに隔離。Step D の主画面実測でも生タグなし | `step_b_main_step3_progress_plain_qa_official_upload_and_error_card`, `step_b_advanced_isolation_face_emo_optional_deletions_and_main_text_inputs`, [step-1-avatar.png](screenshots/step-1-avatar.png), [step-3-review.png](screenshots/step-3-review.png) |
| P2-2 | `.replace` 連鎖による場当たり的文言補正 | アップロード案内をコード駆動の整形に一元化し、`.replace` 連鎖の契約テストを追加 | `step_c_upload_guidance_is_code_driven_without_replace_chain` |
| P2-3 | 「▲ 要対応」が空のとき初期閉・非表示 | 折りたたみ常設をやめ、未達チェックリスト・常時表示のエラーカード・境界カードへ統合 | `step_b_main_unmet_checklist_lists_all_conditions_with_direct_actions`, `step_b_main_step3_progress_plain_qa_official_upload_and_error_card`, [step-3-boundary.png](screenshots/step-3-boundary.png) |
| P2-4 | GUI スクリーンショット目視確認のプロセスが未強制 | Step D の実測チェックリストと 17 枚の画面証跡を `docs/ux/` に固定し、docs 回帰テストで欠落・古い文言・未証明ステージを検査 | 本書 §2・§4、`tests/test_ux_docs.py`、`ux_journey_check.py validate docs/ux/ux-journey-kaihenfactory.json` |

## 4. Step D 実測結果（実アプリ・隔離合成 fixture）

計測時間は UI オートメーションのポーリング・OCR・フォーカス待ちを含む実測値であり、性能ベンチマークではありません。

| 実測 | 操作・結果 | 証跡 |
| --- | --- | --- |
| 初回保存先選択（`measure_happy_phase1`） | 6 クリック＋パス入力 2 回で BOOTH フォルダ・作業フォルダを設定。起動→初回画面 5.88 秒、BOOTH フォルダ選択（ネイティブダイアログ待ち含む）41.32 秒、作業フォルダ選択→同期完了 5.93 秒、起動→同期完了合計 90.87 秒。設定ファイルへの保存を確認 | [first-run.png](screenshots/first-run.png)、`docs/feature-guarantee.md` |
| 主画面 Step 1〜Step 2（`measure_happy_full`） | 素体カードから「この素体で着る」1 クリックで Step 2 へ遷移（検出まで 5.75 秒）。4 区分を順に切替（6.47 / 5.85 / 6.09 / 5.68 秒）。所持済み無料「無料・今すぐ」、未所持無料「無料・BOOTHで入手」、未所持有料「有料・BOOTHで購入」、MochiFitter 無料/有料プロファイル注記を確認 | [step-1-avatar.png](screenshots/step-1-avatar.png)、[step-2-ready-free.png](screenshots/step-2-ready-free.png)、[step-2-ready-paid.png](screenshots/step-2-ready-paid.png)、[step-2-adapt-free.png](screenshots/step-2-adapt-free.png)、[step-2-adapt-paid.png](screenshots/step-2-adapt-paid.png)、[step-2-four-tiers.png](screenshots/step-2-four-tiers.png)、[step-2-unconfirmed-reason.png](screenshots/step-2-unconfirmed-reason.png) |
| 区分内検索（`measure_search`） | 通常無料タブの検索欄へ「サマー」を設定（5.69 秒）し、一致カード「無料サマーワンピース」が表示されることを確認。未所持候補・対応未確認停止の共通セクションは区分タブ外に残ることを確認（空結果文言は未実測） | [step-2-search.png](screenshots/step-2-search.png) |
| Step 3 確認・境界・着用（`measure_happy_full`） | 合成プレビューで「外観要確認」、日本語 QA 要約、表情プレビューなし理由、主 CTA「着せ替えを確認」を確認。送信準備完了の fixture で「CAU準備完了」「送信は取り消せません。新規は非公開で保存されます。」「VRChatに送る」を確認し、「VRChat送信対象の確認」モーダルを開いて「送信対象から外す」「この1件を確認して Unity (CAU) を開く」「キャンセル」を確認（Unity 起動は押していない）。`upload_confirmed_cau` fixture で「送信確認済み」「VRChatで実際に着用できたら記録」「同じ素体で次の服を着る」を確認 | [step-3-review.png](screenshots/step-3-review.png)、[step-3-boundary.png](screenshots/step-3-boundary.png)、[step-3-publish-confirm.png](screenshots/step-3-publish-confirm.png)、[step-3-wear-confirmed.png](screenshots/step-3-wear-confirmed.png) |
| 失敗回復（`measure_failure`） | 合成孤立 `.meta`（`Assets/Outfit/old.prefab.meta`）で、起動→エラー検出 9.21 秒、孤立ファイルが残る状態の「再診断して修復」は 5.53 秒でブロック維持、削除後の「再診断して修復」は 8.49 秒で通常画面へ回復しエラーカードが消滅 | [failure-orphan-meta.png](screenshots/failure-orphan-meta.png)、[failure-orphan-recovered.png](screenshots/failure-orphan-recovered.png) |
| 初見観察（AI 代理） | ソース・設定・テストを読まない新規コンテキストの AI に中立プロンプト「買った服をVRChatで着たい」のみを提示し、実アプリを約 12 回の安全な UI 操作で観察。明確さは 10 点中約 5 点。4 区分切替、詳細・実験への往復、理由展開、再診断、QA 要約展開を実施 | 本書 §5、`docs/feature-guarantee.md` §4、マニフェスト `first_timer_clarity` |

### 4.1 初見観察で発見し修正した不具合

未所持の通常無料カードが所持済みと同じ「無料・今すぐ」と表示され、未所持の通常有料カードの費用ラベルが所有状態を反映していませんでした。`MainTier::cost_label(is_owned)` を所有状態対応に修正し、未所持無料を「無料・BOOTHで入手」、未所持有料を「有料・BOOTHで購入」、所持済みを「無料・今すぐ」「有料・所持済み」に統一しました。回帰 assertion を追加し、修正後のビルドで Step D の 4 区分実測と画面証跡を再取得しています。また、Step C の旧撮影だった `docs/ux/screenshots/step-2-four-tiers.png` に修正前の「無料・今すぐ」が未所持カードに残っていたため、修正後ビルド＋同一隔離 fixture（`step2`）で 4 区分画面を再撮影して差し替えました（4 区分タブ、所持済み「無料・今すぐ」／未所持「無料・BOOTHで入手」を確認）。

Kafstyler v3 feel gate の試行で見つかった 2 点も修正しました。1 点目は、4 区分タブの直下に常時表示の 1 行ヘルプ（「通常はそのまま着られ、MochiFitter対応は変換プロファイルの無料／有料で分かれます（衣装の価格ではありません）。」）を追加し、`step_b_main_four_tiers_search_unconfirmed_fail_closed_and_owned_cta` で初期表示とタブ切替後の両方を回帰検査するようにしました。2 点目は、`check-setup` / `check-setup --fix`（GUI の「再診断して確認」「再診断して修復」）が stderr へ `KAIHEN_PROGRESS: (1/5)`〜`(5/5)`（修復中の VPM 準備は `(2/5)` 付き）を逐次出力し、GUI がこれを `工程 n/5` の進捗バーへ反映するようにしました。stdout は診断 JSON のまま維持し、Python/Rust 双方の回帰テストで確認しています。UI acknowledgement の実測値は [ux-feel-measurements.md](ux-feel-measurements.md) に記録しました。

## 5. 未解消の改善候補と人間ゲート

### 5.1 初見観察で残った改善候補（未修正・正直な記録）

以下は Step D 時点で修正していない既知の分かりにくさです。できていないことを成功として扱わず、次回改善の候補として残します。

- Step 3 が起動時・衣装切替時に前回の準備結果を表示しており、現在の Step 2 選択と一致しているように見えない。
- 上部の「環境診断: 準備完了」と Step 3 の「Unityライセンス: 未認証」が併存し、何が完了しているのか分かりにくい。
- 「VRChatログイン: 公式画面で確認」が未ログイン・確認待ちのどちらか読み取りにくい。
- 「対応未確認」バッジが、確認済みの非対応や費用未確認の行にも使われ、停止理由の種類が伝わりにくい。
- 未所持候補・対応未確認停止の共通セクションが区分タブの外に常時表示される理由が説明されていない。
- 購入済み衣装が一覧に無いときの再同期案内が主画面に不足している。
- 主画面・詳細画面に Vault / dbt / CAU / MochiFitter / Prefab などの専門用語が残り、「素体」と「アバター」の用語も混在している。
- 理由展開テキストの折り返しが細く読みにくい箇所がある。
- 詳細・実験タブの情報量が多く、準備完了・作成済み・未作成の関係が重複して見える。

### 5.2 未実施の人間ゲートと実環境ゲート

- **初見の人間による実地観察**: Step D では AI 代理観察のみ実施しました。口頭説明なしの人間による実地テストは未実施であり、完了と主張しません。
- **実外部環境での通し実測**: 実 BOOTH 購入・ダウンロード、実アセットでの通常適用／MochiFitter 変換／混在コーデ／再開／資産保全、実 Unity Batchmode の 4 アングル描画・視覚 QA 生成、VRChat SDK への引き渡し、実 VRChat（Windows / Quest / iOS）でのアップロード・実機着用は未実施です。詳細は [docs/release-readiness.md](../release-readiness.md) を参照してください。
- **商業・法務プレースホルダー**: `[要確定]` の価格・販売者名義・サポート窓口・返金規約・準拠法はオーナー確定待ちです。

## 6. 正本文書との対応

| 関心 | 正本 |
| --- | --- |
| 何を保証し、何が実験的で、何が未完成か | [docs/feature-guarantee.md](../feature-guarantee.md) |
| 利用者向けの使い方 | [README.md](../../README.md) |
| 購入者サポート | [SUPPORT.md](../../SUPPORT.md) |
| BOOTH 商品ページ草案 | [docs/booth-listing.md](../booth-listing.md) |
| 販売可否・オーナーゲート | [docs/release-readiness.md](../release-readiness.md) |
