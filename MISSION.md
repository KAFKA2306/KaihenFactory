# MISSION

BOOTHで購入したアバターと衣装から、画像を見て組み合わせを選ぶだけで、VRChatで使える改変済みアバターを増やせるようにする。所有資産・改変履歴・好みから次の組み合わせも提案する。

この文書と参照先だけで、初見の実装者が空のリポジトリから全機能を実装できることを前提とする。共通規約は[Kafstyler](https://github.com/KAFKA2306/kafstyler/blob/main/AGENTS.md)。既存の[avatars2509](https://github.com/KAFKA2306/avatars2509)の実績を参照し、利用者ごとの資産と環境に対応し、同等の改変能力を再現する。

## 利用者の操作と完成条件

1. BOOTH Library Managerで購入資産を管理し、既存のVRChat Avatarsプロジェクトを指定する。
2. `mise run select` を開き、アバターと衣装の商品画像から組み合わせを選び、「追加」で保存する。改変元のAvatar Prefab、変更値、Avatar Name、Platform、Visibility、新規登録または更新先を指定する。複数の組み合わせを即時保存できる。
3. 「未処理をすべて実行」または `mise run kaihen` で、採用済みの未処理の選択を一括処理する。必要な資産を特定し、Unity Batchmodeで取り込み・Prefab Variant生成・衣装適用・CAU設定を行う。
4. 利用者がUnity Editorで外見と動作を確認し、サインイン済みのCAUからUploadする。
5. 実行結果をdbtへ反映し、Obsidian Vaultに完成AvatarとUpload状態を表示する。

完成とは、選択した衣装を着用したAvatarがVRChatのAvatarsメニューで利用でき、BOOTHの商品ID、入力・出力Prefab GUID、AvatarUploadSetting、Blueprint ID、Upload成功結果を同じ選択から参照できること。画像付きの手動選択・条件指定・定期提案は同じ実行経路を使う。

## 入力と正本

利用者の設定はリポジトリ直下の `config.json`（Git管理対象外）にまとめる。ディレクトリのルートを表す設定名は `*_ROOT` に統一し、次の3つを絶対パスで指定する。

| 入力 | 正本 |
| --- | --- |
| `BOOTH_ROOT` | [BOOTH Library Manager](https://booth.pm/announcements/893)の保存済み商品情報、画像、購入ファイル。例：`D:\3d\booth`（配下の `b7055658/` は商品ID 7055658） |
| `UNITY_PROJECT_ROOT` | 既存Avatarsプロジェクトの`Assets/`、`Packages/vpm-manifest.json`、`ProjectSettings/ProjectVersion.txt` |
| `OBSIDIAN_VAULT_ROOT` | Obsidianで開くVaultのルート（生成物） |

組み合わせ、参考画像、知見、実行結果は `UNITY_PROJECT_ROOT/.kaihenfactory/` に保持する。Kafstylerの既存コマンドが `OBSIDIAN_VAULT_PATH` を要求する場合は、呼び出し時に `OBSIDIAN_VAULT_ROOT` の値を渡す。

BOOTHのログイン・購入・ダウンロード・ライブラリ管理は既存ツールに委ねる。[自動DL拡張機能](https://booth.pm/ja/items/7858580)は任意。商品情報の形式と画像名は利用者環境の実ファイルから取得する。[boothitemmanager](https://boothitemmanager.pages.dev/api/v1/manifest.json)は追加購入候補や商品情報の補助資料とし、所有状況はBOOTH Library Managerから取得する。

## dbt / DuckDB

BOOTHの商品情報・購入ファイル、.unitypackage内のpathname・asset・asset.meta、Unityの.meta・Prefab・Scene・Material・Texture・serialized reference、VPM依存、CAU設定、config.json、選択と実行結果を取得する。取得は読み取りと形式変換に限り、結合・分類・差分・適用可否・派生文書の内容をdbt SQLで決める。画像による選択と閲覧はRustと既存のdbt出力で完結する。

[dbt公式構成](https://docs.getdbt.com/best-practices/how-we-structure/1-guide-overview)に従い、`staging/stg_<source>__<entity>`、`intermediate/int_<entity>_<operation>`、`marts/mart_<purpose>` に置く。必要な利用目的ごとに次のモデルを提供し、同じデータはviewと参照で共有する。

| モデル | 1行の粒度と必須情報 |
| --- | --- |
| `mart_avatars` | アバター商品ID、名称、商品画像パス |
| `mart_clothing` | 衣装商品ID × 対応アバター商品ID。画像パス、対応根拠、衣装Prefab候補 |
| `mart_unitypackages` | 商品ID × .unitypackage相対パス。更新識別子 |
| `mart_assets` | Unity資産GUID。パス、型、依存参照、取得元 |
| `mart_avatar_prefabs` | VRC Avatar Descriptorを持つPrefab GUID。商品ID、PrefabAssetType、継承元GUID、配布元、改変元としての指定 |
| `mart_combinations` | アバター商品ID・改変元Prefab GUID（未特定ならNULL）× 衣装商品ID・Prefab候補。適用方法、対応根拠、不足依存、適用可否 |
| `mart_uploads` | 選択ID。入力・出力Prefab GUID、衣装、入力更新識別子、CAU設定、Blueprint ID、各操作結果 |
| `mart_vault_files` | Vaultの相対pathとUTF-8 content。1行1ファイル |

商品ID、GUID、fileID、GlobalObjectId、CAU設定パスとavatarName、Blueprint IDをそれぞれの実体の識別に使用する。配布元のAvatar Prefabは購入ファイルのGUIDで特定し、改変元は利用者が指定したAvatar Prefabとする。Regular Prefab、Prefab Variant、衣装やギミックを含むPrefabを選べる。UnityのPrefabAssetTypeと継承関係は用途と区別する。Prefabの取得にはAssetDatabase・PrefabUtilityを利用し、未解決の参照はNULLとする。商品説明だけの対応と実際の適用結果を区別する。

## 組み合わせの選択

Rustの小規模デスクトップアプリ（[egui / eframe](https://github.com/emilk/egui)、egui_extras、[DuckDB Rust Client](https://duckdb.org/docs/current/clients/rust)）を使用する。アバターと衣装の商品画像を並べ、所有済み・対応アバター・適用可否で絞り込む。BOOTH_ROOTの実在画像を直接表示し、画像未取得の商品は名称で表示する。実際の改変後の外見はUnityのPreviewで確認する。

入力は画像付き選択、Color・BlendShapesの数値・Toggles等の構造化指定、参考画像、自然言語の順に優先する。変更可能な項目と範囲は実際のPrefab・Material等から取得する。未指定項目は現状を保持する。自然言語は最後の手段とし、AIが構造化候補へ変換する。

GUIの操作は「追加」と「未処理をすべて実行」に分離する。「追加」は選択JSONの保存と画面更新のみで完結する。「未処理をすべて実行」は `mise run kaihen` を別プロセスで起動し、GUIは処理を待たず操作可能な状態を保つ。未処理件数、処理中、CAU Upload待ち、Upload済み、停止理由を既存の選択・実行結果・dbtモデルから表示する。

手動選択・AI提案とも`.kaihenfactory/requests/<selection_id>.json` に一組み合わせを記録する。保持する情報は次の通り。

- `selection_id`、`origin`（manual / request / scheduled）、`avatar_product_id`、`avatar_prefab_guid`、`clothing_product_id`、`clothing_prefab_guid`、`avatar_name`、`platforms`、`visibility`。
- `upload_mode`（new / update）、`upload_setting_id`（CAU設定パスとavatarName）、更新時の`blueprint_id`、`overrides`（対象GUID・fileID・serialized property path・値）、`decision`（proposed / accepted / rejected）。参考画像の参照、必要時の自由記述。
- 未特定のGUIDは候補保存時にはNULLを許す。採用後の実行には改変元・衣装Prefab・適用方法・依存・更新先の一意な特定が必要。新規登録時のBlueprint IDは空とする。実行済み選択の内容を変える場合は新しい選択IDを付ける。

改変元Prefabの選択履歴、衣装や配色の好みは既存の選択・採用・却下・修正からdbtで取得する。明示的に指定した好み、購入予算、提案頻度・探索範囲は `config.json` に設定する。所有資産と商品情報から提案し、選択結果を次の提案に利用する。追加購入が必要な場合は不足条件・商品・費用を示す。購入とUploadは利用者が行う。

## Unityでの改変

VPMは[vrc-get](https://github.com/vrc-get/vrc-get)を標準CLIとする。Unityの版はProjectVersion.txtとVRChat SDKの対応版から決める（既存環境の実績：`D:\3d\unity\project\avatars2509`、2022.3.22f1）。既存プロジェクトの`Packages/vpm-manifest.json`を正本とし、対応するVPM repositoryとパッケージ版を選ぶ。`vrc-get install`、`vrc-get resolve`、`vrc-get outdated`を利用する。必要な版の依存を導入してからUnityを起動する。

### 必須パッケージ

VRChat SDK、Modular Avatar / NDMF、AAOに加え、次の4パッケージを必須依存とする。導入版はVPMで解決し、生成Avatarごとに既存設定を引き継いで衣装に合わせて調整する。

| パッケージID・公式資料 | 責務 |
| --- | --- |
| `io.github.azukimochi.light-limit-changer`：[Light Limit Changer v1の導入・設定](https://azukimochi.github.io/LLC-Docs/docs/v1/tutorial/howtouse-basic/) | 明るさ調整用PrefabとExpressions Menuの設定 |
| `net.narazaka.vrchat.floor-adjuster`：[FloorAdjuster.cs](https://github.com/Narazaka/FloorAdjuster/blob/master/FloorAdjuster.cs) | 靴底・足元に合わせたアバターの上下位置の調整 |
| `dev.limitex.avatar-compressor`：[LAC Texture Compressor](https://lac.limitex.dev/ja/docs/components/texture-compressor/) | NDMFによる非破壊のテクスチャ圧縮。既存設定と対象Platformに応じた圧縮条件を引き継ぐ |
| `com.anatawa12.continuous-avatar-uploader`：[AvatarUploadSetting.cs](https://github.com/anatawa12/ContinuousAvatarUploader/blob/master/Editor/AvatarUploadSetting.cs) | Avatar PrefabとUpload設定の登録・更新、一括Uploadへの接続 |

Light Limit Changerは既存の調整用Prefabを再利用する。Floor Adjusterの値は衣装・靴を適用した足元に合わせる。Avatar Compressorは外見と容量の条件に応じて設定する。既存設定が適合する場合はそのまま保持し、描画・足元確認は対話型Unity Editorで行う。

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

dbtで採用済みの選択を資産台帳へ結合し、元Prefab・衣装Prefab・.unitypackage・不足依存・適用方法・出力先を特定する。.unitypackageとUnity資産のGUID参照から必要な依存を再帰的に解決する。既存GUIDとパスへの衝突・上書きは入力境界で止める。決定済みの入力を`Library/KaihenFactory/upload-request.json`としてC#へ渡す。

1. 対応アバター用衣装は配布元の設定を優先する。既存のModular Avatar・VRCFury等のコンポーネントを保持し、必要な場合は[Setup Outfit](https://modular-avatar.nadena.dev/docs/distributing-prefabs/for-outfit-creators) / [Merge Armature](https://modular-avatar.nadena.dev/docs/reference/merge-armature)を使う。
2. 非対応衣装はMochiFitter / SuperMochiFitterのsource・target双方のProfileと方向別config、またはRetargetOutfitの実際の対応条件を使用する。適用条件が不明な場合は候補として残し、改変を止める。設定の既存位置は`Assets/OutfitRetargetingSystem/Editor/`と`Assets/OutfitRetargetingSystem/SuperMochiFitter/Editor/`。
3. `-batchmode -nographics -projectPath -executeMethod`でC#を実行する。PrefabUtilityで選択元からPrefab Variantを作り、必要な購入資産を取り込む。変更前の資産を復元可能にし、着せ替え対象だけを無効化する。
4. [Modular Avatar](https://modular-avatar.nadena.dev/)・[NDMF](https://github.com/bdunderscore/ndmf)の非破壊ビルド処理を優先する。既存衣装がVRCFury・FaceEmo・lilToon等を必要とする場合はそのパッケージを利用し、既存のFX・Expression Parameters・ギミックを再利用する。Material・Texture・SkinnedMeshRenderer・mesh・bones・rootBone・serialized referenceを解決し、BlendShapes・骨格比の調整を[Avatar Optimizer](https://github.com/anatawa12/AvatarOptimizer)の最適化前に行う。VRC Avatar Descriptor、Playable Layers、Expressions Menu、Expression Parameters、PhysBones、Contacts、Constraints、Visemes、Eye Lookを保持する。
5. 必須パッケージのLight Limit Changer、Floor Adjuster、Avatar Compressorの設定を適用し、派生PrefabとMaterialを`Assets/KaihenFactory/Prefabs/`と`Assets/KaihenFactory/Materials/`に保存する。Avatar Nameを表示名に用い、出力先とGUIDを選択IDに結ぶ。同じ選択・入力での再実行は既存のPrefabとBlueprint IDを再利用する。

既存の実装・運用事例は[改変フロー](https://github.com/KAFKA2306/avatars2509/blob/main/Docs/DRESSUP-AUTOMATION-PLAYBOOK.md)、[衣装適用](https://github.com/KAFKA2306/avatars2509/blob/main/Docs/MODBASE-DRESSUP-GUIDE.md)、[資産の識別](https://github.com/KAFKA2306/avatars2509/blob/main/Docs/STAR-SCHEMA.md)、[VPM依存関係](https://github.com/KAFKA2306/avatars2509/blob/main/Packages/vpm-manifest.json)を参照する。既存の例外処理・修復・依存解決を引き継ぎ、同等機能がある上流ツールへ委譲する。具体のAPIは導入版の公式資料・ソースから確認して使用する。

### Upload

[Continuous Avatar Uploader](https://github.com/anatawa12/ContinuousAvatarUploader)（`com.anatawa12.continuous-avatar-uploader`）の[AvatarUploadSetting](https://github.com/anatawa12/ContinuousAvatarUploader/blob/master/Editor/AvatarUploadSetting.cs)を`Assets/Uploader/`に登録・更新し、avatarName・avatarDescriptor・Platformを設定する。GlobalObjectIdとCAUの参照解決処理で対象を特定する。新規AvatarはPipeline ManagerのBlueprint IDを空にし、更新時は選択された既存IDを保持する。

描画が必要な操作は対話型Unity Editorで行う。Prefabを新規Instantiateして正面・斜め・背面・足元、Clipping、BlendShapes、Expressions、Togglesを確認し、SDKのValidations・Auto Fix・Build & TestおよびGesture Managerを利用する。

[VRChat Creator Guidelines](https://hello.vrchat.com/creator-guidelines)に従い、アカウント所有者が自身のサインイン済みEditorで最終Uploadを操作する。CAUの実際のBuild/Upload結果、Blueprint ID、Content Managerへの反映を選択IDに結ぶ。[avatars2509のCAU手順](https://github.com/KAFKA2306/avatars2509/blob/main/Docs/CAU-PROCEDURE.md)を参照する。

## Vault

`mise run vault` は `dbt run --select +mart_vault_files` を実行し、Rustは結果のpath・contentを書き出す。Vaultは閲覧専用の生成物とし、全内容をdbtから機械生成する。

| パス | 内容 |
| --- | --- |
| `index.md`、`log.md` | 目次、更新履歴 |
| `wiki/assets.md` | Avatar Prefabと衣装の画像一覧 |
| `wiki/combinations.md` | 組み合わせ候補、適用可否、費用、提案に使用した条件 |
| `wiki/avatars.md` | 改変後のAvatar、Preview、Upload結果 |
| `wiki/requests/<selection_id>.md` | 選択 |
| `wiki/knowledge/<topic-slug>.md` | 再利用できる知見と出典 |

画像はBOOTH_ROOTや実際のPreviewの既存パスをURIエンコードした`file:///`で直接参照する。外部画像の表示形式はObsidianの対応範囲に従い、原本へのリンクを保持する。商品画像と実際のPreviewを区別する。[OKF v0.3](https://github.com/open-knowledge-format/open-knowledge-format/blob/527e81aff55992be21507e97004286789126f88c/SPEC.md)と[Knowledge Compiler](https://github.com/GoogleCloudPlatform/knowledge-compiler/blob/52e0f4bd2a01f2dec55c380d9ed4b42d38ace7fe/README.md)の構成に従う。生成対象は全消去後も再生成可能とし、.obsidianと利用者ファイルを保持する。取得失敗時は既存Vaultを保持する。

## 実装の配置と実行契約

| 基準 | パス | 責務 |
| --- | --- | --- |
| リポジトリ | `mise.toml` | 依存、select・kaihen・vaultの共通入口。Python環境はuv、主にdbt用 |
| リポジトリ | `config.json` | 利用者設定（ルート、明示的な好み、提案条件）。Rustが読み、実行時に必要な設定値をdbt・mise・Unityに渡す |
| リポジトリ | `Cargo.toml`、`src/main.rs` | Rust GUI、入出力。dbtの結果を表示・出力する |
| リポジトリ | `dbt/dbt_project.yml`、`dbt/profiles.yml`、`dbt/models/` | SQLモデルとDuckDB接続 |
| リポジトリ | `unity/package.json`、`unity/Editor/` | C# Editor拡張、VPMパッケージ`com.kaihenfactory.avatar` |
| Unity | `Library/KaihenFactory/sources/`、`Library/KaihenFactory/kaihen.duckdb` | 取得結果・再生成可能なdbt DB |
| Unity | `Library/KaihenFactory/upload-request.json` | C#実行入力（dbtから生成） |
| Unity | `.kaihenfactory/requests/`、`.kaihenfactory/knowledge/` | 選択・参考画像・知見の原本 |
| Unity | `.kaihenfactory/results/<selection_id>.json`、`.kaihenfactory/checkpoints/<selection_id>/` | 実行結果と復元用資産 |
| Unity | `Assets/KaihenFactory/`、`Assets/Uploader/` | 派生資産、CAU設定 |
| Vault | `OBSIDIAN_VAULT_ROOT` | dbtからの出力 |

`select`はBOOTH・既存台帳から画像付き選択を提供する。`kaihen`は変更取得→dbt→採用済みでPrefab生成・CAU設定が未完了の選択の一括処理→結果取得→dbt→Vault更新を依存順に進める。実行開始時の対象を確定し、可能な限り同一Unity Batchmodeプロセスで順次処理する。Unityは処理対象がある場合に起動する。実行中に追加した選択は次回の実行対象とする。個別の失敗は依存する処理だけを停止し、独立した選択を続ける。CAU設定済みの選択はUpload待ちとして残し、利用者のUpload操作後に実際の結果を取り込む。定期提案・差分保守はOS・既存実行基盤から起動する。

同じUnityプロジェクトとDuckDBへの書き込みは直列化する。元資産・.meta・Blueprint ID・利用者データを守る。購入資産、認証情報、個人設定は利用者環境に保持する。取得成功かつ差分なしはnoop、権限不足はblocked、失敗はstopped、処理完了はdone。入力・依存・認可・実行の失敗は原因と再開条件を示し、既存の選択・GUID・実行結果から再開する。独立した選択は続行できる。

通常の資産取得・差分・選択・対象特定・定型改変・修復・Vault生成はLLM呼び出し0回。AIは参考画像・自由記述の解釈、自律提案、定型処理で解けない問題に限って使う。知見は出典・適用条件とともに原本に保持し、同じ問題を定型処理へ還元する。

## 原典

- [Kafstyler共通規約](https://github.com/KAFKA2306/kafstyler/blob/main/AGENTS.md)、[実行契約](https://github.com/KAFKA2306/kafstyler/blob/main/COMMANDS.md)
- [VRChat Avatars](https://creators.vrchat.com/avatars/)、[Creating Your First Avatar](https://creators.vrchat.com/avatars/creating-your-first-avatar/)、[Avatar Quality Guidelines](https://creators.vrchat.com/avatars/avatar-quality-guidelines/)、[Expressions Menu and Controls](https://creators.vrchat.com/avatars/expression-menu-and-controls/)、[Creator Guidelines](https://hello.vrchat.com/creator-guidelines)
- Unity：[Prefab Variants](https://docs.unity3d.com/2022.3/Documentation/Manual/PrefabVariants.html)、[PrefabUtility](https://docs.unity3d.com/2022.3/Documentation/ScriptReference/PrefabUtility.html)、[AssetDatabase](https://docs.unity3d.com/2022.3/Documentation/ScriptReference/AssetDatabase.html)
- [VRChat Library Assist](https://booth.pm/ja/items/7515507)、[SanText](https://booth.pm/ja/items/8480596)：既存機能との重複を避けるための参照。
