# KaihenFactory
![Uploading image.png…]()

## 改変は、選ぶだけ。

買った衣装から、次のお気に入りを。

Unityを開かずに、BOOTHのアバター・衣装・髪型・アクセサリーを画像で選ぶ。お気に入りのコーデをまとめて改変し、Uploadの準備まで自動化するVRChat向けローカルツールです。

- 購入したアイテムを画像で見渡し、眠っている衣装を活用。
- 複数のコーデをまとめて保存し、繰り返しのUnity操作を削減。
- 購入資産・改変履歴・設定は端末内に保持。外部への収集・送信なし。

## 使い方

```sh
git clone https://github.com/KAFKA2306/KaihenFactory.git
cd KaihenFactory
mise run select
```

初回はmise、BOOTHの保存フォルダ、既存のVRChat Unityプロジェクト、空のObsidian Vaultが必要です。対応版のVPM依存は [unity/package.json](unity/package.json) を参照してください。

1. **選ぶ** — 画像からコーデを選択し、取り込み済みPrefabと対応を確認して保存。
2. **まとめて改変** — Unityを閉じ、「Run pending selections」または `mise run kaihen` を実行。Prefab VariantとCAU設定を生成します。
3. **着て遊ぶ** — Unityで外見・設定を確認し、自分でCAUからUpload。改変結果はObsidianで閲覧できます。

既存ソースの更新は `git pull`。Unity Hub標準配置以外では、ローカルの `config.json` に `unity_editor` の絶対パスを設定してください。

## 開発状況

開発中。現在は対応確認済み・導入済みPrefabから、新規の非公開Windowsアバターを生成する範囲に対応しています。資産の自動取り込み、非対応衣装の変換、標準調整の自動化、既存アバターの更新、他Platform、Upload結果の自動追跡、コーデ提案、VPM配布は今後の実装対象です。購入記録・商品IDは未確認。ZIPは展開しません。

`mise run sync` でローカル台帳、`mise run vault` でObsidian Vaultを更新できます。

UnityとVRChat SDKの導入は必要です。最終確認とUploadは本人が行います。

[MISSION：目的・仕様・実行契約](MISSION.md)
