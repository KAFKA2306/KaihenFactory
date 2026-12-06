{{ config(materialized='view') }}

select 'index.md' as path, '# KaihenFactory' || chr(10) || chr(10) ||
    '保存済みフォルダ: ' || (select count(*) from {{ ref('mart_products') }} where saved is true)::varchar || chr(10) ||
    'Unityパッケージ: ' || (select coalesce(sum(package_count), 0) from {{ ref('mart_products') }})::varchar || chr(10) ||
    chr(10) || '[[wiki/assets]]' || chr(10) || '[[wiki/avatars]]' || chr(10) || '[[wiki/issues]]' || chr(10) as content
union all
select 'wiki/assets.md', '# 商品一覧' || chr(10) || chr(10) ||
    coalesce((select string_agg(
        '## ' || {{ markdown_label("coalesce(nullif(name, ''), product_key)") }} || chr(10) || chr(10) ||
        case when image_uri is not null then '![](<' || image_uri || '>)' || chr(10) || chr(10) else '' end ||
        '- 商品ID: ' || {{ markdown_label("coalesce(product_id, '未確認')") }} || chr(10) ||
        '- 種別: ' || {{ markdown_label("coalesce(product_type, '未分類')") }} || chr(10) ||
        case when len(dictionary_roles) > 0 then '- 公開辞書の分類候補: ' || array_to_string(dictionary_roles, ', ') || chr(10) else '' end ||
        '- 購入: ' || case when purchased is true then '確認済み' when purchased is false then '未購入' else '未確認' end || chr(10) ||
        '- 保存: ' || case when saved is true then 'あり' when saved is false then 'なし' else '未確認' end || chr(10) ||
        '- Unityパッケージ: ' || package_count::varchar,
        chr(10) || chr(10) order by name, product_key) from {{ ref('mart_products') }}), '商品がありません。') || chr(10)
union all
select 'wiki/avatars.md', '# アバターの改変・アップロード状況' || chr(10) || chr(10) ||
    'CAUへの登録とVRChatへのアップロード完了は別の状態です。' || chr(10) ||
    coalesce((select string_agg('- ' || {{ markdown_label("coalesce(nullif(avatar_name, ''), selection_id)") }} || ' / ' ||
        {{ markdown_label("coalesce(platform, '未指定')") }} || ': ' ||
        case when state = 'upload_confirmed_cau' then 'CAUでアップロード完了: ' || blueprint_id
             when state = 'upload_confirmed_manual' then '利用者がアップロード完了を確認: ' || blueprint_id
             when state = 'upload_review_required' then '以前はアップロード済み、現在の成果または依存資産は要確認' || coalesce('; ' || blueprint_id, '')
             when state = 'output_missing' then 'PrefabまたはCAU設定の欠損・変更' || coalesce(' / 以前のID: ' || blueprint_id, '')
             when state = 'cau_registered' then 'CAU登録済み・アップロード未確認'
             when state = 'compatibility_unconfirmed' then '衣装の対応未確認・予約の取消が必要'
             when state = 'stopped' then '停止（[[wiki/issues]]）'
             when state = 'cancelled' then '取り消し済み（履歴保持）'
             when state = 'pending' then '未処理' else '未採用' end || chr(10) || '  - 選択ID: ' || regexp_replace(selection_id, '[^0-9a-f-]', '', 'g') ||
        case when output_prefab_guid is not null then chr(10) || '  - Prefab GUID: ' || {{ markdown_label('output_prefab_guid') }} else '' end,
        chr(10) order by selection_id, platform) from {{ ref('mart_uploads') }}), '改変履歴がありません。') || chr(10)
union all
select 'wiki/issues.md', '# Local issues' || chr(10) || chr(10) ||
    coalesce((select string_agg(
        '- ' || event_type || ' / ' || coalesce(stage, 'unknown') || ' / ' || state ||
        ' (' || occurrences::varchar || ' occurrence(s))' || chr(10) ||
        '  - Issue: ' || issue_id || chr(10) ||
        '  - Symptom: ' || coalesce(symptom, 'Unknown') ||
        case when occurrence_source is not null then chr(10) || '  - Source: ' || occurrence_source else '' end ||
        case when resolution is not null then chr(10) ||
            '  - ' || case when state = 'open' then 'Previous resolution: ' else 'Resolution: ' end || resolution ||
            chr(10) || '  - Cause: ' || coalesce(cause, 'Unknown') ||
            chr(10) || '  - Evidence: ' || coalesce(evidence, 'Unknown') else '' end,
        chr(10) order by (state = 'open') desc, occurrences desc, issue_id)
        from (
            select * exclude (stage, symptom, cause, resolution, evidence, occurrence_source),
                {% for column in ['stage', 'symptom', 'cause', 'resolution', 'evidence', 'occurrence_source'] %}
                {% if column != 'symptom' %}left({% endif %}regexp_replace(regexp_replace(split_part({{ column }}, chr(10), 1),
        '(?i)(avtr|usr)_[0-9a-z-]+|bearer[[:space:]]+[^[:space:]]+', '[redacted]', 'g'),
        '(?i)(token|password|secret|authorization|api[_-]?key)[[:space:]]*[:=][[:space:]]*[^[:space:]]+', '[redacted]', 'g'){% if column != 'symptom' %}, 600){% endif %} as {{ column }}{% if not loop.last %},{% endif %}
                {% endfor %}
            from {{ ref('mart_issues') }}
        )), 'No recorded issues') || chr(10)
