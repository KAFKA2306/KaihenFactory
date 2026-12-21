{{ config(materialized='table') }}

{# Single canonical public-metadata compatibility dictionary.
   No local ownership, purchase history, selection IDs, local product keys,
   credentials, local paths, or asset binaries belong in this model. #}
{% set compat_ready = env_var('KAIHEN_COMPATIBILITY_READY', '0') == '1' %}

with price_metadata as (
    select
        cast(product_id as varchar) as product_id,
        cost_class,
        booth_url
    from {{ ref('stg_booth__price_metadata') }}
),
profiles as (
    select * from {{ ref('int_mochifitter_profiles_normalized') }}
),
public_products as (
    select
        cast(product_id as varchar) as product_id,
        min(case when nullif(trim(name), '') is not null then trim(name) end) as product_name,
        min(case
            when product_type in ('3Dキャラクター', '3D キャラクター') then 'avatar'
            when product_type in ('3D衣装', '3D靴', '3D衣装・装飾品', '3D髪型', '3D装飾品', '3D小道具') then 'item'
            else null
        end) as product_role
    from {{ ref('stg_booth__products') }}
    where regexp_full_match(coalesce(cast(product_id as varchar), ''), '[0-9]+')
    group by cast(product_id as varchar)
),
vrcatalogue_avatars as (
    select distinct cast(product_id as varchar) as product_id
    from {{ ref('stg_vrcatalogue__avatars') }}
),
vrcatalogue_items as (
    select distinct cast(product_id as varchar) as product_id
    from {{ ref('stg_vrcatalogue__items') }}
    where role in ('clothing', 'hair')
),
direct_matches as (
    select
        cast(outfit_product_id as varchar) as item_product_id,
        cast(avatar_product_id as varchar) as avatar_product_id,
        bool_or(evidence_type = 'verified_listing_match') as has_verified_listing
    from {{ ref('mart_product_compatibility') }}
    where regexp_full_match(coalesce(cast(outfit_product_id as varchar), ''), '[0-9]+')
      and regexp_full_match(coalesce(cast(avatar_product_id as varchar), ''), '[0-9]+')
    group by cast(outfit_product_id as varchar), cast(avatar_product_id as varchar)
),
target_avatars as (
    select distinct avatar_product_id from direct_matches
    union
    select distinct product_id from public_products where product_role = 'avatar'
),
target_forward as (
    select *
    from profiles
    where forward is true
      and avatar_product_id in (select avatar_product_id from target_avatars)
      and nullif(trim(coalesce(profile_id, '')), '') is not null
      and nullif(trim(coalesce(derived_char_key, '')), '') is not null
    qualify row_number() over (
        partition by avatar_product_id
        order by coalesce(free, false) desc, coalesce(official, false) desc, profile_id
    ) = 1
),
source_best as (
    select item_product_id,
        source_avatar_product_id,
        source_profile_id,
        source_character,
        source_profile_cost_class,
        source_profile_free,
        source_profile_official,
        source_profile_url
    from (
        select
            dm.item_product_id,
            dm.avatar_product_id as source_avatar_product_id,
            r.profile_id as source_profile_id,
            r.derived_char_key as source_character,
            r.profile_cost_class as source_profile_cost_class,
            r.free as source_profile_free,
            r.official as source_profile_official,
            r.booth_url as source_profile_url,
            row_number() over (
                partition by dm.item_product_id
                order by
                    coalesce(r.free, false) desc,
                    coalesce(r.official, false) desc,
                    r.profile_id,
                    dm.avatar_product_id
            ) as profile_rank
        from direct_matches dm
        join profiles r
          on r.avatar_product_id = dm.avatar_product_id
         and r.reverse is true
        where nullif(trim(coalesce(r.profile_id, '')), '') is not null
          and nullif(trim(coalesce(r.derived_char_key, '')), '') is not null
          and dm.item_product_id in (
              select product_id from public_products where product_role = 'item'
          )
    ) ranked
    where profile_rank = 1
),
adapt_matches as (
    select
        tf.avatar_product_id,
        sb.item_product_id,
        sb.source_profile_id,
        tf.profile_id as target_profile_id,
        sb.source_character,
        tf.derived_char_key as target_character,
        sb.source_profile_cost_class,
        tf.profile_cost_class as target_profile_cost_class,
        sb.source_profile_free,
        tf.free as target_profile_free,
        sb.source_profile_official,
        tf.official as target_profile_official,
        sb.source_profile_url,
        tf.booth_url as target_profile_url
    from target_forward tf
    cross join source_best sb
    where not exists (
          select 1 from direct_matches d
          where d.avatar_product_id = tf.avatar_product_id
            and d.item_product_id = sb.item_product_id
      )
),
local_pairs as (
    select
        a.product_id as avatar_product_id,
        i.product_id as item_product_id
    from public_products a
    join public_products i on i.product_role = 'item'
    where a.product_role = 'avatar'
      and a.product_id <> i.product_id
      and not exists (
          select 1 from direct_matches d
          where d.avatar_product_id = a.product_id and d.item_product_id = i.product_id
      )
      and not exists (
          select 1 from adapt_matches am
          where am.avatar_product_id = a.product_id and am.item_product_id = i.product_id
      )
),
items_with_any_direct as (
    select distinct item_product_id from direct_matches
),
fallback_matches as (
    select
        lp.avatar_product_id,
        lp.item_product_id,
        case
            when not {{ 'true' if compat_ready else 'false' }} then 'source_unavailable'
            when exists (
                select 1 from items_with_any_direct d where d.item_product_id = lp.item_product_id
            ) then 'profile_unresolved'
            when exists (
                select 1 from vrcatalogue_avatars va where va.product_id = lp.avatar_product_id
            ) and exists (
                select 1 from vrcatalogue_items vi where vi.product_id = lp.item_product_id
            ) then 'not_supported'
            else 'unknown_compatibility'
        end as fallback_reason_code
    from local_pairs lp
),
avatar_name_source as (
    select avatar_product_id, nullif(trim(avatar_name), '') as avatar_name, 0 as priority from profiles
    union all
    select product_id, coalesce(nullif(trim(name_ja), ''), nullif(trim(name_en), ''), nullif(trim(slug), '')), 1
    from {{ ref('stg_vrcatalogue__avatars') }}
    union all
    select product_id, product_name, 2 from public_products
),
avatar_names as (
    select avatar_product_id, avatar_name
    from avatar_name_source
    where avatar_name is not null
    qualify row_number() over (partition by avatar_product_id order by priority, avatar_name) = 1
),
item_name_source as (
    select cast(product_id as varchar) as item_product_id, nullif(trim(title), '') as item_name, 0 as priority
    from {{ ref('stg_booth__free_candidates') }}
    union all
    select product_id, product_name, 1 from public_products
),
item_names as (
    select item_product_id, item_name
    from item_name_source
    where item_name is not null
    qualify row_number() over (partition by item_product_id order by priority, item_name) = 1
),
price_by_product as (
    select product_id, min(cost_class) as cost_class, min(booth_url) as booth_url
    from price_metadata
    group by product_id
),
source_refs as (
    select cast([
        struct_pack(
            source := 'vrcatalogue_open_data.item_avatar_compatibility',
            revision := '11b210d032985195b43ada47d728df3c3d97a21c',
            sha256 := 'fff8b8855cae8f5d61891f3262f092db91af13b84f1e07c3b8b0f09ed8da041f'
        ),
        struct_pack(
            source := 'vrcatalogue_open_data.avatars',
            revision := '11b210d032985195b43ada47d728df3c3d97a21c',
            sha256 := '29fe0ef356b337ce01d773a40a402b4a4cfca534066edb491c8f1af199911299'
        ),
        struct_pack(
            source := 'mochifitter_list.data/profiles.json',
            revision := '18a1a389398b122855059f692bd910cf55e652df',
            sha256 := '22dc97c3af6918398e2f773687998b90a0a8a5e0'
        ),
        struct_pack(
            source := 'boothitemmanager.manifest',
            revision := 'api/v1-pinned-shards',
            sha256 := 'per-shard-sha256-verified'
        )
    ] as struct(source varchar, revision varchar, sha256 varchar)[]) as refs
),
combined as (
    select
        'direct' as candidate_route,
        dm.avatar_product_id,
        dm.item_product_id,
        cast(null as varchar) as profile_id,
        cast(null as varchar) as source_character,
        cast(null as varchar) as target_character,
        cast(null as varchar) as profile_cost_class,
        cast(null as varchar) as booth_url_profile,
        coalesce(pm.cost_class, 'unknown') as cost_class,
        coalesce(pm.booth_url, 'https://booth.pm/ja/items/' || dm.item_product_id) as booth_url_item,
        dm.avatar_product_id as fallback_reason_code
    from direct_matches dm
    left join price_by_product pm on pm.product_id = dm.item_product_id
    union all
    select
        'adapt' as candidate_route,
        am.avatar_product_id,
        am.item_product_id,
        am.source_profile_id || '->' || am.target_profile_id as profile_id,
        am.source_character,
        am.target_character,
        case
            when am.source_profile_cost_class is null or am.target_profile_cost_class is null
                 or am.source_profile_cost_class = 'unknown' or am.target_profile_cost_class = 'unknown'
                then 'unknown'
            when am.source_profile_cost_class = 'paid' or am.target_profile_cost_class = 'paid'
                then 'paid'
            else 'free'
        end as profile_cost_class,
        coalesce(am.target_profile_url, am.source_profile_url) as booth_url_profile,
        coalesce(pm.cost_class, 'unknown') as cost_class,
        coalesce(pm.booth_url, 'https://booth.pm/ja/items/' || am.item_product_id) as booth_url_item,
        cast(null as varchar) as fallback_reason_code
    from adapt_matches am
    left join price_by_product pm on pm.product_id = am.item_product_id
    union all
    select
        'fallback' as candidate_route,
        fm.avatar_product_id,
        fm.item_product_id,
        cast(null as varchar) as profile_id,
        cast(null as varchar) as source_character,
        cast(null as varchar) as target_character,
        cast(null as varchar) as profile_cost_class,
        cast(null as varchar) as booth_url_profile,
        coalesce(pm.cost_class, 'unknown') as cost_class,
        coalesce(pm.booth_url, 'https://booth.pm/ja/items/' || fm.item_product_id) as booth_url_item,
        fm.fallback_reason_code
    from fallback_matches fm
    left join price_by_product pm on pm.product_id = fm.item_product_id
),
resolved as (
    select
        'kaihen-compat-dict/v1' as dict_version,
        c.avatar_product_id,
        c.item_product_id,
        coalesce(an.avatar_name, c.avatar_product_id) as avatar_name,
        coalesce(inn.item_name, c.item_product_id) as item_name,
        case
            when c.candidate_route = 'direct' and c.cost_class = 'free' then 'ready_free'
            when c.candidate_route = 'direct' and c.cost_class = 'paid' then 'ready_paid'
            when c.candidate_route = 'adapt' and c.profile_cost_class = 'free' then 'adapt_free'
            when c.candidate_route = 'adapt' and c.profile_cost_class = 'paid' then 'adapt_paid'
            else 'unsupported_with_reason'
        end as compatibility_tier,
        case
            when c.candidate_route = 'direct' then 'direct'
            when c.candidate_route = 'adapt' then 'mochifitter'
            when c.fallback_reason_code = 'not_supported' then 'unsupported'
            else 'unverified'
        end as match_route,
        c.cost_class,
        c.profile_id,
        c.source_character,
        c.target_character,
        c.profile_cost_class,
        c.booth_url_item,
        c.booth_url_profile,
        case
            when c.candidate_route = 'direct' and c.cost_class in ('free', 'paid') then true
            when c.candidate_route = 'adapt' and c.profile_cost_class in ('free', 'paid') then true
            else false
        end as is_confirmed,
        case
            when c.candidate_route = 'direct' and c.cost_class in ('free', 'paid') then null
            when c.candidate_route = 'adapt' and c.profile_cost_class in ('free', 'paid') then null
            when c.candidate_route = 'direct' then 'unknown_price'
            when c.candidate_route = 'adapt' then 'unknown_price'
            else c.fallback_reason_code
        end as reason_code,
        cast(null as varchar) as reason_label_ja,
        sr.refs as source_refs,
        timestamp '2026-10-31 00:00:00' as observed_at
    from combined c
    left join avatar_names an on an.avatar_product_id = c.avatar_product_id
    left join item_names inn on inn.item_product_id = c.item_product_id
    cross join source_refs sr
)
select
    dict_version,
    avatar_product_id,
    item_product_id,
    avatar_name,
    item_name,
    compatibility_tier,
    match_route,
    cost_class,
    profile_id,
    source_character,
    target_character,
    profile_cost_class,
    booth_url_item,
    booth_url_profile,
    is_confirmed,
    reason_code,
    case reason_code
        when 'not_supported' then 'この素体には対応していないと公開情報で確認できました'
        when 'unknown_price' then '費用が公開情報で未確認のため停止しています'
        when 'unknown_compatibility' then '対応情報が未確認のため停止しています'
        when 'profile_unresolved' then '必要なMochiFitterプロファイルを公開一覧から特定できないため停止しています'
        when 'source_unavailable' then '公開情報を取得できないため停止しています'
        else null
    end as reason_label_ja,
    source_refs,
    observed_at
from resolved
order by avatar_product_id, item_product_id
