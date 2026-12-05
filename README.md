# KaihenFactory

![KaihenFactory：Unityを開かずにコーデを選び、まとめて改変する](docs/key-visual.webp)

**Unityを開かずに、次のコーデを選ぶ。**

BOOTHの商品ページと同じ画像から衣装や髪型を選び、まとめて改変できます。Unityで見た目を確認し、CAUから一括アップロードします。購入資産と改変履歴は端末内に保存します。

[導入済みの方は起動へ](#2-起動する)

## 1. 初回導入（Windows 11）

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
- [Unity 2022.3.22f1](https://unity.com/releases/editor/whats-new/2022.3.22f1)をUnity Hubから導入し、ライセンスを有効にします。
- [ALCOM](https://vrc-get.anatawa12.com/alcom/)またはVCCでVPMリポジトリを登録します。[必要版](unity/package.json)：[VRChat公式](https://vrchat.github.io/packages-official/)（通常は標準搭載）、[Modular Avatar・NDMF](https://modular-avatar.nadena.dev/ja/docs/intro)、[AAO・CAU](https://vpm.anatawa12.com/)、[LAC](https://lac.limitex.dev/ja/docs/installation/)、[Light Limit Changer](https://azukimochi.github.io/vpm-repos/)、[Floor Adjuster](https://vpm.narazaka.net/index.html)。

GUIでBOOTH Library Managerの保存先を指定すると自動同期します。作業データの親フォルダは自動設定されます。Unity・DB・Vaultは同じ場所に並びます（既定の作業名の場合）：

```text
KaihenFactory/
  default/       Unity
  default-db/    DuckDB・dbt
  default-vault/ Obsidian
```

既存環境はUnityの位置を維持し、その隣にDBとVaultを再生成します。旧Vaultと旧DBは削除しません。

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

BOOTH Library Managerへ商品を追加してください。GUIの「BOOTHライブラリを開く」「無料ダウンロード履歴」、または[BOOTHライブラリ](https://booth.pm/library)から取得画面に移動できます。

任意の一括取得ツールも使えます：[Auto DL V1](https://booth.pm/ja/items/7858580)（[導入手順](https://note.com/emq_vrc/n/ne6870e4adcb1)）、[Free Downloader](https://zenn.dev/yuhineru/articles/booth-free-collector-design)。後者の配布先・実機互換性は未確認です。無料DL履歴は2026年6月15日以降の記録に限られます。

## 4. コーデを選んで改変する

1. 商品画像からアバターと衣装を選びます。「対応衣装のみ」で公開対応表に掲載された衣装を絞り込めます。候補Prefabが一つなら自動選択されます。「以前のコーデ」も再利用できます。Avatar Nameと衣装の指定は省略できます。
2. Unityを閉じ、「コーデを改変する」を押します。衣装と選択したPrefabの対応確認が必要です。旧試着予約は取り消してください。複数のコーデを貯める場合は「改変予約を追加する」を使います。不要な予約は先に取り消します。
3. 自動で開いたUnityで見た目・足元・公開設定・アップロード対象を確認します。

衣装の適合はUnityで確認してください。

## 5. VRChatへアップロードする

SDKにログインし、CAUの `Upload N Avatars`（1体なら `Upload This Avatar`）を押します。設定が自動選択されなければ、最新カタログへ同期してから `Tools > KaihenFactory > Select pending CAU settings` を使います。

中断後はContent Managerで結果が不明なアバターを確認してから再開してください。

## 6. 結果を確認する

GUIの「改変・アップロード状況」とObsidianで結果を確認できます。「Vaultを開く」でObsidianの目次を直接開きます。初回だけVault管理画面で「フォルダを保管庫として開く」を選び、コピー済みの保存先を指定してください。DuckDBは「DuckDBの保存先」、両方のパスは「保存先をコピー」で確認できます。

アップロード成功が記録されなければ、Content ManagerでWindows版の成功を確認し、CAU設定を選択して `Assets > KaihenFactory > Record confirmed Windows upload` を実行します。

## 7. 困ったとき

- 商品一覧が更新されない：「再同期」を押します。
- 改変に失敗した：「改変・アップロード状況」で理由を確認し、解消後に「保存済みの改変を再開」を押します。Unityの詳細ログはUnityプロジェクト内の `Library/KaihenFactory/unity.log` にあります。
- 未生成の選択を取り消したい：「未生成の選択を取り消す」を押します。
- 問題と対処を残したい：「問題と対処」に記録します。

手動で商品一覧・dbt・Obsidianを同期する場合：

```powershell
mise run refresh-catalog
```

起動・同期・改変に失敗した場合は、設定とUnity・VPMの不足を調べられます。Unityを起動せず、DBも更新しません。VPM復元の失敗理由は「改変・アップロード状況」に表示されます。共通依存の復元が失敗した場合、残りの予約は未処理のまま保持されます。

```powershell
mise run check-setup
```

GUIの「前回のエラーログを開く」で直近の失敗ログを確認できます。ログは端末内の `logs/last-failed-task.log` に保存されます。

全コマンドを確認する場合：

```powershell
mise tasks
```

エラーを共有する前に個人情報が含まれていないか確認してください。詳細な保守操作は[実行契約](MISSION.md#保守操作)を参照してください。

## 現在の対応範囲

開発中です。対応衣装を使ったWindows向けの新規非公開アバターが対象です。非対応衣装の変換、既存アバターの更新、他プラットフォームへのアップロードには未対応です。Unityでの一連の動作とWindowsのクリーンインストールは未確認です。

[仕様・設計・開発方針](MISSION.md)

キービジュアルは [Haku/ハク（MITUBAのクローバー、CC0）](https://booth.pm/ja/items/8214054) をモチーフにした生成イラストです。実際の改変結果ではありません。
