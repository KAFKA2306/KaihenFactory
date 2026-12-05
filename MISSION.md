# MISSION

利用者の好みと所有資産からVRChatアバターの改変案を自動生成し、選ばれた案を制作・アップロードする。

## 完了条件

1. 利用者が参考画像、要望、提案の採用・却下・修正を入力できる。所有するアバター、衣装、ギミックを取得し、対応関係、組み合わせ、完成イメージ、追加購入品を提示する。
2. 選択された案の資産取り込み、Prefab Variant生成、着せ替え、衣装移植、材質・参照・骨格・BlendShape修復、表情・ギミック維持、視覚・ポーズ確認、SDKビルド、Blueprint登録、アップロードを行う。利用者がVRChatで完成したアバターを使用できる。
3. 利用者が自身のUnityプロジェクトに導入し、Unity Editorから自身の資産で提案・制作・再開を実行できる。配布物に実装、設定仕様、導入手順、サンプルを含める。
4. 元資産と既存Blueprintを保持し、改変前の状態に復元できる。作業対象、結果、失敗原因、次の操作を表示する。購入、外見、アップロード先、公開範囲は利用者が指定する。資産の利用許諾とVRChatの規約に従う。
5. 資産取得、互換性判定、工程管理、定型改変・修復、記録更新をLLM呼び出し0回で実行する。好みの解釈、改変案の生成、未解決の制作上の問題にAIを使う。

継承する制作工程とデータ契約：[avatars2509の制作手順](https://github.com/KAFKA2306/avatars2509/blob/main/Docs/DRESSUP-AUTOMATION-PLAYBOOK.md)、[資産・工程のデータ契約](https://github.com/KAFKA2306/avatars2509/blob/main/Docs/STAR-SCHEMA.md)。

開発・運用：[Kafstyler](https://github.com/KAFKA2306/kafstyler/blob/main/AGENTS.md)。
