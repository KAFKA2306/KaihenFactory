# KaihenFactory

[MISSION](MISSION.md)

初回・更新時はソースのcheckoutから実行する。

```sh
git pull
mise run select
```

現時点の実装は、3ルートの設定、BOOTH保存フォルダのローカル抽出、dbtでの商品・パッケージ集約、画像付き選択、未確定の組み合わせ（proposed）の保存まで。Prefab特定・Unity改変・CAU・Vault・提案の自動化は未実装。購入記録や商品IDは実際のBOOTH Library Managerのデータ形式を確定するまで未確認とする。ZIP内のパッケージは展開しない。

利用者のBOOTH・Unity・Vaultはソースcheckoutと別の場所に置く。個人データの外部送信は行わない。画像一覧だけ更新する場合は `mise run sync`（旧 `mise run dbt` も同じ処理）。
