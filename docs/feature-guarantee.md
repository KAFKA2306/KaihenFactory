# KaihenFactory 機能保証一覧（正本）

最終更新: 2026-12-22（Step D 実測・隔離 fixture 検証）

本書は KaihenFactory が「何を確実にできると言えるか」「何が実験的か」「何ができていないか」を示す**唯一の正本**です。README・BOOTH 商品ページ・販売可否判定書・サポート方針は、本書の分類と矛盾する保証をしません。

## 分類の定義

| 分類 | 定義 |
| --- | --- |
| **保証する（確実にできる: 実機検証＋回帰テスト＋CI あり）** | 実アプリを Windows 11 上で操作して確認した実機検証があり、同じ契約を守る回帰テストがリポジトリにあり、そのテストが GitHub Actions `Verify KaihenFactory` で実行されているもの。 |
| **実験的（できたことがある）** | 実装と自動テスト、または過去の動作実績はあるが、実アセット・実 Unity・実 BOOTH・実 VRChat を使った通し実測が未実施、または依存する外部環境・上級機能のため安定保証できないもの。主画面の必須条件や販売必須条件にはしない。 |
| **非対応・未完成（できてない）** | 現行 UI に入口がない・削除済み・意図的に自動化しない・実装が未完成のもの。 |

> **実機検証の範囲（重要）**: Step D の実機検証は、実アプリを隔離した合成 fixture（偽 `APPDATA` / `LOCALAPPDATA` / `USERPROFILE`、合成カタログ、合成プレビュー PNG、テスト用の `.meta` ファイル）で操作したものです。実際の BOOTH 購入・ダウンロード、実アセットでの Unity Batchmode 変換、Unity ライセンス認証、VRChat ログイン・アップロード・実機着用は行っていません。これらは外部境界または実機ゲートであり、保証範囲に含めません。
>
> Step D の実測記録とスクリーンショットは [docs/ux/ux-evidence.md](ux/ux-evidence.md) と [docs/ux/screenshots/](ux/screenshots/) にあります。CI の実行内容は [.github/workflows/verify.yml](../.github/workflows/verify.yml) を参照してください。

## 1. 保証する（確実にできる: 実機検証＋回帰テスト＋CI あり）

| 機能 | 分類 | 保証する範囲・境界 | 根拠（実機検証 / 回帰テスト / CI） |
| --- | --- | --- | --- |
| 初回起動の保存先選択（BOOTH フォルダ・作業フォルダ・既定フォルダ）と初期同期の開始 | **保証する** | 初回画面に単一の案内カードが出ること、ネイティブのフォルダ選択で保存先を設定できること、同期完了後に主画面へ移ること。BOOTH のログイン・購入・ダウンロードは BOOTH Library Manager での本人操作。 | 実機: `docs/ux/screenshots/first-run.png`、Step D `measure_happy_phase1`（6 クリック＋パス入力 2 回、自動操作待ち時間込みで起動〜同期完了を計測）。回帰: `step_c_first_run_onboarding_is_one_card_with_inline_folder_picker_and_no_advanced_detour`、`setup_and_vault_non_destructive_and_scheduler_xml`。CI: `Verify KaihenFactory`。 |
| Step 1 の素体選択・再利用（登録済み素体カード、初回登録 CTA、Unity 編集画面を開かない案内） | **保証する** | 登録済み素体を 1 クリックで選び、Step 2 へ進めること。新しい素体の実 `.unitypackage` 取り込み・Unity 検査そのものは実素材での通し実測をしていないため、下記「実験的」の実行系に含まれる。 | 実機: `docs/ux/screenshots/step-1-avatar.png`、Step D `measure_happy_full`（1 クリックで Step 2 見出しと「ミルティナ（テスト用）」選択状態を確認）。回帰: `step_b_main_first_run_has_single_primary_cta_and_no_developer_chrome`、`step_b_main_four_tiers_search_unconfirmed_fail_closed_and_owned_cta`。CI: `Verify KaihenFactory`。 |
| Step 2 の 4 区分衣装表示（通常無料／通常有料／MochiFitter 無料対応／MochiFitter 有料対応） | **保証する** | 4 つの区分タブが表示され、カードに区分・ルート・所持状態（所持済み／未所持）・費用区分が表示されること。費用ラベルは所持状態と一致し、所持済みの通常無料は「無料・今すぐ」、未所持の通常無料は「無料・BOOTHで入手」、所持済みの通常有料は「有料・所持済み」、未所持の通常有料は「有料・BOOTHで購入」と表示すること（MochiFitter 対応は「MochiFitter変換（無料／有料プロファイル）」に所持済み時のみ「・所持済み」を付ける）。所持済みには「この服で着る」、未所持には「BOOTHで購入」を出すこと。BOOTH の購入処理は外部。 | 実機: `docs/ux/screenshots/step-2-ready-free.png`・`step-2-ready-paid.png`・`step-2-adapt-free.png`・`step-2-adapt-paid.png`・`step-2-four-tiers.png`（Step D 修正後ビルド＋同一隔離 fixture で再撮影）、Step D `measure_happy_full`（全 4 タブを実操作で切替え、所持済み無料「無料・今すぐ」・未所持無料「無料・BOOTHで入手」・未所持有料「有料・BOOTHで購入」を確認）。回帰: `step_b_main_four_tiers_search_unconfirmed_fail_closed_and_owned_cta`、`step_c_unowned_4tier_projection_payment_wait_resume_and_fail_closed_tiering`（所持／未所持の費用ラベルと未所持カードの誤表示拒否を含む）。CI: `Verify KaihenFactory`。 |
| Step 2 の未確認・非対応停止表示と「理由を見る」 | **保証する** | 未確認・非対応の衣装を自動実行可能な 4 区分に混ぜず、「対応未確認」「非対応」「未所持」と停止理由の展開導線を表示すること。理由の公開情報取得自体はネットワーク・辞書の状態に依存する。 | 実機: `docs/ux/screenshots/step-2-unconfirmed-reason.png`、Step D `measure_happy_full`（理由ボタンと「対応や費用が未確認の衣装は自動では進めません」を確認）。回帰: `step_b_main_four_tiers_search_unconfirmed_fail_closed_and_owned_cta`、`step_c_unowned_4tier_projection_payment_wait_resume_and_fail_closed_tiering`、`public_source_errors_fail_closed_with_source_unavailable`。CI: `Verify KaihenFactory`。 |
| Step 2 の区分内検索 | **保証する** | 選択中の区分内だけで衣装名を絞り込めること（区分をまたいで混ざらないこと）。未所持候補・対応未確認停止の共通セクションは区分タブの外に表示される。 | 実機: Step D `measure_search`（検索欄に「サマー」を実入力し、通常無料タブの一致カード `無料サマーワンピース` のみ表示されることを確認。空結果文言と未確認共通セクションの検索挙動は未実測）。回帰: `filter_and_search_cache_behaves_deterministically`、`step_b_main_four_tiers_search_unconfirmed_fail_closed_and_owned_cta`。CI: `Verify KaihenFactory`。 |
| 再編集バナー・「置換保存」・「キャンセル」 | **保証する** | 再編集時に上部バナーで置換対象を示し、置換保存またはキャンセルを選べること。キャンセルで既存履歴を破壊しないこと。 | 実機: `docs/ux/screenshots/step-3-reedit-warnings.png`（Step C 実アプリ撮影）。回帰: `step_b_main_reedit_banner_replace_save_and_cancel_preserve_history`、`reedit_of_unconfirmed_request_preserves_supersedes_selection_id`。CI: `Verify KaihenFactory`。 |
| Step 3 の確認画面表示契約（進捗・日本語視覚 QA 要約・4 アングル枠・表情なし理由・「着せ替えを確認」） | **保証する** | 確認画面で日本語の要約、警告の初期表示、生コードを出さないこと、プレビューが無い表情は偽の行を出さず理由を表示すること、外観 OK の主 CTA を表示すること。実際の 4 アングル描画・視覚 QA 生成の実行は「実験的」を参照。 | 実機: `docs/ux/screenshots/step-3-review.png`、Step D `measure_happy_full`（外観要確認、QA 要約、表情プレビューなし理由、主 CTA を確認）。回帰: `step_b_main_step3_progress_plain_qa_official_upload_and_error_card`、`gallery_upload_labels_use_rule_based_display_name_and_confirmation_state`、`item212_gallery_unavailable_expression_shows_reason_and_hides_fake_rows`。CI: `Verify KaihenFactory`。 |
| 4 境界カード（BOOTH 購入待ち／認証・ログイン・公開範囲／送信開始確認／着用確認）と公式画面への委譲 | **保証する** | 各境界で、本人が公式画面で行うこと・再開条件・取り消せない旨・新規は非公開既定を表示し、送信対象確認モーダルを開けること。着用記録後に「同じ素体で次の服を着る」を表示すること。実際の送信・ログイン・購入・着用は代行しない。 | 実機: `docs/ux/screenshots/step-3-boundary.png`・`step-3-publish-confirm.png`・`step-3-wear-confirmed.png`、Step D `measure_happy_full`（モーダルを開き、`VRChat送信対象の確認`、送信対象から外す／この 1 件を確認して開く／キャンセルを確認。Unity 起動は押していない。画像は旧ボタン名の版で撮影）。回帰: `step_c_boundary_cards_legal_reverify_irreversible_reconcile_and_physical_verify`、`record_wear_confirmation_logs_event_idempotently_and_fails_closed`。CI: `Verify KaihenFactory`。 |
| 失敗回復（孤立 `.meta` エラーカード、原因・再開条件・「再診断して修復」・「フォルダを開く」・「詳細・実験でログを見る」） | **保証する** | 孤立 `.meta` を検出したら原因と再開条件を常時表示し、孤立ファイルが残る間は再診断してもブロックを維持し、削除後に再診断して修復すると通常画面へ回復すること。生ログ・技術詳細は主画面に出さない。 | 実機: `docs/ux/screenshots/failure-orphan-meta.png`・`failure-orphan-recovered.png`、Step D `measure_failure`（起動からエラー検出まで 9.21 秒、孤立ファイルありの再診断は 5.53 秒でブロック維持、削除後の再診断は 8.49 秒で回復・商品 2 件表示）。回帰: `step_c_orphan_meta_structured_error_card_parse_folder_and_repair_action`、`orphan_meta_error_carries_structured_blocker_marker_with_meta_path`、`marked_ownership_is_recovered_and_unmanaged_content_is_preserved`。CI: `Verify KaihenFactory`。 |
| 詳細・実験タブへの分離（生ログ・上級設定・Face Emo 実験設定を主画面に出さない） | **保証する** | 主画面には Step 1〜3 と境界・エラーカードだけを置き、詳細設定・ログ・履歴・実験機能は「詳細・実験」タブに隔離すること。1280×720 でタブ・バッジ・環境ドロワーが欠けないこと。 | 実機: `docs/ux/screenshots/advanced-1280x720.png`（Step C 実アプリ撮影）。回帰: `step_b_advanced_isolation_face_emo_optional_deletions_and_main_text_inputs`、`step_c_advanced_layout_1280x720_avoids_clipping_tabs_badges_and_env_drawer`。CI: `Verify KaihenFactory`。 |
| 公開メタデータのみの dbt 対応辞書（4 区分算定・0 トークン決定的参照・未確認は明示停止） | **保証する** | 辞書は商品 ID・表示名・対応区分・費用区分・公開 Profile ID・公式 URL・版・出典・取得時点・停止理由だけを持ち、購入履歴・所有フラグ・ローカルパス・認証情報・実バイナリを含めないこと。価格不明や未確認を無料・対応済みに偽装しないこと。公開ソースの取得可否・更新鮮度は外部環境に依存する。 | 実機: Step D の隔離 fixture で合成辞書を注入し、4 区分・所持/未所持・未確認停止の投影を確認（合成辞書の内容は実在庫ではなく UI 検証用）。回帰: `test_modbase_visual_qa_dbt.py`、`test_compatibility_dictionary.py`、`public_source_errors_fail_closed_with_source_unavailable`、`catalog_projection_is_bounded_to_local_public_avatar_ids_and_unowned_items`。CI: `compile_dbt.py` の差分検査＋pytest。 |
| 既存アバターの設定済み Face Emo 資産の保全（上書き・削除しない） | **保証する** | 既存の Face Emo 設定があるアバターでは自動初期設定をスキップし、既存コンポーネント・メニュー・FX・Project を自動処理で上書き・削除しないこと。Face Emo 自動初期設定そのものは下記「実験的・任意」。 | 回帰: `PreserveExistingFaceEmoSetup` の契約検査（`test_faceemo_precheck.py` の preserve/ensure 分離・既存設定非変更テスト、`test_faceemo_rollback_order.py`）、`test_cli.py` の FaceEmo 保全契約。CI: `Verify KaihenFactory`。Step D 実測では Face Emo 未設定 fixture で「表情プレビューなし」と理由表示のみを確認し、既存資産の実ファイル変更操作は行っていない（隔離 fixture のため）。 |

## 2. 実験的（できたことがある）

| 機能 | 分類 | 現状と境界 | 根拠（実測・テスト・未実施範囲） |
| --- | --- | --- | --- |
| Face Emo 自動初期設定（`Face Emo 自動設定（実験的・任意）`） | **実験的** | 主画面の必須条件・販売必須条件ではない。詳細・実験タブ内の任意機能として表示される。既存設定済み資産の保全は上記で保証する。バックエンドの Unity Batchmode には未設定アバター向けに `EnsureFaceEmoSetup` を呼ぶ経路が残るが、実アセット・実 Unity での自動初期設定の通し実測は Step D では未実施。 | 実装・テスト: `test_faceemo_precheck.py`、`test_faceemo_rollback_order.py`、`test_expression_preset_csharp.py`、`step_b_advanced_isolation_face_emo_optional_deletions_and_main_text_inputs`。実機: `docs/ux/screenshots/advanced-1280x720.png` に「Face Emo 自動設定（実験的・任意）」を確認。未実施: 実 Face Emo 資産での自動設定・生成物検証の実機通し。 |
| 通常適用（Modular Avatar の Setup Outfit / Merge Armature 自動適用、著者設定保持、ModBase 既定衣装除去） | **実験的** | 実装と回帰テストはあるが、Step D の隔離 fixture では実アセット・実 Unity Batchmode を実行しておらず、出力 Prefab の実機通しを保証しない。 | 回帰: `test_modbase_visual_qa_dbt.py`、`test_unitypackage.py`、`item206_route_determination_auto_confirm_missing_block_and_mixed_outfits` 等。未実施: 実 unitypackage での Unity 実行・Prefab Variant 出力確認。 |
| MochiFitter 変換・混在コーデ・公開プロファイル適用 | **実験的** | 4 区分の表示とプロファイル注記（`MochiFitter変換（無料/有料プロファイル）`、`変換: しなの → ミルティナ`）は Step D 実機で確認したが、実 MochiFitter・実アセットでの変換実行、依存検証、混在コーデの出力確認は未実施。 | 実機: `step-2-adapt-free.png`・`step-2-adapt-paid.png`（表示のみ）。回帰: `mixed_outfit_explains_missing_conversion_characters_before_reservation`、`mixed_mochifitter_restore_does_not_bleed_profile_id_across_items`、`multi_prefab_convertible_outfit_suggestion_card_is_enabled_and_applies_default_route`。未実施: 実 Unity/MochiFitter 変換。 |
| 4 アングル試着の実描画・視覚 QA 生成・VRChat SDK への引き渡し | **実験的** | 確認画面の表示契約と境界カードは保証するが、実 Unity Batchmode による 4 アングル描画、ボーン未結合・Error Shader・接地・被覆漏れ検査、専用 Scene への配置と VRChat SDK Control Panel の表示の通し実測は未実施。Step D のプレビューは合成 PNG。 | 実機: `step-3-review.png`（合成プレビューでの表示確認）、`step-3-boundary.png`。回帰: `test_visual_qa_nonrendering.py`、`test_modbase_visual_qa_dbt.py`、`step_c_boundary_cards_legal_reverify_irreversible_reconcile_and_physical_verify`。未実施: 実アセットでのプレビュー生成・VRChat SDK への引き渡し。 |
| 比較スタジオ（4 アングル比較・拡大・差分・複製・採用） | **実験的** | 詳細・実験タブの「4 アングル試着」内にあり、2 件以上の描画済みプレビューが必要。ヘッドレスの UI テストでは動作するが、Step D 実機 fixture では実描画行がないため比較スタジオを操作しておらず、実機通しは未確認。 | 回帰: `item210_comparison_studio_layout_angle_zoom_diff_duplicate_and_single_adopt`、`step_b_advanced_isolation_face_emo_optional_deletions_and_main_text_inputs` の詳細タブ存在確認。未実施: 実 4 アングル描画を用いた比較操作。 |
| 表情プリセット撮影・表情プレビュー（Face Emo 連携） | **実験的** | Face Emo が初期化済みのアバターでのみ利用可能。Step D の合成 fixture では「表情プレビューなし: Face Emoが初期化されていないため表情プリセットを取得できません」と表示され、偽の表情行は出なかった。実機での表情プリセット撮影は未実施。 | 実機: `step-3-review.png`。回帰: `item212_expression_parser_keeps_real_presets_and_hides_unavailable_fake_rows`、`item212_default_expression_save_restore_uses_overrides_without_mutating_outputs_or_history`、`item212_gallery_ui_switches_preview_without_mutation_and_adopt_persists_chosen_default`、`test_expression_preset_csharp.py`。 |
| おすすめコーデ・未使用衣装・無料候補の提案（0 トークン） | **実験的** | 詳細・実験タブの実験機能。提案カードの UI・0 トークン生成のテストはあるが、Step D の実機通しでは主経路として使っていない。 | 回帰: `item207_relation_counts_default_filter_badges_and_zero_cause_clear_actions`、`item208_proposal_readiness_and_tryon_boundaries_start_create_avatar_without_cau_auto`、`proposal_actionable_now_requires_past_success_or_prepared_conversion`。未実施: 実在庫での提案採用〜試着。 |
| URL ダウンロード予約（`DLを予約`・`download-queue.json`） | **実験的** | 詳細・実験タブの「クローゼット」内に残るローカル台帳機能。予約は端末内の `download-queue.json` に記録するだけで、自動通信・ブラウザ起動・ダウンロードは行わない（UI にも明記）。Step D では予約ボタンの実操作を実施しておらず、ローカル記録の回帰テストと UI 表示確認の範囲。 | 回帰: `parse_booth_item_url_accepts_only_item_urls_and_canonicalizes`、`write_download_queue_preserves_and_reconciles_reserved_downloads_locally`、`download_queue_loads_gracefully_and_filters_booth_urls`、`item177_reservation_parser_queue_preservation_and_local_only_ui`。未実施: 実 BOOTH URL を使った予約から実 DL 完了までの操作（そもそも自動 DL は非対応）。 |
| 詳細・実験タブの上級編集（BlendShape・色・Toggle・Prefab 調整・手動 Profile・手動メモ・問題と対処履歴・公開知見） | **実験的** | 主画面から隔離された上級者向け機能。UI とヘッドレス回帰テストはあるが、実アセットでの適用結果は未実測。 | 回帰: `item206_default_ui_folds_manual_conversion_fields_into_collapsed_settings`、`serialize_modifications_validates_paths_and_overrides`、`item207_relation_counts_default_filter_badges_and_zero_cause_clear_actions`、`step_b_advanced_isolation_face_emo_optional_deletions_and_main_text_inputs`。実機: `docs/ux/screenshots/advanced-1280x720.png`。 |

## 3. 非対応・未完成（できてない）

| 機能 | 分類 | 現状 | 根拠 |
| --- | --- | --- | --- |
| 旧 3 ペイン主画面・旧「環境・詳細」初回導線・右パネル「クローゼット」からの主画面選択 | **非対応・未完成** | 現行主画面は Step 1（素体）→ Step 2（4 区分衣装）→ Step 3（確認・送信）の 1 画面構成。旧 3 ペイン導線は撤去済み。クローゼットは詳細・実験タブ内の上級表示にのみ残る。 | `step_b_advanced_isolation_face_emo_optional_deletions_and_main_text_inputs`、`step_c_first_run_onboarding_is_one_card_with_inline_folder_picker_and_no_advanced_detour`、実機スクリーンショット `first-run.png`・`step-1-avatar.png`。 |
| 旧「予約だけ保存」「保存済みを実行」「状態テキストをコピー」等の主画面ボタン | **非対応・未完成** | 主画面の導線としては削除済み。本書および購入者向け文書では操作手順として案内しない。バックエンドの一部イベント文言には旧称が残るが、主画面の操作ボタンではない。 | `step_b_advanced_isolation_face_emo_optional_deletions_and_main_text_inputs`（主画面に旧文言が出ないこと）、Step D 実機の主画面ツリーとスクリーンショット。 |
| URL からの自動ダウンロード・ブラウザ自動起動・BOOTH 自動購入 | **非対応・未完成** | 意図的に実装しない。BOOTH のログイン・購入・ダウンロードは BOOTH Library Manager と利用者本人の操作。`download-queue.json` はローカル記録のみ。 | 実機 UI 文言「予約は端末内の download-queue.json に記録するだけで、自動で通信・ブラウザ起動・ダウンロードは行いません。」、UI/コードの境界表示、README・BOOTH ページの本人操作方針。 |
| BOOTH 認証・購入・ダウンロードの代行、Unity Hub ライセンス認証の代行、VRChat ログイン・アップロード・公開範囲変更・実機着用の代行 | **非対応・未完成** | 外部境界として本人操作に委譲する。送信（Build & Publish）は本人が VRChat SDK の公式画面で行い、KaihenFactory はアップロードする経路を持たない（[VRChat Creator Guidelines](https://hello.vrchat.com/creator-guidelines)）。KaihenFactory は認証情報を保存せず、公式画面を開く案内と再開条件の表示だけを行う。 | `step_c_boundary_cards_legal_reverify_irreversible_reconcile_and_physical_verify`、`docs/ux/screenshots/step-3-boundary.png`・`step-3-publish-confirm.png`・`step-3-wear-confirmed.png`。 |
| AI による自動微調整・外部 AI API を使う提案生成 | **非対応・未完成** | 通常操作は 0 トークン・ローカル処理。AI 微調整案の作成は主画面から撤去済みで、外部 AI API への送信は行わない。 | `step_b_advanced_isolation_face_emo_optional_deletions_and_main_text_inputs`、`README.md` の 0 トークン方針、リポジトリに外部 AI API 呼び出しなし。 |

## 4. Step D 実測の来歴・限界と初見観察

- **実行した実測**: 実アプリを隔離した合成 fixture（偽 `APPDATA` / `LOCALAPPDATA` / `USERPROFILE`、合成カタログ、合成プレビュー PNG、孤立 `.meta`）で操作し、初回保存先選択、主画面 Step 1〜3、4 区分切替、区分内検索、境界カード、送信対象確認モーダル、着用確認表示、孤立 `.meta` エラーからの回復を確認しました。計測値・画面証跡・制約は [docs/ux/ux-evidence.md](ux/ux-evidence.md) §4 と [docs/ux/screenshots/](ux/screenshots/) に固定しています。
- **実測で見つけて直した不具合**: 未所持の通常無料カードが所持済みと同じ「無料・今すぐ」と表示され、未所持の通常有料カードの費用ラベルが所有状態を反映していなかったため、`MainTier::cost_label(is_owned)` を所有状態対応に修正し、回帰 assertion を追加しました。修正後に Step D の 4 区分実測を再実行して画面証跡を更新しています。
- **初見観察（AI 代理）**: ソース・設定・テストを読まない新規コンテキストの AI に中立プロンプト「買った服をVRChatで着たい」だけを与え、実アプリを約 12 回の安全な UI 操作で観察しました（購入・ログイン・Unity 起動・送信など外部境界は操作せず）。明確さは 10 点中約 5 点。大きな発見は、未所持無料の費用ラベル矛盾（上記で修正）、Step 3 に前回結果が残り現在の Step 2 選択と一致して見えないこと、環境診断の「準備完了」と「Unityライセンス: 未認証」の併存、「VRChatログイン: 公式画面で確認」の曖昧さ、MochiFitter の無料／有料が衣装価格かプロファイル種別か不明、「対応未確認」と「非対応」「費用未確認」の混在、未確認共通セクションが区分タブ外にある理由の不明さ、購入済み衣装が表示されない場合の案内不足、専門用語（Vault / dbt / CAU / MochiFitter / Prefab）と「素体」「アバター」の混在です。修正済みの費用ラベル以外は未解消の改善候補として [docs/ux/ux-evidence.md](ux/ux-evidence.md) に残し、できていないことを成功と扱いません。
- **未実施の人間ゲート**: AI 代理観察は実施済みですが、初見の人間による口頭説明なしの実地観察は未実施です。これは販売前の外部ゲートとして残します。

## 5. 外部の未検証ゲート（機能保証とは別）

以下は機能そのものの分類ではなく、販売・実機運用の前に残る外部ゲートです。詳細は [docs/release-readiness.md](release-readiness.md) を参照してください。

- 実 BOOTH 購入・実アセットでの通常適用／MochiFitter 変換／混在コーデ／再開／資産保全の通し実測
- 実 VRChat クライアント（Windows / Quest / iOS）でのアップロード・実機着用確認
- 初見の人間による実地観察（Step D では AI 代理観察を実施。人間の初見テストは未実施）
- `[要確定]` の価格・販売者名義・サポート窓口・返金規約・準拠法の確定
