# KaihenFactory

![KaihenFactory：Unityを開かずにコーデを選び、まとめて改変する](docs/key-visual.webp)

**Unityを開かずに、次のコーデを選ぶ。**

BOOTHで買った衣装や髪型を、アバターの商品画像と見比べながら選べます。気に入った組み合わせを保存すると、KaihenFactoryがPrefabの作成とCAUのアップロード設定をまとめて行います。Unityで見た目を確認したら、CAUから一括アップロードできます。購入したファイルや改変履歴は端末内に保存します。

## 使い方

```sh
git clone https://github.com/KAFKA2306/KaihenFactory.git
cd KaihenFactory
mise run select
```

事前に[mise](https://mise.jdx.dev/installing-mise.html)を導入してください。WindowsではPowerShellで `winget install jdx.mise` を実行し、新しいターミナルで `mise install` と `mise run select` を実行します。初回はBOOTHの保存フォルダ、Unityプロジェクト群の親フォルダ、Obsidian Vault群の親フォルダを指定します。UnityとVaultは空の親フォルダで構いません。3つ目のフォルダを選ぶと自動で同期し、公式Avatarテンプレートから `KaihenFactory/default` を作成し、同じ相対パスのVaultに同期します。画面上部の「Vaultを開く」で実際の出力先を開けます。ObsidianではそのフォルダをVaultとして開いてください。別案件は終了後にローカル `config.json` の `workspace` を `group/project` 形式で変更できます。既存の作業先や購入資産は移動しません。左側に選択・設定・履歴、右側に検索と商品一覧を表示します。左側の幅はドラッグで調整できます。画面上部に同期の処理段階が表示され、失敗時にはエラーをコピーできます。共有前に内容を確認してください。

改変時はUnity 2022.3.22f1と[対応するVPMパッケージ](unity/package.json)が必要です。生成したプロジェクトでは[vrc-get](https://github.com/vrc-get/vrc-get)（Windows: `winget install anatawa12.vrc-get`）と登録済みVPMリポジトリから固定版を復元します。依存取得に失敗したら画面の理由を確認し、必要なリポジトリをVCC/ALCOMで登録してください。

1. 商品画像からコーデを選びます。アバター、衣装・靴、髪型、装飾品、補助ツール、対象外、要確認に自動分類します。初回同期時に[VRCatalogue Open Data](https://huggingface.co/datasets/vrcatalogue/vrcatalogue-open-data)（2026-10-31、CC BY 4.0）の公開Parquet約0.92 MBを取得し、商品IDでローカル照合します。以後はキャッシュを再利用し、取得不能時はBOOTHカテゴリで分類します。通常一覧は改変候補のみ、補助ツール・対象外・要確認は別のタブに残します。分類は実際の対応・購入・Prefabの適合を保証しません。Prefabの候補が一つなら自動で選ばれ、未指定の候補一覧は最初から開きます。前回保存したアバターのパッケージとPrefabが現行資産に一致すれば、起動後の初回同期で選択を復元します。衣装は選択欄から直接外せます。「以前のコーデ」から、現行のパッケージと一致するアップロード済みの組み合わせを1クリックで選べます。衣装を個別に選んだ場合も、順序・パッケージの版が一致する候補が一つなら設定を再利用します。初めての組み合わせは、対応するPrefabを選んで保存してください。購入パッケージのPrefabが確定していれば「試着を作成する」も使えます。Avatar Nameは省略できます。衣装がない場合は「アバターを改変する」で標準調整とCAU登録だけを行います。
2. Unityを閉じ、「コーデを改変する」（未確認の対応衣装は「試着を作成する」）を押します。選択の保存と未処理の改変を1回で開始します。複数コーデを先に貯めるなら「追加のみ」を使い、最後のコーデで改変を開始します。保存したアバターは次の選択にも残ります。既存の未処理分だけを再開する場合は「Run pending selections」または `mise run kaihen` を使います。CLIで改変後にUnityも開く場合は `mise run kaihen -- --review` を使います。
3. GUIからの改変・再開が成功すると、未Uploadの設定があればUnityを起動し、CAU設定を選択します。見た目を確認し、SDKにログインします。手動でUnityを開いた場合や選択を変更した場合は、最新カタログに同期してから `Tools > KaihenFactory > Select pending CAU settings` を選びます。CAUのInspectorでアバター、公開設定、Windows、一時アップロード対象を確認し、`Upload N Avatars`（1体なら `Upload This Avatar`）を押してください。中断したときは、結果が不明なアバターをContent Managerで確認してから再開します。
4. CAU 0.3.12ではアップロードの成功を自動で記録する仕組みがあります。記録されなかったときは、Content ManagerでWindows版のアップロードを確認し、CAU設定を選んで `Assets > KaihenFactory > Record confirmed Windows upload` を実行してください。

商品画像・商品情報（`wiki/assets.md`）、改変履歴、アップロード状況はObsidianで見られます。商品画像はローカルの原本を参照し、コピーしません。同期時に、Upload記録とUnityが取得したプロジェクト内の参照ファイル・meta・パッケージmanifestを照合します。変更や旧記録・外部依存による根拠不足は「upload_review_required」と表示し、自動選択対象から除外します。依存資産の変更後はsyncで更新し、実際のUpload内容を確認してください。Build時だけ生成される依存やプロジェクト外の資産は追跡対象外です。未生成の選択は「Avatar status」の「Cancel pending」または `mise run cancel -- SELECTION_ID` で取り消せます。元の選択は残り、一括実行から除外されます。生成済み・部分出力・Upload履歴・中断中の対象は取り消さず停止します。改変に失敗した選択は「Avatar status」に停止理由を表示します。原因を解消して「Run pending selections」で再実行できます。中断後も、Unityが保存した完了記録とPrefab・CAU設定・各metaが一致すれば既存成果を再利用します。一致しない部分出力は上書きせず停止します。画面の「Issues and resolutions」から問題と解決方法を記録すると、発生件数や対処が `wiki/issues.md` に反映されます。

## 対応範囲

開発中です。現在の実装は、対応衣装を使ったWindows向けの新規非公開アバターが対象です。Prefab Variantの作成、CAU設定の作成と未完了分の一括選択、アップロード結果の記録（自動記録はCAU 0.3.12のみ）を実装しています。Unityでの実動作はまだ確認できていません。

選択していないパッケージからの依存自動探索、非対応衣装の変換、靴に合わせた足元高さの自動決定、既存アバターの更新、他プラットフォーム、他のCAU版での自動記録、コーデ提案、VPM配布は未実装です。BOOTH Library Managerの登録DBがあれば商品名・ID・カテゴリを取得し、検索できます。日本語表示には端末のメイリオ・游ゴシック等を利用します。フォントを同梱しません。登録は購入の証明とは扱いません。ZIPは展開しません。

標準調整は既存設定を優先し、不足時だけLight Limit ChangerのPrefab、Floor Adjusterの高さ0の初期マーカー、AAO Trace and Optimize、LAC Texture Compressorの既定コンポーネントを派生Prefabに追加します。足元の高さ・圧縮後の見た目はUpload前に確認してください。対応版の根拠は[LLC](https://github.com/Azukimochi/LightLimitChangerForMA/tree/c97c7f7c7b28a873ba1b3453e341f124fb73cf39)、[Floor Adjuster](https://github.com/Narazaka/FloorAdjuster/blob/v1.1.2/Editor/Util.cs)、[AAO](https://github.com/anatawa12/AvatarOptimizer/blob/v1.9.20/Runtime/TraceAndOptimize.cs)、[LAC](https://github.com/Limitex/avatar-compressor/blob/v0.9.0/Runtime/Components/TextureCompressor.cs)です。

対応確認済みの衣装は配布元のModular Avatar・VRCFury設定を保持します。設定のないHumanoid衣装は[Modular Avatar 1.18.7のSetup Outfit](https://github.com/bdunderscore/modular-avatar/blob/1.18.7/Editor/SetupOutfit.cs)で骨格を設定し、Merge Armatureの参照を解決できない場合は停止します。「試着を作成する」は配布元の設定を変更しません。衣装の全ボーンが選んだアバターの骨格に対応している場合だけ生成します。見た目が合っているかはUnityで確認してください。

## BOOTHの購入資産を追加する

WindowsではBOOTH Library Managerの `%APPDATA%/pm.booth.library-manager/data.db` を読み取り専用で参照します。別の保存先を使っている場合はローカルの `config.json` に `"booth_library_db"` と絶対パスを指定してください。DBがなければフォルダ名で表示します。内部形式は非公開のため、既知の列と異なる場合は同期を停止して理由を表示します。購入済み判定・画像の外部取得・DBへの書き込みは行いません。[参照した公開実装](https://github.com/Harukoto-Project/BLM_importer/blob/be88b5e454ea9a19415dcd72f8c55b225d0813cf/main/services/database.ts)。

GUIの「BOOTHライブラリを開く」「無料ダウンロード履歴」から、同期や初期設定の完了を待たずにBOOTHを開けます。Library Managerへ通常の手順で商品を追加してください。一括取得ツールはGUIから直接開けます。[購入済み一括取得ツール（Auto DL V1）](https://booth.pm/ja/items/7858580)は[導入手順](https://note.com/emq_vrc/n/ne6870e4adcb1)に従いChromeで利用します。[無料衣装の自動取得ツール（Free Downloader）](https://zenn.dev/yuhineru/articles/booth-free-collector-design)は作者資料を開きます。後者はv3.0.6の作者説明上、公式Library Managerの保存先へ登録するため、KaihenFactoryに別設定は不要です。現在の配布先と実機互換性は未確認です。無料DL履歴は2026年6月15日以降の記録に限られ、Free Downloaderは過去の個人履歴の完全復元を保証するものではありません。GUI起動中は保存先・Library ManagerのDB/WALの変更を既存syncで取り込みます。通常の同期操作は不要です。保存先を変更した場合も自動同期します。同期失敗や監視不能時だけ画面上部に「再同期」が表示されます。手動同期は `mise run sync` でも実行できます。KaihenFactoryは外部取得ツールのインストール・起動・認証情報の取得・ダウンロード開始・DB書き込みを行いません。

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
- `mise run sync`：資産一覧とObsidian Vaultをまとめて更新

Unity Hubの標準配置以外では、ローカルの `config.json` の `unity_editor` にUnity実行ファイルの絶対パスを指定してください。

[詳しい仕様と開発方針](MISSION.md)

キービジュアルは [Haku/ハク（MITUBAのクローバー、CC0）](https://booth.pm/ja/items/8214054) をモチーフにした生成イラストです。実際の改変結果ではありません。
