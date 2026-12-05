# KaihenFactory

![KaihenFactory：Unityを開かずにコーデを選び、まとめて改変する](docs/key-visual.webp)

**Unityを開かずに、次のコーデを選ぶ。**

BOOTHで買った衣装や髪型を、アバターの商品画像と見比べながら選べます。気に入った組み合わせを保存すると、KaihenFactoryがPrefabの作成とCAUのアップロード設定をまとめて行います。Unityで見た目を確認したら、CAUから一括アップロードできます。購入したファイルや改変履歴は端末内に保存します。

## 使い方

KaihenFactoryとUnityを閉じ、KaihenFactoryのフォルダでPowerShellを開きます。以下をまとめてコピーすると、最新版に更新してからGUIを起動します。

```powershell
git pull --ff-only
if ($LASTEXITCODE -eq 0) { mise run }
```

商品一覧・dbt・Obsidianは自動同期します。通常は他のコマンドを覚える必要はありません。初めて導入する場合は[Windowsの初回導入](#windowsの初回導入)へ進んでください。

## コーデを改変する

1. 商品画像からアバターと衣装を選びます。候補Prefabが一つなら自動選択し、前回のアバターや「以前のコーデ」も再利用できます。Avatar Nameは省略可能です。衣装なしでも改変できます。分類には[VRCatalogue Open Data](https://huggingface.co/datasets/vrcatalogue/vrcatalogue-open-data)（CC BY 4.0）を使います。補助ツール・対象外・要確認は別タブに残り、辞書取得失敗時もBOOTHカテゴリで分類します。分類は購入・適合の証明ではありません。
2. Unityを閉じ、「コーデを改変する」または「試着を作成する」を押します。複数コーデを貯める場合は「追加のみ」を使います。保存済み分の再開は「Run pending selections」を使います。CLIからの再開は[保守コマンド](#保守コマンド)を参照してください。
3. 自動で開いたUnityで見た目・足元・公開設定・Windowsのアップロード対象を確認します。ログイン後、CAUの `Upload N Avatars`（1体なら `Upload This Avatar`）を押します。自動選択されない場合は最新カタログへ同期してから `Tools > KaihenFactory > Select pending CAU settings` を使います。中断後は結果不明のアバターをContent Managerで確認してから再開します。
4. CAU 0.3.12ではアップロードの成功を自動で記録する仕組みがあります。記録されなかったときは、Content ManagerでWindows版のアップロードを確認し、CAU設定を選んで `Assets > KaihenFactory > Record confirmed Windows upload` を実行してください。

商品一覧（`wiki/assets.md`）・改変履歴・Upload状態はVaultで確認できます。`upload_review_required` は現行成果の再確認が必要な状態です。未生成の選択は「Avatar status」の「Cancel pending」で取り消せます。改変失敗時は停止理由を確認し、「Run pending selections」で再開します。「Issues and resolutions」で問題と対処を記録すると `wiki/issues.md` に反映します。

## 対応範囲

開発中です。現在の実装は、対応衣装を使ったWindows向けの新規非公開アバターが対象です。Prefab Variantの作成、CAU設定の作成と未完了分の一括選択、アップロード結果の記録（自動記録はCAU 0.3.12のみ）を実装しています。Unityでの実動作はまだ確認できていません。

選択していないパッケージからの依存自動探索、非対応衣装の変換、靴に合わせた足元高さの自動決定、既存アバターの更新、他プラットフォーム、他のCAU版での自動記録、コーデ提案、VPM配布は未実装です。BOOTH Library Managerの登録DBがあれば商品名・ID・カテゴリを取得し、検索できます。日本語表示には端末のメイリオ・游ゴシック等を利用します。フォントを同梱しません。登録は購入の証明とは扱いません。ZIPは展開しません。

足元・圧縮後の見た目はUpload前に確認してください。「試着を作成する」は見た目の適合を保証しません。技術仕様と対応版の根拠は[MISSION](MISSION.md#資産特定と衣装適用)を参照してください。

## BOOTHの購入資産を追加する

Library ManagerのDBは既定で `%APPDATA%/pm.booth.library-manager/data.db` を読み取ります。別配置は `config.json` の `booth_library_db` に絶対パスを指定します。DBへの書き込みや外部画像取得は行いません。詳細は[入力と正本](MISSION.md#入力と正本)を参照してください。

GUIの「BOOTHライブラリを開く」「無料ダウンロード履歴」からBOOTHを開きます。任意の[Auto DL V1](https://booth.pm/ja/items/7858580)（[Chrome導入手順](https://note.com/emq_vrc/n/ne6870e4adcb1)）、[Free Downloader](https://zenn.dev/yuhineru/articles/booth-free-collector-design)も利用できます。後者の配布先・実機互換性は未確認です。無料DL履歴は2026年6月15日以降の記録で、過去の全取得履歴を復元できるわけではありません。登録後は自動同期します。失敗時は「再同期」を押し、画面上部のエラーを確認してください。コピーした内容を共有する前に個人情報がないか確認してください。

## 未導入のPrefabを取り込む

GUIでパッケージ内のPrefabを選択して保存すると、改変実行時に必要な資産を取り込みます。CLIから単独で取り込むこともできます。Unityを閉じた状態で、BOOTH保存フォルダから対象のパッケージとPrefabを指定します。

パッケージ内のPrefab候補を確認する（パスは実際の値に置き換えてください）。

```powershell
mise run import -- "b123/example.unitypackage"
```

表示されたGUIDを指定して取り込む（`PREFAB_GUID` は実際のGUIDに置き換えてください）。

```powershell
mise run import -- "b123/example.unitypackage" PREFAB_GUID
```

指定したPrefabと依存だけを取り込みます。既存資産の衝突や未解決GUIDは書き込み前に停止します。スクリプト・未対応形式・選択外の依存は手動導入が必要です。

## Windowsの初回導入

Windows 11のPowerShellに、以下をまとめて貼り付けます。Git・mise・MSVC Build Toolsを導入し、ソースを取得します。以降は `mise run setup` がUnity Hub・Obsidian・vrc-getの不足分の導入とGUI起動を担当します。Rust・uvはmiseが自動導入します。インストール時の利用規約、UAC、miseの信頼確認には本人が対応してください。既存の設定・購入資産は変更しません。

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

GUIの初回設定ではUnity・Vaultの親フォルダを `%USERPROFILE%\KaihenFactoryData\Unity` と `%USERPROFILE%\KaihenFactoryData\Obsidian` に用意します。BOOTH Library Managerの保存先だけを指定すれば自動同期が始まります。既定先は変更でき、既存設定は維持します。「Vaultを開く」で実体の `KaihenFactory/default` を確認できます。

本人が行う初回手続き：

- [BOOTH Library Manager公式導入](https://booth.pm/announcements/893)：ログイン・保存先設定・資産取得。
- [Unity 2022.3.22f1](https://unity.com/releases/editor/whats-new/2022.3.22f1)：Unity Hubから導入、ログイン・ライセンスの有効化。
- [ALCOM](https://vrc-get.anatawa12.com/alcom/)またはVCC：必要なVPMリポジトリを登録（[固定依存](unity/package.json)）。

初回のMSVC構成や再起動を求められた場合は、[Microsoftの導入案内](https://learn.microsoft.com/ja-jp/cpp/overview/acquire-msvc?view=msvc-170)に従ってから同じ手順を再実行してください。上記はソースからビルドする導入方式で、実機のクリーンインストールは未確認です。

根拠：[miseタスクと自動導入](https://mise.jdx.dev/tasks/running-tasks.html)、[WinGet](https://learn.microsoft.com/ja-jp/windows/package-manager/winget/install)、[mise](https://mise.jdx.dev/installing-mise.html)、[RustのWindows要件](https://rust-lang.org/install)、[vrc-get](https://github.com/vrc-get/vrc-get)。

## 更新

[使い方](#使い方)のコマンドで、ソースの更新と起動をまとめて行います。更新が失敗した場合は起動しません。

## 保守コマンド

通常はGUIから操作できます。必要なときだけ目的に合うブロックをコピーしてください。

### 初回セットアップを再開する

Git・mise・MSVCの導入後に実行します。

```powershell
mise run setup
```

### 商品一覧・dbt・Obsidianを手動で更新する

```powershell
mise run dbt
```

### BOOTHライブラリを開く

```powershell
mise run booth
```

### 保存済みの改変を再開する

Unityを閉じて実行します。改変成功後、確認用のUnityが開きます。

```powershell
mise run kaihen -- --review
```

### 導入済みのUnity拡張を更新する

Unityを閉じて実行します。

```powershell
mise run install
```

### 未生成の選択を取り消す

`SELECTION_ID` を対象の選択IDに置き換えてください。

```powershell
mise run cancel -- SELECTION_ID
```

### 全タスクを確認する

```powershell
mise tasks
```

既存のタスク名 `select` は通常起動、`sync` と `vault` は `dbt` と同じ処理です。通常起動時はWinGetの検索・インストールを繰り返しません。

Unity Hubの標準配置以外では、ローカルの `config.json` の `unity_editor` にUnity実行ファイルの絶対パスを指定してください。

[詳しい仕様と開発方針](MISSION.md)

キービジュアルは [Haku/ハク（MITUBAのクローバー、CC0）](https://booth.pm/ja/items/8214054) をモチーフにした生成イラストです。実際の改変結果ではありません。
