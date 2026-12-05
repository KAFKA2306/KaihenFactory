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

1. 商品画像からコーデを選びます。Prefab候補が一つの場合は自動で指定します。過去にUpload成功した同じ順序・同じパッケージ版の組み合わせが一意なら再選択し、互換性の再入力は不要です。新しい組み合わせも、購入パッケージのPrefabが確定していれば「Prepare preview」で準備できます。配布元のModular Avatar設定で衣装の全ボーンが選択アバターの骨格へ解決できる場合に限り生成します。それ以外は対応を確認し、候補が複数ならPrefabを指定します。Avatar Nameは省略できます。
2. Unityを閉じ、「Run pending selections」を押すか、`mise run kaihen` を実行します。
3. Unityで見た目を確認し、SDKにログインします。KaihenFactoryのカタログを更新し、Unityの `Tools > KaihenFactory > Select pending CAU settings` で未完了の設定をまとめて選びます。CAUのInspectorで対象・公開設定・Windowsを確認し、`Upload N Avatars`（1体なら `Upload This Avatar`）を押すと連続アップロードが始まります。CAUの一時アップロード対象も確認してください。中断後は、結果が不明なものをContent Managerで確認してから同じ手順で再開します。
4. CAU 0.3.12の処理結果を自動で記録します。記録できなかった場合だけ、Content ManagerでWindows版を確認し、生成済みのCAU設定を選んで `Assets > KaihenFactory > Record confirmed Windows upload` を実行します。

改変履歴とアップロードの確認結果はObsidianで閲覧できます。GUIのIssues and resolutionsから問題・実際に確認した解決方法を記録でき、dbtが `wiki/issues.md` に発生件数・状態・対処を反映します。

## 対応範囲

開発中です。現在は取り込み済みの対応衣装を使った、新規の非公開WindowsアバターのPrefab Variant生成、CAU設定の生成・未完了設定の一括選択、アップロード結果の自動記録（CAU 0.3.12限定）と手動確認に対応する実装があります。Unityでの実動作は未確認です。

選択していないパッケージからの依存自動探索、非対応衣装の変換、靴に合わせた足元高さの自動決定、既存アバターの更新、他プラットフォーム、依存資産の変更追跡、他のCAU版での自動記録、コーデ提案、VPM配布は未実装です。BOOTHの購入記録・商品IDは未確認です。ZIPは展開しません。

標準調整は既存設定を優先し、不足時だけLight Limit ChangerのPrefab、Floor Adjusterの高さ0の初期マーカー、AAO Trace and Optimize、LAC Texture Compressorの既定コンポーネントを派生Prefabに追加します。足元の高さ・圧縮後の見た目はUpload前に確認してください。対応版の根拠は[LLC](https://github.com/Azukimochi/LightLimitChangerForMA/tree/c97c7f7c7b28a873ba1b3453e341f124fb73cf39)、[Floor Adjuster](https://github.com/Narazaka/FloorAdjuster/blob/v1.1.2/Editor/Util.cs)、[AAO](https://github.com/anatawa12/AvatarOptimizer/blob/v1.9.20/Runtime/TraceAndOptimize.cs)、[LAC](https://github.com/Limitex/avatar-compressor/blob/v0.9.0/Runtime/Components/TextureCompressor.cs)です。

対応確認済みの衣装は配布元のModular Avatar・VRCFury設定を保持します。設定のないHumanoid衣装は[Modular Avatar 1.18.7のSetup Outfit](https://github.com/bdunderscore/modular-avatar/blob/1.18.7/Editor/SetupOutfit.cs)で骨格を設定し、Merge Armatureの参照を解決できない場合は停止します。初回の自動Previewは配布元設定を変更せず、全衣装ボーンが解決できない場合に停止します。見た目の適合を自動保証するものではありません。

## 未導入のPrefabを取り込む

GUIでパッケージ内のPrefabを選択して保存すると、改変実行時に必要な資産を取り込みます。CLIから単独で取り込むこともできます。Unityを閉じた状態で、BOOTH保存フォルダから対象のパッケージとPrefabを指定します。

```sh
mise run import -- "b123/example.unitypackage"
mise run import -- "b123/example.unitypackage" PREFAB_GUID
```

1回目は候補GUIDを表示するだけです。2回目は対象Prefabとパッケージ内の依存だけを取り込み、元GUIDを保持します。既存資産の衝突や未解決GUIDがある場合は書き込み前に停止します。導入済みPackages内のGUIDは再利用します。改変実行時は選択した全パッケージをまとめて依存解決します。スクリプト・未対応形式・選択外の未導入依存は手動導入が必要です。パッケージ間で同一GUIDの内容・メタデータが異なる場合は安全のため停止します。取り込み後にUnityでインポートと参照解決を確認してから、改変画面でPrefabを選択してください。途中でI/Oエラーが発生した場合は部分出力を保全し、上書きや削除は行いません。

## 更新

- `git pull`：ソースを更新
- `mise run install`：Unityを閉じて導入済みの拡張を更新
- `mise run sync`：資産一覧を更新
- `mise run vault`：Obsidian Vaultを更新

Unity Hubの標準配置以外では、ローカルの `config.json` の `unity_editor` にUnity実行ファイルの絶対パスを指定してください。

[詳しい仕様と開発方針](MISSION.md)

キービジュアルは [Haku/ハク（MITUBAのクローバー、CC0）](https://booth.pm/ja/items/8214054) をモチーフにした生成イラストです。実際の改変結果ではありません。
