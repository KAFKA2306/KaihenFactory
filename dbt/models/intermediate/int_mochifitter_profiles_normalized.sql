{{ config(materialized='view') }}

{# Public MochiFitter profile metadata only. Local ownership, saved,
   installed_locally and missing_local decisions stay in local marts. #}
with source_profiles as (
    select
        mp.*,
        try_cast(nullif(trim(coalesce(mp.price, '')), '') as bigint) as price_jpy,
        av.slug as catalogue_slug,
        av.name_en as catalogue_name_en,
        nullif(regexp_replace(lower(coalesce(nullif(av.slug, ''), nullif(av.name_en, ''), av.name_ja, '')), '[^a-z0-9]+', '', 'g'), '') as catalogue_char_key
    from {{ ref('stg_mochifitter__profiles') }} mp
    left join {{ ref('stg_vrcatalogue__avatars') }} av
      on av.product_id = mp.avatar_product_id
),
normalized as (
    select
        sp.avatar_product_id,
        sp.avatar_name,
        sp.avatar_name_key,
        sp.profile_id,
        sp.profile_version,
        sp.download_product_id,
        sp.download_url,
        sp.download_host,
        sp.url_kind,
        sp.free,
        sp.pricing,
        sp.price_jpy,
        sp.official,
        sp.forward,
        sp.reverse,
        sp.source,
        coalesce(
            nullif(
                case
                    when sp.avatar_name like '%椎名%' then 'shiina'
                    when sp.avatar_name like '%狐雨%' then 'kosame'
                    when sp.avatar_name like '%しなの%' then 'shinano'
                    when sp.avatar_name like '%桔梗%' then 'kikyo'
                    when sp.avatar_name like '%マヌカ%' then 'manuka'
                    when sp.avatar_name like '%ミルティナ%' then 'milltina'
                    when sp.avatar_name like '%セレスティア%' then 'selestia'
                    when sp.avatar_name like '%イナバ%' then 'inaba'
                    when sp.avatar_name like '%セレナート%' then 'cereate'
                    when sp.avatar_name like '%ポチ%' then 'pochi'
                    when sp.avatar_name like '%ハオラン%' then 'haolan'
                    when sp.avatar_name like '%ユリウス%' then 'julius'
                    when sp.avatar_name like '%アオイ%' then 'aoi'
                    when sp.avatar_name like '%ルルム%' then 'lulum'
                    else ''
                end,
                ''
            ),
            nullif(sp.avatar_name_key, ''),
            sp.catalogue_char_key,
            nullif(regexp_replace(lower(coalesce(sp.catalogue_slug, sp.catalogue_name_en, sp.avatar_name, '')), '[^a-z0-9]+', '', 'g'), ''),
            lower(trim(regexp_replace(coalesce(sp.avatar_name, ''), '\s+', '', 'g'))),
            sp.profile_id
        ) as derived_char_key,
        case
            when coalesce(sp.free, false) = true
                or (trim(coalesce(sp.pricing, '')) in ('無料', 'free', 'Free') and sp.price_jpy = 0)
                then 'free'
            when sp.price_jpy > 0
                or lower(trim(coalesce(sp.pricing, ''))) in ('有料', 'paid')
                then 'paid'
            else 'unknown'
        end as profile_cost_class
    from source_profiles sp
),
with_urls as (
    select
        n.*,
        case
            when coalesce(nullif(n.url_kind, ''), case when n.download_product_id is not null then 'booth' else 'none' end) = 'booth'
                then coalesce(nullif(n.download_url, ''), case when regexp_full_match(coalesce(n.download_product_id, ''), '[0-9]+') then 'https://booth.pm/ja/items/' || n.download_product_id end)
            when regexp_full_match(coalesce(n.download_product_id, ''), '[0-9]+')
                then 'https://booth.pm/ja/items/' || n.download_product_id
            else null
        end as booth_url
    from normalized n
)
select
    avatar_product_id,
    avatar_name,
    avatar_name_key,
    profile_id,
    profile_version,
    download_product_id,
    download_url,
    download_host,
    url_kind,
    booth_url,
    free,
    pricing,
    price_jpy,
    profile_cost_class,
    official,
    forward,
    reverse,
    source,
    derived_char_key
from with_urls
