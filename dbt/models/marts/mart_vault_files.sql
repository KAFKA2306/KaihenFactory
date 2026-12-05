select 'index.md' as path, '# KaihenFactory' || chr(10) || chr(10) ||
    'Saved folders: ' || (select count(*) from {{ ref('mart_products') }})::varchar || chr(10) ||
    'Packages: ' || (select count(*) from {{ ref('mart_unitypackages') }})::varchar || chr(10) ||
    chr(10) || '[[wiki/avatars]]' || chr(10) || '[[wiki/issues]]' || chr(10) as content
union all
select 'wiki/avatars.md', '# Avatar status' || chr(10) || chr(10) ||
    'CAU registration is not Upload confirmation.' || chr(10) ||
    coalesce((select string_agg('- ' || regexp_replace(selection_id, '[^0-9a-f-]', '', 'g') || ': ' ||
        case when state = 'upload_confirmed_manual' then 'User-confirmed upload; ' || blueprint_id
             when state = 'output_missing' then 'Output missing or GUID changed'
             when state = 'cau_registered' then 'CAU registered; upload unverified'
             when state = 'pending' then 'pending' else 'not accepted' end,
        chr(10) order by selection_id, platform) from {{ ref('mart_uploads') }}), '') || chr(10)
union all
select 'wiki/issues.md', '# Local issues' || chr(10) || chr(10) ||
    coalesce((select string_agg('- ' || event_type || ': ' || occurrences::varchar || ' occurrence(s), open',
        chr(10) order by issue_id) from {{ ref('mart_issues') }}), 'No recorded issues') || chr(10)
