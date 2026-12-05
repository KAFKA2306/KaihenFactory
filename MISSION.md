# MISSION

BOOTHで購入したアバター・衣装・髪型・アクセサリーから、画像を見て組み合わせを選ぶだけで、VRChatで使える改変済みアバターを増やせるようにする。所有資産・改変履歴・好みから次の組み合わせも提案する。

この文書と参照先だけで、初見の実装者が空のリポジトリから全機能を実装できることを前提とする。共通規約は[Kafstyler](https://github.com/KAFKA2306/kafstyler/blob/main/AGENTS.md)。既存の[avatars2509](https://github.com/KAFKA2306/avatars2509)の実績を参照し、利用者ごとの資産と環境に対応し、同等の改変能力を再現する。

## 利用者の操作と完成条件

1. BOOTH Library Managerで購入資産を管理し、既存のVRChat Avatarsプロジェクトを指定する。
2. `mise run select` を開き、アバターと衣装・髪型・アクセサリーの商品画像から組み合わせを選び、「追加」で保存する。改変元のAvatar Prefab、変更値、Avatar Name、Platform、Visibility、新規登録または更新先を指定する。複数の組み合わせを即時保存できる。
3. 「未処理をすべて実行」または `mise run kaihen` で、採用済みの未処理の選択を一括処理する。必要な資産を特定し、Unity Batchmodeで取り込み・Prefab Variant生成・衣装適用・CAU設定を行う。
4. 利用者がUnity Editorで外見・動作・公開設定を確認し、最新の台帳から未完了のCAU設定を一括選択する。サインイン済みのCAUのInspectorから一度Uploadを開始すると、CAUが対象アバターを連続して自動Uploadする。
5. 実行結果をdbtへ反映し、Obsidian Vaultに完成AvatarとUpload状態を表示する。

完成とは、選択した資産を適用したAvatarがVRChatのAvatarsメニューで利用でき、BOOTHの商品ID、入力・出力Prefab GUID、AvatarUploadSetting、Blueprint ID、指定した全PlatformのUpload成功結果を同じ選択から参照できること。画像付きの手動選択・条件指定・定期提案は同じ実行経路を使う。

## 入力と正本

KaihenFactoryはローカル処理専用とする。公開リポジトリは汎用的な設計・実装・依存定義のみを受け付ける。利用者の資産、購入履歴、選択、好み、設定、実行履歴、障害ログ、識別子、画像、DB、Vault、認証情報を運営側へ収集・送信しない。テレメトリ、クラッシュレポート送信、利用者データを含むcommit・push・Issue起票を禁止する。利用者のデータは端末内に留め、外部AIにも送信しない。利用者自身が操作するBOOTH・VRChatの公式機能、公開カタログ・依存の取得はこの制限と区別する。公開取得は利用者のローカル情報を送らず、汎用の公開データを取得する。

公開ソースcheckoutと利用者のUnity・BOOTH・Vaultを分離する。ルートの `.gitignore` は既定で全ファイルを除外し、公開ソースの位置と種類だけを許可する。追加の公開経路は必要なものだけ明示的に許可する。寄稿は利用者固有の情報を含まない汎用コード・仕様の差分に限る。許可パス内でも個人情報を記述しない。Gitへの寄稿では `.meta` を全件除外する。利用者のGUID・Importer設定は端末外に出さない。配布専用の汎用パッケージ用 `.meta` は利用者データを一切参照せず生成する。ignoreの強制解除、利用者データの追跡登録、利用者のUnity checkoutから公開リポジトリへのpushは禁止する。ignoreはGitの誤追加防止であり、送信制御そのものではないため、公開元は分離したソースcheckoutに限定する。

利用者の設定はリポジトリ直下の `config.json`（Git管理対象外）にまとめる。ルートの設定名は `*_ROOT` に統一し、次の3つを絶対パスで指定する。`config.json` は `paths`（以下3つの必須キー）、`preferences`（好み・購入予算・既定Platform/Visibility）、`proposal`（頻度・探索範囲）、`packages`（導入許可）、`local_ai`（endpoint、model、supports_images、max_calls）の5節とする。local_aiはループバックのOpenAI互換HTTP APIだけを許可し、外部リダイレクトを拒否する。max_callsの既定0は無効。初回selectはRust GUIで不足するROOTをディレクトリ選択し、config.jsonのpaths節を他の節を保持して原子的に保存する。既定値はPlatform=windows、Visibility=private、購入予算・local_ai.max_calls=0、追加導入許可=falseとする。CLI単独で必須設定が不足する場合は設定キーと再開方法を示す。

| 入力 | 正本 |
| --- | --- |
| `BOOTH_ROOT` | [BOOTH Library Manager](https://booth.pm/announcements/893)の保存済み商品情報、画像、購入ファイル（配下の `b<数字>/`） |
| `UNITY_PROJECT_ROOT` | 既存Avatarsプロジェクトの`Assets/`、`Packages/vpm-manifest.json`、`ProjectSettings/ProjectVersion.txt` |
| `OBSIDIAN_VAULT_ROOT` | Obsidianで開くVaultのルート（生成物） |

組み合わせ、参考画像、プロジェクト固有の知見と実行結果は `UNITY_PROJECT_ROOT/.kaihenfactory/` に保持する。利用者共通の好みと予算の正本は config.json、プロジェクト固有の選択・結果の正本は各Unityプロジェクトとする。Kafstylerの既存コマンドが必要とする `OBSIDIAN_VAULT_PATH` には実行時に `OBSIDIAN_VAULT_ROOT` を渡す。

BOOTHのログイン・購入・ダウンロード・ライブラリ管理は既存ツールに委ねる。[自動DL拡張機能](https://booth.pm/ja/items/7858580)は任意。BOOTH_ROOT直下の `b<数字>/` を保存単位とし、再帰的に商品ファイル・画像（実在する拡張子）・.unitypackageを列挙する。保存フォルダ名をローカルの識別子 `booth_folder` とし、商品ページURLまたは取得元の明示的な商品IDで対応を確定する。商品名・画像・商品IDの取得元と相対パスを保持する。購入記録と実在ファイルを別々の事実として扱う。商品情報の未取得項目はNULL、表示名はフォルダ内のファイル名等で補う。ローカル購入物は1保存フォルダを1商品として `product_key=local:<booth_folder>` で識別する。個別ファイルは商品内の相対パスで識別する。複数商品同居が実物から判明した場合は誤結合せず停止する。確認済みBOOTH商品IDは属性として保持し、未購入候補は `product_key=booth:<product_id>` とする。購入後は確認済み商品IDで旧候補キーと保存フォルダキーを対応付け、重複表示しない。既存の[読み取り実装](https://github.com/KAFKA2306/avatars2509/blob/main/tools/vrc_dressup.py)を参照する。BOOTH Library Managerの非公開データ形式は導入環境の実物から確定する。[boothitemmanager](https://boothitemmanager.pages.dev/api/v1/manifest.json)は追加購入候補や商品情報の補助資料とし、所有状況はBOOTH Library Managerから取得する。

## dbt / DuckDB

uvで実行するPythonはBOOTHの保存ファイル、.unitypackage（tar.gz）のpathname・asset・asset.meta、Unityの.meta・テキスト形式YAML・VPM manifest・利用者入力と結果を読み、UTF-8 NDJSONを `Library/KaihenFactory/sources/` に原子的に出力する。C#はUnity Editorでのみ確定できるPrefabAssetType・継承・入れ子・MonoScript型・GlobalObjectId・変更可能なserialized propertyと値を同じNDJSON形式に出力する。各行に取得元・相対パス・識別子・入力のSHA-256を保持する。抽出単位はproducts（product_key、booth_folder、product_id、name、product_type、purchased、saved、image_path、source、sha256）、packages（product_key、package_path、sha256、source）、assets（GUID、fileID、path、type、references、source、sha256）、prefabs（GUID、descriptor、source GUID、components、properties）、CAU設定、requests、results（CLI改変結果のみ）、events（Upload・問題・解決）とする。任意項目の欠損はNULL、取得失敗は原因を返す。抽出済みの相対パス・サイズ・mtime（取得可能ならファイルIDも）に差分がないファイルは既存抽出結果を再利用する。変更されたファイルのみストリームでハッシュと必要情報を取得し、実行直前の選択対象は内容を確定する。正常な列挙で消失したファイルは現行台帳から除外し、購入・改変履歴は保持する。結合・分類・差分・適用可否・文書生成はdbt SQLが担当する。

`mise run select` は常にRust GUIを起動する。初回はcatalog.jsonなしで起動し、GUIが不足ROOTを保存した後にPythonの抽出→dbt→catalog生成をバックグラウンドで起動して読み込む。以後は最後に成功したデータを即時表示する。Unityの型解決・Prefab解析は初回および関連資産・manifest・Editor版に差分が生じた際に必要な対象のみ取得する。選択0件でも未取得のUnity情報が必要な場合はスキャン用Batchmodeを実行できるが、画像閲覧・追加操作は商品IDまたは保存フォルダ識別子で先行できる。実行対象に未解決のUnity情報があれば `kaihen` がスキャン→dbt再計画→実行を順に行う。Editorが起動中の場合は未解決のまま閲覧・選択を継続し、保存して閉じた後にスキャンする。スキャン結果は関連入力の更新識別子と対応付ける。

[dbt公式構成](https://docs.getdbt.com/best-practices/how-we-structure/1-guide-overview)に従い、`staging/stg_<source>__<entity>`、`intermediate/int_<entity>_<operation>`、`marts/mart_<purpose>` に置く。必要な利用目的ごとに次のモデルを提供し、同じデータはviewと参照で共有する。

| モデル | 1行の粒度と必須情報 |
| --- | --- |
| `mart_products` | product_key。確認済み商品ID、名称、商品種別、購入状況、保存状況、商品画像パス、出典 |
| `mart_unitypackages` | product_key × .unitypackage相対パス。更新識別子 |
| `mart_assets` | Unityプロジェクト内の資産GUID。パス、型、依存参照、取得元。購入ファイル内のGUID・パスはproduct_key・.unitypackage相対パス・GUIDをキーにしたstagingから結合する |
| `mart_avatar_prefabs` | VRC Avatar Descriptorを持つPrefab GUID。product_key、確認済み商品ID、PrefabAssetType、継承元GUID、配布元、改変元としての指定 |
| `mart_combinations` | アバターproduct_key・改変元Prefab GUID（未特定ならNULL）× 選択可能なproduct_key・Prefab候補。対応根拠、適用方法、不足依存、適用可否。個々の候補をGUIで組み合わせる |
| `mart_uploads` | 選択ID × 指定Platform。選択ID単位のPrefab生成・CAU登録結果と、Platform単位のBuild・Upload結果をstagingから結合する。入力・出力GUID、入力更新識別子、Blueprint ID、根拠を保持する |
| `mart_issues` | 問題の識別子 × 適用範囲。エラー・クラッシュ・不具合の発生履歴、原因、対処、再発条件、解決根拠、現在の状態を1つのtableに集約する |
| `mart_vault_files` | Vaultの相対pathとUTF-8 content。1行1ファイル |

商品ID、GUID、fileID、GlobalObjectId、CAU設定パスとavatarName、Blueprint IDをそれぞれの実体の識別に使用する。配布元のAvatar Prefabは購入ファイルのGUIDで特定し、改変元は利用者が指定したAvatar Prefabとする。Regular Prefab、Prefab Variant、衣装やギミックを含むPrefabを選べる。UnityのPrefabAssetTypeと継承関係は用途と区別する。Prefabの取得にはAssetDatabase・PrefabUtilityを利用し、未解決の参照はNULLとする。商品説明・名称による候補、Prefabや配布元の根拠に基づく対応、実際の適用結果を区別する。既存avatars2509のModifications/records.json・Inventory・CAU結果を読み取り専用の移行元としてdbtへ接続し、実在するGUIDと明示的な履歴を対応付ける。変換経路・各itemの入出力Prefab GUID・Profile/config・実行結果は選択結果に保持する。

## 組み合わせの選択

Rustの小規模デスクトップアプリ（[egui / eframe](https://github.com/emilk/egui)、egui_extras）を使用する。ローカル画像を直接表示し、UnityやWebサーバーの起動を伴わない軽量な選択専用アプリとする。実際の速度・容量は実装時の計測対象であり、方式の優位性は未実証。[共通デザイン契約](https://github.com/KAFKA2306/kafstyler/blob/main/COMMANDS.md#共通デザインの適用)と[designトークン正本](https://github.com/KAFKA2306/design/blob/main/tokens/foundation.tokens.json)を適用する。上流のpaperテーマを採用し、トークンから色・角丸・書体・寸法・無影設定を読み込む。日本語表示・キーボード操作・読込中・空・失敗・未確認の表示を備える。アバターと衣装・髪型・アクセサリーの商品画像を並べ、所有済み・対応アバター・適用可否で絞り込む。適用する資産を複数追加し、置き換える既存Objectを選べるようにする。BOOTH_ROOTの実在画像を直接表示し、画面内の画像のみ遅延読込・メモリ内再利用する。画像未取得の商品は名称で表示する。改変元Prefabの指定・解除、選択の複製・取消・修正・再開を提供する。実際の改変後の外見はUnityのPreviewで確認する。

入力は画像付き選択、Color・BlendShapesの数値・Toggles等の構造化指定、参考画像、自然言語の順に優先する。変更可能な項目と範囲は実際のPrefab・Material等から取得する。未指定項目は現状を保持する。自然言語は最後の手段とし、ローカルAIが構造化候補へ変換する。

GUIの操作は「追加」と「未処理をすべて実行」に分離する。「追加」は選択JSONの保存と画面更新のみで完結する。「未処理をすべて実行」は `mise run kaihen` を別プロセスで起動する。dbtの処理完了後、PythonがdbtのGUI用viewから `Library/KaihenFactory/catalog.json` にUTF-8 JSONを原子的に出力する。GUIはcatalog.json、requests、active-attempt.jsonを読み、results・eventsの変更を検知したら `mise run sync` を起動する。syncは変更抽出→dbt→catalog生成だけを行いUnity改変・Uploadは起動しない。全DB書き手は同じ `Library/KaihenFactory/writer.lock` のOSロックを使う。競合時のsyncは即時blocked（終了75）とし、GUIは前回成功のカタログを保持し、処理中表示と更新要求を維持してロック解放後に再試行する。Upload直後も手動kaihenを待たず更新する。SQLの状態判定をRustで再実装せず、更新中は前回成功したカタログと更新中表示を維持する。選択詳細・問題一覧から手動Upload確認、issue、resolutionの根拠をeventsへ原子的に新規保存できる。[DuckDBの並行処理契約](https://duckdb.org/docs/stable/connect/concurrency.html)に従い、DBアクセスは単一のCLI実行に集約する。未処理件数、処理中、CAU Upload待ち、Upload済み、停止理由を既存の選択・実行結果・dbtモデルから表示する。

手動選択・AI提案とも`.kaihenfactory/requests/<selection_id>.json` に一組み合わせを記録する。保持する情報は次の通り。

- `selection_id`、`origin`（manual / request / scheduled）、`avatar_product_key`、`avatar_prefab_guid`、`items`（順序付き配列。各要素は `product_key`、`prefab_guid`、`remove_objects`〔置き換える既存Objectのobject_ref〕）、`avatar_name`、`platforms`（windows / quest / ios）、`visibility`。
- `upload_mode`（new / update）、`upload_setting_id`（CAU設定パスとavatarName）、更新時の`blueprint_id`、`overrides`（object_ref、property_path、型付きvalue）、`decision`（proposed / accepted / rejected / cancelled）、`supersedes_selection_id`（後継選択のみ）。参考画像の参照、必要時の自由記述。object_refはtarget_scope（avatarまたはitemの配列位置）、asset_guid、fileID、入れ子インスタンスの識別子の共通構造とする。GlobalObjectIdはUnityの解決根拠として使用し、継承・入れ子の対応から選択した派生側インスタンスを一意に解決できない場合は停止する。
- 未特定のGUIDは候補保存時にはNULLを許す。採用後の実行には改変元・各資産のPrefab・適用方法・依存・更新先の一意な特定が必要。dbtはitemsの配列位置を選択内の識別子として展開し、依存欠損、GUID/パスの衝突、未解決remove_objects、同一インスタンス・プロパティへの異なる値などの構造的衝突を特定する。同一操作の同一値は統合し、競合する値は明示的に解決する。貫通・ポーズ・BlendShapeによる外見の干渉はUnity Previewで扱う。新規登録時のBlueprint IDは空とする。選択の追加・更新は同一ディレクトリ内の一時ファイルから原子的に置換する。採用時に内容を固定し、実行中または実行済みの選択を変更する場合は新しい選択IDを発行する。後継選択の採用により旧選択のsuperseded状態を導出し、旧選択を未処理件数から除外する。履歴と発行済みBlueprint IDは保持する。後継が同一Avatarを更新する場合はupdateを指定し、旧Uploadイベントで確定したBlueprint IDを引き継ぐ。変更後のPlatform別成果に対応する成功根拠を利用する。実行開始時の採用済み選択ID・内容ハッシュ・入力更新識別子を固定する。

改変元Prefabの選択履歴、衣装や配色の好みは既存の選択・採用・却下・修正からdbtで取得する。明示的に指定した好み、購入予算、提案頻度・探索範囲は `config.json` に設定する。所有資産と商品情報から提案し、選択結果を次の提案に利用する。追加購入が必要な場合は不足条件・商品・費用を示す。購入とCAUの一括Upload開始は利用者が行う。

## Unityでの改変

VPMは[vrc-get](https://github.com/vrc-get/vrc-get)を標準CLIとする。Unityの版はProjectVersion.txtとVRChat SDKの対応版から決める（既存実装の対応版：2022.3.22f1）。既存プロジェクトの`Packages/vpm-manifest.json`を正本とし、対応するVPM repositoryとパッケージ版を選ぶ。`vrc-get install`、`vrc-get resolve`、`vrc-get outdated`を利用する。必要な版の依存を導入してからUnityを起動する。開発時はUnityの[Embedded package](https://docs.unity3d.com/2022.3/Documentation/Manual/upm-embed.html)を使う。リポジトリの `unity/` を唯一の実装正本とし、kaihenの初期化処理が変更分を `UNITY_PROJECT_ROOT/Packages/com.kaihenfactory.avatar/` へ一方向に反映する。初回のEmbedded配置とVPM配布物の生成は同じ規則で、パッケージIDと正規化したパッケージ相対パスを固定のUUID v5名前空間に入れたGUIDから、Unityの対象版に合うImporterの `.meta` を生成する。生成物はGitに入れない。配布物は公開ソースだけから生成し、利用者の `.meta` を読まない。既存 `.meta` は上書き・削除せず、GUID不一致のEmbedded版からVPM版への移行は参照の保全方法が確定するまで停止する。公開実装はGUIDによるアセット・asmdef参照を持たず、型名・アセンブリ名・Unity APIで解決する。配置先の利用者による変更は差分を示して止める。依存パッケージは公式VPM repositoryを `vrc-get repo add <url>` で登録し、Pythonが `unity/package.json` のvpmDependenciesを読み、既存locked版との適合を確認して、許可された不足依存のみ `vrc-get install <id> <version>` と `vrc-get resolve` で解決する。Embedded packageの自動依存解決を前提とせず、導入版のCLIで解決可能な版を選ぶ。配布版はVPM repositoryで導入し、既存の埋め込み版がある場合は利用者の変更を保全して切り替える。CLIの契約は[vrc-getの公式README](https://github.com/vrc-get/vrc-get/blob/master/README.md)に従う。

### 必須パッケージ

必須パッケージを導入・実行条件で区分する。全件必須と対象資産・Platform・作業による条件付き必須を混同しない。Unityの `unity/package.json` のvpmDependenciesにはSDK、NDMF、Modular Avatar、CAU、AAO、LAC、Light Limit Changer、Floor Adjusterの8件を直接依存として定義し、標準4ツールを未導入のままスキップしない。その他は条件付き依存として、[avatars2509のlocked構成](https://github.com/KAFKA2306/avatars2509/blob/main/Packages/vpm-manifest.json)を実績のある版の起点とする。欠けた依存はconfig.jsonのpackages節で認可された場合だけ導入する。

| 区分 | パッケージ | 必須になる条件 |
| --- | --- | --- |
| SDK・基盤 | `com.vrchat.avatars`（VPMが解決する `com.vrchat.base` を含む）、`nadena.dev.ndmf` | 全改変 |
| 衣装統合 | `nadena.dev.modular-avatar` | 標準の非破壊衣装適用 |
| 最適化 | `com.anatawa12.avatar-optimizer`、[LAC](https://lac.limitex.dev/ja/docs/components/texture-compressor/) `dev.limitex.avatar-compressor` | 生成Avatarの標準最適化・圧縮 |
| 明るさ・足元 | [Light Limit Changer](https://azukimochi.github.io/LLC-Docs/docs/v1/tutorial/howtouse-basic/) `io.github.azukimochi.light-limit-changer`、[Floor Adjuster](https://github.com/Narazaka/FloorAdjuster) `net.narazaka.vrchat.floor-adjuster` | 生成Avatarの標準調整 |
| Upload | [CAU](https://github.com/anatawa12/ContinuousAvatarUploader) `com.anatawa12.continuous-avatar-uploader` | CAU登録・Upload |
| 資産依存 | `com.vrcfury.vrcfury`、`jp.suzuryg.face-emo`、`jp.lilxyzw.liltoon`、その他Prefab・Material・Animatorが参照するパッケージ | 選択資産が実際に参照する場合 |
| 衣装変換 | MochiFitter / SuperMochiFitter / RetargetOutfit | 非対応衣装の変換に採用した経路のみ |
| Platform変換 | VRCQuestTools等 | 対象Platformへの変換が必要な場合 |
| 追加最適化 | RuruneOptimizer、Meshia、lilNDMFMeshSimplifier、d4rkAvatarOptimizer | 標準最適化で不足し、適用条件が一致する場合 |
| Preview・Editor作業 | Gesture Manager、lilAvatarUtils、[anatawa12's gists pack](https://vpm.anatawa12.com/gists/ja/)（`com.anatawa12.gists`） | 対話操作・必要なEditor機能を利用する場合 |
| Editor拡張開発 | [UnityAgent SDK・MD3 SDK](https://lighfu.github.io/vpm/)（`com.ajisaiflow.unityagent.sdk`、`net.ajisaiflow.md3sdk`） | SDKを使う拡張実装がある場合のみ |
| 導入・推移依存 | VPM resolver（`com.vrchat.core.vpm-resolver`）、Editorローカライズ（`com.anatawa12.custom-localization-for-editor-extension`） | VPMまたは採用パッケージの依存解決に従う。生成Avatarの直接依存にしない |

条件付き必須は実際の参照と処理経路からdbtで導出し、VPMの推移依存を別途固定しない。導入済みという事実だけで必須にしない。

Light Limit Changer・Floor Adjuster・Avatar Compressor・AAOは継承元と入れ子を含む既存コンポーネントを特定し、既存設定を優先して利用する。欠けている場合は導入版の公式Prefab・コンポーネント・初期設定を使用する。Floor Adjusterは明示された調整値または既存値を引き継ぎ、靴を変更した場合は足元のPreviewで利用者が値を確定する。自動計算は導入版の公式機能で決定可能な場合に利用する。Avatar CompressorはPlatform別の設定と既存の品質設定に従い、未指定値は公式既定値を使う。

### 既存パッケージ

[avatars2509のVPM manifest](https://github.com/KAFKA2306/avatars2509/blob/main/Packages/vpm-manifest.json) の dependencies と locked を実績のある構成として参照する。利用者のプロジェクトの manifest から実際の導入版・依存関係を取得し、選択した資産の構成に応じて次の既存機能を利用する。

| 用途 | 実装で参照するコンポーネント・API |
| --- | --- |
| SDK | [VRC Avatar Descriptor](https://creators.vrchat.com/avatars/creating-your-first-avatar/)、[Playable Layers](https://creators.vrchat.com/avatars/playable-layers/)、[Expressions Menu / Expression Parameters](https://creators.vrchat.com/avatars/expression-menu-and-controls/)、[PhysBones](https://creators.vrchat.com/common-components/physbones/)、[Contacts](https://creators.vrchat.com/common-components/contacts/)、[対応コンポーネント一覧](https://creators.vrchat.com/avatars/whitelisted-avatar-components/whitelisted-avatar-components/) |
| Modular Avatar | [Merge Armature](https://modular-avatar.nadena.dev/docs/reference/merge-armature)、[Bone Proxy](https://modular-avatar.nadena.dev/docs/reference/bone-proxy)、[Merge Animator](https://modular-avatar.nadena.dev/docs/reference/merge-animator)、[Parameters](https://modular-avatar.nadena.dev/docs/reference/parameters)、[Menu Installer](https://modular-avatar.nadena.dev/docs/reference/menu-installer)、[Menu Item](https://modular-avatar.nadena.dev/docs/reference/menu-item)、[Object Toggle](https://modular-avatar.nadena.dev/docs/reference/reaction/object-toggle)、[Shape Changer](https://modular-avatar.nadena.dev/docs/reference/reaction/shape-changer)、[全コンポーネント](https://modular-avatar.nadena.dev/docs/reference) |
| VRCFury | [Armature Link](https://vrcfury.com/components/armature-link/)、[Full Controller](https://github.com/VRCFury/vrcfury.com/blob/main/docs/40-components/full-controller.mdx)、[Toggle](https://vrcfury.com/components/toggle/)、[FuryComponents API](https://vrcfury.com/api/)、[全コンポーネント](https://vrcfury.com/components/) |
| 非破壊ビルド | [NDMF](https://github.com/bdunderscore/ndmf) |
| 最適化 | AAO [Trace And Optimize](https://vpm.anatawa12.com/avatar-optimizer/ja/docs/reference/trace-and-optimize/)・[Component Scripting API](https://vpm.anatawa12.com/avatar-optimizer/ja/docs/developers/component-api/)、[d4rkAvatarOptimizer.cs](https://github.com/d4rkc0d3r/d4rkAvatarOptimizer/blob/main/Editor/d4rkAvatarOptimizer.cs) |
| 衣装変換 | [MochiFitter / SuperMochiFitterの操作・適用条件](https://mochifitter-guide.mochimochiomochi310.workers.dev/)、[商品・導入元](https://booth.pm/ja/items/7657840) |
| 表情・表示・調整 | [FaceEmo](https://suzuryg.github.io/face-emo/)、[Gesture Manager](https://github.com/BlackStartx/VRC-Gesture-Manager)、[lilToon](https://github.com/lilxyzw/lilToon) |
| 追加最適化 | [RuruneOptimizer](https://github.com/illusive-isc/RuruneOptimizer)、[Meshia Mesh Simplification](https://github.com/RamType0/Meshia.MeshSimplification)、[lilNDMFMeshSimplifier](https://github.com/lilxyzw/lilNDMFMeshSimplifier) |
| Editor拡張 | [lilAvatarUtils](https://github.com/lilxyzw/lilAvatarUtils)、[UnityAgent](https://github.com/lighfu/Unity-Agent)。その他の導入済み依存はmanifestに従う |

既存Prefabに設定されたコンポーネントと依存を優先する。dbtにはPrefabの直接参照と継承・入れ子のPrefabを通じた参照を区別して取り込み、UnityのAssetDatabaseと型情報からMonoScript GUIDをパッケージID・コンポーネント型に結合する。導入済み・実際に参照されるコンポーネント・Editor専用の依存を区別して適用する。最適化は各ツールの対応条件・処理順序に従い、同一処理には適切な一つを選ぶ。追加パッケージは対象資産・Platform・必要な操作に応じて選定する（例：[VRCQuestTools](https://github.com/kurotu/VRCQuestTools) はAndroid向け変換が必要な場合）。版は manifest と VPM の依存解決に従う。

### 資産特定と衣装適用

dbtで採用済みの選択を資産台帳へ結合し、元Prefab・各選択資産のPrefab・.unitypackage・不足依存・適用方法・出力先を特定する。.unitypackageとUnity資産のGUID参照から必要な依存を再帰的に解決する。[既存の選択的取り込み実装](https://github.com/KAFKA2306/avatars2509/blob/main/tools/vrc_dressup.py)を参照し、Pythonのtarfileで必要GUIDの依存閉包を抽出する。GUID・pathname・asset.metaの一致、Assets/配下への正規化、通常ファイルであることを取り込み境界で確定する。導入済みVPM資産のGUIDは既存パッケージを優先し、必要なfileID・型・参照が解決する場合に再利用する。同じGUID・asset本体のSHA-256・インポーター種別が一致する既存資産は既存metaを保持して再利用する。metaのバイト差はインポート時の正規化や利用者設定の差として扱い、必要なfileID・型・参照が解決することを条件とする。フォルダはGUIDと既存パスで照合する。未導入の資産だけを元GUIDとmetaを保持して配置する。GUIDが同一でasset本体が異なる非VPM資産、異なるGUIDの同一パス、参照不能な依存は該当選択をstoppedとして原因と解消条件を示す。VPMの更新はvrc-getに委譲する。決定済みの入力を `Library/KaihenFactory/upload-request.json` に生成する。schema_version、selections配列（selection_id、入力ハッシュ、改変元GUID、itemsごとの適用方式・確定済みGUIDと依存、remove_objects、型付きoverrides、出力パス、CAU設定、Platform、upload_mode、保存済みBlueprint ID）をC#へ渡す。

1. 対応アバター用衣装は配布元の設定を優先する。既存のModular Avatar・VRCFury等のコンポーネントを保持し、必要な場合は[Setup Outfit](https://modular-avatar.nadena.dev/docs/distributing-prefabs/for-outfit-creators) / [Merge Armature](https://modular-avatar.nadena.dev/docs/reference/merge-armature)を使う。
2. 非対応衣装はMochiFitter / SuperMochiFitterのsource・target双方のProfileと方向別config、またはRetargetOutfitの実際の対応条件を使用する。source→template→targetの方向別config・deformationデータ・実行ファイル・対応版・呼出可能なAPIを確認し、利用可能な経路を選ぶ。[既知の欠損・制約](https://github.com/KAFKA2306/avatars2509/blob/main/Docs/MOCHIFITTER.md)を参照する。Batchmodeで実行できる変換のみ自動実行し、それ以外は既存Editor機能による手動変換または対応済み衣装を選ぶ。商用ツールへの接続は導入済みの版に限定し、任意依存の参照はasmdefのversionDefines等で分離する。実行ごとに今回のsource/targetを設定し、出力されたFit PrefabのGUIDと変換結果を結ぶ。既存の設定判定だけで変換済みとは扱わない。設定の既存位置は`Assets/OutfitRetargetingSystem/Editor/`と`Assets/OutfitRetargetingSystem/SuperMochiFitter/Editor/`。
3. 必要な購入資産を取り込んでからPrefabUtility.InstantiatePrefabとSaveAsPrefabAssetで選択元のPrefab Variantを生成する。itemsの指定順に配置し、衣装に含まれるAvatar Descriptor・Pipeline Managerは派生側で除去または無効化する。対象インスタンスを一意に解決してPrefab Overrideを適用する。Material等の共有資産への変更は選択IDと対象スコープに対応する派生資産をAssets/KaihenFactory/Materials/等へCopy-on-Writeし、対象Rendererだけを参照し直す。選択IDごとに変更前の資産を復元可能にし、requestsのremove_objectsで指定した既存ObjectをPrefab継承関係から一意に解決し、無効化する。指定なしは既存Objectを保持する。Unityは `-batchmode -nographics -projectPath -executeMethod -quit` でC#を実行する。同じプロジェクトがEditorで開いている場合は保存して閉じる操作を案内し、未処理の選択を保持する。[UnityのCLI契約](https://docs.unity3d.com/2022.3/Documentation/Manual/EditorCommandLineArguments.html)に従う。
4. [Modular Avatar](https://modular-avatar.nadena.dev/)・[NDMF](https://github.com/bdunderscore/ndmf)の非破壊ビルド処理を優先する。既存衣装がVRCFury・FaceEmo・lilToon等を必要とする場合はそのパッケージを利用し、既存のFX・Expression Parameters・ギミックを再利用する。Material・Texture・SkinnedMeshRenderer・mesh・bones・rootBone・serialized referenceを解決し、BlendShapes・骨格比の調整を[Avatar Optimizer](https://github.com/anatawa12/AvatarOptimizer)の最適化前に行う。VRC Avatar Descriptor、Playable Layers、Expressions Menu、Expression Parameters、PhysBones、Contacts、Constraints、Visemes、Eye Lookを保持する。骨格のScale補正は実際のTransformとMAの設定を基に行う。BlendshapeSync/Shape Changerの対応と利用者指定を優先して靴・足・体型をAAO前に調整する。FaceEmoは一貫した世代のFX・Menu・Parametersの組として維持し、重複のみ派生側で解消する。SDKの同期容量、Menu上限、同名パラメータ型、Write Defaultsの競合を実際の構成から解決する。
5. 必須パッケージのLight Limit Changer、Floor Adjuster、Avatar Compressorの設定を適用し、派生PrefabとMaterialを`Assets/KaihenFactory/Prefabs/`と`Assets/KaihenFactory/Materials/`に保存する。Avatar Nameを表示名に用い、出力先とGUIDを選択IDに結ぶ。出力Prefabは選択IDとの対応を保持し、再開時は保存済みのGUID・実行結果から同じ成果を再利用する。新規選択のファイル名衝突はAssetDatabase.GenerateUniqueAssetPathで解決する。

既存の実装・運用事例は[改変フロー](https://github.com/KAFKA2306/avatars2509/blob/main/Docs/DRESSUP-AUTOMATION-PLAYBOOK.md)、[衣装適用](https://github.com/KAFKA2306/avatars2509/blob/main/Docs/MODBASE-DRESSUP-GUIDE.md)、[資産の識別](https://github.com/KAFKA2306/avatars2509/blob/main/Docs/STAR-SCHEMA.md)、[VPM依存関係](https://github.com/KAFKA2306/avatars2509/blob/main/Packages/vpm-manifest.json)を参照する。[DressupAutomation.cs](https://github.com/KAFKA2306/avatars2509/blob/main/Editor/DressupAutomation.cs)のVariant生成、入れ子Descriptor処理、Scale/BlendShapes、ギミック統合、参照解決、CAU登録、および[Phase2Repairs.cs](https://github.com/KAFKA2306/avatars2509/blob/main/Editor/Phase2Repairs.cs)のMaterial・AlphaMask・AudioClip・衣装別補正を再利用する。欠損参照と意図された空参照・未使用ボーンを区別し、出典と適用条件が一致する修復を派生側に適用する。既存の[既知の不具合](https://github.com/KAFKA2306/avatars2509/blob/main/KnownDefects/known-defects.json)を入力・実行条件に還元し、個別の名称・固定数値・旧Scene削除処理・独立検証工程の移植を避ける。同等機能がある上流ツールへ委譲する。具体のAPIは導入版の公式資料・ソースから確認して使用する。

### Upload

[Continuous Avatar Uploader](https://github.com/anatawa12/ContinuousAvatarUploader)（`com.anatawa12.continuous-avatar-uploader`）の[AvatarUploadSetting](https://github.com/anatawa12/ContinuousAvatarUploader/blob/master/Editor/AvatarUploadSetting.cs)を`Assets/Uploader/`に登録・更新し、avatarName・avatarDescriptor・Platform別の `windows.enabled`、`quest.enabled`、`ios.enabled` を設定する。VisibilityはVRChat SDKのAvatar公開設定に従う。GlobalObjectIdとCAUの参照解決処理で対象を特定する。新規Avatarの初回Variant生成時にだけ継承したPipeline ManagerのBlueprint IDを空にする。発行済みIDをPrefab、CAUの結果、保存済みイベントから照合し、一度発行・保存されたIDを以後のPlatformと再開で保持する。矛盾やID発行後の保存失敗が疑われる場合はContent Managerで対象を確定してから再開する。updateでは選択された既存IDを保持する。同一CAU設定・出力Prefab・Blueprint IDに対する競合する選択は順序を確定する。個別のAvatarUploadSettingを唯一のUpload入力とし、実行ごとのグループは生成しない。Unityの `Tools > KaihenFactory > Select pending CAU settings` は、既存catalog.jsonのWindows・cau_registered行から、結果・Prefab・CAU設定の対応が取れるものだけをProjectで複数選択する。履歴がカタログより新しい場合は再同期を求める。利用者は[CAUの標準複数選択Inspector](https://github.com/anatawa12/ContinuousAvatarUploader/blob/v0.3.12/Editor/AvatarUploadSettingEditor.cs)の `Upload N Avatars` または `Upload This Avatar` で開始する。CAUの実際の対象（既存の一時設定を含む）と結果不明のUploadを確認してから再開する。既存のグループ資産と過去の結果は削除・変更しない。

描画が必要な操作は対話型Unity Editorで行う。Prefabを新規Instantiateした隔離Previewで正面・斜め・背面・足元、Clipping、BlendShapes、Expressions、Togglesを確認する。SDKのValidations・Auto Fix・Build & TestおよびGesture Managerを利用する。単一出力Prefabに対するNDMF等の非破壊ビルド時変換を基本とする。導入版で単一Prefabから複数PlatformへのUploadが成立しない場合は別選択に分け、同一Avatarの更新は確定済みBlueprint IDを引き継ぐ。必要な変換は導入済みツールへ委譲する。Previewは必要なものだけ `.kaihenfactory/previews/<selection_id>/` に保存し、実際の出力GUID・Platformと対応付ける。

[VRChat Creator Guidelines](https://hello.vrchat.com/creator-guidelines)と[CAUの標準手順](https://github.com/anatawa12/ContinuousAvatarUploader/blob/master/README.ja.md#2-アップロードする)に従い、アカウント所有者が自身のサインイン済みEditorのCAUで対象・Platform・公開設定を確認し、CAUのUploadボタンを一度押す。以後の連続Build・UploadはCAUに委ね、アバターごとの開始操作を要求しない。KaihenFactoryはUploadの代理実行、認証情報の取得、CAUの開始ボタンの自動操作を行わない。利用者が開始した一括Uploadに伴うCAU/SDKの実行結果をUnity Editor拡張で取得し、CAU設定・選択ID・対象Platform・Blueprint IDに結ぶ。[CAU UploadOrchestrator](https://github.com/anatawa12/ContinuousAvatarUploader/blob/master/Editor/UploadOrchestrator.cs)と[SDK Upload処理](https://github.com/anatawa12/ContinuousAvatarUploader/blob/master/Editor/Uploader.cs)の導入版を参照し、公開されたSDKのUpload成功・エラー通知または対応する実行ログから、対象CAU設定・Prefab・Platformに結び付いた成功/失敗の根拠を取得する。CAU 0.3.12はSDKの `VRCApi.UpdateAvatarBundle` を直接awaitするため、SDK Builderの成功通知を前提としない。[導入版のUploadOrchestrator](https://github.com/anatawa12/ContinuousAvatarUploader/blob/v0.3.12/Editor/UploadOrchestrator.cs)と[Uploader](https://github.com/anatawa12/ContinuousAvatarUploader/blob/v0.3.12/Editor/Uploader.cs)の契約に限定して、読み取り専用のイベント購読で同一設定・Platform・実行位置の開始と終了を対応付ける。終了通知は失敗時や無効Platformでも発生するため、Windows有効・CAUのエラー件数不変・同一出力の変更なし（Blueprint IDの保存だけ許容）・保存済みBlueprint IDを条件として `source=cau_0_3_12` の成功イベントを記録する。CAU内部型をコンパイル時に直接参照せず、版や観測条件が不一致なら自動記録せず手動確認に戻す。SDK通知による記録とCAU実行結果による記録を混同しない。Blueprint IDは保存されたPrefabから再取得する。Editor拡張は通知を受け取った時点で `.kaihenfactory/events/<event_id>.json` を一意の名前で原子的に新規作成する。Uploadイベントはevent_type、selection_id、実行時の出力Prefab GUID・内容識別子、CAU設定、Platform、時刻、build/upload結果、Blueprint ID、出典を持つ。Upload結果と発行済みBlueprint IDの記録の正本はeventsのみとし、resultsはCLI改変結果に限定する。dbtはイベント原本からPlatform別の結果を導出する。成功イベントは後続の失敗で消去せず、現行成果と対応する結果を使用する。Blueprint IDはローカルの改変処理と `wiki/avatars.md` に限り表示・参照できる。公開文書、共有ログ、`wiki/issues.md` では伏せる。通知を失った場合はEditor.log・保存された設定・Blueprint ID・Content Managerを照合し、成功根拠が不足するPlatformは未確定とする。利用者による実際の確認を根拠として記録できる。[avatars2509のCAU手順](https://github.com/KAFKA2306/avatars2509/blob/main/Docs/CAU-PROCEDURE.md)を参照する。

## エラー・クラッシュ・解決

CLI・Unity Batchmode・対話型Editor・利用者が観測した問題と対処結果は、Uploadと同じ `.kaihenfactory/events/<event_id>.json` に不変イベントとして記録する。共通項目はschema_version、event_id、event_type（error / crash / issue / resolution / upload）、発生時刻、attempt_id、selection_id（全体の問題はNULL）、工程、対象GUID・Platform、Unity/SDK/関連パッケージの版、入力更新識別子、症状・エラーコード、根拠。対処には対象問題、原因（未確定はNULL）、適用条件、変更内容、実際の結果と根拠を記録する。resultsはCLIのPrefab生成・CAU登録の結果のみを保持し、Upload・問題・解決の履歴はeventsから復元する。

dbtの `mart_issues` は問題の種類・正規化したエラーコード（なければ症状）・工程・選択・対象GUID・Platformから問題キーを導出する。原因の判明で問題キーを変えない。環境差を区別する必要がある場合はエラーコードと適用範囲に含める。同一イベントIDの重複を除き、同じ試行内の重複通知を統合する。1行にissue_id、分類（error / crash / issue）、症状、対象・適用範囲、初回・最終発生時刻、発生回数、原因、対処、再開条件、解決根拠、状態（open / resolved）、関連イベントIDを保持する。旧[既知の不具合](https://github.com/KAFKA2306/avatars2509/blob/main/KnownDefects/known-defects.json)と改変記録も出典付きで取り込む。未確認の報告は未確定として区別する。

差分のある操作を開始する直前にロック下で `Library/KaihenFactory/active-attempt.json` を原子的に保存し、終了結果の永続化後に削除する。次回ロック取得時に残存する試行を照合し、終端結果がない異常終了だけをattempt_idから決定したevent_idで1件記録してから削除する。終了コード・ログ等で原因を確定できる場合だけ補完する。noopは新しいイベントも実行中ファイルも作らない。未解決の問題は再開時に参照し、適用条件が一致する既知の対処を決定論的に利用する。解決は対象・入力・工程が一致する実際の成功根拠によって成立し、同じ問題が再発すればopenに戻る。解決イベントはissue_idと対象のoccurrence_event_idを参照し、対処・実際の成功根拠を持つ。過去の発生への対処は後続の再発を閉じず、解決済みの対処は再発後も参照できる。別対象の成功や単なるエラー消失は未解決のままとする。既知の対処をコード・SQL・設定へ還元し、再発時のLLM呼び出しを減らす。

mart_issuesはeventsを正本とする再生成可能な唯一の問題集計tableとする。Vaultには未解決・解決済みをまとめて表示し、頻発する問題と再利用できる対処を優先する。詳細は原本への参照とし、問題台帳のVault出力ではログ全文・認証情報・Blueprint IDを含む非公開IDを除く。

## Vault

Vaultの唯一の生成入口は `mise run vault`。最新の入力と結果から `dbt run --select +mart_vault_files` を実行し、uvで動くPythonがpath・contentを原子的に書き出す。kaihenとproposeは同じ入口を呼ぶ。1 Vaultを1 Unityプロジェクトに固定する。Vault直下の `.kaihenfactory-vault.json` に正規化したUNITY_PROJECT_ROOTと前回生成ファイルの相対パス一覧を原子的に保持する。管理情報が不在で index.md または wiki/ が存在する場合、あるいはプロジェクトが異なる場合は出力・差分削除の前に停止する。管理対象が全消去済みの空Vaultは初回として再生成できる。Vaultは閲覧専用の生成物とし、全内容をdbtから機械生成する。

| パス | 内容 |
| --- | --- |
| `index.md`、`log.md` | 目次、更新履歴 |
| `wiki/assets.md` | Avatar Prefabと衣装の画像一覧 |
| `wiki/combinations.md` | 利用者の条件に合う上位候補、未処理・採用済みの組み合わせ、適用可否、費用 |
| `wiki/avatars.md` | 改変後のAvatar、Preview、Upload結果 |
| `wiki/issues.md` | mart_issuesから生成するエラー・クラッシュ・不具合・解決台帳 |
| `wiki/requests/<selection_id>.md` | 選択 |
| `wiki/knowledge/<topic-slug>.md` | 再利用できる知見と出典 |

画像はBOOTH_ROOTや実際のPreviewの既存パスをURIエンコードした`file:///`で直接参照する。外部画像の表示形式はObsidianの対応範囲に従い、原本へのリンクを保持する。商品画像と実際のPreviewを区別する。[OKF v0.3](https://github.com/open-knowledge-format/open-knowledge-format/blob/527e81aff55992be21507e97004286789126f88c/SPEC.md)と[Knowledge Compiler](https://github.com/GoogleCloudPlatform/knowledge-compiler/blob/52e0f4bd2a01f2dec55c380d9ed4b42d38ace7fe/README.md)の構成に従う。生成対象は全消去後も再生成可能とし、.obsidianと利用者ファイルを保持する。log.mdは実行結果の有意な変化から生成し、noop時は同じ内容を維持する。取得失敗時は既存Vaultを保持する。OKFのfrontmatter・相対リンク・生成pathをdbtで定義する。前回生成物の一覧と今回のmart_vault_filesの差分から管理対象だけを削除する。外部ファイルの埋め込みは導入環境のObsidianに従い、原本へのリンクを常に表示する。

## 実装の配置と実行契約

| 基準 | パス | 責務 |
| --- | --- | --- |
| リポジトリ | `mise.toml` | 依存、select・sync・kaihen・vault・proposeの共通入口。Python環境はuv、主にdbt用 |
| リポジトリ | `config.json` | 利用者設定。Pythonが解決し、必要な設定値をdbt・Rust・Unityに渡す |
| リポジトリ | `Cargo.toml`、`src/main.rs` | Rust GUI、画像表示、初回ルート設定・選択JSON・手動イベントの保存、mise起動 |
| リポジトリ | `pyproject.toml`、`uv.lock`、`src/kaihenfactory/` | Pythonの抽出・設定解決・dbt実行・生成物出力・Unity CLI連携 |
| リポジトリ | `dbt/dbt_project.yml`、`dbt/profiles.yml`、`dbt/models/` | SQLモデルとDuckDB接続 |
| リポジトリ | `unity/package.json`、`unity/Editor/` | C# Editor拡張、VPMパッケージ`com.kaihenfactory.avatar` |
| Unity | `Library/KaihenFactory/sources/`、`Library/KaihenFactory/kaihen.duckdb`、`Library/KaihenFactory/catalog.json`、`Library/KaihenFactory/active-attempt.json` | NDJSON抽出結果、再生成可能なDB、GUI用の派生JSON、実行中の一時状態 |
| Unity | `Library/KaihenFactory/upload-request.json` | C#実行入力（dbtから生成） |
| Unity | `.kaihenfactory/requests/`、`.kaihenfactory/knowledge/`、`.kaihenfactory/previews/` | 選択・参考画像・知見・実際のPreview |
| Unity | `.kaihenfactory/results/<selection_id>.json`、`.kaihenfactory/events/`、`.kaihenfactory/checkpoints/<selection_id>/` | CLIの改変結果、Upload・実行・問題・解決イベントの原本、復元用資産 |
| Unity | `Assets/KaihenFactory/`、`Assets/Uploader/` | 派生資産、CAU設定 |
| Vault | `OBSIDIAN_VAULT_ROOT` | dbtからの出力 |
| Vault | `.kaihenfactory-vault.json` | 所属Unityプロジェクトと生成物一覧（ローカル専用） |

`select`は初期台帳または最後に成功した台帳から画像付き選択を提供する。`kaihen`は変更取得→dbt→採用済みでPrefab生成・CAU設定が未完了の選択の一括処理→結果取得→`mise run vault` を依存順に進める。実行開始時に選択の内容と参照資産の更新識別子を確定し、保存済みPrefab・CAU設定と照合して未完了の操作だけ再開する。必要なスキャン・取り込み後の型解決・Prefab生成を依存順に実行し、可能な限り同一Unity Batchmodeプロセスで順次処理する。Unity起動は未取得・更新されたUnity情報の取得または未完了の改変がある場合に限る。実行中に追加した選択は次回の実行対象とする。個別の失敗は依存する処理だけを停止し、独立した選択を続ける。CAU設定済みの選択はUpload待ちとして残し、既存のmart_uploadsから次回の対象を選ぶ。利用者がCAUで一度開始した後の連続Upload結果を取り込む。`mise run kaihen` はUpload結果の取込みだけでも実行できる。`mise run propose` は設定された予算・探索範囲・頻度とdbtの候補・選択履歴から新規提案を同じrequestsに保存し、GUIへ反映し `mise run vault` を呼ぶ。OSまたは既存の定期実行基盤から起動し、選択内容の正規化ハッシュと既存履歴を照合する。boothitemmanagerの実際のmanifestスキーマと更新識別子を確認し、対応する場合は変更shardのみ取得し、所有済み未適用・対応が確定した候補・予算内の追加購入候補を優先順に提示する。順位は適用可否、利用者の選択履歴、追加費用、未使用資産をSQLで決め、同一条件はproduct_key順にする。like数は人気の補助情報として扱う。却下済み候補は条件・資産・好みの変化があった場合に再提案する。SQLで候補を絞り込み、AIはconfig.jsonのlocal_ai.max_calls（既定0）の範囲内で参考画像・自然言語を解釈する。利用枠内で認可済みのローカルAI実行基盤のみを利用し、出力はrequestsと同じ構造のproposed候補とする。通常保守の差分がなければnoopとし、定期提案は設定された条件に従って探索する。未解決問題の再開条件の変化と解決イベントも差分に含める。

同じUnityプロジェクトとDuckDBへの書き込みは直列化する。元資産・.meta・Blueprint ID・利用者データを守る。購入資産、認証情報、個人設定は利用者環境に保持する。コマンドの結果は取得成功かつ差分なし=noop（終了0）、権限・利用者操作待ち=blocked（終了非0）、実行失敗=stopped（終了非0）、処理完了=done（終了0）。一括処理は独立した選択を続け、失敗が1件以上ならstopped、失敗がなくblockedがあればblocked。CAU登録まで完了した選択はコマンドdone・選択上はUpload待ちとする。選択の完了状態は全指定Platformの成功根拠から導出する。results/<selection_id>.jsonはPythonの単一書き手が更新し、Unity Batchmodeは今回の実行結果をLibraryへ返す。対話型Editorは不変イベントを出力する。resultsにはselection_id、入力内容ハッシュ・資産更新識別子、output_prefab_guid、upload_setting_id、Prefab生成・CAU登録の実行結果、該当する問題イベントへの参照を保存する。Uploadイベントと発行済みBlueprint IDはeventsから取得し、resultsに複製しない。実行時の排他はOSのプロセス終了で解放されるロックを使用し、処理中表示はロックと固定した実行対象から導出する。変更前のファイル・meta・存在有無と操作対象をcheckpoints/<selection_id>/に退避してから変更し、異常終了時は結果と実ファイルを照合して完了済みの操作を再利用する。不完全な変更だけを復元し、利用者の後続変更がある場合は対象を示して止める。ローカル処理の完了と結果の保存後に不要な退避物を削除する。Upload済みの結果とBlueprint IDは保持する。

通常の資産取得・差分・選択・対象特定・定型改変・修復・Vault生成はLLM呼び出し0回。ローカルAIは参考画像・自由記述の解釈、自律提案、定型処理で解けない問題に限って使う。知見は出典・適用条件とともに原本に保持し、同じ問題を定型処理へ還元する。

## 原典

- [Kafstyler共通規約](https://github.com/KAFKA2306/kafstyler/blob/main/AGENTS.md)、[実行契約](https://github.com/KAFKA2306/kafstyler/blob/main/COMMANDS.md)
- [VRChat Avatars](https://creators.vrchat.com/avatars/)、[Creating Your First Avatar](https://creators.vrchat.com/avatars/creating-your-first-avatar/)、[Avatar Quality Guidelines](https://creators.vrchat.com/avatars/avatar-quality-guidelines/)、[Expressions Menu and Controls](https://creators.vrchat.com/avatars/expression-menu-and-controls/)、[Creator Guidelines](https://hello.vrchat.com/creator-guidelines)
- Unity：[Prefab Variants](https://docs.unity3d.com/2022.3/Documentation/Manual/PrefabVariants.html)、[PrefabUtility](https://docs.unity3d.com/2022.3/Documentation/ScriptReference/PrefabUtility.html)、[AssetDatabase](https://docs.unity3d.com/2022.3/Documentation/ScriptReference/AssetDatabase.html)
- [VRChat Library Assist](https://booth.pm/ja/items/7515507)、[SanText](https://booth.pm/ja/items/8480596)：既存機能との重複を避けるための参照。
