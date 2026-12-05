# MISSION

BOOTHで購入したAvatarと衣装を管理し、利用者が選択した改変元のAvatar Prefabと衣装を組み合わせ、Unity BatchmodeでPrefab Variantを生成し、Continuous Avatar Uploader（CAU）からVRChatにアップロードする。要望と好みに応じた組み合わせの選定・提案も同じ経路で実行する。

## 改変フロー

### 1. dbt台帳生成

利用者は `BOOTH_ROOT`、`UNITY_PROJECT_ROOT`、`OBSIDIAN_VAULT_PATH` にそれぞれのルートの絶対パスを設定する。VPMの標準CLIは `vrc-get` とし、Avatarsプロジェクトの `Packages/vpm-manifest.json` を依存関係の正本とする。`UNITY_PROJECT_ROOT` で `vrc-get install com.kaihenfactory.avatar` によりKaihenFactoryを導入する（配布時にVPM repositoryを登録）。`vrc-get resolve` で依存関係を解決し、`mise run kaihen` から以下の資産を取得してdbt + DuckDBで台帳を更新する。

- `BOOTH_ROOT/`：購入商品、商品説明、.unitypackage、pathname、GUID、依存参照。
- `UNITY_PROJECT_ROOT/Assets/`：.meta、Prefab、Scene、Material、Texture、VRC Avatar Descriptor、Prefabの継承元とserialized reference。
- `UNITY_PROJECT_ROOT/Packages/vpm-manifest.json`：VRChat SDKとVPMパッケージの依存関係。
- `UNITY_PROJECT_ROOT/ProjectSettings/ProjectVersion.txt`：Unity Editorのバージョン。
- `UNITY_PROJECT_ROOT/Assets/Uploader/`：CAUのAvatarUploadSettingとAvatar Prefabの参照。
- `UNITY_PROJECT_ROOT/.kaihenfactory/`：利用者の設定・選択・参考画像・知見・実行結果。dbtのsourceとして読み取る。

| dbtモデル | 1行の粒度 | 必須属性 |
| --- | --- | --- |
| `mart_avatars` | BOOTHのアバター商品 | 商品ID、名称、商品画像の参照 |
| `mart_clothing` | 衣装商品 × 対応アバター | 商品ID、名称、商品画像の参照、対応アバターの商品ID、衣装Prefab候補、対応根拠 |
| `mart_unitypackages` | 商品 × .unitypackage | 商品ID、BOOTH_ROOT相対パス、更新識別子 |
| `mart_assets` | Unity資産GUID | GUID、Unityプロジェクト相対パス、型、依存参照 |
| `mart_avatar_prefabs` | VRC Avatar Descriptorを持つPrefabのGUID | 商品ID、Prefab GUID、パス、PrefabAssetType、継承元GUID、配布元資産への参照 |
| `mart_source_avatar_prefabs` | 利用者が改変元として指定したAvatar PrefabのGUID | `mart_avatar_prefabs` の属性と指定元 |
| `mart_combinations` | 改変元のAvatar PrefabのGUID × 衣装の商品・Prefab識別子 | 対応アバター、適用方法、必要資産、不足依存、適用可否 |
| `mart_uploads` | 選択のID（アップロード前の処理を含む） | 改変元のAvatar Prefab GUID、衣装の商品・Prefab識別子、入力更新識別子、出力Prefab GUID、CAU設定、各操作結果 |

商品が対応するアバターの種類はBOOTHの商品説明から取得する。配布元のAvatar Prefabは商品に含まれるPrefabとGUIDの対応から特定する。改変元のAvatar Prefabは利用者が次の改変の起点として指定したPrefabを指す。配布元のPrefab、改変済みのRegular Prefab、Prefab Variant、既存の衣装・ギミックを含むAvatar Prefabを指定できる。Prefabの種類はUnityのPrefabAssetType、継承関係はPrefabUtilityで取得し、改変元としての指定と別の属性として保持する。未確定値はNULLとする。

到達状態：購入商品からBOOTHパスとUnity資産を参照でき、改変元のAvatar Prefabと衣装の組み合わせを一覧取得できる。

### 2. 組み合わせ選択（利用者）

`mise run select` でRustの小規模なデスクトップアプリを起動する。GUIは[egui / eframe](https://github.com/emilk/egui)、画像の読込はegui_extrasを利用する。Unity EditorとObsidianの起動を省き、BOOTHの商品画像とdbt台帳だけで次の操作を行う。

1. アバター商品の画像を選択し、同じ商品に対応する登録済みのAvatar Prefabを名称で選ぶ。
2. 対応する衣装商品の画像を一覧から選択する。所有済み、対応アバター、適用可否で絞り込む。アバターと衣装の商品画像を左右に並べ、組み合わせを比較する。
3. Avatar Name、Platform、Visibility、新規Uploadまたは既存Avatarの更新先を選択する。必要に応じてColor、BlendShapes、Togglesの変更値を指定する。
4. 採用した組み合わせを `UNITY_PROJECT_ROOT/.kaihenfactory/requests/<request_id>.json` に保存し、選択IDを付与する。複数選択を保存できる。利用者が実行を指定した時点で工程3へ渡す。

`mart_avatar_prefabs` から利用者が改変元として指定したPrefab GUIDを `UNITY_PROJECT_ROOT/.kaihenfactory/preferences.json` の `source_avatar_prefab_guids` に保存する。Rustは `mart_avatars`、`mart_clothing`、`mart_source_avatar_prefabs`、`mart_combinations` の既存データを読み取る。BOOTHの商品画像は登録済みの商品IDから参照し、ローカルの購入資料または利用を許された商品画像を表示する。画像未取得は商品名で表示する。Prefab GUIDが未確定の組み合わせは候補として保存し、工程3で対象を特定してからUnityに渡す。

到達状態：Unity Editorを起動せず、BOOTHの商品画像からアバターと衣装を選択し、改変元のAvatar Prefab GUID、衣装の商品・Prefab識別子、指定内容を一つの選択IDに結び付けられる。画面は商品画像を使用し、実際の改変後の外見はUnityで確認する。

### 3. Prefabと.unitypackageの特定

dbtで選択と台帳を結合し、改変元のAvatar Prefab GUIDからPrefabのパス、衣装の商品・Prefab識別子から商品・.unitypackage・Prefab・対応アバターを特定する。

- 同一アバター向けの衣装は衣装Prefabを直接適用する。
- 異なるアバター向けの衣装は、source/target双方のprofileと方向別configが揃うMochiFitter、または骨適合度70%以上のRetargetOutfitを使用する。アバター固有の調整条件は商品説明と導入済みconfigから取得する。
- .unitypackageの依存GUIDの推移閉包から必要な未導入資産を特定する。既存GUID・パスとの衝突を入力境界で解決する。
- 入力GUID、資産パス、適用方法、取り込み対象、出力先、CAU設定先を `Library/KaihenFactory/upload-request.json` に渡す。

到達状態：Unity起動前に入力Prefab、衣装、必要な.unitypackage、適用方法、出力先が確定する。

### 4. Avatar Prefab生成（Headless Unity）

`-batchmode -nographics -executeMethod` でUnityを起動し、同一Unityプロジェクトへの書き込みを直列実行する。

1. 変更対象のPrefab・.meta・Scene・CAU設定をチェックポイントに保存し、必要な購入資産を選択的に取り込む。
2. UnityのPrefabUtilityで改変元のAvatar PrefabからPrefab Variantを生成する。新規AvatarのVRCPipelineManagerのBlueprint IDを空にし、着せ替え対象の既存衣装を無効化する。保持する衣装・アクセサリー・ギミックは利用者の選択と資産の設定に従う。
3. 選択した衣装を適用し、Material、Texture、Skinned Mesh Renderer、mesh、rootBone、bones、serialized reference、Script、AudioClipを解決する。BlendShapesと骨格比をAvatar Optimizerによる処理前に調整する。
4. VRC Avatar Descriptor、Playable Layers（FX等）、Expressions Menu、Expression Parameters、PhysBones、Contacts、Constraints、Visemes、Eye Lookを保持し、必要なClothing・Item Togglesを設定する。
5. Avatar Prefabを保存し、GUIDと参照関係を返す。生成先は `Assets/KaihenFactory/Prefabs/`、派生Materialは `Assets/KaihenFactory/Materials/` とする。

生成するAvatar Prefabのファイル名は利用者が指定したAvatar Nameを使う。衣装PrefabやMaterialの派生物は元の資産名を基に保存し、Unity GUIDで参照する。既存ファイルとの衝突はAssetDatabase.GenerateUniqueAssetPathで解決する。

到達状態：指定した衣装を適用したVRC Avatar Descriptor付きPrefabが保存され、依存参照が解決されている。

### 5. CAUアップロード

- `com.anatawa12.continuous-avatar-uploader` のAvatarUploadSettingを `Assets/Uploader/` に登録・更新する。avatarName、avatarDescriptor、Platformを設定し、GlobalObjectIdとTryResolveで対象Prefabを解決する。
- 描画が必要な工程は対話型Unity Editorで行う。Prefabから新規Instantiateし、正面・斜め・背面・足元、Clipping、BlendShapes、Expressions、Togglesを調整する。VRChat SDK Control PanelのValidations、Auto Fix、Build & Testを利用する。
- アカウント所有者がサインイン済みのUnity EditorでCAUのUploadを実行する。CAUのBuildとUploadの結果、および対象AvatarのBlueprint IDを取得し、選択のIDに結ぶ。
- VRChat SDK Control PanelのContent Managerに対象Avatarが反映され、VRChatのAvatarsメニューから利用できる状態にする。dbt台帳に実際のUpload結果を反映する。

到達状態：改変元のAvatar Prefab、衣装、Avatar Prefab、AvatarUploadSetting、Blueprint ID、Upload成功結果が同一の選択のIDに結び付く。

### 6. 条件指定による組み合わせの選定

利用者は `mise run select` の画像付き候補から次の順に指定する。Obsidianの `wiki/combinations.md` からも同じ選択内容を参照できる。

1. アバター、改変元のAvatar Prefab、衣装を台帳から選択する。所有済み・対応アバター・適用可否で候補を絞り込む。
2. 色はColor、BlendShapesは数値、TogglesはON/OFF、PlatformとVisibilityは選択肢、購入予算は金額で指定する。変更可能な項目と値の範囲は対象Prefabの実データから取得する。未指定項目には現在の設定を引き継ぐ。
3. 参考画像がある場合は画像ファイルを指定する。画像から抽出した変更候補を同じ選択肢・数値に変換して提示する。
4. 既存の選択肢・数値・参考画像で表現できない要望が残る場合に限り、自然言語を入力する。AIが要望を既存の構造化項目へ変換し、利用者が採用・修正する。

構造化された指定をdbtの `mart_source_avatar_prefabs`、`mart_clothing`、`mart_combinations` に結合し、適用可能な候補を取得する。指定条件を満たす候補が不足する場合は、不足条件と追加購入品・費用を表示する。候補ごとに改変元のAvatar Prefabと衣装の画像、変更値、適用方法、追加購入費を提示する。利用者が採用した候補は工程2と同じ選択のIDで工程3〜5へ渡す。

指定値、参考画像への参照、必要時の自由記述、選択結果を `UNITY_PROJECT_ROOT/.kaihenfactory/requests/<request_id>.json` に保存する。参考画像の原本は `.kaihenfactory/requests/<request_id>/` に保持する。通常の選択・絞り込み・値指定・Prefab生成はLLM呼び出し0回で完結する。

例：アバター = Milltina、衣装 = 所有する黒いワンピース、髪のMaterialのColor = 白を選択し、対応Prefabと変更値を確定してCAU Uploadまで進める。

到達状態：利用者が画像付き候補の選択と構造化入力だけでAvatarを改変・アップロードでき、必要時に参考画像・自由記述から同じ実行入力を確定できる。

### 7. 定期的な組み合わせの提案

dbtから取得する利用者の要望、採用・却下・修正、好み、所有資産・互換性と、[boothitemmanager](https://boothitemmanager.pages.dev/api/v1/manifest.json)の商品情報を入力とする。利用者が指定した頻度、探索範囲、予算で工程6の候補選定と表示を実行し、採用された候補を工程2へ渡す。

到達状態：利用者の要望入力を起点とする選定と、定期実行を起点とする提案の双方から、同じPrefab生成・CAU Upload経路でAvatarを利用できる。

## 設計契約

VRChat SDK・Unity・dbt・VPM・CAU・Obsidian・OKFの公式用語を優先する。モデル名、ファイル名、列名は対象と粒度が分かる一般的な名称で揃える。既存資産の名称とGUIDを保持する。

- 商品ID、Unity GUID・fileID・GlobalObjectId、CAUの設定パスとavatarName、VRChat Blueprint IDを各実体の識別に使う。パスと名称は属性として結ぶ。
- 資産の正本はBOOTHとUnity、利用者の選択・好み・知見は `.kaihenfactory/` の入力ファイル、実行事実は実行元の結果、変換はdbt SQLとする。台帳・一覧・Vaultはdbtから機械的に生成する。
- 元資産、.meta、既存Blueprint IDを保持し、派生物を変更する。変更前の状態を復元可能にする。購入・新規Avatar登録・既存Avatar更新・Visibilityは本人の認可に従う。認証はVRChat SDKに委ねる。購入資産・Blueprint ID・認証情報・個人設定は利用者環境内に保持する。
- 入力ID・更新識別子・出力GUID・実行結果から残る操作を導出する。取得成功かつ差分なしはnoop、権限不足はblocked、実行失敗はstopped、処理完了はdone。必須入力・依存・認可・操作の失敗は原因と再開条件を返し、依存する操作を停止する。
- BOOTHの商品画像による閲覧・選択とdbt台帳の読取りはUnityの起動なしで実行する。Rustは画面表示、選択内容の保存、dbtが出力したファイルの書込みを担当し、SQLによる変換とVaultの内容・出力先の決定はdbt、Prefab生成・改変はUnityに委ねる。DuckDBの読取り接続は取得後に閉じ、dbtの書込みと直列化する。
- 資産取得、差分判定、dbt変換、対象特定、定型改変・修復、派生文書生成はLLM呼び出し0回。AIは参考画像・自由記述の解釈、組み合わせの自律提案、定型処理で解決できない問題を担当する。定期実行はOS・既存実行基盤を利用する。

## 配置

| 基準 | パス | 内容 |
| --- | --- | --- |
| KaihenFactory | `mise.toml` | 共通実行入口（`mise run select`、`mise run kaihen`、`mise run vault`）、ツール版、依存関係。Pythonはuvで実行 |
| KaihenFactory | `Cargo.toml`、`src/main.rs` | Rust / eguiによるBOOTH商品画像の表示・組み合わせ選択、dbt出力のファイル化 |
| KaihenFactory | `unity/package.json`、`unity/Editor/` | VPMパッケージ `com.kaihenfactory.avatar`、Unity C#実装 |
| Unity | `Packages/vpm-manifest.json` | vrc-getによるVPM依存管理。導入は `vrc-get install`、依存解決は `vrc-get resolve`、更新候補の取得は `vrc-get outdated` |
| KaihenFactory | `dbt/dbt_project.yml`、`dbt/profiles.yml` | dbt設定 |
| KaihenFactory | `dbt/models/staging/`、`dbt/models/intermediate/`、`dbt/models/marts/` | stg_<出典>__<対象>、int_<対象>_<変換>、mart_<用途> |
| Unity | `Library/KaihenFactory/sources/`、`Library/KaihenFactory/kaihen.duckdb` | 取得結果と再生成可能なDB |
| Unity | `Library/KaihenFactory/upload-request.json` | Batchmode入力 |
| Unity | `.kaihenfactory/preferences.json`、`.kaihenfactory/requests/<request_id>.json`、`.kaihenfactory/requests/<request_id>/`、`.kaihenfactory/knowledge/<topic-slug>.md` | 利用者設定、選択、参考画像の原本、知見の原本（dbt source） |
| Unity | `.kaihenfactory/results/<selection_id>.json`、`.kaihenfactory/checkpoints/<selection_id>/` | 実行結果と復元用資産 |
| Unity | `Assets/OutfitRetargetingSystem/Editor/`、`Assets/OutfitRetargetingSystem/SuperMochiFitter/Editor/` | MochiFitter config |
| Vault | `OBSIDIAN_VAULT_PATH` | Obsidianで開くVaultの絶対パス、OKF v0.3のbundle root |

VPMパッケージの導入・更新とUnityの書き込みを直列化し、認可済みの版をvrc-getで導入する。UnityはProjectVersion.txtとVRChat SDKの対応版に従う。初期対応版はavatars2509の2022.3.22f1とする。Vaultの形式はOKF v0.3とKnowledge Compilerの構成に従い、全内容をdbtから機械生成する。dbtの変換は公式のモデル構成に従う。

## Vault

`OBSIDIAN_VAULT_PATH` はObsidianで開くVaultそのものの絶対パスとする。Vault名の初期値はKaihenFactory。Knowledge CompilerのVault rootとOKF v0.3のbundle rootも同じパスとする。

VaultのMarkdown、目次、履歴、参考画像、サムネイルはすべてdbtのモデルから機械的に出力する。利用者とAIは `UNITY_PROJECT_ROOT/.kaihenfactory/` の入力を更新し、Vaultは閲覧専用の生成物として扱う。Obsidian固有の設定は `.obsidian/` に保持する。

### 生成

- `dbt/models/marts/mart_vault_files.sql` は1行につき1ファイルを返す。列は `path`（Vault root相対パス）、`content`（MarkdownのUTF-8本文）、`source_path`（コピーする画像等の原本または生成済み画像のパス）とする。Markdownはcontent、画像はsource_pathから出力する。ファイル名、本文、目次、画像の参照、出力対象の決定をdbt SQLに集約する。
- `mise run vault` は `dbt run --select +mart_vault_files` を実行し、RustがDuckDBの `mart_vault_files` を読み、指定されたパスに本文を書き込み、画像をコピーする。Rustによる本文の再構成や独自の分類は行わず、Vaultの生成対象に限定して更新・削除する。`.obsidian/` と利用者の既存ファイルは保持する。入力取得・dbt実行に失敗した場合は既存Vaultを保持する。
- 初回生成と以後の更新は同じ入口を使う。設定・選択・資産・Upload結果の更新後に実行する。同じ入力に対する生成結果は同じとし、差分のみ書き込む。
- OKFの `index.md` に `okf_version: "0.3"` を記載し、各ノートのYAML frontmatterに `type` と `title` を含め、相対Markdownリンクと出典をdbtから生成する。知識の追加・訂正履歴は入力の履歴から導出する。
- 検索はKafstylerの `mise run vault-query QUERY --vault "$OBSIDIAN_VAULT_PATH" --json` を利用する。構造は[Knowledge Compiler採用版](https://github.com/GoogleCloudPlatform/knowledge-compiler/blob/52e0f4bd2a01f2dec55c380d9ed4b42d38ace7fe/README.md)と[OKF v0.3](https://github.com/open-knowledge-format/open-knowledge-format/blob/527e81aff55992be21507e97004286789126f88c/SPEC.md)に従う。

### 配置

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
    ├── assets.md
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
| `log.md` | 入力履歴から生成した知識の追加・訂正履歴 |
| `media/<content_hash>.webp` | 商品画像・実際のUnity Previewから生成した共用サムネイル |
| `wiki/assets.md` | 所有する改変元のAvatar Prefabと衣装の画像一覧 |
| `wiki/combinations.md` | 選択中の改変元のAvatar Prefabに対応する衣装と未決定の提案 |
| `wiki/avatars.md` | 生成済みAvatar PrefabとCAU Upload結果 |
| `raw/requests/<request_id>/` | 参考画像の原本からコピーした画像 |
| `wiki/preferences.md` | 入力ファイルから取得した改変元のAvatar Prefab GUID、アバター、衣装、配色、用途、購入予算、提案頻度・探索範囲の構造化項目 |
| `wiki/requests/<request_id>.md` | 1件の構造化条件・手動選択・定期提案、参考画像への相対リンク、必要時の自由記述、候補、採用・却下・修正、選択のID |
| `wiki/knowledge/<topic-slug>.md` | 再利用する衣装適用・改変・修復の知見と出典。必要な知見ごとに作成 |
| `wiki/**/index.md` | 配下のノートへの相対リンクを機械生成 |


入力の `requests/<request_id>.json` は `request_id`、`origin`（manual / request / scheduled）、`selections`、参考画像への参照、必要時の自由記述を保持する。selectionsの各要素は `selection_id`、`avatar_prefab_guid`、`clothing_id`、`avatar_name`、`platforms`、`upload_mode`（new / update）、`upload_setting_id`、`visibility`、`overrides`、`decision`（proposed / accepted / rejected）を持つ。変更値はoverridesに対象GUID・fileID・serialized property pathと値を記録する。新規Avatarのupload_setting_idは登録前までNULLとし、既存Avatar更新時は対象のAvatarUploadSettingのエントリを指定する。

dbtは入力の採用済み選択と実行結果からmart_uploadsを生成する。Vaultの要望ノートは同じ入力とmart_uploadsから生成する。

### 人間向けView

`index.md` から「組み合わせ」「資産一覧」「アバター」の3画面へ直接移動する。画像・表示名を先に配置する。

| View | 表示 | 操作 |
| --- | --- | --- |
| 資産一覧 `wiki/assets.md` | 改変元のAvatar Prefabの全身Preview、衣装の商品画像、名称、対応アバター | 使用する改変元のAvatar Prefabと衣装を探す |
| 組み合わせ `wiki/combinations.md` | 改変元のAvatar Prefabと衣装の画像を横に並べ、名称、適用方法、適用可否、追加購入費を表示する。撮影済みの完成Previewを併記する | アバター・改変元のAvatar Prefabで絞り込み、候補の要望ノートを参照し、Rust GUIで採用・却下・修正する |
| アバター `wiki/avatars.md` | 完成Avatarの全身Preview、名称、衣装、Platform、CAU Upload状態 | 完成済みAvatar、仕上げ・Upload待ちの対象を開く |


3画面の内容をdbtの `mart_source_avatar_prefabs`、`mart_clothing`、`mart_combinations`、`mart_uploads` と入力データから `mart_vault_files` に集約する。商品画像と実際のUnity Previewを区別し、未撮影は「Preview未撮影」と表示する。サムネイルは `media/<content_hash>.webp` を共用する。利用者の選択・変更は `mise run select` から入力JSONに保存し、dbtを再実行してVaultへ反映する。

到達状態：Vaultの生成対象を削除した状態から、BOOTH・Unity・入力ファイル・実行結果をもとに `mise run vault` で全内容を再生成できる。LLM呼び出しは0回。

## 原典

- VRChat：[Avatars](https://creators.vrchat.com/avatars/)、[Avatar Quality Guidelines](https://creators.vrchat.com/avatars/avatar-quality-guidelines/)、[VRC Avatar Descriptor・Build & Test・Build & Publish](https://creators.vrchat.com/avatars/creating-your-first-avatar/)、[VRCPipelineManager](https://creators.vrchat.com/sdk/vrcpipelinemanager/)、[Expressions Menu and Controls](https://creators.vrchat.com/avatars/expression-menu-and-controls/)、[Creator Guidelines](https://hello.vrchat.com/creator-guidelines)。
- Unity：[Prefab Variants](https://docs.unity3d.com/2022.3/Documentation/Manual/PrefabVariants.html)、[AssetDatabase](https://docs.unity3d.com/2022.3/Documentation/ScriptReference/AssetDatabase.html)、[PrefabUtility](https://docs.unity3d.com/2022.3/Documentation/ScriptReference/PrefabUtility.html)。
- [vrc-get](https://github.com/vrc-get/vrc-get)、[CAU](https://github.com/anatawa12/ContinuousAvatarUploader)、[egui / eframe](https://github.com/emilk/egui)、[DuckDB Rust Client](https://duckdb.org/docs/current/clients/rust)。
- avatars2509：[改変フロー](https://github.com/KAFKA2306/avatars2509/blob/main/Docs/DRESSUP-AUTOMATION-PLAYBOOK.md)、[既存Prefabの分類と継承関係](https://github.com/KAFKA2306/avatars2509/blob/main/Docs/BASE-MODELS.md)、[衣装適用](https://github.com/KAFKA2306/avatars2509/blob/main/Docs/MODBASE-DRESSUP-GUIDE.md)、[台帳](https://github.com/KAFKA2306/avatars2509/blob/main/Docs/STAR-SCHEMA.md)、[CAU](https://github.com/KAFKA2306/avatars2509/blob/main/Docs/CAU-PROCEDURE.md)。
- [Kafstyler](https://github.com/KAFKA2306/kafstyler/blob/main/AGENTS.md)、[実行契約](https://github.com/KAFKA2306/kafstyler/blob/main/COMMANDS.md)、[canonicalize](https://github.com/KAFKA2306/kafstyler/blob/main/skills/canonicalize/SKILL.md)、[dbt公式モデル構成](https://docs.getdbt.com/best-practices/how-we-structure/1-guide-overview)。
