{{ config(materialized='table') }}

{# Owned 3D characters x existing MochiFitter profiles, joined by evidence.
   The join keys are BOOTH item ids (public directory) and sheet keys (community sheet).
   "not_found_in_checked_sources" means the checked sources contain no profile; it does not
   prove that no profile exists. #}
with owned as (
    select * from {{ ref('int_owned_avatars') }}
),
library_ids as (
    select booth_item_id from {{ ref('stg_booth_library__items') }}
),
dir_profiles as (
    select
        p.avatar_product_id,
        p.profile_id,
        p.official,
        p.profile_cost_class,
        p.download_product_id,
        p.download_product_id in (select booth_item_id from library_ids) as download_owned,
        p.download_url
    from {{ ref('int_mochifitter_profiles_normalized') }} p
),
dir_agg as (
    select
        o.booth_item_id,
        count(distinct d.profile_id) as directory_profile_count,
        count(distinct d.profile_id) filter (where d.official) as directory_official_count,
        count(distinct d.profile_id) filter (where not d.official) as directory_unofficial_count,
        count(distinct d.profile_id) filter (where d.profile_cost_class = 'free') as directory_free_count,
        count(distinct d.profile_id) filter (where d.download_owned) as directory_profile_owned_count,
        string_agg(distinct d.download_url, ' ; ') filter (where d.download_url <> '') as directory_profile_urls
    from owned o
    left join dir_profiles d on d.avatar_product_id = o.booth_item_id
    group by o.booth_item_id
),
sheet_agg as (
    select
        o.booth_item_id,
        count(s.row_no) filter (where s.tab in ('Compatible Avatars', 'Unofficial Profiles')) as sheet_profile_rows,
        count(s.row_no) filter (where s.status_class = 'official') as sheet_official_rows,
        count(s.row_no) filter (where s.status_class = 'unofficial') as sheet_unofficial_rows,
        string_agg(distinct s.profile_url, ' ; ') filter (where s.profile_url <> '') as sheet_profile_urls,
        max(s.source_url) as sheet_source_url,
        max(s.retrieved_on) as sheet_retrieved_on
    from owned o
    left join {{ ref('int_mochifitter_sheet_normalized') }} s on list_contains(o.avatar_keys, s.sheet_key)
    group by o.booth_item_id
),
search_agg as (
    select
        o.booth_item_id,
        count(distinct c.booth_item_id) as booth_search_profile_count
    from owned o
    left join {{ ref('int_booth_profile_search_candidates') }} c on c.search_term = o.search_term
    group by o.booth_item_id
),
outfit_agg as (
    select
        o.booth_item_id,
        count(distinct l.booth_item_id) as outfit_tag_item_count
    from owned o
    left join {{ ref('stg_booth_library__items') }} l
        on l.booth_item_id <> o.booth_item_id
       and exists (
           select 1 from unnest(l.tags) as t(tag)
           where strpos(lower(t.tag), lower(o.search_term)) > 0
             and regexp_matches(t.tag, '対応|専用|用')
       )
    group by o.booth_item_id
),
demand as (
    select booth_item_id, wish_lists_count, past_purchase_count
    from {{ ref('stg_booth__item_demand') }}
),
source_ready as (
    select
        bool_and(ready) filter (where source in ('booth_library_items', 'mochifitter_community_sheet',
                                                  'booth_item_demand', 'booth_profile_search')) as all_ready,
        string_agg(source || '=' || case when ready then 'ok' else 'not_read: ' || coalesce(error, '') end,
                   '; ' order by source) as detail
    from {{ ref('stg_owned_source_status') }}
)
select
    o.booth_item_id,
    o.name as avatar_name,
    o.shop_name,
    o.shop_subdomain,
    o.published_at,
    o.search_term,
    o.avatar_keys,
    coalesce(d.directory_profile_count, 0) as directory_profile_count,
    coalesce(d.directory_official_count, 0) as directory_official_count,
    coalesce(d.directory_unofficial_count, 0) as directory_unofficial_count,
    coalesce(d.directory_free_count, 0) as directory_free_count,
    coalesce(d.directory_profile_owned_count, 0) as directory_profile_owned_count,
    coalesce(s.sheet_profile_rows, 0) as sheet_profile_rows,
    coalesce(s.sheet_official_rows, 0) as sheet_official_rows,
    coalesce(s.sheet_unofficial_rows, 0) as sheet_unofficial_rows,
    d.directory_profile_urls,
    s.sheet_profile_urls,
    s.sheet_source_url,
    s.sheet_retrieved_on,
    st.checked_on as demand_and_search_checked_on,
    'https://booth.pm/ja/items/' || o.booth_item_id as booth_item_url,
    coalesce(se.booth_search_profile_count, 0) as booth_search_profile_count,
    dm.wish_lists_count as wish_lists_count,
    coalesce(oa.outfit_tag_item_count, 0) as outfit_tag_item_count,
    coalesce(sr.all_ready, false) as all_sources_ready,
    sr.detail as source_status,
    case
        when coalesce(d.directory_profile_count, 0) > 0 then 'profile_in_public_directory'
        when coalesce(s.sheet_profile_rows, 0) > 0 then 'profile_in_community_sheet'
        when coalesce(se.booth_search_profile_count, 0) > 0 then 'profile_candidate_on_booth_search_only'
        when not coalesce(sr.all_ready, false) then 'not_evaluable_source_not_read'
        else 'not_found_in_checked_sources'
    end as evidence_status,
    case
        when coalesce(d.directory_profile_count, 0) = 0
         and coalesce(s.sheet_profile_rows, 0) = 0
         and coalesce(se.booth_search_profile_count, 0) = 0
         and coalesce(sr.all_ready, false)
        then true else false
    end as is_uncreated_candidate,
    'public_directory,community_sheet,booth_search' as checked_sources
from owned o
left join dir_agg d using (booth_item_id)
left join sheet_agg s using (booth_item_id)
left join search_agg se using (booth_item_id)
left join outfit_agg oa using (booth_item_id)
left join demand dm using (booth_item_id)
cross join source_ready sr
left join (select max(checked_on) as checked_on from {{ ref('stg_owned_source_status') }}) st on true
