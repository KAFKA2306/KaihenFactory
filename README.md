# KaihenFactory

![KaihenFactory：改変は、GUIで選ぶだけ。](docs/media/booth-showcase.webp)

**Unity の画面操作やプログラミングを知らなくても、BOOTH で買ったアバターと衣装を選んで VRChat で着るまでを 1 つのアプリで進められます。**

コマンド入力・PowerShell・開発ツールの導入は **一切不要** です。インストーラーをダブルクリックするとセットアップが始まります。

**[Windows版をダウンロード（検証用・GitHubログイン不要）](https://github.com/KAFKA2306/KaihenFactory/releases/latest/download/KaihenFactory-Setup.exe)**

KaihenFactory本体はまだ販売していません。上のリンクは検証用です。BOOTHはアバターと衣装の入手に使います。[販売準備状況](docs/release-readiness.md)

- 紹介プレビューを見る: [紹介動画 (MP4)](docs/media/kaihenfactory-intro.mp4)
- 購入者サポート: [SUPPORT.md](SUPPORT.md) / 利用許諾: [TERMS.md](TERMS.md)・[EULA-ja.txt](installer/EULA-ja.txt)
- 開発・ビルド・保守を行う方向け: [開発手順](docs/development.md) / [配布履歴](https://github.com/KAFKA2306/KaihenFactory/releases)

![KaihenFactory 紹介プレビュー](docs/media/kaihenfactory-intro.webp)

---

## これ 1 つでできること

- **通常対応衣装（Modular Avatar）**: アバターに対応した衣装・髪型・小物をそのまままとめて適用します。衣装にModular Avatar設定が無い・Merge Armatureが未適用の場合は、Modular AvatarのSetup OutfitとMerge Armatureを自動適用します（著者設定がある衣装は保持）。
- **FaceEmo の常時セットアップ**: FaceEmo設定が無いアバターでも `jp.suzuryg.face-emo` 1.7.0 を導入し、ランチャー・コンポーネント・表情メニュー/FXを自動で初期設定します（既存のFaceEmo設定は保持し、出力Variantのroot.nameに合わせてFaceEmoProjectを選択用に複製して参照を整合。Prefab Mode保存後も参照を維持）。
- **Face Emo 生成物の機械事前チェック**: 保存した出力Prefab・FaceEmoProject・ExMenu・FXをCAU登録前に検査し、ランチャー重複・MA Parameters欠落・FXのWrite Defaults混在・未定義メニューパラメータ・TargetAvatar参照切れ・AV3Setting.TargetAvatarPathと保存Variantルート名の不一致・BlendshapeSync不正・結果JSONの致命的QA/ハッシュ不一致を検出したら、CAU設定を作成せず日本語の理由と対象パスを表示して停止します。Face Emo既定シェルの空メニューは警告に留め、ユーザーが登録した表情のUnregisteredのみ・アニメーション未設定は停止します（Face Emoのデフォルト顔モードは対象外）。
- **非対応衣装（MochiFitter 変換）**: 手持ちのアバターと衣装の変換プロファイルを使って、別アバター向けの衣装も組み合わせられます。
- **混在コーデ（アイテムごとに個別指定）**: 1 つのコーデの中で「この衣装は通常適用」「このジャケットは MochiFitter 変換」を衣装ごとに切り替えられます。
- **0 トークンおすすめ提案＆無料候補**: 手持ちの未使用アイテムからの自動提案や、公開カタログに基づく ¥0 の対応候補を画面内で探せます（AI 課金やトークンは使いません）。
- **4 アングル事前確認・自動チェック**: 正面・斜め・背面・足元の 4 方向プレビューと、ボーン未結合・Error Shader・接地・被覆漏れ検査を自動生成します。
- **購入資産と改変履歴の非破壊保護**: BOOTH からダウンロードした元資産や Unity プロジェクト、過去の改変履歴は編集・削除せず、安全な複製（Prefab Variant）として出力します。

---

## 必要なもの（開発環境は不要です）

- **OS**: Windows 11（64bit）
- **[BOOTH Library Manager](https://booth.pm/announcements/893)**: 商品の購入・ログイン・ダウンロード・保存に使います（ご本人が公式アプリで操作します）。
- **[Unity Hub](https://unity.com/download)** と **[Unity 2022.3.22f1](https://unity.com/releases/editor/whats-new/2022.3.22f1)**:
  - Quest 用アバターを作る場合は `Android Build Support`、iOS 用を作る場合は `iOS Build Support` も Unity Hub で追加してください。
  - Unity ライセンスの有効化は Unity Hub でご本人が行います。
- **vrc-get**: Unity 用の VRChat パッケージ管理ツールです。初回起動時にアプリ内の「**vrc-get を自動導入**」ボタンから導入できます。

> [!NOTE]
> Python・Git・mise・Cargo・Visual Studio などの開発ツールは一切不要です。

---

## ダウンロードからVRChatでの着用まで

### ステップ 1：ダウンロードと起動

1. [Windows版をダウンロード](https://github.com/KAFKA2306/KaihenFactory/releases/latest/download/KaihenFactory-Setup.exe)します。ポータブル ZIP 版と `SHA256SUMS.txt` は[同じリリースページ](https://github.com/KAFKA2306/KaihenFactory/releases/latest)にあります。
2. **インストーラー版の方**: `KaihenFactory-Setup.exe` をダブルクリックし、画面の案内に沿って導入します（管理者権限は不要です）。完了後、デスクトップまたはスタートメニューの「**KaihenFactory**」から起動します。
3. **ポータブル ZIP 版の方**: ZIP を展開し、中の `kaihenfactory.exe` をダブルクリックして起動します。

> [!IMPORTANT]
> **「WindowsによってPCが保護されました」と表示されたら**  
> 検証版は未署名のため、[Windows SmartScreen](https://learn.microsoft.com/ja-jp/windows/apps/package-and-deploy/smartscreen-reputation)が起動を止めることがあります。出所や、同じリリースの `SHA256SUMS.txt` との一致を確かめられない場合は、実行せず閉じてください。SmartScreenを無効にする必要はありません。正式販売版は署名済みのものだけを配布します。

### ステップ 2：初回設定（保存先を選ぶ・自動修復）

![初回設定画面：BOOTHの保存先選択・環境診断・vrc-get自動導入](docs/screenshots/01-initial-setup.webp)

1. 画面右上の「**環境・詳細 ▾**」を開きます（初回起動時は開いた状態でも案内が表示されます）。
2. 「**BOOTHの保存先**」で、BOOTH Library Manager が商品を保存しているフォルダを選びます。
3. 「**作業データの親フォルダ**」は「**既定フォルダを使う (`%USERPROFILE%\KaihenFactoryData`)**」または任意のフォルダを選びます。
   - 選んだフォルダの中に `default`（Unity）、`default-db`（データベース）、`default-vault`（記録ノート）が自動で並びます。
4. 診断バッジを確認し、未準備のものがあれば次のボタンを順に押します：
   - vrc-get が未導入のとき →「**vrc-get を自動導入**」
   - Unity の初期設定や必須パッケージの準備が必要なとき →「**足りない準備を自動修復**」
   - 状態を再確認するとき →「**再診断**」

### ステップ 3：アバターと衣装を選んで改変する

![メイン改変画面：素体の自動優先とクローゼットからの選択](docs/screenshots/02-main-dressup.webp)

![混在コーデと0トークンおすすめ提案・無料候補](docs/screenshots/03-proposals-and-mixed.webp)

1. 右の「**クローゼット**」から、着せ替えたい **アバター** を 1 つ選びます（`選べる資産` にすぐ使える商品が表示されます。中央の「Prefab調整」タブでは `_kisekae` / `_sotai` などの改変用素体が自動で優先されます）。
2. 続けて、着せたい **衣装・髪型・小物** を選びます。
   - どのアバターでも、衣装ごとに左の「**適用方式・詳細**」を開いて **「通常適用」** か **「MochiFitter変換」**（変換元・変換先・Profile ID）を個別に選べます（混在コーデ）。
   - 手持ち衣装の未活用組み合わせを探したいときは、中央の「**おすすめコーデ**」タブから **0 トークン提案** や **無料 BOOTH 対応候補** をそのままコーデへ読み込めます。
3. 選び終わったら、画面下の「**4アングル試着を作成**」を押します。
   - 複数のコーデを先に組んでおきたい場合は「**予約だけ保存**」、あとからまとめて実行したい場合は「**保存済みを実行**」を使えます。

![改変工程と4アングルのBefore/After比較](docs/media/before-after-comparison.webp)

### ステップ 4：4 アングル外観確認 → VRChat へアップロード・着用

![4アングル試着確認とCAUアップロード準備完了画面](docs/screenshots/04-four-angle-qa.webp)

1. 中央の「**4アングル試着**」タブに、正面・斜め・背面・足元の 4 アングル画像とフィット検査（視覚QA）の結果が表示されます（Face Emo生成物の機械事前チェックにも合格した場合のみCAU準備完了になります）。
2. 画像を見て問題がなければ「**外観OK（CAU準備完了へ）**」を押します（やり直したい場合は「**このコーデで再編集**」を押します）。4アングルQAは最終NDMF/VRChat動作の証明ではないため、表情メニュー・BlendShape・衣装の最終確認はVRChat実機で行ってください。
3. 送信したいコーデを1件だけ選び（複数送信する場合だけ、明示的に複数選択します）、上部の「**Unity (CAU) を開く**」を押します。確認画面に4アングル画像・表示名・件数・公開範囲が表示されるので、対象を確認して Unity を起動します。
4. **試着だけ先にしたい場合（アップロード権限不要）**:
   - Unity のシーンに生成された Prefab（`Assets/KaihenFactory/Prefabs`）を置き、VRChat SDK Builder の **Build & Test**（Windows）または **Build and Test New Build**（Android スマホ）を実行します。
   - VRChat 内の `Avatars` → `SDK Test Avatars` で自分にだけ見える試着ができます。
5. **VRChat へアップロードして着用する場合**:
   - Unity 内の VRChat SDK 画面でご本人がログインし、CAU の **Upload N Avatars**（1 体なら **Upload This Avatar**）を押します。
   - アップロードには [New User 以上の VRChat アカウント](https://help.vrchat.com/hc/en-us/articles/360062658813-Why-can-t-I-upload-avatars-or-worlds-yet) が必要です。
   - 完了後、VRChat の `Avatars` メニューから改変したアバターを着用できます。

---

## 困ったときの画面内修復・更新・旧版戻し・アンインストール

トラブルが起きてもコマンド操作は不要です。すべて画面内のボタンで安全に対処できます。

| 状況 | 操作 | データの扱い |
| --- | --- | --- |
| 改変処理が途中で止まった | 上部の「**安全に中断を取り消して再開**」を押す | 中断前の安全な状態へ戻し、カタログを再同期します |
| 環境や設定の不具合を直したい | 「**再診断して修復**」または「環境・詳細」の「**再診断**」を押す | 不足プロジェクト設定・VPM 準備を安全に修復します |
| 原因を調べて問い合わせたい | 「**前回のエラーログ**」「**状態テキストをコピー**」を使う | 共有前に個人フォルダ名が含まれないかご確認ください |
| 最新版へ更新する／旧版へ戻す | 希望バージョンの `KaihenFactory-Setup.exe` を実行して上書きする | 設定・BOOTH 資産・Unity・改変履歴はそのまま保持されます |
| アプリを削除（アンインストール）する | Windows の「**設定 > アプリ**」から KaihenFactory を削除する | **アプリ本体だけ削除**され、購入資産・履歴・`KaihenFactoryData` は残ります |

サポート窓口・問い合わせ手順の詳細は [SUPPORT.md](SUPPORT.md) をご覧ください。

---

## 現在の対応範囲

- **対応機能**: 通常適用（Modular Avatar・Setup Outfit/Merge Armature自動適用）、FaceEmo常時初期設定（ランチャー・コンポーネント・メニュー/FX、既存設定保持）、ModBase の既定衣装除去・個別保持、MochiFitter による衣装別 2 段階変換、混在コーデのアイテム別経路指定、手持ち衣装の 0 トークン提案、4 アングル外観・フィット QA、Windows / Quest / iOS 向け CAU 設定生成、Obsidian Vault（OKF v0.3）生成。
- **本人操作が必須な工程**: BOOTH の購入・認証・DL（BOOTH Library Manager）、Unity ライセンス認証（Unity Hub）、VRChat へのログイン・試着・Upload 実行・公開設定変更（VRChat SDK 公式画面）。
- **外部公開前の最終確認**: 販売前の検証状況・実測値・オーナーによる VRChat 実機着用テスト項目の整理は [販売可否・最終合格判定 (docs/release-readiness.md)](docs/release-readiness.md) にまとめています。

---

## ライセンス・関連ドキュメント

- 利用規約・許諾ドラフト: [TERMS.md](TERMS.md) / インストーラー収録 EULA: [installer/EULA-ja.txt](installer/EULA-ja.txt)
- 同梱ガイド（ポータブル版・インストーラー版収録）: [installer/README-ja.txt](installer/README-ja.txt)
- 購入者サポート方針: [SUPPORT.md](SUPPORT.md)
- BOOTH 商品ページ完成稿: [docs/booth-listing.md](docs/booth-listing.md)
- 販売可否・最終合格判定書: [docs/release-readiness.md](docs/release-readiness.md)
- 開発・ビルド・保守手順（開発者向け）: [docs/development.md](docs/development.md) / [設計方針 (MISSION.md)](MISSION.md)

<details>
<summary>キービジュアルおよび画面素材のクレジット</summary>

- [docs/key-visual.webp](docs/key-visual.webp) は [Haku/ハク（MITUBAのクローバー、CC0）](https://booth.pm/ja/items/8214054) をモチーフにしたイメージイラストであり、実アプリの 3D レンダリング結果ではありません。
- [docs/screenshots/01..04.webp](docs/screenshots/01-initial-setup.webp) および [docs/media/](docs/media/booth-showcase.webp) の画像は、実アプリ画面を合成用の匿名サンプルデータで撮影したものです。第三者の有料アセットや個人環境情報は含まれません。

</details>
