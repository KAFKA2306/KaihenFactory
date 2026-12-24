# KaihenFactory BOOTH 商品ページ完成稿

> [!IMPORTANT]
> 本書は BOOTH 商品ページへそのまま転記して使用できる完成稿です。
> 公開前に `[要確定: ...]` のプレースホルダーをオーナーが確定・記入してください（`TERMS.md`・`installer/EULA-ja.txt` と同一の確定値に揃えます）。
>
> 機能の保証範囲は [docs/feature-guarantee.md](feature-guarantee.md) を正本とし、Step D の実測・画面証跡は [docs/ux/ux-evidence.md](ux/ux-evidence.md) を参照してください。本書は正本より強い保証をしません。

---

## 商品基本情報（BOOTH 管理画面入力項目）

- **商品名**: KaihenFactory ― Unity を開かずに選ぶだけ！VRChat アバター改変ツール（Windows 11）
- **価格**: `[要確定: 販売価格（例: ¥X,XXX）]`
- **販売形式**: ダウンロード販売（デジタル商品 / BOOTH 専売プロプライエタリ）
- **販売者名義**: `[要確定: ショップ名・著作権者名義]`
- **カテゴリ**: 3Dツール・システム / VRChat向けユーティリティ
- **配布ファイル**:
  - `KaihenFactory-Setup.exe`（推奨：ダブルクリック導入用 Windows インストーラー）
  - `KaihenFactory-0.1.0-windows-x64-portable.zip`（展開するだけで使えるポータブル版）
  - `SHA256SUMS.txt` / `sbom.spdx.json` / `THIRD_PARTY_LICENSES.txt`（ハッシュ検証・部品表・第三者ライセンス表記）

---

## 掲載メディア配置順（すべて同梱の公開済み素材）

1. **サムネイル／メイン商品画像**: [docs/media/booth-showcase.webp](media/booth-showcase.webp)
2. **イメージキービジュアル**: [docs/key-visual.webp](key-visual.webp)
3. **改変工程 & 4アングル Before/After 画像**: [docs/media/before-after-comparison.webp](media/before-after-comparison.webp)
4. **紹介動画（BOOTH 商品説明 / X(Twitter) 掲載用）**: [docs/media/kaihenfactory-intro.mp4](media/kaihenfactory-intro.mp4)（またはプレビューアニメーション [docs/media/kaihenfactory-intro.webp](media/kaihenfactory-intro.webp)）
5. **実画面ステップ画像（Step D の隔離合成 fixture で撮影した現行 UI 証跡）**:
   - [first-run.png](ux/screenshots/first-run.png)（初回起動：保存先選択）
   - [step-1-avatar.png](ux/screenshots/step-1-avatar.png)（Step 1：素体選択）
   - [step-2-ready-free.png](ux/screenshots/step-2-ready-free.png) / [step-2-ready-paid.png](ux/screenshots/step-2-ready-paid.png) / [step-2-adapt-free.png](ux/screenshots/step-2-adapt-free.png) / [step-2-adapt-paid.png](ux/screenshots/step-2-adapt-paid.png)（Step 2：4 区分衣装）
   - [step-3-review.png](ux/screenshots/step-3-review.png) / [step-3-boundary.png](ux/screenshots/step-3-boundary.png)（Step 3：確認・送信前の境界）
   - [advanced-1280x720.png](ux/screenshots/advanced-1280x720.png)（詳細・実験タブ）
   - すべての証跡は [docs/ux/screenshots/](ux/screenshots/) にあります。個人環境のパス・購入資産・アカウント情報は含みません。

---

## 商品説明文（BOOTH 転記用テキスト）

```markdown
# 改変は、GUI で選ぶだけ。
Unity の画面操作やコマンド入力を知らなくても、BOOTH で買った素体と衣装を選び、VRChat で着るまでを 1 つの画面で案内します。

---

## こんなお悩みを解決します
- 「BOOTH で衣装を買ったのに、Unity を開いた瞬間にどこを触ればいいか分からなくなった」
- 「対応衣装と非対応衣装（MochiFitter 変換）を同じコーデで一緒に着せたい」
- 「アップロード前に、背中や足元・貫通がないか確認したい」
- 「どの衣装がどのアバターに合うか、手持ちの BOOTH フォルダから探すのが大変」

KaihenFactory なら、プログラミング・PowerShell・コマンド入力は **0 回**。
インストールから保存先設定、衣装選択、確認、公式画面での送信まで、日本語の画面ボタンだけで進められます。

---

## かんたん 3 ステップの使い方

### 初回起動時：保存先を選ぶ
`KaihenFactory-Setup.exe` をダブルクリックして起動すると、「はじめに: 保存先を選ぶ」の案内カードが表示されます。
「BOOTHフォルダを選ぶ…」と作業フォルダ（「既定の作業フォルダを使う」または「作業フォルダを選ぶ…」）を選ぶと、初期同期が始まり、完了後に主画面へ進みます。
Unity の環境診断・修復や `vrc-get` の自動導入、詳しい設定は「詳細・実験」タブにまとまっています。

### Step 1：素体を選ぶ
主画面の「STEP 1 — どの素体で着る？（Unityは開きません）」で、登録済みの素体カードを選んで「この素体で着る」を押します。
新しい素体は「素体を登録する」から追加でき、次回以降は同じ素体を再利用できます。

### Step 2：4 区分から衣装を選ぶ
「STEP 2 — どの服を着る？」には、次の 4 区分タブがあります。
- **通常無料** / **通常有料**
- **MochiFitter無料対応** / **MochiFitter有料対応**

カードには区分・所持状態・費用ラベルが表示されます。
- 所持済みの通常無料: 「無料・今すぐ」＋「この服で着る」
- 未所持の通常無料: 「無料・BOOTHで入手」＋「BOOTHで購入」
- 所持済みの通常有料: 「有料・所持済み」＋「この服で着る」
- 未所持の通常有料: 「有料・BOOTHで購入」＋「BOOTHで購入」
- MochiFitter 対応: 「MochiFitter変換（無料／有料プロファイル）」＋変換元・変換先の注記

区分内の検索欄で、選択中の区分だけを絞り込めます。対応や費用が未確認、または非対応の衣装は自動で進めず、区分タブ外の共通一覧にある「理由を見る」で停止理由を確認できます。

### Step 3：自動準備・確認・公式送信
「STEP 3 — 自動で準備して確認します（Unity編集画面は表示しません）」で、日本語の視覚 QA 要約・確認角度・表情プレビューが無い場合の理由・警告を確認します。
問題がなければ「着せ替えを確認」を押し、送信前の外部確認（Unity ライセンス・VRChat ログイン・公開範囲）を公式画面でご本人が行います。
「VRChat SDKで開く」で Unity を開き、VRChat SDK の Builder でご本人が「Build & Publish」を押して送信します。KaihenFactory はアップロードしません。送信に成功したら Unity で記録し、「送信結果を再照合」、VRChat 内で実際に着用できたら「VRChatで実際に着用できたら記録」→「同じ素体で次の服を着る」で続けられます。

---

## 現在の保証範囲（正本: docs/feature-guarantee.md）

KaihenFactory は、実測・回帰テスト・CI の有無に応じて機能を 3 つに分類しています。

- **保証する（確実にできる: 実機検証＋回帰テスト＋CI あり）**
  初回の保存先選択と同期、Step 1 の素体選択、Step 2 の 4 区分衣装表示・所有状態と一致する費用ラベル・未確認/非対応の停止と理由表示・区分内検索、再編集バナー、Step 3 の確認画面表示契約（日本語の視覚 QA 要約・表情なし理由・「外観OK（CAU準備完了へ）」）、4 境界カードと送信対象確認モーダル、孤立 `.meta` からの「再診断して修復」、詳細・実験タブへの分離、公開メタデータのみの dbt 対応辞書、既存の Face Emo 設定済み資産の保全。
- **実験的（できたことがある）**
  実アセットでの通常適用、MochiFitter 変換・混在コーデの実行、4 アングル描画・視覚 QA 生成、Face Emo 自動初期設定（任意。販売必須条件ではない）、比較スタジオ、表情プリセット撮影、おすすめ提案、URL ダウンロード予約（ローカル記録のみ）、詳細・実験タブの上級編集。実アセット・実 Unity・実 BOOTH・実 VRChat での通し実測は未実施です。
- **非対応・未完成（できてない）**
  旧 3 ペイン主画面や旧初回導線、削除済みの主画面ボタン、BOOTH の自動購入・自動ダウンロード、各種認証・ログイン・送信・着用の代行、外部 AI API を使う自動微調整。

> **実機検証の範囲**: Step D の検証は、隔離した合成 fixture（偽のユーザー環境、合成カタログ・プレビュー画像）で実アプリを操作したものです。実 BOOTH 購入、実アセットでの Unity Batchmode 実行、実 VRChat へのアップロード・実機着用はまだ行っていません。

---

## 安心の非破壊・0 トークン設計
- **購入資産を壊しません**: BOOTH の `.unitypackage` や元 Prefab を直接書き換えず、安全な複製（Prefab Variant）として生成します。既存の Face Emo 設定済み資産は自動処理で上書き・削除しません。
- **更新・旧版戻し・アンインストールでもデータはそのまま**: ソフトを更新しても削除しても、設定・BOOTH 購入資産・Unity プロジェクト・改変履歴は端末内に安全に残ります。
- **通常操作の追加費用 0 円（0 トークン）**: カタログ同期、提案生成、外観検査に外部 AI API 課金は一切発生しません。
- **本人操作を尊重**: BOOTH ログイン・購入・DL、Unity ライセンス認証、VRChat ログイン・Upload は、必ず公式アプリ上でご本人が行います。
- **Face Emo 自動設定は実験的・任意**: 自動初期設定は主画面の必須条件ではなく、「詳細・実験」タブ内の任意機能です。既存設定の保全は保証範囲です。

---

## 動作環境・別途ご準備いただくもの
- **対応 OS**: Windows 11（64bit）
- **BOOTH Library Manager**（無料・公式ツール：購入商品のダウンロードに使用）
- **Unity Hub & Unity 2022.3.22f1**（無料 Personal ライセンス可。Quest 用は `Android Build Support`、iOS 用は `iOS Build Support` も導入してください）
- **vrc-get**（MIT ライセンス・v1.9.2：必要な場合は「詳細・実験」タブの診断・修復から「vrc-get を自動導入」で導入できます）
- **お好みのアバター・衣装・ツール類**（非対応衣装を変換する場合は MochiFitter をご自身で所持している必要があります）

※ Python・Git・Visual Studio などの開発ツールは一切不要です。

---

## よくある質問（FAQ）

**Q. 本当にコマンド（黒い画面）を入力せずに使えますか？**
はい。導入、保存先選択、同期、衣装選択、確認、エラー復旧まですべて画面のボタン操作だけで進められます。

**Q. 起動時に「Windows によって PC が保護されました」と出ました。安全ですか？**
本ビルドは暫定的にコード署名を付与していないため、Windows SmartScreen が表示される場合があります。同梱の `SHA256SUMS.txt` および配布ページのビルド来歴証明（Build Provenance）でファイルが改ざんされていないことを確認したうえで、「詳細情報」→「実行」から起動できます。

**Q. 途中で止まったり失敗したりしたら、やり直しが大変ですか？**
孤立した `.meta` などで止まった場合は、主画面のエラーカードに原因・再開条件と「再診断して修復」「フォルダを開く」「詳細・実験でログを見る」が表示されます。孤立ファイルが残る間はブロックが維持され、ファイルを削除してから再診断すると通常画面へ回復します（隔離 fixture で実測済み）。

**Q. クレジットカードや VRChat のパスワードをこのアプリに入力しますか？**
いいえ、一切入力しません。BOOTH・Unity・VRChat へのログインとアップロードは、すべて各公式アプリ画面上でご本人が直接行います。

**Q. アップロード前のアバターを自分だけでテスト試着できますか？**
VRChat のアップロード権限（New User 以上）がまだない場合でも、Unity で `Build & Test` を使って自分だけのローカル試着を行えます。KaihenFactory は 4 アングル確認とアップロード準備を補助しますが、実アセットでの 4 アングル描画・VRChat SDK への引き渡しの通し動作は現時点では実験的です。

**Q. Face Emo の設定は自動でされますか？**
自動初期設定は「詳細・実験」タブ内の実験的・任意機能であり、販売必須条件や主画面の前提ではありません。既存の Face Emo 設定があるアバターでは、その設定を自動で上書き・削除しません。

---

## 利用規約・ライセンス・サポート
- 本ソフトウェアは **BOOTH 専売のプロプライエタリソフトウェア** です（無断再配布・共有・転売禁止）。
- 利用規約: 同梱の `EULA-ja.txt` および配布資料の `TERMS.md` をご確認ください。
- 第三者 OSS ライセンス表記: 同梱の `THIRD_PARTY_LICENSES.txt` / `sbom.spdx.json` に収録しています。
- お問い合わせ窓口: `[要確定: BOOTHショップメッセージ / 専用サポートURL / メールアドレス]`
- 返金・キャンセル規定: `[要確定: デジタル商品のため原則返金不可・起動不能等重大不具合時の対応条件]`
```

---

## 公開前オーナー確定チェックリスト（`[要確定]` 一覧）

- [ ] 販売価格の決定（[docs/booth-listing.md](booth-listing.md)）
- [ ] 販売者・著作権者名義の記入（[TERMS.md](../TERMS.md), [installer/EULA-ja.txt](../installer/EULA-ja.txt), [docs/booth-listing.md](booth-listing.md)）
- [ ] お問い合わせ窓口・対応方針の確定（[TERMS.md](../TERMS.md), [installer/EULA-ja.txt](../installer/EULA-ja.txt), [SUPPORT.md](../SUPPORT.md), [docs/booth-listing.md](booth-listing.md)）
- [ ] 準拠法・返金規定の確定（[TERMS.md](../TERMS.md), [installer/EULA-ja.txt](../installer/EULA-ja.txt), [docs/booth-listing.md](booth-listing.md)）
- [ ] 配布パッケージの SHA-256 値の BOOTH ページ転記（`SHA256SUMS.txt`）
