# KaihenFactory

![Uploading image.png…]()

**Unityを開かずに、次のコーデを選ぶ。**

BOOTHで買ったアバターや衣装、髪型、アクセサリーを画像で選び、まとめて改変するVRChat向けのツールです。

試したいコーデをいくつか保存しておけば、Prefabの生成とアップロード設定を一括で処理します。購入したデータや改変履歴は外部に送信しません。

## 使い方

```sh
git clone https://github.com/KAFKA2306/KaihenFactory.git
cd KaihenFactory
mise run select
```

初回はBOOTHの保存フォルダ、既存のVRChat用Unityプロジェクト、空のObsidian Vaultを指定します。あらかじめmiseと[対応するVPMパッケージ](unity/package.json)を導入してください。

1. 商品画像からコーデを選ぶ。取り込み済みのPrefabを指定し、衣装の対応を確認して保存する。
2. Unityを閉じて「Run pending selections」を押すか、`mise run kaihen` を実行する。
3. Unityで見た目と設定を確認し、CAUから自分でアップロードする。

改変結果はObsidianで確認できます。`mise run sync` で資産一覧、`mise run vault` でVaultを更新します。

更新は `git pull` で行います。Unity Hubの標準配置以外では、`config.json` の `unity_editor` にUnity実行ファイルの絶対パスを指定してください。

## 開発状況

開発中です。現在の実装は、取り込み済みの対応衣装を使った、新規の非公開WindowsアバターのPrefab Variant生成とCAU設定に対応しています。

資産の自動取り込み、非対応衣装の変換、標準調整、既存アバターの更新、他プラットフォーム、アップロード結果の自動追跡、コーデ提案、VPM配布は未実装です。BOOTHの購入記録・商品IDは未確認で、ZIPの展開には対応していません。

[詳しい仕様と開発方針](MISSION.md)
