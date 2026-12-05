# KaihenFactory

![KaihenFactory：Unityを開かずにコーデを選び、まとめて改変する](docs/key-visual.webp)

**Unityを開かずに、次のコーデを選ぶ。**

BOOTHで買った衣装や髪型を、アバターの商品画像と見比べながら選べます。気に入った組み合わせを保存すると、KaihenFactoryがPrefabの作成とCAUのアップロード設定をまとめて行います。Unityで見た目を確認したら、CAUから一括アップロードできます。購入したファイルや改変履歴は端末内に保存します。

## 使い方

```sh
git clone https://github.com/KAFKA2306/KaihenFactory.git
cd KaihenFactory
mise install
mise run select
```

事前に[mise](https://mise.jdx.dev/installing-mise.html)を導入してください。Windowsでは `winget install jdx.mise` を実行し、新しいターミナルを開きます。初回はBOOTHの保存先、UnityとObsidianの親フォルダを指定します。UnityとObsidianは空の親フォルダで構いません。設定が揃うと自動で同期し、両方の親フォルダに `KaihenFactory/default` を作ります。「Vaultを開く」で出力先を確認し、ObsidianでそのフォルダをVaultとして開いてください。別案件は終了後に `config.json` の `workspace`（group/project）で指定できます。

改変時はUnity 2022.3.22f1と[対応するVPMパッケージ](unity/package.json)が必要です。生成したプロジェクトでは[vrc-get](https://github.com/vrc-get/vrc-get)（Windows: `winget install anatawa12.vrc-get`）と登録済みVPMリポジトリから固定版を復元します。依存取得に失敗したら画面の理由を確認し、必要なリポジトリをVCC/ALCOMで登録してください。

1. 商品画像からアバターと衣装を選びます。候補Prefabが一つなら自動選択し、前回のアバターや「以前のコーデ」も再利用できます。Avatar Nameは省略可能です。衣装なしでも改変できます。分類には[VRCatalogue Open Data](https://huggingface.co/datasets/vrcatalogue/vrcatalogue-open-data)（CC BY 4.0）を使います。補助ツール・対象外・要確認は別タブに残り、辞書取得失敗時もBOOTHカテゴリで分類します。分類は購入・適合の証明ではありません。
2. Unityを閉じ、「コーデを改変する」または「試着を作成する」を押します。複数コーデを貯める場合は「追加のみ」を使います。保存済み分の再開は「Run pending selections」または `mise run kaihen -- --review` を使います。
3. 自動で開いたUnityで見た目・足元・公開設定・Windowsのアップロード対象を確認します。ログイン後、CAUの `Upload N Avatars`（1体なら `Upload This Avatar`）を押します。自動選択されない場合は最新カタログへ同期してから `Tools > KaihenFactory > Select pending CAU settings` を使います。中断後は結果不明のアバターをContent Managerで確認してから再開します。
4. CAU 0.3.12ではアップロードの成功を自動で記録する仕組みがあります。記録されなかったときは、Content ManagerでWindows版のアップロードを確認し、CAU設定を選んで `Assets > KaihenFactory > Record confirmed Windows upload` を実行してください。

商品一覧（`wiki/assets.md`）・改変履歴・Upload状態はVaultで確認できます。`upload_review_required` は現行成果の再確認が必要な状態です。未生成の選択は「Avatar status」の「Cancel pending」または `mise run cancel -- SELECTION_ID` で取り消せます。改変失敗時は停止理由を確認し、「Run pending selections」で再開します。「Issues and resolutions」で問題と対処を記録すると `wiki/issues.md` に反映します。

## 対応範囲

開発中です。現在の実装は、対応衣装を使ったWindows向けの新規非公開アバターが対象です。Prefab Variantの作成、CAU設定の作成と未完了分の一括選択、アップロード結果の記録（自動記録はCAU 0.3.12のみ）を実装しています。Unityでの実動作はまだ確認できていません。

選択していないパッケージからの依存自動探索、非対応衣装の変換、靴に合わせた足元高さの自動決定、既存アバターの更新、他プラットフォーム、他のCAU版での自動記録、コーデ提案、VPM配布は未実装です。BOOTH Library Managerの登録DBがあれば商品名・ID・カテゴリを取得し、検索できます。日本語表示には端末のメイリオ・游ゴシック等を利用します。フォントを同梱しません。登録は購入の証明とは扱いません。ZIPは展開しません。

足元・圧縮後の見た目はUpload前に確認してください。「試着を作成する」は見た目の適合を保証しません。技術仕様と対応版の根拠は[MISSION](MISSION.md#資産特定と衣装適用)を参照してください。

## BOOTHの購入資産を追加する

Library ManagerのDBは既定で `%APPDATA%/pm.booth.library-manager/data.db` を読み取ります。別配置は `config.json` の `booth_library_db` に絶対パスを指定します。DBへの書き込みや外部画像取得は行いません。詳細は[入力と正本](MISSION.md#入力と正本)を参照してください。

GUIの「BOOTHライブラリを開く」「無料ダウンロード履歴」からBOOTHを開きます。任意の[Auto DL V1](https://booth.pm/ja/items/7858580)（[Chrome導入手順](https://note.com/emq_vrc/n/ne6870e4adcb1)）、[Free Downloader](https://zenn.dev/yuhineru/articles/booth-free-collector-design)も利用できます。後者の配布先・実機互換性は未確認です。無料DL履歴は2026年6月15日以降の記録で、過去の全取得履歴を復元できるわけではありません。登録後は自動同期します。失敗時は「再同期」を押し、画面上部のエラーを確認してください。コピーした内容を共有する前に個人情報がないか確認してください。

## 未導入のPrefabを取り込む

GUIでパッケージ内のPrefabを選択して保存すると、改変実行時に必要な資産を取り込みます。CLIから単独で取り込むこともできます。Unityを閉じた状態で、BOOTH保存フォルダから対象のパッケージとPrefabを指定します。

```sh
mise run import -- "b123/example.unitypackage"
mise run import -- "b123/example.unitypackage" PREFAB_GUID
```

GUID省略時は候補を表示し、指定時はPrefabと依存だけを取り込みます。既存資産の衝突や未解決GUIDは書き込み前に停止します。スクリプト・未対応形式・選択外の依存は手動導入が必要です。

## 更新

- `git pull`：ソースを更新
- `mise run install`：Unityを閉じて導入済みの拡張を更新
- `mise run sync`：資産一覧とObsidian Vaultをまとめて更新

Unity Hubの標準配置以外では、ローカルの `config.json` の `unity_editor` にUnity実行ファイルの絶対パスを指定してください。

[詳しい仕様と開発方針](MISSION.md)

キービジュアルは [Haku/ハク（MITUBAのクローバー、CC0）](https://booth.pm/ja/items/8214054) をモチーフにした生成イラストです。実際の改変結果ではありません。
