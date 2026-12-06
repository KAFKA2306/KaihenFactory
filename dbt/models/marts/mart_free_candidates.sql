{{ config(materialized='table') }}

with owned_avatars as (
    select
        p.product_key,
        p.product_id,
        lower(trim(coalesce(p.name, ''))) as name_low,
        lower(trim(coalesce(a.slug, ''))) as slug_low,
        lower(trim(coalesce(a.name_en, ''))) as name_en_low,
        lower(trim(coalesce(a.name_ja, ''))) as name_ja_low,
        coalesce(nullif(p.name, ''), nullif(a.name_ja, ''), nullif(a.name_en, ''), p.product_key) as display_name
    from {{ ref('mart_products') }} p
    left join {{ ref('stg_vrcatalogue__avatars') }} a on a.product_id = p.product_id
    where p.saved is true
      and (
          p.selection_role = 'avatar'
          or exists (
              select 1 from {{ ref('stg_mochifitter__profiles') }} mp
              where mp.avatar_product_id = p.product_id
          )
      )
),
compat_expanded as (
    select
        f.product_id,
        trim(lower(t.compat_name)) as compat_low
    from {{ ref('stg_booth__free_candidates') }} f,
         unnest(coalesce(f.compatible_avatars, [])) as t(compat_name)
    where length(trim(coalesce(t.compat_name, ''))) >= 2
),
matched as (
    select
        ce.product_id,
        list(distinct oa.product_key order by oa.product_key) as matched_avatar_keys,
        list(distinct oa.display_name order by oa.display_name) as matched_avatar_names
    from compat_expanded ce
    join owned_avatars oa on (
        ce.compat_low = oa.slug_low
        or (length(oa.name_en_low) >= 2 and ce.compat_low = oa.name_en_low)
        or (length(oa.name_ja_low) >= 2 and ce.compat_low = oa.name_ja_low)
        or (length(ce.compat_low) >= 3 and oa.name_low like '%' || ce.compat_low || '%')
        or (length(oa.slug_low) >= 3 and ce.compat_low like '%' || oa.slug_low || '%')
        or (length(oa.name_en_low) >= 3 and ce.compat_low like '%' || oa.name_en_low || '%')
        or (length(oa.name_ja_low) >= 2 and ce.compat_low like '%' || oa.name_ja_low || '%')
    )
    group by ce.product_id
)
select
    f.product_id,
    f.title,
    f.category,
    f.selection_role,
    case
        when f.selection_role = 'avatar' then 'free_avatar'
        when coalesce(len(m.matched_avatar_keys), 0) > 0 then 'matched_owned_avatar'
        else 'general'
    end as discovery_class,
    case
        when f.selection_role = 'avatar' then 0
        when coalesce(len(m.matched_avatar_keys), 0) > 0 then 1
        else 2
    end as discovery_priority,
    coalesce(f.like_count, 0) as like_count,
    coalesce(f.quest_compatible, false) as quest_compatible,
    coalesce(f.compatible_avatars, []) as compatible_avatars,
    coalesce(f.tags, []) as tags,
    coalesce(f.author, '') as author,
    coalesce(f.thumbnail_url, '') as thumbnail_url,
    f.booth_url,
    coalesce(m.matched_avatar_keys, []) as matched_avatar_keys,
    coalesce(m.matched_avatar_names, []) as matched_avatar_names,
    coalesce(len(m.matched_avatar_keys), 0) as matched_count
from {{ ref('stg_booth__free_candidates') }} f
left join matched m using (product_id)
where not exists (
    select 1 from {{ ref('mart_products') }} p
    where p.saved is true and p.product_id = f.product_id
)
order by
    discovery_priority,
    coalesce(len(m.matched_avatar_keys), 0) desc,
    coalesce(f.like_count, 0) desc,
    f.product_id asc
