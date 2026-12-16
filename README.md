# KaihenFactory

![KaihenFactory：Unityを開かずにコーデを選び、まとめて改変する](docs/key-visual.webp)

**Unityを開かずに、次のコーデを選ぶ。**

BOOTHの商品画像から衣装や髪型を選び、まとめて改変できます。購入資産と改変履歴は端末内に保存します。

**最初は、持っているアバターと対応衣装を1着ずつ選び、「4アングル試着を作成」を押します。** 画像を確認したあと、[VRChatで自分だけ試着](#自分だけで試着する)できます。試着にアップロード権限は不要です。

**現在の配布は開発版です。** 開発ツールなしで使えるBOOTH販売版はまだありません。以下は開発版の手順です。[販売前に通す検証](MISSION.md#販売可否の判定)と開発環境の手順は別に管理しています。

[導入済みの方は起動へ](#2-起動する)

## 1. 開発版の初回導入（Windows 11）

PowerShellを開き、以下をまとめてコピーして実行します。必要なツールを導入し、KaihenFactoryを起動します。利用規約・UAC・miseの信頼確認が表示された場合は内容を確認してください。

```powershell
& {
    $ErrorActionPreference = 'Stop'
    function Install-Package($id, $extra = @()) {
        winget list --id $id --exact --source winget --accept-source-agreements --disable-interactivity | Out-Null
        if ($LASTEXITCODE -eq 0 -and $extra.Count -eq 0) { return }
        winget install --id $id --exact --source winget --accept-source-agreements --accept-package-agreements --no-upgrade @extra
        if ($LASTEXITCODE -ne 0) { throw "Install failed: $id ($LASTEXITCODE)" }
    }
    if (-not (Get-Command winget -ErrorAction SilentlyContinue)) {
        throw 'Microsoft App Installer (WinGet) is required: https://aka.ms/getwinget'
    }
    Install-Package 'Git.Git'
    Install-Package 'jdx.mise'
    $vswhere = "${env:ProgramFiles(x86)}\Microsoft Visual Studio\Installer\vswhere.exe"
    $msvc = if (Test-Path -LiteralPath $vswhere) {
        & $vswhere -latest -products '*' -requires Microsoft.VisualStudio.Component.VC.Tools.x86.x64 -property installationPath
    }
    if (-not $msvc) {
        Install-Package 'Microsoft.VisualStudio.2022.BuildTools' @(
            '--override', '--passive --wait --norestart --add Microsoft.VisualStudio.Workload.VCTools --includeRecommended'
        )
    }
    $env:Path = @(
        $env:Path
        [Environment]::GetEnvironmentVariable('Path', 'Machine')
        [Environment]::GetEnvironmentVariable('Path', 'User')
        "$env:LOCALAPPDATA\Microsoft\WinGet\Links"
    ) -join ';'
    $repo = 'https://github.com/KAFKA2306/KaihenFactory.git'
    $src = Join-Path $env:USERPROFILE 'KaihenFactory'
    if (-not (Test-Path -LiteralPath $src)) {
        git clone $repo $src
        if ($LASTEXITCODE -ne 0) { throw 'Clone failed' }
    } else {
        $origin = git -C $src remote get-url origin
        if ($LASTEXITCODE -ne 0 -or $origin -ne $repo) {
            throw 'Existing folder is not the expected KaihenFactory checkout'
        }
    }
    Set-Location -LiteralPath $src
    mise run setup
}
```

初回だけ、次の準備を行います。

- [BOOTH Library Manager](https://booth.pm/announcements/893)を導入し、ログインして保存先を設定します。
- [Unity 2022.3.22f1](https://unity.com/releases/editor/whats-new/2022.3.22f1)をUnity Hubから導入し、ライセンスを有効にします。 Quest用のアバターを作るなら `Android Build Support`、iOS用なら `iOS Build Support` を同じUnity版に追加します。[VRChat公式のUnity導入手順](https://creators.vrchat.com/sdk/upgrade/current-unity-version/)を参照してください。
- VPM依存は[unity/package.json](unity/package.json)を正本とし、管理対象のUnityプロジェクトで[vrc-get](https://github.com/vrc-get/vrc-get#commands)により指定版へ揃えます。Unityを閉じて起動してください。管理外のプロジェクトはVPMで準備してください。

GUIでBOOTH Library Managerの保存先を指定すると自動同期します。作業データの親フォルダは自動設定されます。Unity・DB・Vaultは同じ場所に並びます（既定の作業名の場合）：

```text
KaihenFactory/
  default/       Unity
  default-db/    DuckDB・dbt
  default-vault/ Obsidian
```

再起動を求められた場合は再起動後に同じ手順を実行してください。Git・mise・MSVCの導入済み環境では、KaihenFactoryのフォルダから次のコマンドでセットアップを再開できます。

```powershell
mise run setup
```

## 2. 起動する

KaihenFactoryとUnityを閉じ、KaihenFactoryのフォルダでPowerShellを開きます。更新と起動をまとめて行います。

```powershell
git pull --ff-only
if ($LASTEXITCODE -eq 0) { mise run }
```

商品一覧・DuckDB・Obsidianは自動同期します。画面上部に同期完了とVaultのファイル数を表示します。

## 3. 衣装を追加する

BOOTH Library Managerへ商品を追加してください。GUIの「BOOTHライブラリを開く」「無料ダウンロード履歴」、または[BOOTHライブラリ](https://booth.pm/library)から取得画面に移動できます。選択中のアバターに合う未所持の¥0アイテムは[boothitemmanager](https://boothitemmanager.pages.dev/api/v1/manifest.json)公開カタログのSHA-256差分キャッシュから抽出され、GUIおよびVaultの `wiki/combinations.md` で確認できます。無料アバター候補もアバター未選択時に表示します。「もちふぃった～プロファイル」には方向別の公開候補・外部配布URL（Google Sheets/Drive等）と「未導入無料BOOTH URL一括コピー」が表示されます。取得・導入は公式BOOTH Library Managerで行ってください。

## 4. コーデを選んで改変する

1. 右の「クローゼット」からアバターと衣装を選びます（`選べる資産` にはすぐ選べる商品だけが表示され、UnityPackage未取得の商品は `準備中` に分かれます）。アバターを選ぶと公開対応表・MochiFitter候補から対応衣装と変換候補を表示します（絞り込み解除可）。中央の「Prefab調整」タブでは `_kisekae`/`_sotai`/`_basebody`/`_modifybase` の改変用素体（ModBase）を優先し、衣装追加時には既定衣装・下着・靴・装飾の自動除去と個別保持を「詳細オプション」および `.kaihenfactory/mod_bases.json` で調整できます。
2. 選んだ衣装ごとの「適用方式・詳細」で「通常適用」（Modular Avatar）か「MochiFitter変換」を選びます。変換する場合、表示された候補から衣装がもともと対応するアバターの「元PF（逆方向）」と、着せたいアバターの「先PF（順方向）」を選べます。[MochiFitter公式ガイド](https://mochifitter-guide.mochimochiomochi310.workers.dev/#順方向と逆方向)で足りない向きを確認できます。候補に出るだけでは変換できるとは限りません。対象Platform・アバター名・既存更新は「詳細オプション」で変更できます（新規登録は非公開、既存更新は台帳で成功確認済みの同一アバターにのみ許可されます）。Unityを閉じ、今すぐこのコーデだけ試着を作るなら下部の「4アングル試着を作成」（`create-avatar --selection-id <id>`）、別のコーデも続けて選ぶなら「予約だけ保存」、未処理の予約をまとめて実行するなら「保存済みを実行」を押します。
3. BatchmodeでPrefab Variant・CAU設定とあわせて 0-token 視覚・フィット QA（4アングル描画、未結合ボーン、Error Shader、接地・分離、被覆・Shrink漏れ検査）を実行します。重大異常はCAU登録前に停止・復元し、未確認・停止中の予約は中央の「4アングル試着」タブ上部の「要対応」欄に、確認が必要な生成結果は4アングル画像付きで「外観要確認」として表示します（「外観OK（CAU準備完了へ）」または `mise run approve-avatar-visual <selection_id>` で承認可）。なお、[unipeek](https://github.com/vivi-shiki/unipeek) が PATH または `KAIHEN_UNIPEEK_BIN` に導入されている環境では、選択前の不足サムネイル生成を Unity 起動なしで委譲できます（4アングル試着QAは常に Unity Batchmode で実行、任意導入のため未導入でも動作に影響しません）。

### 自然言語で既存コーデの改変案を作る（任意）

検査済みの改変元Prefabを使った採用済みコーデに対し、ローカルOpenAI互換APIで顔のBlendShape・Rendererの表示切り替え・単一マテリアルの色を提案できます。衣装選択・変換経路は元コーデを保持します。ローカルモデルを自分で起動し、実際のポート・モデル名を設定してください。

```powershell
$env:KAIHEN_LOCAL_LLM_URL = "http://127.0.0.1:1234/v1"
$env:KAIHEN_LOCAL_LLM_MODEL = "実際のモデル名"
mise run propose-edit "保存済みコーデのselection_id" "目を少し丸くして"
```

上記の環境変数を設定してGUIを起動すると、中央の「4アングル試着」タブ内の各カードからも1行入力の「AI微調整案を作成」を実行できます。各カードの「IDコピー」ボタンで `selection_id` をコピーできます（CLI実行時はローカルの `.kaihenfactory/requests/` からも確認できます）。提案は中央の「おすすめコーデ」タブに保存され、「コーデへ読み込む」から対象と値を確認して通常の改変予約へ進めます。元コーデやアップロード先を変更せず、新規非公開の提案として保存します。対象が曖昧・未検査の場合やモデル応答が不正な場合は停止します。外部API・プロキシ・リダイレクト、AIによる任意コード実行・直接書き込み・Uploadは使いません。このコマンド自体はUnityを起動しません。通常の同期と提案は引き続き0トークンです。

## 5. VRChatへアップロードする

### 自分だけで試着する

4アングル画像はアプリ内の確認です。VRChatで着た姿を確認するには、Unityで `Assets/KaihenFactory/Prefabs` の生成Prefabをシーンに置き、SDKの `Builder` で試着用にビルドします。

- **Windows：** [Build & Test](https://creators.vrchat.com/avatars/#local-avatar-testing) を選びます。
- **Androidスマホ：** Unityに `Android Build Support` を入れ、Builderで `Android` を選びます。スマホを自分のPCにUSB接続し、デバッグを許可。スマホ側でVRChatのワールドに入り、Unityで [Build and Test New Build](https://creators.vrchat.com/platforms/android/build-test-mobile/#avatars) を押します。

どちらも端末のVRChatで `Avatars` → `SDK Test Avatars` を開きます。試着した姿は自分にだけ見えます。Androidの試着はWindows版の確認にはなりません。

### アップロードする

SDKの `Avatar Creator Status` が `Not yet allowed` なら、アップロードはできません。必要なのは [New User以上のVRChatアカウント](https://help.vrchat.com/hc/en-us/articles/360062658813-Why-can-t-I-upload-avatars-or-worlds-yet)です。Steam・Meta・Picoなどで遊んでいる場合は、[公式のアカウント移行手順](https://help.vrchat.com/hc/en-us/articles/360062659053-I-want-to-turn-my-platform-account-through-Steam-Meta-Pico-or-Viveport-into-a-VRChat-account)を確認してください。

GUIの中央「4アングル試着」タブで `CAU準備完了`（4アングルQA合格または確認承認済み）を確認したうえで、「Unity (CAU) を開く」（CLI: `mise run open-review`）からUnityを起動し、SDKにログインしてCAUの `Upload N Avatars`（1体なら `Upload This Avatar`）を押します。設定が自動選択されなければ、`Tools > KaihenFactory > Select pending CAU settings` を使います。

中断後はContent Managerで結果が不明なアバターを確認してから再開してください。複数Platformのうち一部が完了した設定は自動選択から除外します。CAUの対象Platformと既存Blueprint IDを確認して、必要な未完了分だけ本人が開始してください。既存Avatarの更新前には対象が現在も本人のものであることを確認してください。

## 6. 結果を確認する

GUI中央の「4アングル試着」タブで正面・斜め・背面・足元の4アングル試着と視覚QA判定・素体除去結果を確認し、Obsidian（`Vaultを開く`）から目次・各アバター/知識ページを閲覧できます。DuckDBとVaultのパス、環境診断（`環境診断 (check-setup)`）、エラーログは上部「環境・詳細」から確認できます。

アップロード成功が記録されなければ、Unityの現在のBuild TargetとContent Managerの対応Platformの成功を確認し、CAU設定を選択して `Assets > KaihenFactory > Record confirmed current platform upload` を実行します。

## 7. 困ったとき

- 商品一覧が更新されない：「再同期」を押します。
- MochiFitterの「導入済みプロファイル」には出るのに、KaihenFactoryでは未導入と表示される：`Assets/OutfitRetargetingSystem/Editor` のサブフォルダにある設定は、KaihenFactoryが検出できない場合があります。設定ファイルは移動せず、[MochiFitter公式ガイドの「衣装リターゲット」](https://mochifitter-guide.mochimochiomochi310.workers.dev/)に沿ってUnityで手動変換してください。
- Quest・iOS向けの改変がBuild Support不足で止まった：初回導入の該当モジュールを追加します。設定済みなら上部「環境・詳細」の「環境診断 (check-setup)」または `mise run check-setup` の `platform_support` で対象が `true` になったことを確認し、改変を再開します（任意導入の `unipeek` 有無もここで確認できます）。
- 外観要確認になった：「4アングル試着」タブの4アングルプレビューと検査メッセージを確認し、問題なければ「外観OK（CAU準備完了へ）」、要調整なら「このコーデで再編集」から選択し直して再生成します。
- 改変に失敗した・試着確認待ちで止まった：「4アングル試着」タブ上部の「要対応」欄、左の「問題と対処」、または `.kaihenfactory/logs/<attempt_id>/` で原因を確認します。未完了予約は「このコーデで再編集」から保存すると旧予約が自動で置き換わります。単一の予約だけ再試行するなら「この予約だけ再実行」（CLI: `mise run create-avatar -- --selection-id <selection_id>`）、未処理の予約をまとめて実行するなら下部の「保存済みを実行」を押します。
- 視覚確認後にCLIで承認する場合：`mise run approve-avatar-visual <selection_id>`。
- 未生成の選択を取り消したい：該当カードの「予約を取り消す」を押します。
- 問題と対処を残したい：「問題と対処」に記録します。

手動で商品一覧・dbt・Obsidianを同期する場合：

```powershell
mise run refresh-catalog
```

Unityを閉じて「再同期」を押すと、必要なVPMパッケージとUnity拡張も準備します。失敗理由は画面に表示され、予約は保持されます。

上部「環境・詳細」の「前回のエラーログ」で直近の失敗ログを確認できます。ログは端末内の `logs/last-failed-task.log` に保存されます。

全コマンドを確認する場合：

```powershell
mise tasks
```

エラーを共有する前に個人情報が含まれていないか確認してください。詳細な保守操作は[実行契約](MISSION.md#保守操作)を参照してください。

## 現在の対応範囲

通常適用（Modular Avatar）、ModBaseの衣服除去・個別保持、MochiFitterの衣装別2段階変換、4アングルの外観・フィット検査（LLM不使用）と承認に対応します。混在コーデで各衣装に個別経路を割り当てて外観確認まで通す機能は [#12](https://github.com/KAFKA2306/KaihenFactory/issues/12) で完了済みです。無料候補は `boothitemmanager` とMochiFitterの公開情報から探せます。選択前サムネイル生成は `unipeek` 導入環境で任意委譲できます。VaultはOKF v0.3 strictで生成します。

Windows・Quest・iOS向けに、新規非公開または成功確認済みアバター更新用のCAU設定を生成します。通常適用・変換・混在コーデの生成と4アングル外観QAを確認済み。VRChatへのアップロード成功は未確認です。SDK認証、アップロード開始、公開設定は本人が公式ツールで行います。

[仕様・設計・開発方針](MISSION.md)

キービジュアルは [Haku/ハク（MITUBAのクローバー、CC0）](https://booth.pm/ja/items/8214054) をモチーフにした生成イラストです。実際の改変結果ではありません。
