# MISSION

購入済みのBOOTH資産から画像でコーデを選ぶだけで、VRChatで使えるアバターを作れるようにする。資産探索・取り込み・改変・CAUへの引き渡し・履歴整理は自動化し、利用者は組み合わせの選択と公開前の確認に集中できるようにする。所有資産・過去の改変・好みを次のコーデ提案に再利用する。

[Kafstyler](https://github.com/KAFKA2306/kafstyler/blob/main/AGENTS.md)に従い、[avatars2509](https://github.com/KAFKA2306/avatars2509)と同等の改変能力を利用者ごとの資産・環境で再現する。この文書と参照先で全機能を再実装できることを条件とする。

## 完成条件

利用者の操作順と起動手順は [README](README.md) を正本とする。既存プロジェクトまたは初回生成プロジェクトで、商品画像から選んだ複数のコーデをまとめて改変し、本人の確認後にCAUでアップロードできること。改変元Prefab・変更値・名称・Platform・Visibility・新規登録または更新先を指定できること。

完成とは、選択した資産を適用したAvatarがVRChatのAvatarsメニューで利用でき、BOOTHの商品ID、入力・出力Prefab GUID、AvatarUploadSetting、Blueprint ID、指定した全PlatformのUpload成功結果を同じ選択から参照できること。画像付きの手動選択・条件指定・定期提案は同じ実行経路を使う。

## 入力と正本

ローカル処理専用。利用者の資産・購入履歴・設定・選択・画像・ログ・識別子・DB・Vault・認証情報を外部AI、テレメトリ、クラッシュ報告、Git、Issueへ送信しない。本人が利用するBOOTH・VRChatの公式機能、およびローカル情報を送らない公開データ・依存の取得は除く。本人が許可した商品画像表示はBOOTH公式CDNの公開画像URLへのGETに限り認める。購入履歴一覧・ローカル識別子・認証情報・ローカルファイルを送らない。CDNには要求した公開画像のURLが伝わる。

公開ソースcheckoutをBOOTH・Unity・Vaultから分離する。公開範囲の正本は [.gitignore](.gitignore)（既定拒否）。強制解除・利用者データの追跡登録・利用者のUnity checkoutからのpushは禁止する。許可パス内も汎用コード・仕様に限定し、`.meta` は全件除外する。配布用metaは公開ソースだけから生成する。

Git管理外の `config.json` を設定の正本とする。入力は `paths.BOOTH_ROOT` と `paths.UNITY_PROJECT_ROOT` の絶対パス、`workspace`（初期値 `KaihenFactory/default`）、必要時の `booth_library_db` と `unity_editor`。Windowsのconfig未作成時は `%USERPROFILE%/KaihenFactoryData` を作業データの親フォルダとする。BOOTH保存先は本人が指定する。設定が揃えば原子的に保存して同期する。Windowsの新規導入はREADMEの一括入口でGit・mise・MSVCを導入し、`mise run setup` へ渡す。setupだけがUnity Hub・Obsidian・vrc-getの不足分をWinGetで導入してGUIを起動する。Rust・uv等のプロジェクト依存はmiseの自動導入に委譲する。通常起動ではWinGetの再検索・再導入を行わない。起動・互換入口はmise.tomlを正本とする。GUIの初回設定からBOOTH Library Managerと必要Unity版の公式導入案内へ直接遷移できるようにし、検索・設定の手入力を要求しない。ログイン・ライセンス・UAC等の本人操作は代行しない。CLIは不足キーと再開方法を示す。未実装の提案・設定変更・AI機能の設定は、対応する処理を実装するときに定義する。現行はWindows・private・予算0・AI呼出0回。AIを導入する場合はループバックのOpenAI互換HTTP APIのみ、外部リダイレクト不可。

| 入力 | 正本 |
| --- | --- |
| `BOOTH_ROOT` | [BOOTH Library Manager](https://booth.pm/announcements/893)の保存済み商品情報、画像、購入ファイル（配下の `b<数字>/`） |
| `UNITY_PROJECT_ROOT` | Unity・DB・Vaultの共通親フォルダ |

workspaceは2階層の相対識別子。Unityは従来通り親/workspace、DBとVaultは同じ親/workspaceの末尾にそれぞれ `-db`、`-vault` を付けた兄弟ディレクトリとする。旧 `OBSIDIAN_VAULT_ROOT` は参照せずGUI保存時に廃止し、既存Unity・旧Vault・旧DBは移動も削除もしない。新DBとVaultは原本から再生成し、未管理の出力先は保護して停止する。初回syncは空または未作成のUnity作業先に[公式Avatarテンプレート](https://github.com/vrchat-community/template-avatar/tree/c3a3010067148a2cbfe045688330e988c1f18c25)を展開し、直接依存の版を設定する。既存の非空作業先は上書きしない。生成プロジェクトの固定版依存は登録済みVPMリポジトリからvrc-getで復元する。旧形式の直接指定フォルダは変更しない。共通コマンドの `OBSIDIAN_VAULT_PATH` は新Vaultの実パスを参照する。


BOOTHのログイン・購入・DL・ZIP解凍は既存ツールに委譲する（[自動DL拡張](https://booth.pm/ja/items/7858580)・[BOOTH Free Downloader](https://zenn.dev/yuhineru/articles/booth-free-collector-design)は任意）。無料・有料を問わず、公式ManagerがBOOTH_ROOTへ保存・登録した資産を同じ経路で取り込む。無料取得専用のDB・認証・HTTPクライアントを設けず、[公式無料DL履歴](https://accounts.booth.pm/library/free_downloads)と任意の取得ツールへの直接リンクをGUIに置く。取得方法を選ぶ中間メニューは設けない。登録や保存だけから取得価格・購入・対応可否を推測しない。GUIの「BOOTHライブラリを開く」と `mise run booth` は同期や設定に依存せず公式ライブラリを開く。本人が通常の操作または任意のChrome拡張で商品を追加する。Free Downloader v3.0.6の作者説明では公式Managerへ登録するが、配布先・実機互換性は未確認。無料DL履歴は2026年6月15日以降の記録。外部取得ツールのインストール・起動・ダウンロード開始は本人に委譲する。GUI起動中は[notify](https://docs.rs/notify/8.2.0/notify/)でBOOTH保存先を監視し、登録DBとWALのサイズ・更新日時も既存の監視周期で読み取る。変更が3秒以上落ち着いてから既存syncを実行し、実行中に生じた変更も後続同期へ渡す。これはDL成功の証明ではない。初回設定・保存先変更・通常の資産更新は自動同期し、GUIの常設更新ボタンを設けない。同期失敗や監視不能時だけ理由と再同期の入口を表示する。CLIの手動同期は維持する。状態表示は画面上部に集約し、0件の集計や重複した処理説明を表示しない。拡張の導入は[作者の導入手順](https://note.com/emq_vrc/n/ne6870e4adcb1)に委譲し、配置先探索・再配布・認証情報取得・popup.htmlの単独実行は行わない。`b<数字>/` を再帰列挙し、1保存フォルダを `product_key=local:<booth_folder>`、未購入候補を `booth:<product_id>` とする。ファイルは商品内相対パスで識別し、名称・画像・商品IDの取得元を保持する。購入と保存は別の事実とし、商品IDは明示的な根拠で確定する。欠損はNULL、表示名はファイル名等で補う。複数商品同居が判明すれば停止。購入後は確認済み商品IDで候補と保存フォルダを結び重複表示しない。[既存の読み取り実装](https://github.com/KAFKA2306/avatars2509/blob/main/tools/vrc_dressup.py)を参照し、非公開形式は実物から確定する。商品名・ID・カテゴリはBOOTH Library Managerの登録DB（Windowsの既定は `%APPDATA%/pm.booth.library-manager/data.db`、別配置は `config.json` の `booth_library_db`）を読み取り専用で参照する。[既知の登録形式](https://github.com/Harukoto-Project/BLM_importer/blob/be88b5e454ea9a19415dcd72f8c55b225d0813cf/main/services/database.ts)の登録IDと商品IDの結合を使い、購入の有無は推測しない。DBがなければフォルダ名で表示し、取得失敗・形式変更は停止理由を返す。所有状況はBOOTH Library Manager、公開候補は[boothitemmanager](https://boothitemmanager.pages.dev/api/v1/manifest.json)を参照する。

## dbt / DuckDB

PythonはBOOTH・Unityのファイル（.unitypackageのpathname・asset・asset.meta、.meta、YAMLを含む）・manifest・履歴を、C#はEditorでのみ確定できるPrefabの型・継承・入れ子・MonoScript型・GlobalObjectId・変更可能なプロパティを抽出する。products（packagesを含む）、assets、prefabs、CAU設定、requests、results、eventsを取得元・相対パス・識別子・入力SHA-256付きNDJSONとして原子的に出力する。フィールド定義の正本はdbtのstagingとし、未実装のモデルは下記の粒度・必須情報を満たす。欠損はNULL、取得失敗は原因を返す。相対パス・サイズ・mtime・取得可能ならファイルIDで差分判定し、変更分だけハッシュ・抽出する。実行対象の内容は直前に確定する。消失ファイルは現行台帳から除外し履歴を保持する。結合・分類・差分・適用可否・文書生成はdbt SQLに集約する。Pythonは依存資産の記録ハッシュと現行ハッシュを取得し、照合結果はstg_local__eventsで算出する。選択の現行性はstg_local__requestsのis_currentをSQLの共通定義とする。ファイルの安全性・操作直前の入力確認は実行境界に残す。

Unity情報の取得は初回・関連資産/manifest/Editor版の変更時に限る。選択0件でも必要ならスキャンし、未解決情報はEditor終了後にスキャン→dbt再計画→実行する。結果は入力更新識別子に結ぶ。

[dbt公式構成](https://docs.getdbt.com/best-practices/how-we-structure/1-guide-overview)に従い、staging・intermediate・martsを使用し、同じデータは参照で共有する。

| モデル | 1行の粒度と必須情報 |
| --- | --- |
| `mart_products` | product_key。確認済み商品ID、名称、商品種別、購入状況、保存状況、商品画像URL、出典、パッケージ一覧（相対パス・更新識別子・Prefab候補）、件数 |
| `mart_assets` | Unityプロジェクト内の資産GUID。パス、型、依存参照、取得元。購入ファイル内のGUID・パスは商品staging内のパッケージ一覧からproduct_key・相対パス・GUIDをキーに結合する |
| `mart_avatar_prefabs` | VRC Avatar Descriptorを持つPrefab GUID。product_key、確認済み商品ID、PrefabAssetType、継承元GUID、配布元、改変元としての指定 |
| `mart_combinations` | アバターproduct_key・改変元Prefab GUID（未特定ならNULL）× 選択可能なproduct_key・Prefab候補。対応根拠、適用方法、不足依存、適用可否。個々の候補をGUIで組み合わせる |
| `mart_uploads` | 選択ID × 指定Platform。選択ID単位のPrefab生成・CAU登録結果と、Platform単位のBuild・Upload結果をstagingから結合する。入力・出力GUID、入力更新識別子、Blueprint ID、根拠を保持する |
| `mart_issues` | 問題の識別子 × 適用範囲。エラー・クラッシュ・不具合の発生履歴、原因、対処、再発条件、解決根拠、現在の状態を1つのtableに集約する |
| `mart_vault_files` | Vaultの相対pathとUTF-8 content。1行1ファイルのビュー。Markdown本文は物理テーブルに保存しない |

配布元Prefab（購入ファイルGUID）と利用者指定の改変元を区別し、Regular Prefab・Variant・衣装やギミックを含むPrefabを扱う。PrefabAssetType・継承関係と用途を混同しない。商品説明上の候補・根拠付き対応・実際の適用結果を区別する。avatars2509のModifications/records.json・Inventory・CAU結果は読み取り専用の移行元とし、GUIDと履歴を結ぶ。変換経路・各itemの入出力GUID・Profile/config・結果を保持する。

## 組み合わせの選択

[もちふぃった～プロファイル公開一覧](https://github.com/eringiriri/mochifitter_list/blob/18a1a389398b122855059f692bd910cf55e652df/data/profiles.json)を[利用規約](https://mochifitter.eringi.me/terms.html)の個人利用の範囲で固定版・Git blob照合・ローカルキャッシュにより取得する。stg_mochifitter__profilesは無料・BOOTH商品ID確定・順逆方向明記・BOOTH配布先確定の行だけを保持し、mart_productsへ商品IDで結合する。正規表現は公開URLのID抽出にだけ使う。この一覧は配布情報であり、ボーン変換規則や実際のプロファイルではない。GUIでは選択アバターの配布先と順逆方向を表示し、取得失敗は明示する。[公式仕様](https://mochifitter-guide.mochimochiomochi310.workers.dev/)のconfig・avatar_data・posediff・deformation等の実データと衣装元の逆方向・変換先の順方向が揃うまでは変換可能と判定しない。無料取得は既存BOOTH経路、規約・認証・導入は本人の操作に従う。変換の自動実行は未実装。

Rust（[egui / eframe](https://github.com/emilk/egui)）のローカルGUIとし、Unity・Webサーバーを起動しない。[共通デザイン契約](https://github.com/KAFKA2306/kafstyler/blob/main/COMMANDS.md#共通デザインの適用)・[paperトークン](https://github.com/KAFKA2306/design/blob/main/tokens/foundation.tokens.json)を使用する。日本語・キーボード操作、読込中/空/失敗/未確認の表示を備える。初回は保存先、次にアバター、衣装、改変、結果を順に案内する。未選択Prefabの件数を表示し、検索解除と空になった分類からの復帰を用意する。表示名は日本語、データ契約の識別子は維持する。実在の商品画像はBOOTH Library Managerのbooth_items.thumbnail_urlを正本とし、[BOOTH Item Managerのthumbnail](https://github.com/KAFKA2306/boothitemmanager/blob/main/src/boothitemmanager2/api_generator.py)と同じ公開商品画像を使う。商品IDが一致するhttps://booth.pximg.netの画像URLのみを採用し、元の形式を保持する。[egui_extrasのHTTPローダー](https://docs.rs/crate/egui_extras/0.31.1/source/Cargo.toml)で画面内のみ遅延読込・メモリ内再利用する。欠損は名称で表示し、解凍済み画像を商品画像として使わない。商品選択の区分はmart_productsのselection_roleを正本とする。商品IDで[VRCatalogue Open Data](https://huggingface.co/datasets/vrcatalogue/vrcatalogue-open-data)（2026-10-31、CC BY 4.0、revision 11b210d032985195b43ada47d728df3c3d97a21c）のアバター・衣装・髪型情報をローカル照合し、BOOTHカテゴリと現行の成功履歴を併用してdbtで分類する。公開辞書のstagingは商品ID×分類候補を保持し、商品単位の分類はmart_productsで決定する。候補が複数なら辞書だけでは分類を確定しない。公開Parquet4ファイルだけを固定URLから取得し、SHA-256を照合してLibraryの再生成可能なキャッシュに保持する。item_avatar_compatibilityのverified=trueをavatarsのBOOTH商品IDに結び、mart_productsのlisted_avatar_product_idsを公開対応表での商品ページ確認済みの関係として保持する。GUIの「対応衣装のみ」は選択中のアバターの商品IDで絞り込む。実際の適合・適用可否・購入済み・Upload成功の証明には使わない。利用者の商品ID・画像・履歴は送信しない。分類辞書と対応表は依存するファイルごとに取得成否を判定する。分類辞書の取得失敗時はBOOTHカテゴリで分類し、対応表の取得失敗時は対応絞り込みだけを無効にする。それぞれ理由を表示する。辞書は約1.66 MB。商品画像の取得は上記の公開CDNに限定する。分類はavatar/clothing/hair/accessory/item/tool/excluded/unknownとし、補助ツールと対象外を通常の改変候補から外し、要確認を含め商品台帳と別タブに保持する。分類だけで実際の対応や適用可否を確定しない。所有済み・対応・適用可否で絞り込み、複数資産・置換Object・改変元の指定、複製・取消・修正・再開を提供する。

入力は画像付き選択、Color・BlendShapesの数値・Toggles等の構造化指定、参考画像、自然言語の順に優先する。変更可能な項目と範囲は実際のPrefab・Material等から取得する。未指定項目は現状を保持する。自然言語は最後の手段とし、ローカルAIが構造化候補へ変換する。

GUIは最後に成功したcatalog.json・requests・active-attempt.jsonを読み、未取得でも起動する。「追加のみ」は選択保存のみでUnityを起動しない。改変ボタンは同じ保存処理の直後にkaihenを起動する。GUIの改変・再開は `--review` を指定し、改変と同期の成功後に未Upload分があれば対話型Editorを開く。既にEditorが起動中の場合や起動不能時は手動の選択入口を案内する。保存成功後はアバターを保持し、衣装と名称の入力をクリアする。名称は省略可。Prefab候補が一つなら自動選択し、未指定の候補一覧を開く。衣装0件でも改変元Prefabの標準調整・CAU登録を行い、compatibility_source=avatar_only、compatibility_confirmed=false、items=[]で記録する。初回同期時は最新の有効な保存済み選択のアバターについて、現行パッケージとPrefab GUID・SHA-256が一致し、更新日時の同順位がない場合だけdbtが返す候補を復元する。復元は未保存の画面選択だけに作用し、衣装の指定不足は候補一覧を開いて解消する。選択欄から衣装を直接外せる。衣装が未選択のときは、dbtが現行パッケージと一致すると判定したアップロード済みコーデを1クリックで画面へ復元できる。復元は保存・改変・Uploadを開始せず、既存の選択・保存経路を使用する。開始失敗時も保存済みの選択を保持し、既存の再開入口を案内する。requests/results/events・生成Prefab・CAU設定の変更でsyncを起動する。タスク開始時点の更新識別子を保持し、実行中の変更を次の同期に渡す。Upload直後も更新する。syncは抽出・dbt・カタログとVaultの生成・更新に限定し改変・Uploadを起動しない。公開辞書取得とローカル入力抽出は独立した処理として並列実行し、dbt開始前に合流する。固定版の辞書はハッシュ一致で通信せず、旧保存先の同一内容も再利用する。未取得のParquetは並列取得し通信待ちを短縮する。旧解析台帳も現行ファイルの更新識別子が一致するときだけ再利用する。unitypackage内のpathname/metaはgzipの順次読込時に取得し、反復解凍を避ける。新規・変更パッケージの解析中はファイル名を表示する。同一SHA-256のPrefab解析結果はフォルダをまたいで共有するが、各資産の実パスと履歴は保持する。商品抽出は商品単位でNDJSONに渡し、更新判定用キャッシュは必要な識別子とPrefab一覧だけ保持する。原子的なファイル更新は共通処理に集約し、逐次書込と内容一致時の置換省略を維持する。履歴抽出は資産解析および辞書取得と並行し、同時に解凍するパッケージは一つに制限する。商品保存有無の確定後はunitypackage以外のファイル属性を調べない。生成済みcatalog.jsonに入力NDJSON・実装・SQL・依存版・辞書取得状態の指紋とDB更新識別子を保持し、現行入力と公開済みDB・Vaultの所有情報および内容が一致する場合はdbt起動・文書生成を省略する。未取得や変更を成功・差分なしに置き換えない。別キャッシュ台帳は作らない。GUI上部に同期段階・商品件数・生成済みVaultファイル数と実際のDuckDB・Vault出力先を開く入口、両方のパスのコピーを表示する。CLIも出力完了後に実パスを表示する。DuckDBとVaultの出力パスは同期成功時のcatalog.jsonに格納し、GUIの開く・コピー操作は同じ値を使う。設定値から出力先を再計算しない。「Vaultを開く」は[Obsidian公式URI](https://obsidian.md/help/uri)を使う。ローカルのObsidian登録情報は読み取り専用で参照し、実パスが一致するVault IDでindex.mdを開く。未登録または登録情報を読めない場合はchoose-vaultを起動してパスをコピーし、初回登録を案内する。Obsidian設定の直接書換え・Explorerへの代替は行わない。書き込み・所有権保護は[実行契約](#実行契約)と[Vault](#vault)に従う。競合中は前回成功データを保持し、元の操作と引数を再試行する。[DuckDB並行処理契約](https://duckdb.org/docs/stable/connect/concurrency.html)に従いDBアクセスをCLIに集約し、SQLの状態判定をRustで再実装しない。未処理・処理中・Upload待ち・済み・停止理由を表示し、手動確認・issue・resolutionの根拠をeventsに保存できる。

手動選択・AI提案は共通のrequestsに1組み合わせ1JSONとして保存する。現行フィールドは [GUIの保存処理](src/main.rs)・[実行入力](src/kaihenfactory/kaihen.py)・[staging](dbt/models/staging/stg_local__requests.sql) を参照する。

拡張時もorigin（manual / request / scheduled）、decision（proposed / accepted / rejected / cancelled）、platforms（windows / quest / ios）、upload_mode（new / update）、visibility、順序付きitems、参考画像・自由記述を共通入力とする。更新時はCAU設定（パスとavatarName）・確定済みBlueprint IDを指定する。remove_objectsと型付きoverrides（object_ref、property_path、value）のobject_refはtarget_scope（avatarまたはitem位置）、asset_guid、fileID、入れ子インスタンス識別子で構成し、GlobalObjectIdを解決根拠とする。

候補時のみGUID未特定を許し、採用後は入力・適用方法・依存・更新先を一意に特定する。dbtで依存欠損・GUID/パス衝突・未解決Object・同一対象プロパティの異値を判定し、同値操作を統合する。外見の干渉はPreviewで扱う。採用時に内容を固定し、実行中・実行済みの変更は新IDを発行する。supersedes_selection_idで旧選択を未処理から除外し、履歴と確定済みBlueprint IDを保持する。未生成の取消はwriter.lock下でdecision=cancelledの新IDを保存し、旧選択を実行対象から外す。生成済み・部分出力・Upload履歴・中断中の対象には適用しない。変更後の成果に対応する成功根拠のみ使う。選択は原子的に保存する。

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

標準4ツール（LLC・Floor Adjuster・AAO・LAC）は省略せず、継承・入れ子を含む既存設定を優先し、不足時は導入版の公式Prefab・コンポーネント・既定値を使う。足元の自動計算は上流機能で決定できる場合に限る。現行の不足時の追加はLLC Prefab、Floor Adjusterの高さ0の初期マーカー、AAO Trace and Optimize、LAC Texture Compressorの既定コンポーネント。対応版の根拠は[LLC](https://github.com/Azukimochi/LightLimitChangerForMA/tree/c97c7f7c7b28a873ba1b3453e341f124fb73cf39)、[Floor Adjuster](https://github.com/Narazaka/FloorAdjuster/blob/v1.1.2/Editor/Util.cs)、[AAO](https://github.com/anatawa12/AvatarOptimizer/blob/v1.9.20/Runtime/TraceAndOptimize.cs)、[LAC](https://github.com/Limitex/avatar-compressor/blob/v0.9.0/Runtime/Components/TextureCompressor.cs)です。AssetDatabaseと型情報で直接・継承・入れ子参照のMonoScript GUIDをパッケージID・型に結び、条件付き依存をdbtで導出する。VPM resolver・Editorローカライズ等の推移依存はVPMに任せ、生成Avatarの直接依存にしない。

### 資産特定と衣装適用

dbtで選択と資産を結合し、元Prefab・各item・依存閉包・適用方法・出力先を確定する。取り込みは [unitypackage.py](src/kaihenfactory/unitypackage.py) と [avatars2509の既存実装](https://github.com/KAFKA2306/avatars2509/blob/main/tools/vrc_dressup.py) に従う。Assets内の通常ファイルだけを元GUID・meta付きで配置する。導入済みVPM資産を優先し、既存資産はGUID・本体SHA-256・Importer種別が一致し、必要なfileID・型・参照が解決する場合に再利用する（metaのバイト差だけでは拒否しない）。フォルダはGUID・パスで照合する。非VPMの同一GUID/異なる本体、同一パス/異なるGUID、未解決依存は上書きせず停止する。単独importはGUID省略時に候補一覧を返す。スクリプト・未対応形式・選択外の未導入依存は手動導入が必要。I/O異常時の部分出力は保全する。確定した選択・入力ハッシュ・適用方法・依存・出力条件をupload-request.jsonでC#へ渡す。

1. 対応衣装は配布元の設定を保持し、必要時に[Setup Outfit](https://modular-avatar.nadena.dev/docs/distributing-prefabs/for-outfit-creators)・[Merge Armature](https://modular-avatar.nadena.dev/docs/reference/merge-armature)を利用する。設定のないHumanoid衣装は[Modular Avatar 1.18.7のSetup Outfit](https://github.com/bdunderscore/modular-avatar/blob/1.18.7/Editor/SetupOutfit.cs)で骨格を設定し、Merge Armature参照が解決できない場合は停止する。未確認の組み合わせの自動Previewは、配布元設定を変更せず衣装の全ボーンが選択元の骨格へ解決できる場合に限る。骨格対応は見た目の適合を保証しない。
2. 非対応衣装はsource・targetのProfile、方向別config・deformationデータ、導入版の対応条件・実行可能なAPIから変換経路を選ぶ。[既知の制約](https://github.com/KAFKA2306/avatars2509/blob/main/Docs/MOCHIFITTER.md)を参照し、Batchmode対応経路のみ自動化する。それ以外は手動変換または対応衣装へ変更する。商用ツールは導入済み版を使い、任意依存はasmdef等で分離する。実際の変換結果とFit Prefab GUIDを記録し、設定の存在だけでは成功としない。
3. 元PrefabからVariantを生成し、itemsの順に配置する。衣装側のDescriptor・Pipeline Managerは派生側のみ除去・無効化する。対象を一意に解決しOverrideを適用する。共有Material等は選択ID・対象スコープごとにCopy-on-Writeし、対象Rendererのみ参照を変更する。remove_objects指定だけを無効化し、その他は保持する。[Unity CLI](https://docs.unity3d.com/2022.3/Documentation/Manual/EditorCommandLineArguments.html)のBatchmodeを使用し、Editor起動中は保存・終了を求めて未処理を保持する。
4. [Modular Avatar](https://modular-avatar.nadena.dev/)・NDMFの非破壊ビルドを優先する。既存の表情・FX・Menu・Parameters・ギミック、Descriptor、PhysBones、Contacts、Constraints、Visemes、Eye Lookを保全する。Material・Texture・mesh・bones・rootBone・serialized referenceを解決し、TransformとMA設定・BlendshapeSync/Shape Changer・利用者指定に従い、靴・足・体型・骨格比を[Avatar Optimizer](https://github.com/anatawa12/AvatarOptimizer)による最適化前に調整する。FaceEmoはFX・Menu・Parametersの一貫した世代を維持し、重複と同期容量・Menu上限・同名パラメータ型・Write Defaultsの競合を派生側で解消する。
5. 標準4ツールを適用し、派生Prefab・MaterialをAssets/KaihenFactoryのPrefabs・Materialsへ保存する。Avatar Nameを表示名とし、選択ID・出力GUIDを結ぶ。再開は同じ成果を再利用し、出力衝突では既存資産を上書きしない。

[改変フロー](https://github.com/KAFKA2306/avatars2509/blob/main/Docs/DRESSUP-AUTOMATION-PLAYBOOK.md)・[衣装適用](https://github.com/KAFKA2306/avatars2509/blob/main/Docs/MODBASE-DRESSUP-GUIDE.md)・[資産識別](https://github.com/KAFKA2306/avatars2509/blob/main/Docs/STAR-SCHEMA.md)・[VPM依存](https://github.com/KAFKA2306/avatars2509/blob/main/Packages/vpm-manifest.json)を参照する。[DressupAutomation.cs](https://github.com/KAFKA2306/avatars2509/blob/main/Editor/DressupAutomation.cs)・[Phase2Repairs.cs](https://github.com/KAFKA2306/avatars2509/blob/main/Editor/Phase2Repairs.cs)・[既知の不具合](https://github.com/KAFKA2306/avatars2509/blob/main/KnownDefects/known-defects.json)から適用条件付きの処理を再利用する。意図的な空参照・未使用ボーンと欠損を区別し、個別名・固定数値・旧Scene削除・独立検証工程は移植しない。同等機能は上流に委譲し、具体APIは導入版を正本とする。

### Upload

CAUの [AvatarUploadSetting](https://github.com/anatawa12/ContinuousAvatarUploader/blob/master/Editor/AvatarUploadSetting.cs) を `Assets/Uploader/` に登録・更新する。対象DescriptorをGlobalObjectIdとCAUの参照解決で特定し、名称・指定Platform・公開設定を反映する。Blueprint IDを空にするのは新規Variantの初回生成時のみ。更新・再開・別Platformでは確定済みIDを保持し、発行・保存が不明ならContent Managerで照合する。同一設定・出力・Blueprint IDへの競合は直列化する。個別CAU設定を唯一のUpload入力とし、グループを生成しない。既存グループは保全する。`Tools > KaihenFactory > Select pending CAU settings` は最新台帳の未完了行と実際の設定・Prefabを照合して選択する。履歴が新しければ再同期する。対話型Editorの起動時に明示された `KaihenFactory.Batch.OpenReview` も同じ選択処理を使い、通常起動やBatchmodeに自動選択を追加しない。利用者は[CAUの複数選択Inspector](https://github.com/anatawa12/ContinuousAvatarUploader/blob/v0.3.12/Editor/AvatarUploadSettingEditor.cs)から開始し、一時設定を含む実対象と結果不明のUploadを確認して再開する。

描画が必要な操作は対話型Unity Editorで行う。Prefabを新規Instantiateした隔離Previewで正面・斜め・背面・足元、Clipping、BlendShapes、Expressions、Togglesを確認する。SDKのValidations・Auto Fix・Build & TestおよびGesture Managerを利用する。単一出力Prefabに対するNDMF等の非破壊ビルド時変換を基本とする。導入版で単一Prefabから複数PlatformへのUploadが成立しない場合は別選択に分け、同一Avatarの更新は確定済みBlueprint IDを引き継ぐ。必要な変換は導入済みツールへ委譲する。Previewは必要なものだけ `.kaihenfactory/previews/<selection_id>/` に保存し、実際の出力GUID・Platformと対応付ける。

[VRChat Creator Guidelines](https://hello.vrchat.com/creator-guidelines)・[CAUの標準手順](https://github.com/anatawa12/ContinuousAvatarUploader/blob/master/README.ja.md#2-アップロードする)に従い、本人の開始後の連続Build・UploadをCAUへ委譲する。代理Upload・認証情報取得・開始ボタン自動操作は行わない。

Uploadの結果は同一選択・CAU設定・出力GUID/内容識別子・Platform・実行位置に結び、保存済みBlueprint IDと成功/失敗の根拠をeventsへ記録する。CAUの終了通知だけを成功とみなさない。導入版の [UploadOrchestrator](https://github.com/anatawa12/ContinuousAvatarUploader/blob/v0.3.12/Editor/UploadOrchestrator.cs)・[Uploader](https://github.com/anatawa12/ContinuousAvatarUploader/blob/v0.3.12/Editor/Uploader.cs) を参照する。0.3.12ではSDK Builder通知を前提とせず、読み取り専用の開始・終了観測、対象Platform有効、エラー増加なし、同一出力（Blueprint IDの保存以外に変更なし）を成功条件とする。版固有の実装は [Batch.cs](unity/Editor/Batch.cs) を正本とし、内部型の直接参照を避ける。観測不能時はEditor.log・保存済み設定・Content Managerによる本人確認に戻す。根拠不足は未確定。後続失敗で既存成功を消さず、現行成果に対応する成功を使う。[AssetDatabase.GetDependencies](https://docs.unity3d.com/2022.3/Documentation/ScriptReference/AssetDatabase.GetDependencies.html)で得たプロジェクト内参照ファイル・meta・CAU設定・パッケージmanifest・Editor版の内容をUploadイベントに保持し、同期時に照合する。依存の変更、旧記録、外部・未解決依存で現行成果を確認できない場合は過去の成功を保ちつつ要確認とし、一括Uploadの自動選択から除く。Build時のみ生じる依存の追跡は未実装。Blueprint IDはローカル改変処理と `wiki/avatars.md` のみで参照・表示する。[既存運用](https://github.com/KAFKA2306/avatars2509/blob/main/Docs/CAU-PROCEDURE.md)を参照する。

## エラー・クラッシュ・解決

CLI・Editor・利用者のerror / crash / issue / resolution / uploadはeventsに原子的に新規保存する。現行項目は [stg_local__events](dbt/models/staging/stg_local__events.sql) を参照し、schema_version・Unity/SDK/関連パッケージ版・入力更新識別子・適用条件も保持する。全体の問題はselection_id=NULL、原因未確定はNULLとする。解決には対象問題・原因・条件・変更・実際の結果を保持する。Upload成功・発行済みBlueprint IDもeventsを唯一の正本とする。

[mart_issues.sql](dbt/models/marts/mart_issues.sql) は種類・正規化コード/症状・工程・選択・対象GUID/Platformを問題キーとし、原因判明で変更しない。必要な環境差は適用範囲に含め、同一イベント・同一試行の重複を統合する。集約項目はSQLを正本とし、発生回数・時期・原因・対処・再開条件・根拠・状態・関連イベントを保持する。旧[既知の不具合](https://github.com/KAFKA2306/avatars2509/blob/main/KnownDefects/known-defects.json)と改変履歴は出典付きで取り込み、未確認の報告を区別する。

差分処理直前にロック下でactive-attempt.jsonを原子的に保存し、終端結果の永続化後に削除する。次回ロック取得時は終端結果のない試行だけattempt_idから決めたIDでcrashを記録し、原因は根拠がある場合のみ補完する。noopは記録しない。解決はissue_id・occurrence_event_id・対象・入力・工程が一致する実際の成功根拠で確定する。再発すればopenに戻し、過去の解決は後続の再発を閉じない。既知の対処は適用条件が一致する場合に再利用し、コード・SQL・設定へ還元する。

問題一覧はmart_issuesから生成し、頻発する問題と再利用可能な対処を優先する。ログ全文・認証情報・非公開IDを出力せず原本を参照する。

## Vault

Vaultは閲覧専用の生成物とし、全内容を `mart_vault_files` のpath/contentから原子的に出力する。1 Vaultを1 Unityプロジェクトに固定する。`.kaihenfactory-vault.json` に正規化ROOT・生成ファイルと内容ハッシュを保持し、未管理のindex.md/wiki、別プロジェクト、利用者の変更があれば出力前に原因を示して停止する。初回は空Vaultを生成し、空Vaultは再生成できる。

生成ファイルの定義は [mart_vault_files.sql](dbt/models/marts/mart_vault_files.sql) を正本とする。完成時には目次・有意な更新履歴、商品/Prefabの画像、候補と採用履歴・適用可否・費用、完成AvatarとPreview・Upload結果、問題と対処、選択詳細、出典付き知見を閲覧できること。未実装分の出力先はlog.md、wiki/assets.md、wiki/combinations.md、wiki/requests/<selection_id>.md、wiki/knowledge/<topic-slug>.mdとする。

商品画像は確認済みのBOOTH公式CDN URL、実際のPreviewは既存のローカル `file:///` URI・原本へのリンクで参照する。[OKF v0.3](https://github.com/open-knowledge-format/open-knowledge-format/blob/527e81aff55992be21507e97004286789126f88c/SPEC.md)・[Knowledge Compiler](https://github.com/GoogleCloudPlatform/knowledge-compiler/blob/52e0f4bd2a01f2dec55c380d9ed4b42d38ace7fe/README.md)に従いfrontmatter・リンク・pathをdbtで定義する。log.mdは有意な変化のみ反映する。取得失敗時は前回出力を保持し、差分削除は管理対象のみ。.obsidianと利用者ファイルを保全する。

## 実行契約

Unityの `.kaihenfactory/` には requests・results・events・knowledge・previews・checkpoints を保持する。Unityの兄弟DBディレクトリにsources・kaihen.duckdb・dbt target/logs・公開辞書を置く。DBの所有元は .kaihenfactory-db.json に保持する。Unity内の `Library/KaihenFactory/` には互換実行契約としてcatalog.json・upload-request.json・active-attempt.json・batch-result.json・unity.log・埋込パッケージ台帳を保持する。DB・Vault・catalog.jsonは再生成可能な派生物とする。catalog.jsonはGUIとCAUが必要とする項目だけを出力し、全項目の閲覧と分析はDuckDBを使う。派生資産・CAU設定は `Assets/KaihenFactory/`・`Assets/Uploader/` に保持する。

[mise.toml](mise.toml)を共通実行入口とし、Rust依存は [Cargo.toml](Cargo.toml)、Unity依存は [unity/package.json](unity/package.json)、SQLモデルと接続は [dbt/](dbt/) を正本とする。Pythonの環境・実行はuvに委譲する。miseの環境でPYTHONUTF8=1・PYTHONIOENCODING=utf-8を指定し、Rustのログ末尾取得はUTF-8文字境界からデコードする。`kaihen` は変更取得→dbt→未完了改変→結果取得→Vaultの順に進める。実行開始時の選択・入力更新識別子を固定し、追加分は次回に回す。必要なスキャン・型解決・生成を可能な限り同じBatchmodeで実行する。未完了だけ再開し、Upload結果の取込みのみでも実行できる。

`propose` は設定された予算・探索範囲・頻度に従い、所有済み未適用・対応確定・予算内購入候補をSQLで順位付けする（適用可否・選択履歴・追加費用・未使用資産、同条件はproduct_key順、like数は補助）。boothitemmanagerのmanifest契約に従い対応時は変更shardのみ取得する。正規化ハッシュと履歴で重複を除き、却下後は条件・資産・好みの変化時のみ再提案する。requestsへproposedとして保存しGUI・Vaultへ反映する。既存OS/定期実行基盤で起動し、未解決問題の再開条件・解決イベントも差分に含める。

同一Unityプロジェクト・DuckDB・対応するVaultの書き込みはwriter.lockのOSロックで直列化する。 改変失敗は入力確認・依存準備・資産取込・Unity Batchmode・成果確定の実行段階、例外または終了コード、得られたUnityログの具体的なエラーと実パスを既存eventsと画面に残す。vrc-get等の失敗をUnity失敗と呼ばず、原因未取得の場合は推測しない。終了契約は共通規約（競合blocked=75、noop/done=0、stopped=非0）に従い、独立選択は継続し失敗を優先する。改変失敗後もカタログとVaultを正常更新できた場合は終了2とする。GUIは終了0または2とCLIの同期完了通知（KAIHEN_SYNC_COMPLETE）が揃った場合だけ新規操作を受け付け、停止理由を再読込する。実行基盤の終了コードだけで同期成功と判断しない。Pythonだけがresultsを更新し、Unity BatchmodeはLibraryへ試行ID・入力ハッシュ・生成済みPrefabとCAU設定および各metaの内容ハッシュを含む結果を返し、対話型Editorはeventsを書く。中断後は同じ試行・入力・出力の一致を根拠に保存済み成果を採用する。現行結果項目は [stg_local__results](dbt/models/staging/stg_local__results.sql) と実行処理を参照し、入力更新識別子・問題参照も保持する。CAU登録はUpload待ち、全指定Platformの成功根拠で完了とする。変更前の資産・meta・存在有無・操作対象をcheckpointsに退避し、異常終了時は実体と結果を照合して不完全な操作だけ復元する。利用者の後続変更があれば停止し、完了後は不要な退避物を削除する。履歴と発行済みIDは保全する。

通常の資産取得・差分・選択・対象特定・定型改変・修復・Vault生成はLLM呼び出し0回。ローカルAIは参考画像・自由記述の解釈、自律提案、定型処理で解けない問題に限って使う。知見は出典・適用条件とともに原本に保持し、同じ問題を定型処理へ還元する。

### 保守操作

通常の操作はREADMEとGUIを入口とし、保守用コマンドと引数の正本は [mise.toml](mise.toml) と実装とする。下記はGUIで解決できない場合に使用する。UnityやKaihenFactoryの書き込みが競合しない状態で実行する。

BOOTHライブラリを開く：

```powershell
mise run booth
```

保存済みの改変を実行して確認用Unityを開く（Unityを閉じて実行）：

```powershell
mise run kaihen -- --review
```

導入済みのUnity拡張を更新する（Unityを閉じて実行）：

```powershell
mise run install
```

未生成の選択を取り消す（SELECTION_IDは実際の選択ID）：

```powershell
mise run cancel -- SELECTION_ID
```

パッケージ内のPrefab候補を一覧表示する（実際のBOOTH保存先からの相対パスを指定）：

```powershell
mise run import -- "b123/example.unitypackage"
```

指定Prefabと依存だけを取り込む（PREFAB_GUIDは実際のGUID、Unityを閉じて実行）：

```powershell
mise run import -- "b123/example.unitypackage" PREFAB_GUID
```

既存の `select` は通常起動、`sync` と `vault` は正規タスク `dbt` の互換別名。GUIの自動同期も `dbt` を呼ぶ。Unity Hub標準配置以外はローカルconfig.jsonのunity_editorに実行ファイルの絶対パスを指定する。MSVCの導入・再起動の問題は[Microsoftの導入案内](https://learn.microsoft.com/ja-jp/cpp/overview/acquire-msvc?view=msvc-170)を参照する。

### 現行実装の境界

対応衣装を使うWindows向け新規非公開アバターについて、Prefab Variant、CAU設定と未完了分の一括選択、アップロード結果の記録を実装している。自動記録はCAU 0.3.12のみ。選択外パッケージの依存自動探索、非対応衣装の変換、靴に合わせた足元高さの自動決定、既存アバター更新、他Platform、他CAU版での自動記録、コーデ提案、VPM配布は未実装。日本語フォントは端末のメイリオ・游ゴシック等を使用し、同梱しない。Unityでの一連の実動作とWindowsのクリーンインストールは未確認。

現行のVault出力と状態の定義は [mart_vault_files.sql](dbt/models/marts/mart_vault_files.sql) と [mart_uploads.sql](dbt/models/marts/mart_uploads.sql) を参照する。

導入と実行の根拠：[miseタスクと自動導入](https://mise.jdx.dev/tasks/running-tasks.html)、[WinGet](https://learn.microsoft.com/ja-jp/windows/package-manager/winget/install)、[mise](https://mise.jdx.dev/installing-mise.html)、[RustのWindows要件](https://rust-lang.org/install)、[vrc-get](https://github.com/vrc-get/vrc-get)。

## 原典

- [Kafstyler共通規約](https://github.com/KAFKA2306/kafstyler/blob/main/AGENTS.md)、[実行契約](https://github.com/KAFKA2306/kafstyler/blob/main/COMMANDS.md)
- [VRChat Avatars](https://creators.vrchat.com/avatars/)、[Creating Your First Avatar](https://creators.vrchat.com/avatars/creating-your-first-avatar/)、[Avatar Quality Guidelines](https://creators.vrchat.com/avatars/avatar-quality-guidelines/)、[Expressions Menu and Controls](https://creators.vrchat.com/avatars/expression-menu-and-controls/)、[Creator Guidelines](https://hello.vrchat.com/creator-guidelines)
- Unity：[Prefab Variants](https://docs.unity3d.com/2022.3/Documentation/Manual/PrefabVariants.html)、[PrefabUtility](https://docs.unity3d.com/2022.3/Documentation/ScriptReference/PrefabUtility.html)、[AssetDatabase](https://docs.unity3d.com/2022.3/Documentation/ScriptReference/AssetDatabase.html)
- [VRChat Library Assist](https://booth.pm/ja/items/7515507)、[SanText](https://booth.pm/ja/items/8480596)：既存機能との重複を避けるための参照。
