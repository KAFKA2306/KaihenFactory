{{ config(materialized='view') }}

{% macro label(value) -%}
    {%- set escaped = [['&', '&amp;'], ['<', '&lt;'], ['>', '&gt;'], ['[', '&#91;'], [']', '&#93;'], ['*', '&#42;'], ['_', '&#95;'], ['`', '&#96;']] -%}
    {%- for pair in escaped -%}replace({%- endfor -%}
    replace(regexp_replace({{ value }}, '[[:cntrl:]]', ' ', 'g'), chr(92), ' ')
    {%- for pair in escaped -%}, '{{ pair[0] }}', '{{ pair[1] }}'){%- endfor -%}
{%- endmacro %}

select 'index.md' as path, '# KaihenFactory' || chr(10) || chr(10) ||
    'Saved folders: ' || (select count(*) from {{ ref('mart_products') }} where saved is true)::varchar || chr(10) ||
    'Packages: ' || (select coalesce(sum(package_count), 0) from {{ ref('mart_products') }})::varchar || chr(10) ||
    chr(10) || '[[wiki/assets]]' || chr(10) || '[[wiki/avatars]]' || chr(10) || '[[wiki/issues]]' || chr(10) as content
union all
select 'wiki/assets.md', '# 商品一覧' || chr(10) || chr(10) ||
    coalesce((select string_agg(
        '## ' || {{ label("coalesce(nullif(name, ''), product_key)") }} || chr(10) || chr(10) ||
        case when image_uri is not null then '![](<' || image_uri || '>)' || chr(10) || chr(10) else '' end ||
        '- 商品ID: ' || {{ label("coalesce(product_id, '未確認')") }} || chr(10) ||
        '- 種別: ' || {{ label("coalesce(product_type, '未分類')") }} || chr(10) ||
        '- 購入: ' || case when purchased is true then '確認済み' when purchased is false then '未購入' else '未確認' end || chr(10) ||
        '- 保存: ' || case when saved is true then 'あり' when saved is false then 'なし' else '未確認' end || chr(10) ||
        '- Unityパッケージ: ' || package_count::varchar,
        chr(10) || chr(10) order by name, product_key) from {{ ref('mart_products') }}), '商品がありません。') || chr(10)
union all
select 'wiki/avatars.md', '# Avatar status' || chr(10) || chr(10) ||
    'CAU registration is not Upload confirmation.' || chr(10) ||
    coalesce((select string_agg('- ' || regexp_replace(selection_id, '[^0-9a-f-]', '', 'g') || ': ' ||
        case when state = 'upload_confirmed_cau' then 'CAU-confirmed upload; ' || blueprint_id
             when state = 'upload_confirmed_manual' then 'User-confirmed upload; ' || blueprint_id
             when state = 'upload_review_required' then 'Previous upload; current output/dependencies require review' || coalesce('; ' || blueprint_id, '')
             when state = 'output_missing' then 'Output or CAU setting missing, or prefab GUID changed' || coalesce('; previous ID: ' || blueprint_id, '')
             when state = 'cau_registered' then 'CAU registered; upload unverified'
             when state = 'stopped' then 'Stopped; see [[wiki/issues]]'
             when state = 'cancelled' then 'Cancelled; original selection preserved'
             when state = 'pending' then 'pending' else 'not accepted' end,
        chr(10) order by selection_id, platform) from {{ ref('mart_uploads') }}), '') || chr(10)
union all
select 'wiki/issues.md', '# Local issues' || chr(10) || chr(10) ||
    coalesce((select string_agg(
        '- ' || event_type || ' / ' || coalesce(stage, 'unknown') || ' / ' || state ||
        ' (' || occurrences::varchar || ' occurrence(s))' || chr(10) ||
        '  - Issue: ' || issue_id || chr(10) ||
        '  - Symptom: ' || coalesce(symptom, 'Unknown') ||
        case when resolution is not null then chr(10) ||
            '  - ' || case when state = 'open' then 'Previous resolution: ' else 'Resolution: ' end || resolution ||
            chr(10) || '  - Cause: ' || coalesce(cause, 'Unknown') ||
            chr(10) || '  - Evidence: ' || coalesce(evidence, 'Unknown') else '' end,
        chr(10) order by (state = 'open') desc, occurrences desc, issue_id)
        from (
            select * exclude (stage, symptom, cause, resolution, evidence),
                {% for column in ['stage', 'symptom', 'cause', 'resolution', 'evidence'] %}
                left(regexp_replace(regexp_replace(split_part({{ column }}, chr(10), 1),
        '(?i)(avtr|usr)_[0-9a-z-]+|bearer[[:space:]]+[^[:space:]]+', '[redacted]', 'g'),
        '(?i)(token|password|secret|authorization|api[_-]?key)[[:space:]]*[:=][[:space:]]*[^[:space:]]+', '[redacted]', 'g'), 600) as {{ column }}{% if not loop.last %},{% endif %}
                {% endfor %}
            from {{ ref('mart_issues') }}
        )), 'No recorded issues') || chr(10)
