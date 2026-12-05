# MISSION

BOOTHで購入したアバター・衣装・髪型・アクセサリーから、画像を見て組み合わせを選ぶだけで、VRChatで使える改変済みアバターを増やせるようにする。所有資産・改変履歴・好みから次の組み合わせも提案する。

[Kafstyler](https://github.com/KAFKA2306/kafstyler/blob/main/AGENTS.md)に従い、[avatars2509](https://github.com/KAFKA2306/avatars2509)と同等の改変能力を利用者ごとの資産・環境で再現する。この文書と参照先で全機能を再実装できることを条件とする。

## 利用者の操作と完成条件

1. BOOTH Library Managerで購入資産を管理し、既存のVRChat Avatarsプロジェクトを指定する。
2. `mise run select` を開き、アバターと衣装・髪型・アクセサリーの商品画像から組み合わせを選び、「追加」で保存する。改変元のAvatar Prefab、変更値、Avatar Name、Platform、Visibility、新規登録または更新先を指定する。複数の組み合わせを即時保存できる。
3. 「未処理をすべて実行」または `mise run kaihen` で、採用済みの未処理の選択を一括処理する。必要な資産を特定し、Unity Batchmodeで取り込み・Prefab Variant生成・衣装適用・CAU設定を行う。
4. 利用者がUnity Editorで外見・動作・公開設定を確認し、最新の台帳から未完了のCAU設定を一括選択する。サインイン済みのCAUのInspectorから一度Uploadを開始すると、CAUが対象アバターを連続して自動Uploadする。
5. 実行結果をdbtへ反映し、Obsidian Vaultに完成AvatarとUpload状態を表示する。

完成とは、選択した資産を適用したAvatarがVRChatのAvatarsメニューで利用でき、BOOTHの商品ID、入力・出力Prefab GUID、AvatarUploadSetting、Blueprint ID、指定した全PlatformのUpload成功結果を同じ選択から参照できること。画像付きの手動選択・条件指定・定期提案は同じ実行経路を使う。

## 入力と正本

ローカル処理専用。利用者の資産・購入履歴・設定・選択・画像・ログ・識別子・DB・Vault・認証情報を外部AI、テレメトリ、クラッシュ報告、Git、Issueへ送信しない。本人が利用するBOOTH・VRChatの公式機能、およびローカル情報を送らない公開データ・依存の取得は除く。

公開ソースcheckoutをBOOTH・Unity・Vaultから分離する。公開範囲の正本は [.gitignore](.gitignore)（既定拒否）。強制解除・利用者データの追跡登録・利用者のUnity checkoutからのpushは禁止する。許可パス内も汎用コード・仕様に限定し、`.meta` は全件除外する。配布用metaは公開ソースだけから生成する。

Git管理外の `config.json` を設定の正本とする。`paths`（下記3 ROOTの絶対パス）、`preferences`（好み・購入予算・既定Platform/Visibility）、`proposal`（頻度・探索範囲）、`packages`（導入許可）、`local_ai`（endpoint、model、supports_images、max_calls）。既定はWindows・private・予算0・追加導入不可・AI呼出0回。AIはループバックのOpenAI互換HTTP APIのみ、外部リダイレクト不可。初回GUIで不足ROOTを選び、他の設定を保持して原子的に保存する。CLIは不足キーと再開方法を示す。

| 入力 | 正本 |
| --- | --- |
| `BOOTH_ROOT` | [BOOTH Library Manager](https://booth.pm/announcements/893)の保存済み商品情報、画像、購入ファイル（配下の `b<数字>/`） |
| `UNITY_PROJECT_ROOT` | 既存Avatarsプロジェクトの`Assets/`、`Packages/vpm-manifest.json`、`ProjectSettings/ProjectVersion.txt` |
| `OBSIDIAN_VAULT_ROOT` | Obsidianで開くVaultのルート（生成物） |

共通コマンドの `OBSIDIAN_VAULT_PATH` には実行時に `OBSIDIAN_VAULT_ROOT` を渡す。プロジェクト固有のデータは実行契約の保存先に従う。

BOOTHのログイン・購入・DLは既存ツールに委譲する（[自動DL拡張](https://booth.pm/ja/items/7858580)は任意）。`b<数字>/` を再帰列挙し、1保存フォルダを `product_key=local:<booth_folder>`、未購入候補を `booth:<product_id>` とする。ファイルは商品内相対パスで識別し、名称・画像・商品IDの取得元を保持する。購入と保存は別の事実とし、商品IDは明示的な根拠で確定する。欠損はNULL、表示名はファイル名等で補う。複数商品同居が判明すれば停止。購入後は確認済み商品IDで候補と保存フォルダを結び重複表示しない。[既存の読み取り実装](https://github.com/KAFKA2306/avatars2509/blob/main/tools/vrc_dressup.py)を参照し、非公開形式は実物から確定する。所有状況はBOOTH Library Manager、公開候補は[boothitemmanager](https://boothitemmanager.pages.dev/api/v1/manifest.json)を参照する。

## dbt / DuckDB

PythonはBOOTH・Unityのファイル（.unitypackageのpathname・asset・asset.meta、.meta、YAMLを含む）・manifest・履歴を、C#はEditorでのみ確定できるPrefabの型・継承・入れ子・MonoScript型・GlobalObjectId・変更可能なプロパティを抽出する。products、packages、assets、prefabs、CAU設定、requests、results、eventsを取得元・相対パス・識別子・入力SHA-256付きNDJSONとして原子的に出力する。フィールド定義の正本はdbtのstagingとし、未実装のモデルは下記の粒度・必須情報を満たす。欠損はNULL、取得失敗は原因を返す。相対パス・サイズ・mtime・取得可能ならファイルIDで差分判定し、変更分だけハッシュ・抽出する。実行対象の内容は直前に確定する。消失ファイルは現行台帳から除外し履歴を保持する。結合・分類・差分・適用可否・文書生成はdbt SQLに集約する。

Unity情報の取得は初回・関連資産/manifest/Editor版の変更時に限る。選択0件でも必要ならスキャンし、未解決情報はEditor終了後にスキャン→dbt再計画→実行する。結果は入力更新識別子に結ぶ。

[dbt公式構成](https://docs.getdbt.com/best-practices/how-we-structure/1-guide-overview)に従い、staging・intermediate・martsを使用し、同じデータは参照で共有する。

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

配布元Prefab（購入ファイルGUID）と利用者指定の改変元を区別し、Regular Prefab・Variant・衣装やギミックを含むPrefabを扱う。PrefabAssetType・継承関係と用途を混同しない。商品説明上の候補・根拠付き対応・実際の適用結果を区別する。avatars2509のModifications/records.json・Inventory・CAU結果は読み取り専用の移行元とし、GUIDと履歴を結ぶ。変換経路・各itemの入出力GUID・Profile/config・結果を保持する。

## 組み合わせの選択

Rust（[egui / eframe](https://github.com/emilk/egui)）のローカルGUIとし、Unity・Webサーバーを起動しない。[共通デザイン契約](https://github.com/KAFKA2306/kafstyler/blob/main/COMMANDS.md#共通デザインの適用)・[paperトークン](https://github.com/KAFKA2306/design/blob/main/tokens/foundation.tokens.json)を使用する。日本語・キーボード操作、読込中/空/失敗/未確認の表示を備える。実在の商品画像は画面内のみ遅延読込・メモリ内再利用し、欠損は名称で表示する。所有済み・対応・適用可否で絞り込み、複数資産・置換Object・改変元の指定、複製・取消・修正・再開を提供する。

入力は画像付き選択、Color・BlendShapesの数値・Toggles等の構造化指定、参考画像、自然言語の順に優先する。変更可能な項目と範囲は実際のPrefab・Material等から取得する。未指定項目は現状を保持する。自然言語は最後の手段とし、ローカルAIが構造化候補へ変換する。

GUIは最後に成功したcatalog.json・requests・active-attempt.jsonを読み、未取得でも起動する。「追加」は選択保存のみでUnityを起動せず、実行はkaihenに委譲する。results/eventsの変更でsyncを起動し、Upload直後も更新する。syncは抽出・dbt・カタログ更新（管理済みVaultも更新）に限定し改変・Uploadを起動しない。競合中は前回成功データを保持して再試行する。[DuckDB並行処理契約](https://duckdb.org/docs/stable/connect/concurrency.html)に従いDBアクセスをCLIに集約し、SQLの状態判定をRustで再実装しない。未処理・処理中・Upload待ち・済み・停止理由を表示し、手動確認・issue・resolutionの根拠をeventsに保存できる。

手動選択・AI提案とも`.kaihenfactory/requests/<selection_id>.json` に一組み合わせを記録する。保持する情報は次の通り。

- `selection_id`、`origin`（manual / request / scheduled）、`avatar_product_key`、`avatar_prefab_guid`、`items`（順序付き配列。各要素は `product_key`、`prefab_guid`、`remove_objects`〔置き換える既存Objectのobject_ref〕）、`avatar_name`、`platforms`（windows / quest / ios）、`visibility`。
- `upload_mode`（new / update）、`upload_setting_id`（CAU設定パスとavatarName）、更新時の`blueprint_id`、`overrides`（object_ref、property_path、型付きvalue）、`decision`（proposed / accepted / rejected / cancelled）、`supersedes_selection_id`（後継選択のみ）。参考画像の参照、必要時の自由記述。object_refはtarget_scope（avatarまたはitemの配列位置）、asset_guid、fileID、入れ子インスタンスの識別子の共通構造とする。GlobalObjectIdはUnityの解決根拠として使用し、継承・入れ子の対応から選択した派生側インスタンスを一意に解決できない場合は停止する。
- GUID未特定は候補時のみNULLを許す。採用後は改変元・各item・適用方法・依存・更新先を一意に特定する。dbtはitem配列位置で依存欠損・GUID/パス衝突・未解決remove_objects・同一対象プロパティの異値を判定する。同値操作は統合し、競合は明示的に解消する。外見の干渉はUnity Previewで扱う。選択の追加・更新は原子的に保存し、採用時に固定する。実行中・実行済みの変更は新しい選択IDを発行し、後継採用で旧選択をsupersededとして未処理から除く。同一Avatarの更新はupdateと確定済みBlueprint IDを引き継ぐ。履歴を保持し、変更後の成果に対応する成功根拠を使う。

提案では選択・採用・却下・修正履歴から好みを導出する。追加購入が必要な場合は不足条件・商品・費用を示し、購入は利用者が行う。

## Unityでの改変

[vrc-get](https://github.com/vrc-get/vrc-get)を標準CLIとし、[公式契約](https://github.com/vrc-get/vrc-get/blob/master/README.md)に従う。Unity版はProjectVersion.txtとSDK対応版から決める（既存対応版2022.3.22f1）。必要な依存は公式VPM repositoryからUnity起動前に導入する。`unity/` を唯一の実装正本とし、[Embedded package](https://docs.unity3d.com/2022.3/Documentation/Manual/upm-embed.html)として `Packages/com.kaihenfactory.avatar/` に変更分を一方向反映する。Embedded版・VPM配布版のmetaは公開ソースから、パッケージID・正規化相対パス・固定UUID v5名前空間で生成する。Importerは対象Unity版に合わせ、既存meta・参照・利用者の変更を保全する。GUID不一致や配置先の変更があれば停止する。公開実装の参照は型名・アセンブリ名・Unity APIを使用する。依存解決をEmbedded package任せにせず、manifestのlocked版と直接依存を照合して許可済み不足分だけvrc-getで解決する。配布版への切替も同じ保全条件に従う。

### 既存機能の利用

直接依存の正本は [unity/package.json](unity/package.json)。導入版は利用者のVPM manifestを参照し、不足依存は認可範囲で解決する。[avatars2509のlocked構成](https://github.com/KAFKA2306/avatars2509/blob/main/Packages/vpm-manifest.json)は実績のある構成例であり、全件必須とはしない。

| 工程 | 委譲先と適用条件 |
| --- | --- |
| 対応衣装の適用 | [Modular Avatar](https://modular-avatar.nadena.dev/docs/reference)、[VRCFury](https://vrcfury.com/components/)（[API](https://vrcfury.com/api/)）。配布元の骨格・メニュー・ギミック設定を保持する。 |
| 非対応衣装の変換 | [MochiFitter / SuperMochiFitter](https://mochifitter-guide.mochimochiomochi310.workers.dev/)（[導入元](https://booth.pm/ja/items/7657840)）、RetargetOutfit。対応衣装には不要。変換条件は次節に従う。 |
| 表情・外見の維持 | [VRChat SDK](https://creators.vrchat.com/avatars/whitelisted-avatar-components/whitelisted-avatar-components/)、[FaceEmo](https://suzuryg.github.io/face-emo/)、[lilToon](https://github.com/lilxyzw/lilToon)。選択資産の参照に従い既存構成を維持する。 |
| 標準調整 | [Light Limit Changer](https://azukimochi.github.io/LLC-Docs/docs/v1/tutorial/howtouse-basic/)・[Floor Adjuster](https://github.com/Narazaka/FloorAdjuster)。既存設定を優先し、靴変更時の足元はPreviewで確定する。 |
| 非破壊ビルド・標準最適化 | [NDMF](https://github.com/bdunderscore/ndmf)、[AAO](https://vpm.anatawa12.com/avatar-optimizer/ja/docs/developers/component-api/)（[Trace And Optimize](https://vpm.anatawa12.com/avatar-optimizer/ja/docs/reference/trace-and-optimize/)）、[LAC](https://lac.limitex.dev/ja/docs/components/texture-compressor/)。骨格・BlendShapeの調整後に最適化し、圧縮はPlatform別品質設定に従う。 |
| 追加変換・最適化 | [VRCQuestTools](https://github.com/kurotu/VRCQuestTools)、[RuruneOptimizer](https://github.com/illusive-isc/RuruneOptimizer)、[Meshia](https://github.com/RamType0/Meshia.MeshSimplification)、[lilNDMFMeshSimplifier](https://github.com/lilxyzw/lilNDMFMeshSimplifier)、[d4rkAvatarOptimizer](https://github.com/d4rkc0d3r/d4rkAvatarOptimizer/blob/main/Editor/d4rkAvatarOptimizer.cs)。標準機能で不足する場合だけ使い、同じ処理を重ねない。 |
| Preview・Editor支援 | [Gesture Manager](https://github.com/BlackStartx/VRC-Gesture-Manager)、[lilAvatarUtils](https://github.com/lilxyzw/lilAvatarUtils)、[gists pack](https://vpm.anatawa12.com/gists/ja/)、[UnityAgent](https://github.com/lighfu/Unity-Agent)・[UnityAgent SDK / MD3 SDK](https://lighfu.github.io/vpm/)。使用する機能・拡張に必要な場合のみ。 |
| Upload | [CAU](https://github.com/anatawa12/ContinuousAvatarUploader)。本人が開始した連続Build・Uploadを委譲する。 |

標準4ツール（LLC・Floor Adjuster・AAO・LAC）は省略せず、継承・入れ子を含む既存設定を優先し、不足時は導入版の公式Prefab・コンポーネント・既定値を使う。足元の自動計算は上流機能で決定できる場合に限る。AssetDatabaseと型情報で直接・継承・入れ子参照のMonoScript GUIDをパッケージID・型に結び、条件付き依存をdbtで導出する。VPM resolver・Editorローカライズ等の推移依存はVPMに任せ、生成Avatarの直接依存にしない。

### 資産特定と衣装適用

dbtで採用済みの選択を資産台帳へ結合し、元Prefab・各選択資産のPrefab・.unitypackage・不足依存・適用方法・出力先を特定する。.unitypackageとUnity資産のGUID参照から必要な依存を再帰的に解決する。[既存の選択的取り込み実装](https://github.com/KAFKA2306/avatars2509/blob/main/tools/vrc_dressup.py)を参照し、Pythonのtarfileで必要GUIDの依存閉包を抽出する。GUID・pathname・asset.metaの一致、Assets/配下への正規化、通常ファイルであることを取り込み境界で確定する。導入済みVPM資産のGUIDは既存パッケージを優先し、必要なfileID・型・参照が解決する場合に再利用する。同じGUID・asset本体のSHA-256・インポーター種別が一致する既存資産は既存metaを保持して再利用する。metaのバイト差はインポート時の正規化や利用者設定の差として扱い、必要なfileID・型・参照が解決することを条件とする。フォルダはGUIDと既存パスで照合する。未導入の資産だけを元GUIDとmetaを保持して配置する。GUIDが同一でasset本体が異なる非VPM資産、異なるGUIDの同一パス、参照不能な依存は該当選択をstoppedとして原因と解消条件を示す。VPMの更新はvrc-getに委譲する。決定済みの入力を `Library/KaihenFactory/upload-request.json` に生成する。schema_version、selections配列（selection_id、入力ハッシュ、改変元GUID、itemsごとの適用方式・確定済みGUIDと依存、remove_objects、型付きoverrides、出力パス、CAU設定、Platform、upload_mode、保存済みBlueprint ID）をC#へ渡す。

1. 対応アバター用衣装は配布元の設定を優先する。既存のModular Avatar・VRCFury等のコンポーネントを保持し、必要な場合は[Setup Outfit](https://modular-avatar.nadena.dev/docs/distributing-prefabs/for-outfit-creators) / [Merge Armature](https://modular-avatar.nadena.dev/docs/reference/merge-armature)を使う。
2. 非対応衣装はMochiFitter / SuperMochiFitterのsource・target双方のProfileと方向別config、またはRetargetOutfitの実際の対応条件を使用する。source→template→targetの方向別config・deformationデータ・実行ファイル・対応版・呼出可能なAPIを確認し、利用可能な経路を選ぶ。[既知の欠損・制約](https://github.com/KAFKA2306/avatars2509/blob/main/Docs/MOCHIFITTER.md)を参照する。Batchmodeで実行できる変換のみ自動実行し、それ以外は既存Editor機能による手動変換または対応済み衣装を選ぶ。商用ツールへの接続は導入済みの版に限定し、任意依存の参照はasmdefのversionDefines等で分離する。実行ごとに今回のsource/targetを設定し、出力されたFit PrefabのGUIDと変換結果を結ぶ。既存の設定判定だけで変換済みとは扱わない。設定の既存位置は`Assets/OutfitRetargetingSystem/Editor/`と`Assets/OutfitRetargetingSystem/SuperMochiFitter/Editor/`。
3. 必要な購入資産を取り込んでからPrefabUtility.InstantiatePrefabとSaveAsPrefabAssetで選択元のPrefab Variantを生成する。itemsの指定順に配置し、衣装に含まれるAvatar Descriptor・Pipeline Managerは派生側で除去または無効化する。対象インスタンスを一意に解決してPrefab Overrideを適用する。Material等の共有資産への変更は選択IDと対象スコープに対応する派生資産をAssets/KaihenFactory/Materials/等へCopy-on-Writeし、対象Rendererだけを参照し直す。選択IDごとに変更前の資産を復元可能にし、requestsのremove_objectsで指定した既存ObjectをPrefab継承関係から一意に解決し、無効化する。指定なしは既存Objectを保持する。Unityは `-batchmode -nographics -projectPath -executeMethod -quit` でC#を実行する。同じプロジェクトがEditorで開いている場合は保存して閉じる操作を案内し、未処理の選択を保持する。[UnityのCLI契約](https://docs.unity3d.com/2022.3/Documentation/Manual/EditorCommandLineArguments.html)に従う。
4. [Modular Avatar](https://modular-avatar.nadena.dev/)・[NDMF](https://github.com/bdunderscore/ndmf)の非破壊ビルド処理を優先する。既存衣装がVRCFury・FaceEmo・lilToon等を必要とする場合はそのパッケージを利用し、既存のFX・Expression Parameters・ギミックを再利用する。Material・Texture・SkinnedMeshRenderer・mesh・bones・rootBone・serialized referenceを解決し、BlendShapes・骨格比の調整を[Avatar Optimizer](https://github.com/anatawa12/AvatarOptimizer)の最適化前に行う。VRC Avatar Descriptor、Playable Layers、Expressions Menu、Expression Parameters、PhysBones、Contacts、Constraints、Visemes、Eye Lookを保持する。骨格のScale補正は実際のTransformとMAの設定を基に行う。BlendshapeSync/Shape Changerの対応と利用者指定を優先して靴・足・体型をAAO前に調整する。FaceEmoは一貫した世代のFX・Menu・Parametersの組として維持し、重複のみ派生側で解消する。SDKの同期容量、Menu上限、同名パラメータ型、Write Defaultsの競合を実際の構成から解決する。
5. 必須パッケージのLight Limit Changer、Floor Adjuster、Avatar Compressorの設定を適用し、派生PrefabとMaterialを`Assets/KaihenFactory/Prefabs/`と`Assets/KaihenFactory/Materials/`に保存する。Avatar Nameを表示名に用い、出力先とGUIDを選択IDに結ぶ。出力Prefabは選択IDとの対応を保持し、再開時は保存済みのGUID・実行結果から同じ成果を再利用する。新規選択のファイル名衝突はAssetDatabase.GenerateUniqueAssetPathで解決する。

既存の実装・運用事例は[改変フロー](https://github.com/KAFKA2306/avatars2509/blob/main/Docs/DRESSUP-AUTOMATION-PLAYBOOK.md)、[衣装適用](https://github.com/KAFKA2306/avatars2509/blob/main/Docs/MODBASE-DRESSUP-GUIDE.md)、[資産の識別](https://github.com/KAFKA2306/avatars2509/blob/main/Docs/STAR-SCHEMA.md)、[VPM依存関係](https://github.com/KAFKA2306/avatars2509/blob/main/Packages/vpm-manifest.json)を参照する。[DressupAutomation.cs](https://github.com/KAFKA2306/avatars2509/blob/main/Editor/DressupAutomation.cs)のVariant生成、入れ子Descriptor処理、Scale/BlendShapes、ギミック統合、参照解決、CAU登録、および[Phase2Repairs.cs](https://github.com/KAFKA2306/avatars2509/blob/main/Editor/Phase2Repairs.cs)のMaterial・AlphaMask・AudioClip・衣装別補正を再利用する。欠損参照と意図された空参照・未使用ボーンを区別し、出典と適用条件が一致する修復を派生側に適用する。既存の[既知の不具合](https://github.com/KAFKA2306/avatars2509/blob/main/KnownDefects/known-defects.json)を入力・実行条件に還元し、個別の名称・固定数値・旧Scene削除処理・独立検証工程の移植を避ける。同等機能がある上流ツールへ委譲する。具体のAPIは導入版の公式資料・ソースから確認して使用する。

### Upload

CAUの [AvatarUploadSetting](https://github.com/anatawa12/ContinuousAvatarUploader/blob/master/Editor/AvatarUploadSetting.cs) を `Assets/Uploader/` に登録・更新する。対象DescriptorをGlobalObjectIdとCAUの参照解決で特定し、名称・指定Platform・公開設定を反映する。Blueprint IDを空にするのは新規Variantの初回生成時のみ。更新・再開・別Platformでは確定済みIDを保持し、発行・保存が不明ならContent Managerで照合する。同一設定・出力・Blueprint IDへの競合は直列化する。個別CAU設定を唯一のUpload入力とし、グループを生成しない。既存グループは保全する。`Tools > KaihenFactory > Select pending CAU settings` は最新台帳の未完了行と実際の設定・Prefabを照合して選択する。履歴が新しければ再同期する。利用者は[CAUの複数選択Inspector](https://github.com/anatawa12/ContinuousAvatarUploader/blob/v0.3.12/Editor/AvatarUploadSettingEditor.cs)から開始し、一時設定を含む実対象と結果不明のUploadを確認して再開する。

描画が必要な操作は対話型Unity Editorで行う。Prefabを新規Instantiateした隔離Previewで正面・斜め・背面・足元、Clipping、BlendShapes、Expressions、Togglesを確認する。SDKのValidations・Auto Fix・Build & TestおよびGesture Managerを利用する。単一出力Prefabに対するNDMF等の非破壊ビルド時変換を基本とする。導入版で単一Prefabから複数PlatformへのUploadが成立しない場合は別選択に分け、同一Avatarの更新は確定済みBlueprint IDを引き継ぐ。必要な変換は導入済みツールへ委譲する。Previewは必要なものだけ `.kaihenfactory/previews/<selection_id>/` に保存し、実際の出力GUID・Platformと対応付ける。

[VRChat Creator Guidelines](https://hello.vrchat.com/creator-guidelines)・[CAUの標準手順](https://github.com/anatawa12/ContinuousAvatarUploader/blob/master/README.ja.md#2-アップロードする)に従い、本人の開始後の連続Build・UploadをCAUへ委譲する。代理Upload・認証情報取得・開始ボタン自動操作は行わない。

Uploadの結果は同一選択・CAU設定・出力GUID/内容識別子・Platform・実行位置に結び、保存済みBlueprint IDと成功/失敗の根拠をeventsへ記録する。CAUの終了通知だけを成功とみなさない。導入版の [UploadOrchestrator](https://github.com/anatawa12/ContinuousAvatarUploader/blob/v0.3.12/Editor/UploadOrchestrator.cs)・[Uploader](https://github.com/anatawa12/ContinuousAvatarUploader/blob/v0.3.12/Editor/Uploader.cs) を参照する。0.3.12ではSDK Builder通知を前提とせず、読み取り専用の開始・終了観測、対象Platform有効、エラー増加なし、同一出力（Blueprint IDの保存以外に変更なし）を成功条件とする。版固有の実装は [Batch.cs](unity/Editor/Batch.cs) を正本とし、内部型の直接参照を避ける。観測不能時はEditor.log・保存済み設定・Content Managerによる本人確認に戻す。根拠不足は未確定。後続失敗で既存成功を消さず、現行成果に対応する成功を使う。Blueprint IDはローカル改変処理と `wiki/avatars.md` のみで参照・表示する。[既存運用](https://github.com/KAFKA2306/avatars2509/blob/main/Docs/CAU-PROCEDURE.md)を参照する。

## エラー・クラッシュ・解決

CLI・Editor・利用者のerror / crash / issue / resolution / uploadを `.kaihenfactory/events/<event_id>.json` に原子的に新規保存する。共通項目はschema_version、event_id、event_type、時刻、attempt_id、selection_id（全体の問題はNULL）、工程、対象GUID/Platform、Unity/SDK/関連パッケージ版、入力更新識別子、症状・コード・根拠。解決は対象問題・原因（未確定はNULL）・適用条件・変更・実際の結果を保持する。Upload成功・発行済みBlueprint IDもeventsを正本とする。

dbtの `mart_issues` は問題の種類・正規化したエラーコード（なければ症状）・工程・選択・対象GUID・Platformから問題キーを導出する。原因の判明で問題キーを変えない。環境差を区別する必要がある場合はエラーコードと適用範囲に含める。同一イベントIDの重複を除き、同じ試行内の重複通知を統合する。1行にissue_id、分類（error / crash / issue）、症状、対象・適用範囲、初回・最終発生時刻、発生回数、原因、対処、再開条件、解決根拠、状態（open / resolved）、関連イベントIDを保持する。旧[既知の不具合](https://github.com/KAFKA2306/avatars2509/blob/main/KnownDefects/known-defects.json)と改変記録も出典付きで取り込む。未確認の報告は未確定として区別する。

差分のある操作を開始する直前にロック下で `Library/KaihenFactory/active-attempt.json` を原子的に保存し、終了結果の永続化後に削除する。次回ロック取得時に残存する試行を照合し、終端結果がない異常終了だけをattempt_idから決定したevent_idで1件記録してから削除する。終了コード・ログ等で原因を確定できる場合だけ補完する。noopは新しいイベントも実行中ファイルも作らない。未解決の問題は再開時に参照し、適用条件が一致する既知の対処を決定論的に利用する。解決は対象・入力・工程が一致する実際の成功根拠によって成立し、同じ問題が再発すればopenに戻る。解決イベントはissue_idと対象のoccurrence_event_idを参照し、対処・実際の成功根拠を持つ。過去の発生への対処は後続の再発を閉じず、解決済みの対処は再発後も参照できる。別対象の成功や単なるエラー消失は未解決のままとする。既知の対処をコード・SQL・設定へ還元し、再発時のLLM呼び出しを減らす。

問題一覧はmart_issuesから生成し、頻発する問題と再利用可能な対処を優先する。ログ全文・認証情報・非公開IDを出力せず原本を参照する。

## Vault

Vaultは閲覧専用の生成物とし、全内容を `mart_vault_files` のpath/contentから原子的に出力する。1 Vaultを1 Unityプロジェクトに固定する。`.kaihenfactory-vault.json` に正規化ROOT・生成ファイルと内容ハッシュを保持し、未管理のindex.md/wiki、別プロジェクト、利用者の変更があれば出力前に停止する。空Vaultは再生成できる。

| パス | 内容 |
| --- | --- |
| `index.md`、`log.md` | 目次、更新履歴 |
| `wiki/assets.md` | Avatar Prefabと衣装の画像一覧 |
| `wiki/combinations.md` | 利用者の条件に合う上位候補、未処理・採用済みの組み合わせ、適用可否、費用 |
| `wiki/avatars.md` | 改変後のAvatar、Preview、Upload結果 |
| `wiki/issues.md` | mart_issuesから生成するエラー・クラッシュ・不具合・解決台帳 |
| `wiki/requests/<selection_id>.md` | 選択 |
| `wiki/knowledge/<topic-slug>.md` | 再利用できる知見と出典 |

商品画像と実際のPreviewを区別し、既存のローカル `file:///` URI・原本へのリンクで参照する。[OKF v0.3](https://github.com/open-knowledge-format/open-knowledge-format/blob/527e81aff55992be21507e97004286789126f88c/SPEC.md)・[Knowledge Compiler](https://github.com/GoogleCloudPlatform/knowledge-compiler/blob/52e0f4bd2a01f2dec55c380d9ed4b42d38ace7fe/README.md)に従いfrontmatter・リンク・pathをdbtで定義する。log.mdは有意な変化のみ反映する。取得失敗時は前回出力を保持し、差分削除は管理対象のみ。.obsidianと利用者ファイルを保全する。

## 実行契約

Unityの `.kaihenfactory/` には requests・results・events・knowledge・previews・checkpoints を保持する。`Library/KaihenFactory/` のsources・kaihen.duckdb・catalog.jsonは再生成可能な派生物、upload-request.jsonとactive-attempt.jsonは実行用の一時状態とする。派生資産・CAU設定は `Assets/KaihenFactory/`・`Assets/Uploader/` に保持する。

[mise.toml](mise.toml)を共通実行入口とし、Rust依存は [Cargo.toml](Cargo.toml)、Unity依存は [unity/package.json](unity/package.json)、SQLモデルと接続は [dbt/](dbt/) を正本とする。Pythonの環境・実行はuvに委譲する。`kaihen` は変更取得→dbt→未完了改変→結果取得→Vaultの順に進める。実行開始時の選択・入力更新識別子を固定し、追加分は次回に回す。必要なスキャン・型解決・生成を可能な限り同じBatchmodeで実行する。未完了だけ再開し、Upload結果の取込みのみでも実行できる。

`propose` は設定された予算・探索範囲・頻度に従い、所有済み未適用・対応確定・予算内購入候補をSQLで順位付けする（適用可否・選択履歴・追加費用・未使用資産、同条件はproduct_key順、like数は補助）。boothitemmanagerのmanifest契約に従い対応時は変更shardのみ取得する。正規化ハッシュと履歴で重複を除き、却下後は条件・資産・好みの変化時のみ再提案する。requestsへproposedとして保存しGUI・Vaultへ反映する。既存OS/定期実行基盤で起動し、未解決問題の再開条件・解決イベントも差分に含める。

同一Unityプロジェクト・DuckDBの書き込みは `Library/KaihenFactory/writer.lock` のOSロックで直列化する。終了契約は共通規約に従い、競合はblocked（75）、取得成功かつ差分なしはnoop（0）、完了はdone（0）、失敗はstopped（非0）。独立選択は継続し、失敗を優先する。`results/<selection_id>.json` はPythonのみが更新し、選択ID・入力ハッシュ/更新識別子・出力GUID・CAU設定・改変結果・問題参照を保持する。Unity BatchmodeはLibraryに結果を返し、対話型Editorはeventsを書く。CAU登録完了はUpload待ち、全指定Platformの成功根拠で選択完了とする。変更前の資産・meta・存在有無・操作対象をcheckpointsに退避し、異常終了時は結果と実体を照合して不完全な操作のみ復元する。後続の利用者変更があれば停止し、完了後は不要な退避物を削除する。履歴と発行済みIDは保全する。

通常の資産取得・差分・選択・対象特定・定型改変・修復・Vault生成はLLM呼び出し0回。ローカルAIは参考画像・自由記述の解釈、自律提案、定型処理で解けない問題に限って使う。知見は出典・適用条件とともに原本に保持し、同じ問題を定型処理へ還元する。

## 原典

- [Kafstyler共通規約](https://github.com/KAFKA2306/kafstyler/blob/main/AGENTS.md)、[実行契約](https://github.com/KAFKA2306/kafstyler/blob/main/COMMANDS.md)
- [VRChat Avatars](https://creators.vrchat.com/avatars/)、[Creating Your First Avatar](https://creators.vrchat.com/avatars/creating-your-first-avatar/)、[Avatar Quality Guidelines](https://creators.vrchat.com/avatars/avatar-quality-guidelines/)、[Expressions Menu and Controls](https://creators.vrchat.com/avatars/expression-menu-and-controls/)、[Creator Guidelines](https://hello.vrchat.com/creator-guidelines)
- Unity：[Prefab Variants](https://docs.unity3d.com/2022.3/Documentation/Manual/PrefabVariants.html)、[PrefabUtility](https://docs.unity3d.com/2022.3/Documentation/ScriptReference/PrefabUtility.html)、[AssetDatabase](https://docs.unity3d.com/2022.3/Documentation/ScriptReference/AssetDatabase.html)
- [VRChat Library Assist](https://booth.pm/ja/items/7515507)、[SanText](https://booth.pm/ja/items/8480596)：既存機能との重複を避けるための参照。
