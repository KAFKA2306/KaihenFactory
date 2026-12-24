# KaihenFactory UX v3 feel measurements

最終更新: 2026-12-22

本書は `kafstyler-ux-journey/v3` の `feedback_sla` と `selection_feel` の `source_evidence` に使う実測記録です。数値は実測結果のみを記録し、仮の値は置きません。UI acknowledgement（画面反応）とバックグラウンド処理時間（job elapsed）を分けて扱います。

## 1. UI acknowledgement (`wait_scope=ui_ack`)

計測方法: Rust release build のアプリ内 AccessKit 回帰テスト `ux_feel_ack_latency_measurement`（`src/main.rs`）が、隔離した一時ディレクトリの合成 fixture 上で egui フレームを描画し、クリックまたは状態変化から期待ラベルが AccessKit tree に現れるまでの経過時間を `Instant::now()` で計測しました。値は UI acknowledgement のミリ秒であり、性能ベンチマークや実ジョブ完了時間ではありません。

実行コマンド: `cargo test --locked --release ux_feel_ack_latency_measurement -- --nocapture`（2026-12-22、exit 0、1 passed）

計測生ログ（release build）:

```text
ux_ack_ms stage=st_trigger ms=8.00
ux_ack_ms stage=st_choose ms=2.25
ux_ack_ms stage=st_payment ms=5.49
ux_ack_ms stage=st_resume_payment ms=14.81
ux_ack_ms stage=st_execute ms=7.35
ux_ack_ms stage=st_verify_preview ms=11.48
ux_ack_ms stage=st_consent ms=12.36
ux_ack_ms stage=st_resume_consent ms=9.60
ux_ack_ms stage=st_publish ms=6.12
ux_ack_ms stage=st_resume_publish ms=9.71
ux_ack_ms stage=st_wear ms=15.28
ux_ack_ms stage=st_resume_wear ms=15.28
ux_ack_ms stage=st_outcome ms=15.28
```

補足:

- `st_trigger` は主画面初回描画で STEP 1 見出しと素体カードが AccessKit tree に現れるまで。
- `st_choose` は「通常有料」タブのクリックから有料衣装カードと1行ヘルプが現れるまで。
- `st_payment` は「BOOTHで購入」クリックから外部操作待ちカードが現れるまで。
- `st_resume_payment` は購入済み衣装の反映後 `resume_payment_wait_if_ready()` から「自動準備を開始しました」表示まで。
- `st_execute` は実行中タスク（`create-avatar`）と工程文字列を注入した状態で、STEP 3 進捗カードと `工程 1/3` バーが描画されるまで。バックグラウンド実行そのものの完了時間ではありません。
- `st_verify_preview` は Step 3 確認カード・日本語視覚QA要約・「着せ替えを確認」が初回描画で現れるまで。
- `st_consent` は「外部確認（本人操作）」カードと「再診断して確認」が現れるまで。
- `st_resume_consent` は「再診断して確認」クリックから実行中表示が現れるまで。
- `st_publish` は「VRChat SDKで開く」（計測当時の名称は「VRChatに送る」）クリックから「VRChat送信対象の確認」モーダルが現れるまで。
- `st_resume_publish` は「送信結果を再照合」クリックから再照合中表示が現れるまで。
- `st_wear` / `st_resume_wear` / `st_outcome` は「VRChatで実際に着用できたら記録」の1クリックから、記録済みバッジ・次回下書き状態・次回 CTA が同一フレームで確認できたため同じ実測値です。

## 2. Job elapsed (`wait_scope=job_elapsed`)

`st_recovery` の「再診断して修復」は Step D `measure_failure`（隔離した合成孤立 `.meta` fixture）の実測値を使います。

- 起動からエラーカード検出まで: 9.21 秒（検出待ち 3.03 秒）
- 孤立ファイルが残る状態での「再診断して修復」: 5.53 秒でブロック維持
- 孤立ファイル削除後の「再診断して修復」: 8.49 秒で通常画面へ回復
- `feedback_sla` の代表値は削除後回復の 8.49 秒（`max_wait_sec` 10.0、進捗表示あり）

修正後の `check-setup` / `check-setup --fix`（GUI の「再診断して確認」「再診断して修復」）は、実行中に stderr へ `KAIHEN_PROGRESS: (1/5) ...` から `(5/5) ...` までを逐次出力し、GUI は最新行を `工程 n/5` の進捗バーへ反映します。VPM修復中の出力も `(2/5)` を保ち、stdout は診断 JSON のまま維持します（`src/kaihen_runtime/setup.rs`、`src/kaihenfactory/kaihen.py`）。回帰確認は `tests/test_cli.py` の `test_check_setup_emits_progress_to_stderr_and_keeps_stdout_json`、`tests/test_rust_equivalence.py` の `test_check_setup_equivalence_preinit_and_initialized` です。

```text
ux_job_elapsed stage=st_recovery measured_wait_sec=8.49 wait_scope=job_elapsed
```

## 3. Selection feel (`selection_feel`)

`st_choose` の4区分タブ直下には、常時表示の1行ヘルプを置いています。

- 実装: `src/main.rs` の区分タブ直後
- 文言: `通常はそのまま着られ、MochiFitter対応は変換プロファイルの無料／有料で分かれます（衣装の価格ではありません）。`
- 回帰: `cargo test --locked --release step_b_main_four_tiers_search_unconfirmed_fail_closed_and_owned_cta` が、初期表示とタブ切替後（通常有料）の両方でヘルプが表示されることを検査します。
