# KaihenFactory

![KaihenFactory：Unityを開かずにコーデを選び、まとめて改変する](docs/key-visual.webp)

**Unityを開かずに、次のコーデを選ぶ。**

BOOTHで買ったアバターや衣装、髪型、アクセサリーを画像で選び、まとめて改変するVRChat向けのツールです。選んだコーデのPrefab生成とアップロード設定を一括で行い、CAUでまとめてアップロードできます。購入資産や改変履歴は端末内に保存します。

## 使い方

```sh
git clone https://github.com/KAFKA2306/KaihenFactory.git
cd KaihenFactory
mise run select
```

事前にmiseと[対応するVPMパッケージ](unity/package.json)を導入してください。初回はBOOTHの保存フォルダ、既存のVRChat用Unityプロジェクト、空のObsidian Vaultを指定します。

1. 商品画像からコーデを選び、取り込み済みのPrefabを指定して、衣装の対応を確認・保存します。
2. Unityを閉じ、「Run pending selections」を押すか、`mise run kaihen` を実行します。
3. Unityで見た目と設定を確認し、SDKにログインします。`Window > Continuous Avatar Uploader` で `Assets/Uploader/KaihenFactory/Batches/` に生成された今回のグループを `Settings or Groups` に指定し、`Start Upload` を一度押します。CAUが各アバターを順番に自動アップロードします。以前に準備した設定は必要なものだけ追加してください。
4. Content ManagerでWindows版を確認し、生成済みのCAU設定を選んで `Assets > KaihenFactory > Record confirmed Windows upload` を実行します。

改変履歴とアップロードの確認結果はObsidianで閲覧できます。GUIのIssues and resolutionsから問題・実際に確認した解決方法を記録でき、dbtが `wiki/issues.md` に発生件数・状態・対処を反映します。

## 対応範囲

開発中です。現在は取り込み済みの対応衣装を使った、新規の非公開WindowsアバターのPrefab Variant生成、CAUの一括アップロード用グループ生成、アップロード結果の手動記録に対応する実装があります。Unityでの実動作は未確認です。

資産の自動取り込み、非対応衣装の変換、標準調整、既存アバターの更新、他プラットフォーム、依存資産の変更追跡、アップロード結果の自動確定、コーデ提案、VPM配布は未実装です。BOOTHの購入記録・商品IDは未確認です。ZIPは展開しません。

## 更新

- `git pull`：ソースを更新
- `mise run install`：Unityを閉じて導入済みの拡張を更新
- `mise run sync`：資産一覧を更新
- `mise run vault`：Obsidian Vaultを更新

Unity Hubの標準配置以外では、ローカルの `config.json` の `unity_editor` にUnity実行ファイルの絶対パスを指定してください。

[詳しい仕様と開発方針](MISSION.md)

キービジュアルは [Haku/ハク（MITUBAのクローバー、CC0）](https://booth.pm/ja/items/8214054) をモチーフにした生成イラストです。実際の改変結果ではありません。
