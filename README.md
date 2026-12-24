# KaihenFactory

![KaihenFactory：改変は、GUIで選ぶだけ。](docs/media/booth-showcase.webp)

**Unity の画面操作やプログラミングを知らなくても、BOOTH で買った素体と衣装を選び、VRChat で着るまでを 1 つのアプリで進められます。**

コマンド入力・PowerShell・開発ツールの導入は **一切不要** です。インストーラーをダブルクリックするとセットアップが始まります。

**[Windows版をダウンロード（検証用・GitHubログイン不要）](https://github.com/KAFKA2306/KaihenFactory/releases/latest/download/KaihenFactory-Setup.exe)**

KaihenFactory本体はまだ販売していません。上のリンクは検証用です。BOOTHはアバターと衣装の入手に使います。[販売準備状況](docs/release-readiness.md)

- 紹介プレビューを見る: [紹介動画 (MP4)](docs/media/kaihenfactory-intro.mp4)
- 機能保証の正本: [docs/feature-guarantee.md](docs/feature-guarantee.md)（何を保証するか／実験的か／非対応・未完成か）
- 体験設計: [docs/ux/ux-blueprint.md](docs/ux/ux-blueprint.md)。実測と画面証跡: [docs/ux/ux-evidence.md](docs/ux/ux-evidence.md) / [docs/ux/screenshots/](docs/ux/screenshots/)
- 購入者サポート: [SUPPORT.md](SUPPORT.md) / 利用許諾: [TERMS.md](TERMS.md)・[EULA-ja.txt](installer/EULA-ja.txt)
- 開発・ビルド・保守を行う方向け: [開発手順](docs/development.md) / [配布履歴](https://github.com/KAFKA2306/KaihenFactory/releases)

![KaihenFactory 紹介プレビュー](docs/media/kaihenfactory-intro.webp)

---

## 現在の保証範囲（正本: docs/feature-guarantee.md）

KaihenFactory は、実測・回帰テスト・CI の有無に応じて機能を 3 つに分類しています。本書や商品ページ・サポート方針は、下記の正本と矛盾する保証をしません。

- **保証する（確実にできる: 実機検証＋回帰テスト＋CI あり）**: 初回の保存先選択と同期、Step 1 の素体選択、Step 2 の 4 区分衣装表示・所有状態と一致する費用ラベル・未確認/非対応の停止と理由表示・区分内検索、再編集バナー、Step 3 の確認画面表示契約（日本語の視覚 QA 要約・表情なし理由・「着せ替えを確認」）、4 境界カードと送信対象確認モーダル、孤立 `.meta` からの「再診断して修復」、詳細・実験タブへの分離、公開メタデータのみの dbt 対応辞書、既存の Face Emo 設定済み資産の保全。
- **実験的（できたことがある）**: 実アセットでの通常適用、MochiFitter 変換・混在コーデの実行、4 アングル描画・視覚 QA 生成、Face Emo 自動初期設定（任意。販売必須条件ではない）、比較スタジオ、表情プリセット撮影、おすすめ提案、URL ダウンロード予約（ローカル記録のみ）、詳細・実験タブの上級編集。実アセット・実 Unity・実 BOOTH・実 VRChat での通し実測は未実施です。
- **非対応・未完成（できてない）**: 旧 3 ペイン主画面や旧初回導線、削除済みの主画面ボタン、BOOTH の自動購入・自動ダウンロード、各種認証・ログイン・送信・着用の代行、外部 AI API を使う自動微調整。

> [!IMPORTANT]
> Step D の実機検証は、隔離した合成 fixture（偽のユーザー環境、合成カタログ・プレビュー画像）で実アプリを操作したものです。実 BOOTH 購入、実アセットでの Unity Batchmode 実行、実 VRChat へのアップロード・実機着用はまだ行っていません。詳細と限界は [docs/feature-guarantee.md](docs/feature-guarantee.md) と [docs/ux/ux-blueprint.md](docs/ux/ux-blueprint.md) を参照してください。

---

## 必要なもの（開発環境は不要です）

- **OS**: Windows 11（64bit）
- **[BOOTH Library Manager](https://booth.pm/announcements/893)**: 商品の購入・ログイン・ダウンロード・保存に使います（ご本人が公式アプリで操作します）。
- **[Unity Hub](https://unity.com/download)** と **[Unity 2022.3.22f1](https://unity.com/releases/editor/whats-new/2022.3.22f1)**:
  - Quest 用アバターを作る場合は `Android Build Support`、iOS 用を作る場合は `iOS Build Support` も Unity Hub で追加してください。
  - Unity ライセンスの有効化は Unity Hub でご本人が行います。
- **vrc-get**: Unity 用の VRChat パッケージ管理ツールです。必要な場合は「詳細・実験」タブの診断・修復から「**vrc-get を自動導入**」で導入できます。

> [!NOTE]
> Python・Git・mise・Cargo・Visual Studio などの開発ツールは一切不要です。

---

## ダウンロードからVRChatでの着用まで

### ダウンロードと起動

1. [Windows版をダウンロード](https://github.com/KAFKA2306/KaihenFactory/releases/latest/download/KaihenFactory-Setup.exe)します。ポータブル ZIP 版と `SHA256SUMS.txt` は[同じリリースページ](https://github.com/KAFKA2306/KaihenFactory/releases/latest)にあります。
2. **インストーラー版の方**: `KaihenFactory-Setup.exe` をダブルクリックし、画面の案内に沿って導入します（管理者権限は不要です）。完了後、デスクトップまたはスタートメニューの「**KaihenFactory**」から起動します。
3. **ポータブル ZIP 版の方**: ZIP を展開し、中の `kaihenfactory.exe` をダブルクリックして起動します。

> [!IMPORTANT]
> **「WindowsによってPCが保護されました」と表示されたら**
> 検証版は未署名のため、[Windows SmartScreen](https://learn.microsoft.com/ja-jp/windows/apps/package-and-deploy/smartscreen-reputation)が起動を止めることがあります。出所や、同じリリースの `SHA256SUMS.txt` との一致を確かめられない場合は、実行せず閉じてください。SmartScreenを無効にする必要はありません。正式販売版は署名済みのものだけを配布します。

### 初回起動時：保存先を選ぶ

![初回起動：保存先選択カード](docs/ux/screenshots/first-run.png)

1. 初回起動時は「**STEP 1 — はじめに: 保存先を選ぶ**」の案内カードが表示されます。
2. 「**BOOTHフォルダを選ぶ…**」で、BOOTH Library Manager が商品を保存しているフォルダを選びます。
3. 作業データの保存先は「**既定の作業フォルダを使う**」または「**作業フォルダを選ぶ…**」で選びます。既定では `%USERPROFILE%\KaihenFactoryData` を使います。
   - 選んだフォルダの中に `default`（Unity）、`default-db`（データベース）、`default-vault`（記録ノート）が自動で並びます。
4. 保存先を設定すると初期同期が始まり、完了後に主画面の Step 1 へ移ります。
   - 環境診断や修復、生ログ、上級設定は「**詳細・実験**」タブにまとまっています。BOOTH のログイン・購入・ダウンロードは従来どおり BOOTH Library Manager でご本人が行います。

### Step 1：どの素体で着る？（Unity は開きません）

![Step 1 素体選択](docs/ux/screenshots/step-1-avatar.png)

1. 主画面の「**STEP 1 — どの素体で着る？（Unityは開きません）**」で、登録済みの素体カードを選び、「**この素体で着る**」を押します。
2. 新しい素体を追加するときは「**素体を登録する**」を使います。BOOTH から入手した素体を登録し、次回以降は同じ素体カードを再利用できます。

### Step 2：4 区分から衣装を選ぶ

![Step 2 通常無料の衣装一覧](docs/ux/screenshots/step-2-ready-free.png)

![Step 2 MochiFitter 無料対応の衣装一覧](docs/ux/screenshots/step-2-adapt-free.png)

1. 「**STEP 2 — どの服を着る？**」に 4 つの区分タブが並びます。
   - **通常無料** / **通常有料** / **MochiFitter無料対応** / **MochiFitter有料対応**
2. カードには区分・所持状態・費用ラベルが表示されます。
   - 所持済みの通常無料: 「無料・今すぐ」＋「**この服を試す**」
   - 未所持の通常無料: 「無料・BOOTHで入手」＋「**BOOTHで購入**」
   - 所持済みの通常有料: 「有料・所持済み」＋「**この服を試す**」
   - 未所持の通常有料: 「有料・BOOTHで購入」＋「**BOOTHで購入**」
   - MochiFitter 対応: 「MochiFitter変換（無料／有料プロファイル）」＋変換元・変換先の注記
3. 区分内の検索欄に衣装名を入力すると、選択中の区分内だけを絞り込めます。
4. 対応や費用が未確認、または非対応の衣装は自動で進めません。区分タブの外にある共通一覧の「**理由を見る**」で停止理由を確認できます。
5. 既存のコーデを直すときは、STEP 3 上部の再編集バナーで置換対象を確認し、「**置換保存**」または「**キャンセル**」を選びます。

> [!NOTE]
> 実アセットでの通常適用（Modular Avatar の Setup Outfit / Merge Armature 自動適用など）や MochiFitter 変換の実行は、現時点では**実験的**です。4 区分の表示・所持/未所持ラベル・公開メタデータ辞書の判定は実測と回帰テストで保証していますが、実アセット・実 Unity での変換出力の通し確認はまだ行っていません。

### Step 3：自動準備・確認・公式送信

![Step 3 確認画面](docs/ux/screenshots/step-3-review.png)

![Step 3 送信前の外部確認](docs/ux/screenshots/step-3-boundary.png)

1. 「**STEP 3 — 自動で準備して確認します（Unity編集画面は表示しません）**」で、準備状況と確認結果を確認します。
2. 確認画面には、日本語の視覚 QA 要約、4 アングル枠、表情プレビューが無い場合の理由、警告が表示されます（実アセットでの 4 アングル描画・視覚 QA 生成の実行は実験的です）。
3. 問題がなければ「**着せ替えを確認**」を押します。
4. 送信前の確認（Unity ライセンス、VRChat ログイン、公開範囲）は「**外部確認（本人操作）**」カードの案内に従い、Unity Hub や VRChat 公式画面でご本人が行います。新規アップロードは非公開が既定です。
5. 送信は取り消せません。「**VRChat SDKで開く**」を押すと「**VRChat送信対象の確認**」モーダルが出ます。対象を確認して進むと、Unity が専用 Scene にアバターを配置して VRChat SDK Control Panel を開きます。送信は、ご本人が SDK の Builder で「**Build & Publish**」を押して行います。KaihenFactory はアップロードしません（[VRChat Creator Guidelines](https://hello.vrchat.com/creator-guidelines)）。
6. 送信に成功したら、Unity でそのアバターを選び `Tools > KaihenFactory > Record confirmed current platform upload` で記録します。アプリの「**送信結果を再照合**」で結果を確認し、VRChat 内で実際に着用できたら「**VRChatで実際に着用できたら記録**」を押します。記録後は「**同じ素体で次の服を着る**」から続けられます。

> [!NOTE]
> 4 アングル描画・視覚 QA 生成・VRChat SDK への引き渡しの実環境での通し動作は**実験的**です。確認画面の表示契約と境界カードは隔離 fixture で実測済みです。詳細は [docs/feature-guarantee.md](docs/feature-guarantee.md) を参照してください。

### 詳細・実験タブ（上級者向け・ログ・実験機能）

![詳細・実験タブ](docs/ux/screenshots/advanced-1280x720.png)

主画面には Step 1〜3 と境界・エラーカードだけを置き、次の要素は「**詳細・実験**」タブに分離しています。

- 生ログ、前回のエラーログ、環境診断・修復、バージョン情報
- 色・BlendShape・Toggle・Prefab 調整、MochiFitter プロファイル、問題と対処の履歴
- 比較スタジオ、表情プリセット撮影、おすすめコーデ、ローカル URL ダウンロード予約（`download-queue.json` への記録のみで、自動通信・ブラウザ起動・ダウンロードは行いません）
- **Face Emo 自動設定は実験的・任意**: 主画面の必須条件・販売必須条件ではありません。既存の Face Emo 設定済み資産は自動で上書き・削除せず保全します。

---

## 困ったときの画面内修復・更新・旧版戻し・アンインストール

トラブルが起きてもコマンド操作は不要です。画面内の案内に沿って対処できます。

| 状況 | 操作 | データの扱い |
| --- | --- | --- |
| BOOTH の衣装が一覧に反映されない | 主画面上部の「**再同期**」を押す | 保存先のカタログを再同期します |
| 孤立した `.meta` などで処理が止まった | エラーカードの「**再診断して修復**」を押す。孤立ファイルが残る間はブロックが維持され、ファイル削除後に再診断すると回復します | 原因と再開条件を表示し、購入資産は変更しません |
| 原因を調べて問い合わせたい | 主画面の「**詳細・実験でログを見る**」、または「**詳細・実験**」タブの「**前回のエラーログ**」を確認する | 共有前に個人フォルダ名などが含まれないかご確認ください |
| 最新版へ更新する／旧版へ戻す | 希望バージョンの `KaihenFactory-Setup.exe` を実行して上書きする | 設定・BOOTH 資産・Unity・改変履歴はそのまま保持されます |
| アプリを削除（アンインストール）する | Windows の「**設定 > アプリ**」から KaihenFactory を削除する | **アプリ本体だけ削除**され、購入資産・履歴・`KaihenFactoryData` は残ります |

サポート窓口・問い合わせ手順の詳細は [SUPPORT.md](SUPPORT.md) をご覧ください。

---

## 現在の対応範囲と外部ゲート

- **保証する範囲・実験的範囲・非対応範囲の正本**: [docs/feature-guarantee.md](docs/feature-guarantee.md)
- **Step D の実測と画面証跡**: [docs/ux/ux-evidence.md](docs/ux/ux-evidence.md)
- **本人操作が必須な工程**: BOOTH の購入・認証・ダウンロード（BOOTH Library Manager）、Unity ライセンス認証（Unity Hub）、VRChat へのログイン・試着・Upload 実行・公開設定変更（VRChat SDK 公式画面）。
- **外部公開前の最終確認**: 実アセットでの通し実測、VRChat 実機着用テスト（Windows / Quest / iOS）、初見の人間による実地観察、`[要確定]` の商業・法務項目の確定は [販売可否・最終合格判定 (docs/release-readiness.md)](docs/release-readiness.md) にまとめています。

---

## ライセンス・関連ドキュメント

- 利用規約・許諾ドラフト: [TERMS.md](TERMS.md) / インストーラー収録 EULA: [installer/EULA-ja.txt](installer/EULA-ja.txt)
- 同梱ガイド（ポータブル版・インストーラー版収録）: [installer/README-ja.txt](installer/README-ja.txt)
- 購入者サポート方針: [SUPPORT.md](SUPPORT.md)
- 機能保証一覧（正本）: [docs/feature-guarantee.md](docs/feature-guarantee.md)
- 体験設計: [docs/ux/ux-blueprint.md](docs/ux/ux-blueprint.md)
- BOOTH 商品ページ完成稿: [docs/booth-listing.md](docs/booth-listing.md)
- 販売可否・最終合格判定書: [docs/release-readiness.md](docs/release-readiness.md)
- 開発・ビルド・保守手順（開発者向け）: [docs/development.md](docs/development.md) / [設計方針 (MISSION.md)](MISSION.md)

<details>
<summary>キービジュアルおよび画面素材のクレジット</summary>

- [docs/key-visual.webp](docs/key-visual.webp) は [Haku/ハク（MITUBAのクローバー、CC0）](https://booth.pm/ja/items/8214054) をモチーフにしたイメージイラストであり、実アプリの 3D レンダリング結果ではありません。
- [docs/screenshots/01..04.webp](docs/screenshots/01-initial-setup.webp) および [docs/media/](docs/media/booth-showcase.webp) の画像は、実アプリ画面を合成用の匿名サンプルデータで撮影したものです。第三者の有料アセットや個人環境情報は含まれません。
- [docs/ux/screenshots/](docs/ux/screenshots/) の PNG は、Step D の隔離した合成 fixture で実アプリを操作して撮影した画面証跡です。個人環境のパス・購入資産・アカウント情報は含みません。

</details>
