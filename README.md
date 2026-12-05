# KaihenFactory

[MISSION](MISSION.md)

```sh
git pull
mise run select
```

初回はBOOTH、既存VRChat Unity、空のObsidian Vaultを選ぶ。商品画像から組み合わせを選び、取り込み済みPrefabを個別指定する。対応済み衣装であることを確認して採用・保存する。Unityを閉じて「Run pending selections」または `mise run kaihen` を実行する。必要な8 VPM依存の対応版は `unity/package.json` に記載。初版は不足依存を勝手に導入せず停止する。Unity Hub標準配置以外はローカルconfig.jsonに unity_editor（実行ファイルの絶対パス）を指定する。

新規WindowsアバターのPrefab VariantとCAU設定を生成する。既存資産は上書きしない。Unityで外見、標準調整、公開設定を確認し、本人がCAUからUploadする。Uploadの自動追跡、未導入資産の取り込み、非対応衣装変換、標準ツールの自動設定、既存Avatar更新、他Platform、自律提案、VPM配布は未実装。購入記録・商品IDは未確認。ZIPは展開しない。

`mise run sync` はローカルdbt更新、`mise run vault` はdbtからVaultを生成する。CAU登録とUpload成功は区別する。利用者データは外部送信しない。
