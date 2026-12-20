# Light Limit Changer 1.14.4 の NDMF ビルド時 `NullReferenceException`（Unity Batchmode）

## 症状

KaihenFactory の通常適用（Unity Batchmode + NDMF）で、アバターに Light Limit Changer (LLC) の設定が含まれると、NDMF の `AvatarProcessor.ProcessAvatar` 実行中に次の箇所で停止することがあります。

```text
NullReferenceException: Object reference not set to an instance of an object
  io.github.azukimochi.Utils..cctor () (at Packages/io.github.azukimochi.light-limit-changer/Editor/Utils.cs:13)
```

KaihenFactory は標準調整として公式 LLC プレハブを自動追加するため（`unity/Editor/Batch.cs` の `ApplyStandardAdjustments`、LLC 設定が既にない場合）、LLC 1.14.4 を使う通常の新規生成で再現し得ます。

## 原因（上流パッケージ側）

KaihenFactory が固定している LLC 1.14.4（`unity/package.json` の `io.github.azukimochi.light-limit-changer: "1.14.4"`）のソースを確認したところ、原因は上流パッケージにあります。

- 上流リポジトリ: `Azukimochi/LightLimitChangerForMA` タグ `1.14.4`
- 配布 ZIP: `https://github.com/Azukimochi/LightLimitChangerForMA/releases/download/1.14.4/io.github.azukimochi.light-limit-changer.1.14.4.zip`
- ZIP SHA-256: `99d564dc03bc7412064a94708ee8e008d1f764d5ec62ba2e40eeeb9b7b4ac9b0`

根拠となる一次ソース:

1. `Editor/Utils.cs:11-27` — `internal static class Utils` の静的フィールド初期化子と静的コンストラクタが、ビルド処理でも使われるクラスに Editor GUI 専用の `GUIStyle` を直結しています。

   ```csharp
   private static GUIStyle Bluestyle = new GUIStyle(EditorStyles.foldout)
   {
       fontStyle = FontStyle.Bold,
       fontSize = 14,
   };
   static Utils()
   {
       Bluestyle.focused.textColor = EditorStyles.linkLabel.focused.textColor;
       ...
   }
   ```

   `EditorStyles.foldout`（および `EditorStyles.linkLabel`）は Editor のスキン初期化に依存し、ドメインリロード中・Batchmode では null になることがあります。Unity 公式の既知問題 UUM-3423（"NullReferenceException is thrown on compilation when EditorStyles.foldout is called"、Won't Fix）と同じクラスの問題です。

2. `Editor/NDMF/PluginDefinition.cs` — LLC は `BuildPhase.Transforming` に 7 パスの NDMF プラグインを登録しています。
3. `Editor/NDMF/Passes.CollectTargetRenderersPass.cs:73` — ビルドパスが `p.propertyType.IsNeedToEnterChildren()` を呼び出します。これは `Utils.cs` の拡張メソッドであり、`Utils` 静的コンストラクタを発火させます。
4. `Editor/NDMF/Passes.FinalizePass.cs:139` — 同様に `component.Destroy()` 拡張メソッド（`Utils.cs`）を呼び出します。
5. `Editor/Utils.cs:250,263` の `Bluestyle` 使用箇所は設定エディタの GUI 表示のみですが、静的コンストラクタは NDMF パスからクラスへ触れた時点で実行されます。

つまり、Editor GUI 専用の `EditorStyles` 初期化がビルド時の拡張メソッド呼び出し経由で実行されることが根本原因です。

## 影響

- NDMF ビルドが LLC のパスで `NullReferenceException` になり、CAU 登録・アップロードへ進めません。
- KaihenFactory は既存ファイルを上書きせず安全停止し、診断ログを残します（成功として扱いません）。
- 上流パッケージのコードを変更しない限り、KaihenFactory 側から `Utils` の静的コンストラクタ発火を回避することはできません。また、`Packages/` 配下の導入済みパッケージを書き換えることはアップデート検証・保全の前提に反するため行いません。

## 回避策（利用者向け・安全な範囲）

1. **Unity Editor の対話モードで確認する**: プロジェクトを Unity Editor で開き、該当アバターを手動でビルド/アップロード確認する（Batchmode ではなく Editor GUI では `EditorStyles` が初期化済みの場合があります）。
2. **LLC 設定を外して生成する（機能を失うことを理解した上で）**: 対象アバターまたは衣装から Light Limit Changer の設定コンポーネントを手動で外し、LLC の明るさ変更機能を使わない選択をします。KaihenFactory は生成時に公式 LLC プレハブを自動追加するため、標準調整を通す場合はこの回避策だけでは不十分です。
3. **上流の修正版を待つ / 固定バージョンを見直す**: 上流で `Bluestyle` を遅延初期化（GUI 描画時のみ）するか、拡張メソッドを GUI 非依存のクラスへ分離した版がリリースされた場合に、KaihenFactory の `unity/package.json` と検証を更新して切り替える。
4. `Packages/io.github.azukimochi.light-limit-changer/Editor/Utils.cs` を手元で書き換えることは推奨しません（パッケージ同一性が壊れ、KaihenFactory の埋め込みパッケージ競合検出や上流更新の妨げになります）。

## 上流への引き継ぎ

以下を添えて `Azukimochi/LightLimitChangerForMA` へ報告するのが適切です。

- 対象バージョン: `1.14.4`（ZIP SHA-256 上記）および Unity `2022.3.22f1` / NDMF `1.14.8` / Modular Avatar `1.18.7`
- 再現手順: Unity Batchmode で NDMF の `AvatarProcessor.ProcessAvatar` を実行し、`io.github.azukimochi.LightLimitChangerSettings` を含むアバターをビルドする
- スタックトレース: `io.github.azukimochi.Utils..cctor ()` → `Editor/Utils.cs:13`（`new GUIStyle(EditorStyles.foldout)`）
- 併記する一次根拠: `Editor/Utils.cs:11-27`、`Editor/NDMF/Passes.CollectTargetRenderersPass.cs:73`、`Editor/NDMF/Passes.FinalizePass.cs:139`、Unity issue UUM-3423
- 提案する修正: `Bluestyle` を GUI 描画時のみ遅延初期化する（別の GUI 専用クラスへ分離する）、または NDMF パスが使う拡張メソッドを `EditorStyles` を参照しないクラスへ移動する

## KaihenFactory 側の状態

- 本ドキュメント作成時点では、上流パッケージを変更せずに安全に修正できる KaihenFactory 側の変更はありません。
- KaihenFactory は LLC 1.14.4 を固定しており、再発時は失敗として記録し、既存の出力や設定を書き換えずに停止します。
