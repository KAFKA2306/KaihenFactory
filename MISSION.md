# MISSION

BOOTHで購入したAvatarとClothingを管理し、利用者が選択した改変用Avatar PrefabとClothingを組み合わせ、Unity BatchmodeでPrefab Variantを生成し、Continuous Avatar Uploader（CAU）からVRChatにアップロードする。要望と好みに応じた組み合わせの選定・提案も同じ経路で実行する。

## 改変フロー

### 1. dbt台帳生成

利用者は `BOOTH_ROOT`、`UNITY_PROJECT_ROOT`、`OBSIDIAN_VAULT_PATH` を設定する。VPMの標準CLIは `vrc-get` とし、Avatarsプロジェクトの `Packages/vpm-manifest.json` を依存関係の正本とする。`UNITY_PROJECT_ROOT` で `vrc-get install com.kaihenfactory.avatar` によりKaihenFactoryを導入する（配布時にVPM repositoryを登録）。`vrc-get resolve` で依存関係を解決し、`mise run kaihen` から以下の資産を取得してdbt + DuckDBで台帳を更新する。

- `BOOTH_ROOT/`：購入商品、商品説明、.unitypackage、pathname、GUID、依存参照。
- `UNITY_PROJECT_ROOT/Assets/`：.meta、Prefab、Scene、Material、Texture、VRC Avatar Descriptor、Prefabの継承元とserialized reference。
- `UNITY_PROJECT_ROOT/Packages/vpm-manifest.json`：VRChat SDKとVPMパッケージの依存関係。
- `UNITY_PROJECT_ROOT/ProjectSettings/ProjectVersion.txt`：Unity Editorのバージョン。
- `UNITY_PROJECT_ROOT/Assets/Uploader/`：CAUのAvatarUploadSettingとAvatar Prefabの参照。

| dbtモデル | 1行の粒度 | 必須属性 |
| --- | --- | --- |
| `mart_avatars` | Character | Character ID、名称、購入商品ID |
| `mart_clothes` | Clothing商品 × 対応Character | 商品ID、Character ID、Clothing Prefab候補、対応根拠 |
| `mart_booth_paths` | 商品 × .unitypackage | 商品ID、BOOTH_ROOT相対パス、更新識別子 |
| `mart_paths` | Unity資産GUID | GUID、Unityプロジェクト相対パス、型、依存参照 |
| `mart_base_models` | BaseModelのPrefab GUID | Character ID、商品ID、Prefab GUID、パス |
| `mart_modified_bases` | ModifiedBaseAvatarのPrefab GUID | Character ID、Prefab GUID、BaseModel GUID、継承関係、パス、Look |
| `mart_combinations` | ModifiedBaseAvatar GUID × Clothing候補ID | 対応Character、適用方法、必要資産、不足依存、適用可否 |
| `mart_jobs` | 選択ID | ModifiedBaseAvatar GUID、Clothing候補ID、入力更新識別子、出力Prefab GUID、CAU設定、各操作結果 |

Characterは商品が対応するAvatarの種類、BaseModelは購入元のPrefab、ModifiedBaseAvatarは配色・髪型などを変更した衣装適用前のPrefab Variantを表す。これらの台帳用語は[avatars2509の定義](https://github.com/KAFKA2306/avatars2509/blob/main/Docs/BASE-MODELS.md)を継承する。分類は商品説明、Prefabの継承関係、明示的な参照を根拠とし、未確定値はNULLまたはunclassifiedとする。

到達状態：購入商品からBOOTHパスとUnity資産を参照でき、ModifiedBaseAvatarとClothingの組み合わせを一覧取得できる。

### 2. 組み合わせ選択（利用者）

`mart_modified_bases` と `mart_combinations` を表示し、利用者がModifiedBaseAvatarとClothingの組み合わせを選択する。対象Platform、Look、新規Avatarまたは既存のBlueprint ID、Visibilityを指定する。複数の組み合わせを順次実行できる。

選択内容は `wiki/requests/<request_id>.md` に保存し、各組み合わせに選択IDを付与する。

到達状態：選択したModifiedBaseAvatar GUIDとClothing候補ID、指定内容が一つの選択IDに結び付く。

### 3. Prefabと.unitypackageの特定

dbtで選択と台帳を結合し、ModifiedBaseAvatar GUIDからPrefabのパス、Clothing候補IDから商品・.unitypackage・Prefab・対応Characterを特定する。

- 同一Character向けのClothingはnative Prefabを適用する。
- 異なるCharacter向けのClothingは、source/target双方のprofileと方向別configが揃うMochiFitter、または骨適合度70%以上のRetargetOutfitを使用する。Character固有の調整条件は商品説明と導入済みconfigから取得する。
- .unitypackageの依存GUIDの推移閉包から必要な未導入資産を特定する。既存GUID・パスとの衝突を入力境界で解決する。
- 入力GUID、資産パス、適用方法、取り込み対象、出力先、CAU設定先を `Library/KaihenFactory/dressup-job.json` に渡す。

到達状態：Unity起動前に入力Prefab、Clothing、必要な.unitypackage、適用方法、出力先が確定する。

### 4. Avatar Prefab生成（Headless Unity）

`-batchmode -nographics -executeMethod` でUnityを起動し、同一Unityプロジェクトへの書き込みを直列実行する。

1. 変更対象のPrefab・.meta・Scene・CAU設定をチェックポイントに保存し、必要な購入資産を選択的に取り込む。
2. UnityのPrefabUtilityでModifiedBaseAvatarからPrefab Variantを生成する。新規AvatarのVRCPipelineManagerのBlueprint IDを空にし、既存のClothingを無効化する。
3. 選択したClothingを適用し、Material、Texture、Skinned Mesh Renderer、mesh、rootBone、bones、serialized reference、Script、AudioClipを解決する。BlendShapesと骨格比をAvatar Optimizerによる処理前に調整する。
4. VRC Avatar Descriptor、Playable Layers（FX等）、Expressions Menu、Expression Parameters、PhysBones、Contacts、Constraints、Visemes、Eye Lookを保持し、必要なClothing・Item Togglesを設定する。
5. Avatar Prefabを保存し、GUIDと参照関係を返す。生成先は `Assets/KaihenFactory/Prefabs/`、派生Materialは `Assets/KaihenFactory/Materials/` とする。

Prefab名は `<Character>__ModBase__<Look>.prefab`、`<Character>__Fit__<Outfit>__On__<Look>.prefab`、`<Character>__Avatar__<Outfit>__<Look>.prefab` とする。`Look` はavatars2509の命名規則に従う外見の識別名とする。`combinations` はModifiedBaseAvatar GUIDとClothing候補IDの組み合わせを表す。

到達状態：指定したClothingを適用したVRC Avatar Descriptor付きPrefabが保存され、依存参照が解決されている。

### 5. CAUアップロード

- `com.anatawa12.continuous-avatar-uploader` のAvatarUploadSettingを `Assets/Uploader/` に登録・更新する。avatarName、avatarDescriptor、Platformを設定し、GlobalObjectIdとTryResolveで対象Prefabを解決する。
- 描画が必要な工程は対話型Unity Editorで行う。Prefabから新規Instantiateし、正面・斜め・背面・足元、Clipping、BlendShapes、Expressions、Togglesを調整する。VRChat SDK Control PanelのValidations、Auto Fix、Build & Testを利用する。
- アカウント所有者がサインイン済みのUnity EditorでCAUのUploadを実行する。CAUのBuildとUploadの結果、および対象AvatarのBlueprint IDを取得し、選択IDに結ぶ。
- VRChat SDK Control PanelのContent Managerに対象Avatarが反映され、VRChatのAvatarsメニューから利用できる状態にする。dbt台帳に実際のUpload結果を反映する。

到達状態：ModifiedBaseAvatar、Clothing、Avatar Prefab、AvatarUploadSetting、Blueprint ID、Upload成功結果が同一の選択IDに結び付く。

### 6. 条件指定による組み合わせの選定

利用者は `wiki/combinations.md` の画像付き候補を閲覧し、`mise run kaihen` で次の順に指定する。

1. Character、ModifiedBaseAvatar、Clothingを台帳から選択する。所有済み・対応Character・適用可否で候補を絞り込む。
2. 色はColor、BlendShapesは数値、TogglesはON/OFF、PlatformとVisibilityは選択肢、購入予算は金額で指定する。変更可能な項目と値の範囲は対象Prefabの実データから取得する。未指定項目には現在の設定を引き継ぐ。
3. 参考画像がある場合は画像ファイルを指定する。画像から抽出した変更候補を同じ選択肢・数値に変換して提示する。
4. 既存の選択肢・数値・参考画像で表現できない要望が残る場合に限り、自然言語を入力する。AIが要望を既存の構造化項目へ変換し、利用者が採用・修正する。

構造化された指定をdbtの `mart_modified_bases`、`mart_clothes`、`mart_combinations` に結合し、適用可能な候補を取得する。指定条件を満たす候補が不足する場合は、不足条件と追加購入品・費用を表示する。候補ごとにModifiedBaseAvatarとClothingの画像、変更値、適用方法、追加購入費を提示する。利用者が採用した候補は工程2と同じ選択IDで工程3〜5へ渡す。

指定値、参考画像への参照、必要時の自由記述、選択結果を `OBSIDIAN_VAULT_PATH/KaihenFactory/wiki/requests/<request_id>.md` に保存する。通常の選択・絞り込み・値指定・Prefab生成はLLM呼び出し0回で完結する。

例：Character = Milltina、Clothing = 所有する黒いワンピース、髪のMaterial Color = 白を選択し、対応Prefabと変更値を確定してCAU Uploadまで進める。

到達状態：利用者が画像付き候補の選択と構造化入力だけでAvatarを改変・アップロードでき、必要時に参考画像・自由記述から同じ実行入力を確定できる。

### 7. 定期的な組み合わせの提案

Vaultの要望、採用・却下・修正と、dbtの所有資産・互換性、[boothitemmanager](https://boothitemmanager.pages.dev/api/v1/manifest.json)の商品情報を入力とする。利用者が指定した頻度、探索範囲、予算で工程6の候補選定と表示を実行し、採用された候補を工程2へ渡す。

到達状態：利用者の要望入力を起点とする選定と、定期実行を起点とする提案の双方から、同じPrefab生成・CAU Upload経路でAvatarを利用できる。

## 設計契約

- 商品ID、Unity GUID・fileID・GlobalObjectId、CAUの設定パスとavatarName、VRChat Blueprint IDを各実体の識別に使う。パスと名称は属性として結ぶ。
- 資産の正本はBOOTHとUnity、利用者の選択・好み・知見はVault、実行事実は実行元の結果、変換はdbt SQLとする。台帳・一覧・文書は正本から生成する。
- 元資産、.meta、既存Blueprint IDを保持し、派生物を変更する。変更前の状態を復元可能にする。購入・新規Avatar登録・既存Avatar更新・Visibilityは本人の認可に従う。認証はVRChat SDKに委ねる。購入資産・Blueprint ID・認証情報・個人設定は利用者環境内に保持する。
- 入力ID・更新識別子・出力GUID・実行結果から残る操作を導出する。取得成功かつ差分なしはnoop、権限不足はblocked、実行失敗はstopped、処理完了はdone。必須入力・依存・認可・操作の失敗は原因と再開条件を返し、依存する操作を停止する。
- 資産取得、差分判定、dbt変換、対象特定、定型改変・修復、派生文書生成はLLM呼び出し0回。AIは参考画像・自由記述の解釈、組み合わせの自律提案、定型処理で解決できない問題を担当する。定期実行はOS・既存実行基盤を利用する。

## 配置

| 基準 | パス | 内容 |
| --- | --- | --- |
| KaihenFactory | `mise.toml` | 共通実行入口、ツール版、依存関係。Pythonはuvで実行 |
| KaihenFactory | `unity/package.json`、`unity/Editor/` | VPMパッケージ `com.kaihenfactory.avatar`、Unity C#実装 |
| Unity | `Packages/vpm-manifest.json` | vrc-getによるVPM依存管理。導入は `vrc-get install`、依存解決は `vrc-get resolve`、更新候補の取得は `vrc-get outdated` |
| KaihenFactory | `dbt/dbt_project.yml`、`dbt/profiles.yml` | dbt設定 |
| KaihenFactory | `dbt/models/staging/`、`dbt/models/intermediate/`、`dbt/models/marts/` | stg_<出典>__<対象>、int_<対象>_<変換>、mart_<用途> |
| Unity | `Library/KaihenFactory/sources/`、`Library/KaihenFactory/kaihen.duckdb` | 取得結果と再生成可能なDB |
| Unity | `Library/KaihenFactory/dressup-job.json` | Batchmode入力 |
| Unity | `.kaihenfactory/results/<job_id>.json`、`.kaihenfactory/checkpoints/<job_id>/` | 実行結果と復元用資産 |
| Unity | `Assets/OutfitRetargetingSystem/Editor/`、`Assets/OutfitRetargetingSystem/SuperMochiFitter/Editor/` | MochiFitter config |
| Vault | `OBSIDIAN_VAULT_PATH/KaihenFactory/` | Obsidian / OKF v0.3のKnowledge Bundle |

VPMパッケージの導入・更新とUnityの書き込みを直列化し、認可済みの版をvrc-getで導入する。UnityはProjectVersion.txtとVRChat SDKの対応版に従う。初期対応版はavatars2509の2022.3.22f1とする。VaultはKafstylerのKnowledge Compiler / OKF、dbtの変換は公式のモデル構成に従う。

## Vault

`OBSIDIAN_VAULT_PATH/KaihenFactory/` をKnowledge CompilerのVault rootとし、OKF v0.3に従う。

```text
KaihenFactory/
├── index.md
├── log.md
├── media/
│   └── <content_hash>.webp
├── raw/
│   └── requests/
│       └── <request_id>/
│           └── <reference_image>
└── wiki/
    ├── index.md
    ├── wardrobe.md
    ├── combinations.md
    ├── avatars.md
    ├── preferences.md
    ├── requests/
    │   ├── index.md
    │   └── <request_id>.md
    └── knowledge/
        ├── index.md
        └── <topic-slug>.md
```

| ファイル | 保持する内容 |
| --- | --- |
| `index.md` | `okf_version: "0.3"`、title、description、wikiへの相対リンク |
| `log.md` | 知識の追加・訂正履歴 |
| `media/<content_hash>.webp` | 商品画像・実際のUnity Previewから生成した共用サムネイル |
| `wiki/wardrobe.md` | 所有するModifiedBaseAvatarとClothingの画像一覧 |
| `wiki/combinations.md` | 選択中のModifiedBaseAvatarに対応するClothingと未決定の提案 |
| `wiki/avatars.md` | 生成済みAvatar PrefabとCAU Upload結果 |
| `raw/requests/<request_id>/` | 利用者が登録した参考画像の原本。登録画像がある場合に作成 |
| `wiki/preferences.md` | 利用者が指定・承認したCharacter、Clothing、配色、用途、購入予算、提案頻度・探索範囲の構造化項目 |
| `wiki/requests/<request_id>.md` | 1件の構造化条件・手動選択・定期提案、参考画像への相対リンク、必要時の自由記述、候補、採用・却下・修正、選択ID |
| `wiki/knowledge/<topic-slug>.md` | 再利用する衣装適用・改変・修復の知見と出典。必要な知見ごとに作成 |
| `wiki/**/index.md` | 配下のノートへの相対リンクを機械生成 |

ノートはYAML frontmatterに `type` と `title` を持つ。要望ノートは `type: Avatar Customization Request` とし、`x-kaihen-request-id`、`x-kaihen-origin`（manual / request / scheduled）、`x-kaihen-selections` を保持する。選択の各要素は `selection_id`、`modified_base_guid`、`clothing_candidate_id`、`look`、`platforms`、`upload_mode`（new / update）、`upload_target_id`、`visibility`、`overrides`、`decision`（proposed / accepted / rejected）を持つ。変更値は `overrides` に対象GUID・fileID・serialized property pathと値を記録する。新規Avatarのupload_target_idは登録前までNULLとし、既存Avatar更新時は対象UploadTargetを指定する。

dbtは採用済み選択を入力として `mart_jobs` を生成する。Prefab・CAU・Uploadの結果は既存の実行結果を選択IDで参照する。Vaultは利用者の意図と選択、BOOTH・Unityは資産、実行元の結果は実行事実の正本とする。

Vaultの初期化はKafstylerの `mise run vault-init --target "$OBSIDIAN_VAULT_PATH/KaihenFactory"`、検索は `mise run vault-query QUERY --vault "$OBSIDIAN_VAULT_PATH/KaihenFactory" --json` を用いる。構造は[Knowledge Compiler採用版](https://github.com/GoogleCloudPlatform/knowledge-compiler/blob/52e0f4bd2a01f2dec55c380d9ed4b42d38ace7fe/README.md)と[OKF v0.3](https://github.com/open-knowledge-format/open-knowledge-format/blob/527e81aff55992be21507e97004286789126f88c/SPEC.md)に従う。

### 人間向けView

`index.md` から「組み合わせ」「衣装棚」「アバター」の3画面へ直接移動する。画像・表示名を先に配置する。

| View | 表示 | 操作 |
| --- | --- | --- |
| 衣装棚 `wiki/wardrobe.md` | ModifiedBaseAvatarの全身Preview、Clothingの商品画像、名称、対応Character | 使用するModifiedBaseAvatarとClothingを探す |
| 組み合わせ `wiki/combinations.md` | ModifiedBaseAvatarとClothingの画像を横に並べ、名称、適用方法、適用可否、追加購入費を表示する。撮影済みの完成Previewを併記する | Character・ModifiedBaseAvatarで絞り込み、候補の要望ノートを開いて採用・却下・修正する |
| アバター `wiki/avatars.md` | 完成Avatarの全身Preview、名称、Clothing、Platform、CAU Upload状態 | 完成済みAvatar、仕上げ・Upload待ちの対象を開く |

dbtの `mart_modified_bases`、`mart_clothes`、`mart_combinations`、`mart_jobs` と採用済み選択から3画面をLLM呼び出し0回で生成する。組み合わせは選択中のModifiedBaseAvatarと未決定の提案を表示する。商品画像と実際のUnity Previewを区別し、未撮影は「Preview未撮影」と表示する。サムネイルは `media/<content_hash>.webp` を共用する。GUID、商品ID、パス、実行詳細は要望ノート・dbt台帳・実行結果から参照する。利用者の選択と構造化された変更値は既存の `wiki/requests/<request_id>.md` に保存する。ObsidianでMarkdownを閲覧し、組み合わせの変更は `mise run kaihen` の選択操作へ渡す。

到達状態：利用者が3画面から所有資産を見て組み合わせを選び、完成AvatarとCAU Uploadの状態を把握できる。

## 原典

- VRChat：[Avatars](https://creators.vrchat.com/avatars/)、[Avatar Quality Guidelines](https://creators.vrchat.com/avatars/avatar-quality-guidelines/)、[VRC Avatar Descriptor・Build & Test・Build & Publish](https://creators.vrchat.com/avatars/creating-your-first-avatar/)、[VRCPipelineManager](https://creators.vrchat.com/sdk/vrcpipelinemanager/)、[Expressions Menu and Controls](https://creators.vrchat.com/avatars/expression-menu-and-controls/)、[Creator Guidelines](https://hello.vrchat.com/creator-guidelines)。
- [vrc-get](https://github.com/vrc-get/vrc-get)、[CAU](https://github.com/anatawa12/ContinuousAvatarUploader)。
- avatars2509：[改変フロー](https://github.com/KAFKA2306/avatars2509/blob/main/Docs/DRESSUP-AUTOMATION-PLAYBOOK.md)、[BaseModel・ModifiedBaseAvatar](https://github.com/KAFKA2306/avatars2509/blob/main/Docs/BASE-MODELS.md)、[衣装適用](https://github.com/KAFKA2306/avatars2509/blob/main/Docs/MODBASE-DRESSUP-GUIDE.md)、[台帳](https://github.com/KAFKA2306/avatars2509/blob/main/Docs/STAR-SCHEMA.md)、[CAU](https://github.com/KAFKA2306/avatars2509/blob/main/Docs/CAU-PROCEDURE.md)。
- [Kafstyler](https://github.com/KAFKA2306/kafstyler/blob/main/AGENTS.md)、[実行契約](https://github.com/KAFKA2306/kafstyler/blob/main/COMMANDS.md)、[canonicalize](https://github.com/KAFKA2306/kafstyler/blob/main/skills/canonicalize/SKILL.md)、[dbt公式モデル構成](https://docs.getdbt.com/best-practices/how-we-structure/1-guide-overview)。
