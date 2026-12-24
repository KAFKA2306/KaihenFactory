# MISSION

利用者が衣装と出会い、自分のアバターに2クリックで着せて完成した姿を楽しみ、見せたくなり、VRChatで使い、その経験から次の着せ替えへ進む一連の体験を実現する。オーナーと利用者が実物を通して理解を深め、自分で選び、形にできることを増やす。

Unityもプログラミングも知らない18歳の利用者が、BOOTHで購入してからVRChatで改変したアバターを使用するまで、口頭説明・コマンド入力・設定手動編集なしで完遂できる販売品質の製品を提供する。利用者はGUID・パッケージ構成・変換設定・開発ツールを扱わず、GUI上の選択と外観確認に集中する。既存の改変ツールに処理を委譲し、[avatars2509](https://github.com/KAFKA2306/avatars2509)と同等の改変能力を各利用者の環境で提供する。

## 販売品質の完成条件

- **コマンド入力0・開発環境0・設定手動編集0**: 初回導入、環境診断、同期、改変、4アングル外観確認、VRChat SDKを開くまでをGUI操作だけで完結させ、PowerShell等のコマンド入力、`git`・`mise`・`uv`・`cargo`・`dbt`等の開発環境構築、`config.json`やスクリプト・VPM設定の手動編集を利用者に要求しない。開発・ビルド・保守用のCLI/mise入口は販売製品体験から完全に分離する。
- **口頭説明なしで迷わない体験**: 不足環境（BOOTH Library Manager・Unity 2022.3.22f1・Build Support・vrc-get・任意高速化ツール）の案内から、アバター・衣装選択、変換経路決定、外観確認、VRChatローカル試着・Upload手順までを固定位置の日本語UIと明確な状態表示で導く。
- **初回導入・既存環境と探索**: 購入済み資産と無料の取得候補を画像から探せる。資産追加・更新・消失が通常の同期に反映される。
- **自由な組み合わせと保全**: アバター単体、対応衣装、変換衣装、髪、小物、ギミックを自由に組み合わせ、改変元・色・BlendShape・Toggle・除去・親付け・足元・名前・Platformを指定できる。アイテムごとに通常適用か変換かを決める。未指定の外観・機能は保つ。
- **通常操作0トークン・追加費用0**: 同期、依存解決、SQLモデル実行、Vault生成、所持済み未使用コーデの提案（画像・根拠・費用付き）、4アングル外観・フィットQA、組合せルール適用はすべて0トークンで決定的に実行する。過去の選択・採否・修正を再利用し、手動選択・条件指定・定期提案は同じ入力と実行経路を使う。
- **非破壊の保存・再編集・取消**: コーデを保存・修正・複製・取消・一括改変・再開できる。生成後にUploadを見送っても元資産・履歴を失わない。元資産を編集せず、改変したPrefabの外観と足元を確認できる。
- **本人認証・購入・Uploadの尊重**: BOOTHの購入・認証・DL・解凍は公式[BOOTH Library Manager](https://booth.pm/announcements/893)、Unityライセンス認証はUnity Hub、VRChatログイン・試着・アバターの送信（Build & Publish）・公開設定変更は本人が公式画面で直接行い、代理実行や権限迂回をしない。完成とはVRChatのAvatarsメニューから利用でき、同じ選択から商品、入出力Prefab、Blueprint ID、全指定Platformの成功をたどれること。
- **失敗時の自己説明と局所停止**: 実行不能な場合は原因、不足資産、取得・再開方法をまとめて示す。条件が変わらない失敗を自動再試行せず、独立したコーデは処理を続ける。公開知見を既存の対応情報・障害・対処に関連付け、未実証の情報を成功と扱わない。
- **開発環境と販売環境の完全分離**: 開発用ツール（`dbt-core` ビルド時コンパイラ、`pytest`、`cargo`、`vrchat.blackstartx.gesture-manager` 等）とローカル開発環境情報（購入履歴・ローカルパス・`config.json`・`avtr_`/`usr_` ID）を公開ソースおよび販売配布物から完全に切り離す。

開発は[Kafstyler](https://github.com/KAFKA2306/kafstyler/blob/main/AGENTS.md)に従う。未完了の開発作業は[Issues](https://github.com/KAFKA2306/KaihenFactory/issues)、現行機能と利用手順は[README](README.md)を正本とする。実装・カタログ同期・Prefab生成・外観確認・Upload成功を区別し、実行していない成果を完了としない。

## 販売可否の判定

販売の判定単位はコミットではなく、配布パッケージのSHA-256。CIで作った一つの署名済み候補を検証し、合格した同一バイト列だけを販売する。ビルド成功、送信準備完了、ローカル試着、本人によるアップロード、VRChat内の着用は別の状態とし、手前の成功で後続を代用しない。

1. **配布物を作る。** 単一のGitHub Actionsでテスト、固定依存のビルド、コンパイル済みdbt SQLの一致検査、ライセンス集計・SBOM、署名検証、SHA-256、配布パッケージ生成を行う。本体の利用許諾と同梱依存ごとの再配布条件・通知義務を確定する。確認できないものは同梱しない。署名鍵・購入資産・認証・開発端末の設定を候補に含めない。
2. **購入者の入口から壊して確かめる。** 開発ツールのないWindows 11の標準ユーザーで、GUIのみで初回導入、同期、通常衣装、変換衣装、混在コーデ、各種改変、更新、途中中断からの再開、アンインストールを通す。日本語や空白を含む保存先でも確認する。バイナリと利用者データを分け、更新・再導入・アンインストール前後で購入資産・改変履歴が保全されることを照合する。mise・Git・Cargo・uv・MSVC・Pythonがないことを前提に実行し、通常処理はAIを起動しない。Rust組込DuckDBとdbtの結果が同じ入力で一致するまでは旧経路を廃止しない。
3. **初見で着用まで通す。** Unityもプログラミングも知らない利用者が、BOOTH配布物から始め、口頭説明・コマンド・設定手動編集なしで実際に着用する。認証・購入・公開選択・アップロードは本人が公式画面で行う。候補版・ハッシュ・対応プラットフォーム・所要時間・迷った画面・人の介入・着用結果を記録する。どの対応経路も未検証なら合格に数えない。
4. **同じ実物で案内する。** 合格版の実画面と改変結果のみを商品画像・動画・README・BOOTH案内に使う。操作ごとに押す場所、次に出る画面、止まったときの復旧とサポート範囲を示す。利用規約・第三者の権利表記・購入者データの扱いを整え、検証を通す前に販売を開始しない。

比較は同機能・同入力で行い、手順や実装の削減と引き換えに、メモリ・配布サイズ・通信・処理時間・保守負担の悪化を押し付けない。数値は実測し、置き換え前後の利用入口と失敗時の復旧を確かめてから不要物を廃止する。

## 入力と正本

購入資産・利用者の編集・設定・履歴・識別子を保全する。ローカル情報（画像・ログ・DB・Vault・認証情報を含む）を外部AI、テレメトリ、公開Git・Issueへ送らない。公式BOOTH・VRChatの本人操作、ローカル情報を送らない公開辞書・依存取得、本人が許可したBOOTH公式CDNの公開画像GETのみ例外とする。公開ソースと利用環境を分離し、[.gitignore](.gitignore)の既定拒否を維持する。

| 正本 | 責務 |
| --- | --- |
| [README](README.md) / [mise.toml](mise.toml) | 導入・利用・開発/保守入口 |
| ローカルconfig.json | GUI経由で保持する保存先・workspace・環境設定 |
| [BOOTH Library Manager](https://booth.pm/announcements/893) | 購入・保存・登録情報 |
| [GUI](src/main.rs) + 組込DuckDB実行基盤 | 利用者入力・表示・コンパイル済みdbt SQL実行 |
| [CLI](src/kaihenfactory/kaihen.py) / [資産取込](src/kaihenfactory/unitypackage.py) | 取得・抽出・Unity実行オーケストレーション・資産保全 |
| [dbt](dbt/)（SQL正本）＋コンパイル済みパイプライン | 結合・分類・適用可否・状態・表示データ・Vault定義 |
| [Unity拡張](unity/) / [VPM依存](unity/package.json) | Editor上の処理・必須コア/条件付きVPM契約 |
| ローカルrequests・results・events・knowledge | 選択・実行結果・障害・出典付き知見 |

BOOTHの認証・購入・DL・解凍は既存ツールに任せ、無料・有料を同じ取り込み経路で扱う。登録DBは[形式](https://github.com/Harukoto-Project/BLM_importer/blob/be88b5e454ea9a19415dcd72f8c55b225d0813cf/main/services/database.ts)に従って読み取り専用とする。商品IDの確認なしにローカル資産と公開候補を統合しない。購入と保存は別の事実とする。

Unity・DB・Vaultは同じworkspaceに属する兄弟ディレクトリとし、未管理の出力先・別プロジェクト・本人の変更を上書きしない。空のUnityプロジェクトは[公式テンプレート](https://github.com/vrchat-community/template-avatar)から生成する。既存環境を不用意に再導入せず、認証・ライセンス・UACは本人が操作する。

## dbt / DuckDB

資産抽出は購入ファイル・Unity資産・manifest・履歴を構造化し、C#はEditorでしか確定しないPrefabの型・継承・入れ子・参照・編集可能な項目を取得する。入力の出典・相対パス・識別子・内容を結び、欠損はNULL、取得失敗は明示する。

データの粒度は商品、資産GUID、Prefab、商品間の対応根拠、アイテムごとの適用経路、選択と結果、選択×Platform、問題と適用範囲を区別する。商品説明上の対応・実物Prefabの適合・変換成功・Upload成功を混同しない。配布元Prefab・改変元・派生Prefabを区別する。過去のavatars2509の資産・改変・CAU履歴は読み取り専用の移行元とする。

[dbt公式構成](https://docs.getdbt.com/best-practices/how-we-structure/1-guide-overview)に従い、結合・分類・差分・適用可否・集計・Vault生成をSQLに集約する。GUIとVaultは同じ結果を読む。フィールド・状態・モデルの定義は[stagingとmarts](dbt/models/)を正本とし、別言語側に同じ判定を重複実装しない。実行時は[dbt](dbt/)から決定的にコンパイルされたSQLとDAG順をRust組込のDuckDB (`duckdb-rs`) で実行し、利用者端末に `dbt-core` / `dbt-duckdb` を要求しない。実行直前の入力・権限・ファイル安全性は実行境界で確定する。

## 組み合わせの選択

- 商品画像は商品IDと一致するBOOTH公式CDN、Prefab画像は配布元の画像または実物から取得する。画像がなければ明示し、生成画像を実物と称さない。
- [VRCatalogue Open Data](https://huggingface.co/datasets/vrcatalogue/vrcatalogue-open-data)（CC BY 4.0）、[boothitemmanager](https://boothitemmanager.pages.dev/api/v1/manifest.json)、[MochiFitter公開一覧](https://github.com/eringiriri/mochifitter_list)は公開候補の根拠。固定版・内容・出典を保持し、取得失敗と対応なしを区別する。商品ページの確認はPrefab適合の証明ではない。
- 手動確認は実行許可であり、適合の実証とは区別する。改変の採用時に入力・適用方法・依存・更新先を一意に確定する。実物から編集可能な対象と値の範囲を取得する。対象はアバターまたはアイテム、資産GUID・fileID・入れ子インスタンスで識別し、GlobalObjectIdを根拠とする。同名だけで決めない。
- requestsを唯一の改変入力にする。採用後の修正は新しい選択として履歴を結び、旧選択を実行対象から外す。過去のコーデはアイテム・変換経路・改変値を一体で復元し、無関係な入力を残さない。取消と生成済み資産の削除は別の操作とする。
- 日本語・キーボード操作と[共通デザイン契約](https://github.com/KAFKA2306/kafstyler/blob/main/COMMANDS.md#共通デザインの適用)に従う。操作の位置を固定し、使えない理由を示す。読込中・空・失敗・未確認を区別する。

## Unityでの改変

[vrc-get](https://github.com/vrc-get/vrc-get)と公式SDK対応Unity版を使う。管理対象のVPM依存は[導入契約](unity/package.json)に合わせ、通常時に必須なコアパッケージ（Modular Avatar・FaceEmo等）と、利用条件（Quest/iOS出力・VRCFury利用）を満たす時だけ追加する条件付きパッケージを分離し、推移依存はVPMに任せる。開発PlayMode確認専用の `vrchat.blackstartx.gesture-manager` は販売・実行時VPM依存から除外する。Unity拡張は[unity/](unity/)からEmbedded packageへ一方向反映し、配布用metaは決定的に生成する。管理外の環境・利用者の変更を上書きしない。

### 既存機能の利用

| 工程 | 委譲先 | 導入区分 |
| --- | --- | --- |
| 基盤・対応衣装・表情 | [VRChat SDK](https://creators.vrchat.com/avatars/)・[NDMF](https://github.com/bdunderscore/ndmf)・[Modular Avatar](https://modular-avatar.nadena.dev/docs/reference)・[FaceEmo](https://suzuryg.github.io/face-emo/)・[lilToon](https://github.com/lilxyzw/lilToon) | 必須コア |
| 標準4ツール | [Light Limit Changer](https://azukimochi.github.io/LLC-Docs/docs/v1/tutorial/howtouse-basic/)・[Floor Adjuster](https://github.com/Narazaka/FloorAdjuster)・[AAO](https://vpm.anatawa12.com/avatar-optimizer/ja/docs/reference/trace-and-optimize/)・[LAC](https://lac.limitex.dev/ja/docs/components/texture-compressor/) | 必須コア |
| Upload | [VRChat SDK](https://creators.vrchat.com/avatars/) のBuilder（本人が操作） | 必須コア |
| 非対応衣装 | [MochiFitter](https://mochifitter-guide.mochimochiomochi310.workers.dev/)・適用条件を満たすRetargetOutfit | 利用者所持時 |
| 条件付き拡張 | [VRCFury](https://vrcfury.com/components/)・[VRCQuestTools](https://github.com/kurotu/VRCQuestTools) | 必要時のみ追加 |

標準4ツール（LLC・Floor Adjuster・AAO・LAC）は既存設定を優先して適用する。Modular Avatarは必須コアとして常に導入し、衣装には著者提供のMA設定を保持しつつ、設定が無い・不十分な場合もSetup OutfitとMerge Armatureを自動適用する（VRCFury設定済みの衣装はその設定を保持する）。FaceEmoは`jp.suzuryg.face-emo` 1.7.0を必須コアとして常に導入し、既存のFaceEmo設定を壊さずに、未設定のアバターにもランチャー・コンポーネント・メニュー（表情メニューとFX）を初期設定する。条件付き拡張は該当コンポーネントまたはQuest/iOSビルド指定がある場合にのみ追加し、重複処理や上流実装の再発明を避ける。

### 資産特定と衣装適用

必要な依存閉包だけを取り込み、GUID・fileID・Importer・パスと内容の整合を保つ。導入済みVPM資産を優先し、同一資産は再利用する。GUID/パス衝突・未解決の必須スクリプト・対象Objectの曖昧さは停止する。非必須参照・既知の上流Controller由来の例外は根拠付き警告とし、参照先を捏造しない。配布元資産と利用者の編集を上書きせず、不足資産・参照元・候補・再開条件を表示する。

対応衣装には配布元設定と[Setup Outfit・Merge Armature](https://modular-avatar.nadena.dev/docs/reference/merge-armature)を使い、著者提供のMA設定が無い・Merge Armatureが未適用または不十分な衣装にもSetup OutfitとMerge Armatureを自動適用する。異なるキャラクター向けの衣装だけ、元→Template→先の方向別Profile、実際のconfig/deformation、導入版に基づき一意の変換経路を決める。曖昧一致・先頭候補・Profileの存在だけで成功としない。変換できない場合は不足条件または手動経路を案内する。各アイテムの変換結果と出力Prefabを保存する。

[Prefab Variant](https://docs.unity3d.com/2022.3/Documentation/Manual/PrefabVariants.html)で元資産を保全し、色は共有Materialを直接書き換えずCopy-on-Writeする。骨格・スケール・足元・BlendShapeは最適化前に調整する。旧衣装の残存、左右骨の誤対応、表情・FX・Menu・Parametersの重複、PhysBones・Contacts・Constraints・Visemes・Eye Lookの破損、意図的な空参照と欠損の混同を避ける。外観は実物の正面・斜め・背面・足元、干渉・表情・切替を確認する。

過去の実害と条件付き対処は[既知の障害](https://github.com/KAFKA2306/avatars2509/blob/main/KnownDefects/known-defects.json)、[改変手順](https://github.com/KAFKA2306/avatars2509/blob/main/Docs/DRESSUP-AUTOMATION-PLAYBOOK.md)、[素体の落とし穴](https://github.com/KAFKA2306/avatars2509/blob/main/Docs/MODBASE-DRESSUP-GUIDE.md)、[MochiFitterの制約](https://github.com/KAFKA2306/avatars2509/blob/main/Docs/MOCHIFITTER.md)を参照する。個別名・固定値・旧検証工程をそのまま移植しない。

### Upload

送信は本人がVRChat SDKの公式画面で行う。[VRChat Creator Guidelines](https://hello.vrchat.com/creator-guidelines)（2026-10-06版）のAPI Usage / Botsは、利用者に代わってアバター等をアップロードするソフトウェア・スクリプトを、サーバー型・クライアント型を問わず作成・使用しないよう定める。KaihenFactoryは送信する呼び出し、連続アップロードツール、送信ボタンの自動操作、予約・自動送信を持たない。

KaihenFactoryが行うのは準備と照合まで。選んだ出力Prefabを専用Scene `Assets/KaihenFactory/Review/KaihenFactory-Upload.unity` に配置し、VRChat SDK Control Panelを開き、アバター名をクリップボードへ写す。新規登録では派生側のBlueprint IDを空にし、既存更新・再開・別Platformでは確定済みIDを保つ。既存更新先は本人の所有と過去の成功根拠を確認し、同じBlueprintへの競合を停止する。既存の公開状態と元Prefabは保全する。

本人がUnity/SDKで外観・対象・公開状態を確認して「Build & Publish」を押す。代理Upload、認証情報取得、開始ボタンの自動操作を行わない。複数Platformの一部が完了したアバターは選択対象から除き、本人が未完了分を確認する。結果不明ならContent Managerを確認する。

送信準備完了はUpload待ちである。本人がSDKとContent Managerで成功を確認した後、`Tools > KaihenFactory > Record confirmed current platform upload` で記録し、選択・出力・Platform・Blueprint ID・対応する依存の内容を根拠にする。依存や成果が変われば旧成功を現行成功に流用しない。過去の成功は消さない。[Batch.cs](unity/Editor/Batch.cs)を正本とし、確認できない成功は記録しない。

## エラー・クラッシュ・解決

ローカルeventsを発生・原因・対処・再開条件・成功根拠の正本とする。原因不明は不明のまま残し、同じ問題・試行の重複を除く。実際の成功または取消に対応する根拠で解決し、再発時は現在の問題として扱う。取得した公開知見は出典・版・適用条件付きの対処候補であり、実行結果を置き換えない。

中断時は既存の試行・結果・変更前後の資産を照合して再開し、不完全な処理だけを復元する。本人の後続変更や不明な出力は保全する。独立した検証工程、状態台帳、常駐処理を増やさない。

## Vault

Vault・DuckDB・カタログは再生成可能な派生物。人はGUIとObsidianから資産、候補、改変・Upload結果、問題と対処、知見を閲覧する。Vaultの定義は[生成SQL](dbt/models/marts/mart_vault_files.sql)と[OKF v0.3](https://github.com/open-knowledge-format/open-knowledge-format/blob/527e81aff55992be21507e97004286789126f88c/SPEC.md)を正本とする。[Knowledge Compiler](https://github.com/GoogleCloudPlatform/knowledge-compiler)の原則に従い、管理対象だけ更新・削除し、.obsidianと本人のファイルを保持する。取得失敗時は前回の正常な出力を保全する。

## 実行契約

通常利用の入口は単体GUIアプリとし、内部でUnityは必要な時だけBatchmodeまたは対話Editorを起動する。開発・保守操作は[mise.toml](mise.toml)と`uv`で実行する。Unity・DB・Vaultへの書き込みは同一workspaceで直列化する。同期は取得・SQL実行・表示更新とUnity準備だけを行い、改変・Uploadを開始しない。通常改変は確定入力→必要な依存→生成→記録→外観確認・VRChat SDKへの引き渡しへ進む。

変更通知・差分・入力の同一性に基づき必要なものだけ取得・処理・生成する。不要な全件走査・再展開・通信・再計算・キャッシュ・常駐をなくす。GUIは最後の正常なカタログで起動でき、未取得を正常な空として扱わない。異常は原因を返し、失敗した範囲だけ停止する。

定型処理は0トークン・追加費用0。AIが必要な自由記述・参考画像・定型処理で解けない問題はローカルOpenAI互換API（ループバックのみ、外部リダイレクト禁止）に限定する。人間の購入・認証・公開・Upload権限を越えない。

### 保守操作

[READMEの利用手順](README.md)と[mise.toml](mise.toml)に従う。操作・タスクを重複定義しない。

### 現行実装の境界

[READMEの現在の対応範囲](README.md#現在の対応範囲)と[Issues](https://github.com/KAFKA2306/KaihenFactory/issues)を参照する。MISSIONは完成像と維持すべき契約を定めるものであり、未実装機能を実装済みとはしない。
