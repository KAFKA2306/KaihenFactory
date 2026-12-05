# MISSION

利用者のBOOTH購入資産からVRChatアバターを継続的に制作する。所有資産から制作可能な組み合わせを選び、要望に沿った制作と、好みに合う改変案の自律発見・提案まで実現する。

## 達成条件

| 到達点 | 利用者が得られる成果 |
| --- | --- |
| 導入 | VCCでKaihenFactoryのUnityパッケージを導入し、BOOTH・Unity・Vaultのパスを設定すると、`mise run kaihen`で自身の購入資産から制作を開始できる。 |
| 資産取得 | `BOOTH_ROOT`の購入商品・.unitypackage、Unityの`Assets/`・.meta・Prefab・Scene、`Packages/vpm-manifest.json`、`Assets/Uploader/`のCAU設定から、商品・Character・改変用素体・衣装・ギミック・依存関係が取得できる。 |
| 制作計画（Stage 0） | dbt + DuckDBが所有資産・互換性・既存成果を結合し、制作可能な組み合わせ、取り込み対象、適用経路、出力先、次工程を返す。Unityの起動前に認可された制作対象が決まる。 |
| 制作（Stage 1） | Unity `-batchmode -nographics -executeMethod`で不足GUIDの依存閉包を取り込み、改変用素体からPrefab Variantを生成する。新規成果物の継承Blueprint IDを空にし、旧衣装を無効化する。同一Characterの衣装はnative Prefab、異なるCharacterの衣装は対応条件を満たすMochiFitterまたはRetargetOutfitで適用する。材質・参照・骨格・BlendShapeを修復し、Avatar Optimizer適用前に調整を確定する。表情・FX・Expression Menu・Parameters・ギミックを維持したPrefabが得られる。 |
| 制作結果（Stage 2） | Unity Batchmodeとprefab-sentinelで欠損スクリプト・参照・材質・SubAsset・ボーン・Descriptor・UploadTargetの整合を確保する。対象GUID、実行結果、残る障害と再開条件が得られる。 |
| 仕上げ（Stage 3） | 生成Prefabから新規インスタンスを作り、対話型Unityで正面・斜め・背面・足元、衣装の重複・貫通、骨格比、ポーズ、靴・足のBlendShapeを確認・調整できる。公式VRChat SDKのBuild & Test結果と、本人のBlueprint登録・アップロードに必要な情報が得られる。 |
| 利用 | 本人が公式SDKから指定のBlueprint・公開範囲でアップロードし、VRChatで完成アバターを使用できる。反映結果が対象の制作案件に結び付き、dbtから完了状態を取得できる。 |
| 要望からの自律制作 | Vaultに登録した要望・参考画像・完成イメージから、所有資産と互換性に基づくCharacter・衣装・ギミック・配色の組み合わせ、完成イメージ、制作計画が得られる。採用・修正した案が制作工程を経て完成し、選択結果がVaultに反映される。 |
| 自律提案 | Vaultの好み・過去の採用・却下・修正、BOOTH購入資産、[boothitemmanager](https://boothitemmanager.pages.dev/api/v1/manifest.json)の市場情報、Unity資産、互換性の変化から、指定した頻度・予算・探索範囲で新しい改変案が届く。使用資産・完成イメージ・追加購入品と費用・制作条件を選択でき、採用した案が完成してVRChatで使用できる。選択結果が次の提案に反映される。 |

## 基盤と配置

リポジトリ相対パスはKaihenFactoryルート、Unity相対パスは`UNITY_PROJECT_ROOT`を基準とする。

| 基盤 | 配置・入力 | 責務 |
| --- | --- | --- |
| mise / uv | `mise.toml` | ツール版、依存関係、共通タスク、実行順序。Python処理はuvで実行 |
| Unity / C# / VPM | リポジトリの`unity/package.json`、`unity/Editor/` | AssetDatabase、PrefabUtility、serialized referenceによる取得・改変・修復とVPM配布 |
| dbt / DuckDB | リポジトリの`dbt/dbt_project.yml`、`dbt/profiles.yml`、`dbt/models/staging/`、`dbt/models/intermediate/`、`dbt/models/marts/` | 原本の整形、関係・互換性・工程状態の導出、制作候補・次工程・障害の提示。dbt docs生成 |
| BOOTH | `BOOTH_ROOT` | 利用者の購入資産 |
| Unity | `UNITY_PROJECT_ROOT`、`ProjectSettings/ProjectVersion.txt`、`Packages/vpm-manifest.json`、`Assets/`、`Assets/Uploader/` | Unity資産、対応Editor版、VPM依存、CAU設定の正本。初期対応版は2022.3.22f1 |
| 衣装移植 | `Assets/OutfitRetargetingSystem/Editor/`、`Assets/OutfitRetargetingSystem/SuperMochiFitter/Editor/` | 導入済みMochiFitterの構成と対応条件 |
| Unity成果物 | `Assets/KaihenFactory/Prefabs/`、`Assets/KaihenFactory/Materials/` | 生成Prefab・派生Material |
| 実行用データ | `Library/KaihenFactory/sources/`、`Library/KaihenFactory/dressup-job.json`、`Library/KaihenFactory/kaihen.duckdb` | 取得データ、Unityへの実行入力、再生成可能なDB |
| 制作結果・復元 | `.kaihenfactory/results/<job_id>.json`、`.kaihenfactory/checkpoints/<job_id>/` | 実行元の結果、対象ID、入力更新識別子、出力GUID、失敗原因、再開条件、復元用資産。利用者のUnityプロジェクト内で保持 |
| Obsidian Vault / OKF v0.3 | `OBSIDIAN_VAULT_PATH/KaihenFactory/index.md`、`OBSIDIAN_VAULT_PATH/KaihenFactory/log.md`、同ディレクトリのノート | 利用者の好み、参考資料、採用・却下・修正、再利用可能な知見と出典。KafstylerのKnowledge Compiler / OKFを利用 |

生成Prefabの命名は `<Character>__ModBase__<Look>.prefab`、`<Character>__Fit__<Outfit>__On__<Look>.prefab`、`<Character>__Avatar__<Outfit>__<Look>.prefab` とする。

## 実行条件

- BOOTH商品ID、Unity GUID・fileID・GlobalObjectId、CAU UploadTarget ID、Blueprint IDで実体を識別し、元アバター→改変用素体→衣装Prefab→衣装適用後Avatar→UploadTarget→Blueprintを実際の入力と出力に結ぶ。
- 元資産と.metaを保持し、派生物を変更する。変更対象のPrefab・.meta・Scene・CAU設定を復元可能にする。同一Unityプロジェクトへの書き込みを直列化する。
- 購入、Blueprint登録・更新先、公開範囲は本人の認可に従い、本人が公式SDKからアップロードする。購入資産・Blueprint ID・認証情報・個人設定は利用者環境内に保持する。
- 実行元の結果と入力ID・更新識別子・出力GUIDから完了済み工程を復元し、残る工程だけ実行する。取得成功かつ差分なしは`noop`、権限不足は`blocked`、実行失敗は`stopped`、処理完了は`done`とする。必須入力の欠損・破損・取得失敗時は原因と再開条件を返し、依存工程を停止する。
- 資産取得、差分判定、互換性判定、定型改変・修復、工程管理、派生資料生成をLLM呼び出し0回で実行する。AIは好みの解釈、改変案の創作、既存手順で解決できない問題を担当する。定期起動はOS・既存実行基盤に委ねる。
- 資産の実体はBOOTHとUnity、実行事実は実行元の結果、好みと知見はVault、データ変換はdbtのSQLを正本とする。資産・進捗の表示と文書は正本から生成する。

## 継承元・公式契約

- avatars2509：[制作工程](https://github.com/KAFKA2306/avatars2509/blob/main/Docs/DRESSUP-AUTOMATION-PLAYBOOK.md)、[改変用素体と衣装適用](https://github.com/KAFKA2306/avatars2509/blob/main/Docs/MODBASE-DRESSUP-GUIDE.md)、[資産・工程のデータ契約](https://github.com/KAFKA2306/avatars2509/blob/main/Docs/STAR-SCHEMA.md)、[アップロード](https://github.com/KAFKA2306/avatars2509/blob/main/Docs/CAU-PROCEDURE.md)。
- [Kafstyler](https://github.com/KAFKA2306/kafstyler/blob/main/AGENTS.md)、[実行契約](https://github.com/KAFKA2306/kafstyler/blob/main/COMMANDS.md)、[canonicalize](https://github.com/KAFKA2306/kafstyler/blob/main/skills/canonicalize/SKILL.md)。
- [dbtモデル構成](https://docs.getdbt.com/best-practices/how-we-structure/1-guide-overview)、[VRChat Creator Guidelines](https://hello.vrchat.com/creator-guidelines)。
