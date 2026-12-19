# KaihenFactory BOOTH 商品ページ完成稿

> [!IMPORTANT]
> 本書は BOOTH 商品ページへそのまま転記して使用できる完成稿です。  
> 公開前に `[要確定: ...]` のプレースホルダーをオーナーが確定・記入してください（`TERMS.md`・`installer/EULA-ja.txt` と同一の確定値に揃えます）。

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
5. **実画面ステップ画像（必要に応じて追加掲載）**:
   - [01-initial-setup.webp](screenshots/01-initial-setup.webp)（初回設定・環境自動診断）
   - [02-main-dressup.webp](screenshots/02-main-dressup.webp)（素体優先・クローゼット選択）
   - [03-proposals-and-mixed.webp](screenshots/03-proposals-and-mixed.webp)（混在コーデ・0トークン提案）
   - [04-four-angle-qa.webp](screenshots/04-four-angle-qa.webp)（4アングル試着・CAU準備完了）

---

## 商品説明文（BOOTH 転記用テキスト）

```markdown
# 改変は、GUI で選ぶだけ。
Unity の画面操作やコマンド入力を知らなくても、BOOTH で買ったアバターと衣装を組み合わせて VRChat で着るまでを 1 つの画面で案内します。

---

## こんなお悩みを解決します
- 「BOOTH で衣装を買ったのに、Unity を開いた瞬間にどこを触ればいいか分からなくなった」
- 「対応衣装と非対応衣装（MochiFitter 変換）を同じコーデで一緒に着せたい」
- 「アップロード前に、背中や足元・貫通がないか 4 方向からサクッと確認したい」
- 「どの衣装がどのアバターに合うか、手持ちの BOOTH フォルダから探すのが大変」

KaihenFactory なら、プログラミング・PowerShell・コマンド入力は **0 回**。
インストールから環境チェック、コーデ作成、4 アングル確認まで、すべて日本語の画面ボタンだけで進められます。

---

## かんたん 3 ステップの使い方

### Step 1：ダブルクリックして保存先を選ぶだけ
`KaihenFactory-Setup.exe` をダブルクリックして起動し、画面の「環境・詳細」から BOOTH の保存フォルダを選ぶだけ。
必要なパッケージ管理ツール（`vrc-get`）の導入や Unity の設定チェックも、画面内の「vrc-get を自動導入」「足りない準備を自動修復」ボタンから行えます。

### Step 2：クローゼットからアバターと衣装を選ぶ
右の「クローゼット」から手持ちのアバターと衣装・髪型・小物をクリックして追加します。
- 改変用素体（`_kisekae` / `_sotai` など）を自動で優先表示
- アイテムごとに「**通常適用（Modular Avatar。著者MA設定が無い・不十分な衣装も Setup Outfit/Merge Armature を自動適用）**」と「**MochiFitter 変換**」を個別に選べる混在コーデ対応
- **FaceEmo を常時初期設定**: FaceEmo 未設定のアバターにもランチャー・コンポーネント・表情メニュー/FX を自動設定（既存設定は保持）
- まだ試していない手持ち衣装の「**0 トークンおすすめコーデ**」や「**無料 BOOTH 対応候補**」も画面内で探せます

### Step 3：4 アングル確認 → Unity (CAU) でアップロード！
「4アングル試着を作成」を押すと、正面・斜め・背面・足元の 4 方向画像とフィット検査（ボーン未結合・Error Shader・接地・被覆漏れ）を自動で生成します。
画像を見て「外観OK」を押したら、「Unity (CAU) を開く」から Unity 上の VRChat SDK でご本人がログインして Upload を押すだけ！

---

## 安心の非破壊・0 トークン設計
- **購入資産を壊しません**: BOOTH の `.unitypackage` や元 Prefab を直接書き換えず、安全な複製（Prefab Variant）として生成します。
- **更新・旧版戻し・アンインストールでもデータはそのまま**: ソフトを更新しても削除しても、設定・BOOTH 購入資産・Unity プロジェクト・改変履歴は端末内に安全に残ります。
- **通常操作の追加費用 0 円（0 トークン）**: カタログ同期、提案生成、4 アングル検査に外部 AI API 課金は一切発生しません。
- **本人操作を尊重**: BOOTH ログイン・DL、Unity ライセンス認証、VRChat ログイン・Upload は、必ず公式アプリ上でご本人が行う安全な設計です。

---

## 動作環境・別途ご準備いただくもの
- **対応 OS**: Windows 11（64bit）
- **BOOTH Library Manager**（無料・公式ツール：購入商品のダウンロードに使用）
- **Unity Hub & Unity 2022.3.22f1**（無料 Personal ライセンス可。Quest 用は `Android Build Support`、iOS 用は `iOS Build Support` も導入してください）
- **vrc-get**（MIT ライセンス・v1.9.2：アプリ内の「vrc-get を自動導入」ボタンから導入できます）
- **お好みのアバター・衣装・ツール類**（非対応衣装を変換する場合は MochiFitter をご自身で所持している必要があります）

※ Python・Git・Visual Studio などの開発ツールは一切不要です。

---

## よくある質問（FAQ）

**Q. 本当にコマンド（黒い画面）を入力せずに使えますか？**
はい。導入、初期診断、ツール準備、改変実行、4 アングル確認、エラー復旧まですべて画面のボタン操作だけで完結します。

**Q. 起動時に「Windows によって PC が保護されました」と出ました。安全ですか？**
本ビルドは暫定的にコード署名を付与していないため、Windows SmartScreen が表示される場合があります。同梱の `SHA256SUMS.txt` および配布ページのビルド来歴証明（Build Provenance）でファイルが改ざんされていないことを確認したうえで、「詳細情報」→「実行」から起動できます。

**Q. 途中で止まったり失敗したりしたら、やり直しが大変ですか？**
失敗時は画面上部に原因が表示され、「安全に中断を取り消して再開」「再診断して修復」ボタンから安全に復帰できます。入力したコーデの予約も消えません。

**Q. クレジットカードや VRChat のパスワードをこのアプリに入力しますか？**
いいえ、一切入力しません。BOOTH・Unity・VRChat へのログインとアップロードは、すべて各公式アプリ画面上でご本人が直接行います。

**Q. アップロード前のアバターを自分だけでテスト試着できますか？**
はい。VRChat のアップロード権限（New User 以上）がまだない場合でも、Unity で `Build & Test` を使って自分だけのローカル試着を行えます。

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
