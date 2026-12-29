# 動作単位の品質証明

`scripts/verify_units.py` は本番経路を実行する既存 Rust テストと、`scripts/verify_candidate_evidence.py` の実 CLI を呼び出し、終了コードと経過時間を `unit-proof-report.json` に出します。JSON はローカル生成物で Git 管理対象外です。単位とテストの対応はスクリプト内の `REGISTRY` が正本で、失敗や期待外の終了コードは fail-closed で停止します。

- `catalog_render_6k`: 実 `App::main_outfit_rows` を公開互換辞書 6,058 行とローカル商品で構築し、2回目が同一 `Arc` キャッシュを返すことを検査。テスト出力には初回と cache hit の内部所要時間を記録します。
- `tryon_state_machine`: 固定 seed `0x658` の128件の正例/欠損ID操作を実 `App::add_to_tryon_tray` に渡して拒否・一意性を検査し、GUI の実アクセシビリティ経路でバッチ開始・失敗隔離・再試着、および再選択時の失敗解除も検査します。
- `stale_result_guard`: 固定 seed `0x658` から256件の有効・欠落・不正・dismissed ID を生成して実 `setup::resolve_review_selection` を呼び、さらに実 `setup::open_review` に空・欠落・古い選択を渡して `stale_selection` 停止と既存 manifest / assets 保持を検査します。
- `inspect_staging_plan`: 合成 `.unitypackage` tar.gz fixture を実 `unitypackage::list_prefabs` で解析し、Prefab GUID/path/mesh hint と asset closure を検査します。
- `candidate_evidence_gate`: 実 Python CLI を正例、evidence 欠落、artifact SHA 不一致で起動し、終了コード 0 / 1 / 1 を検証・計測します。

CI の `verify.yml` は通常の Rust / pytest 検証後に同じスクリプトを実行します。各単位の subprocess 合計には180秒の fail-closed 上限があります。計測値には Cargo 起動・テスト fixture 初期化も含まれるため、内部 `UNIT_METRIC` はカタログ行構築/cache hit と Prefab解析の直接処理時間の補助観測値として分けて扱います。
