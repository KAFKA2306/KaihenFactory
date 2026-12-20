{{ config(materialized='view') }}

with
meta_ts as (
    select {{ vault_utc_rfc3339('max(ts_ms)') }} as generated_at_utc
    from (
        select max(occurred_at_epoch_ms) as ts_ms from {{ ref('stg_local__events') }}
        union all
        select max({{ vault_norm_epoch_ms('saved_at_ns') }}) as ts_ms from {{ ref('stg_local__requests') }}
    ) t
),
request_slugs_raw as (
    select
        r.*,
        case
            when nullif(trim(regexp_replace(coalesce(selection_id, ''), '[^A-Za-z0-9._-]+', '-', 'g'), '-'), '') in (null, '.', '..')
                then 'req-' || substr(md5(coalesce(selection_id, '')), 1, 8)
            else trim(regexp_replace(coalesce(selection_id, ''), '[^A-Za-z0-9._-]+', '-', 'g'), '-')
        end as base_slug
    from {{ ref('stg_local__requests') }} r
    where r.is_current is true
),
request_pages as (
    select
        r.*,
        case
            when count(*) over (partition by base_slug) > 1 or base_slug != selection_id
                then base_slug || '-' || substr(md5(selection_id), 1, 6)
            else base_slug
        end as slug,
        coalesce(len([x for x in r.items if lower(coalesce(x.fit_mode, '')) = 'mochifitter']), 0) > 0 as has_mf_item,
        nullif(array_to_string(
            list_distinct([
                trim(x.source_character)
                for x in r.items
                if lower(coalesce(x.fit_mode, '')) = 'mochifitter'
                    and nullif(trim(coalesce(x.source_character, '')), '') is not null
            ]),
            ', '
        ), '') as items_mf_source_character,
        nullif(array_to_string(
            list_distinct([
                trim(x.target_character)
                for x in r.items
                if lower(coalesce(x.fit_mode, '')) = 'mochifitter'
                    and nullif(trim(coalesce(x.target_character, '')), '') is not null
            ]),
            ', '
        ), '') as items_mf_target_character,
        nullif(array_to_string(
            list_distinct([
                trim(x.profile_id)
                for x in r.items
                if lower(coalesce(x.fit_mode, '')) = 'mochifitter'
                    and nullif(trim(coalesce(x.profile_id, '')), '') is not null
            ]),
            ', '
        ), '') as items_mf_profile_id
    from request_slugs_raw r
),
role_order as (
    select role_key, sort_rank, role_ja from (values
        ('avatar', 1, 'アバター (Avatar)'),
        ('clothing', 2, '衣装 (Clothing)'),
        ('hair', 3, '髪型 (Hair)'),
        ('accessory', 4, 'アクセサリ (Accessory)'),
        ('item', 5, '汎用アイテム (Item)'),
        ('tool', 6, 'ツール・ギミック (Tool)'),
        ('unknown', 7, '未分類 (Unknown)'),
        ('excluded', 8, '対象外 (Excluded)')
    ) t(role_key, sort_rank, role_ja)
),
product_stats as (
    select
        p.*,
        coalesce(ro.sort_rank, 9) as role_rank,
        coalesce(ro.role_ja, coalesce(nullif(p.selection_role, ''), '未分類 (Unknown)')) as role_label_ja,
        coalesce(len(p.packages), 0) as actual_package_count,
        coalesce((
            select sum(coalesce(len(pkg.prefabs), 0))
            from unnest(p.packages) as t(pkg)
        ), 0) as prefab_count,
        coalesce((
            select count(*)
            from unnest(p.packages) as t(pkg)
            where nullif(trim(coalesce(pkg.inspection_error, '')), '') is not null
        ), 0) as error_package_count
    from {{ ref('mart_products') }} p
    left join role_order ro on ro.role_key = coalesce(nullif(p.selection_role, ''), 'unknown')
    where p.saved is true
),
role_summary_rows as (
    select
        role_rank,
        '| ' || role_label_ja || ' | ' || count(*)::varchar || ' | ' || coalesce(sum(package_count), 0)::varchar || ' | ' || coalesce(sum(prefab_count), 0)::varchar || ' |' as line
    from product_stats
    group by role_rank, role_label_ja
),
asset_role_sections as (
    select
        ps.role_rank,
        '## ' || ps.role_label_ja || chr(10) || chr(10) ||
        '| ID | 商品名 | 選択状態 | パッケージ | Prefab | 対応候補数 | BOOTH |' || chr(10) ||
        '| --- | --- | --- | ---: | ---: | ---: | --- |' || chr(10) ||
        string_agg(
            '| ' || {{ vault_code_span("coalesce(nullif(ps.product_id, ''), ps.product_key)") }} ||
            ' | ' || {{ vault_table_cell('ps.name') }} ||
            ' | ' || {{ vault_table_cell('ps.selection_status') }} ||
            ' | ' || coalesce(ps.package_count, 0)::varchar ||
            ' | ' || ps.prefab_count::varchar ||
            ' | ' || case when ps.selection_role = 'avatar' then ps.listed_outfit_count
                else coalesce(len(ps.listed_avatar_product_ids), 0) end::varchar ||
            ' | ' || {{ vault_booth_link('ps.product_id') }} || ' |',
            chr(10) order by coalesce(ps.name, ps.product_key), ps.product_key
        ) || chr(10) || chr(10) ||
        string_agg(
            '### ' || {{ vault_table_cell('ps.name') }} || ' (' || {{ vault_code_span('ps.product_key') }} || ')' || chr(10) || chr(10) ||
            case
                when lower(coalesce(ps.image_uri, '')) like 'http://%' or lower(coalesce(ps.image_uri, '')) like 'https://%'
                    then '![thumb](' || replace(ps.image_uri, ' ', '%20') || ')' || chr(10) || chr(10)
                else ''
            end ||
            '- 区分: `' || coalesce(nullif(ps.selection_role, ''), 'unknown') || '` · 選択状態: ' || {{ vault_table_cell('ps.selection_status') }} ||
            case when nullif(trim(coalesce(ps.selection_block_reason, '')), '') is not null
                then ' — ' || {{ vault_table_cell('ps.selection_block_reason') }} else '' end ||
            case when nullif(ps.product_id, '') is not null then ' · 商品ID: `' || ps.product_id || '`' else '' end ||
            case when regexp_matches(coalesce(ps.product_id, ''), '^[0-9]+$') then ' · ' || {{ vault_booth_link('ps.product_id') }} else '' end ||
            case when ps.error_package_count > 0 then ' · ⚠️ 検査エラー ' || ps.error_package_count::varchar || '件' else '' end ||
            chr(10) ||
            coalesce((
                select string_agg(
                    chr(10) || '  - パッケージ: ' || {{ vault_code_span('pkg.package_path') }} ||
                    ' (`' || coalesce(nullif(pkg.source, ''), 'unknown') || '`, `' || substr(coalesce(pkg.sha256, ''), 1, 12) || '`, Prefab ' || coalesce(len(pkg.prefabs), 0)::varchar || '件)' ||
                    case when nullif(trim(coalesce(pkg.inspection_error, '')), '') is not null
                         then chr(10) || '    - ❗ エラー: ' || {{ vault_table_cell('pkg.inspection_error') }}
                         else '' end ||
                    case
                        when coalesce(len(pkg.prefabs), 0) = 0 then ''
                        when coalesce(len(pkg.prefabs), 0) <= 5 then chr(10) || coalesce((
                            select string_agg(
                                '    - ' || coalesce(nullif(pf.role_hint, ''), 'prefab') || ': ' || {{ vault_code_span('pf.path') }} || ' (`' || substr(coalesce(pf.guid, ''), 1, 8) || '`)',
                                chr(10) order by pf.path, pf.guid
                            )
                            from unnest(pkg.prefabs) as pf_t(pf)
                        ), '')
                        else chr(10) || '    <details><summary>Prefab一覧 (' || len(pkg.prefabs)::varchar || '件)</summary>' || chr(10) || chr(10) ||
                            coalesce((
                                select string_agg(
                                    '    - ' || coalesce(nullif(pf.prefab_role, ''), nullif(pf.role_hint, ''), 'prefab') ||
                                    case when pf.has_avatar_descriptor then ' `[Descriptor]`' else '' end ||
                                    case when pf.is_humanoid then ' `[Humanoid]`' else '' end ||
                                    case when pf.has_modular_avatar then ' `[MA]`' else '' end ||
                                    case when pf.has_vrcfury then ' `[VRCFury]`' else '' end ||
                                    ': ' || {{ vault_code_span('pf.path') }} ||
                                    ' (`' || substr(coalesce(pf.guid, ''), 1, 8) || '`)' ||
                                    case when pf.preview_png then ' · プレビュー `' || coalesce(nullif(pf.preview_source, ''), 'ok') || '`'
                                         when nullif(trim(coalesce(pf.preview_reason, '')), '') is not null then ' · プレビューなし (' || {{ vault_table_cell('pf.preview_reason') }} || ')'
                                         else '' end ||
                                    case when coalesce(len(pf.attachable_paths), 0) > 0 then ' · 装着候補 ' || len(pf.attachable_paths)::varchar || '件' else '' end ||
                                    case when coalesce(len(pf.blendshapes), 0) > 0 then ' · BlendShape ' || len(pf.blendshapes)::varchar || '件' else '' end,
                                    chr(10) order by pf.path, pf.guid
                                )
                                from unnest(pkg.prefabs) as pf_t(pf)
                            ), '') ||
                            chr(10) || chr(10) || '    </details>'
                    end,
                    chr(10) order by pkg.package_path, pkg.sha256
                )
                from unnest(ps.packages) as pkg_t(pkg)
            ), ''),
            chr(10) || chr(10) order by coalesce(ps.name, ps.product_key), ps.product_key
        ) as section_md
    from product_stats ps
    group by ps.role_rank, ps.role_label_ja
),
asset_origin_rows as (
    select
        origin_kind,
        count(*) as asset_count,
        count(*) filter (where missing_dependency_count > 0) as missing_dep_assets,
        count(*) filter (where len(missing_script_guids) > 0) as missing_script_assets
    from {{ ref('mart_assets') }}
    group by origin_kind
),
asset_package_rows as (
    select
        source_scope,
        coalesce(nullif(package_name, ''), '-') as package_name,
        coalesce(nullif(package_version, ''), '-') as package_version,
        count(*) as asset_count
    from {{ ref('mart_assets') }}
    where source_scope in ('packages', 'package_cache')
    group by source_scope, package_name, package_version
),
asset_gap_rows as (
    select
        asset_guid,
        asset_path,
        asset_type,
        provenance_summary,
        missing_dependency_guids,
        resolvable_from_booth_guids,
        guid_path_mismatch_packages
    from {{ ref('mart_assets') }}
    where missing_dependency_count > 0 or len(guid_path_mismatch_packages) > 0
    order by len(guid_path_mismatch_packages) desc, missing_dependency_count desc, asset_path
    limit 100
),
product_lookup as (
    select
        product_key,
        product_id,
        coalesce(nullif(name, ''), product_key) as display_name,
        selection_role
    from {{ ref('mart_products') }}
),
product_by_id as (
    select
        product_id,
        min(coalesce(nullif(name, ''), product_key)) as display_name
    from {{ ref('mart_products') }}
    where nullif(trim(coalesce(product_id, '')), '') is not null
    group by product_id
),
open_issues as (
    select
        i.*,
        rp.slug as req_slug
    from {{ ref('mart_issues') }} i
    left join request_pages rp on rp.selection_id = i.selection_id
    where i.state = 'open'
),
actionable_issues as (
    select * from open_issues where coalesce(event_type, '') != 'warning'
),
warning_issues as (
    select * from open_issues where event_type = 'warning'
),
resolved_issues as (
    select
        i.*,
        rp.slug as req_slug
    from {{ ref('mart_issues') }} i
    left join request_pages rp on rp.selection_id = i.selection_id
    where i.state = 'resolved'
),
historical_issues as (
    select
        i.*,
        rp.slug as req_slug
    from {{ ref('mart_issues') }} i
    left join request_pages rp on rp.selection_id = i.selection_id
    where i.state = 'superseded'
),
upload_summary_by_state as (
    select
        coalesce(nullif(category, ''), '状態不明') as state_label,
        count as cnt
    from {{ ref('mart_overview') }}
    where metric = 'upload_progress'
),
log_items as (
    select
        occurred_at_epoch_ms as ts_ms,
        {{ vault_jst_date('occurred_at_epoch_ms') }} as date_jst,
        {{ vault_jst_datetime('occurred_at_epoch_ms') }} as dt_jst,
        '- ' || {{ vault_jst_datetime('occurred_at_epoch_ms') }} ||
        ' `' || coalesce(nullif(event_type, ''), 'event') || '`' ||
        case when nullif(selection_id, '') is not null then ' req `' || selection_id || '`' else '' end ||
        case when nullif(platform, '') is not null then ' (' || platform || ')' else '' end ||
        case when nullif(stage, '') is not null then ' [' || {{ vault_table_cell('stage') }} || ']' else '' end ||
        case when nullif(upload_result, '') is not null then ' result=`' || upload_result || '`' else '' end ||
        case when nullif(resolution_result, '') is not null then ' resolution=`' || resolution_result || '`' else '' end ||
        case when nullif(symptom, '') is not null then ' — 詳細は課題台帳を参照' else '' end as line
    from {{ ref('stg_local__events') }}
    where occurred_at_epoch_ms is not null and occurred_at_epoch_ms > 0
    union all
    select
        {{ vault_norm_epoch_ms('saved_at_ns') }} as ts_ms,
        {{ vault_jst_date(vault_norm_epoch_ms('saved_at_ns')) }} as date_jst,
        {{ vault_jst_datetime(vault_norm_epoch_ms('saved_at_ns')) }} as dt_jst,
        '- ' || {{ vault_jst_datetime(vault_norm_epoch_ms('saved_at_ns')) }} ||
        ' `request:' || coalesce(nullif(decision, ''), 'saved') || '`' ||
        ' req `' || selection_id || '` — ' || {{ vault_table_cell('avatar_name') }} ||
        ' (アイテム ' || coalesce(len(items), 0)::varchar || '件, platforms: `' || coalesce(array_to_string(platforms, ','), '-') || '`)' as line
    from {{ ref('stg_local__requests') }}
    where {{ vault_norm_epoch_ms('saved_at_ns') }} is not null
),
log_days as (
    select
        date_jst,
        '## ' || date_jst || chr(10) || chr(10) ||
        string_agg(line, chr(10) order by ts_ms desc, line) as day_md
    from log_items
    where date_jst is not null
    group by date_jst
),
request_issue_counts as (
    select
        selection_id,
        count(*) filter (where state = 'open') as open_cnt,
        count(*) filter (where state = 'resolved') as resolved_cnt,
        count(*) filter (where state = 'superseded') as superseded_cnt
    from {{ ref('mart_issues') }}
    group by selection_id
),
request_upload_agg as (
    select
        selection_id,
        string_agg(platform || ':' || state, ', ' order by platform) as state_summary,
        bool_or(state = 'stop') as has_stop
    from {{ ref('mart_uploads') }}
    group by selection_id
),
req_page_docs as (
    select
        'wiki/requests/' || rp.slug || '.md' as path,
        '---' || chr(10) ||
        'type: ''record''' || chr(10) ||
        'title: ' || {{ vault_yaml_str("'Request: ' || coalesce(nullif(rp.avatar_name, ''), rp.selection_id)") }} || chr(10) ||
        'description: ' || {{ vault_yaml_str("'改変リクエスト ' || rp.selection_id || ' の選択内容・プラットフォーム状態・関連Issue'") }} || chr(10) ||
        'tags:' || chr(10) ||
        '  - kaihenfactory' || chr(10) ||
        '  - request' || chr(10) ||
        'status: ''stable''' || chr(10) ||
        'sources:' || chr(10) ||
        '  - id: ''requests''' || chr(10) ||
        '    resource: ''kaihen://duckdb/stg_local__requests''' || chr(10) ||
        '  - id: ''uploads''' || chr(10) ||
        '    resource: ''kaihen://duckdb/mart_uploads''' || chr(10) ||
        'generated:' || chr(10) ||
        '  by: ''kaihenfactory/0.1.0''' || chr(10) ||
        coalesce((select '  at: ''' || generated_at_utc || '''' || chr(10) from meta_ts where generated_at_utc is not null), '') ||
        '---' || chr(10) || chr(10) ||
        '# ' || {{ vault_table_cell("coalesce(nullif(rp.avatar_name, ''), rp.selection_id)") }} || ' (`' || rp.selection_id || '`)' || chr(10) || chr(10) ||
        '[トップ](../../index.md) · [Wiki索引](../index.md) · [アバター台帳](../avatars.md) · [Issue一覧](../issues.md)' || chr(10) || chr(10) ||
        '## リクエスト概要' || chr(10) || chr(10) ||
        '| 項目 | 値 |' || chr(10) ||
        '| --- | --- |' || chr(10) ||
        '| Selection ID | `' || rp.selection_id || '` |' || chr(10) ||
        '| Decision / Mode | `' || coalesce(nullif(rp.decision, ''), '-') || '` / `' || coalesce(nullif(rp.upload_mode, ''), 'new') || '`' ||
        case when nullif(trim(coalesce(rp.update_from_selection_id, '')), '') is not null
            then ' (元Selection: `' || rp.update_from_selection_id || '`)'
            else '' end || ' |' || chr(10) ||
        '| ベースアバター | ' || {{ vault_table_cell("coalesce(ap.display_name, rp.avatar_product_key)") }} || ' (`' || rp.avatar_product_key || '`) |' || chr(10) ||
        '| Avatar Prefab GUID | `' || coalesce(nullif(rp.avatar_prefab_guid, ''), '-') || '` |' || chr(10) ||
        '| 試着実行確認 | ' || case
            when rp.compatibility_confirmed and rp.compatibility_source = 'previous_upload' then '過去のアップロード実績'
            when rp.compatibility_confirmed and rp.compatibility_source = 'manual' then '利用者がこの試着を確認'
            when rp.compatibility_confirmed and rp.compatibility_source = 'mochifitter' then 'MochiFitter自動変換'
            else '未確認'
        end || ' |' || chr(10) ||
        '| 適用方式 (`fit_mode`) | `' || coalesce(nullif(trim(coalesce(res.fit_mode, '')), ''), nullif(trim(coalesce(rp.fit_mode, '')), ''), case when rp.has_mf_item then 'mochifitter' else 'native' end) || '`' ||
        case when coalesce(nullif(trim(coalesce(res.fit_mode, '')), ''), nullif(trim(coalesce(rp.fit_mode, '')), ''), case when rp.has_mf_item then 'mochifitter' else 'native' end) = 'mochifitter'
            then ' (' || coalesce(nullif(trim(coalesce(res.source_character, '')), ''), nullif(trim(coalesce(rp.source_character, '')), ''), rp.items_mf_source_character, '?') || ' → ' || coalesce(nullif(trim(coalesce(res.target_character, '')), ''), nullif(trim(coalesce(rp.target_character, '')), ''), rp.items_mf_target_character, '?') ||
                 case when coalesce(nullif(trim(coalesce(res.profile_id, '')), ''), nullif(trim(coalesce(rp.profile_id, '')), ''), rp.items_mf_profile_id) is not null
                     then ', Profile `' || coalesce(nullif(trim(coalesce(res.profile_id, '')), ''), nullif(trim(coalesce(rp.profile_id, '')), ''), rp.items_mf_profile_id) || '`'
                     else '' end || ')'
            else '' end || ' |' || chr(10) ||
        '| 対象プラットフォーム | `' || coalesce(array_to_string(rp.platforms, ', '), '-') || '` |' || chr(10) ||
        '| 公開設定 (Visibility) | `' || coalesce(nullif(res.requested_visibility, ''), nullif(rp.visibility, ''), 'private') || '` |' || chr(10) ||
        case when coalesce(len(rp.remove_objects), 0) > 0
            then '| 非表示オブジェクト | `' || array_to_string(rp.remove_objects, '`, `') || '` |' || chr(10)
            else '' end ||
        case when rp.floor_adjust_offset is not null
            then '| 足元高さ調整 | `' || printf('%.4f', rp.floor_adjust_offset) || ' m` |' || chr(10)
            else '' end ||
        case when coalesce(len(rp.overrides), 0) > 0
            then '| 改変Overrides | ' || len(rp.overrides)::varchar || '件 |' || chr(10)
            else '' end ||
        '| Request Hash | `' || coalesce(nullif(rp.request_hash, ''), '-') || '` |' || chr(10) ||
        '| 更新日時 | ' || {{ vault_jst_datetime(vault_norm_epoch_ms('rp.saved_at_ns')) }} || ' |' || chr(10) || chr(10) ||
        case when coalesce(len(rp.overrides), 0) > 0 then
            '## 改変 Overrides (`#7`)' || chr(10) || chr(10) ||
            '| 種別 | 対象 | 名称/プロパティ | 設定値 |' || chr(10) ||
            '| --- | --- | --- | --- |' || chr(10) ||
            coalesce((
                select string_agg(
                    '| `' || coalesce(ov.val.kind, '-') || '`' ||
                    ' | ' || {{ vault_code_span("coalesce(nullif(ov.val.target_path, ''), '(auto)')") }} ||
                    ' | ' || {{ vault_code_span("coalesce(nullif(ov.val.name, ''), '-')") }} ||
                    ' | ' || case
                        when ov.val.kind = 'toggle' then case when ov.val.enabled then 'ON (`true`)' else 'OFF (`false`)' end
                        when ov.val.kind = 'blendshape' then coalesce(printf('%.1f', ov.val.value), '-')
                        when ov.val.kind = 'material_color' then 'RGBA `[' || coalesce(array_to_string([printf('%.2f', c) for c in coalesce(ov.val.rgba, [])], ', '), '-') || ']`'
                        else '-'
                    end || ' |',
                    chr(10) order by ov.ord
                )
                from unnest(rp.overrides) with ordinality as ov(val, ord)
            ), '') || chr(10) || chr(10)
        else '' end ||
        '## 選択アイテム一覧' || chr(10) || chr(10) ||
        '| # | 商品 | 役割 | ソース | Prefab GUID |' || chr(10) ||
        '| ---: | --- | --- | --- | --- |' || chr(10) ||
        coalesce((
            select string_agg(
                '| ' || it.ord::varchar ||
                ' | ' || {{ vault_table_cell("coalesce(ip.display_name, it.val.product_key)") }} || ' (`' || coalesce(it.val.product_key, '-') || '`)' ||
                ' | `' || coalesce(nullif(ip.selection_role, ''), '-') || '`' ||
                ' | `' || coalesce(nullif(it.val.package.source, ''), '-') || '`' ||
                ' | `' || coalesce(nullif(it.val.prefab_guid, ''), '-') || '` |',
                chr(10) order by it.ord
            )
            from unnest(rp.items) with ordinality as it(val, ord)
            left join product_lookup ip on ip.product_key = it.val.product_key
        ), '| - | 選択アイテムなし | - | - | - |') || chr(10) || chr(10) ||
        '## プラットフォーム別 Upload 状態' || chr(10) || chr(10) ||
        '> [!note]' || chr(10) ||
        '> Blueprint ID は秘密境界規則により [アバター台帳](../avatars.md) のみに表示します。' || chr(10) || chr(10) ||
        '| Platform | 状態 | 確認 | 試行 (attempt) | UploadSetting ID | 出力Prefab GUID | 停止理由 |' || chr(10) ||
        '| --- | --- | --- | --- | --- | --- | --- |' || chr(10) ||
        coalesce((
            select string_agg(
                '| `' || u.platform || '`' ||
                ' | `' || u.state || '`' ||
                ' | ' || case when u.confirmation_status = 'confirmed' then '確認済み' else '確認中' end ||
                ' | `' || coalesce(nullif(u.attempt_id, ''), '-') || '`' ||
                ' | `' || coalesce(nullif(u.upload_setting_id, ''), '-') || '`' ||
                ' | `' || coalesce(nullif(u.output_prefab_guid, ''), '-') || '`' ||
                ' | ' || {{ vault_table_cell(vault_scrub_ids("coalesce(nullif(u.stop_reason, ''), '-')")) }} || ' |',
                chr(10) order by u.platform
            )
            from {{ ref('mart_uploads') }} u
            where u.selection_id = rp.selection_id
        ), '| - | 未記録 | - | - | - | - | - |') || chr(10) || chr(10) ||
        case when coalesce(nullif(trim(coalesce(res.fit_mode, '')), ''), nullif(trim(coalesce(rp.fit_mode, '')), ''), case when rp.has_mf_item then 'mochifitter' else '' end) = 'mochifitter' then
            '## MochiFitter 変換来歴' || chr(10) || chr(10) ||
            '- 変換方向: `' || coalesce(nullif(trim(coalesce(res.source_character, '')), ''), nullif(trim(coalesce(rp.source_character, '')), ''), rp.items_mf_source_character, '-') || ' → ' || coalesce(nullif(trim(coalesce(res.target_character, '')), ''), nullif(trim(coalesce(rp.target_character, '')), ''), rp.items_mf_target_character, '-') || '`' ||
            case when coalesce(nullif(trim(coalesce(res.profile_id, '')), ''), nullif(trim(coalesce(rp.profile_id, '')), ''), rp.items_mf_profile_id) is not null
                then ' · Profile ID: `' || coalesce(nullif(trim(coalesce(res.profile_id, '')), ''), nullif(trim(coalesce(rp.profile_id, '')), ''), rp.items_mf_profile_id) || '`'
                else '' end || chr(10) ||
            '- Stage 1 Config (Source → Template): `' || coalesce(nullif(res.mochifitter_stage1_config, ''), '-') || '`' || chr(10) ||
            '- Stage 2 Config (Template → Target): `' || coalesce(nullif(res.mochifitter_stage2_config, ''), '-') || '`' || chr(10) ||
            '- 変換後 Outfit Prefab: ' || case when coalesce(len(res.converted_outfit_prefab_paths), 0) > 0
                then '`' || array_to_string(res.converted_outfit_prefab_paths, '`, `') || '` (' || coalesce(array_to_string(res.converted_outfit_prefab_guids, ', '), '-') || ')'
                else '未生成または記録なし' end || chr(10) || chr(10)
        else '' end ||
        case when res.selection_id is not null then
            '## Preview・Visual QA・ビルド検証' || chr(10) || chr(10) ||
            '- プレビュー状態: `' || coalesce(nullif(res.preview_status, ''), '未生成') || '`' ||
            case when coalesce(len(res.preview_paths), 0) > 0
                then ' (' || array_to_string(res.preview_paths, ', ') || ')'
                when nullif(trim(coalesce(res.preview_reason, '')), '') is not null
                then ' (' || {{ vault_table_cell('res.preview_reason') }} || ')'
                else '' end || chr(10) ||
            '- 視覚QA状態: `' || coalesce(nullif(trim(res.visual_qa_status), ''), 'unverified (旧版・未検証)') || '`' ||
            case when nullif(trim(coalesce(res.visual_qa_summary, '')), '') is not null
                then ' — ' || {{ vault_table_cell('res.visual_qa_summary') }}
                else '' end || chr(10) ||
            '- ModBase除去件数: `' || coalesce(len(res.mod_base_applied_removals), 0)::varchar || '件`' ||
            case when coalesce(len(res.mod_base_remaining_active), 0) > 0
                then ' (残存衣服: ' || {{ vault_table_cell("array_to_string(res.mod_base_remaining_active, ', ')") }} || ')'
                else '' end || chr(10) ||
            case when nullif(trim(coalesce(res.scale_compensation, '')), '') is not null
                then '- スケール補正: `' || res.scale_compensation || '`' || chr(10) else '' end ||
            case when res.sdk_autofix_applied is not null
                then '- SDK AutoFix: `' || case when res.sdk_autofix_applied then '適用済み' else '未適用/対象なし' end || '`' || chr(10) else '' end ||
            case when nullif(trim(coalesce(res.visibility_note, '')), '') is not null
                then '- 公開設定注記: ' || {{ vault_table_cell('res.visibility_note') }} || chr(10) else '' end ||
            case when coalesce(len(res.validation_warnings), 0) > 0
                then '- 検証警告: ' || {{ vault_table_cell("array_to_string(res.validation_warnings, ' / ')") }} || chr(10) else '' end || chr(10)
        else '' end ||
        '## 関連 Issue' || chr(10) || chr(10) ||
        coalesce((
            select string_agg(
                '- ' || case when i.event_type = 'warning' then '⚠ ' else '' end || '`' || i.issue_id || '` **[' || i.state || ']** `' || i.stage_label || '` (' || coalesce(nullif(i.platform, ''), '-') || ') · 発生' || i.occurrences::varchar || '回: ' ||
                {{ vault_table_cell(vault_scrub_ids("coalesce(nullif(i.symptom_summary, ''), '-')")) }} ||
                case when i.state = 'open' and nullif(trim(coalesce(i.resume_condition, '')), '') is not null
                    then chr(10) || '  - 再開条件: ' || {{ vault_table_cell(vault_scrub_ids('i.resume_condition')) }}
                    else '' end,
                chr(10) order by (i.state = 'open') desc, i.last_seen desc, i.issue_id
            )
            from {{ ref('mart_issues') }} i
            where i.selection_id = rp.selection_id
        ), 'このリクエストに紐づく Issue はありません。') || chr(10) as content
    from request_pages rp
    left join product_lookup ap on ap.product_key = rp.avatar_product_key
    left join {{ ref('stg_local__results') }} res
      on res.selection_id = case when rp.decision = 'dismissed' and nullif(trim(coalesce(rp.supersedes_selection_id, '')), '') is not null
                                 then rp.supersedes_selection_id else rp.selection_id end
)

-- 1. Root index.md (OKF v0.3 manifest)
select
    'index.md' as path,
    '---' || chr(10) ||
    'okf_version: "0.3"' || chr(10) ||
    'title: ''KaihenFactory Vault''' || chr(10) ||
    'description: ''ローカルVRChatアバター改変・BOOTH資産・アップロード状態・Issueの決定論ナレッジベース''' || chr(10) ||
    'tags:' || chr(10) ||
    '  - kaihenfactory' || chr(10) ||
    '  - vrchat' || chr(10) ||
    '  - okf' || chr(10) ||
    '---' || chr(10) || chr(10) ||
    '# KaihenFactory Vault' || chr(10) || chr(10) ||
    case
        when (select count from {{ ref('mart_overview') }} where metric = 'issue_kind' and category = 'actionable') > 0
          or (select count from {{ ref('mart_overview') }} where metric = 'upload_group' and category = 'attention') > 0 then
            '> [!warning] 要確認事項があります' || chr(10) ||
            '> 要対応Issue **' || (select count from {{ ref('mart_overview') }} where metric = 'issue_kind' and category = 'actionable')::varchar || '件** / 要確認Upload **' ||
            (select count from {{ ref('mart_overview') }} where metric = 'upload_group' and category = 'attention')::varchar || '件** を確認してください。詳細は [wiki/issues](wiki/issues.md) を参照。' || chr(10) || chr(10)
        else
            '> [!tip] 改変を止める問題はありません' || chr(10) ||
            '> 要対応Issue・停止状態のリクエストはありません。記録済み警告 **' || (select count from {{ ref('mart_overview') }} where metric = 'issue_kind' and category = 'warning')::varchar || '件** は [Issue台帳](wiki/issues.md) に残しています。' || chr(10) || chr(10)
    end ||
    '## 全体サマリー' || chr(10) || chr(10) ||
    '| 指標 | 件数 | 詳細ページ |' || chr(10) ||
    '| --- | ---: | --- |' || chr(10) ||
    '| 保存済みBOOTH商品 | ' || (select count(*) from product_stats)::varchar || ' | [アセット台帳](wiki/assets.md) |' || chr(10) ||
    '| Unityパッケージ | ' || (select coalesce(sum(package_count), 0) from product_stats)::varchar || ' | [アセット台帳](wiki/assets.md) |' || chr(10) ||
    '| 検出Prefab総数 | ' || (select coalesce(sum(prefab_count), 0) from product_stats)::varchar || ' | [アセット台帳](wiki/assets.md) |' || chr(10) ||
    '| Unityプロジェクト内資産GUID | ' || (select count(*) from {{ ref('mart_assets') }})::varchar || ' | [アセット台帳](wiki/assets.md) |' || chr(10) ||
    '| 選択可能なアバター・衣装 | ' || (select count from {{ ref('mart_overview') }} where metric = 'product_readiness' and category = 'selectable')::varchar || ' | [アセット台帳](wiki/assets.md) |' || chr(10) ||
    '| UnityPackage / Prefab待ち | ' || (select count from {{ ref('mart_overview') }} where metric = 'product_readiness' and category = 'package_or_prefab_wait')::varchar || ' | [アセット台帳](wiki/assets.md) |' || chr(10) ||
    '| 現在リクエスト (Selection) | ' || (select count(*) from request_pages)::varchar || ' | [Wiki索引](wiki/index.md) |' || chr(10) ||
    '| Upload記録（確認済 / 要確認 / 進行・待機） | ' ||
        (select count from {{ ref('mart_overview') }} where metric = 'upload_group' and category = 'confirmed')::varchar || ' / ' ||
        (select count from {{ ref('mart_overview') }} where metric = 'upload_group' and category = 'attention')::varchar || ' / ' ||
        ((select count from {{ ref('mart_overview') }} where metric = 'upload_group' and category = 'pending') +
         (select count from {{ ref('mart_overview') }} where metric = 'upload_group' and category = 'cau_registered'))::varchar ||
        ' | [アバター台帳](wiki/avatars.md) |' || chr(10) ||
    '| Issue（要対応 / 警告記録 / 解決済み / 旧候補履歴） | ' || (select count from {{ ref('mart_overview') }} where metric = 'issue_kind' and category = 'actionable')::varchar || ' / ' || (select count from {{ ref('mart_overview') }} where metric = 'issue_kind' and category = 'warning')::varchar || ' / ' || (select count from {{ ref('mart_overview') }} where metric = 'issue_state' and category = 'resolved')::varchar || ' / ' || (select count from {{ ref('mart_overview') }} where metric = 'issue_state' and category = 'superseded')::varchar || ' | [Issue台帳](wiki/issues.md) |' || chr(10) ||
    '| 未活用の対応アイテム候補 | ' || (select count(*) from {{ ref('mart_combinations') }} where used_before is not true)::varchar || ' | [組み合わせ探索](wiki/combinations.md) |' || chr(10) ||
    '| 未所持の無料BOOTH候補（所持アバター適合 / 全体） | ' ||
        (select count(*) from {{ ref('mart_free_candidates') }} where matched_count > 0)::varchar || ' / ' ||
        (select count(*) from {{ ref('mart_free_candidates') }})::varchar ||
        ' | [無料候補](wiki/combinations.md) |' || chr(10) ||
    '| MochiFitterプロファイル | ' || (select count(*) from {{ ref('stg_mochifitter__profiles') }})::varchar || ' | [組み合わせ探索](wiki/combinations.md) |' || chr(10) || chr(10) ||
    '## 要対応アクション' || chr(10) || chr(10) ||
    coalesce((
        select string_agg(
            '- ' || case when i.event_type = 'warning' then '⚠' else '❗' end || ' **`' || i.issue_id || '`** (' || i.stage_label || ' / ' || coalesce(nullif(i.platform, ''), '-') || ', ' || i.occurrences::varchar || '回): ' ||
            case when i.req_slug is not null then '[`' || i.selection_id || '`](wiki/requests/' || i.req_slug || '.md) — ' else '`' || coalesce(nullif(i.selection_id, ''), '-') || '` — ' end ||
            {{ vault_table_cell(vault_scrub_ids("coalesce(nullif(i.symptom_summary, ''), '-')")) }},
            chr(10) order by i.occurrences desc, i.last_seen desc, i.issue_id
        )
        from (select * from actionable_issues order by occurrences desc, last_seen desc, issue_id limit 10) i
    ), '- 未解決Issueはありません。次の着せ替え候補は [組み合わせ探索](wiki/combinations.md) で確認できます。') || chr(10) || chr(10) ||
    '## ナビゲーション' || chr(10) || chr(10) ||
    '| ページ | 種別 | 内容 |' || chr(10) ||
    '| --- | --- | --- |' || chr(10) ||
    '| [wiki/index](wiki/index.md) | Directory | 全ドキュメントと各リクエスト個別ページの索引 |' || chr(10) ||
    '| [wiki/assets](wiki/assets.md) | Catalog | 役割別BOOTH商品・パッケージ・Prefab一覧 |' || chr(10) ||
    '| [wiki/combinations](wiki/combinations.md) | Synthesis | 実績ペア・未活用対応候補・MochiFitter対応表 |' || chr(10) ||
    '| [wiki/avatars](wiki/avatars.md) | Ledger | アップロード状態・Blueprint ID台帳（Blueprint ID限定公開領域） |' || chr(10) ||
    '| [wiki/issues](wiki/issues.md) | Ledger | 未解決・解決済みIssue詳細と欠損GUIDリスト |' || chr(10) ||
    '| [log](log.md) | Log | ローカル実行イベント・リクエストの時系列履歴 (JST) |' || chr(10) ||
    '| [wiki/knowledge/dependency-closure-and-vpm](wiki/knowledge/dependency-closure-and-vpm.md) | Reference | 依存閉包・VPM/Shader不足時の確定ルール |' || chr(10) ||
    '| [wiki/knowledge/mochifitter-and-free-booth](wiki/knowledge/mochifitter-and-free-booth.md) | Reference | MochiFitterプロファイルと対応探索の仕組み |' || chr(10) ||
    '| [wiki/knowledge/modbase-and-visual-qa](wiki/knowledge/modbase-and-visual-qa.md) | Reference | 改変用素体 (ModBase) と0トークン視覚QA基準 |' || chr(10) ||
    '| [wiki/knowledge/public-research](wiki/knowledge/public-research.md) | Reference | 公開VRChat/Unity知見・ツール更新候補・未実証対処候補 |' || chr(10) as content

union all

-- 2. log.md (NO YAML frontmatter per OKF v0.3 section 9)
select
    'log.md' as path,
    '# 変更履歴 (Log)' || chr(10) || chr(10) ||
    '新しい日付順（JST）で記録します。Blueprint ID / User ID は自動的に伏字化されます。' || chr(10) || chr(10) ||
    coalesce((
        select string_agg(day_md, chr(10) || chr(10) order by date_jst desc)
        from log_days
    ), 'まだローカルイベント・リクエスト履歴はありません。') || chr(10) as content

union all

-- 3. wiki/index.md (NO YAML frontmatter per OKF v0.3 section 8.2)
select
    'wiki/index.md' as path,
    '# KaihenFactory Wiki 索引' || chr(10) || chr(10) ||
    '[ルート概要](../index.md) · [変更履歴 (Log)](../log.md)' || chr(10) || chr(10) ||
    '## コア台帳・リファレンス' || chr(10) || chr(10) ||
    '| ページ | OKF Type | 概要 |' || chr(10) ||
    '| --- | --- | --- |' || chr(10) ||
    '| [assets](assets.md) | `catalog` | 所持アセット・パッケージ・Prefab一覧 |' || chr(10) ||
    '| [combinations](combinations.md) | `synthesis` | 利用実績・未活用対応候補・MochiFitter対応表 |' || chr(10) ||
    '| [avatars](avatars.md) | `ledger` | アバターUpload状態・Blueprint ID管理 |' || chr(10) ||
    '| [issues](issues.md) | `ledger` | Open/Resolved Issue一覧と解決根拠 |' || chr(10) ||
    '| [依存閉包・VPMガイド](knowledge/dependency-closure-and-vpm.md) | `reference` | Import前の欠損GUID・VPM判定仕様 |' || chr(10) ||
    '| [MochiFitter・対応探索](knowledge/mochifitter-and-free-booth.md) | `reference` | MochiFitterプロファイルと対応探索の境界 |' || chr(10) ||
    '| [改変用素体・視覚QA](knowledge/modbase-and-visual-qa.md) | `reference` | 改変用素体 (ModBase) 除去ルールと0トークン完了基準 |' || chr(10) ||
    '| [公開知見・ツール新着](knowledge/public-research.md) | `reference` | 公開知見（未実証候補）・VPM依存更新材料・出典整理 |' || chr(10) || chr(10) ||
    '## リクエスト別詳細 (`requests/`)' || chr(10) || chr(10) ||
    '| Selection | アバター | プラットフォーム | Upload状態 | 未解決Issue |' || chr(10) ||
    '| --- | --- | --- | --- | ---: |' || chr(10) ||
    coalesce((
        select string_agg(
            '| [`' || rp.selection_id || '`](requests/' || rp.slug || '.md)' ||
            ' | ' || {{ vault_table_cell("coalesce(nullif(rp.avatar_name, ''), rp.avatar_product_key)") }} ||
            ' | `' || coalesce(array_to_string(rp.platforms, ','), '-') || '`' ||
            ' | `' || coalesce(rua.state_summary, rp.decision, '-') || '`' ||
            ' | ' || coalesce(ric.open_cnt, 0)::varchar || ' |',
            chr(10) order by rp.saved_at_ns desc nulls last, rp.selection_id
        )
        from request_pages rp
        left join request_upload_agg rua on rua.selection_id = rp.selection_id
        left join request_issue_counts ric on ric.selection_id = rp.selection_id
    ), '| - | 現在のリクエストはありません | - | - | 0 |') || chr(10) as content

union all

-- 4. wiki/assets.md (type: catalog)
select
    'wiki/assets.md' as path,
    '---' || chr(10) ||
    'type: ''catalog''' || chr(10) ||
    'title: ''保存済みアセット・Prefab台帳''' || chr(10) ||
    'description: ''BOOTH Library Manager 等でインデックスされたローカル所持アセット・パッケージ・Prefabの役割別一覧''' || chr(10) ||
    'tags:' || chr(10) ||
    '  - kaihenfactory' || chr(10) ||
    '  - assets' || chr(10) ||
    '  - prefabs' || chr(10) ||
    'status: ''stable''' || chr(10) ||
    'sources:' || chr(10) ||
    '  - id: ''products''' || chr(10) ||
    '    resource: ''kaihen://duckdb/mart_products''' || chr(10) ||
    '  - id: ''assets''' || chr(10) ||
    '    resource: ''kaihen://duckdb/mart_assets''' || chr(10) ||
    'generated:' || chr(10) ||
    '  by: ''kaihenfactory/0.1.0''' || chr(10) ||
    coalesce((select '  at: ''' || generated_at_utc || '''' || chr(10) from meta_ts where generated_at_utc is not null), '') ||
    '---' || chr(10) || chr(10) ||
    '# 保存済みアセット・Prefab台帳' || chr(10) || chr(10) ||
    '[トップ](../index.md) · [Wiki索引](index.md) · [組み合わせ探索](combinations.md)' || chr(10) || chr(10) ||
    '## Unity プロジェクト内資産 (`mart_assets`)' || chr(10) || chr(10) ||
    '| 来歴区分 (`origin_kind`) | 資産GUID数 | 依存欠損あり | スクリプト欠損あり |' || chr(10) ||
    '| --- | ---: | ---: | ---: |' || chr(10) ||
    coalesce((
        select string_agg(
            '| `' || origin_kind || '` | ' || asset_count::varchar || ' | ' || missing_dep_assets::varchar || ' | ' || missing_script_assets::varchar || ' |',
            chr(10) order by asset_count desc, origin_kind
        )
        from asset_origin_rows
    ), '| - | 0 | 0 | 0 |') || chr(10) || chr(10) ||
    '<details><summary>導入済み VPM / PackageCache 来歴一覧</summary>' || chr(10) || chr(10) ||
    '| 取得範囲 | パッケージ名 | バージョン | 資産数 |' || chr(10) ||
    '| --- | --- | --- | ---: |' || chr(10) ||
    coalesce((
        select string_agg(
            '| `' || source_scope || '` | `' || package_name || '` | `' || package_version || '` | ' || asset_count::varchar || ' |',
            chr(10) order by source_scope, package_name, package_version
        )
        from asset_package_rows
    ), '| - | - | - | 0 |') || chr(10) || chr(10) ||
    '</details>' || chr(10) || chr(10) ||
    '<details><summary>依存欠損・GUIDパス相違のあるプロジェクト資産</summary>' || chr(10) || chr(10) ||
    '| GUID | パス | 種別 | 来歴 | 欠損GUID / BOOTH解決候補 |' || chr(10) ||
    '| --- | --- | --- | --- | --- |' || chr(10) ||
    coalesce((
        select string_agg(
            '| `' || g.asset_guid || '`' ||
            ' | ' || {{ vault_code_span('g.asset_path') }} ||
            ' | `' || coalesce(nullif(g.asset_type, ''), '-') || '`' ||
            ' | ' || {{ vault_table_cell('g.provenance_summary') }} ||
            ' | ' || {{ vault_table_cell("'欠損 ' || len(g.missing_dependency_guids)::varchar || '件 (BOOTH候補 ' || len(g.resolvable_from_booth_guids)::varchar || '件)' || case when len(g.guid_path_mismatch_packages) > 0 then ' / パス相違 ' || len(g.guid_path_mismatch_packages)::varchar || '件' else '' end") }} || ' |',
            chr(10) order by g.asset_path, g.asset_guid
        )
        from asset_gap_rows g
    ), '| - | 欠損・パス相違のある資産はありません | - | - | - |') || chr(10) || chr(10) ||
    '</details>' || chr(10) || chr(10) ||
    '## 役割別サマリー' || chr(10) || chr(10) ||
    '| 役割 | 商品数 | パッケージ数 | 検出Prefab数 |' || chr(10) ||
    '| --- | ---: | ---: | ---: |' || chr(10) ||
    coalesce((
        select string_agg(line, chr(10) order by role_rank)
        from role_summary_rows
    ), '| なし | 0 | 0 | 0 |') || chr(10) || chr(10) ||
    coalesce((
        select string_agg(section_md, chr(10) || chr(10) order by role_rank)
        from asset_role_sections
    ), '保存済みフォルダはありません。') || chr(10) as content

union all

-- 5. wiki/combinations.md (type: synthesis)
select
    'wiki/combinations.md' as path,
    '---' || chr(10) ||
    'type: ''synthesis''' || chr(10) ||
    'title: ''組み合わせ実績・未活用候補・MochiFitter対応表''' || chr(10) ||
    'description: ''過去の利用済み組み合わせ、未活用の所持対応衣装・アイテム候補、およびMochiFitterプロファイル一覧''' || chr(10) ||
    'tags:' || chr(10) ||
    '  - kaihenfactory' || chr(10) ||
    '  - combinations' || chr(10) ||
    '  - mochifitter' || chr(10) ||
    'status: ''stable''' || chr(10) ||
    'sources:' || chr(10) ||
    '  - id: ''combinations''' || chr(10) ||
    '    resource: ''kaihen://duckdb/mart_combinations''' || chr(10) ||
    '  - id: ''mochifitter''' || chr(10) ||
    '    resource: ''kaihen://duckdb/stg_mochifitter__profiles''' || chr(10) ||
    '  - id: ''boothitemmanager''' || chr(10) ||
    '    resource: ''https://boothitemmanager.pages.dev/api/v1/manifest.json''' || chr(10) ||
    'generated:' || chr(10) ||
    '  by: ''kaihenfactory/0.1.0''' || chr(10) ||
    coalesce((select '  at: ''' || generated_at_utc || '''' || chr(10) from meta_ts where generated_at_utc is not null), '') ||
    '---' || chr(10) || chr(10) ||
    '# 組み合わせ実績・未活用候補・MochiFitter対応表' || chr(10) || chr(10) ||
    '[トップ](../index.md) · [Wiki索引](index.md) · [アセット台帳](assets.md)' || chr(10) || chr(10) ||
    '## 1. 利用実績のある組み合わせ' || chr(10) || chr(10) ||
    '| アバター | アイテム | Prefab | 根拠 | 適用範囲 |' || chr(10) ||
    '| --- | --- | --- | --- | --- |' || chr(10) ||
    coalesce((
        select string_agg(
            '| ' || {{ vault_table_cell("coalesce(ap.display_name, c.avatar_product_key)") }} ||
            ' | ' || {{ vault_table_cell("coalesce(ip.display_name, c.item_product_key)") }} ||
            ' | ' || {{ vault_code_span("coalesce(nullif(c.item_prefab_path, ''), c.item_prefab_guid)") }} ||
            ' | ' || {{ vault_table_cell('c.evidence') }} ||
            ' | ' || {{ vault_table_cell('c.applicability') }} || ' |',
            chr(10) order by coalesce(ap.display_name, c.avatar_product_key), coalesce(ip.display_name, c.item_product_key), c.item_prefab_path, c.item_prefab_guid, c.fit_mode, c.source_profile_id, c.target_profile_id, c.item_package_source
        )
        from {{ ref('mart_combinations') }} c
        left join product_lookup ap on ap.product_key = c.avatar_product_key
        left join product_lookup ip on ip.product_key = c.item_product_key
        where c.used_before is true
    ), '| - | 利用実績はまだありません | - | - | - |') || chr(10) || chr(10) ||
    '## 2. 所持アバター × 未活用の対応アイテム候補（商品記載 / MochiFitter変換可能）' || chr(10) || chr(10) ||
    '| アバター | アイテム | 適合区分 | 適用方式 | パッケージ | Prefab | 根拠 | BOOTH |' || chr(10) ||
    '| --- | --- | --- | --- | --- | --- | --- | --- |' || chr(10) ||
    coalesce((
        select string_agg(
            '| ' || {{ vault_table_cell("coalesce(ap.display_name, c.avatar_product_key)") }} ||
            ' | ' || {{ vault_table_cell("coalesce(ip.display_name, c.item_product_key)") }} ||
            ' | `' || coalesce(nullif(c.compatibility_label, ''), '未確認') || '`' ||
            ' | `' || coalesce(nullif(c.fit_mode, ''), 'native') || '`' ||
            case when c.fit_mode = 'mochifitter' then
                case when coalesce(c.mochifitter_profiles_owned, false) then ' (設定候補あり・Unity未確認)'
                     when coalesce(c.source_profile_free, false) and coalesce(c.target_profile_free, false) then ' (無料プロファイル有)'
                     else ' (プロファイル要確認)' end
            else '' end ||
            ' | `' || coalesce(nullif(c.item_package_source, ''), '-') || '`' ||
            ' | ' || {{ vault_code_span("coalesce(nullif(c.item_prefab_path, ''), c.item_prefab_guid)") }} ||
            ' | ' || {{ vault_table_cell('c.evidence') }} ||
            ' | ' || {{ vault_booth_link('ip.product_id') }} || ' |',
            chr(10) order by
                case c.compatibility_tier when 'listed' then 0 when 'convertible' then 1 else 2 end,
                coalesce(ap.display_name, c.avatar_product_key),
                coalesce(ip.display_name, c.item_product_key),
                c.item_prefab_path,
                c.item_prefab_guid,
                c.fit_mode,
                c.source_profile_id,
                c.target_profile_id,
                c.item_package_source
        )
        from {{ ref('mart_combinations') }} c
        left join product_lookup ap on ap.product_key = c.avatar_product_key
        left join product_lookup ip on ip.product_key = c.item_product_key
        where c.used_before is not true
    ), '| - | 未活用の対応候補はありません | - | - | - | - | - | - |') || chr(10) || chr(10) ||
    '## 3. MochiFitter プロファイル対応表・未導入無料ターゲット (`mart_mochifitter_free_targets`)' || chr(10) || chr(10) ||
    '| 対象アバター | 所持 / 導入状態 | Profile ID | Ver | Free | Official | 変換候補 | 配布リンク | ソース |' || chr(10) ||
    '| --- | --- | --- | --- | --- | --- | ---: | --- | --- |' || chr(10) ||
    coalesce((
        select string_agg(
            '| ' || {{ vault_table_cell("coalesce(pbi.display_name, mp.avatar_name, mp.avatar_product_id)") }} || ' (`' || coalesce(mp.avatar_product_id, '-') || '`)' ||
            ' | ' || case when pbi.display_name is not null then '所持' else '未所持' end ||
            case when ft.forward_config_found and ft.reverse_config_found then ' · 双方向の設定あり'
                 when ft.forward_config_found then ' · 順方向の設定あり'
                 when ft.reverse_config_found then ' · 逆方向の設定あり'
                 when ft.product_saved is true then ' · BOOTH保存済'
                 else ' · 未導入' end ||
            ' | `' || coalesce(nullif(mp.profile_id, ''), '-') || '`' ||
            ' | `' || coalesce(nullif(mp.profile_version, ''), '-') || '`' ||
            ' | ' || case when mp.free then '無料' else '有料/要確認' end ||
            ' | ' || case when mp.official then '公式' else '非公式' end ||
            ' | ' || coalesce(ft.convertible_item_count, 0)::varchar ||
            ' | ' || case
                when lower(coalesce(mp.download_url, '')) like 'https://%'
                    then case when coalesce(mp.url_kind, '') = 'booth'
                              then '[BOOTH](' || replace(mp.download_url, ' ', '%20') || ')'
                              else '[外部リンク(' || coalesce(nullif(mp.download_host, ''), 'HTTPS') || ')](' || replace(mp.download_url, ' ', '%20') || ')' end
                else {{ vault_booth_link('mp.download_product_id') }}
            end ||
            ' | ' || {{ vault_table_cell('mp.source') }} || ' |',
            chr(10) order by coalesce(ft.priority_score, 0) desc, (pbi.display_name is not null) desc, coalesce(pbi.display_name, mp.avatar_product_id), mp.profile_id
        )
        from {{ ref('stg_mochifitter__profiles') }} mp
        left join product_by_id pbi on pbi.product_id = mp.avatar_product_id
        left join {{ ref('mart_mochifitter_free_targets') }} ft on ft.profile_id = mp.profile_id
    ), '| - | - | MochiFitterプロファイルは未読込です | - | - | - | 0 | - | - |') || chr(10) || chr(10) ||
    '## 4. 未所持の無料対応 BOOTH 候補 (`boothitemmanager` 上位40件)' || chr(10) || chr(10) ||
    '> [!note] 導入手順' || chr(10) ||
    '> KaihenFactory は自動ダウンロードを行いません。無料アイテムを BOOTH で確認し、公式 BOOTH Library Manager の「無料ダウンロード履歴」から取り込んだあと「カタログ更新」を実行してください。' || chr(10) || chr(10) ||
    '| 区分 | 商品タイトル | 適合する所持アバター | Quest | いいね | 作者 | BOOTH |' || chr(10) ||
    '| --- | --- | --- | --- | ---: | --- | --- |' || chr(10) ||
    coalesce((
        select string_agg(
            '| `' || coalesce(nullif(fc.selection_role, ''), 'other') || '`' ||
            ' | ' || {{ vault_table_cell('fc.title') }} ||
            ' | ' || {{ vault_table_cell("case when fc.matched_count > 0 then array_to_string(fc.matched_avatar_names, ', ') else coalesce(nullif(array_to_string(fc.compatible_avatars[1:3], ', '), ''), '汎用') end") }} ||
            ' | ' || case when fc.quest_compatible then 'Quest対応' else '-' end ||
            ' | ' || fc.like_count::varchar ||
            ' | ' || {{ vault_table_cell('fc.author') }} ||
            ' | ' || case
                when lower(coalesce(fc.booth_url, '')) like 'http://%' or lower(coalesce(fc.booth_url, '')) like 'https://%'
                    then '[BOOTH](' || replace(fc.booth_url, ' ', '%20') || ')'
                else {{ vault_booth_link('fc.product_id') }}
            end || ' |',
            chr(10) order by fc.discovery_priority, fc.matched_count desc, fc.like_count desc, fc.product_id asc
        )
        from (
            select * from {{ ref('mart_free_candidates') }}
            order by discovery_priority, matched_count desc, like_count desc, product_id asc
            limit 40
        ) fc
    ), '| - | 無料BOOTH候補は未取得または該当なしです | - | - | 0 | - | - |') || chr(10) || chr(10) ||
    '## 5. 自動生成コーデ提案 (`mart_proposals`)' || chr(10) || chr(10) ||
    '| 状態 | アバター | アイテム | 適用方式 | 未確認条件 / 注記 |' || chr(10) ||
    '| --- | --- | --- | --- | --- |' || chr(10) ||
    coalesce((
        select string_agg(
            '| `' || pr.decision || '`' ||
            ' | ' || {{ vault_table_cell('pr.avatar_display_name') }} ||
            ' | ' || {{ vault_table_cell("coalesce(nullif(pr.item_display_name, ''), nullif(pr.avatar_name, ''), '-')") }} ||
            ' | `' || coalesce(nullif(pr.fit_mode, ''), 'native') || case when pr.conversion_required then ' (要変換)' else '' end || '`' ||
            ' | ' || {{ vault_table_cell("case when len(pr.caveats) > 0 then array_to_string(pr.caveats, ' / ') else coalesce(nullif(pr.proposal_reason, ''), '-') end") }} || ' |',
            chr(10) order by (pr.decision = 'proposed') desc, pr.proposal_score desc, pr.selection_id
        )
        from {{ ref('mart_proposals') }} pr
    ), '| - | `mise run propose` で提案を生成できます | - | - | - |') || chr(10) as content

union all

-- 6. wiki/avatars.md (type: ledger; ONLY document allowed to include blueprint_id)
select
    'wiki/avatars.md' as path,
    '---' || chr(10) ||
    'type: ''ledger''' || chr(10) ||
    'title: ''アバターUpload状態・Blueprint ID台帳''' || chr(10) ||
    'description: ''アバター別の現在状態・UploadSetting・Blueprint ID（当ページ限定管理）''' || chr(10) ||
    'tags:' || chr(10) ||
    '  - kaihenfactory' || chr(10) ||
    '  - avatars' || chr(10) ||
    '  - uploads' || chr(10) ||
    'status: ''stable''' || chr(10) ||
    'sources:' || chr(10) ||
    '  - id: ''uploads''' || chr(10) ||
    '    resource: ''kaihen://duckdb/mart_uploads''' || chr(10) ||
    '  - id: ''products''' || chr(10) ||
    '    resource: ''kaihen://duckdb/mart_products''' || chr(10) ||
    'generated:' || chr(10) ||
    '  by: ''kaihenfactory/0.1.0''' || chr(10) ||
    coalesce((select '  at: ''' || generated_at_utc || '''' || chr(10) from meta_ts where generated_at_utc is not null), '') ||
    '---' || chr(10) || chr(10) ||
    '# アバター Upload 状態・Blueprint ID 台帳' || chr(10) || chr(10) ||
    '> [!caution] 取り扱い注意' || chr(10) ||
    '> VRChat Blueprint ID (`avtr_...`) は本ページおよびローカル改変処理のみで管理します。外部Issue・ログ・公開資料へ転記しないでください。' || chr(10) || chr(10) ||
    '[トップ](../index.md) · [Wiki索引](index.md) · [Issue台帳](issues.md)' || chr(10) || chr(10) ||
    '## Upload 状態サマリー' || chr(10) || chr(10) ||
    '| 状態 | 件数 |' || chr(10) ||
    '| --- | ---: |' || chr(10) ||
    coalesce((
        select string_agg('| `' || state_label || '` | ' || cnt::varchar || ' |', chr(10) order by state_label)
        from upload_summary_by_state
    ), '| 記録なし | 0 |') || chr(10) || chr(10) ||
    '## アバター別 Upload 管理一覧' || chr(10) || chr(10) ||
    '| 表示名 | Platform | 状態 | 確認 | 試行 (attempt) | Blueprint ID / 状態 | UploadSetting | 出力Prefab | 停止理由 |' || chr(10) ||
    '| --- | --- | --- | --- | --- | --- | --- | --- | --- |' || chr(10) ||
    coalesce((
        select string_agg(
            '| ' || {{ vault_table_cell("coalesce(nullif(u.display_name, ''), u.avatar_name, '-')") }} ||
            case when rp.slug is not null then ' ([詳細](requests/' || rp.slug || '.md))' else '' end ||
            ' | `' || coalesce(nullif(u.platform, ''), '-') || '`' ||
            ' | ' || {{ vault_table_cell("coalesce(nullif(u.progress_label, ''), '状態不明')") }} ||
            ' | ' || case when u.confirmation_status = 'confirmed' then '確認済み' else '確認中' end ||
            ' | `' || coalesce(nullif(u.attempt_id, ''), '-') || '`' ||
            ' | `' || coalesce(nullif(u.confirmation_label, ''), '確認中') || '`' ||
            ' | `' || coalesce(nullif(u.upload_setting_id, ''), '-') || '`' ||
            ' | `' || coalesce(nullif(u.output_prefab_guid, ''), '-') || '`' ||
            ' | ' || {{ vault_table_cell('u.stop_reason') }} || ' |',
            chr(10) order by (u.state in ('stopped', 'compatibility_unconfirmed', 'output_missing')) desc, u.selection_id, u.platform
        )
        from {{ ref('mart_uploads') }} u
        left join request_pages rp on rp.selection_id = u.selection_id
    ), '| - | Upload対象はまだありません | - | - | - | - | - | - | - |') || chr(10) || chr(10) ||
    '## 更新候補アバター（Blueprint 確認済み）' || chr(10) || chr(10) ||
    '| 最新Selection | アバター名 | Blueprint ID | プラットフォーム | 進行中Update |' || chr(10) ||
    '| --- | --- | --- | --- | ---: |' || chr(10) ||
    coalesce((
        select string_agg(
            '| [`' || t.selection_id || '`](requests/' || rp.slug || '.md)' ||
            ' | ' || {{ vault_table_cell('t.avatar_name') }} ||
            ' | `' || t.blueprint_id || '`' ||
            ' | `' || coalesce(array_to_string(t.platforms, ','), '-') || '`' ||
            ' | ' || t.pending_updates::varchar || ' |',
            chr(10) order by coalesce(t.avatar_name, t.selection_id)
        )
        from {{ ref('mart_update_targets') }} t
        join request_pages rp on rp.selection_id = t.selection_id
    ), '| - | 更新可能な確認済みアバターはまだありません | - | - | 0 |') || chr(10) || chr(10) ||
    '## 改変用素体 (ModBase) 定義一覧 (`mart_avatar_mod_bases`)' || chr(10) || chr(10) ||
    '| アバター | Prefab | Char Key | 素体専用Variant | 自動除去予定 | 保持対象 | 上書き設定 |' || chr(10) ||
    '| --- | --- | --- | --- | ---: | ---: | --- |' || chr(10) ||
    coalesce((
        select string_agg(
            '| ' || {{ vault_table_cell('mb.avatar_name') }} ||
            ' | ' || {{ vault_code_span('mb.prefab_path') }} ||
            ' | `' || coalesce(nullif(mb.char_key, ''), '-') || '`' ||
            ' | ' || case when mb.is_mod_base_variant then '専用素体Prefab' else '通常Prefab' end ||
            ' | ' || coalesce(len(mb.recommended_remove_objects), 0)::varchar ||
            ' | ' || coalesce(len(mb.recommended_keep_objects), 0)::varchar ||
            ' | ' || case when mb.has_override then '保存済上書き' else '既定' end || ' |',
            chr(10) order by mb.avatar_name, mb.is_mod_base_variant desc, mb.prefab_path
        )
        from {{ ref('mart_avatar_mod_bases') }} mb
    ), '| - | 改変用素体データはありません | - | - | 0 | 0 | - |') || chr(10) || chr(10) ||
    '## 所持ベースアバター製品（未選択含む）' || chr(10) || chr(10) ||
    '| 商品キー | 商品名 | パッケージ数 | Prefab数 | BOOTH |' || chr(10) ||
    '| --- | --- | ---: | ---: | --- |' || chr(10) ||
    coalesce((
        select string_agg(
            '| `' || ps.product_key || '`' ||
            ' | ' || {{ vault_table_cell('ps.name') }} ||
            ' | ' || coalesce(ps.package_count, 0)::varchar ||
            ' | ' || ps.prefab_count::varchar ||
            ' | ' || {{ vault_booth_link('ps.product_id') }} || ' |',
            chr(10) order by coalesce(ps.name, ps.product_key)
        )
        from product_stats ps
        where ps.selection_role = 'avatar'
    ), '| - | 登録済みベースアバター製品はありません | 0 | 0 | - |') || chr(10) as content

union all

-- 7. wiki/issues.md (type: ledger; Blueprint IDs redacted)
select
    'wiki/issues.md' as path,
    '---' || chr(10) ||
    'type: ''ledger''' || chr(10) ||
    'title: ''Issue・エラー・解決記録''' || chr(10) ||
    'description: ''インポート・ビルド・アップロード工程で検知された障害と解決根拠の台帳''' || chr(10) ||
    'tags:' || chr(10) ||
    '  - kaihenfactory' || chr(10) ||
    '  - issues' || chr(10) ||
    'status: ''stable''' || chr(10) ||
    'sources:' || chr(10) ||
    '  - id: ''issues''' || chr(10) ||
    '    resource: ''kaihen://duckdb/mart_issues''' || chr(10) ||
    'generated:' || chr(10) ||
    '  by: ''kaihenfactory/0.1.0''' || chr(10) ||
    coalesce((select '  at: ''' || generated_at_utc || '''' || chr(10) from meta_ts where generated_at_utc is not null), '') ||
    '---' || chr(10) || chr(10) ||
    '# Issue・エラー・解決記録' || chr(10) || chr(10) ||
    '[トップ](../index.md) · [Wiki索引](index.md) · [アバター台帳](avatars.md)' || chr(10) || chr(10) ||
    '## 概要' || chr(10) || chr(10) ||
    '| 区分 | 件数 | 発生回数合計 |' || chr(10) ||
    '| --- | ---: | ---: |' || chr(10) ||
    '| 要対応 Issue (`open`) | ' || (select count(*) from actionable_issues)::varchar || ' | ' || (select coalesce(sum(occurrences), 0) from actionable_issues)::varchar || ' |' || chr(10) ||
    '| 記録済み警告 (`warning`) | ' || (select count(*) from warning_issues)::varchar || ' | ' || (select coalesce(sum(occurrences), 0) from warning_issues)::varchar || ' |' || chr(10) ||
    '| 解決済み (`resolved`) | ' || (select count(*) from resolved_issues)::varchar || ' | ' || (select coalesce(sum(occurrences), 0) from resolved_issues)::varchar || ' |' || chr(10) ||
    '| 過去の候補の失敗履歴 (`superseded`) | ' || (select count(*) from historical_issues)::varchar || ' | ' || (select coalesce(sum(occurrences), 0) from historical_issues)::varchar || ' |' || chr(10) || chr(10) ||
    '## 未解決の Issue と警告記録' || chr(10) || chr(10) ||
    coalesce((
        select string_agg(
            '### ' || case when i.event_type = 'warning' then '⚠ 警告' else '要対応' end || ' / ' || coalesce(nullif(i.stage_label, ''), '-') || ' / ' || coalesce(nullif(i.platform, ''), '-') || chr(10) || chr(10) ||
            '- リクエスト: ' || case when i.req_slug is not null then '[選択記録](requests/' || i.req_slug || '.md)' else '選択記録なし' end ||
            ' · 発生回数: **' || coalesce(i.occurrences, 0)::varchar || '回**' ||
            ' · 初回/最終: `' || coalesce(nullif(i.first_seen::varchar, ''), '-') || '` 〜 `' || coalesce(nullif(i.last_seen::varchar, ''), '-') || '`' || chr(10) ||
            '- **症状**: ' || {{ vault_table_cell(vault_scrub_ids("coalesce(nullif(i.symptom_summary, ''), '-')")) }} || chr(10) ||
            case when nullif(trim(coalesce(i.resume_condition, '')), '') is not null
                then '- **再開条件**: ' || {{ vault_table_cell(vault_scrub_ids('i.resume_condition')) }} || chr(10)
                else '' end ||
            '<details><summary>診断詳細</summary>' || chr(10) || chr(10) ||
            '- 問題キー: `' || i.issue_id || '` · エラーコード: `' || coalesce(nullif(i.error_code, ''), '-') || '` · Target GUID: `' || coalesce(nullif(i.target_guid, ''), '-') || '`' || chr(10) ||
            '- 選択ID: `' || coalesce(nullif(i.selection_id, ''), '-') || '`' ||
            case when nullif(trim(coalesce(i.condition_hash, '')), '') is not null
                then ' · 条件ハッシュ: `' || substr(i.condition_hash, 1, 12) || '`'
                else '' end || chr(10) || chr(10) ||
            {{ vault_table_cell(vault_scrub_ids("coalesce(nullif(i.symptom_detail, ''), '診断詳細なし')")) }} || chr(10) || chr(10) ||
            case when coalesce(len(i.missing_prerequisites), 0) > 0 then
                '- **不足前提条件**:' || chr(10) || coalesce((
                    select string_agg(
                        '  - `' || coalesce(nullif(mp.kind, ''), 'prerequisite') || '` (`' || coalesce(nullif(mp.target, ''), '-') || '`): ' ||
                        {{ vault_table_cell(vault_scrub_ids("coalesce(nullif(mp.summary, ''), '-')")) }} ||
                        case when coalesce(len(mp.referrers), 0) > 0
                            then ' <- 参照元: `' || array_to_string(mp.referrers, '`, `') || '`'
                            else '' end,
                        chr(10)
                    )
                    from unnest(i.missing_prerequisites) as mp_t(mp)
                ), '') || chr(10)
            else '' end ||
            case when coalesce(len(i.referenced_by), 0) > 0 then
                '- **欠損・衝突GUIDと全参照元**:' || chr(10) || coalesce((
                    select string_agg(
                        '  - `' || rb.guid || '` <- `' || coalesce(nullif(array_to_string(rb.referrers, '`, `'), ''), '-') || '`',
                        chr(10) order by rb.guid
                    )
                    from unnest(i.referenced_by) as rb_t(rb)
                ), '') || chr(10)
            when coalesce(len(i.missing_guids), 0) > 0 then
                '- **対象GUID一覧**: `' || array_to_string(i.missing_guids, '`, `') || '`' || chr(10)
            else '' end ||
            case when nullif(trim(coalesce(i.cause, '')), '') is not null
                then '- **原因**: ' || {{ vault_table_cell(vault_scrub_ids('i.cause')) }} || chr(10)
                else '' end ||
            case when nullif(trim(coalesce(i.evidence, '')), '') is not null
                then '- **根拠**: ' || {{ vault_table_cell(vault_scrub_ids('i.evidence')) }} || chr(10)
                else '' end ||
            case when coalesce(len(i.public_remedy_candidates), 0) > 0 then
                '- **公開知見の参考対処候補（未実証 / `unverified` — ローカル解決には使わない）**:' || chr(10) || coalesce((
                    select string_agg(
                        '  - [' || {{ vault_table_cell("coalesce(nullif(pk.source_title, ''), pk.source_url)") }} || '](' || pk.source_url || ')' ||
                        ' (`' || coalesce(pk.evidence_type, 'public_knowledge_note') || '`' ||
                        case when pk.updated_at is not null then ', 更新: `' || pk.updated_at || '`' else ', 公開日: 不明 (`NULL`)' end ||
                        case when pk.tool_name is not null then ', 対象: `' || pk.tool_name || coalesce(' ' || pk.tool_version, '') || '`' else '' end ||
                        '): ' || {{ vault_table_cell("coalesce(nullif(array_to_string(pk.remedy_candidates, ' / '), ''), pk.symptom)") }},
                        chr(10) order by pk.updated_at desc nulls last, pk.entry_id
                    )
                    from unnest(i.public_remedy_candidates) as pk_t(pk)
                ), '') || chr(10)
            else '' end ||
            '</details>' || chr(10),
            chr(10) order by i.occurrences desc, i.last_seen desc, i.issue_id
        )
        from open_issues i
    ), '未解決の Issue はありません。') || chr(10) || chr(10) ||
    '## 解決済みの Issue (`resolved`)' || chr(10) || chr(10) ||
    coalesce((
        select string_agg(
            '### ' || coalesce(nullif(i.stage_label, ''), '-') || chr(10) || chr(10) ||
            '- リクエスト: ' || case when i.req_slug is not null then '[選択記録](requests/' || i.req_slug || '.md)' else '選択記録なし' end ||
            ' · 解決日時: `' || coalesce(i.resolved_at::varchar, '-') || '`' || chr(10) ||
            '- **症状**: ' || {{ vault_table_cell(vault_scrub_ids("coalesce(nullif(i.symptom_summary, ''), '-')")) }} || chr(10) ||
            '<details><summary>解決と診断の詳細</summary>' || chr(10) || chr(10) ||
            '- 問題キー: `' || i.issue_id || '` · エラーコード: `' || coalesce(nullif(i.error_code, ''), '-') || '` · Target GUID: `' || coalesce(nullif(i.target_guid, ''), '-') || '`' || chr(10) ||
            '- 選択ID: `' || coalesce(nullif(i.selection_id, ''), '-') || '`' || chr(10) ||
            '- 診断: ' || {{ vault_table_cell(vault_scrub_ids("coalesce(nullif(i.symptom_detail, ''), '診断詳細なし')")) }} || chr(10) ||
            '- 原因: ' || {{ vault_table_cell(vault_scrub_ids("coalesce(nullif(i.cause, ''), '-')")) }} || chr(10) ||
            '- 対処: ' || {{ vault_table_cell(vault_scrub_ids("coalesce(nullif(i.resolution, ''), '-')")) }} || chr(10) ||
            '- 根拠: ' || {{ vault_table_cell(vault_scrub_ids("coalesce(nullif(i.evidence, ''), '-')")) }} || chr(10) || chr(10) ||
            '</details>',
            chr(10) order by i.resolved_at desc nulls last, i.issue_id
        )
        from resolved_issues i
    ), '解決済みのIssueはまだありません。') || chr(10) || chr(10) ||
    '## 過去の候補の失敗履歴 (`superseded`)' || chr(10) || chr(10) ||
    coalesce((
        select string_agg(
            '### ' || coalesce(nullif(i.stage_label, ''), '-') || ' / ' || coalesce(nullif(i.platform, ''), '-') || chr(10) || chr(10) ||
            '- リクエスト: ' || case when i.req_slug is not null then '[選択記録](requests/' || i.req_slug || '.md)' else '選択記録なし' end ||
            ' · 状態: `superseded`（置換・取消済みの旧候補。現在の対応対象外）' || chr(10) ||
            '- **症状**: ' || {{ vault_table_cell(vault_scrub_ids("coalesce(nullif(i.symptom_summary, ''), '-')")) }} || chr(10) ||
            '<details><summary>診断詳細</summary>' || chr(10) || chr(10) ||
            '- 問題キー: `' || i.issue_id || '` · エラーコード: `' || coalesce(nullif(i.error_code, ''), '-') || '`' || chr(10) ||
            '- 選択ID: `' || coalesce(nullif(i.selection_id, ''), '-') || '`' || chr(10) || chr(10) ||
            {{ vault_table_cell(vault_scrub_ids("coalesce(nullif(i.symptom_detail, ''), '診断詳細なし')")) }} || chr(10) || chr(10) ||
            '</details>',
            chr(10) order by i.last_seen desc nulls last, i.issue_id
        )
        from historical_issues i
    ), '過去の候補の失敗履歴はありません。') || chr(10) as content

union all

-- 8. wiki/knowledge/dependency-closure-and-vpm.md (type: reference)
select
    'wiki/knowledge/dependency-closure-and-vpm.md' as path,
    '---' || chr(10) ||
    'type: ''reference''' || chr(10) ||
    'title: ''依存閉包と VPM / Shader 判定仕様''' || chr(10) ||
    'description: ''Unitypackageインポート前に実施する依存GUID閉包チェックとVPMパッケージ前提の仕様''' || chr(10) ||
    'tags:' || chr(10) ||
    '  - kaihenfactory' || chr(10) ||
    '  - dependency-closure' || chr(10) ||
    '  - vpm' || chr(10) ||
    'status: ''stable''' || chr(10) ||
    'sources:' || chr(10) ||
    '  - id: ''mission''' || chr(10) ||
    '    resource: ''https://github.com/KAFKA2306/KaihenFactory/blob/main/MISSION.md''' || chr(10) ||
    'generated:' || chr(10) ||
    '  by: ''kaihenfactory/0.1.0''' || chr(10) ||
    coalesce((select '  at: ''' || generated_at_utc || '''' || chr(10) from meta_ts where generated_at_utc is not null), '') ||
    '---' || chr(10) || chr(10) ||
    '# 依存閉包と VPM / Shader 判定仕様' || chr(10) || chr(10) ||
    '[トップ](../../index.md) · [Wiki索引](../index.md) · [アセット台帳](../assets.md) · [Issue台帳](../issues.md)' || chr(10) || chr(10) ||
    '## ルールと止めるタイミング' || chr(10) || chr(10) ||
    '1. **配布アーカイブ無改変**: `.unitypackage` / `.zip` / BOOTH原資産は一切書き換えず、SHA-256で識別します。' || chr(10) ||
    '2. **Import前閉包検証**: 選択されたアバターとアイテム群の`.unitypackage`から参照GUIDとアセットGUIDを走査し、既知のUnity組込・SDK・VPM・選択内アセットで解決できないGUIDが残る場合、Unity起動前に停止して [Issue台帳](../issues.md) へ記録します。' || chr(10) ||
    '3. **VPM依存の切り分け**: `Packages/vpm-manifest.json` だけで解決不能なシェーダーやツールGUID（例: lilToon / Unity-Chan Toon Shader / Modular Avatar 等の不足）を検知した場合も、空の代替に逃げず未解決Issueとして原因と欠損GUIDを提示します。' || chr(10) ||
    '4. **UUIDv5 決定論 `.meta`**: Git管理外としながら、デプロイ時の生成物に一貫したGUIDを付与します。' || chr(10) as content

union all

-- 9. wiki/knowledge/mochifitter-and-free-booth.md (type: reference)
select
    'wiki/knowledge/mochifitter-and-free-booth.md' as path,
    '---' || chr(10) ||
    'type: ''reference''' || chr(10) ||
    'title: ''MochiFitter プロファイルと対応探索の境界''' || chr(10) ||
    'description: ''非対応衣装向けMochiFitterプロファイル照合と、未活用所持アイテム探索の確定方針''' || chr(10) ||
    'tags:' || chr(10) ||
    '  - kaihenfactory' || chr(10) ||
    '  - mochifitter' || chr(10) ||
    '  - catalog' || chr(10) ||
    'status: ''stable''' || chr(10) ||
    'sources:' || chr(10) ||
    '  - id: ''mission''' || chr(10) ||
    '    resource: ''https://github.com/KAFKA2306/KaihenFactory/blob/main/MISSION.md''' || chr(10) ||
    'generated:' || chr(10) ||
    '  by: ''kaihenfactory/0.1.0''' || chr(10) ||
    coalesce((select '  at: ''' || generated_at_utc || '''' || chr(10) from meta_ts where generated_at_utc is not null), '') ||
    '---' || chr(10) || chr(10) ||
    '# MochiFitter プロファイルと対応探索の境界' || chr(10) || chr(10) ||
    '[トップ](../../index.md) · [Wiki索引](../index.md) · [組み合わせ探索](../combinations.md) · [アセット台帳](../assets.md)' || chr(10) || chr(10) ||
    '## 対応確認と未活用探索' || chr(10) || chr(10) ||
    '- **公開対応表**: [VRCatalogue Open Data](https://huggingface.co/datasets/vrcatalogue/vrcatalogue-open-data) の固定版（2026-10-31、CC BY 4.0）から商品ID同士の関係を取得します。`verified` は商品掲載との一致確認を表し、BOOTH/pixivの保証やUnity上のPrefab適用確認ではありません。根拠種別・出典・revisionを `mart_product_compatibility` に保存します。' || chr(10) ||
    '- **所持資産間の対応探索**: 公開対応表とローカルの改変・CAU登録・Upload確認履歴を分けて [組み合わせ探索](../combinations.md) に表示します。履歴はパッケージSHA-256・Prefab GUIDで対象を特定しますが、処理履歴やUpload成功は見た目の適合を独立に実証するものではありません。実行前の確認は利用者による確認として別に記録します。' || chr(10) ||
    '- **MochiFitter プロファイルと自動変換 (`fit_mode=mochifitter`)**: `MochiFitter_Profiles` とローカル所持済み `Assets/OutfitRetargetingSystem` 資産を照合し、非対応衣装への変換可能候補（`変換可能` / `convertible`）を表示します。必要な無料/所持プロファイル `.unitypackage` は `create-avatar` 時に `Assets/OutfitRetargetingSystem/` 限定で自動取り込みし、Batchmode で2段階変換 (`source_character -> Template -> target_character`) の来歴 (`stage1_config`, `stage2_config`, 変換後Prefab GUID) を記録します（有料プロファイルの自動購入・ダウンロードは行いません）。' || chr(10) ||
    '- **無料BOOTH候補の照合 (`boothitemmanager`)**: 公開カタログ `boothitemmanager` の `price == 0` データをSHA-256差分でローカルキャッシュし、未所持の対応アイテム候補を抽出します。' || chr(10) ||
    '- **BOOTH 無料配布**: BOOTHの認証や購入・ダウンロードは公式 BOOTH Library Manager に委譲し、KaihenFactory は公開メタデータとローカル保存済み資産の整合・推薦を担います。' || chr(10) as content

union all

-- 9b. wiki/knowledge/public-research.md (type: reference)
select
    'wiki/knowledge/public-research.md' as path,
    '---' || chr(10) ||
    'type: ''reference''' || chr(10) ||
    'title: ''公開知見・ツール更新情報・未実証対処候補''' || chr(10) ||
    'description: ''一方向取得したVRChat/Unity公開知見、依存ツール更新候補（自動更新なし）、Issue向け未実証対処候補の整理''' || chr(10) ||
    'tags:' || chr(10) ||
    '  - kaihenfactory' || chr(10) ||
    '  - public-knowledge' || chr(10) ||
    '  - vpm' || chr(10) ||
    'status: ''stable''' || chr(10) ||
    'sources:' || chr(10) ||
    '  - id: ''public_knowledge''' || chr(10) ||
    '    resource: ''kaihen://duckdb/stg_public__knowledge''' || chr(10) ||
    'generated:' || chr(10) ||
    '  by: ''kaihenfactory/0.1.0''' || chr(10) ||
    coalesce((select '  at: ''' || generated_at_utc || '''' || chr(10) from meta_ts where generated_at_utc is not null), '') ||
    '---' || chr(10) || chr(10) ||
    '# 公開知見・ツール更新情報・未実証対処候補' || chr(10) || chr(10) ||
    '[トップ](../../index.md) · [Wiki索引](../index.md) · [Issue台帳](../issues.md) · [組み合わせ探索](../combinations.md)' || chr(10) || chr(10) ||
    '> [!note] 境界と未実証の区別' || chr(10) ||
    '> ここで扱う情報は公開資料からの**一方向取得のみ**であり、外部記事だけでローカルの障害解決 (`resolved`) や適用成功を確定しません。VPM依存パッケージも自動更新せず、判断材料のみを提示します。' || chr(10) || chr(10) ||
    '## ツール新着・依存更新の判断材料（自動更新なし）' || chr(10) || chr(10) ||
    '| ツール / パッケージ | 導入済み | 公開最新版 | 公開日 (UTC) | 更新候補 | 根拠 / 出典 |' || chr(10) ||
    '| --- | --- | --- | --- | --- | --- |' || chr(10) ||
    coalesce((
        select string_agg(
            '| ' || {{ vault_code_span("coalesce(k.tool_name, k.source_title)") }} ||
            ' | `' || coalesce(nullif(k.installed_version, ''), '-') || '`' ||
            ' | `' || coalesce(nullif(k.tool_version, ''), '-') || '`' ||
            ' | `' || coalesce(nullif(k.published_at, ''), 'NULL (不明)') || '`' ||
            ' | ' || case when k.update_available then '**更新候補あり**' else '最新/確認のみ' end ||
            ' | [' || {{ vault_table_cell("k.evidence_type") }} || '](' || k.source_url || ') |',
            chr(10) order by k.update_available desc, k.tool_name, k.entry_id
        )
        from {{ ref('stg_public__knowledge') }} k
        where k.kind = 'tool_release'
    ), '| - | - | - | - | 取得済みリリース情報なし | - |') || chr(10) || chr(10) ||
    '## 公開トラブル対処候補（すべて未実証 / `unverified`）' || chr(10) || chr(10) ||
    '| 対象 / 症状 | 適用条件 | 対処候補 | 根拠種別 | 更新日 | 出典 |' || chr(10) ||
    '| --- | --- | --- | --- | --- | --- |' || chr(10) ||
    coalesce((
        select string_agg(
            '| ' || {{ vault_table_cell("coalesce(nullif(k.tool_name, ''), '-') || coalesce(' ' || k.tool_version, '') || ': ' || k.symptom") }} ||
            ' | ' || {{ vault_table_cell("coalesce(nullif(k.apply_condition, ''), '-')") }} ||
            ' | ' || {{ vault_table_cell("coalesce(nullif(array_to_string(k.remedy_candidates, ' / '), ''), '-')") }} ||
            ' | `' || k.evidence_type || '`' ||
            ' | `' || coalesce(nullif(k.updated_at, ''), 'NULL (不明)') || '`' ||
            ' | [' || {{ vault_table_cell("coalesce(nullif(k.source_title, ''), k.source_url)") }} || '](' || k.source_url || ') |',
            chr(10) order by k.updated_at desc nulls last, k.entry_id
        )
        from {{ ref('stg_public__knowledge') }} k
        where k.kind = 'remedy'
    ), '| 公開対処候補はありません | - | - | - | - | - |') || chr(10) || chr(10) ||
    '## 衣装対応に関する公開参考ノート（商品ID単位・Prefab実証外）' || chr(10) || chr(10) ||
    '| 衣装商品ID | アバター商品ID | 適用条件・備考 | 根拠種別 | 更新日 | 出典 |' || chr(10) ||
    '| --- | --- | --- | --- | --- | --- |' || chr(10) ||
    coalesce((
        select string_agg(
            '| `' || coalesce(nullif(k.outfit_product_id, ''), '-') || '`' ||
            ' | `' || coalesce(nullif(k.avatar_product_id, ''), '-') || '`' ||
            ' | ' || {{ vault_table_cell("k.symptom || coalesce(' / ' || k.apply_condition, '')") }} ||
            ' | `' || k.evidence_type || '`' ||
            ' | `' || coalesce(nullif(k.updated_at, ''), 'NULL (不明)') || '`' ||
            ' | [' || {{ vault_table_cell("coalesce(nullif(k.source_title, ''), k.source_url)") }} || '](' || k.source_url || ') |',
            chr(10) order by k.updated_at desc nulls last, k.entry_id
        )
        from {{ ref('stg_public__knowledge') }} k
        where k.kind = 'product_compatibility'
    ), '| 商品ID単位の公開対応ノートはありません（VRCatalogue公開データは組み合わせ探索へ集約） | - | - | - | - | - |') || chr(10) as content

union all

-- 9c. wiki/knowledge/modbase-and-visual-qa.md (type: reference)
select
    'wiki/knowledge/modbase-and-visual-qa.md' as path,
    '---' || chr(10) ||
    'type: ''reference''' || chr(10) ||
    'title: ''改変用素体 (ModBase) と0トークン視覚QA完了基準''' || chr(10) ||
    'description: ''アバター別の改変用素体自動除去ルールと、PreviewRenderUtility・構造検査による2段階Visual QAおよびUploadゲート仕様''' || chr(10) ||
    'tags:' || chr(10) ||
    '  - kaihenfactory' || chr(10) ||
    '  - modbase' || chr(10) ||
    '  - visual-qa' || chr(10) ||
    'status: ''stable''' || chr(10) ||
    'sources:' || chr(10) ||
    '  - id: ''mission''' || chr(10) ||
    '    resource: ''https://github.com/KAFKA2306/KaihenFactory/blob/main/MISSION.md''' || chr(10) ||
    '  - id: ''mod_bases''' || chr(10) ||
    '    resource: ''kaihen://duckdb/mart_avatar_mod_bases''' || chr(10) ||
    '  - id: ''uploads''' || chr(10) ||
    '    resource: ''kaihen://duckdb/mart_uploads''' || chr(10) ||
    'generated:' || chr(10) ||
    '  by: ''kaihenfactory/0.1.0''' || chr(10) ||
    coalesce((select '  at: ''' || generated_at_utc || '''' || chr(10) from meta_ts where generated_at_utc is not null), '') ||
    '---' || chr(10) || chr(10) ||
    '# 改変用素体 (ModBase) と0トークン視覚QA完了基準' || chr(10) || chr(10) ||
    '[トップ](../../index.md) · [Wiki索引](../index.md) · [アバター台帳](../avatars.md) · [組み合わせ探索](../combinations.md)' || chr(10) || chr(10) ||
    '## 1. 改変用素体 (`mart_avatar_mod_bases`)' || chr(10) || chr(10) ||
    '- **保持対象 (Keep)**: 素体ボディ (`body` / `skin`)、顔・目・表情 (`face` / `eye` / `mouth`)、髪 (`hair`)、ケモ耳・角・尻尾 (`kemono` / `ear` / `tail`)、および非描画ヘルパー。' || chr(10) ||
    '- **自動除去対象 (Strip on Clothing)**: 胴体・衣装装着時に元アバターの標準服・下着 (`bra` / `panties`)・靴・靴下・帽子・リボン（髪/尻尾リボン含む）・装飾小物 (`necklace` / `choker` 等) をビルド時非破壊で `SetActive(false)` します。' || chr(10) ||
    '- **素体Prefab優先選択**: `_kisekae` / `_sotai` / `_basebody` / `_modifybase` の着せ替え用素体Prefabが同梱されている場合は優先選択し、存在しないアバターでは通常Prefabをベースに Renderer ノード単位で自動除去します（UIからオブジェクト単位で個別上書き保存が可能）。' || chr(10) ||
    '- **非衣装アクセサリ保護**: 衣装を含まない小物・ツール単独装着時や素体のみビルド時は、標準衣装を自動剥離しません。' || chr(10) || chr(10) ||
    '## 2. 0トークン 2段階Visual QA と Upload ゲート (`mart_uploads`)' || chr(10) || chr(10) ||
    '- **Critical Fail (`visual_qa_status = ''failed''`)**: 元衣装・下着の有効残存、未バインド/Nullボーン、Missingマテリアル / `Hidden/InternalErrorShader` (マゼンタ検出)、4アングル描画欠損・空白、異常なバウンディングサイズ・接地ズレ・MochiFitter極端偏差 (`>0.35m` / `>45°`) はCAU登録を自動停止しアセットをロールバックします。' || chr(10) ||
    '- **Minor Suspect Hold (`visual_qa_status = ''review_required''`)**: MochiFitter中等度偏差 (`>0.10m` / `>15°`)、胴体衣装に対する有効拡大胸囲シェイプの未調整、素体との見た目差分過小、描画はみ出し等の軽微疑義は Prefab + 4アングルプレビューを保存した上で状態を `外観要確認` (`upload_review_required`) に留め、GUIで4アングル画像を確認して **外観OK（確認済み）** を押すまでCAU一括選択から除外します。' || chr(10) ||
    '- **Pass (`visual_qa_status = ''passed''`)**: 全構造チェックおよび4アングル描画 (`front` / `diagonal` / `back` / `feet`) を満たしたものだけが `アップロード待ち` (`cau_registered`) に進みます。プレビュー未生成または `visual_qa_status` 未付与の旧版成果物はファイルを残したまま非破壊で `外観要確認` (`upload_review_required`) に降格し、再改変または除外を促します。' || chr(10) as content

union all

-- 10. Individual request pages: wiki/requests/<slug>.md
select path, content from req_page_docs
