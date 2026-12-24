# 公開 GPLv3 アドオンのソース監査（4 処理の所在）

- 対象: [Mega-Gorilla/MochiFitter-BlenderAddon-kai](https://github.com/Mega-Gorilla/MochiFitter-BlenderAddon-kai) のソースのみ。監査したコミット: `ee1327b`（2026-12-24 時点の default branch）。行番号はこのコミットに対応する。
- 範囲外: ベンダー DLL（`scripts/unity-addon-installer/dist/MochiFitterPatcher.dll`）と `deps/` のバイナリは解析していない。逆コンパイル、DLL 解析、非公開部分の推測による補完はしていない。ライセンス本文（ベンダー契約書）は未読。
- 目的: 変形の 4 処理（制御点の変形前後の抽出、ソースメッシュ距離のフォールオフ、適用側の kNN（k=27）補間、ポーズ差分）について、公開ソースに書かれているかを行番号つきで確認する。
- 第三者データは含めない。ここに書くのは行番号、式、処理の要点だけ。

## 1. 結論の表

| # | 処理 | GPL ソースに有るか | 所在（`ee1327b`） | 要点 |
|---|---|---|---|---|
| 1 | 制御点の変形前後の抽出 | **有る** | `MochiFitter-BlenderAddon/SaveAndApplyFieldAuto.py` L3792–3930（関数 `export_rbf_temp_data` L3690） | 基準は開始シェイプキー値で評価した頂点、変形後は同ステップ値で評価した頂点。どちらもワールド変換して保存する |
| 2 | ソースメッシュ距離によるフォールオフ | **有る（2 系統、基準と距離の定義が異なる）** | Blender 側: `SaveAndApplyFieldAuto.py` L994–1038（距離）、L1041–1057（smoothstep）、L1174–1200（適用）、L1312–1316（呼び出し）、L1752–1756（基準の選択）。保存用: `rbf_multithread_processor.py` L437–470（距離）、L526–552（適用）、L898–903（呼び出し） | 「ソース全体のメッシュ」が基準になるのは Blender 側で `selected_only` が偽のときだけ。保存用 processor は渡された制御点までの頂点距離 |
| 3 | 適用側の kNN 補間（k=27） | **式は有る。k=27 は実効していない** | 適用: `retarget_script2_14.py` L6200–6405、L7264–7382（k を 8 に固定: L7365, L7378）、`SaveAndApplyFieldAuto.py` L2119–2160（k=8: L2139） | 公開ソースで適用に使われる近傍数は **8**。27 は保存メタデータ（`kdtree_query_k`）と未使用の関数（`batch_process_vertices` L6407–6453、`k=27` を直書き、呼び出しなし）にだけ現れる |
| 4 | ポーズ差分 | **有る** | 保存: `SaveAndApplyFieldAuto.py` L192–266（式 L228–245、JSON L250–259、書き出し L263）、オペレーター L3305–3376。適用: `retarget_script2_14.py` L3280–3291、L3425–3436、L3865–3880 | `delta = world_matrix @ base_world⁻¹`。適用時は逆行列を取る場合がある（L3288） |

名指しで「無い」と言えるもの（公開ソースに無い。コードではなく、ユーザーが用意するアセットか、閉じたバイナリ・閉じた側の出力）:

- シェイプキーの頂点オフセットの中身。Blender 上でユーザーが作るアセットで、コードには無い。
- 頂点グループの重み値（`exclude_min` / `exclude_max` など）。アセット。
- 完成プロファイルの `avatar_data_*.json` と `config_*.json` の書き出し。公開ソースはこれらを**読む**だけで、書く処理は無い（§5）。
- ベンダー DLL（`MochiFitterPatcher.dll`）の中身。本リポジトリの C# ソース（`scripts/unity-addon-installer/build/MochiFitterPatcher.cs`）はパッチ導入の API のみで、変形計算のキーワード（pose / rbf / field）は含まれない。DLL は未解析。
- 変形後の頂点座標そのものの正解。公開ソースにも検証用データは無い（検証は別途 [playbook §9](mochifitter-profile-playbook.md) を参照）。

## 2. 処理ごとの詳細

### 2.1 制御点の変形前後の抽出（有る）

- 選択: `rbf_bbox_scale_factor` で拡張したバウンディングボックス内の頂点（L3793, 定義 L634–667）。全頂点を使う場合は L3799。
- 頂点グループによる除外: `filter_control_points_by_vertex_groups`（L1915–1953）。`exclude_min` と `exclude_max` の重みで、`weight_min < step < weight_max` の頂点を除く。
- 基準（変形前）: 評価済みメッシュの頂点（シェイプキー値は開始値）をワールド座標へ変換（L3842–3849）。
- 変形後: シェイプキー値を各ステップ値に設定し、再評価した頂点をワールド座標へ変換（L3873–3890）。
- 法線方向の制御点追加（任意）: `add_normal_control_points_func`（L1111–1172）。
- 重複制御点の除外: `identify_overlapping_control_points_for_shape_keys`（L1436）の結果を使う（L3907–3922）。
- 保存: `control_points_original` / `control_points_deformed` / `selected_indices`（L3925–3930）。

### 2.2 フォールオフ（有る、2 系統）

- 式（両系統共通）: 距離 `d` から `d' = max(d − 0.015, 0)`、`w = min(1, smoothstep(4 d'))`、変位 ← `(1 − w) × 変位`。smoothstep は `3x² − 2x³`（processor L404–412、Blender 側 L1041–1057）。
- Blender 側（Blender 内でシェイプキーを作る経路: `create_shape_key_from_rbf` L1522 → `rbf_interpolation` L1756）:
  - 基準: `selected_only` が真で選択頂点があれば、選択頂点から作った部分メッシュ（L1752）。偽なら元のソースメッシュ全体（L1756 直前の `falloff_source_obj = None` の既定）。
  - 距離: BVH による最近接**面**（L1012–1026）。
  - 結果: フォールオフ後の `target_displacements` を all_field 形式に積み（L1774）、`save_field_data_multi_step` で保存する（L1790）。つまり保存される all_field の変位は**フォールオフ後**の値である。
- 保存用（processor）:
  - 基準: 呼び出し引数の制御点（`source_control_points`、L898–903）。
  - 距離: `KDTree` による最近接**頂点**（L437–470）。
  - 保存: フォールオフ後の値（L913 の返却、L1021 の追加、L1121 の保存）。

**差異**: 基準と距離の定義が 2 系統で違う。Blender 側は（部分メッシュまたは全体の）面距離、processor は制御点の頂点距離。同じ式でも結果が一致しない可能性がある。どちらも保存される変位に効くため、再計算では系統を一つに決める必要がある。

### 2.3 適用側の kNN 補間（式は有る。k は 8）

- 式（適用側）: 最近傍 `k` 点について `w_i = 1 / sqrt(d_i² + ε²)`、正規化、変位 = `Σ w_i δ_i`。ε は保存値（既定 `1e-5`）。さらに頂点ごとの重み `deform_weights` を変位に掛ける（retarget L6371、L6388–6389）。
- 実効する `k`: 多段階ローダー `get_deformation_field_multi_step`（L7264）は `kdtree_query_k` を **8 に固定**している（L7365、L7378）。ファイル内の値（27）を読む処理は、単一ステップローダー `get_deformation_field`（L7215–7262、L7239–7246）にしかない。
- 適用の呼び出し: `retarget_script2_14.py` の L1119–1133（`k=k_neighbors`）、L8462–8481、L9622–9643、L10629 付近。いずれも多段階ローダーの `k`（= 8）。
- 単一ステップローダーの `k` は、頂点グループ用の `create_field_distance_vertex_group`（L5647–5712）で使われる。その関数の既定の `k` は 8（L5647）。
- 同一の式で `k` 固定の実装は、アドオン側の `SaveAndApplyFieldAuto.py` にもある（`k = min(8, N)`、L2139）。
- 未使用: `batch_process_vertices`（`retarget_script2_14.py` L6407–6453）は `k=27` を直書き（L6433）しているが、呼び出しは定義以外に無い。
- docs との対応: `docs/blender-addon/data_formats.md` L236 は `kdtree_query_k` を「現在未使用」と記している。多段階ローダーの挙動と一致する。

**結論**: 公開ソースの適用で使われる近傍数は **8**。`kdtree_query_k = 27` は保存メタデータであり、適用には効いていない。27 で再計算すると、公開ソースの適用とは一致しない。

### 2.4 ポーズ差分（有る）

- 保存（`save_armature_pose`, L192–266）:
  - `world_matrix = armature.matrix_world @ pose_bone.matrix`（L228）
  - `base_world = armature.matrix_world @ bone.matrix_local`（L229）
  - `delta_matrix = world_matrix @ base_world⁻¹`（L231）
  - 位置 `location = head_world_transformed − head_world`（L234–239）
  - JSON には `delta_matrix`、`location`、`rotation`、`scale`、`head_world`、`head_world_transformed`（L250–259）。`delta_matrix` は Unity 側の互換のため必須と注記されている（L248）。書き出しは `json.dump`（L263）。
  - オペレーター: `SAVE_OT_PoseDiff`（L3305–3376）。
- 適用: `add_pose_from_json`（retarget L3160 以降）で `delta_matrix` を読み（L3285）、必要なら逆行列（L3288）、`combined = delta @ current_world`（L3291）。衣装用の `add_clothing_pose_from_json`（L3430–3436）、初期ポーズの `apply_initial_pose_to_armature`（L3865–3880）も同じ式。
- 無い（名指し）: 頂点へのスキニングは Blender の標準機能（アーマチュア変形）に依存する。Unity 側の bind pose の扱いは、本リポジトリのソースには無い。

## 3. 再計算への影響

- 処理 1、2、4 はソースで確認でき、式と行番号が特定できた。
- 処理 3 は、k=27 ではなく k=8 が実効する。27 で再計算すると、公開ソースの適用と一致しない。
- 処理 2 は、Blender 側（面距離、部分メッシュまたは全体）と保存用 processor（頂点距離、制御点）で基準と距離の定義が違う。どちらを正とするかで結果が変わる。
- 頂点単位の正解（変形後の頂点座標）は依然として無い。したがって、再計算結果の検証は引き続き「検証不能」。

## 4. 出典

- [Mega-Gorilla/MochiFitter-BlenderAddon-kai（GPLv3、監査コミット `ee1327b`）](https://github.com/Mega-Gorilla/MochiFitter-BlenderAddon-kai/tree/ee1327b)
- ライセンス: GPLv3（同リポジトリの `LICENSE`）。本ドキュメントは式と行番号を参照するのみで、コードを複製していない。
- 設定ファイルの仕様: `docs/unity-addon/config_format.md`（同リポジトリ。Unity アドオンが生成すると記す。コードでは未確認）。

## 5. ゼロベース再確認（2026-12-24、item 382）

目的: 既存の結論を公開ソースと一次資料だけで読み直す。前提を一つずつ点検した。

### 5.1 前提の点検

| 前提（従来の記述） | 判定 | 根拠 |
|---|---|---|
| 4 処理が再現不能 | **誤り** | 4 処理はいずれも公開ソースに有る（§1）。足りないのは、ソースの外の入力（シェイプキー、頂点グループ、対象アバターのメッシュ）と、完成プロファイルのファイル（`avatar_data_*.json`、`config_*.json`）を書く処理（§5.2 の処理 5） |
| ソースメッシュ距離のフォールオフ | **限定が必要** | ソース全体の基準は Blender 側で `selected_only` が偽のときだけ（§2.2）。保存用 processor は制御点基準 |
| RBF 式は整合 | **限定が必要** | playbook §9.2 の P^T w = 0 の確認は格納形式の整合のみ。カーネル（φ、ε）が正しいことの証拠ではない |
| 頂点単位は検証不能 | 継続 | 正解データが手元に無い（変わらない） |
| 適用の近傍数は 27（playbook §8.2 の記述） | **誤り** | 適用は 8（§2.3） |
| all_field 形式はフォールオフを含まない（playbook §9.3 の初版） | **誤り** | Blender 側は L1774 でフォールオフ後の変位を積み、L1790 で保存する（§2.2） |
| 公開されていない（Unity 側の前処理、playbook §8.2、§8.5） | **誤り** | §9.5 で訂正済み。§8 の記述が残っていた |
| robust-weight-transfer は本体の unitypackage に同梱（playbook §8.5） | **未確認** | GPL 側 README（L72–81）は Unity パッケージからのコピーを求める。手元の unitypackage の一覧（198 件）に BlenderTools は見当たらなかった |

### 5.2 4 処理の表（ソースで確認した行、未記載か、代替手段）

| 処理 | ソースで確認した行 | 未記載か | 代替手段 |
|---|---|---|---|
| 1. 制御点の変形前後の抽出 | `SaveAndApplyFieldAuto.py` L3792–3930、L1915–1953、L1436、L634–667 | 記載あり。シェイプキーの頂点オフセットと頂点グループの重みは、ユーザーのアセット（コードに無い） | 対象アバターのシェイプキーと頂点グループを Blender で用意する |
| 2. ソースメッシュ距離のフォールオフ | Blender 側: L994–1057、L1174–1200、L1752–1756、L1774、L1790。processor 側: L404–412、L437–470、L526–552、L898–903 | 両系統あり。基準（部分メッシュ・全体 ↔ 制御点）と距離（面 ↔ 頂点）が違う | どちらか一方の基準に固定する。選択により結果が変わる（未確定） |
| 3. 適用側の kNN 補間（k=27） | retarget L6200–6284、L7264–7382（k=8 固定: L7365、L7378）、L1119–1133。`SaveAndApplyFieldAuto.py` L2119–2160（k=8: L2139）。dead code L6407–6453（k=27: L6433） | k=27 は適用に無い。27 は保存メタデータと未使用の関数にだけある | 公開ソースに合わせて k=8。閉じた変換器が実際に何近傍を使うかは未確認 |
| 4. ポーズ差分 | `SaveAndApplyFieldAuto.py` L192–266、L263（書き出し）、L3305–3376。retarget L3280–3291、L3425–3436、L3865–3880 | 記載あり。頂点スキニングは Blender 標準機能に依存 | Blender 標準のアーマチュアでポーズを保存する |
| 5. 完成プロファイルの書き出し（`avatar_data_*.json`、`config_*.json`） | 公開ソースは読むだけ: `SaveAndApplyFieldAuto.py` L156、retarget L1525–1540。書く処理は無い | **未記載**（閉じた Unity 側の仕様。`docs/unity-addon/config_format.md` は Unity アドオンが生成すると記すが、コードでは未確認） | 無し（ファイルの形式は docs と既存プロファイルから推定できるが、生成の代替にはならない） |

### 5.3 結論

- 無料で作れるかは**未確定**。公開ソースに 4 処理の式と手順はあるが、完成プロファイルの書き出し（処理 5）が公開ソースに無く、閉じた変換器が出力を受け入れるかも、出力が正しいかも確認できない。規約本文も未読。
- 「作れない」と断定する根拠も無い。判定に必要なのは、(a) 処理 5 の仕様（閉じた Unity 側）、(b) 閉じた変換器での受け入れ試験（ユーザー環境での実行が必要）、(c) 頂点単位の正解データ、(d) 規約本文の確認。
