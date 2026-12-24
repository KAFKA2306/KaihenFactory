# もちふぃった～ 対応アバターと既存プロファイルの外部調査

確認日: 2026-12-24。公開情報のみ。所有情報は含まない（所有との照合は非公開の成果物で行う）。

## 1. 出典と限界

- **対応一覧（非公式）**: [Mochifitter Avatar Compatibility Database（Google スプレッドシート）](https://docs.google.com/spreadsheets/d/1TD6dmhaX0phnp0ASIxu4zsl_ySf3m6JD81QquI_I5Mw/edit?gid=0)。冒頭に "Updated 7/26, 676 avatars"、元チャート作成者 scud9434（@scud_vrc）への言及。**シートは公式と明記されていない**。4 タブすべてを CSV（`gviz/tq?tqx=out:csv&sheet=<タブ名>`）で全行取得して確認した（確認日 2026-12-24）。
- **676 と 91 の差**: 91 は画面の表示が途中で切れた行数で、シートの誤りではない。メインタブの実データは 676 行（重複名を除くと 670 名）。
- **公式の一覧**: 見つからなかった。公式として確認できるのは、もちふぃった～本体ページに同梱されたプロファイル（しなの・桔梗・マヌカ・ベリル）のみ（[7657840](https://booth.pm/ja/items/7657840)）。
- 「見つからない」は「存在しない」ではない。検索と一覧で網羅できた範囲のみ記載する。

## 2. シートの全タブ（確認日 2026-12-24）

| タブ | 行数 | 内容 |
|---|---|---|
| Compatible Avatars | 676（重複名除くと 670 名） | 対応アバター。Official 489 行、Unofficial 187 行（Status 列の先頭語で分類） |
| Unofficial Profiles | 160（重複名除くと 139 名） | 有志制作プロファイル。Free 101 行、Paid 59 行。作者（Provider）と配布元（Creator）を列で持つ |
| Possible Conversions | 11 | 別プロファイルの併用が前提の組み合わせ（Sena、Miharu、Nao、Yugiri、Snowhavoc、Lethalfreet、Plus Head Avatars、Koume、Clara、Cornet、Umi） |
| Upcoming Avatars | 6 | 対応予定（Maize V2、Nocrencia、Shizuka、Nehail（2026 年予定）、Rushka、Konoka） |

- Status は全 676 行が「Official」「Unofficial」の先頭語を持つ（括弧内は体型名や店名）。Unofficial Profiles タブの Status 列は空で、タブ自体を非公式の区分として扱う。
- 同名のアバターが店や体型違いで複数行あるため、行数とアバター数は一致しない。
- 個々のアバターの一覧は、シートを直接参照する（行ごとに出典URLと取得日を持つ非公開の集計で扱う）。

## 3. 既存プロファイル商品（価格・規約の観測）

詳細は [mochifitter-profile-playbook.md](mochifitter-profile-playbook.md) の §4・§5 を参照。ここでは観測した商品だけを一覧する（確認日 2026-12-24）。

| BOOTH | 対象 | 価格 | 方向 | 規約の要点 |
|---|---|---|---|---|
| [7657840](https://booth.pm/ja/items/7657840) もちふぃった～（本体） | 変換の基盤（同梱プロファイル: しなの・桔梗・マヌカ・ベリル） | ¥2,500 | - | 使用許諾契約書あり |
| [7662461](https://booth.pm/ja/items/7662461) Milfy/Eku 専用 | ミルフィ・エク | ¥600（¥800 上位版、期間限定 ¥300 表示あり） | 両方（Ver2） | 再配布・再販売禁止、営利・非営利の使用可 |
| [7695987](https://booth.pm/ja/items/7695987) Ririka/Mao/Chiyu 専用 | リリカ・真央・ちゆ | ¥600（¥800 上位版） | 順のみ | 同上 |
| [7697801](https://booth.pm/en/items/7697801) Sensei 対応 | Sensei | ¥600 | 両方 | 再配布・自作発言禁止（非公式） |
| [7680751](https://booth.pm/ja/items/7680751) AWEDF 4種 | Euphorika・Velle・Uruki・Mophira | 無料 | 順のみ | 規約節なし（未読扱い） |
| [8325608](https://booth.pm/ja/items/8325608) Featherlin | Featherlin | 無料 | 順のみ | 購入者本人のみ、再配布等禁止（非公式） |
| [8508601](https://booth.pm/ja/items/8508601) Maelstrorca | Maelstrorca | 無料 | 順のみ | 規約節なし（コミュニティ制作） |
| [8516654](https://booth.pm/ja/items/8516654) Wickerbeast | Wickerbeast | 無料 | 順のみ | 規約節なし（ベータ、コミュニティ制作） |
| [8760584](https://booth.pm/ja/items/8760584) Cilia Base | Cilia Base（Sivka 氏の共通素体） | 無料 | 両方 | 変換版の共有・販売・再配布を禁止（2026-08-25 公開、2026-09-09 更新） |

## 4. 未確認事項

- 「Updated 7/26」の年（シートに年の記載なし）
- 上記の多くの商品で、公開日・最終更新日・非公式表記が「not shown」
- 公式の対応一覧の有無（見つからなかった）
- Notion の作者ガイド（取得不能）
